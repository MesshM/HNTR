//! The F9 counter: the title's own rate, what frame generation shows, the
//! frame time and its slowest hundredth, and (full) the card, the processors
//! and the memory. Its look is `larp_overlay`'s, as VODKA had it.
//!
//! The presenting thread only notes when each of the title's frames was
//! presented and how many presents were made by then ([`frame`]): atomic
//! stores into a ring, and nothing at all while the counter is off. A worker
//! of its own reads the ring four times a second, asks the system for the
//! rest, draws the picture and fills its upload buffer (`super::corner`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::thread::Thread;
use std::time::{Duration, Instant};

use larp_overlay::meter::{FrameRing, History, frame_generation};
use larp_overlay::perf::{Full, Gpu, Pipelines};
use larp_overlay::{PerfView, Pool, Vram};

/// La versión de HNTR que enseña el contador; igual que la del lanzador.
pub const HNTR_VERSION: &str = "1.2.0";

mod system;

/// The counter's size: off, simple (the rates, the frame time and the 1 %
/// low) or full.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Off = 0,
    Simple = 1,
    Full = 2,
}

impl Size {
    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "0" | "off" => Self::Off,
            "mini" | "small" | "compact" | "simple" => Self::Simple,
            _ => Self::Full,
        }
    }

    pub fn of(n: u32) -> Size {
        match n % 3 {
            1 => Size::Simple,
            2 => Size::Full,
            _ => Size::Off,
        }
    }
}

/// The size in the two low bits and, above them, how many times the counter
/// was opened: its history starts anew each time. [`UNREAD`] until the
/// environment was read.
static STATE: AtomicU32 = AtomicU32::new(UNREAD);
const UNREAD: u32 = u32::MAX;
const OPENED: u32 = 4;

fn state() -> u32 {
    let state = STATE.load(Ordering::Acquire);
    if state != UNREAD {
        return state;
    }
    let start = std::env::var("LARP_PERF_OVERLAY").map_or(Size::Off, |value| Size::from_setting(&value));
    let _ = STATE.compare_exchange(UNREAD, start as u32, Ordering::AcqRel, Ordering::Acquire);
    STATE.load(Ordering::Acquire)
}

fn size_in(state: u32) -> Size {
    Size::of(state & 3)
}

/// The counter's size now.
pub fn size() -> Size {
    size_in(state())
}

/// Whether the counter shows (in a bench run, only where the launch asked for it).
pub(super) fn open() -> bool {
    size() != Size::Off
}

/// Shows the counter at `size` from now on.
pub fn set_size(size: Size) {
    if bench() {
        return;
    }
    let mut now = state();
    loop {
        if size_in(now) == size {
            return;
        }
        let opens = size_in(now) == Size::Off;
        let next = (now & !3).wrapping_add(if opens { OPENED } else { 0 }) | size as u32;
        match STATE.compare_exchange_weak(now, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(changed) => now = changed,
        }
    }
    if size == Size::Off {
        super::corner::hide();
    }
    wake();
}

/// The next size: simple, full, off, and simple again.
fn toggle() {
    set_size(Size::of(size() as u32 + 1));
}

static SHADER_TOAST: AtomicU8 = AtomicU8::new(u8::MAX);

pub fn parse_shader_toast(value: Option<&str>) -> bool {
    !value.is_some_and(|v| {
        matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
    })
}

pub fn shader_toast() -> bool {
    let raw = SHADER_TOAST.load(Ordering::Acquire);
    if raw != u8::MAX {
        return raw != 0;
    }
    let start = u8::from(parse_shader_toast(std::env::var("LARP_SHADER_TOAST").ok().as_deref()));
    let _ = SHADER_TOAST.compare_exchange(u8::MAX, start, Ordering::AcqRel, Ordering::Acquire);
    SHADER_TOAST.load(Ordering::Acquire) != 0
}

pub fn set_shader_toast(show: bool) {
    SHADER_TOAST.store(u8::from(show), Ordering::Release);
}

/// Whether F9 is held, as last seen.
static HELD: AtomicBool = AtomicBool::new(false);

/// F9 seen held or not (by the title's input or by [`poll_key`]): a press shows the next size,
/// through the settings where the in-game menu keeps them.
#[inline(never)]
pub fn key(held: bool) {
    if HELD.swap(held, Ordering::AcqRel) == held || !held || bench() || super::ingame::bench() {
        return;
    }
    if !super::ingame::cycle_counter() {
        toggle();
    }
}

fn bench() -> bool {
    static BENCH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *BENCH.get_or_init(|| super::ingame::bench_mode(std::env::vars()))
}

/// F9 read while the game's window has the focus, at most every [`POLL_EVERY_MS`]: the title does not
/// poll its input at every moment (at the start, while it loads), and a press then was lost. (A
/// press is held for longer than that, and the queries are system calls: not made at each present.)
fn poll_key() {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1;
    let last = LAST.load(Ordering::Relaxed);
    if last != 0 && now - last < POLL_EVERY_MS {
        return;
    }
    LAST.store(now, Ordering::Relaxed);
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0u32;
    // SAFETY: plain queries of the foreground window and the key's state.
    let ours = unsafe {
        let window = foreground();
        !window.is_invalid() && GetWindowThreadProcessId(window, Some(&mut pid)) != 0 && pid == std::process::id()
    };
    if ours {
        // SAFETY: as above.
        let down = |vk| unsafe { GetAsyncKeyState(vk) < 0 };
        key(down(0x78));
        if !bench() {
            crate::hdrshot::key_state(down(0x7A));
        }
    }
}

#[inline(never)]
fn foreground() -> windows::Win32::Foundation::HWND {
    if bench() {
        windows::Win32::Foundation::HWND::default()
    } else {
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }
    }
}

/// The time between two readings of F9 by [`poll_key`].
const POLL_EVERY_MS: u64 = 50;

/// What puts frames of its own between the title's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Generation {
    name: &'static str,
    /// Pictures shown for each of our presents: XeSS's swap chain adds its
    /// own to them, the other generators present theirs through us.
    each_present: u32,
}

fn generation() -> Option<Generation> {
    if crate::xefg::presents() {
        let shown = crate::xefg::shown_each();
        return (shown > 1).then_some(Generation { name: "XeSS", each_present: shown });
    }
    crate::framegen::running()
        .filter(|_| crate::framegen::generated_each() > 0)
        .map(|g| Generation { name: g.name(), each_present: 1 })
}

/// Swap chain presents so far, on either path (the title's frames, and
/// frame generation's own with them).
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// A swap chain present was made.
pub(crate) fn presented() {
    PRESENTS.fetch_add(1, Ordering::Relaxed);
}

/// The frame line's figures of its last second, as f32 bits (NaN before
/// the first): the card's busy share in percent (NaN too while it is not
/// known), and the megabytes of title memory a frame copied.
static BUSY: AtomicU32 = AtomicU32::new(u32::MAX);
static COPIED: AtomicU32 = AtomicU32::new(u32::MAX);

/// The frame line's figures of the second just counted (`host`'s meter).
#[inline(never)]
pub(crate) fn second(busy_percent: Option<f64>, copied_mb: f64) {
    BUSY.store(
        (busy_percent.unwrap_or(f64::NAN) as f32).to_bits(),
        Ordering::Relaxed,
    );
    COPIED.store((copied_mb as f32).to_bits(), Ordering::Relaxed);
}

pub(crate) fn busy_share() -> Option<f32> {
    let percent = f32::from_bits(BUSY.load(Ordering::Relaxed));
    percent.is_finite().then(|| (percent / 100.0).clamp(0.0, 1.0))
}

static FRAMES: FrameRing = FrameRing::new();

// Reuse the counter's state load on the present path, including when F9 is off.
const RECORD: u32 = 1 << 31;
static RECORDER: OnceLock<fn(Instant, u64)> = OnceLock::new();

pub fn record_title_frames(record: fn(Instant, u64)) {
    state();
    let _ = RECORDER.set(record);
    STATE.fetch_or(RECORD, Ordering::Release);
}

pub fn stop_recording() {
    STATE.fetch_and(!RECORD, Ordering::Release);
}

pub fn bench_sizes() -> Option<([u32; 2], [u32; 2])> {
    crate::upscaling::shown_sizes()
}

pub fn physical_ram_mb() -> u64 {
    system::physical_ram() >> 20
}

#[derive(Default)]
pub struct BenchSampler(crate::adlx::Sampler);

impl BenchSampler {
    /// Same units and counters as F9, without building its picture or pool list.
    pub fn sample(&mut self) -> [Option<f64>; 4] {
        let card = gpu(self.0.at(Instant::now(), crate::adlx::read));
        let groups = crate::host::host().and_then(|h| h.video_memory_groups());
        let ram = crate::host::private_resident();
        [
            card.and_then(|g| g.percent).map(f64::from),
            system::cpu_percent().map(|c| f64::from(c.pc)),
            groups.map(|[[_, used, ..], _]| used as f64 / 1048576.0),
            (ram > 0).then_some(ram as f64 / 1048576.0),
        ]
    }
}

/// One of the title's frames reached the host's present (on either path).
#[inline(never)]
pub(crate) fn frame() {
    poll_key();
    let state = state();
    if state == 0 {
        return;
    }
    if state & RECORD != 0 && let Some(record) = RECORDER.get() {
        record(Instant::now(), PRESENTS.load(Ordering::Relaxed));
    }
    if size_in(state) == Size::Off {
        return;
    }
    static START: OnceLock<Instant> = OnceLock::new();
    let at = START.get_or_init(Instant::now).elapsed().as_nanos() as u64;
    FRAMES.note(at, PRESENTS.load(Ordering::Relaxed));
    // Made at the first frame only, where the counter shows from the start.
    worker();
}

/// How often the counter is drawn anew.
const REFRESH: Duration = Duration::from_millis(250);

fn worker() -> Option<&'static Thread> {
    static WORKER: OnceLock<Option<Thread>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            std::thread::Builder::new()
                .name("larp-counter".into())
                .spawn(work)
                .inspect_err(|error| tracing::warn!(%error, "the F9 counter has no thread to draw it"))
                .ok()
                .map(|handle| handle.thread().clone())
        })
        .as_ref()
}

/// Has the worker look at once: the size, the output or the look changed.
pub(super) fn wake() {
    if let Some(worker) = worker() {
        worker.unpark();
    }
}

#[inline(never)]
fn work() {
    let mut history: Option<(u32, History)> = None;
    let mut painter = super::corner::Painter::default();
    let mut drawn = None;
    let mut card = crate::adlx::Sampler::default();
    loop {
        let state = state();
        let size = size_in(state);
        if size == Size::Off {
            (history, drawn) = (None, None);
            painter = super::corner::Painter::default();
            card = crate::adlx::Sampler::default();
            super::corner::hide();
            super::corner::free();
            std::thread::park();
            continue;
        }
        let session = state & !3;
        if history.as_ref().is_none_or(|h| h.0 != session) {
            history = Some((session, History::new(&FRAMES)));
        }
        let frames = &mut history.as_mut().expect("made above").1;
        let fresh = frames.read(&FRAMES);
        if let Some(target) = super::corner::target()
            && (fresh || drawn != Some((state, target)))
        {
            let paint = std::panic::AssertUnwindSafe(|| {
                let view = view(frames, size, gpu(card.at(Instant::now(), crate::adlx::read)));
                painter.paint(&view, target)
            });
            match std::panic::catch_unwind(paint) {
                Ok(true) => drawn = Some((state, target)),
                Ok(false) => drawn = None,
                Err(_) => {
                    static SAID: std::sync::Once = std::sync::Once::new();
                    SAID.call_once(|| tracing::warn!("the F9 counter could not be drawn (said once)"));
                }
            }
        }
        std::thread::park_timeout(REFRESH);
    }
}

/// The card's figures: the driver's, or with `LARP_CARD_CLOCK` and no driver
/// that answers, the share by the layer's own count.
fn gpu(read: Option<crate::adlx::Reading>) -> Option<Gpu> {
    let read = read.unwrap_or_default();
    let gpu = Gpu {
        percent: read.usage.or_else(|| figure(&BUSY)),
        clock_mhz: read.clock_mhz,
        watts: read.watts,
        celsius: read.celsius,
    };
    (gpu != Gpu::default()).then_some(gpu)
}

fn figure(bits: &AtomicU32) -> Option<f32> {
    Some(f32::from_bits(bits.load(Ordering::Relaxed))).filter(|v| v.is_finite())
}

fn view(frames: &History, size: Size, gpu: Option<Gpu>) -> PerfView {
    let rate = frames.rate();
    PerfView {
        version: HNTR_VERSION.into(),
        fps: rate.map(|r| r.fps as f32),
        frame_ms: rate.map(|r| r.frame_ms),
        frames_ms: frames.graph(),
        frame_generation: rate
            .zip(generation())
            .and_then(|(r, g)| frame_generation(g.name, r.presents * f64::from(g.each_present), r.fps)),
        render: crate::upscaling::shown_sizes(),
        lows: frames.lows(),
        gpu,
        full: (size == Size::Full).then(|| Box::new(full())),
    }
}

fn full() -> Full {
    let groups = crate::host::host().and_then(|h| h.video_memory_groups());
    let [made, loaded, making, waiting] = crate::pipeline::host_counts();
    Full {
        copied_mb: figure(&COPIED),
        cpu: system::cpu_percent(),
        ram: crate::host::private_resident(),
        ram_total: system::physical_ram(),
        vram: groups.map(|[[budget, used, ..], _]| Vram {
            used,
            target: crate::cardmem::figures().map(|f| f.target()),
            budget,
            pools: pools(&crate::hostmem::now(), used),
        }),
        shared: groups.and_then(|[_, [budget, used, ..]]| (used >= 1 << 29).then_some((used, budget))),
        frame_warp: crate::framewarp::status(),
        // (Those waiting include those being made.)
        pipelines: Pipelines { ready: made + loaded, making, queued: waiting.saturating_sub(making) },
    }
}

/// Keep up to six entries, including all omitted bytes in one share.
/// DXGI and the allocator are sampled separately, so either total can lead.
fn pools(account: &crate::hostmem::Account, used: u64) -> Vec<Pool> {
    use crate::hostmem::{Place, Pool as Held};

    const LIMIT: usize = 6;
    const MIN_BYTES: u64 = (1u64 << 30).div_ceil(10);
    let mut other = used.max(account.total(Place::Card));
    let mut entries = Vec::with_capacity(LIMIT);
    for (pool, bytes) in account.largest(Place::Card) {
        if bytes < MIN_BYTES || entries.len() == LIMIT {
            break;
        }
        let name = match pool {
            Held::Streamed => "Streamed",
            Held::Textures => "Textures",
            Held::Geometry => "Geometry",
            Held::RayTracing => "Ray tracing",
            Held::Copies => "Copies",
            Held::Bind => "Bindings",
            Held::FrameGen => "Frame generation",
            Held::Sharpen => "Sharpening",
            Held::Upload => "Upload",
            Held::ReadBack => "Readback",
            Held::FedHeap | Held::Diagnostics | Held::AliasPool => continue,
        };
        entries.push(Pool { name: name.into(), bytes });
        other -= bytes;
    }
    if other > 0 {
        if entries.len() == LIMIT {
            other += entries.pop().unwrap().bytes;
        }
        let at = entries.partition_point(|p| p.bytes >= other);
        entries.insert(at, Pool { name: "Other".into(), bytes: other });
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hostmem::{Account, POOLS, Pool as Held};

    #[test]
    fn shader_toast_is_on_unless_turned_off() {
        assert!(parse_shader_toast(None));
        for on in ["", "1", "true", "on", "yes"] {
            assert!(parse_shader_toast(Some(on)), "{on:?}");
        }
        for off in ["0", " 0 ", "off", "OFF", "false", "no"] {
            assert!(!parse_shader_toast(Some(off)), "{off:?}");
        }
        set_shader_toast(false);
        assert!(!shader_toast());
        set_shader_toast(true);
        assert!(shader_toast());
    }

    #[test]
    fn the_card_has_no_row_without_a_figure() {
        use crate::adlx::Reading;
        assert_eq!(gpu(None), None);
        assert_eq!(gpu(Some(Reading::default())), None);
        let read = Reading { usage: Some(97.0), clock_mhz: Some(3130), watts: None, celsius: None };
        assert_eq!(gpu(Some(read)), Some(Gpu { percent: Some(97.0), clock_mhz: Some(3130), ..Gpu::default() }));
    }

    #[test]
    fn every_spelling_of_a_size_is_read() {
        for s in ["", "0", "off", " OFF "] {
            assert_eq!(Size::from_setting(s), Size::Off, "{s:?}");
        }
        for s in ["mini", "small", "compact", "simple", " Compact "] {
            assert_eq!(Size::from_setting(s), Size::Simple, "{s:?}");
        }
        for s in ["medium", "expanded", "detail", "detailed", "full", "1", " DETAILED "] {
            assert_eq!(Size::from_setting(s), Size::Full, "{s:?}");
        }
    }

    #[test]
    fn the_history_starts_anew_when_opened_but_not_from_size_to_size() {
        const CHILD: &str = "LARP_TEST_COUNTER_SIZE";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap(), "--nocapture"])
                .env(CHILD, "1")
                .env_remove("LARP_PERF_OVERLAY")
                .output()
                .unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            return;
        }
        assert_eq!(size(), Size::Off);
        let session = || state() & !3;
        let first = session();
        toggle();
        assert_eq!((size(), session()), (Size::Simple, first + OPENED));
        toggle();
        assert_eq!((size(), session()), (Size::Full, first + OPENED));
        toggle();
        assert_eq!((size(), session()), (Size::Off, first + OPENED));
        set_size(Size::Full);
        set_size(Size::Full);
        assert_eq!((size(), session()), (Size::Full, first + 2 * OPENED));
        set_size(Size::Off);
        assert!(!open());

        // Generated presents count toward displayed FPS only.
        static REAL: AtomicU64 = AtomicU64::new(0);
        record_title_frames(|_, _| { REAL.fetch_add(1, Ordering::Relaxed); });
        presented();
        presented();
        frame();
        stop_recording();
        frame();
        assert_eq!(REAL.load(Ordering::Relaxed), 1);
        assert!(!open());
    }

    #[test]
    fn pools_include_heap_slack_unnamed_and_small_allocations_once() {
        let mb = 1 << 20;
        let mut account = Account { pools: [[0; 2]; POOLS.len()], free: [50 * mb, 0], streamed_free: 20 * mb };
        account.pools[Held::Textures as usize] = [103 * mb, 0];
        account.pools[Held::Geometry as usize] = [102 * mb, 0];
        account.pools[Held::Streamed as usize] = [300 * mb, 0];
        account.pools[Held::Upload as usize] = [0, 900 * mb];
        let parts = |used| {
            pools(&account, used).into_iter().map(|p| (p.name, p.bytes / mb)).collect::<Vec<_>>()
        };
        assert_eq!(parts(600 * mb), [("Streamed".into(), 300), ("Other".into(), 197), ("Textures".into(), 103)]);
        // DXGI can lag the live accounts.
        assert_eq!(parts(0), [("Streamed".into(), 300), ("Other".into(), 152), ("Textures".into(), 103)]);
    }

    #[test]
    fn overflow_goes_to_other_and_the_combined_share_is_sorted() {
        let mut account = Account { pools: [[0; 2]; POOLS.len()], free: [0; 2], streamed_free: 0 };
        for pool in [Held::Streamed, Held::Textures, Held::Geometry, Held::RayTracing, Held::Copies, Held::Bind] {
            account.pools[pool as usize][0] = 1 << 30;
        }
        assert_eq!(pools(&account, 6 << 30).len(), 6);
        account.pools[Held::FedHeap as usize][0] = 1 << 30;
        let grouped = pools(&account, 8 << 30);
        assert_eq!(grouped.len(), 6);
        assert_eq!(grouped[0], Pool { name: "Other".into(), bytes: 3 << 30 });
        assert_eq!(grouped.iter().map(|p| p.bytes).sum::<u64>(), 8 << 30);
    }
}
