//! VK-02 FSR on Vulkan: AMD's signed libraries, driven as HNTR drives them on
//! D3D12 (no replacement swapchain, one queue). Output against the exact picture.
use crate::gpu::{Buf, Gpu, Img, LAYERS};
use anyhow::{Context as _, Result, ensure};
use ash::vk;
use std::{ffi::c_void, ptr::null_mut};
use vk::{DescriptorType as T, Format as F, ImageLayout as L, ImageUsageFlags as U, MemoryPropertyFlags as M};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};

const OUT: vk::Extent2D = vk::Extent2D { width: 2560, height: 1440 };
const IN: vk::Extent2D = vk::Extent2D { width: 1707, height: 960 }; // Quality
const COMPUTE_READ: u32 = 1 << 2;
const UNORDERED: u32 = 1 << 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    kind: u64,
    next: *mut Header,
}
const fn head(kind: u64) -> Header {
    Header { kind, next: null_mut() }
}
#[repr(C)]
struct DeviceContext {
    device: vk::Device,
    phys: vk::PhysicalDevice,
    proc_addr: vk::PFN_vkGetDeviceProcAddr,
}
#[repr(C)]
struct Backend {
    header: Header,
    device: DeviceContext,
}
#[repr(C)]
struct Version {
    header: Header,
    version: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Description {
    kind: u32,
    format: u32,
    width: u32,
    height: u32,
    depth: u32,
    mips: u32,
    flags: u32,
    usage: u32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Resource {
    resource: *mut c_void,
    description: Description,
    state: u32,
}
impl Resource {
    const NONE: Resource =
        Resource { resource: null_mut(), description: Description { kind: 0, format: 0, width: 0, height: 0, depth: 0, mips: 0, flags: 0, usage: 0 }, state: 0 };
}
type Message = unsafe extern "C" fn(u32, *const u16);
#[repr(C)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    render: [u32; 2],
    output: [u32; 2],
    message: Option<Message>,
}
#[repr(C)]
struct DispatchUpscale {
    header: Header,
    list: vk::CommandBuffer,
    /// Colour, depth, motion, exposure, reactive, transparency, output.
    resources: [Resource; 7],
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    render: [u32; 2],
    output: [u32; 2],
    sharpen: bool,
    sharpness: f32,
    frame_ms: f32,
    pre_exposure: f32,
    reset: bool,
    near: f32,
    far: f32,
    fov: f32,
    meters: f32,
    flags: u32,
}
#[repr(C)]
struct CreateGeneration {
    header: Header,
    flags: u32,
    display: [u32; 2],
    render: [u32; 2],
    format: u32,
}
#[repr(C)]
struct Configure {
    header: Header,
    swapchain: *mut c_void,
    present: [*mut c_void; 2],
    generate: [*mut c_void; 2],
    enabled: bool,
    asynchronous: bool,
    hudless: Resource,
    flags: u32,
    only_generated: bool,
    rect: [i32; 4],
    frame: u64,
}
#[repr(C)]
struct Prepare {
    header: Header,
    frame: u64,
    flags: u32,
    list: vk::CommandBuffer,
    render: [u32; 2],
    jitter: [f32; 2],
    motion_scale: [f32; 2],
    frame_ms: f32,
    reset: bool,
    near: f32,
    far: f32,
    fov: f32,
    meters: f32,
    depth: Resource,
    motion: Resource,
    camera: [[f32; 3]; 4],
}
#[repr(C)]
struct Generate {
    header: Header,
    list: vk::CommandBuffer,
    picture: Resource,
    outputs: [Resource; 4],
    count: u32,
    reset: bool,
    transfer: u32,
    luminance: [f32; 2],
    rect: [i32; 4],
    frame: u64,
}
#[repr(C)]
struct Versions {
    header: Header,
    of: u64,
    device: *const DeviceContext,
    count: *mut u64,
    ids: *mut u64,
    names: *mut *const i8,
}
#[repr(C)]
struct JitterCount {
    header: Header,
    render: u32,
    output: u32,
    count: *mut i32,
}
#[repr(C)]
struct JitterAt {
    header: Header,
    index: i32,
    count: i32,
    x: *mut f32,
    y: *mut f32,
}
const _: () = {
    // The sizes HNTR's D3D12 binding checks (larp-gpu/src/fsr.rs).
    assert!(size_of::<Resource>() == 0x30);
    assert!(size_of::<CreateUpscale>() == 0x30);
    assert!(std::mem::offset_of!(DispatchUpscale, jitter) == 0x168);
    assert!(std::mem::offset_of!(DispatchUpscale, reset) == 0x198);
    assert!(size_of::<DispatchUpscale>() == 0x1B0);
};

type Ctx = *mut c_void;
struct Api {
    create: unsafe extern "C" fn(*mut Ctx, *mut Header, *const c_void) -> u32,
    destroy: unsafe extern "C" fn(*mut Ctx, *const c_void) -> u32,
    configure: unsafe extern "C" fn(*mut Ctx, *const Header) -> u32,
    query: unsafe extern "C" fn(*mut Ctx, *mut Header) -> u32,
    dispatch: unsafe extern "C" fn(*mut Ctx, *const Header) -> u32,
}
impl Api {
    fn load() -> Result<Api> {
        let path = std::fs::canonicalize("../tools/fsr-vk/amd_fidelityfx_loader_vk.dll").context("../tools/fsr-vk: AMD's Vulkan libraries")?;
        let wide: Vec<u16> = path.to_string_lossy().trim_start_matches(r"\\?\").encode_utf16().chain([0]).collect();
        // SAFETY: AMD's signed loader; the exports have the SDK's signatures.
        unsafe {
            let m = LoadLibraryExW(wide.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH);
            ensure!(!m.is_null(), "loading {}: {}", path.display(), std::io::Error::last_os_error());
            macro_rules! get {
                ($n:literal) => {
                    std::mem::transmute(GetProcAddress(m, $n.as_ptr().cast()).with_context(|| format!("no export {:?}", $n))?)
                };
            }
            Ok(Api {
                create: get!(c"ffxCreateContext"),
                destroy: get!(c"ffxDestroyContext"),
                configure: get!(c"ffxConfigure"),
                query: get!(c"ffxQuery"),
                dispatch: get!(c"ffxDispatch"),
            })
        }
    }
}
fn ok(what: &str, code: u32) -> Result<()> {
    ensure!(code == 0, "FSR {what}: code {code}");
    Ok(())
}
unsafe extern "C" fn said(kind: u32, text: *const u16) {
    // SAFETY: a terminated string, as the SDK says.
    let s = unsafe {
        let n = (0..4096).take_while(|&i| *text.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, n))
    };
    println!("FSR message {kind}: {s}");
}

fn resource(i: &Img<'_>, format: F, state: u32) -> Resource {
    let format = match format {
        F::R16G16B16A16_SFLOAT => 4,
        F::R8G8B8A8_UNORM => 10,
        F::R16G16_SFLOAT => 18,
        F::R32_SFLOAT => 28,
        _ => unreachable!(),
    };
    use ash::vk::Handle;
    Resource {
        resource: i.image.as_raw() as *mut c_void,
        description: Description { kind: 2, format, width: i.extent.width, height: i.extent.height, depth: 1, mips: 1, flags: 0, usage: UNORDERED },
        state,
    }
}

/// The analytic scene and what both tests share.
struct Scene<'a> {
    g: &'a Gpu,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pool: vk::DescriptorPool,
    pipe: vk::Pipeline,
    queries: vk::QueryPool,
    depth: Img<'a>,
    motion: Img<'a>,
    host: Buf<'a>,
}
#[derive(Clone, Copy)]
struct Shot {
    size: vk::Extent2D,
    jitter: [f32; 2],
    speed: [f32; 2],
    time: f32,
    side: u32,
    extras: bool,
}
const USE: U = U::from_raw(U::STORAGE.as_raw() | U::SAMPLED.as_raw() | U::TRANSFER_SRC.as_raw() | U::TRANSFER_DST.as_raw());

impl<'a> Scene<'a> {
    fn new(g: &'a Gpu) -> Result<Self> {
        let d = &g.d;
        let stage = vk::ShaderStageFlags::COMPUTE;
        // SAFETY: descriptions outlive the calls. The probe exits on error.
        unsafe {
            let b = [0, 1, 2].map(|n| vk::DescriptorSetLayoutBinding::default().binding(n).descriptor_type(T::STORAGE_IMAGE).descriptor_count(1).stage_flags(stage));
            let set_layout = d.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&b), None)?;
            let (sets, push) = ([set_layout], [vk::PushConstantRange::default().size(44).stage_flags(stage)]);
            let layout = d.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&sets).push_constant_ranges(&push), None)?;
            let sizes = [vk::DescriptorPoolSize { ty: T::STORAGE_IMAGE, descriptor_count: 48 }];
            let pool = d.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(16).pool_sizes(&sizes), None)?;
            let module = g.module(include_bytes!("../scene.spv"))?;
            let s = vk::PipelineShaderStageCreateInfo::default().stage(stage).module(module).name(c"main");
            let pipe = d
                .create_compute_pipelines(vk::PipelineCache::null(), &[vk::ComputePipelineCreateInfo::default().stage(s).layout(layout)], None)
                .map_err(|(_, e)| e)?[0];
            d.destroy_shader_module(module, None);
            let queries = d.create_query_pool(&vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::TIMESTAMP).query_count(2), None)?;
            let s = Scene {
                g,
                set_layout,
                layout,
                pool,
                pipe,
                queries,
                depth: g.image(F::R32_SFLOAT, IN, USE)?,
                motion: g.image(F::R16G16_SFLOAT, IN, USE)?,
                host: g.buffer(u64::from(OUT.width * OUT.height) * 8, M::HOST_VISIBLE | M::HOST_COHERENT | M::HOST_CACHED)?,
            };
            g.run(|cmd| {
                for i in [&s.depth, &s.motion] {
                    g.layout(cmd, i.image, L::UNDEFINED, L::SHADER_READ_ONLY_OPTIMAL);
                }
            })?;
            Ok(s)
        }
    }
    /// A set that writes the scene's colour to `colour`.
    fn set(&self, colour: &Img<'_>) -> Result<vk::DescriptorSet> {
        // SAFETY: the pool has room; no work is pending.
        unsafe {
            let layouts = [self.set_layout];
            let set = self.g.d.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(self.pool).set_layouts(&layouts))?[0];
            for (n, i) in [colour, &self.depth, &self.motion].into_iter().enumerate() {
                let info = [vk::DescriptorImageInfo::default().image_view(i.view).image_layout(L::GENERAL)];
                let w = vk::WriteDescriptorSet::default().dst_set(set).dst_binding(n as u32).descriptor_type(T::STORAGE_IMAGE).image_info(&info);
                self.g.d.update_descriptor_sets(&[w], &[]);
            }
            Ok(set)
        }
    }
    /// Draws the scene; its images go back to the state the libraries read.
    fn shoot(&self, cmd: vk::CommandBuffer, set: vk::DescriptorSet, colour: &Img<'_>, s: Shot) {
        let d = &self.g.d;
        let all = [colour, &self.depth, &self.motion];
        for i in all {
            self.g.layout(cmd, i.image, L::SHADER_READ_ONLY_OPTIMAL, L::GENERAL);
        }
        let mut p = Vec::with_capacity(44);
        for v in [
            s.size.width as f32, s.size.height as f32, OUT.width as f32, OUT.height as f32,
            s.jitter[0], s.jitter[1], s.speed[0], s.speed[1], s.time,
        ] {
            p.extend(v.to_le_bytes());
        }
        p.extend(s.side.to_le_bytes());
        p.extend(u32::from(s.extras).to_le_bytes());
        // SAFETY: recording.
        unsafe {
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipe);
            d.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[set], &[]);
            d.cmd_push_constants(cmd, self.layout, vk::ShaderStageFlags::COMPUTE, 0, &p);
            d.cmd_dispatch(cmd, s.size.width.div_ceil(8), s.size.height.div_ceil(8), 1);
        }
        for i in all {
            self.g.layout(cmd, i.image, L::GENERAL, L::SHADER_READ_ONLY_OPTIMAL);
        }
    }
    /// Runs `f` between two timestamps; milliseconds.
    fn timed(&self, before: impl FnOnce(vk::CommandBuffer), f: impl FnOnce(vk::CommandBuffer)) -> Result<f64> {
        let d = &self.g.d;
        // SAFETY: recording; `run` waits.
        unsafe {
            self.g.run(|cmd| {
                d.cmd_reset_query_pool(cmd, self.queries, 0, 2);
                before(cmd);
                self.g.barrier(cmd);
                d.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::ALL_COMMANDS, self.queries, 0);
                f(cmd);
                self.g.barrier(cmd);
                d.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::ALL_COMMANDS, self.queries, 1);
            })?;
            let mut t = [0u64; 2];
            d.get_query_pool_results(self.queries, 0, &mut t, vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WAIT)?;
            Ok((t[1] - t[0]) as f64 * self.g.tick.0 / 1e6)
        }
    }
    /// The picture as red, green, blue.
    fn read(&self, i: &Img<'_>, format: F, layout: L) -> Result<Vec<[f32; 3]>> {
        self.g.run(|cmd| {
            self.g.layout(cmd, i.image, layout, L::TRANSFER_SRC_OPTIMAL);
            let r = [vk::BufferImageCopy::default().image_subresource(LAYERS).image_extent(i.extent.into())];
            // SAFETY: recording; the buffer holds the largest image.
            unsafe { self.g.d.cmd_copy_image_to_buffer(cmd, i.image, L::TRANSFER_SRC_OPTIMAL, self.host.buf, &r) };
            self.g.layout(cmd, i.image, L::TRANSFER_SRC_OPTIMAL, layout);
        })?;
        let n = (i.extent.width * i.extent.height) as usize;
        Ok(if format == F::R8G8B8A8_UNORM {
            self.host.bytes().chunks_exact(4).take(n).map(|p| [0, 1, 2].map(|c| f32::from(p[c]) / 255.0)).collect()
        } else {
            self.host.bytes().chunks_exact(8).take(n).map(|p| [0, 2, 4].map(|c| half(u16::from_le_bytes([p[c], p[c + 1]])))).collect()
        })
    }
}
impl Drop for Scene<'_> {
    fn drop(&mut self) {
        // SAFETY: idle.
        unsafe {
            let d = &self.g.d;
            let _ = d.device_wait_idle();
            d.destroy_query_pool(self.queries, None);
            d.destroy_pipeline(self.pipe, None);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

fn half(h: u16) -> f32 {
    let (e, m) = (u32::from(h >> 10 & 31), u32::from(h & 1023));
    let v = match e {
        0 => m as f32 / 16_777_216.0,
        31 => return if m == 0 { f32::INFINITY } else { f32::NAN },
        _ => f32::from_bits((e + 112) << 23 | m << 13),
    };
    if h >> 15 != 0 { -v } else { v }
}
/// Likeness in decibels, 64 pixels along the edges left out.
fn psnr(a: &[[f32; 3]], b: &[[f32; 3]]) -> f64 {
    let (mut sum, mut n) = (0f64, 0u64);
    let w = OUT.width as usize;
    for y in 64..OUT.height as usize - 64 {
        for x in 64..w - 64 {
            for c in 0..3 {
                sum += f64::from(a[y * w + x][c] - b[y * w + x][c]).powi(2);
                n += 1;
            }
        }
    }
    -10.0 * (sum / n as f64).log10()
}
fn bilinear(p: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let (w, h) = (IN.width as usize, IN.height as usize);
    let at = |i: u32, from: u32, to: usize| {
        let v = ((i as f32 + 0.5) * to as f32 / from as f32 - 0.5).clamp(0.0, to as f32 - 1.0);
        (v as usize, (v as usize + 1).min(to - 1), v.fract())
    };
    (0..OUT.width * OUT.height)
        .map(|i| {
            let (x0, x1, fx) = at(i % OUT.width, OUT.width, w);
            let (y0, y1, fy) = at(i / OUT.width, OUT.height, h);
            [0, 1, 2].map(|c| {
                let row = |y: usize| p[y * w + x0][c] * (1.0 - fx) + p[y * w + x1][c] * fx;
                row(y0) * (1.0 - fy) + row(y1) * fy
            })
        })
        .collect()
}
fn save(name: &str, p: &[[f32; 3]]) -> Result<()> {
    std::fs::create_dir_all("target/fsr")?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(format!("target/fsr/{name}.png"))?), OUT.width, OUT.height);
    e.set_color(png::ColorType::Rgb);
    e.set_compression(png::Compression::Fast);
    let data: Vec<u8> = p.iter().flat_map(|c| c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
    e.write_header()?.write_image_data(&data)?;
    Ok(())
}
fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}
fn device(g: &Gpu) -> DeviceContext {
    DeviceContext { device: g.d.handle(), phys: g.phys, proc_addr: g.inst.fp_v1_0().get_device_proc_addr }
}

fn versions(api: &Api, g: &Gpu, name: &str, of: u64) -> Result<()> {
    let dev = device(g);
    let mut count = 0;
    let mut q = Versions { header: head(4), of, device: &dev, count: &mut count, ids: null_mut(), names: null_mut() };
    // SAFETY: arrays of the count the first call gives.
    unsafe {
        ok("versions", (api.query)(null_mut(), &mut q.header))?;
        ensure!(count > 0, "FSR offers no {name} on this card");
        let mut ids = vec![0; count as usize];
        let mut names = vec![std::ptr::null(); count as usize];
        (q.ids, q.names) = (ids.as_mut_ptr(), names.as_mut_ptr());
        ok("versions", (api.query)(null_mut(), &mut q.header))?;
        let names: Vec<_> = names.iter().map(|&n| std::ffi::CStr::from_ptr(n).to_string_lossy().into_owned()).collect();
        println!("FSR {name} offered: {names:?}");
    }
    Ok(())
}
/// A context with the Vulkan device and the version of the headers.
fn context(api: &Api, g: &Gpu, desc: &mut Header, version: (u64, u32)) -> Result<Ctx> {
    let mut version = Version { header: head(version.0), version: version.1 };
    let mut backend = Backend { header: Header { kind: 0x0100_0003, next: &mut version.header }, device: device(g) };
    desc.next = &mut backend.header;
    let mut ctx = null_mut();
    // SAFETY: a chain of live descriptions.
    ok("context", unsafe { (api.create)(&mut ctx, desc, std::ptr::null()) })?;
    #[repr(C)]
    struct Provider {
        header: Header,
        id: u64,
        name: *const i8,
    }
    let mut p = Provider { header: head(6), id: 0, name: std::ptr::null() };
    // SAFETY: a live context.
    unsafe {
        ok("provider", (api.query)(&mut ctx, &mut p.header))?;
        println!("FSR context runs version {}", std::ffi::CStr::from_ptr(p.name).to_string_lossy());
    }
    Ok(ctx)
}

fn upscale(api: &Api, s: &Scene<'_>, speed: [f32; 2]) -> Result<()> {
    let g = s.g;
    const HDR: F = F::R16G16B16A16_SFLOAT;
    let (colour, output, truth) = (g.image(HDR, IN, USE)?, g.image(HDR, OUT, USE)?, g.image(HDR, OUT, USE)?);
    g.run(|cmd| {
        g.layout(cmd, colour.image, L::UNDEFINED, L::SHADER_READ_ONLY_OPTIMAL);
        g.layout(cmd, truth.image, L::UNDEFINED, L::SHADER_READ_ONLY_OPTIMAL);
        g.layout(cmd, output.image, L::UNDEFINED, L::GENERAL);
    })?;
    let (to_colour, to_truth) = (s.set(&colour)?, s.set(&truth)?);
    let mut desc = CreateUpscale {
        header: head(0x1_0000),
        flags: 1 << 0 | 1 << 5, // high dynamic range, automatic exposure
        render: [IN.width, IN.height],
        output: [OUT.width, OUT.height],
        message: Some(said),
    };
    let mut ctx = context(api, g, &mut desc.header, (0x1_000b, 4 << 22 | 1 << 12 | 2))?;
    let mut count = 0;
    // SAFETY: a live context and output slots.
    ok("jitter count", unsafe { (api.query)(&mut ctx, &mut JitterCount { header: head(0x1_0004), render: IN.width, output: OUT.width, count: &mut count }.header) })?;
    let shot = |jitter, time, size, side, extras| Shot { size, jitter, speed, time, side, extras };
    let mut run = |sign: f32| -> Result<(Vec<[f32; 3]>, f64)> {
        let mut times = Vec::new();
        for f in 0..48 {
            let mut j = [0f32; 2];
            let mut q = JitterAt { header: head(0x1_0005), index: f, count, x: &mut j[0], y: &raw mut j[1] };
            // SAFETY: as above.
            ok("jitter", unsafe { (api.query)(&mut ctx, &mut q.header) })?;
            let mut result = 0;
            let ms = s.timed(
                |cmd| s.shoot(cmd, to_colour, &colour, shot(j.map(|v| v * sign), f as f32, IN, 1, true)),
                |cmd| {
                    let desc = DispatchUpscale {
                        header: head(0x1_0001),
                        list: cmd,
                        resources: [
                            resource(&colour, HDR, COMPUTE_READ),
                            resource(&s.depth, F::R32_SFLOAT, COMPUTE_READ),
                            resource(&s.motion, F::R16G16_SFLOAT, COMPUTE_READ),
                            Resource::NONE,
                            Resource::NONE,
                            Resource::NONE,
                            resource(&output, HDR, UNORDERED),
                        ],
                        jitter: j,
                        motion_scale: [IN.width as f32, IN.height as f32],
                        render: [IN.width, IN.height],
                        output: [OUT.width, OUT.height],
                        sharpen: false,
                        sharpness: 0.0,
                        frame_ms: 16.6,
                        pre_exposure: 1.0,
                        reset: f == 0,
                        near: 0.1,
                        far: 1000.0,
                        fov: 1.0,
                        meters: 1.0,
                        flags: 0,
                    };
                    // SAFETY: a live context, an open list and live images.
                    result = unsafe { (api.dispatch)(&mut ctx, &desc.header) };
                },
            )?;
            ok("upscale", result)?;
            times.push(ms);
        }
        Ok((s.read(&output, HDR, L::GENERAL)?, median(&mut times[16..])))
    };
    let (picture, ms) = run(1.0)?;
    let (wrong, _) = run(-1.0)?;
    g.run(|cmd| s.shoot(cmd, to_truth, &truth, shot([0.0; 2], 47.0, OUT, 8, false)))?;
    let truth = s.read(&truth, HDR, L::SHADER_READ_ONLY_OPTIMAL)?;
    g.run(|cmd| s.shoot(cmd, to_colour, &colour, shot([0.0; 2], 47.0, IN, 1, true)))?;
    let plain = bilinear(&s.read(&colour, HDR, L::SHADER_READ_ONLY_OPTIMAL)?);
    // SAFETY: idle.
    ok("destroy", unsafe { (api.destroy)(&mut ctx, std::ptr::null()) })?;
    let [fsr, wrong, plain_db] = [&picture, &wrong, &plain].map(|p| psnr(p, &truth));
    let name = if speed == [0.0; 2] { "still" } else { "moving" };
    println!(
        "FSR upscale, {name}: {}x{} to {}x{}: {fsr:.2} dB; bilinear {plain_db:.2} dB; control with the jitter reversed {wrong:.2} dB; {ms:.2} ms on the card",
        IN.width, IN.height, OUT.width, OUT.height
    );
    save(&format!("upscale-{name}"), &picture)?;
    ensure!(fsr > plain_db + 1.0, "FSR is no better than a bilinear stretch");
    ensure!(fsr > wrong, "the jitter's sign is wrong");
    Ok(())
}

fn generate(api: &Api, s: &Scene<'_>) -> Result<()> {
    let g = s.g;
    const SDR: F = F::R8G8B8A8_UNORM;
    const NO_SWAPCHAIN: u32 = 1 << 3;
    let speed = [9.0f32, 5.0];
    let (picture, middle, truth) = (g.image(SDR, OUT, USE)?, g.image(SDR, OUT, USE)?, g.image(SDR, OUT, USE)?);
    let small = g.image(F::R16G16B16A16_SFLOAT, IN, USE)?;
    g.run(|cmd| {
        for i in [&picture, &truth, &small] {
            g.layout(cmd, i.image, L::UNDEFINED, L::SHADER_READ_ONLY_OPTIMAL);
        }
        g.layout(cmd, middle.image, L::UNDEFINED, L::GENERAL);
    })?;
    let (to_picture, to_truth, to_small) = (s.set(&picture)?, s.set(&truth)?, s.set(&small)?);
    let mut desc =
        CreateGeneration { header: head(0x2_0001), flags: 0, display: [OUT.width, OUT.height], render: [IN.width, IN.height], format: 10 };
    let mut ctx = context(api, g, &mut desc.header, (0x2_000e, 4 << 22 | 2))?;
    let rect = [0, 0, OUT.width as i32, OUT.height as i32];
    let shot = |time, size, side, extras| Shot { size, jitter: [0.0; 2], speed, time, side, extras };
    let mut times = Vec::new();
    const FRAMES: u64 = 24;
    for f in 0..FRAMES {
        let reset = f == 0;
        let config = Configure {
            header: head(0x2_0002),
            swapchain: null_mut(),
            present: [null_mut(); 2],
            generate: [null_mut(); 2],
            enabled: true,
            asynchronous: false,
            hudless: Resource::NONE,
            flags: NO_SWAPCHAIN,
            only_generated: false,
            rect,
            frame: f + 1,
        };
        // SAFETY: a live context; no list is open.
        ok("configure", unsafe { (api.configure)(&mut ctx, &config.header) })?;
        let mut results = [0; 2];
        let ms = s.timed(
            |cmd| {
                s.shoot(cmd, to_small, &small, shot(f as f32, IN, 1, true)); // depth and motion
                s.shoot(cmd, to_picture, &picture, shot(f as f32, OUT, 4, false));
            },
            |cmd| {
                let prepare = Prepare {
                    header: head(0x2_000c),
                    frame: f + 1,
                    flags: NO_SWAPCHAIN,
                    list: cmd,
                    render: [IN.width, IN.height],
                    jitter: [0.0; 2],
                    motion_scale: [IN.width as f32, IN.height as f32],
                    frame_ms: 16.6,
                    reset,
                    near: 0.1,
                    far: 1000.0,
                    fov: 1.0,
                    meters: 1.0,
                    depth: resource(&s.depth, F::R32_SFLOAT, COMPUTE_READ),
                    motion: resource(&s.motion, F::R16G16_SFLOAT, COMPUTE_READ),
                    camera: [[0.0; 3], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
                };
                let generate = Generate {
                    header: head(0x2_0003),
                    list: cmd,
                    picture: resource(&picture, SDR, COMPUTE_READ),
                    outputs: [resource(&middle, SDR, UNORDERED), Resource::NONE, Resource::NONE, Resource::NONE],
                    count: 1,
                    reset,
                    transfer: 0,
                    luminance: [0.0, 1000.0],
                    rect,
                    frame: f + 1,
                };
                // SAFETY: a live context, an open list and live images.
                results = unsafe { [(api.dispatch)(&mut ctx, &prepare.header), (api.dispatch)(&mut ctx, &generate.header)] };
            },
        )?;
        ok("prepare", results[0])?;
        ok("generate", results[1])?;
        times.push(ms);
    }
    let made = s.read(&middle, SDR, L::GENERAL)?;
    let mut exact = |time: f32| -> Result<Vec<[f32; 3]>> {
        g.run(|cmd| s.shoot(cmd, to_truth, &truth, shot(time, OUT, 4, false)))?;
        s.read(&truth, SDR, L::SHADER_READ_ONLY_OPTIMAL)
    };
    let last = FRAMES as f32 - 1.0;
    let (between, before, now) = (exact(last - 0.5)?, exact(last - 1.0)?, exact(last)?);
    // SAFETY: idle.
    ok("destroy", unsafe { (api.destroy)(&mut ctx, std::ptr::null()) })?;
    let blend: Vec<_> = before.iter().zip(&now).map(|(a, b)| [0, 1, 2].map(|c| (a[c] + b[c]) / 2.0)).collect();
    let [fsr, mixed, stale] = [&made, &blend, &before].map(|p| psnr(p, &between));
    println!(
        "FSR generation, {}x{}, no replacement swapchain, one queue: {fsr:.2} dB to the exact middle; blend of both frames {mixed:.2} dB; last frame repeated {stale:.2} dB; {:.2} ms on the card",
        OUT.width, OUT.height, median(&mut times[8..])
    );
    save("generated", &made)?;
    save("generated-exact", &between)?;
    ensure!(fsr > mixed + 3.0 && fsr > stale + 3.0, "the generated frame is not the middle one");
    Ok(())
}

pub fn test(g: &Gpu) -> Result<()> {
    let api = Api::load()?;
    versions(&api, g, "upscaling", 0x1_0000)?;
    versions(&api, g, "frame generation", 0x2_0001)?;
    let s = Scene::new(g)?;
    upscale(&api, &s, [0.0; 2])?;
    upscale(&api, &s, [6.3, 2.7])?;
    generate(&api, &s)?;
    Ok(())
}
