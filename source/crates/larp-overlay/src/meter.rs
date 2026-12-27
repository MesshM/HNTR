//! The counter's figures: what the presenting thread notes of each frame
//! ([`FrameRing`]) and what a worker makes of it ([`History`]).
//!
//! Noting a frame is three atomic stores: it allocates nothing and takes no
//! lock.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::perf::{FrameGeneration, Lows};

/// The frames the ring holds: the worker reads it four times a second.
const RING: usize = 4096;
/// The frame times the graph keeps, and their most (menus without a cap).
const GRAPH_OVER_MS: f64 = 12_000.0;
const GRAPH_MAX: usize = 3072;
/// The frames the rates and the time are of: the last second's.
const RATE_OVER_MS: f64 = 1000.0;
/// The frames the lows and the longest frame are of: the last minute's.
const LOWS_OVER_MS: f64 = 60_000.0;
/// The ratio under which frame generation counts as paused: it can stand
/// aside while its generator stays set, and then only the title's own frames
/// are shown. Real ratios are 2 or more; a second paused in part still shows
/// its share.
const PAUSED_BELOW: f64 = 1.1;

struct Slot {
    at_ns: AtomicU64,
    presents: AtomicU64,
}

/// The title's last frames, written by the one thread that presents them and
/// read by the worker.
#[repr(align(64))]
pub struct FrameRing {
    head: AtomicU64,
    slots: [Slot; RING],
}

impl Default for FrameRing {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameRing {
    pub const fn new() -> Self {
        Self {
            head: AtomicU64::new(0),
            slots: [const { Slot { at_ns: AtomicU64::new(0), presents: AtomicU64::new(0) } }; RING],
        }
    }

    /// One of the title's frames was presented at `at_ns`, with `presents`
    /// swap chain presents made so far (generated frames among them).
    pub fn note(&self, at_ns: u64, presents: u64) {
        let n = self.head.load(Ordering::Relaxed);
        let slot = &self.slots[n as usize % RING];
        slot.at_ns.store(at_ns, Ordering::Relaxed);
        slot.presents.store(presents, Ordering::Relaxed);
        self.head.store(n + 1, Ordering::Release);
    }
}

#[derive(Clone, Copy)]
struct Frame {
    ms: f32,
    presents: u64,
}

/// The rates of the last second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate {
    /// The title's own frames a second.
    pub fps: f64,
    pub frame_ms: f32,
    /// Swap chain presents a second in the same time.
    pub presents: f64,
}

/// What the counter is made from, kept by the worker while it shows.
#[derive(Default)]
pub struct History {
    /// The next frame of the ring to read.
    next: u64,
    last: Option<(u64, u64)>,
    /// The last seconds' frame times, for the graph.
    graph: VecDeque<f32>,
    graph_ms: f64,
    /// The last minute's frames, oldest first, and the sum of their times.
    minute: VecDeque<Frame>,
    minute_ms: f64,
}

impl History {
    /// Starts with the next frame noted in `ring`.
    pub fn new(ring: &FrameRing) -> Self {
        Self { next: ring.head.load(Ordering::Acquire), ..Self::default() }
    }

    /// Takes in the frames noted since; whether there was any.
    pub fn read(&mut self, ring: &FrameRing) -> bool {
        let head = ring.head.load(Ordering::Acquire);
        if head == self.next {
            return false;
        }
        // The oldest slot may be written anew as it is read: leave it out.
        self.next = self.next.max(head.saturating_sub(RING as u64 - 1));
        for n in self.next..head {
            let slot = &ring.slots[n as usize % RING];
            self.note(slot.at_ns.load(Ordering::Relaxed), slot.presents.load(Ordering::Relaxed));
        }
        self.next = head;
        true
    }

    fn note(&mut self, at_ns: u64, presents: u64) {
        if let Some((at0, presents0)) = self.last.replace((at_ns, presents))
            && at_ns > at0
        {
            let ms = ((at_ns - at0) as f64 / 1e6) as f32;
            self.record(Frame { ms, presents: presents.saturating_sub(presents0) });
        }
    }

    fn record(&mut self, frame: Frame) {
        let ms = f64::from(frame.ms);
        self.graph.push_back(frame.ms);
        self.graph_ms += ms;
        // Keep the frame straddling the start of each window.
        while self.graph.len() > GRAPH_MAX
            || (self.graph.len() > 1 && self.graph_ms - f64::from(self.graph[0]) >= GRAPH_OVER_MS)
        {
            self.graph_ms -= f64::from(self.graph.pop_front().unwrap_or(0.0));
        }
        self.minute.push_back(frame);
        self.minute_ms += ms;
        while self.minute.len() > 1 && self.minute_ms - f64::from(self.minute[0].ms) >= LOWS_OVER_MS {
            self.minute_ms -= self.minute.pop_front().map_or(0.0, |f| f64::from(f.ms));
        }
    }

    /// The frame times of the graph, oldest first.
    pub fn graph(&self) -> Vec<f32> {
        self.graph.iter().copied().collect()
    }

    pub fn rate(&self) -> Option<Rate> {
        let (mut n, mut presents, mut ms) = (0u32, 0u64, 0.0f64);
        for frame in self.minute.iter().rev() {
            if ms >= RATE_OVER_MS {
                break;
            }
            n += 1;
            presents += frame.presents;
            ms += f64::from(frame.ms);
        }
        (ms > 0.0).then(|| Rate {
            fps: f64::from(n) * 1000.0 / ms,
            frame_ms: (ms / f64::from(n)) as f32,
            presents: presents as f64 * 1000.0 / ms,
        })
    }

    /// The slowest frames of the last minute.
    pub fn lows(&self) -> Option<Lows> {
        frame_lows(self.minute.iter().map(|f| f.ms))
    }
}

/// What `generator` puts on the screen: `shown` frames a second for the
/// title's `fps`. None while it stands aside.
pub fn frame_generation(generator: &str, shown: f64, fps: f64) -> Option<FrameGeneration> {
    if !(fps.is_finite() && shown.is_finite() && fps > 0.0 && shown > 0.0) {
        return None;
    }
    let ratio = shown / fps;
    (ratio >= PAUSED_BELOW).then(|| FrameGeneration {
        backend: generator.into(),
        ratio: ratio.min(9.9) as f32,
        fps: shown.min(9999.0) as f32,
    })
}

/// Frame times (ms) for the 1% low, the 0.1% low and the longest frame: each
/// low is the mean of the slowest fraction. None under 100 frames.
fn frame_lows(times: impl ExactSizeIterator<Item = f32>) -> Option<Lows> {
    let count = times.len();
    if count < 100 {
        return None;
    }
    let mut samples: Vec<_> = times.collect();
    let one = count.div_ceil(100);
    let tenth = count.div_ceil(1000);
    let descending = |a: &f32, b: &f32| b.total_cmp(a);
    samples.select_nth_unstable_by(one - 1, descending);
    let tail = &mut samples[..one];
    tail.sort_unstable_by(descending);
    Some(Lows {
        one_percent_ms: tail.iter().sum::<f32>() / one as f32,
        tenth_percent_ms: tail[..tenth].iter().sum::<f32>() / tenth as f32,
        longest_ms: tail[0],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    fn record(history: &mut History, ms: f32) {
        history.record(Frame { ms, presents: 1 });
    }

    #[test]
    fn frame_lows_match_the_sorted_tail_across_cutoffs_and_ties() {
        for n in [0usize, 99, 100, 101, 200, 999, 1000, 1001, 3600] {
            let mut times: Vec<_> = (0..n).map(|i| (i * 37 % 53 + 5) as f32).collect();
            let got = frame_lows(times.iter().copied());
            if n < 100 {
                assert_eq!(got, None);
                continue;
            }
            times.sort_by(|a, b| b.total_cmp(a));
            let mean = |k: usize| times[..k].iter().sum::<f32>() / k as f32;
            assert_eq!(got, Some(Lows {
                one_percent_ms: mean(n.div_ceil(100)),
                tenth_percent_ms: mean(n.div_ceil(1000)),
                longest_ms: times[0],
            }));
        }
    }

    #[test]
    fn real_and_generated_rates_come_from_the_same_second_of_presents() {
        let ring = FrameRing::new();
        let mut history = History::new(&ring);
        assert!(!history.read(&ring));
        assert_eq!(history.rate(), None);
        // 40 real frames a second, two presents each.
        for i in 0..200u64 {
            ring.note(i * 25 * MS, 1000 + i * 2);
        }
        assert!(history.read(&ring) && !history.read(&ring));
        let rate = history.rate().unwrap();
        assert_eq!(rate, Rate { fps: 40.0, frame_ms: 25.0, presents: 80.0 });
        assert_eq!(
            frame_generation("FSR", rate.presents, rate.fps),
            Some(FrameGeneration { backend: "FSR".into(), ratio: 2.0, fps: 80.0 })
        );
        // The lows are of the title's own frames, not of what is shown.
        assert_eq!(history.lows().unwrap().one_percent_ms, 25.0);
        // The generator pauses: one present each from now on.
        for i in 200..260u64 {
            ring.note(i * 25 * MS, 1200 + i);
        }
        history.read(&ring);
        let rate = history.rate().unwrap();
        assert_eq!((rate.fps, rate.presents), (40.0, 40.0));
        assert_eq!(frame_generation("FSR", rate.presents, rate.fps), None);
    }

    #[test]
    fn a_history_ignores_the_time_before_it_and_survives_a_lapped_ring() {
        let ring = FrameRing::new();
        ring.note(0, 0);
        let mut history = History::new(&ring);
        ring.note(90_000 * MS, 1);
        history.read(&ring);
        assert_eq!(history.rate(), None, "the first frame only starts the clock");
        ring.note(90_010 * MS, 2);
        history.read(&ring);
        assert_eq!(history.rate().unwrap().fps, 100.0);
        for i in 0..3 * RING as u64 {
            ring.note((90_020 + i * 10) * MS, 3 + i);
        }
        history.read(&ring);
        assert_eq!(history.rate().unwrap(), Rate { fps: 100.0, frame_ms: 10.0, presents: 100.0 });
    }

    #[test]
    fn graph_retains_twelve_seconds_across_rates() {
        for fps in [60usize, 120] {
            let mut h = History::default();
            record(&mut h, 41.7);
            for _ in 0..14 * fps {
                record(&mut h, 1000.0 / fps as f32);
            }
            assert!(h.graph.len().abs_diff(12 * fps) <= 1);
            assert!(h.graph_ms >= GRAPH_OVER_MS && h.graph_ms - f64::from(h.graph[0]) < GRAPH_OVER_MS);
            assert!(!h.graph().contains(&41.7));
            assert_eq!(h.minute.front().unwrap().ms, 41.7);
        }
    }

    #[test]
    fn graph_caps_fast_frames_and_keeps_a_single_long_stall() {
        let mut h = History::default();
        record(&mut h, 9.0);
        for _ in 0..GRAPH_MAX {
            record(&mut h, 1.0);
        }
        assert_eq!((h.graph.len(), h.graph_ms), (GRAPH_MAX, GRAPH_MAX as f64));
        record(&mut h, 13_000.0);
        assert_eq!((h.graph(), h.graph_ms), (vec![13_000.0], 13_000.0));
        assert_eq!(h.minute.len(), GRAPH_MAX + 2);
    }

    #[test]
    fn windows_recover_after_an_overnight_suspend() {
        let mut h = History::default();
        record(&mut h, 16.5);
        record(&mut h, 12.0 * 60.0 * 60.0 * 1000.0);
        // At 12 hours, adding 12.5 ms to an f32 total loses 0.5 ms per frame.
        for _ in 0..4_800 {
            record(&mut h, 12.5);
        }
        assert_eq!((h.graph.len(), h.graph_ms), (960, GRAPH_OVER_MS));
        assert_eq!((h.minute.len(), h.minute_ms), (4_800, LOWS_OVER_MS));
    }

    #[test]
    fn the_rate_is_of_the_last_second_and_the_lows_of_the_last_minute() {
        let mut h = History::default();
        record(&mut h, 20.0);
        record(&mut h, 30.0);
        assert_eq!(h.rate().unwrap(), Rate { fps: 40.0, frame_ms: 25.0, presents: 40.0 });
        assert_eq!(h.lows(), None);
        // The outlier before this second affects the lows but not the rate.
        let mut h = History::default();
        record(&mut h, 100.0);
        (0..40).for_each(|_| record(&mut h, 10.0));
        (0..120).for_each(|_| record(&mut h, 5.0));
        let rate = h.rate().unwrap();
        assert_eq!((rate.fps, rate.frame_ms), (160.0, 6.25));
        assert_eq!(h.lows(), Some(Lows { one_percent_ms: 55.0, tenth_percent_ms: 100.0, longest_ms: 100.0 }));
    }

    #[test]
    fn generation_omits_paused_and_invalid_seconds_and_bounds_outliers() {
        let estimate = |shown, fps| frame_generation("FSR", shown, fps).map(|fg| (fg.ratio, fg.fps));
        for (shown, fps) in [(109.0, 100.0), (1.0, 0.0), (0.0, 1.0), (f64::NAN, 1.0), (1.0, f64::INFINITY)] {
            assert_eq!(estimate(shown, fps), None);
        }
        assert_eq!(estimate(110.0, 100.0), Some((1.1, 110.0)));
        assert_eq!(estimate(1e9, 1e-3), Some((9.9, 9999.0)));
    }
}
