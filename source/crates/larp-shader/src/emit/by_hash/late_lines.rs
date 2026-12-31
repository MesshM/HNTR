//! `LARP_LIGHT_LATE_LINES`: the tiled lights work a value out where it is used, not in front of
//! the conditions and loops before it.
//!
//! What is worked out in front of a condition or a loop and used behind it holds its registers all
//! the way. In the three programs with most registers alive, such values can cost a wave. The
//! translator already moves the lines that need one register or none
//! (`bitcode::opt`, `sink_to_lca`); arithmetic of two or three values it leaves, for a program in
//! general may lose by it. For these three it moves those too (`sink_to_lca_deep`, until now only
//! for NVIDIA hosts), next to the first place that all their uses go through.
//!
//! The values are the title's: only pure operations move, each with its own operands and flags,
//! `Mul` and `Add` stay two operations, no line goes into a loop it was not in, and what a slope
//! or a sample with the quad's level is made from stays, since those need every lane of the quad.
//! No read of memory moves but that of a constant buffer's fixed row, which no shader writes.
//!
//! The driver's compiler moves a line only among those next to it, not past a branch. That is what
//! EngineHook found on its own build of these programs; here it is not measured yet.
//!
//! The idea and the three programs are EngineHook's
//! (`crates/enginehook-shader-tuning/src/late_lines.rs`, GPL-3.0-or-later).

use super::word_edits::{asked, note};
use std::cell::Cell;
use std::sync::OnceLock;

const VAR: &str = "LARP_LIGHT_LATE_LINES";

/// The lights of a tile on the picture (`TL_PS_*`).
const PROGRAMS: [u64; 3] = [
    0x1cd9_bc63_4417_a981,
    0x48e7_4d16_cbfa_45e3,
    0x6118_bc6c_af96_212f,
];

thread_local! {
    static OVERRIDE: Cell<Option<bool>> = const { Cell::new(None) };
}

fn asked_for() -> bool {
    static ENV: OnceLock<bool> = OnceLock::new();
    OVERRIDE
        .get()
        .unwrap_or_else(|| *ENV.get_or_init(|| asked(VAR)))
}

/// Whether the program with this hash has its lines moved.
pub(in crate::emit) fn on(hash: u64) -> bool {
    PROGRAMS.contains(&hash) && asked_for()
}

/// [`on`], for the key of a kept translation: says in the log that the rule is on.
pub(in crate::emit) fn keyed(hash: u64) -> bool {
    let on = on(hash);
    if on {
        note(VAR, hash, "applied");
    }
    on
}

#[cfg(test)]
pub(in crate::emit) fn with_late_lines<R>(on: bool, f: impl FnOnce() -> R) -> R {
    crate::with_translation_setting(&OVERRIDE, Some(on), f)
}

#[cfg(test)]
mod tests {
    use super::super::word_edits::testing;
    use super::*;

    #[test]
    fn only_the_three_lights_and_only_when_asked_for() {
        for hash in PROGRAMS {
            assert!(with_late_lines(true, || on(hash)));
            assert!(!with_late_lines(false, || on(hash)));
            assert!(!with_late_lines(true, || on(hash ^ 1)));
        }
        assert!(!with_late_lines(true, || on(0)));
    }

    #[test]
    fn the_titles_programs_are_translated_and_keyed_apart() {
        for hash in PROGRAMS {
            let Some(bytes) = testing::container(hash) else {
                return;
            };
            let with = |on| {
                with_late_lines(on, || {
                    (
                        crate::emit::translate(&bytes).unwrap().dxil,
                        crate::emit::rules_for(&bytes),
                    )
                })
            };
            let ((off, off_key), (moved, moved_key)) = (with(false), with(true));
            assert_ne!(off, moved, "{hash:016x}");
            assert_ne!(off_key, moved_key, "{hash:016x}");
        }
    }
}
