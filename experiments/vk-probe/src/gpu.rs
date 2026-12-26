//! VK-02 device: core Vulkan 1.3 on the adapter D3D12 names by LUID.
use crate::{dx::Dx, eligible, loader, message};
use anyhow::{Context, Result, ensure};
use ash::{Device, Entry, Instance, vk};

pub struct Gpu {
    pub d: Device,
    pub inst: Instance,
    pub entry: Entry,
    pub phys: vk::PhysicalDevice,
    pub mem: vk::PhysicalDeviceMemoryProperties,
    pub family: u32,
    pub queue: vk::Queue,
    /// Nanoseconds per timestamp tick and valid bits of the family.
    pub tick: (f64, u32),
    messenger: Option<(ash::ext::debug_utils::Instance, vk::DebugUtilsMessengerEXT)>,
}

macro_rules! features {
    ($have:expr, $want:expr, [$($f:ident),* $(,)?]) => {$(
        ensure!($have.$f == vk::TRUE, concat!("Vulkan feature missing: ", stringify!($f)));
        $want.$f = vk::TRUE;
    )*};
}

impl Gpu {
    /// `extra`: instance extensions; `device_extra`: device extensions. None
    /// is needed for the memory tests.
    pub fn open(validation: bool, extra: &[&std::ffi::CStr], device_extra: &[&std::ffi::CStr]) -> Result<Gpu> {
        Self::open_for(validation, extra, device_extra, false)
    }

    /// `fsr`: also what AMD's libraries use. They look at what the card has,
    /// not at what the application enabled, so all of it must be enabled.
    pub fn open_for(validation: bool, extra: &[&std::ffi::CStr], device_extra: &[&std::ffi::CStr], fsr: bool) -> Result<Gpu> {
        let (_dx, target) = Dx::new()?;
        // SAFETY: every structure outlives the call it is given to.
        unsafe {
            let entry = loader(Entry::load())?;
            let api = entry.try_enumerate_instance_version()?.unwrap_or(vk::API_VERSION_1_0);
            ensure!(api >= vk::API_VERSION_1_3, "Vulkan 1.3 loader required");
            let layers: Vec<_> = validation.then_some(c"VK_LAYER_KHRONOS_validation".as_ptr()).into_iter().collect();
            let mut exts: Vec<_> = extra.iter().map(|e| e.as_ptr()).collect();
            if validation {
                exts.push(ash::ext::debug_utils::NAME.as_ptr());
            }
            let app = vk::ApplicationInfo::default().application_name(c"HNTR VK-02").api_version(vk::API_VERSION_1_3);
            use vk::{DebugUtilsMessageSeverityFlagsEXT as Sev, DebugUtilsMessageTypeFlagsEXT as Ty};
            let debug = vk::DebugUtilsMessengerCreateInfoEXT::default()
                .message_severity(Sev::WARNING | Sev::ERROR)
                .message_type(Ty::GENERAL | Ty::VALIDATION | Ty::PERFORMANCE)
                .pfn_user_callback(Some(message));
            let ci = vk::InstanceCreateInfo::default()
                .application_info(&app)
                .enabled_layer_names(&layers)
                .enabled_extension_names(&exts);
            let inst = entry.create_instance(&ci, None).context("instance (is the validation layer set? use run.ps1)")?;
            let messenger = if validation {
                let u = ash::ext::debug_utils::Instance::new(&entry, &inst);
                let m = u.create_debug_utils_messenger(&debug, None)?;
                Some((u, m))
            } else {
                None
            };
            let mut found = None;
            for p in inst.enumerate_physical_devices()? {
                let mut id = vk::PhysicalDeviceIDProperties::default();
                let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
                inst.get_physical_device_properties2(p, &mut props);
                let limits = props.properties.limits;
                let api = props.properties.api_version;
                let families = inst.get_physical_device_queue_family_properties(p);
                let family = families
                    .iter()
                    .position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE));
                let luid = (id.device_luid_valid != 0).then_some(id.device_luid);
                if let (true, Some(f)) = (eligible(luid, target, api, family.is_some()), family) {
                    found = Some((p, f as u32, (f64::from(limits.timestamp_period), families[f].timestamp_valid_bits)));
                }
            }
            let (phys, family, tick) = found.context("no Vulkan 1.3 device matches the DXGI LUID")?;

            let mut h12 = vk::PhysicalDeviceVulkan12Features::default();
            let mut h13 = vk::PhysicalDeviceVulkan13Features::default();
            let mut h11 = vk::PhysicalDeviceVulkan11Features::default();
            let mut have = vk::PhysicalDeviceFeatures2::default().push_next(&mut h11).push_next(&mut h12).push_next(&mut h13);
            inst.get_physical_device_features2(phys, &mut have);
            let h10 = have.features;
            let mut w10 = vk::PhysicalDeviceFeatures::default();
            let mut w11 = vk::PhysicalDeviceVulkan11Features::default();
            let mut w12 = vk::PhysicalDeviceVulkan12Features::default();
            let mut w13 = vk::PhysicalDeviceVulkan13Features::default();
            features!(h10, w10, [shader_int64]);
            features!(h12, w12, [
                buffer_device_address,
                descriptor_indexing,
                runtime_descriptor_array,
                shader_storage_buffer_array_non_uniform_indexing,
                descriptor_binding_partially_bound,
                descriptor_binding_storage_buffer_update_after_bind,
                descriptor_binding_update_unused_while_pending,
                timeline_semaphore,
                storage_buffer8_bit_access,
                shader_int8,
            ]);
            features!(h13, w13, [synchronization2, dynamic_rendering, subgroup_size_control]);
            // Wanted by the translated programs only (`spirv` test).
            w10.shader_int16 = h10.shader_int16;
            w10.vertex_pipeline_stores_and_atomics = h10.vertex_pipeline_stores_and_atomics;
            w10.fragment_stores_and_atomics = h10.fragment_stores_and_atomics;
            w10.shader_float64 = h10.shader_float64;
            w12.shader_float16 = h12.shader_float16;
            w12.vulkan_memory_model = h12.vulkan_memory_model;
            w12.vulkan_memory_model_device_scope = h12.vulkan_memory_model_device_scope;
            w10.shader_storage_image_read_without_format = h10.shader_storage_image_read_without_format;
            w10.shader_storage_image_write_without_format = h10.shader_storage_image_write_without_format;
            w11.shader_draw_parameters = h11.shader_draw_parameters;
            w13.shader_demote_to_helper_invocation = h13.shader_demote_to_helper_invocation;
            w13.compute_full_subgroups = h13.compute_full_subgroups;
            w11.storage_buffer16_bit_access = h11.storage_buffer16_bit_access;

            let qs = [vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(&[1.0])];
            let mut matrix = vk::PhysicalDeviceCooperativeMatrixFeaturesKHR::default().cooperative_matrix(true);
            let mut coherent = vk::PhysicalDeviceCoherentMemoryFeaturesAMD::default().device_coherent_memory(true);
            let mut image64 = vk::PhysicalDeviceShaderImageAtomicInt64FeaturesEXT::default().shader_image_int64_atomics(true);
            let mut derivatives = vk::PhysicalDeviceComputeShaderDerivativesFeaturesNV::default()
                .compute_derivative_group_quads(true)
                .compute_derivative_group_linear(true);
            // Newer than the bindings: VkPhysicalDeviceShaderFloat8FeaturesEXT.
            #[repr(C)]
            struct Float8 {
                kind: i32,
                next: *mut std::ffi::c_void,
                enabled: [vk::Bool32; 2],
            }
            let mut float8 = Float8 { kind: 1_000_567_000, next: std::ptr::null_mut(), enabled: [vk::TRUE; 2] };
            let mut dexts: Vec<_> = device_extra.iter().map(|e| e.as_ptr()).collect();
            if fsr {
                const NEEDS: [&std::ffi::CStr; 5] = [
                    c"VK_KHR_cooperative_matrix",
                    c"VK_EXT_shader_float8",
                    c"VK_AMD_device_coherent_memory",
                    c"VK_EXT_shader_image_atomic_int64",
                    c"VK_KHR_compute_shader_derivatives",
                ];
                let have = inst.enumerate_device_extension_properties(phys)?;
                for name in NEEDS {
                    ensure!(have.iter().any(|e| e.extension_name_as_c_str() == Ok(name)), "FSR needs {name:?}");
                    dexts.push(name.as_ptr());
                }
                let none = std::ptr::null_mut();
                w10 = vk::PhysicalDeviceFeatures { robust_buffer_access: vk::FALSE, ..h10 };
                w11 = vk::PhysicalDeviceVulkan11Features { p_next: none, ..h11 };
                w12 = vk::PhysicalDeviceVulkan12Features { p_next: none, ..h12 };
                w13 = vk::PhysicalDeviceVulkan13Features { p_next: none, robust_image_access: vk::FALSE, ..h13 };
                float8.next = (&raw mut matrix).cast();
                matrix.p_next = (&raw mut coherent).cast();
                coherent.p_next = (&raw mut image64).cast();
                image64.p_next = (&raw mut derivatives).cast();
                w13.p_next = (&raw mut float8).cast();
            }
            let d = inst.create_device(
                phys,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&qs)
                    .enabled_extension_names(&dexts)
                    .enabled_features(&w10)
                    .push_next(&mut w11)
                    .push_next(&mut w12)
                    .push_next(&mut w13),
                None,
            )?;
            println!("VK-02 device: queue {family}:0, LUID matched, validation={validation}, device extensions={device_extra:?}");
            Ok(Gpu {
                queue: d.get_device_queue(family, 0),
                mem: inst.get_physical_device_memory_properties(phys),
                d,
                inst,
                entry,
                phys,
                family,
                tick,
                messenger,
            })
        }
    }

    pub fn buffer(&self, size: u64, flags: vk::MemoryPropertyFlags) -> Result<Buf<'_>> {
        use vk::BufferUsageFlags as B;
        // SAFETY: handles are owned by `Buf`, which cleans up on every path.
        unsafe {
            let mut b = Buf { g: self, buf: vk::Buffer::null(), mem: vk::DeviceMemory::null(), ptr: std::ptr::null_mut(), size, address: 0 };
            b.buf = self.d.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size)
                    .usage(B::STORAGE_BUFFER | B::UNIFORM_BUFFER | B::TRANSFER_SRC | B::TRANSFER_DST | B::SHADER_DEVICE_ADDRESS),
                None,
            )?;
            let req = self.d.get_buffer_memory_requirements(b.buf);
            let mut af = vk::MemoryAllocateFlagsInfo::default().flags(vk::MemoryAllocateFlags::DEVICE_ADDRESS);
            b.mem = self.d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(self.memory_type(req.memory_type_bits, flags)?)
                    .push_next(&mut af),
                None,
            )?;
            self.d.bind_buffer_memory(b.buf, b.mem, 0)?;
            b.address = self.address(b.buf);
            if flags.contains(vk::MemoryPropertyFlags::HOST_VISIBLE) {
                b.ptr = self.d.map_memory(b.mem, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?.cast();
            }
            Ok(b)
        }
    }

    pub fn address(&self, b: vk::Buffer) -> u64 {
        // SAFETY: a live buffer bound to memory with the address flag.
        unsafe { self.d.get_buffer_device_address(&vk::BufferDeviceAddressInfo::default().buffer(b)) }
    }

    /// First type with `flags`; plain card memory avoids the host-visible one.
    pub fn memory_type(&self, bits: u32, flags: vk::MemoryPropertyFlags) -> Result<u32> {
        use vk::MemoryPropertyFlags as M;
        let known = M::DEVICE_LOCAL | M::HOST_VISIBLE | M::HOST_COHERENT | M::HOST_CACHED;
        self.mem
            .memory_types_as_slice()
            .iter()
            .enumerate()
            .position(|(i, t)| bits & (1 << i) != 0 && t.property_flags & known == flags && (t.property_flags & !known).is_empty())
            .map(|i| i as u32)
            .with_context(|| format!("no memory type {flags:?}"))
    }

    pub fn barrier(&self, cmd: vk::CommandBuffer) {
        use vk::{AccessFlags2 as A, PipelineStageFlags2 as S};
        let all = A::MEMORY_READ | A::MEMORY_WRITE;
        let b = [vk::MemoryBarrier2::default()
            .src_stage_mask(S::ALL_COMMANDS)
            .src_access_mask(all)
            .dst_stage_mask(S::ALL_COMMANDS | S::HOST)
            .dst_access_mask(all | A::HOST_READ)];
        // SAFETY: a recording command buffer.
        unsafe { self.d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().memory_barriers(&b)) }
    }

    /// Records, submits and waits (10 s).
    pub fn run(&self, record: impl FnOnce(vk::CommandBuffer)) -> Result<()> {
        // SAFETY: the fence completes before the pool and fence go.
        unsafe {
            let d = &self.d;
            let pool = d.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(self.family), None)?;
            let cmd = d.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(pool).command_buffer_count(1))?[0];
            d.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
            record(cmd);
            self.barrier(cmd);
            d.end_command_buffer(cmd)?;
            let fence = d.create_fence(&vk::FenceCreateInfo::default(), None)?;
            d.queue_submit(self.queue, &[vk::SubmitInfo::default().command_buffers(&[cmd])], fence)?;
            if let Err(e) = d.wait_for_fences(&[fence], true, 10_000_000_000) {
                eprintln!("VK-02 fence failure (10 s deadline): {e:?}");
                std::process::exit(2);
            }
            d.destroy_fence(fence, None);
            d.destroy_command_pool(pool, None);
            Ok(())
        }
    }

    pub fn module(&self, bytes: &[u8]) -> Result<vk::ShaderModule> {
        let words = ash::util::read_spv(&mut std::io::Cursor::new(bytes))?;
        // SAFETY: valid SPIR-V (spirv-val in the scripts).
        Ok(unsafe { self.d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)? })
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: owners of device objects borrow `self` and are gone.
        unsafe {
            let _ = self.d.device_wait_idle();
            self.d.destroy_device(None);
            if let Some((u, m)) = &self.messenger {
                u.destroy_debug_utils_messenger(*m, None);
            }
            self.inst.destroy_instance(None);
        }
    }
}

pub struct Buf<'a> {
    g: &'a Gpu,
    pub buf: vk::Buffer,
    pub mem: vk::DeviceMemory,
    /// Null without a host mapping.
    pub ptr: *mut u8,
    pub size: u64,
    pub address: u64,
}

impl Buf<'_> {
    /// The mapping. The caller keeps GPU use of the bytes apart.
    pub fn bytes(&self) -> &mut [u8] {
        assert!(!self.ptr.is_null());
        // SAFETY: mapped for the buffer's life.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.size as usize) }
    }
    pub fn words(&self) -> &mut [u32] {
        assert!(!self.ptr.is_null());
        // SAFETY: as above; mappings are 64-byte aligned.
        unsafe { std::slice::from_raw_parts_mut(self.ptr.cast(), self.size as usize / 4) }
    }
}

impl Drop for Buf<'_> {
    fn drop(&mut self) {
        // SAFETY: the owner waited for the GPU.
        unsafe {
            self.g.d.destroy_buffer(self.buf, None);
            self.g.d.free_memory(self.mem, None);
        }
    }
}

/// A 2D colour image in card memory with its view.
pub struct Img<'a> {
    g: &'a Gpu,
    pub image: vk::Image,
    mem: vk::DeviceMemory,
    pub view: vk::ImageView,
    pub extent: vk::Extent2D,
}
impl Gpu {
    pub fn image(&self, format: vk::Format, extent: vk::Extent2D, usage: vk::ImageUsageFlags) -> Result<Img<'_>> {
        // SAFETY: owned by `Img` from the first handle on.
        unsafe {
            let mut i = Img { g: self, image: vk::Image::null(), mem: vk::DeviceMemory::null(), view: vk::ImageView::null(), extent };
            i.image = self.d.create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(extent.into())
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .usage(usage),
                None,
            )?;
            let req = self.d.get_image_memory_requirements(i.image);
            i.mem = self.d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(self.memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)?),
                None,
            )?;
            self.d.bind_image_memory(i.image, i.mem, 0)?;
            i.view = self.d.create_image_view(
                &vk::ImageViewCreateInfo::default().image(i.image).view_type(vk::ImageViewType::TYPE_2D).format(format).subresource_range(RANGE),
                None,
            )?;
            Ok(i)
        }
    }

    /// Full barrier with a layout change.
    pub fn layout(&self, cmd: vk::CommandBuffer, image: vk::Image, from: vk::ImageLayout, to: vk::ImageLayout) {
        use vk::{AccessFlags2 as A, PipelineStageFlags2 as S};
        let all = A::MEMORY_READ | A::MEMORY_WRITE;
        let b = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(S::ALL_COMMANDS)
            .src_access_mask(all)
            .dst_stage_mask(S::ALL_COMMANDS)
            .dst_access_mask(all)
            .old_layout(from)
            .new_layout(to)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(RANGE)];
        // SAFETY: a recording command buffer and a live image.
        unsafe { self.d.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&b)) }
    }

    /// Vertex and fragment stages, one colour target, no vertex input.
    pub fn raster(
        &self,
        stages: &[vk::PipelineShaderStageCreateInfo<'_>],
        layout: vk::PipelineLayout,
        format: vk::Format,
    ) -> Result<vk::Pipeline> {
        let formats = [format];
        let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
        let blend = [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA)];
        let (vi, ds) = (vk::PipelineVertexInputStateCreateInfo::default(), [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR]);
        let ia = vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let vp = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
        let rs = vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0);
        let ms = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let cb = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
        let dy = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&ds);
        let ci = vk::GraphicsPipelineCreateInfo::default()
            .stages(stages)
            .vertex_input_state(&vi)
            .input_assembly_state(&ia)
            .viewport_state(&vp)
            .rasterization_state(&rs)
            .multisample_state(&ms)
            .color_blend_state(&cb)
            .dynamic_state(&dy)
            .layout(layout)
            .push_next(&mut rendering);
        // SAFETY: descriptions outlive the call.
        Ok(unsafe { self.d.create_graphics_pipelines(vk::PipelineCache::null(), &[ci], None).map_err(|(_, e)| e)?[0] })
    }

    /// Clears `view` and draws three vertices over all of it.
    pub fn draw(&self, cmd: vk::CommandBuffer, view: vk::ImageView, extent: vk::Extent2D, clear: [f32; 4], pipe: vk::Pipeline) {
        let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
        let color = [vk::RenderingAttachmentInfo::default()
            .image_view(view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .clear_value(vk::ClearValue { color: vk::ClearColorValue { float32: clear } })];
        // SAFETY: recording; the view is in the attachment layout.
        unsafe {
            self.d.cmd_begin_rendering(cmd, &vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(&color));
            self.d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipe);
            let v = vk::Viewport { x: 0.0, y: 0.0, width: extent.width as f32, height: extent.height as f32, min_depth: 0.0, max_depth: 1.0 };
            self.d.cmd_set_viewport(cmd, 0, &[v]);
            self.d.cmd_set_scissor(cmd, 0, &[area]);
            self.d.cmd_draw(cmd, 3, 1, 0, 0);
            self.d.cmd_end_rendering(cmd);
        }
    }
}
pub const RANGE: vk::ImageSubresourceRange =
    vk::ImageSubresourceRange { aspect_mask: vk::ImageAspectFlags::COLOR, base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1 };
pub const LAYERS: vk::ImageSubresourceLayers =
    vk::ImageSubresourceLayers { aspect_mask: vk::ImageAspectFlags::COLOR, mip_level: 0, base_array_layer: 0, layer_count: 1 };
impl Drop for Img<'_> {
    fn drop(&mut self) {
        // SAFETY: the owner waited for the GPU.
        unsafe {
            self.g.d.destroy_image_view(self.view, None);
            self.g.d.destroy_image(self.image, None);
            self.g.d.free_memory(self.mem, None);
        }
    }
}
