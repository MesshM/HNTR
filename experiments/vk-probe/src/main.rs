mod dx;
mod fsr;
mod gpu;
mod guest;
mod memory;
mod present;
mod spirv;
use anyhow::{Context, Result, bail, ensure};
use ash::{Device, Entry, vk};
use std::{
    ffi::{CStr, c_void},
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
};
static ERRORS: AtomicUsize = AtomicUsize::new(0);
static WARNINGS: AtomicUsize = AtomicUsize::new(0);
unsafe extern "system" fn message(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _kind: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _: *mut c_void,
) -> vk::Bool32 {
    if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        ERRORS.fetch_add(1, SeqCst);
    } else {
        WARNINGS.fetch_add(1, SeqCst);
    }
    // The callback's data is live until it returns.
    if !data.is_null() && unsafe { !(*data).p_message.is_null() } {
        let text = unsafe { CStr::from_ptr((*data).p_message) }.to_string_lossy();
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "VK {severity:?}: {text}");
    }
    vk::FALSE
}
fn loader<T, E: std::fmt::Display>(v: std::result::Result<T, E>) -> Result<T> {
    v.map_err(|e| anyhow::anyhow!("Vulkan loader unavailable: {e}"))
}
fn eligible(luid: Option<[u8; 8]>, target: [u8; 8], api: u32, compute: bool) -> bool {
    luid == Some(target) && api >= vk::API_VERSION_1_3 && compute
}
fn reference(input: &[u32], n: u32) -> Vec<u32> {
    let mut out = input.to_vec();
    for i in 0..n {
        let x = &mut out[i as usize + 1];
        *x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ i.wrapping_mul(2654435761);
    }
    out
}
fn compare(label: &str, actual: &[u32], expected: &[u32]) -> Result<()> {
    ensure!(actual.len() == expected.len(), "{label} length mismatch");
    if let Some(i) = actual.iter().zip(expected).position(|(a, b)| a != b) {
        bail!(
            "{label} word {i}: got {}, expected {}",
            actual[i],
            expected[i]
        );
    }
    Ok(())
}
fn main() -> Result<()> {
    let what = std::env::args().nth(1).unwrap_or_default();
    let outcome = match what.as_str() {
        "" | "vk01" => probe(),
        "memory" => gpu::Gpu::open(true, &[], &[]).and_then(|g| {
            memory::test(&g.d, &g.mem, g.family)?;
            guest::test(&g)
        }),
        "spirv" => gpu::Gpu::open(true, &[], &[]).and_then(|g| spirv::test(&g)),
        "present" => gpu::Gpu::open(
            true,
            &[ash::khr::surface::NAME, ash::khr::win32_surface::NAME, ash::ext::swapchain_colorspace::NAME],
            &[ash::khr::swapchain::NAME],
        )
        .and_then(|g| present::test(&g)),
        "fsr" => gpu::Gpu::open_for(std::env::args().nth(2).as_deref() != Some("fast"), &[], &[], true).and_then(|g| fsr::test(&g)),
        "bench" => gpu::Gpu::open(false, &[], &[]).and_then(|g| guest::bench(&g)),
        other => bail!("unknown test {other}: vk01, memory, spirv, present, fsr, bench"),
    };
    let errors = ERRORS.load(SeqCst);
    println!(
        "Validation errors={errors} warnings={}",
        WARNINGS.load(SeqCst)
    );
    outcome?;
    ensure!(errors == 0, "validation errors");
    if !what.is_empty() && what != "vk01" {
        println!("PASS VK-02 {what}");
        return Ok(());
    }
    println!("PASS VK-01: 10 cases, 8580 transformed words per backend, copies and guards exact");
    Ok(())
}
fn probe() -> Result<()> {
    // Entrypoints remain valid until instance and device teardown.
    unsafe {
        let entry = loader(Entry::load())?;
        let api = entry
            .try_enumerate_instance_version()?
            .unwrap_or(vk::API_VERSION_1_0);
        ensure!(api >= vk::API_VERSION_1_3, "Vulkan 1.3 loader required");
        let layer = c"VK_LAYER_KHRONOS_validation";
        ensure!(
            entry
                .enumerate_instance_layer_properties()?
                .iter()
                .any(|l| l.layer_name_as_c_str() == Ok(layer)),
            "Khronos validation missing; run run.ps1"
        );
        let layers = [layer.as_ptr()];
        let exts = [ash::ext::debug_utils::NAME.as_ptr()];
        let app = vk::ApplicationInfo::default()
            .application_name(c"HNTR VK-01")
            .api_version(vk::API_VERSION_1_3);
        let mut debug = vk::DebugUtilsMessengerCreateInfoEXT::default()
            .message_severity(
                vk::DebugUtilsMessageSeverityFlagsEXT::WARNING
                    | vk::DebugUtilsMessageSeverityFlagsEXT::ERROR,
            )
            .message_type(
                vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                    | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                    | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
            )
            .pfn_user_callback(Some(message));
        let ci = vk::InstanceCreateInfo::default()
            .application_info(&app)
            .enabled_layer_names(&layers)
            .enabled_extension_names(&exts)
            .push_next(&mut debug);
        let inst = entry.create_instance(&ci, None)?;
        let utils = ash::ext::debug_utils::Instance::new(&entry, &inst);
        let result = (|| -> Result<()> {
            let cb = utils.create_debug_utils_messenger(&debug, None)?;
            let result = with_adapter(&inst);
            utils.destroy_debug_utils_messenger(cb, None);
            result
        })();
        inst.destroy_instance(None);
        result
    }
}
fn with_adapter(inst: &ash::Instance) -> Result<()> {
    let (dx, target) = dx::Dx::new()?;
    // Query before enabling any features. The shader uses only core integer operations.
    unsafe {
        for p in inst.enumerate_physical_devices()? {
            let mut id = vk::PhysicalDeviceIDProperties::default();
            let mut subgroup = vk::PhysicalDeviceSubgroupProperties::default();
            let mut props = vk::PhysicalDeviceProperties2::default()
                .push_next(&mut id)
                .push_next(&mut subgroup);
            inst.get_physical_device_properties2(p, &mut props);
            let prop = props.properties;
            let api = prop.api_version;
            let families = inst.get_physical_device_queue_family_properties(p);
            let family = families
                .iter()
                .position(|q| q.queue_count > 0 && q.queue_flags.contains(vk::QueueFlags::COMPUTE));
            let same = eligible(
                (id.device_luid_valid != 0).then_some(id.device_luid),
                target,
                api,
                family.is_some(),
            );
            let fmt = inst.get_physical_device_format_properties(p, vk::Format::R32_UINT);
            println!(
                "Vulkan {:?} API {}.{}.{} match={} subgroup={} stages={:?} R32_UINT optimal={:?}",
                prop.device_name_as_c_str()?,
                vk::api_version_major(api),
                vk::api_version_minor(api),
                vk::api_version_patch(api),
                same,
                subgroup.subgroup_size,
                subgroup.supported_stages,
                fmt.optimal_tiling_features
            );
            for (i, q) in families.iter().enumerate() {
                println!("family {i}: {:?} count={}", q.queue_flags, q.queue_count);
            }
            if !same {
                continue;
            }
            let index = family.context("compute queue")? as u32;
            let qs = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(index)
                .queue_priorities(&[1.0])];
            let d = inst.create_device(
                p,
                &vk::DeviceCreateInfo::default().queue_create_infos(&qs),
                None,
            )?;
            println!(
                "Requested/effective Vulkan 1.3 core, validation enabled, no optional device features; queue {index}:0, DXGI LUID matched; D3D12 FL12_0 requested"
            );
            let mem = inst.get_physical_device_memory_properties(p);
            let result = (|| -> Result<()> {
                for pass in 0..2u32 {
                    for n in [1u32, 63, 64, 65, 4097] {
                        let mut input: Vec<u32> = (0..n + 65)
                            .map(|i| i.wrapping_mul(0x9e3779b9) ^ pass.wrapping_mul(0x1234567))
                            .collect();
                        input[0] = 0xfeedface;
                        input[n as usize + 1..].fill(0xdeadbeef);
                        let expected = reference(&input, n);
                        let dxout = dx.run(&input, n)?;
                        compare("D3D12 vs CPU", &dxout, &expected)?;
                        let out = compute(&d, &mem, index, &input, n)?;
                        compare("Vulkan vs CPU", &out, &expected)?;
                        compare("Vulkan vs D3D12", &out, &dxout)?;
                        println!("pass={} n={n} copy+compute+65 guard words OK", pass + 1);
                    }
                }
                Ok(())
            })();
            d.destroy_device(None);
            return result;
        }
    }
    bail!("No Vulkan 1.3 compute device matching DXGI LUID")
}
// One short-lived resource scope per case. Unwind partial creation in reverse order.
#[derive(Default)]
struct Scope<'a>(Vec<Box<dyn FnOnce() + 'a>>);
impl Drop for Scope<'_> {
    fn drop(&mut self) {
        while let Some(f) = self.0.pop() {
            f()
        }
    }
}
fn buffer<'a>(
    d: &'a Device,
    g: &mut Scope<'a>,
    mem: &vk::PhysicalDeviceMemoryProperties,
    size: u64,
    usage: vk::BufferUsageFlags,
    flags: vk::MemoryPropertyFlags,
) -> Result<(vk::Buffer, vk::DeviceMemory)> {
    unsafe {
        let b = d.create_buffer(
            &vk::BufferCreateInfo::default()
                .size(size)
                .usage(usage)
                .sharing_mode(vk::SharingMode::EXCLUSIVE),
            None,
        )?;
        let pos = g.0.len();
        g.0.push(Box::new(move || d.destroy_buffer(b, None)));
        let req = d.get_buffer_memory_requirements(b);
        let ty = mem
            .memory_types_as_slice()
            .iter()
            .enumerate()
            .position(|(i, t)| {
                req.memory_type_bits & (1 << i) != 0 && t.property_flags.contains(flags)
            })
            .context("no compatible memory type")?;
        let m = d.allocate_memory(
            &vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .memory_type_index(ty as u32),
            None,
        )?;
        g.0.insert(pos, Box::new(move || d.free_memory(m, None)));
        d.bind_buffer_memory(b, m, 0)?;
        Ok((b, m))
    }
}
fn compute(
    d: &Device,
    mem: &vk::PhysicalDeviceMemoryProperties,
    family: u32,
    input: &[u32],
    n: u32,
) -> Result<Vec<u32>> {
    use vk::{
        AccessFlags as A, BufferUsageFlags as B, MemoryPropertyFlags as M, PipelineStageFlags as S,
    };
    ensure!(
        n > 0 && n.div_ceil(64) <= 65535 && input.len() >= n as usize + 2,
        "bad dispatch or missing guards"
    );
    let size = std::mem::size_of_val(input) as u64;
    let mut g = Scope::default();
    // Coherent staging, separate readback regions for the raw copy and transformed output.
    // The fence completes before any object is destroyed or any result is read.
    unsafe {
        let host = M::HOST_VISIBLE | M::HOST_COHERENT;
        let (src, up) = buffer(d, &mut g, mem, size, B::TRANSFER_SRC, host)?;
        let (dst, down) = buffer(d, &mut g, mem, size * 2, B::TRANSFER_DST, host)?;
        let (gpu, _) = buffer(
            d,
            &mut g,
            mem,
            size,
            B::STORAGE_BUFFER | B::TRANSFER_SRC | B::TRANSFER_DST,
            M::DEVICE_LOCAL,
        )?;
        let ptr = d.map_memory(up, 0, size, vk::MemoryMapFlags::empty())?;
        std::ptr::copy_nonoverlapping(input.as_ptr(), ptr.cast(), input.len());
        d.unmap_memory(up);
        macro_rules! own {
            ($create:expr,$destroy:ident) => {{
                let h = $create?;
                g.0.push(Box::new(move || d.$destroy(h, None)));
                h
            }};
        }
        let stage = vk::ShaderStageFlags::COMPUTE;
        let ty = vk::DescriptorType::STORAGE_BUFFER;
        let binding = [vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(ty)
            .descriptor_count(1)
            .stage_flags(stage)];
        let sl = own!(
            d.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding),
                None
            ),
            destroy_descriptor_set_layout
        );
        let layouts = [sl];
        let ranges = [vk::PushConstantRange::default().size(4).stage_flags(stage)];
        let layout = own!(
            d.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&layouts)
                    .push_constant_ranges(&ranges),
                None
            ),
            destroy_pipeline_layout
        );
        let sizes = [vk::DescriptorPoolSize {
            ty,
            descriptor_count: 1,
        }];
        let pool = own!(
            d.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None
            ),
            destroy_descriptor_pool
        );
        let set = d.allocate_descriptor_sets(
            &vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(pool)
                .set_layouts(&layouts),
        )?[0];
        let info = [vk::DescriptorBufferInfo::default().buffer(gpu).range(size)];
        d.update_descriptor_sets(
            &[vk::WriteDescriptorSet::default()
                .dst_set(set)
                .descriptor_type(ty)
                .buffer_info(&info)],
            &[],
        );
        let words =
            ash::util::read_spv(&mut std::io::Cursor::new(include_bytes!("../kernel.spv")))?;
        let shader = own!(
            d.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None),
            destroy_shader_module
        );
        let shader_stage = vk::PipelineShaderStageCreateInfo::default()
            .module(shader)
            .stage(stage)
            .name(c"main");
        let desc = [vk::ComputePipelineCreateInfo::default()
            .stage(shader_stage)
            .layout(layout)];
        let pipe = d
            .create_compute_pipelines(vk::PipelineCache::null(), &desc, None)
            .map_err(|(_, e)| e)?[0];
        g.0.push(Box::new(move || d.destroy_pipeline(pipe, None)));
        let cp = own!(
            d.create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(family),
                None
            ),
            destroy_command_pool
        );
        let cmd = d.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default()
                .command_pool(cp)
                .command_buffer_count(1),
        )?[0];
        let fence = own!(
            d.create_fence(&vk::FenceCreateInfo::default(), None),
            destroy_fence
        );
        d.begin_command_buffer(
            cmd,
            &vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
        )?;
        let barrier = |from, to, a, b| {
            d.cmd_pipeline_barrier(
                cmd,
                from,
                to,
                vk::DependencyFlags::empty(),
                &[vk::MemoryBarrier::default()
                    .src_access_mask(a)
                    .dst_access_mask(b)],
                &[],
                &[],
            )
        };
        let copy = vk::BufferCopy::default().size(size);
        d.cmd_copy_buffer(cmd, src, gpu, &[copy]);
        barrier(
            S::TRANSFER,
            S::TRANSFER,
            A::TRANSFER_WRITE,
            A::TRANSFER_READ,
        );
        d.cmd_copy_buffer(cmd, gpu, dst, &[copy]);
        barrier(
            S::TRANSFER,
            S::COMPUTE_SHADER,
            A::TRANSFER_WRITE | A::TRANSFER_READ,
            A::SHADER_READ | A::SHADER_WRITE,
        );
        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipe);
        d.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, layout, 0, &[set], &[]);
        d.cmd_push_constants(cmd, layout, stage, 0, &n.to_ne_bytes());
        d.cmd_dispatch(cmd, n.div_ceil(64), 1, 1);
        barrier(
            S::COMPUTE_SHADER,
            S::TRANSFER,
            A::SHADER_WRITE,
            A::TRANSFER_READ,
        );
        d.cmd_copy_buffer(cmd, gpu, dst, &[copy.dst_offset(size)]);
        barrier(S::TRANSFER, S::HOST, A::TRANSFER_WRITE, A::HOST_READ);
        d.end_command_buffer(cmd)?;
        let queue = d.get_device_queue(family, 0);
        d.queue_submit(
            queue,
            &[vk::SubmitInfo::default().command_buffers(&[cmd])],
            fence,
        )?;
        if let Err(e) = d.wait_for_fences(&[fence], true, 10_000_000_000) {
            // This standalone process must never free in-flight resources on a hung queue.
            eprintln!("Vulkan fence failure (10 s deadline): {e:?}");
            std::process::exit(2);
        }
        let ptr = d.map_memory(down, 0, size * 2, vk::MemoryMapFlags::empty())?;
        let read = std::slice::from_raw_parts(ptr.cast::<u32>(), input.len() * 2).to_vec();
        d.unmap_memory(down);
        let (raw, result) = read.split_at(input.len());
        compare("Vulkan copy", raw, input)?;
        Ok(result.to_vec())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_loader() {
        assert!(
            loader::<(), _>(Err("missing"))
                .unwrap_err()
                .to_string()
                .contains("loader")
        );
    }
    #[test]
    fn reject_wrong_adapter_or_api() {
        let id = [1; 8];
        assert!(eligible(Some(id), id, vk::API_VERSION_1_3, true));
        assert!(!eligible(Some([0; 8]), id, vk::API_VERSION_1_3, true));
        assert!(!eligible(None, id, vk::API_VERSION_1_3, true));
        assert!(!eligible(Some(id), id, vk::API_VERSION_1_2, true));
        assert!(!eligible(Some(id), id, vk::API_VERSION_1_3, false));
    }
    #[test]
    fn guards_and_overflow() {
        let mut expected = reference(&[123, u32::MAX, 456], 1);
        assert_eq!(expected, [123, 1012239698, 456]);
        expected[2] = 0;
        assert!(compare("guard", &expected, &[123, 1012239698, 456]).is_err());
    }
}
