//! Compute pipelines of translated programs, and the driver's own cache of
//! them: one file per card, driver and layout, apart from D3D12's.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use anyhow::{Context, Result, ensure};
use ash::vk;
use larp_spirv::indexed_abi as abi;
use vk::DescriptorType as T;

use crate::Device;
use crate::shaders::{Program, Stage};

const MAGIC: &[u8; 4] = b"VKP1";
/// Raise it when the layout or how pipelines are made changes.
const LAYOUT: u32 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PipelineCounts {
    pub made: u64,
    /// Of those, the ones the driver took from the file.
    pub hits: u64,
    /// The file was there and could not be used.
    pub damaged: bool,
}

pub struct Pipelines {
    device: Arc<Device>,
    set: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    cache: vk::PipelineCache,
    file: Option<PathBuf>,
    made: AtomicU64,
    hits: AtomicU64,
    damaged: bool,
}

/// A pipeline of the card. It holds the device, not the `Pipelines` it is from.
pub struct ComputePipeline {
    device: Arc<Device>,
    pub(crate) pipeline: vk::Pipeline,
}
impl ComputePipeline {
    /// Whether the driver made one.
    pub fn exists(&self) -> bool {
        self.pipeline != vk::Pipeline::null()
    }
}
impl Drop for ComputePipeline {
    fn drop(&mut self) {
        // SAFETY: batches hold their pipelines until the card is done.
        unsafe { self.device.d.destroy_pipeline(self.pipeline, None) }
    }
}

impl Pipelines {
    pub fn open(device: &Arc<Device>, folder: Option<&Path>) -> Result<Pipelines> {
        // SAFETY: a live device; descriptions outlive the calls; `p` owns
        // what is made from its first handle on.
        unsafe {
            let props = device.instance.get_physical_device_properties(device.phys);
            let mut name = blake3::Hasher::new();
            for n in [props.vendor_id, props.device_id, props.driver_version, LAYOUT] {
                name.update(&n.to_le_bytes());
            }
            name.update(&props.pipeline_cache_uuid);
            let file = folder.map(|f| f.join("pipelines").join(format!("{}.bin", &name.finalize().to_hex()[..32])));
            let (blob, damaged) = match file.as_deref().map(std::fs::read) {
                Some(Ok(bytes)) => match unwrap(&bytes, &props) {
                    Some(blob) => (blob.to_vec(), false),
                    None => (Vec::new(), true),
                },
                Some(Err(e)) => (Vec::new(), e.kind() != std::io::ErrorKind::NotFound),
                None => (Vec::new(), false),
            };
            let mut p = Pipelines {
                device: device.clone(),
                set: vk::DescriptorSetLayout::null(),
                layout: vk::PipelineLayout::null(),
                cache: vk::PipelineCache::null(),
                file,
                made: AtomicU64::new(0),
                hits: AtomicU64::new(0),
                damaged,
            };
            let d = &device.d;
            let bindings = bindings();
            let flags = vec![vk::DescriptorBindingFlags::PARTIALLY_BOUND | vk::DescriptorBindingFlags::UPDATE_AFTER_BIND; bindings.len()];
            // Uniform buffers are the one kind here not every card updates late.
            let flags: Vec<_> = flags.into_iter().zip(&bindings).map(|(f, b)| if b.descriptor_type == T::UNIFORM_BUFFER { Default::default() } else { f }).collect();
            let mut flags = vk::DescriptorSetLayoutBindingFlagsCreateInfo::default().binding_flags(&flags);
            let info = vk::DescriptorSetLayoutCreateInfo::default()
                .flags(vk::DescriptorSetLayoutCreateFlags::UPDATE_AFTER_BIND_POOL)
                .bindings(&bindings)
                .push_next(&mut flags);
            p.set = d.create_descriptor_set_layout(&info, None).context("the descriptor layout")?;
            let push = [vk::PushConstantRange::default().size(256).stage_flags(vk::ShaderStageFlags::ALL)];
            p.layout = d.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&[p.set]).push_constant_ranges(&push), None)?;
            p.cache = d.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default().initial_data(&blob), None)?;
            Ok(p)
        }
    }

    pub(crate) fn set_layout(&self) -> vk::DescriptorSetLayout {
        self.set
    }
    pub(crate) fn layout(&self) -> vk::PipelineLayout {
        self.layout
    }
    /// What one set of the layout takes.
    pub(crate) fn pool_sizes(&self) -> Vec<vk::DescriptorPoolSize> {
        [T::UNIFORM_BUFFER, T::SAMPLER, T::SAMPLED_IMAGE, T::STORAGE_IMAGE]
            .map(|ty| vk::DescriptorPoolSize {
                ty,
                descriptor_count: bindings().iter().filter(|b| b.descriptor_type == ty).map(|b| b.descriptor_count).sum(),
            })
            .to_vec()
    }
    pub fn counts(&self) -> PipelineCounts {
        PipelineCounts { made: self.made.load(Relaxed), hits: self.hits.load(Relaxed), damaged: self.damaged }
    }

    /// The program on the card. An error names what the card lacks, before
    /// the driver sees the program.
    pub fn compute(&self, program: &Program) -> Result<ComputePipeline> {
        ensure!(program.stage == Stage::Compute, "not a compute program");
        let lacks = self.device.lacks(program.capabilities());
        ensure!(lacks.is_empty(), "the card or this host lacks {}", lacks.join(", "));
        let wave = if program.wave64 { 64 } else { 32 };
        let d = &self.device.d;
        // SAFETY: descriptions outlive the calls; the module goes right after.
        unsafe {
            let module = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&program.spirv), None)?;
            let mut size = vk::PipelineShaderStageRequiredSubgroupSizeCreateInfo::default().required_subgroup_size(wave);
            // Whole waves only where Vulkan lets them be asked for.
            let whole = if program.workgroup[0].is_multiple_of(wave) {
                vk::PipelineShaderStageCreateFlags::REQUIRE_FULL_SUBGROUPS
            } else {
                Default::default()
            };
            let stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::COMPUTE)
                .module(module)
                .name(c"main")
                .flags(whole)
                .push_next(&mut size);
            let mut feedback = vk::PipelineCreationFeedback::default();
            let mut told = vk::PipelineCreationFeedbackCreateInfo::default().pipeline_creation_feedback(&mut feedback);
            let info = [vk::ComputePipelineCreateInfo::default().stage(stage).layout(self.layout).push_next(&mut told)];
            let made = d.create_compute_pipelines(self.cache, &info, None);
            d.destroy_shader_module(module, None);
            let pipeline = made.map_err(|(_, e)| e).context("the driver refused the program")?[0];
            self.made.fetch_add(1, Relaxed);
            if feedback.flags.contains(vk::PipelineCreationFeedbackFlags::VALID | vk::PipelineCreationFeedbackFlags::APPLICATION_PIPELINE_CACHE_HIT) {
                self.hits.fetch_add(1, Relaxed);
            }
            Ok(ComputePipeline { device: self.device.clone(), pipeline })
        }
    }

    /// Has the driver compile a graphics program by itself, without the
    /// pipeline it will be part of. Nothing is kept: it tells a program the
    /// driver refuses before the title asks for it.
    pub fn check_graphics(&self, program: &Program) -> Result<()> {
        use vk::GraphicsPipelineLibraryFlagsEXT as Part;
        ensure!(self.device.compiles_stages_apart(), "the driver does not compile stages apart");
        let lacks = self.device.lacks(program.capabilities());
        ensure!(lacks.is_empty(), "the card or this host lacks {}", lacks.join(", "));
        let (stage, part) = match program.stage {
            Stage::Vertex => (vk::ShaderStageFlags::VERTEX, Part::PRE_RASTERIZATION_SHADERS),
            Stage::Mesh => (vk::ShaderStageFlags::MESH_EXT, Part::PRE_RASTERIZATION_SHADERS),
            Stage::Pixel => (vk::ShaderStageFlags::FRAGMENT, Part::FRAGMENT_SHADER),
            _ => anyhow::bail!("a {:?} program does not stand alone", program.stage),
        };
        let d = &self.device.d;
        // SAFETY: descriptions outlive the calls; what is made goes at once.
        unsafe {
            let module = d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&program.spirv), None)?;
            let wave = if program.wave64 { 64 } else { 32 };
            let mut size = vk::PipelineShaderStageRequiredSubgroupSizeCreateInfo::default().required_subgroup_size(wave);
            let mut info = vk::PipelineShaderStageCreateInfo::default().stage(stage).module(module).name(c"main");
            // The card takes no size for vertex programs.
            if program.stage != Stage::Vertex {
                info = info.push_next(&mut size);
            }
            let stages = [info];
            let mut part = vk::GraphicsPipelineLibraryCreateInfoEXT::default().flags(part);
            let mut rendering = vk::PipelineRenderingCreateInfo::default();
            let dynamic = [vk::DynamicState::VIEWPORT_WITH_COUNT, vk::DynamicState::SCISSOR_WITH_COUNT];
            let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic);
            let viewport = vk::PipelineViewportStateCreateInfo::default();
            let raster = vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0);
            let depth = vk::PipelineDepthStencilStateCreateInfo::default();
            let samples = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .flags(vk::PipelineCreateFlags::LIBRARY_KHR)
                .stages(&stages)
                .viewport_state(&viewport)
                .rasterization_state(&raster)
                .multisample_state(&samples)
                .depth_stencil_state(&depth)
                .dynamic_state(&dynamic)
                .layout(self.layout)
                .push_next(&mut rendering)
                .push_next(&mut part);
            let made = d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None);
            d.destroy_shader_module(module, None);
            let pipelines = made.map_err(|(_, e)| e).context("the driver refused the program")?;
            pipelines.into_iter().for_each(|p| d.destroy_pipeline(p, None));
            Ok(())
        }
    }

    /// Writes the driver's cache; readers never see half a file.
    pub fn save(&self) -> Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        // SAFETY: a live cache.
        let blob = unsafe { self.device.d.get_pipeline_cache_data(self.cache)? };
        let folder = file.parent().context("the cache has a folder")?;
        std::fs::create_dir_all(folder)?;
        let new = file.with_extension(format!("{}.new", std::process::id()));
        std::fs::write(&new, [MAGIC.as_slice(), blake3::hash(&blob).as_bytes(), &blob].concat())?;
        std::fs::rename(&new, file).inspect_err(|_| _ = std::fs::remove_file(&new)).context("the Vulkan pipeline cache")
    }
}

impl Drop for Pipelines {
    fn drop(&mut self) {
        // SAFETY: pipelines do not need their layout or cache to live on.
        unsafe {
            self.device.d.destroy_pipeline_cache(self.cache, None);
            self.device.d.destroy_pipeline_layout(self.layout, None);
            self.device.d.destroy_descriptor_set_layout(self.set, None);
        }
    }
}

/// The blob of a whole file made by this card and driver.
fn unwrap<'a>(bytes: &'a [u8], props: &vk::PhysicalDeviceProperties) -> Option<&'a [u8]> {
    let (digest, blob) = bytes.strip_prefix(MAGIC)?.split_first_chunk::<32>()?;
    if blake3::hash(blob) != *digest {
        return None;
    }
    // `VkPipelineCacheHeaderVersionOne`.
    let word = |i: usize| blob.get(4 * i..4 * i + 4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
    let ours = word(0)? >= 32 && word(1)? == 1 && word(2)? == props.vendor_id && word(3)? == props.device_id;
    (ours && blob.get(16..32)? == props.pipeline_cache_uuid).then_some(blob)
}

/// Set 0 of every translated program (`larp_spirv::indexed_abi`).
fn bindings() -> Vec<vk::DescriptorSetLayoutBinding<'static>> {
    let one = |n: u32, kind, count| {
        vk::DescriptorSetLayoutBinding::default().binding(n).descriptor_type(kind).descriptor_count(count).stage_flags(vk::ShaderStageFlags::ALL)
    };
    let mut all = vec![one(abi::BINDING_GLOBALS, T::UNIFORM_BUFFER, 1), one(abi::BINDING_SAMPLERS, T::SAMPLER, abi::MAX_SAMPLERS)];
    for class in 0..abi::NUM_COUNT {
        for dim in 0..abi::SDIM_COUNT {
            all.push(one(abi::sampled_binding(class, dim), T::SAMPLED_IMAGE, abi::sampled_binding_capacity(class, dim)));
        }
    }
    for family in 0..abi::UFAM_COUNT {
        for dim in 0..abi::UDIM_COUNT {
            all.push(one(abi::storage_binding(family, dim), T::STORAGE_IMAGE, abi::MAX_STORAGE_IMAGES));
        }
    }
    all
}
