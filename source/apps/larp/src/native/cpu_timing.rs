//! How long two places of the title's processor work take in a frame (`LARP_RT_GATHER_TIME=1`, or any mode of
//! `LARP_RT_GATHER`): the walk that gathers the
//! objects of the ray-tracing scene (`rt_scene`) and the loop that fills the lists of batches (`batch_fill`). It changes
//! nothing of what either does. The log has a line for each every 1,800 frames, for those frames, and one for the whole
//! run at the end. A frame without the work does not count: menus do not lower the mean.

use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Relaxed, Release},
};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

const FRAMES_BETWEEN_REPORTS: u64 = 1800;
const BUCKET_NS: u64 = 10_000;
/// The last one also has everything longer: 20 ms.
const BUCKETS: usize = 2000;

static ON: AtomicBool = AtomicBool::new(false);
/// Nanoseconds and walks since the last frame.
static WALK_NS: AtomicU64 = AtomicU64::new(0);
static WALKS: AtomicU64 = AtomicU64::new(0);
/// What the timed loop adds to since the last frame.
pub static BATCHES: Tally = Tally::new();
static CLOCK: OnceLock<Clock> = OnceLock::new();
static TIMES: Mutex<Times> = Mutex::new(Times::new());

/// The machine code of `batch_fill` writes these by their place.
#[repr(C, align(64))]
pub struct Tally {
    pub ticks: AtomicU64,
    pub values: AtomicU64,
    pub fills: AtomicU64,
}

impl Tally {
    pub const fn new() -> Self {
        Self {
            ticks: AtomicU64::new(0),
            values: AtomicU64::new(0),
            fills: AtomicU64::new(0),
        }
    }
}

/// The processor's counter against the system's clock.
struct Clock {
    at: Instant,
    ticks: u64,
    /// Ticks between two readings with nothing between them: what each timed fill has too much.
    own: u64,
}

/// As the machine code of `batch_fill` reads it.
fn ticks() -> u64 {
    // SAFETY: every processor this runs on has both.
    unsafe {
        std::arch::x86_64::_mm_lfence();
        std::arch::x86_64::_rdtsc()
    }
}

impl Clock {
    fn start() -> Self {
        let own = (0..1000)
            .map(|_| {
                let before = ticks();
                ticks().wrapping_sub(before)
            })
            .min()
            .unwrap_or(0);
        Self {
            at: Instant::now(),
            ticks: ticks(),
            own,
        }
    }

    fn ns_per_tick(&self) -> f64 {
        let ticks = ticks().wrapping_sub(self.ticks).max(1);
        self.at.elapsed().as_nanos() as f64 / ticks as f64
    }
}

/// The frames of one of the two works.
struct Series {
    frames: u64,
    sum_ns: u64,
    max_ns: u64,
    /// Calls and, for the batches, values written.
    calls: u64,
    values: u64,
    buckets: [u32; BUCKETS],
}

impl Series {
    const fn new() -> Self {
        Self {
            frames: 0,
            sum_ns: 0,
            max_ns: 0,
            calls: 0,
            values: 0,
            buckets: [0; BUCKETS],
        }
    }

    fn frame(&mut self, ns: u64, calls: u64, values: u64) {
        if calls == 0 {
            return;
        }
        self.frames += 1;
        self.sum_ns += ns;
        self.max_ns = self.max_ns.max(ns);
        self.calls += calls;
        self.values += values;
        self.buckets[((ns / BUCKET_NS) as usize).min(BUCKETS - 1)] += 1;
    }

    fn mean_ms(&self) -> f64 {
        self.sum_ns as f64 / self.frames.max(1) as f64 / 1e6
    }

    /// What 99 of 100 frames stay under, to 0.01 ms.
    fn p99_ms(&self) -> f64 {
        let mut left = self.frames - self.frames / 100;
        for (n, &frames) in self.buckets[..BUCKETS - 1].iter().enumerate() {
            left = left.saturating_sub(frames.into());
            if left == 0 {
                return ((n as u64 + 1) * BUCKET_NS).min(self.max_ns) as f64 / 1e6;
            }
        }
        self.max_ns as f64 / 1e6
    }

    fn say(&self, when: &str, what: &str) {
        if self.frames == 0 {
            tracing::info!(when, "cpu timing: {what}: no frame had it");
            return;
        }
        let per_frame = |n: u64| n as f64 / self.frames as f64;
        tracing::info!(
            when,
            frames = self.frames,
            mean_ms = format_args!("{:.3}", self.mean_ms()),
            p99_ms = format_args!("{:.3}", self.p99_ms()),
            max_ms = format_args!("{:.3}", self.max_ns as f64 / 1e6),
            calls_a_frame = format_args!("{:.1}", per_frame(self.calls)),
            values_a_frame = format_args!("{:.0}", per_frame(self.values)),
            "cpu timing: {what}"
        );
    }
}

struct Times {
    frames: u64,
    /// Since the last report, and of the whole run.
    walk: [Series; 2],
    batches: [Series; 2],
}

impl Times {
    const fn new() -> Self {
        Self {
            frames: 0,
            walk: [Series::new(), Series::new()],
            batches: [Series::new(), Series::new()],
        }
    }

    fn say(&self, when: &str, which: usize) {
        self.walk[which].say(when, "ray-tracing scene walk");
        self.batches[which].say(when, "batch list fills");
    }
}

fn times() -> MutexGuard<'static, Times> {
    TIMES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the two places are timed in this run.
pub fn on() -> bool {
    ON.load(Relaxed)
}

/// Runs the walk, timed if asked.
pub fn walk<R>(run: impl FnOnce() -> R) -> R {
    if !on() {
        return run();
    }
    let began = Instant::now();
    let answer = run();
    WALK_NS.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
    WALKS.fetch_add(1, Relaxed);
    answer
}

/// Nanoseconds of `ticks` over `fills` fills, without what the readings themselves add.
fn fills_ns(ticks: u64, fills: u64, own: u64, ns_per_tick: f64) -> u64 {
    (ticks.saturating_sub(fills * own) as f64 * ns_per_tick) as u64
}

/// Once a frame.
pub fn frame() {
    if !on() {
        return;
    }
    let Some(clock) = CLOCK.get() else { return };
    let take = |count: &AtomicU64| count.swap(0, Relaxed);
    let (walk_ns, walks) = (take(&WALK_NS), take(&WALKS));
    let (ticks, values, fills) = (
        take(&BATCHES.ticks),
        take(&BATCHES.values),
        take(&BATCHES.fills),
    );
    let batch_ns = fills_ns(ticks, fills, clock.own, clock.ns_per_tick());
    let mut times = times();
    for which in 0..2 {
        times.walk[which].frame(walk_ns, walks, 0);
        times.batches[which].frame(batch_ns, fills, values);
    }
    times.frames += 1;
    if times.frames.is_multiple_of(FRAMES_BETWEEN_REPORTS) {
        times.say("last 1800 frames", 0);
        times.walk[0] = Series::new();
        times.batches[0] = Series::new();
    }
}

fn report_exit() {
    times().say("whole run", 1);
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "true" | "yes"
        )
    })
}

/// Reads the switch. `always`: another setting wants the walk's time too. Call once, before the hooks that ask [`on`].
pub fn start(always: bool) {
    if !always && !asked(std::env::var("LARP_RT_GATHER_TIME").ok().as_deref()) {
        return;
    }
    let clock = CLOCK.get_or_init(Clock::start);
    ON.store(true, Release);
    larp_hle::modules::lifecycle::log_at_exit(report_exit);
    tracing::info!(
        own_ticks = clock.own,
        "cpu timing: the ray-tracing scene walk and the batch list fills are timed"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_yes_turns_it_on() {
        assert!(
            ["1", " ON ", "true", "yes"]
                .iter()
                .all(|value| asked(Some(value)))
        );
        assert!(!asked(None));
        assert!(
            ["", "0", "off", "2"]
                .iter()
                .all(|value| !asked(Some(value)))
        );
    }

    #[test]
    fn a_series_has_the_mean_the_hundredth_and_the_longest_frame_of_those_with_the_work() {
        let mut series = Box::new(Series::new());
        for _ in 0..990 {
            series.frame(1_000_000, 1, 10);
            series.frame(0, 0, 0);
        }
        for _ in 0..10 {
            series.frame(30_000_000, 2, 0);
        }
        assert_eq!(
            (series.frames, series.calls, series.values),
            (1000, 1010, 9900)
        );
        assert!((series.mean_ms() - 1.29).abs() < 1e-9);
        assert_eq!(series.p99_ms(), 1.01);
        series.frame(25_000_000, 1, 0);
        assert_eq!(
            series.p99_ms(),
            30.0,
            "past the last bucket: the longest frame"
        );
        assert_eq!(series.max_ns, 30_000_000);
    }

    #[test]
    fn the_readings_own_time_is_taken_off_the_fills() {
        assert_eq!(fills_ns(1000, 10, 40, 0.5), 300);
        assert_eq!(fills_ns(100, 10, 40, 0.5), 0);
    }

    #[test]
    fn the_clock_turns_ticks_into_nanoseconds() {
        let clock = Clock::start();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let rate = clock.ns_per_tick();
        assert!((0.1..2.0).contains(&rate), "{rate}");
    }
}
