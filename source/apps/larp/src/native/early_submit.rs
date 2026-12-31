//! `LARP_EARLY_SUBMIT=1|idle`: a list that the title's render thread hands on goes to the submit thread at once.
//!
//! The title puts a handed list aside in a group and sends the group only at a list with its own flag, or at 32 entries.
//! So finished lists wait for a later one, and the card may have nothing to do. Here the title's hand-on runs first,
//! unchanged; then, when entries are left in the group, the title's own send is called with the title's own group. Order,
//! waits and signals stay the title's.
//!
//! Every send costs more here than in EngineHook: each one becomes submissions of `larp_gpu`'s host, with their planning
//! and their lock. So the log says at the end how many were added a frame, and `idle` only sends when the graphics queue
//! has run everything it was given, once for each time it catches up.
//!
//! The call is inside title+0x43C38A0, which HNTR runs from `subrender` as the title has it. The hand-on
//! (title+0x51706A0) goes on to title+0x2A42D0, where `heap_events` has marked the lists' memory before they can be sent.
//!
//! From EngineHook 3.3.0 (`enginehook-adapter/src/early_submit` and `sites/early-submit.toml`), Copyright (C) 2026 the
//! EngineHook project, GPL-3.0-or-later. `idle` and the counts are HNTR's.

use std::sync::atomic::{
    AtomicBool, AtomicU64, AtomicUsize,
    Ordering::{Relaxed, Release},
};

use crate::guards::title_code::{self, Site};

const SWITCH: &str = "LARP_EARLY_SUBMIT";

/// The render thread's loop over the lists that are ready, whole: the hand-on's call is in it.
const LOOP: Site = Site {
    at: 0x43C_3D48,
    bytes: &[
        0x4C, 0x89, 0xF1, 0x49, 0x8D, 0x6E, 0xD8, 0xE8, 0xBC, 0x91, 0x1E, 0x01, 0x49, 0x8B, 0x4E,
        0xF0, 0xE8, 0x73, 0x47, 0xDB, 0xFB, 0x49, 0x8B, 0x4E, 0xE8, 0x4C, 0x89, 0x79, 0x18, 0x48,
        0x89, 0x69, 0x20, 0xE8, 0x32, 0xC9, 0xDA, 0x00, 0x49, 0x83, 0xC6, 0x30, 0x49, 0xFF, 0xCC,
        0x75,
    ],
};
const CALL_AT: usize = 0x43C_3D69;
const CALL: [u8; 5] = [0xE8, 0x32, 0xC9, 0xDA, 0x00];
const HAND_ON: usize = 0x517_06A0;
/// The send's start: it takes the group in rcx and reads its two counters first.
const SEND: Site = Site {
    at: 0x50B_B280,
    bytes: &[
        0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x58, 0x8B, 0xA9, 0x3C,
        0x50, 0x00, 0x00, 0x8B, 0x81, 0x38, 0x50, 0x00, 0x00,
    ],
};
/// Where the title names the group and its two counters: `lea r13`, `mov eax` (put) and `sub eax` (sent).
const NAMES: [Site; 3] = [
    Site {
        at: 0x2A_4354,
        bytes: &[0x4C, 0x8D, 0x2D, 0x3D, 0xCB, 0x33, 0x07],
    },
    Site {
        at: 0x2A_448E,
        bytes: &[0x8B, 0x05, 0x40, 0x1A, 0x34, 0x07],
    },
    Site {
        at: 0x2A_450F,
        bytes: &[0x2B, 0x05, 0xBB, 0x19, 0x34, 0x07],
    },
];
const GROUP: usize = 0x75E_0E98;
/// In the group: entries sent and entries put, both below 256.
const SENT_AT: usize = 0x5038;
const PUT_AT: usize = 0x503C;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Off,
    Always,
    /// Only when the graphics queue has nothing left to run.
    Idle,
}

impl Mode {
    /// `None`: a value that says nothing.
    fn of(value: Option<&str>) -> Option<Self> {
        match value.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            None | Some("" | "0" | "off" | "false" | "no") => Some(Self::Off),
            Some("1" | "on" | "true" | "yes") => Some(Self::Always),
            Some("idle") => Some(Self::Idle),
            Some(_) => None,
        }
    }
}

/// The image, set before the call is redirected.
static BASE: AtomicUsize = AtomicUsize::new(0);
static PLACED: AtomicBool = AtomicBool::new(false);
static ONLY_IDLE: AtomicBool = AtomicBool::new(false);
/// `idle`: the last signal of the graphics queue at which a group was sent here.
static SENT_BEHIND: AtomicU64 = AtomicU64::new(u64::MAX);

/// Frames; lists handed on; of them, the ones that left entries in the group; groups sent here.
static FRAMES: AtomicU64 = AtomicU64::new(0);
static HANDED: AtomicU64 = AtomicU64::new(0);
static WAITING: AtomicU64 = AtomicU64::new(0);
static SENT: AtomicU64 = AtomicU64::new(0);

type HandOn = unsafe extern "system" fn(usize, usize, usize, usize) -> usize;
type Send = unsafe extern "system" fn(usize, *mut u64, usize) -> i64;

/// The entries in the title's group.
///
/// # Safety
/// `group` is the title's group.
unsafe fn waiting(group: usize) -> u32 {
    // SAFETY: by the contract; aligned 32-bit words that the calling thread alone writes.
    let [sent, put] =
        [SENT_AT, PUT_AT].map(|at| unsafe { ((group + at) as *const u32).read_volatile() });
    put.wrapping_sub(sent) & 0xFF
}

/// Whether a group that waits goes now. `caught_up`: the graphics queue's last signal, when it has run all of its work.
/// The submit thread takes a moment to pass a group on, and meanwhile the queue still looks idle: so once a signal.
fn goes(only_idle: bool, caught_up: impl FnOnce() -> Option<u64>, sent_behind: &AtomicU64) -> bool {
    !only_idle || caught_up().is_some_and(|signal| sent_behind.swap(signal, Relaxed) != signal)
}

/// In place of the render thread's call of the hand-on, with its registers.
unsafe extern "system" fn hand_on(a: usize, b: usize, c: usize, d: usize) -> usize {
    let base = BASE.load(Relaxed);
    let group = base + GROUP;
    // SAFETY: the title's function, group and send, named by the code compared in `place`.
    unsafe {
        let answer = std::mem::transmute::<usize, HandOn>(base + HAND_ON)(a, b, c, d);
        HANDED.fetch_add(1, Relaxed);
        if waiting(group) != 0 {
            WAITING.fetch_add(1, Relaxed);
            if goes(
                ONLY_IDLE.load(Relaxed),
                larp_gpu::graphics_caught_up,
                &SENT_BEHIND,
            ) {
                let mut token = 0u64;
                std::mem::transmute::<usize, Send>(base + SEND.at)(group, &mut token, 0);
                SENT.fetch_add(1, Relaxed);
            }
        }
        answer
    }
}

/// Once a frame.
pub fn frame() {
    if PLACED.load(Relaxed) {
        FRAMES.fetch_add(1, Relaxed);
    }
}

fn report_exit() {
    let [frames, handed, waiting, sent] =
        [&FRAMES, &HANDED, &WAITING, &SENT].map(|count| count.load(Relaxed));
    let a_frame = |n: u64| (n as f64 / frames.max(1) as f64 * 100.0).round() / 100.0;
    tracing::info!(
        frames,
        handed,
        waiting,
        sent,
        handed_a_frame = a_frame(handed),
        sent_a_frame = a_frame(sent),
        "early submit: groups sent ahead of the title"
    );
}

/// # Safety
/// `base` is the mapped image of the build, before any title thread runs.
unsafe fn place(base: usize, mode: Mode) -> Result<(), String> {
    let [group, put, sent] = &NAMES;
    // SAFETY: by the contract.
    unsafe { title_code::compare(base, &[&LOOP, &SEND, group, put, sent]) }?;
    BASE.store(base, Relaxed);
    ONLY_IDLE.store(mode == Mode::Idle, Relaxed);
    // SAFETY: a direct call compared above; the hook takes and answers what the title's function does.
    unsafe { larp_loader::call_site(base + CALL_AT, &CALL, hand_on as *const () as usize) }
        .map_err(|e| e.to_string())
}

/// Puts the hook in the image at `base`, if it is the build it was written for. Call once, before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    let Some(mode) = Mode::of(std::env::var(SWITCH).ok().as_deref()) else {
        tracing::warn!("early submit: {SWITCH} takes 1 or idle; the title sends its groups itself");
        return;
    };
    if mode == Mode::Off {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(title_code::BUILD) {
        tracing::warn!("early submit: the game is of another build; it sends its groups itself");
        return;
    }
    // SAFETY: the mapped image of the build, before any title thread runs.
    match unsafe { place(base, mode) } {
        Ok(()) => {
            PLACED.store(true, Release);
            larp_hle::modules::lifecycle::log_at_exit(report_exit);
            tracing::info!(
                only_idle = mode == Mode::Idle,
                "early submit: lists go to the submit thread when handed on"
            );
        }
        Err(why) => {
            tracing::warn!("early submit: not placed: {why}; the title sends its groups itself")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_names_the_mode() {
        let of = |value| Mode::of(value);
        assert_eq!([None, Some(""), Some("0")].map(of), [Some(Mode::Off); 3]);
        assert_eq!(
            [Some("1"), Some(" IDLE "), Some("2")].map(of),
            [Some(Mode::Always), Some(Mode::Idle), None]
        );
    }

    #[test]
    fn the_sites_name_the_functions_the_group_and_its_counters() {
        let target = |site: &Site| {
            let distance = i32::from_le_bytes(*site.bytes.last_chunk().unwrap());
            (site.at + site.bytes.len()).wrapping_add_signed(distance as isize)
        };
        assert_eq!(LOOP.bytes[CALL_AT - LOOP.at..][..5], CALL);
        assert_eq!(
            target(&Site {
                at: CALL_AT,
                bytes: &CALL
            }),
            HAND_ON
        );
        assert_eq!(
            [0, 1, 2].map(|n| target(&NAMES[n])),
            [GROUP, GROUP + PUT_AT, GROUP + SENT_AT]
        );
        assert_eq!(SEND.bytes[14..18], (PUT_AT as u32).to_le_bytes());
        assert_eq!(SEND.bytes[20..24], (SENT_AT as u32).to_le_bytes());
    }

    #[test]
    fn idle_sends_once_each_time_the_queue_catches_up() {
        let behind = AtomicU64::new(u64::MAX);
        let goes = |caught_up| goes(true, || caught_up, &behind);
        assert_eq!(
            [None, Some(4), Some(4), None, Some(4), Some(5), Some(5)].map(goes),
            [false, true, false, false, false, true, false]
        );
        assert!(super::goes(
            false,
            || unreachable!("the queue is not asked"),
            &behind
        ));
    }

    #[cfg(windows)]
    #[test]
    fn the_titles_send_follows_its_hand_on_only_when_entries_wait() {
        use crate::guards::title_code::image::Image;
        use std::sync::Mutex;

        static CALLS: Mutex<Vec<(&str, usize)>> = Mutex::new(Vec::new());
        fn counter(at: usize) -> *mut u32 {
            (BASE.load(Relaxed) + GROUP + at) as *mut u32
        }
        /// Puts as many entries in the group as its second argument says.
        extern "system" fn title_hand_on(record: usize, put: usize, _: usize, _: usize) -> usize {
            CALLS.lock().unwrap().push(("hand on", record));
            // SAFETY: the test's image.
            unsafe { counter(PUT_AT).write((counter(PUT_AT).read() + put as u32) & 0xFF) };
            record + 1
        }
        extern "system" fn title_send(group: usize, token: *mut u64, third: usize) -> i64 {
            assert_eq!((group, third), (BASE.load(Relaxed) + GROUP, 0));
            CALLS.lock().unwrap().push(("send", 0));
            // SAFETY: the test's image and the caller's word.
            unsafe {
                token.write(7);
                counter(SENT_AT).write(counter(PUT_AT).read());
            }
            0
        }
        unsafe fn place_always(base: usize) -> Result<(), String> {
            // SAFETY: by the caller.
            unsafe { place(base, Mode::Always) }
        }

        let [group, put, sent] = &NAMES;
        let sites = [&LOOP, &SEND, group, put, sent];
        Image::new(&sites).refuses_other_code(&sites, place_always);
        let image = Image::new(&sites);
        // SAFETY: the test's own image.
        unsafe { place_always(image.base) }.unwrap();
        assert_ne!(image.read(CALL_AT, 5), CALL);
        for (rva, own) in [
            (HAND_ON, title_hand_on as *const () as usize),
            (SEND.at, title_send as *const () as usize),
        ] {
            let mut jump = vec![0xFF, 0x25, 0, 0, 0, 0];
            jump.extend(own.to_le_bytes());
            image.write(rva, &jump);
        }
        // The counters wrap at 256.
        for at in [SENT_AT, PUT_AT] {
            image.write(GROUP + at, &250u32.to_le_bytes());
        }
        let run = |record: usize, put: usize| {
            CALLS.lock().unwrap().clear();
            // SAFETY: the hook over the test's image.
            assert_eq!(unsafe { hand_on(record, put, 0, 0) }, record + 1);
            std::mem::take(&mut *CALLS.lock().unwrap())
        };
        assert_eq!(run(40, 9), [("hand on", 40), ("send", 0)]);
        assert_eq!(run(50, 0), [("hand on", 50)], "nothing waits");
        assert_eq!(run(60, 1), [("hand on", 60), ("send", 0)]);
    }
}
