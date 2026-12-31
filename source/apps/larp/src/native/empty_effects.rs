//! The work that reads the effects' visibility target, left out while the target holds nothing but the zero it was just
//! cleared to.
//!
//! One pass of the title (title+0x3355630) clears that target and draws the effects of the frame into it. Right after it the
//! title sorts the screen's tiles by what the target holds and shades the tiles that have an effect (title+0x150ED50).
//! With a target of zeros there is no such tile: two indirect dispatches of nothing, after one over the whole screen.
//!
//! **Only within one pass.** The call is left out when all of this happened since the pass began, on this thread:
//! the title recorded its own clear of the target, the set of effects was empty when the pass began and still is, and
//! neither of the title's two counts of effect draws, which the pass itself sets to 0, has moved. Nothing is concluded from
//! the frame before.
//!
//! **The clear stays.** EngineHook also leaves out the clear while the target still holds the zero of an earlier frame.
//! That does not hold here. The title makes the target (title+0x577A4D0) as one that lives from pass 0x2E to pass 0x2E of
//! its alias pool, so every frame it comes into use out of the undefined layout, with the clear as what gives it its
//! content, and between two frames its pages belong to other targets. HNTR passes those barriers on as they are, and may
//! share the memory between the host's textures too (`larp_gpu`'s `poolheap`).
//!
//! From EngineHook 3.3.0 (`enginehook-adapter/src/wide_clear` and `sites/wide-clear.toml`), Copyright (C) 2026 the
//! EngineHook project, GPL-3.0-or-later. In HNTR it is off unless `LARP_SKIP_EMPTY_EFFECTS=1`.

use std::cell::Cell;
use std::sync::atomic::{
    AtomicU64, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use crate::guards::title_code::{self, Site, Unset};

/// The call at the start of the pass where the title sets its two counts of draws to 0.
const BEGIN_CALL: [u8; 5] = [0xE8, 0x24, 0x01, 0xCC, 0xFE];
const BEGIN: Site = Site {
    at: 0x335_5677,
    bytes: &BEGIN_CALL,
};
const BEGIN_TO: usize = 0x201_57A0;
/// The call that binds the target and clears it. (The title has another for a second pass in a frame, without the clear.)
const CLEAR_CALL: [u8; 5] = [0xE8, 0x9B, 0x00, 0x00, 0x00];
const CLEAR: Site = Site {
    at: 0xCF_0350,
    bytes: &CLEAR_CALL,
};
const CLEAR_TO: usize = 0xCF_03F0;
/// The pass and, right behind it, the call of the work that reads the target. The title uses no result of either.
const READ_CALL: [u8; 5] = [0xE8, 0x24, 0x88, 0x27, 0xFE];
const PASS_AND_READ: Site = Site {
    at: 0x329_6522,
    bytes: &[0xE8, 0x09, 0xF1, 0x0B, 0x00, 0xE8, 0x24, 0x88, 0x27, 0xFE],
};
const READ_AT: usize = PASS_AND_READ.at + 5;
const READ_TO: usize = 0x150_ED50;
/// Instructions that name the globals read here: `inc` of the set's count, the two loads of the counts of draws, the
/// `mov qword, 0` that clears both, and the test of the tiled way of the work ([`TILED`]).
const NAMES: [Site; 5] = [
    Site {
        at: 0x44_5AA0,
        bytes: &[0xFF, 0x05, 0x26, 0x31, 0xD4, 0x08],
    },
    Site {
        at: 0x4F8_0411,
        bytes: &[0x44, 0x8B, 0x35, 0xC4, 0x87, 0x20, 0x04],
    },
    Site {
        at: 0x4F8_0520,
        bytes: &[0x44, 0x8B, 0x35, 0xB9, 0x86, 0x20, 0x04],
    },
    Site {
        at: 0x201_57DD,
        bytes: &[
            0x48, 0xC7, 0x05, 0xF4, 0x33, 0x17, 0x07, 0x00, 0x00, 0x00, 0x00,
        ],
    },
    Site {
        at: 0x150_EF25,
        bytes: &[0x80, 0x3D, 0x9C, 0xDC, 0x62, 0x09, 0x00],
    },
];
/// Effects in the set.
const ENTRIES: usize = 0x918_8BCC;
/// Effect draws since the pass began: of the main view, of the others.
const DRAWN: [usize; 2] = [0x918_8BDC, 0x918_8BE0];
/// Whether the work goes by tiles. The other way it is one draw over the whole screen, which is left to the title.
const TILED: usize = 0xAB3_CBC8;

/// The image, set before any hook goes in.
static BASE: AtomicUsize = AtomicUsize::new(0);
/// Calls of the work: left out, made.
static LEFT_OUT: AtomicU64 = AtomicU64::new(0);
static MADE: AtomicU64 = AtomicU64::new(0);

/// What the pass that this thread records has done so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Pass {
    /// The set was empty when it began.
    began_empty: bool,
    /// The title recorded its clear of a target.
    cleared: bool,
}

thread_local! {
    static PASS: Cell<Pass> = const { Cell::new(Pass { began_empty: false, cleared: false }) };
}

/// The title's globals at the call of the work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Now {
    effects: u32,
    drawn: [u32; 2],
    tiled: bool,
}

impl Pass {
    /// Whether the target can hold nothing but the zero of this pass's own clear.
    fn holds_only_zero(self, now: Now) -> bool {
        self.began_empty && self.cleared && now.effects == 0 && now.drawn == [0; 2]
    }
}

fn title(rva: usize) -> usize {
    BASE.load(Acquire) + rva
}

/// # Safety
/// `rva` is a mapped global of the title of that type.
unsafe fn global<T: Copy>(rva: usize) -> T {
    // SAFETY: by the contract. The title writes them on this thread, or while no pass is recorded.
    unsafe { (title(rva) as *const T).read_volatile() }
}

type Plain = unsafe extern "system" fn(usize, usize, usize, usize) -> usize;
type Clear = unsafe extern "system" fn(usize, u32, *const usize, usize, u8, u8, u8) -> usize;

unsafe extern "system" fn pass_begins(a1: usize, a2: usize, a3: usize, a4: usize) -> usize {
    // SAFETY: globals and function named by the instructions compared in `place`.
    unsafe {
        PASS.set(Pass {
            began_empty: global::<u32>(ENTRIES) == 0,
            cleared: false,
        });
        std::mem::transmute::<usize, Plain>(title(BEGIN_TO))(a1, a2, a3, a4)
    }
}

unsafe extern "system" fn bind_and_clear(
    list: usize,
    count: u32,
    targets: *const usize,
    depth: usize,
    colour: u8,
    clear_depth: u8,
    read_only: u8,
) -> usize {
    // SAFETY: the title's array of one target, null when it has none; and its own function and arguments.
    unsafe {
        let cleared = colour != 0 && count != 0 && targets.read() != 0;
        PASS.set(Pass {
            cleared,
            ..PASS.get()
        });
        let own = std::mem::transmute::<usize, Clear>(title(CLEAR_TO));
        own(list, count, targets, depth, colour, clear_depth, read_only)
    }
}

unsafe extern "system" fn target_read(a1: usize, a2: usize, a3: usize, a4: usize) -> usize {
    // Used once: a call that no pass came before is never left out.
    let pass = PASS.take();
    // SAFETY: globals and function named by the instructions compared in `place`.
    unsafe {
        let now = Now {
            effects: global(ENTRIES),
            drawn: [global(DRAWN[0]), global(DRAWN[1])],
            tiled: global::<u8>(TILED) != 0,
        };
        if now.tiled && pass.holds_only_zero(now) {
            if LEFT_OUT.fetch_add(1, Relaxed) == 0 {
                tracing::info!("empty effects: first pass without effects, its reading left out");
            }
            return 0;
        }
        MADE.fetch_add(1, Relaxed);
        std::mem::transmute::<usize, Plain>(title(READ_TO))(a1, a2, a3, a4)
    }
}

fn report_exit() {
    let (left_out, made) = (LEFT_OUT.load(Relaxed), MADE.load(Relaxed));
    tracing::info!(
        left_out,
        made,
        "empty effects: readings of the effects' target"
    );
}

/// # Safety
/// `base` is the mapped image of the build, before any title thread runs.
unsafe fn place(base: usize) -> Result<(), String> {
    let mut sites = vec![&BEGIN, &CLEAR, &PASS_AND_READ];
    sites.extend(&NAMES);
    // SAFETY: by the contract.
    unsafe { title_code::compare(base, &sites) }?;
    BASE.store(base, Release);
    let calls = [
        (BEGIN.at, &BEGIN_CALL, pass_begins as *const () as usize),
        (CLEAR.at, &CLEAR_CALL, bind_and_clear as *const () as usize),
        (READ_AT, &READ_CALL, target_read as *const () as usize),
    ];
    for (at, call, hook) in calls {
        // The reading's hook goes in last: without the two before it every call is made, as the title has it.
        // SAFETY: a direct call compared above; the hook takes and answers what the title's function does.
        unsafe { larp_loader::call_site(base + at, call, hook) }.map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Puts the hooks in the image at `base`, if it is the build they were written for. Call once, before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    title_code::guard(
        blake3_hex,
        "LARP_SKIP_EMPTY_EFFECTS",
        Unset::Off,
        "leaving out the reading of an empty effects' target",
        "the title reads it every frame",
        || {
            // SAFETY: the mapped image of the build, before any title thread runs.
            unsafe { place(base) }?;
            larp_hle::modules::lifecycle::log_at_exit(report_exit);
            Ok(())
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(at: usize, code: &[u8]) -> usize {
        let distance = i32::from_le_bytes(*code.last_chunk().unwrap());
        (at + code.len()).wrapping_add_signed(distance as isize)
    }

    #[test]
    fn the_sites_name_the_functions_and_the_globals() {
        assert_eq!(target(BEGIN.at, &BEGIN_CALL), BEGIN_TO);
        assert_eq!(target(CLEAR.at, &CLEAR_CALL), CLEAR_TO);
        assert_eq!(
            target(PASS_AND_READ.at, &PASS_AND_READ.bytes[..5]),
            0x335_5630
        );
        assert_eq!(PASS_AND_READ.bytes[5..], READ_CALL);
        assert_eq!(target(READ_AT, &READ_CALL), READ_TO);
        assert_eq!(target(NAMES[0].at, NAMES[0].bytes), ENTRIES);
        assert_eq!([1, 2].map(|n| target(NAMES[n].at, NAMES[n].bytes)), DRAWN);
        // Eight bytes of zero: both counts. The immediate behind the displacement counts for the address.
        assert_eq!(target(NAMES[3].at, &NAMES[3].bytes[..7]) + 4, DRAWN[0]);
        assert_eq!(DRAWN[0] + 4, DRAWN[1]);
        assert_eq!(target(NAMES[4].at, &NAMES[4].bytes[..6]) + 1, TILED);
    }

    const NOTHING: Now = Now {
        effects: 0,
        drawn: [0; 2],
        tiled: true,
    };

    #[test]
    fn only_a_cleared_pass_without_effects_or_draws_leaves_zero() {
        let pass = |began_empty, cleared| Pass {
            began_empty,
            cleared,
        };
        assert!(pass(true, true).holds_only_zero(NOTHING));
        assert!(
            !pass(true, false).holds_only_zero(NOTHING),
            "a second pass of the frame has no clear"
        );
        assert!(
            !pass(false, true).holds_only_zero(NOTHING),
            "effects when it began"
        );
        assert!(!Pass::default().holds_only_zero(NOTHING), "no pass");
        assert!(!pass(true, true).holds_only_zero(Now {
            effects: 1,
            ..NOTHING
        }));
        assert!(!pass(true, true).holds_only_zero(Now {
            drawn: [1, 0],
            ..NOTHING
        }));
        assert!(!pass(true, true).holds_only_zero(Now {
            drawn: [0, 1],
            ..NOTHING
        }));
    }

    #[cfg(windows)]
    #[test]
    fn the_calls_reach_the_title_and_only_the_reading_of_zeros_is_left_out() {
        use crate::guards::title_code::image::Image;
        use std::sync::Mutex;

        static CALLS: Mutex<Vec<(&str, [usize; 7])>> = Mutex::new(Vec::new());
        extern "system" fn begin(_: usize, _: usize, _: usize, _: usize) -> usize {
            // As the title's: both counts of draws to 0.
            for rva in DRAWN {
                // SAFETY: a global of the test's image.
                unsafe { (title(rva) as *mut u32).write(0) };
            }
            5
        }
        extern "system" fn clear(
            a: usize,
            b: u32,
            c: *const usize,
            d: usize,
            e: u8,
            f: u8,
            g: u8,
        ) -> usize {
            CALLS.lock().unwrap().push((
                "clear",
                [a, b as usize, c as usize, d, e.into(), f.into(), g.into()],
            ));
            77
        }
        extern "system" fn read(a: usize, b: usize, c: usize, d: usize) -> usize {
            CALLS.lock().unwrap().push(("read", [a, b, c, d, 0, 0, 0]));
            9
        }

        let mut sites = vec![&BEGIN, &CLEAR, &PASS_AND_READ];
        sites.extend(&NAMES);
        Image::new(&sites).refuses_other_code(&sites, place);

        let image = Image::new(&sites);
        for (rva, own) in [
            (BEGIN_TO, begin as *const () as usize),
            (CLEAR_TO, clear as *const () as usize),
            (READ_TO, read as *const () as usize),
        ] {
            let mut jump = vec![0xFF, 0x25, 0, 0, 0, 0];
            jump.extend(own.to_le_bytes());
            image.write(rva, &jump);
        }
        for rva in [ENTRIES, DRAWN[0], DRAWN[1]] {
            image.write(rva, &[0; 4]);
        }
        image.write(TILED, &[1]);
        // SAFETY: the test's own image.
        unsafe { place(image.base) }.unwrap();

        let object = [0usize; 2];
        let (bound, none) = ([object.as_ptr() as usize], [0usize]);
        let run = |targets: &[usize; 1], colour: u8, during: &dyn Fn()| {
            CALLS.lock().unwrap().clear();
            // SAFETY: the hooks over the test's image.
            unsafe {
                assert_eq!(pass_begins(1, 2, 3, 4), 5);
                assert_eq!(
                    bind_and_clear(11, 1, targets.as_ptr(), 13, colour, 0, 1),
                    77
                );
                during();
                target_read(6, 7, 8, 9);
            }
            let calls = std::mem::take(&mut *CALLS.lock().unwrap());
            let clear = [11, 1, targets.as_ptr() as usize, 13, colour.into(), 0, 1];
            assert_eq!(
                calls[0],
                ("clear", clear),
                "the title's clear is always made, as it asked for it"
            );
            match calls[1..] {
                [] => false,
                [("read", [6, 7, 8, 9, ..])] => true,
                ref other => panic!("{other:?}"),
            }
        };
        let count = |rva: usize, value: u32| image.write(rva, &value.to_le_bytes());
        assert!(!run(&bound, 1, &|| ()), "nothing drawn: left out");
        assert!(run(&bound, 0, &|| ()), "a pass without its clear");
        assert!(run(&none, 1, &|| ()), "no target");
        assert!(run(&bound, 1, &|| count(DRAWN[0], 1)));
        assert!(run(&bound, 1, &|| count(DRAWN[1], 1)));
        assert!(
            run(&bound, 1, &|| count(ENTRIES, 2)),
            "an effect joined during the pass"
        );
        assert!(
            run(&bound, 1, &|| count(ENTRIES, 0)),
            "and was there when this one began"
        );
        assert!(!run(&bound, 1, &|| ()));
        image.write(TILED, &[0]);
        assert!(run(&bound, 1, &|| ()), "not by tiles");
        image.write(TILED, &[1]);
        // SAFETY: as above.
        assert_eq!(
            unsafe { target_read(6, 7, 8, 9) },
            9,
            "a reading with no pass before it"
        );
        BASE.store(0, Release);
    }
}
