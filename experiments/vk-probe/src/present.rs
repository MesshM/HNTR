//! VK-02 presentation: a Win32 window, a synthetic triangle, and the picture
//! read back from the swapchain image after every change of the window.
use crate::gpu::{Buf, Gpu, LAYERS};
use anyhow::{Context, Result, bail, ensure};
use ash::{khr, vk};
use std::ptr::{null, null_mut};
use vk::{ImageLayout as L, ImageUsageFlags as U, MemoryPropertyFlags as M};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow},
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

const CLEAR: [f32; 4] = [0.0625, 0.125, 0.25, 1.0];
const CORNERS: [[f64; 2]; 3] = [[0.0, -0.8], [-0.8, 0.8], [0.8, 0.8]];
const COLOURS: [[f64; 3]; 3] = [[0.1, 0.95, 0.85], [0.22, 0.20, 0.95], [1.0, 0.25, 0.12]];
const QUIET: u32 = SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;

struct Window(HWND);
unsafe extern "system" fn procedure(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if m == WM_CLOSE {
        return 0; // the test ends by itself
    }
    // SAFETY: the arguments the system gave.
    unsafe { DefWindowProcW(w, m, a, b) }
}
impl Window {
    fn new() -> Result<Window> {
        // SAFETY: plain Win32 calls; the class name is static.
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let class = windows_sys::w!("hntr-vk-probe");
            let instance = GetModuleHandleW(null());
            let c = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: instance, lpszClassName: class, ..std::mem::zeroed() };
            ensure!(RegisterClassW(&c) != 0, "RegisterClassW");
            let w = CreateWindowExW(
                WS_EX_NOACTIVATE,
                class,
                windows_sys::w!("HNTR VK-02"),
                WS_OVERLAPPEDWINDOW,
                120,
                120,
                960,
                540,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            ensure!(!w.is_null(), "CreateWindowExW");
            ShowWindow(w, SW_SHOWNOACTIVATE);
            Ok(Window(w))
        }
    }
    fn pump(&self) {
        // SAFETY: messages of this thread.
        unsafe {
            let mut m = std::mem::zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
    /// Client area of that size, as a normal window.
    fn windowed(&self, width: i32, height: i32) {
        // SAFETY: a live window.
        unsafe {
            SetWindowLongPtrW(self.0, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE) as isize);
            let mut r = RECT { left: 0, top: 0, right: width, bottom: height };
            AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, 0, WS_EX_NOACTIVATE, GetDpiForWindow(self.0));
            SetWindowPos(self.0, null_mut(), 120, 120, r.right - r.left, r.bottom - r.top, QUIET);
        }
        self.pump();
    }
    /// Borderless over the whole monitor; its size.
    fn fullscreen(&self) -> (u32, u32) {
        // SAFETY: a live window.
        unsafe {
            let mut i: MONITORINFOEXW = std::mem::zeroed();
            i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            GetMonitorInfoW(MonitorFromWindow(self.0, MONITOR_DEFAULTTONEAREST), (&raw mut i).cast());
            let r = i.monitorInfo.rcMonitor;
            println!("borderless over {}", String::from_utf16_lossy(&i.szDevice).trim_end_matches('\0'));
            SetWindowLongPtrW(self.0, GWL_STYLE, (WS_POPUP | WS_VISIBLE) as isize);
            SetWindowPos(self.0, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, QUIET);
            self.pump();
            ((r.right - r.left) as u32, (r.bottom - r.top) as u32)
        }
    }
    fn show(&self, how: SHOW_WINDOW_CMD) {
        // SAFETY: a live window.
        unsafe { ShowWindow(self.0, how) };
        self.pump();
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: created by this thread.
        unsafe { DestroyWindow(self.0) };
    }
}

struct Frame {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    acquired: vk::Semaphore,
}
struct Chain {
    handle: vk::SwapchainKHR,
    images: Vec<(vk::Image, vk::ImageView, vk::Semaphore)>,
    extent: vk::Extent2D,
    format: vk::SurfaceFormatKHR,
}
struct Screen<'a> {
    g: &'a Gpu,
    window: Window,
    surfaces: khr::surface::Instance,
    swapchains: khr::swapchain::Device,
    surface: vk::SurfaceKHR,
    chain: Option<Chain>,
    layout: vk::PipelineLayout,
    /// SDR and HDR10.
    pipes: [vk::Pipeline; 2],
    formats: [vk::SurfaceFormatKHR; 2],
    frames: Vec<Frame>,
    turn: usize,
    made: u32,
    shown: u32,
}

/// Drawn, or nothing to draw on (minimized), or the chain must be made again.
#[derive(PartialEq, Debug)]
enum Drew {
    Yes,
    Stale(&'static str),
}

impl<'a> Screen<'a> {
    fn new(g: &'a Gpu) -> Result<Self> {
        let window = Window::new()?;
        let d = &g.d;
        let surfaces = khr::surface::Instance::new(&g.entry, &g.inst);
        // SAFETY: live handles; descriptions outlive the calls. The probe exits on error.
        unsafe {
            let ci = vk::Win32SurfaceCreateInfoKHR::default().hinstance(GetModuleHandleW(null()) as _).hwnd(window.0 as _);
            let surface = khr::win32_surface::Instance::new(&g.entry, &g.inst).create_win32_surface(&ci, None)?;
            ensure!(surfaces.get_physical_device_surface_support(g.phys, g.family, surface)?, "the queue cannot present");
            let have = surfaces.get_physical_device_surface_formats(g.phys, surface)?;
            let pick = |formats: &[vk::Format], space| {
                formats.iter().map(|&format| vk::SurfaceFormatKHR { format, color_space: space }).find(|f| have.contains(f))
            };
            use vk::{ColorSpaceKHR as C, Format as F};
            let sdr = pick(&[F::B8G8R8A8_UNORM, F::R8G8B8A8_UNORM], C::SRGB_NONLINEAR).context("no 8-bit SDR surface format")?;
            let hdr = pick(&[F::A2B10G10R10_UNORM_PACK32, F::A2R10G10B10_UNORM_PACK32], C::HDR10_ST2084_EXT).context("no HDR10 surface format")?;
            println!("Surface formats: {}, SDR {:?}, HDR10 {:?}", have.len(), sdr.format, hdr.format);
            let layout = d.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default(), None)?;
            let vs = g.module(include_bytes!("../vs.spv"))?;
            let ps = [g.module(include_bytes!("../ps.spv"))?, g.module(include_bytes!("../hdr.spv"))?];
            let stage = |s, m, n| vk::PipelineShaderStageCreateInfo::default().stage(s).module(m).name(n);
            let pipe = |m, f: vk::SurfaceFormatKHR| {
                g.raster(&[stage(vk::ShaderStageFlags::VERTEX, vs, c"vs"), stage(vk::ShaderStageFlags::FRAGMENT, m, c"ps")], layout, f.format)
            };
            let pipes = [pipe(ps[0], sdr)?, pipe(ps[1], hdr)?];
            for m in [vs, ps[0], ps[1]] {
                d.destroy_shader_module(m, None);
            }
            let frames = (0..2)
                .map(|_| {
                    let pool = d.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(g.family), None)?;
                    Ok(Frame {
                        pool,
                        cmd: d.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(pool).command_buffer_count(1))?[0],
                        fence: d.create_fence(&vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED), None)?,
                        acquired: d.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?,
                    })
                })
                .collect::<Result<_>>()?;
            Ok(Screen {
                swapchains: khr::swapchain::Device::new(&g.inst, d),
                g,
                window,
                surfaces,
                surface,
                chain: None,
                layout,
                pipes,
                formats: [sdr, hdr],
                frames,
                turn: 0,
                made: 0,
                shown: 0,
            })
        }
    }

    /// A new chain for the window as it is. False: no area (minimized).
    fn remake(&mut self, hdr: bool) -> Result<bool> {
        // SAFETY: the device is idle before the old chain goes.
        unsafe {
            let caps = self.surfaces.get_physical_device_surface_capabilities(self.g.phys, self.surface)?;
            let extent = caps.current_extent;
            if extent.width == 0 || extent.height == 0 {
                return Ok(false);
            }
            ensure!(caps.supported_usage_flags.contains(U::TRANSFER_SRC), "swapchain images cannot be read back");
            self.g.d.device_wait_idle()?;
            let format = self.formats[usize::from(hdr)];
            let most = if caps.max_image_count == 0 { u32::MAX } else { caps.max_image_count };
            let handle = self.swapchains.create_swapchain(
                &vk::SwapchainCreateInfoKHR::default()
                    .surface(self.surface)
                    .min_image_count((caps.min_image_count + 1).min(most))
                    .image_format(format.format)
                    .image_color_space(format.color_space)
                    .image_extent(extent)
                    .image_array_layers(1)
                    .image_usage(U::COLOR_ATTACHMENT | U::TRANSFER_SRC)
                    .pre_transform(caps.current_transform)
                    .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                    .present_mode(vk::PresentModeKHR::FIFO)
                    .clipped(false)
                    .old_swapchain(self.chain.as_ref().map_or(vk::SwapchainKHR::null(), |c| c.handle)),
                None,
            )?;
            self.drop_chain();
            let images = self
                .swapchains
                .get_swapchain_images(handle)?
                .into_iter()
                .map(|image| {
                    let vi = vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(format.format)
                        .subresource_range(crate::gpu::RANGE);
                    Ok((image, self.g.d.create_image_view(&vi, None)?, self.g.d.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?))
                })
                .collect::<Result<_>>()?;
            self.chain = Some(Chain { handle, images, extent, format });
            self.made += 1;
            Ok(true)
        }
    }
    fn drop_chain(&mut self) {
        if let Some(c) = self.chain.take() {
            // SAFETY: idle.
            unsafe {
                for (_, view, done) in c.images {
                    self.g.d.destroy_image_view(view, None);
                    self.g.d.destroy_semaphore(done, None);
                }
                self.swapchains.destroy_swapchain(c.handle, None);
            }
        }
    }

    /// Draws and presents; with `into`, also copies the picture there.
    fn draw(&mut self, into: Option<&Buf<'_>>) -> Result<Drew> {
        self.window.pump();
        let d = &self.g.d;
        let c = self.chain.as_ref().context("no swapchain")?;
        let f = &self.frames[self.turn];
        self.turn = (self.turn + 1) % self.frames.len();
        // SAFETY: the frame's fence passed before its commands are recorded again.
        unsafe {
            d.wait_for_fences(&[f.fence], true, 10_000_000_000).context("frame fence")?;
            let index = match self.swapchains.acquire_next_image(c.handle, 5_000_000_000, f.acquired, vk::Fence::null()) {
                Ok((i, _)) => i, // a suboptimal image is still drawn and presented
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => return Ok(Drew::Stale("acquire")),
                Err(e) => bail!("acquire: {e:?}"),
            };
            d.reset_fences(&[f.fence])?;
            d.reset_command_pool(f.pool, vk::CommandPoolResetFlags::empty())?;
            let (image, view, done) = c.images[index as usize];
            d.begin_command_buffer(f.cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
            self.g.layout(f.cmd, image, L::UNDEFINED, L::COLOR_ATTACHMENT_OPTIMAL);
            let hdr = c.format == self.formats[1];
            self.g.draw(f.cmd, view, c.extent, CLEAR, self.pipes[usize::from(hdr)]);
            if let Some(buf) = into {
                self.g.layout(f.cmd, image, L::COLOR_ATTACHMENT_OPTIMAL, L::TRANSFER_SRC_OPTIMAL);
                let r = [vk::BufferImageCopy::default().image_subresource(LAYERS).image_extent(c.extent.into())];
                d.cmd_copy_image_to_buffer(f.cmd, image, L::TRANSFER_SRC_OPTIMAL, buf.buf, &r);
                self.g.barrier(f.cmd);
                self.g.layout(f.cmd, image, L::TRANSFER_SRC_OPTIMAL, L::PRESENT_SRC_KHR);
            } else {
                self.g.layout(f.cmd, image, L::COLOR_ATTACHMENT_OPTIMAL, L::PRESENT_SRC_KHR);
            }
            d.end_command_buffer(f.cmd)?;
            let submit = vk::SubmitInfo::default()
                .command_buffers(std::slice::from_ref(&f.cmd))
                .wait_semaphores(std::slice::from_ref(&f.acquired))
                .wait_dst_stage_mask(&[vk::PipelineStageFlags::ALL_COMMANDS])
                .signal_semaphores(std::slice::from_ref(&done));
            d.queue_submit(self.g.queue, &[submit], f.fence)?;
            if into.is_some() {
                d.wait_for_fences(&[f.fence], true, 10_000_000_000).context("capture fence")?;
            }
            let (chains, indices, waits) = ([c.handle], [index], [done]);
            let pi = vk::PresentInfoKHR::default().swapchains(&chains).image_indices(&indices).wait_semaphores(&waits);
            match self.swapchains.queue_present(self.g.queue, &pi) {
                Ok(suboptimal) => {
                    self.shown += 1;
                    Ok(if suboptimal { Drew::Stale("present, suboptimal") } else { Drew::Yes })
                }
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(Drew::Stale("present")),
                Err(e) => bail!("present: {e:?}"),
            }
        }
    }

    /// Makes the chain again, presents some frames and checks one picture.
    fn check(&mut self, name: &str, hdr: bool, expected: Option<(u32, u32)>) -> Result<()> {
        ensure!(self.remake(hdr)?, "{name}: the window has no area");
        for _ in 0..20 {
            self.draw(None)?;
        }
        let e = self.chain.as_ref().unwrap().extent;
        if let Some(size) = expected {
            ensure!((e.width, e.height) == size, "{name}: surface {e:?}, expected {size:?}");
        }
        let buf = self.g.buffer(u64::from(e.width * e.height * 4), M::HOST_VISIBLE | M::HOST_COHERENT | M::HOST_CACHED)?;
        let drew = self.draw(Some(&buf))?;
        ensure!(drew == Drew::Yes, "{name}: capture not presented: {drew:?}");
        let format = self.chain.as_ref().unwrap().format.format;
        let (inside, worst) = verify(buf.words(), e, format).with_context(|| name.to_string())?;
        save(name, buf.words(), e, format)?;
        println!("{name}: {}x{} {format:?}, {inside} triangle pixels, largest difference {worst:.2} steps, presented", e.width, e.height);
        Ok(())
    }
}
impl Drop for Screen<'_> {
    fn drop(&mut self) {
        // SAFETY: idle before anything goes; the window goes last.
        unsafe {
            let _ = self.g.d.device_wait_idle();
            self.drop_chain();
            for f in &self.frames {
                self.g.d.destroy_command_pool(f.pool, None);
                self.g.d.destroy_fence(f.fence, None);
                self.g.d.destroy_semaphore(f.acquired, None);
            }
            for p in self.pipes {
                self.g.d.destroy_pipeline(p, None);
            }
            self.g.d.destroy_pipeline_layout(self.layout, None);
            self.surfaces.destroy_surface(self.surface, None);
        }
    }
}

/// Red, green, blue in steps, and the number of steps.
fn channels(w: u32, format: vk::Format) -> ([u32; 3], f64) {
    use vk::Format as F;
    let (a, b, c) = match format {
        F::A2B10G10R10_UNORM_PACK32 | F::A2R10G10B10_UNORM_PACK32 => (w & 1023, w >> 10 & 1023, w >> 20 & 1023),
        _ => (w & 255, w >> 8 & 255, w >> 16 & 255),
    };
    let rgb = if matches!(format, F::B8G8R8A8_UNORM | F::A2R10G10B10_UNORM_PACK32) { [c, b, a] } else { [a, b, c] };
    (rgb, if matches!(format, F::A2B10G10R10_UNORM_PACK32 | F::A2R10G10B10_UNORM_PACK32) { 1023.0 } else { 255.0 })
}

/// ST 2084 of `v` hundred nits.
fn pq(v: f64) -> f64 {
    let p = (v.clamp(0.0, 1.0) * 0.01).powf(2610.0 / 16384.0);
    ((3424.0 / 4096.0 + 2413.0 / 128.0 * p) / (1.0 + 2392.0 / 128.0 * p)).powf(2523.0 / 32.0)
}

/// Every pixel against the triangle computed here; a border of 1.5 pixels
/// along the edges is left out. Two steps of the format are allowed.
fn verify(words: &[u32], e: vk::Extent2D, format: vk::Format) -> Result<(usize, f64)> {
    let size = [f64::from(e.width), f64::from(e.height)];
    let p = CORNERS.map(|c| [(c[0] + 1.0) / 2.0 * size[0], (c[1] + 1.0) / 2.0 * size[1]]);
    let edge = |a: [f64; 2], b: [f64; 2], x: f64, y: f64| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
    let area = edge(p[0], p[1], p[2][0], p[2][1]);
    let (mut inside, mut outside, mut worst) = (0, 0, 0f64);
    for (i, &w) in words.iter().enumerate() {
        let (x, y) = ((i as u32 % e.width) as f64 + 0.5, (i as u32 / e.width) as f64 + 0.5);
        let mut share = [0.0; 3];
        let mut distance = f64::MAX;
        for k in 0..3 {
            let (a, b) = (p[(k + 1) % 3], p[(k + 2) % 3]);
            let v = edge(a, b, x, y) * area.signum();
            share[k] = v / area.abs();
            distance = distance.min(v / (b[0] - a[0]).hypot(b[1] - a[1]));
        }
        if distance.abs() < 1.5 {
            continue;
        }
        let (got, steps) = channels(w, format);
        for (c, &g) in got.iter().enumerate() {
            let want = if distance > 0.0 {
                let v: f64 = (0..3).map(|k| share[k] * COLOURS[k][c]).sum();
                if steps > 255.0 { pq(v) } else { v }
            } else {
                f64::from(CLEAR[c])
            };
            let off = (f64::from(g) - want * steps).abs();
            ensure!(off <= 2.0, "pixel {x},{y} channel {c}: got {g}, expected {:.2}", want * steps);
            worst = worst.max(off);
        }
        if distance > 0.0 { inside += 1 } else { outside += 1 }
    }
    ensure!(inside > 0 && outside > 0, "no triangle or no background");
    Ok((inside, worst))
}

fn save(name: &str, words: &[u32], e: vk::Extent2D, format: vk::Format) -> Result<()> {
    std::fs::create_dir_all("target/present")?;
    let file = std::fs::File::create(format!("target/present/{}.png", name.replace(' ', "-")))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), e.width, e.height);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let data: Vec<u8> = words
        .iter()
        .flat_map(|&w| {
            let (rgb, steps) = channels(w, format);
            rgb.map(|c| (f64::from(c) / steps * 255.0).round() as u8)
        })
        .collect();
    enc.write_header()?.write_image_data(&data)?;
    Ok(())
}

/// Whether Windows drives any monitor in HDR now.
fn hdr_on() -> Result<Vec<(String, bool, f32)>> {
    use windows::{Win32::Graphics::Dxgi::{Common::*, *}, core::Interface};
    let mut out = Vec::new();
    // SAFETY: DXGI enumeration.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(a) else { break };
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else { break };
                let desc = output.cast::<IDXGIOutput6>()?.GetDesc1()?;
                let end = desc.DeviceName.iter().position(|&c| c == 0).unwrap_or(desc.DeviceName.len());
                out.push((
                    String::from_utf16_lossy(&desc.DeviceName[..end]),
                    desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020,
                    desc.MaxLuminance,
                ));
            }
        }
    }
    Ok(out)
}

pub fn test(g: &Gpu) -> Result<()> {
    for (name, on, nits) in hdr_on()? {
        println!("Monitor {name}: HDR {}, {nits:.0} nits", if on { "on" } else { "off" });
    }
    let mut s = Screen::new(g)?;
    s.window.windowed(960, 540);
    s.check("window", false, Some((960, 540)))?;
    // The old chain after a change: what the driver answers.
    s.window.windowed(1281, 721);
    let answer = s.draw(None)?;
    println!("old chain after a resize: {answer:?}");
    s.check("larger, odd size", false, Some((1281, 721)))?;
    s.window.windowed(320, 200);
    s.check("smaller", false, Some((320, 200)))?;
    s.window.windowed(960, 540);

    s.window.show(SW_SHOWMINNOACTIVE);
    ensure!(!s.remake(false)?, "minimized, yet the surface has an area");
    println!("minimized: no area, nothing drawn");
    s.window.show(SW_SHOWNOACTIVATE);
    s.check("restored", false, Some((960, 540)))?;

    let monitor = s.window.fullscreen();
    s.check("borderless", false, Some(monitor))?;
    s.check("borderless HDR10", true, Some(monitor))?;
    s.window.windowed(960, 540);
    s.check("window HDR10", true, Some((960, 540)))?;
    s.check("window, SDR again", false, Some((960, 540)))?;

    let before = s.made;
    for i in 0..30 {
        s.window.windowed(640 + i * 7, 360 + i * 5);
        ensure!(s.remake(i % 5 == 4)?, "no area");
        for _ in 0..2 {
            s.draw(None)?;
        }
    }
    println!("{} chains made in a row, sizes and formats changing", s.made - before);
    s.window.windowed(960, 540);
    s.check("after the row", false, Some((960, 540)))?;
    println!("Presentation: {} chains, {} frames presented", s.made, s.shown);
    Ok(())
}
