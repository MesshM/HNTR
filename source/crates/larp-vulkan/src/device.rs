//! The Vulkan instance and device.

use std::ffi::{CStr, c_void};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use anyhow::{Context, Result, bail, ensure};
use ash::vk;

static VALIDATION_ERRORS: AtomicUsize = AtomicUsize::new(0);

/// Errors the validation layer reported (`LARP_VK_VALIDATION=1`).
pub fn validation_errors() -> usize {
    VALIDATION_ERRORS.load(Relaxed)
}

unsafe extern "system" fn message(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _: *mut c_void,
) -> vk::Bool32 {
    if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        VALIDATION_ERRORS.fetch_add(1, Relaxed);
    }
    // SAFETY: the layer's data is live until the callback returns.
    if let Some(text) = unsafe { data.as_ref().and_then(|d| d.message_as_c_str()) } {
        eprintln!("Vulkan {severity:?}: {}", text.to_string_lossy());
    }
    vk::FALSE
}

pub struct Device {
    pub(crate) d: ash::Device,
    pub(crate) phys: vk::PhysicalDevice,
    pub(crate) memory: vk::PhysicalDeviceMemoryProperties,
    pub(crate) family: u32,
    /// Nanoseconds per timestamp tick, and which bits count.
    pub(crate) tick: (f64, u64),
    name: String,
    fsr: bool,
    capabilities: Capabilities,
    pub(crate) instance: ash::Instance,
    messenger: Option<(ash::ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
    _entry: ash::Entry,
}

/// `VkPhysicalDeviceShaderFloat8FeaturesEXT`, newer than the bindings.
#[repr(C)]
struct Float8 {
    kind: i32,
    next: *mut c_void,
    enabled: [vk::Bool32; 2],
}

/// What AMD's FidelityFX libraries use of a card that has it. They ask the
/// card, not the device, so all of it is enabled or FSR is not offered.
const FSR_EXTENSIONS: [&CStr; 5] = [
    c"VK_KHR_cooperative_matrix",
    c"VK_EXT_shader_float8",
    c"VK_AMD_device_coherent_memory",
    c"VK_EXT_shader_image_atomic_int64",
    c"VK_KHR_compute_shader_derivatives",
];

macro_rules! need {
    ($have:expr, $($f:ident),+ $(,)?) => {
        [$((stringify!($f), $have.$f == vk::TRUE)),+]
    };
}

impl Device {
    /// The device whose LUID is `luid` (the one D3D12 uses), or without one
    /// the first discrete card that has all the design needs.
    pub fn open(luid: Option<[u8; 8]>) -> Result<Arc<Device>> {
        // SAFETY: descriptions outlive the calls they go to; what is made
        // goes in reverse order in `Drop`.
        unsafe {
            let entry = ash::Entry::load().context("Vulkan is not installed (no vulkan-1.dll)")?;
            let version = entry.try_enumerate_instance_version()?.unwrap_or(vk::API_VERSION_1_0);
            ensure!(version >= vk::API_VERSION_1_3, "the Vulkan loader is older than 1.3");
            let validate = std::env::var_os("LARP_VK_VALIDATION").is_some_and(|v| v == "1");
            let layers: Vec<_> = validate.then_some(c"VK_LAYER_KHRONOS_validation".as_ptr()).into_iter().collect();
            let extensions: Vec<_> = validate.then_some(ash::ext::debug_utils::NAME.as_ptr()).into_iter().collect();
            let app = vk::ApplicationInfo::default().application_name(c"VODKA").api_version(vk::API_VERSION_1_3);
            let info = vk::InstanceCreateInfo::default()
                .application_info(&app)
                .enabled_layer_names(&layers)
                .enabled_extension_names(&extensions);
            let instance = entry.create_instance(&info, None).context("creating the Vulkan instance")?;
            let mut messenger = None;
            if validate {
                use vk::{DebugUtilsMessageSeverityFlagsEXT as Severity, DebugUtilsMessageTypeFlagsEXT as Type};
                let utils = ash::ext::debug_utils::Instance::new(&entry, &instance);
                let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
                    .message_severity(Severity::WARNING | Severity::ERROR)
                    .message_type(Type::GENERAL | Type::VALIDATION)
                    .pfn_user_callback(Some(message));
                let made = utils.create_debug_utils_messenger(&info, None)?;
                messenger = Some((utils, made));
            }
            let made = Self::pick(&instance, luid).and_then(|(phys, family)| Self::make(&instance, phys, family));
            match made {
                Ok((d, phys, family, fsr, capabilities)) => {
                    let props = instance.get_physical_device_properties(phys);
                    let bits = instance.get_physical_device_queue_family_properties(phys)[family as usize].timestamp_valid_bits;
                    Ok(Arc::new(Device {
                        d,
                        phys,
                        memory: instance.get_physical_device_memory_properties(phys),
                        family,
                        tick: (f64::from(props.limits.timestamp_period), u64::MAX >> (64 - bits.clamp(1, 64))),
                        name: props.device_name_as_c_str().unwrap_or(c"?").to_string_lossy().into_owned(),
                        fsr,
                        capabilities,
                        instance,
                        messenger,
                        _entry: entry,
                    }))
                }
                Err(e) => {
                    if let Some((utils, m)) = messenger {
                        utils.destroy_debug_utils_messenger(m, None);
                    }
                    instance.destroy_instance(None);
                    Err(e)
                }
            }
        }
    }

    unsafe fn pick(instance: &ash::Instance, luid: Option<[u8; 8]>) -> Result<(vk::PhysicalDevice, u32)> {
        let mut why = Vec::new();
        let mut kept = None;
        // SAFETY: a live instance.
        unsafe {
            for phys in instance.enumerate_physical_devices()? {
                let mut id = vk::PhysicalDeviceIDProperties::default();
                let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
                instance.get_physical_device_properties2(phys, &mut props);
                let p = props.properties;
                let name = p.device_name_as_c_str().unwrap_or(c"?").to_string_lossy().into_owned();
                if luid.is_some_and(|l| id.device_luid_valid == 0 || id.device_luid != l) {
                    continue;
                }
                if p.api_version < vk::API_VERSION_1_3 {
                    why.push(format!("{name}: Vulkan older than 1.3"));
                    continue;
                }
                let families = instance.get_physical_device_queue_family_properties(phys);
                let wanted = vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE;
                let Some(family) = families.iter().position(|q| q.queue_flags.contains(wanted)) else {
                    why.push(format!("{name}: no queue for graphics and compute"));
                    continue;
                };
                let missing = Self::missing(instance, phys);
                if !missing.is_empty() {
                    why.push(format!("{name}: missing {}", missing.join(", ")));
                    continue;
                }
                let found = (phys, family as u32);
                if p.device_type == vk::PhysicalDeviceType::DISCRETE_GPU {
                    return Ok(found);
                }
                kept.get_or_insert(found);
            }
        }
        match kept {
            Some(found) => Ok(found),
            None if why.is_empty() => bail!("Vulkan does not know the adapter D3D12 uses"),
            None => bail!("no usable Vulkan device: {}", why.join("; ")),
        }
    }

    /// The features the design needs that `phys` lacks.
    unsafe fn missing(instance: &ash::Instance, phys: vk::PhysicalDevice) -> Vec<&'static str> {
        let mut f12 = vk::PhysicalDeviceVulkan12Features::default();
        let mut f13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut f = vk::PhysicalDeviceFeatures2::default().push_next(&mut f12).push_next(&mut f13);
        // SAFETY: a live instance and a chain of the right structures.
        unsafe { instance.get_physical_device_features2(phys, &mut f) };
        let core = f.features;
        need!(core, shader_int64)
            .into_iter()
            .chain(need!(
                f12,
                buffer_device_address,
                descriptor_indexing,
                runtime_descriptor_array,
                descriptor_binding_partially_bound,
                timeline_semaphore,
                storage_buffer8_bit_access,
            ))
            .chain(need!(f13, synchronization2, dynamic_rendering, subgroup_size_control))
            .filter(|(_, has)| !has)
            .map(|(name, _)| name)
            .collect()
    }

    unsafe fn make(instance: &ash::Instance, phys: vk::PhysicalDevice, family: u32) -> Result<(ash::Device, vk::PhysicalDevice, u32, bool, Capabilities)> {
        // SAFETY: as in `open`.
        unsafe {
            let mut h11 = vk::PhysicalDeviceVulkan11Features::default();
            let mut h12 = vk::PhysicalDeviceVulkan12Features::default();
            let mut h13 = vk::PhysicalDeviceVulkan13Features::default();
            let mut have = vk::PhysicalDeviceFeatures2::default().push_next(&mut h11).push_next(&mut h12).push_next(&mut h13);
            instance.get_physical_device_features2(phys, &mut have);
            // All the card's core features but the bounds checks of the
            // driver, which cost and which nothing here counts on.
            let core = vk::PhysicalDeviceFeatures { robust_buffer_access: vk::FALSE, ..have.features };
            let none = std::ptr::null_mut();
            let mut w11 = vk::PhysicalDeviceVulkan11Features { p_next: none, ..h11 };
            let mut w12 = vk::PhysicalDeviceVulkan12Features { p_next: none, ..h12 };
            let mut w13 = vk::PhysicalDeviceVulkan13Features { p_next: none, robust_image_access: vk::FALSE, ..h13 };

            let extensions = instance.enumerate_device_extension_properties(phys)?;
            let fsr = FSR_EXTENSIONS.iter().all(|&n| extensions.iter().any(|e| e.extension_name_as_c_str() == Ok(n)));
            let mut matrix = vk::PhysicalDeviceCooperativeMatrixFeaturesKHR::default().cooperative_matrix(true);
            let mut coherent = vk::PhysicalDeviceCoherentMemoryFeaturesAMD::default().device_coherent_memory(true);
            let mut image64 = vk::PhysicalDeviceShaderImageAtomicInt64FeaturesEXT::default().shader_image_int64_atomics(true);
            let mut derivatives = vk::PhysicalDeviceComputeShaderDerivativesFeaturesNV::default()
                .compute_derivative_group_quads(true)
                .compute_derivative_group_linear(true);
            let mut float8 = Float8 { kind: 1_000_567_000, next: none, enabled: [vk::TRUE; 2] };
            let mut names: Vec<_> = if fsr { FSR_EXTENSIONS.iter().map(|n| n.as_ptr()).collect() } else { Vec::new() };
            if fsr {
                image64.p_next = (&raw mut derivatives).cast();
                coherent.p_next = (&raw mut image64).cast();
                matrix.p_next = (&raw mut coherent).cast();
                float8.next = (&raw mut matrix).cast();
                w13.p_next = (&raw mut float8).cast();
            }
            // What some of the title's programs use, where the card has it.
            let mut structures = vk::PhysicalDeviceAccelerationStructureFeaturesKHR::default();
            let mut queries = vk::PhysicalDeviceRayQueryFeaturesKHR::default();
            let mut meshes = vk::PhysicalDeviceMeshShaderFeaturesEXT::default();
            let mut barycentric = vk::PhysicalDeviceFragmentShaderBarycentricFeaturesKHR::default();
            let has = |n: &CStr| extensions.iter().any(|e| e.extension_name_as_c_str() == Ok(n));
            let rays = has(c"VK_KHR_ray_query") && has(c"VK_KHR_acceleration_structure") && has(c"VK_KHR_deferred_host_operations");
            let (mesh, bary) = (has(c"VK_EXT_mesh_shader"), has(c"VK_KHR_fragment_shader_barycentric"));
            let mut asked = vk::PhysicalDeviceFeatures2::default();
            if rays {
                asked = asked.push_next(&mut structures).push_next(&mut queries);
            }
            if mesh {
                asked = asked.push_next(&mut meshes);
            }
            if bary {
                asked = asked.push_next(&mut barycentric);
            }
            instance.get_physical_device_features2(phys, &mut asked);
            let rays = rays && structures.acceleration_structure == vk::TRUE && queries.ray_query == vk::TRUE;
            let mesh = mesh && meshes.mesh_shader == vk::TRUE && meshes.task_shader == vk::TRUE;
            let bary = bary && barycentric.fragment_shader_barycentric == vk::TRUE;
            let stencil = has(c"VK_EXT_shader_stencil_export");
            let mut library = vk::PhysicalDeviceGraphicsPipelineLibraryFeaturesEXT::default();
            let libraries = has(c"VK_KHR_pipeline_library") && has(c"VK_EXT_graphics_pipeline_library") && {
                let mut asked = vk::PhysicalDeviceFeatures2::default().push_next(&mut library);
                instance.get_physical_device_features2(phys, &mut asked);
                library.graphics_pipeline_library == vk::TRUE
            };
            let mut library = vk::PhysicalDeviceGraphicsPipelineLibraryFeaturesEXT::default().graphics_pipeline_library(true);
            let mut structures = vk::PhysicalDeviceAccelerationStructureFeaturesKHR::default().acceleration_structure(true);
            let mut queries = vk::PhysicalDeviceRayQueryFeaturesKHR::default().ray_query(true);
            let mut meshes = vk::PhysicalDeviceMeshShaderFeaturesEXT::default().mesh_shader(true).task_shader(true);
            let mut barycentric = vk::PhysicalDeviceFragmentShaderBarycentricFeaturesKHR::default().fragment_shader_barycentric(true);
            let mut more = |on: bool, extensions: &[&'static CStr]| {
                if on {
                    names.extend(extensions.iter().map(|n| n.as_ptr()));
                }
            };
            more(rays, &[c"VK_KHR_ray_query", c"VK_KHR_acceleration_structure", c"VK_KHR_deferred_host_operations"]);
            more(mesh, &[c"VK_EXT_mesh_shader"]);
            more(bary, &[c"VK_KHR_fragment_shader_barycentric"]);
            more(stencil, &[c"VK_EXT_shader_stencil_export"]);
            more(libraries, &[c"VK_KHR_pipeline_library", c"VK_EXT_graphics_pipeline_library"]);
            let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(&[1.0])];
            let mut info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queues)
                .enabled_extension_names(&names)
                .enabled_features(&core)
                .push_next(&mut w11)
                .push_next(&mut w12)
                .push_next(&mut w13);
            if rays {
                info = info.push_next(&mut structures).push_next(&mut queries);
            }
            if mesh {
                info = info.push_next(&mut meshes);
            }
            if libraries {
                info = info.push_next(&mut library);
            }
            if bary {
                info = info.push_next(&mut barycentric);
            }
            let d = instance.create_device(phys, &info, None).context("creating the Vulkan device")?;
            let mut subgroups = vk::PhysicalDeviceVulkan11Properties::default();
            let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut subgroups);
            instance.get_physical_device_properties2(phys, &mut props);
            let capabilities = Capabilities::new(&core, &h11, &h12, &h13, subgroups.subgroup_supported_operations, [fsr, rays, mesh, bary, stencil]);
            let capabilities = Capabilities { libraries, ..capabilities };
            Ok((d, phys, family, fsr, capabilities))
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    /// The names of the SPIR-V capabilities this device was not made for.
    pub fn lacks(&self, capabilities: impl Iterator<Item = u32>) -> Vec<String> {
        self.capabilities.lacks(capabilities)
    }
    pub fn traces_rays(&self) -> bool {
        self.capabilities.rays
    }
    pub(crate) fn compiles_stages_apart(&self) -> bool {
        self.capabilities.libraries
    }
    /// Whether AMD's libraries may run on this device ([`crate::fsr`]).
    pub fn fits_fsr(&self) -> bool {
        self.fsr
    }
}

/// SPIR-V capabilities by number: name, and whether the device has them on.
struct Capabilities {
    all: Vec<(u32, &'static str, bool)>,
    /// Graphics stages can be compiled apart (`VK_EXT_graphics_pipeline_library`).
    libraries: bool,
    rays: bool,
}

impl Capabilities {
    fn new(
        core: &vk::PhysicalDeviceFeatures,
        f11: &vk::PhysicalDeviceVulkan11Features<'_>,
        f12: &vk::PhysicalDeviceVulkan12Features<'_>,
        f13: &vk::PhysicalDeviceVulkan13Features<'_>,
        subgroup: vk::SubgroupFeatureFlags,
        [fsr, rays, mesh, barycentric, stencil]: [bool; 5],
    ) -> Self {
        use vk::SubgroupFeatureFlags as G;
        let on = |f: vk::Bool32| f == vk::TRUE;
        let group = |f| subgroup.contains(f);
        // The float controls are properties, and every card of the kinds
        // this host is for has them.
        let all = vec![
            (1, "Shader", true),
            (2, "Geometry", on(core.geometry_shader)),
            (9, "Float16", on(f12.shader_float16)),
            (10, "Float64", on(core.shader_float64)),
            (11, "Int64", on(core.shader_int64)),
            (12, "Int64Atomics", on(f12.shader_buffer_int64_atomics)),
            (22, "Int16", on(core.shader_int16)),
            (25, "ImageGatherExtended", on(core.shader_image_gather_extended)),
            (27, "StorageImageMultisample", on(core.shader_storage_image_multisample)),
            (32, "ClipDistance", on(core.shader_clip_distance)),
            (33, "CullDistance", on(core.shader_cull_distance)),
            (34, "ImageCubeArray", on(core.image_cube_array)),
            (35, "SampleRateShading", on(core.sample_rate_shading)),
            (39, "Int8", on(f12.shader_int8)),
            (42, "MinLod", on(core.shader_resource_min_lod)),
            (43, "Sampled1D", true),
            (44, "Image1D", true),
            (45, "SampledCubeArray", on(core.image_cube_array)),
            (46, "SampledBuffer", true),
            (47, "ImageBuffer", true),
            (48, "ImageMSArray", on(core.shader_storage_image_multisample)),
            (50, "ImageQuery", true),
            (51, "DerivativeControl", true),
            (52, "InterpolationFunction", on(core.sample_rate_shading)),
            (55, "StorageImageReadWithoutFormat", on(core.shader_storage_image_read_without_format)),
            (56, "StorageImageWriteWithoutFormat", on(core.shader_storage_image_write_without_format)),
            (61, "GroupNonUniform", group(G::BASIC)),
            (62, "GroupNonUniformVote", group(G::VOTE)),
            (63, "GroupNonUniformArithmetic", group(G::ARITHMETIC)),
            (64, "GroupNonUniformBallot", group(G::BALLOT)),
            (65, "GroupNonUniformShuffle", group(G::SHUFFLE)),
            (68, "GroupNonUniformQuad", group(G::QUAD)),
            (4427, "DrawParameters", on(f11.shader_draw_parameters)),
            (4433, "StorageBuffer16BitAccess", on(f11.storage_buffer16_bit_access)),
            (4436, "StorageInputOutput16", on(f11.storage_input_output16)),
            (4448, "StorageBuffer8BitAccess", on(f12.storage_buffer8_bit_access)),
            (4465, "DenormFlushToZero", true),
            (4466, "SignedZeroInfNanPreserve", true),
            (4468, "RoundingModeRTZ", true),
            (4472, "RayQueryKHR", rays),
            (5013, "StencilExportEXT", stencil),
            (5283, "MeshShadingEXT", mesh),
            (5284, "FragmentBarycentricKHR", barycentric),
            (5288, "ComputeDerivativeGroupQuadsKHR", fsr),
            (5301, "ShaderNonUniform", on(f12.descriptor_indexing)),
            (5302, "RuntimeDescriptorArray", on(f12.runtime_descriptor_array)),
            (5307, "SampledImageArrayNonUniformIndexing", on(f12.shader_sampled_image_array_non_uniform_indexing)),
            (5309, "StorageImageArrayNonUniformIndexing", on(f12.shader_storage_image_array_non_uniform_indexing)),
            (5345, "VulkanMemoryModel", on(f12.vulkan_memory_model)),
            (5346, "VulkanMemoryModelDeviceScope", on(f12.vulkan_memory_model_device_scope)),
            (5347, "PhysicalStorageBufferAddresses", on(f12.buffer_device_address)),
            (5350, "ComputeDerivativeGroupLinearKHR", fsr),
            (5379, "DemoteToHelperInvocation", on(f13.shader_demote_to_helper_invocation)),
        ];
        Capabilities { all, libraries: false, rays }
    }
    fn lacks(&self, capabilities: impl Iterator<Item = u32>) -> Vec<String> {
        capabilities
            .filter_map(|c| match self.all.iter().find(|(n, ..)| *n == c) {
                Some((_, _, true)) => None,
                Some((_, name, _)) => Some((*name).to_string()),
                None => Some(format!("capability {c}")),
            })
            .collect()
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: every object of the device holds the device, so none is left.
        unsafe {
            let _ = self.d.device_wait_idle();
            self.d.destroy_device(None);
            if let Some((utils, m)) = &self.messenger {
                utils.destroy_debug_utils_messenger(*m, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}
