//! The F9 counter's picture on the output: a worker draws it into an upload
//! buffer ([`Painter`]) and each present blends the newest one into the
//! corner chosen ([`record`]).
//!
//! The present never waits for the worker: a new picture goes into the slot
//! that is not being shown, and the buffers go around once no list reads
//! them.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use larp_overlay::{PerfView, Size, Theme};
use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use super::{blend, panels, perf, squeeze_of};
use crate::host::Host;

/// The panel's scale before the user's, on an output of 720 rows, and the
/// least one: its smallest text is 11 pixels high then.
const SCALE: f32 = 0.64;
const LEAST_SCALE: f32 = 11.0 / 13.5;
/// Between the panel and the output's edges, on an output of 720 rows.
const INSET: f32 = 11.0;

/// The output last presented to: its width and height (16 bits each) and its
/// format. 0 before the first.
static OUTPUT: AtomicU64 = AtomicU64::new(0);

/// What a picture is drawn for: another one asks for another picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Target {
    output: u64,
    /// In 4096ths ([`squeeze_of`]).
    squeeze: (u32, u32),
    scale: u32,
    opacity: u32,
}

fn pack(width: u32, height: u32, format: DXGI_FORMAT) -> u64 {
    u64::from(width.min(0xFFFF)) << 48 | u64::from(height.min(0xFFFF)) << 32 | u64::from(format.0 as u32)
}

impl Target {
    fn of(output: u64) -> Self {
        let [width, height] = size_of_output(output);
        Self {
            output,
            squeeze: squeeze_of(width, height),
            scale: panels::scale_percent(),
            opacity: panels::opacity_percent(),
        }
    }

    pub(super) fn output(&self) -> [u32; 2] {
        size_of_output(self.output)
    }

    fn format(&self) -> DXGI_FORMAT {
        DXGI_FORMAT(self.output as u32 as i32)
    }
}

fn size_of_output(output: u64) -> [u32; 2] {
    [(output >> 48) as u32, (output >> 32) as u32 & 0xFFFF]
}

/// What to draw for now, once a frame was presented with the counter open.
pub(super) fn target() -> Option<Target> {
    Some(OUTPUT.load(Ordering::Acquire)).filter(|&output| output != 0).map(Target::of)
}

fn inset(height: u32) -> u32 {
    (INSET * height as f32 / 720.0).round() as u32
}

/// The scale a panel of `size` is drawn at, `percent` of its own; none if
/// it would not fit the output legibly.
fn fit([width, height]: [u32; 2], size: Size, percent: u32) -> Option<f32> {
    let room = |side: u32| side.checked_sub(2 * inset(height)).map(|side| side as f32);
    let wanted = (SCALE * height as f32 / 720.0 * percent as f32 / 100.0).max(LEAST_SCALE);
    let scale = wanted.min(room(width)? / size.width).min(room(height)? / size.height);
    (scale >= 0.5).then_some(scale)
}

/// A drawn picture: straight-alpha RGBA rows in an upload buffer.
pub(crate) struct Prepared {
    buffer: ID3D12Resource,
    data: *mut u8,
    bytes: u64,
    output: u64,
    size: (u32, u32),
}
// SAFETY: the buffer is free-threaded and stays mapped; its memory is written
// only through the one owner left (`Arc::get_mut`).
unsafe impl Send for Prepared {}
// SAFETY: as above.
unsafe impl Sync for Prepared {}

/// The two newest pictures; [`SHOWN`] says which one shows.
static SLOTS: [Mutex<Option<Arc<Prepared>>>; 2] = [const { Mutex::new(None) }; 2];
static SHOWN: AtomicUsize = AtomicUsize::new(NONE);
const NONE: usize = 2;

/// Where the picture was last drawn (x, y, width, height, 16 bits each), and
/// how much of the output's right side the open menu takes.
static AT: AtomicU64 = AtomicU64::new(0);
static ASIDE: AtomicU32 = AtomicU32::new(0);

fn slot(i: usize) -> std::sync::MutexGuard<'static, Option<Arc<Prepared>>> {
    SLOTS[i].lock().unwrap_or_else(|e| e.into_inner())
}

/// No picture shows from the next present on.
pub(super) fn hide() {
    SHOWN.store(NONE, Ordering::Release);
    AT.store(0, Ordering::Relaxed);
}

/// Gives back the pictures no longer shown (the worker's, after [`hide`]).
pub(super) fn free() {
    for i in 0..SLOTS.len() {
        let old = slot(i).take();
        drop(old);
    }
}

fn publish(picture: Arc<Prepared>) {
    let next = usize::from(SHOWN.load(Ordering::Acquire) == 0);
    let old = slot(next).replace(picture);
    SHOWN.store(next, Ordering::Release);
    drop(old);
    if !perf::open() {
        hide();
    }
}

/// The menu open on the right side takes `pixels` of the output's width.
pub(super) fn keep_clear_of(pixels: u32) {
    ASIDE.store(pixels, Ordering::Relaxed);
}

/// Where the counter shows, in the output's pixels: x, y, width and height.
pub(super) fn shown_at() -> Option<[u32; 4]> {
    let at = AT.load(Ordering::Relaxed);
    (at != 0).then(|| [48, 32, 16, 0].map(|shift| (at >> shift) as u32 & 0xFFFF))
}

/// The worker's side: draws, and keeps the buffers that go around.
#[derive(Default)]
pub(super) struct Painter {
    made: Vec<Arc<Prepared>>,
}

impl Painter {
    /// Draws `view` for `target` and shows it; false if there is nothing to
    /// show it with (no device, no blend pass for the format, no room).
    pub(super) fn paint(&mut self, view: &PerfView, target: Target) -> bool {
        let Some(host) = crate::host::host() else { return false };
        // The pass is made here: a present would wait for its compiler.
        let picture = blend::ready(host, target.format()).then(|| picture(view, &target)).flatten();
        let Some((size, pixels)) = picture else {
            hide();
            return false;
        };
        let bytes = pixels.len() as u64 * 4;
        let free = self.made.iter().position(|p| p.bytes >= bytes && Arc::strong_count(p) == 1);
        let mut prepared = match free {
            Some(i) => self.made.swap_remove(i),
            None => {
                let bytes = bytes.next_multiple_of(1 << 16);
                let Some((buffer, data)) = host.upload_buffer(crate::hostmem::Pool::Upload, bytes) else { return false };
                // Those too small for the output or the size are not used again.
                self.made.retain(|p| p.bytes >= bytes);
                Arc::new(Prepared { buffer, data, bytes, output: 0, size: (0, 0) })
            }
        };
        let Some(p) = Arc::get_mut(&mut prepared) else { return false };
        p.output = target.output;
        p.size = size;
        // SAFETY: a mapped buffer of at least as many bytes, which no list reads: nothing else
        // holds it.
        unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr().cast::<u8>(), p.data, pixels.len() * 4) };
        self.made.push(prepared.clone());
        publish(prepared);
        true
    }
}

type Pixels = ((u32, u32), Vec<[u8; 4]>);

fn picture(view: &PerfView, target: &Target) -> Option<Pixels> {
    let scale = fit(target.output(), view.size(), target.scale)?;
    let theme = Theme::EMBER.for_opacity(target.opacity);
    let drawn = view.draw_with_opacity(&theme, scale, target.opacity);
    // The blend pass takes each pixel's own colour, not one multiplied by its alpha.
    let rgba: Vec<[u8; 4]> = drawn
        .pixels
        .iter()
        .zip(&drawn.alpha)
        .map(|(&rgb, &alpha)| {
            let a = u32::from(alpha).max(1);
            let [r, g, b] = rgb.map(|c| ((u32::from(c) * 255 + a / 2) / a).min(255) as u8);
            [r, g, b, alpha]
        })
        .collect();
    let (fx, fy) = (target.squeeze.0 as f32 / 4096.0, target.squeeze.1 as f32 / 4096.0);
    let whole = super::Picture { width: drawn.width, height: drawn.height, pixels: Vec::new(), rgba: Some(rgba) };
    let squeezed = super::squeeze(whole, fx, fy);
    Some(((squeezed.width, squeezed.height), squeezed.rgba?))
}

/// Records the counter over `back` (a copy destination, left so), `width` x `height` of `format`.
/// The caller keeps what it returns until the list has run.
#[inline(never)]
pub(super) fn record(
    host: &Host,
    list: &ID3D12GraphicsCommandList,
    back: &ID3D12Resource,
    format: DXGI_FORMAT,
    width: u32,
    height: u32,
) -> Option<Arc<Prepared>> {
    if !perf::open() {
        return None;
    }
    let output = pack(width, height, format);
    if OUTPUT.swap(output, Ordering::AcqRel) != output {
        perf::wake();
    }
    // (The worker writes to the other slot: this one is free to take.)
    let picture = SLOTS.get(SHOWN.load(Ordering::Acquire))?.try_lock().ok()?.clone()?;
    if picture.output != output {
        return None;
    }
    let at = place(picture.size, (width, height), ASIDE.load(Ordering::Relaxed));
    let (w, h) = picture.size;
    if !blend::draw(host, list, back, format, (width, height), &picture.buffer, w * 4, at, (w, h)) {
        return None;
    }
    let packed = [at.0, at.1, w, h].into_iter().fold(0, |bits, v| bits << 16 | u64::from(v.min(0xFFFF)));
    AT.store(packed, Ordering::Relaxed);
    Some(picture)
}

/// The corner chosen, clear of the menu on the right where there is room.
fn place(size: (u32, u32), (width, height): (u32, u32), aside: u32) -> (u32, u32) {
    let inset = inset(height);
    let left = width.saturating_sub(aside);
    let width = if left >= size.0 + 2 * inset { left } else { width };
    panels::place(size, (width, height), inset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_overlay::perf::{Cpu, FrameGeneration, Full, Gpu, Lows, Pipelines};
    use larp_overlay::{Pool, Vram};

    fn sample(full: bool) -> PerfView {
        let pools = [("Streamed", 3458u64), ("Textures", 2536), ("Ray tracing", 1126), ("Geometry", 917), ("Other", 1017)];
        let pools: Vec<_> = pools.map(|(name, mb)| Pool { name: name.into(), bytes: mb << 20 }).into();
        PerfView {
            version: "0.9.1".into(),
            fps: Some(38.0),
            frame_ms: Some(26.3),
            frames_ms: (0..456).map(|i| if i % 150 == 70 { 44.0 } else { 26.3 + (i as f32 / 9.0).sin() }).collect(),
            frame_generation: Some(FrameGeneration { backend: "FSR".into(), ratio: 2.0, fps: 76.0 }),
            render: Some(([1712, 960], [2560, 1440])),
            lows: Some(Lows { one_percent_ms: 34.5, tenth_percent_ms: 41.7, longest_ms: 48.2 }),
            gpu: Some(Gpu { percent: Some(97.0), clock_mhz: Some(3130), watts: Some(165.0), celsius: Some(58.0) }),
            full: full.then(|| {
                Box::new(Full {
                    copied_mb: Some(18.4),
                    cpu: Some(Cpu { own: 76.0, pc: 83.0, busiest_thread: Some(55.0) }),
                    ram: 11 << 30,
                    ram_total: 32 << 30,
                    vram: Some(Vram {
                        used: pools.iter().map(|p| p.bytes).sum(),
                        target: Some(14 << 30),
                        budget: 15 << 30,
                        pools: pools.clone(),
                    }),
                    pipelines: Pipelines { ready: 18_204, making: 0, queued: 0 },
                    ..Full::default()
                })
            }),
        }
    }

    #[test]
    fn the_panel_has_vodkas_sizes_at_common_outputs() {
        let mut view = sample(false);
        view.gpu = None;
        let graph = view.size();
        view.frames_ms.clear();
        let plain = view.size();
        for (output, small, large) in [
            ([1920, 1080], (269, 114), (269, 173)),
            ([2560, 1440], (358, 152), (358, 230)),
            ([3840, 2160], (538, 228), (538, 346)),
        ] {
            let pixels = |size: Size| {
                let scale = fit(output, size, 100).unwrap();
                ((size.width * scale).round() as u32, (size.height * scale).round() as u32)
            };
            assert_eq!(pixels(plain), small);
            assert_eq!(pixels(graph), large);
        }
        for output in [[0, 0], [0, 720], [1280, 0], [1, 16384], [16384, 1]] {
            assert!(fit(output, graph, 100).is_none(), "{output:?}");
        }
    }

    #[test]
    fn the_menu_on_the_right_moves_the_panel_only_where_there_is_room() {
        let inset = inset(1440);
        // (The default corner is the top right one.)
        assert_eq!(place((358, 230), (2560, 1440), 0), (2560 - 358 - inset, inset));
        assert_eq!(place((358, 230), (2560, 1440), 800), (1760 - 358 - inset, inset));
        assert_eq!(place((358, 230), (2560, 1440), 2300), (2560 - 358 - inset, inset));
    }

    /// The whole way on the card: drawn, uploaded, blended in its corner and read back. The
    /// pictures go where `LARP_PANEL_PICTURES` says, if it is set.
    #[test]
    fn both_sizes_reach_the_corner_of_a_real_output() {
        use crate::test_images::{filled, read};
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM as RGBA;

        const CHILD: &str = "LARP_TEST_COUNTER_PICTURE";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap(), "--nocapture"])
                .env(CHILD, "1")
                .env_remove("LARP_PERF_OVERLAY")
                .env_remove("LARP_PANEL_CORNER")
                .output()
                .unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            return;
        }
        let host = crate::host::host().expect("a device");
        const W: u32 = 2560;
        const H: u32 = 1440;
        let state = D3D12_RESOURCE_STATE_COPY_DEST;
        let scene = |x: u32, y: u32| [(60 + x * 90 / W) as u8, (90 + y * 60 / H) as u8, (150 - y * 70 / H) as u8, 255];
        let shoot = |name: &str| {
            let list = host.new_list().unwrap();
            let back = filled(host, &list, RGBA, [W, H], D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, state, scene);
            let held = record(host, list.list(), &back, RGBA, W, H);
            let shown = read(host, &list, &back, state);
            list.close();
            host.execute(&[&list]);
            let rows = shown.texels::<4>();
            if let Some(dir) = std::env::var_os("LARP_PANEL_PICTURES") {
                let mut out = format!("P6 {W} {H} 255\n").into_bytes();
                out.extend(rows.iter().flatten().flat_map(|p| &p[..3]));
                std::fs::write(std::path::Path::new(&dir).join(format!("{name}.ppm")), out).unwrap();
            }
            (held, rows)
        };
        let untouched = |rows: &[Vec<[u8; 4]>], [x0, y0, w, h]: [u32; 4]| {
            rows.iter().enumerate().all(|(y, row)| {
                row.iter().enumerate().all(|(x, p)| {
                    let (x, y) = (x as u32, y as u32);
                    ((x0..x0 + w).contains(&x) && (y0..y0 + h).contains(&y)) || *p == scene(x, y)
                })
            })
        };

        let mut painter = Painter::default();
        // Off: nothing is recorded, nor the output noted.
        let (held, rows) = shoot("apagado");
        assert!(held.is_none() && target().is_none() && untouched(&rows, [0; 4]));
        for (size, name) in [(perf::Size::Simple, "simple"), (perf::Size::Full, "completo")] {
            perf::set_size(size);
            // The first present says what to draw for.
            shoot(name);
            let target = target().unwrap();
            assert_eq!(target.output(), [W, H]);
            // More pictures than slots, so that the buffers go around.
            for _ in 0..5 {
                assert!(painter.paint(&sample(size == perf::Size::Full), target));
            }
            assert!(painter.made.len() <= 4, "{} buffers", painter.made.len());
            let (held, rows) = shoot(name);
            let held = held.expect("recorded");
            let at = shown_at().unwrap();
            assert_eq!((at[2], at[3]), held.size);
            assert_eq!([at[0] + at[2], at[1]], [W - inset(H), inset(H)], "the top right corner");
            assert!(untouched(&rows, at), "only the panel's own pixels change");
            // The large figure, in the theme's ink, and the ground seen through the panel.
            let ink = Theme::EMBER.fg.0;
            let lit = rows[at[1] as usize..(at[1] + at[3]) as usize]
                .iter()
                .flat_map(|row| &row[at[0] as usize..(at[0] + at[2]) as usize])
                .filter(|p| (0..3).all(|i| p[i].abs_diff(ink[i]) <= 1))
                .count();
            assert!(lit > 1000, "{lit}");
        }
        perf::set_size(perf::Size::Off);
        let (held, rows) = shoot("apagado");
        assert!(held.is_none() && shown_at().is_none() && untouched(&rows, [0; 4]));
    }
}
