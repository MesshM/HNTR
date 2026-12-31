//! `LARP_GI_ONE_TEXEL`: the last step of the indirect light does not read a depth again that it
//! has already.
//!
//! The two programs (`FinalGather_0_1_1_0`, `FinalGather_1_1_1_0`) read the depth of their own
//! pixel, to leave out the sky, and then the depth at the pixel's place in the picture of full
//! size, of the same view (the descriptor at 0xac0 of the first table). Where the step runs at full
//! size, that is the same texel. The program does not know, so each lane compares the two places,
//! and only one with another place reads. No size is taken for granted.
//!
//! The value is the title's: the same texel of the same view, which the program does not write,
//! gives the same number. The title's other source at that place (the view at 0xbc0, without its
//! sign) keeps its read. The first depth waits in v100, which nothing in the program uses, nor
//! the code of `gi_probes` for the same programs (v64 to v94). s100 to s102 hold a value only
//! between the first word of the block and its last.
//!
//! The driver cannot do this by itself: that the two places are the same hangs on numbers that
//! only the constant buffer has.
//!
//! The idea is EngineHook's (`crates/enginehook-shader-tuning/src/one_texel.rs`,
//! GPL-3.0-or-later), written here anew for the title's own code.

use super::word_edits::{Edit, Patch, applying, asked};
use crate::dxbc::Container;
use std::cell::Cell;
use std::sync::OnceLock;

const VAR: &str = "LARP_GI_ONE_TEXEL";

thread_local! {
    static OVERRIDE: Cell<Option<bool>> = const { Cell::new(None) };
}

fn on() -> bool {
    static ENV: OnceLock<bool> = OnceLock::new();
    OVERRIDE
        .get()
        .unwrap_or_else(|| *ENV.get_or_init(|| asked(VAR)))
}

/// The patch of the program in `c`, whose hash is `hash`, where it is asked for and fits.
pub(in crate::emit) fn patch(c: &Container, hash: u64) -> Option<&'static Patch> {
    if !on() {
        None
    } else {
        applying(&PATCHES, VAR, c, hash)
    }
}

// At the first read: `s_waitcnt vmcnt(0)` where a nop was, and the depth to v100 where that wait
// was. At the second: a branch to the end of the code, where only `s_code_end` stood. There:
//     the depth found = v100
//     lanes = those whose place is not their own pixel (v0, v1)
//     if any: read at the place, as the title does
const PATCHES: [Patch; 2] = [
    Patch {
        hash: 0x2dc3_64df_5d32_78b8,
        len: 0x2a40,
        edits: &[
            Edit {
                from: 0x118,
                to: 0x11c,
                was: 0x4d25_887f_9dce_328b,
                words: &[0xbf8c3f70],
            },
            Edit {
                from: 0x124,
                to: 0x128,
                was: 0x3e14_f20f_2e79_8ab1,
                words: &[0x7ec80305],
            },
            Edit {
                from: 0x2c8,
                to: 0x2dc,
                was: 0xd5fd_866d_8f01_a616,
                words: &[0xbf8209bd],
            },
            Edit {
                from: 0x29c0,
                to: 0x2a00,
                was: 0xa28a_f4fa_bd9c_05c5,
                words: &[
                    0x7e0e0364, 0xd4c50065, 0x00020105, 0xd4c50066, 0x00020306, 0x88656665,
                    0xbee43c65, 0xbf880006, 0xf40c0602, 0xfa000ac0, 0xbf8cc07f, 0xf0001108,
                    0x00060705, 0xbf8c3f70, 0xbefe0364, 0xbf82f640,
                ],
            },
        ],
        tail: &[],
    },
    Patch {
        hash: 0x940c_2635_dc13_12f4,
        len: 0x3780,
        edits: &[
            Edit {
                from: 0x150,
                to: 0x154,
                was: 0x4d25_887f_9dce_328b,
                words: &[0xbf8c3f70],
            },
            Edit {
                from: 0x15c,
                to: 0x160,
                was: 0x3e14_f20f_2e79_8ab1,
                words: &[0x7ec80304],
            },
            Edit {
                from: 0x2e8,
                to: 0x2fc,
                was: 0x63f7_a13b_b5d0_156b,
                words: &[0xbf820cf7],
            },
            Edit {
                from: 0x36c8,
                to: 0x3708,
                was: 0xa28a_f4fa_bd9c_05c5,
                words: &[
                    0x7e040364, 0xd4c50065, 0x0002010f, 0xd4c50066, 0x00020310, 0x88656665,
                    0xbee43c65, 0xbf880006, 0xf40c0602, 0xfa000ac0, 0xbf8cc07f, 0xf0001108,
                    0x0006020f, 0xbf8c3f70, 0xbefe0364, 0xbf82f306,
                ],
            },
        ],
        tail: &[],
    },
];

#[cfg(test)]
mod tests {
    use super::super::word_edits::testing;
    use super::*;

    fn block(p: &Patch) -> Vec<String> {
        let last = p.edits.last().unwrap();
        testing::text(last.words, last.from)
    }

    #[test]
    fn the_patches_are_well_made_and_end_where_the_title_goes_on() {
        PATCHES.iter().for_each(testing::check);
        for (p, second, on) in [(&PATCHES[0], 0x2c8, 0x300), (&PATCHES[1], 0x2e8, 0x320)] {
            let last = p.edits.last().unwrap();
            assert_eq!(
                testing::text(p.edits[2].words, second),
                [format!("s_branch {:#x}", last.from)]
            );
            assert_eq!(p.edits[2].from, second);
            assert_eq!(block(p).last().unwrap(), &format!("s_branch {on:#x}"));
        }
    }

    #[test]
    fn only_a_lane_with_another_texel_reads() {
        // The first depth's register, the one the second goes to, and the second place.
        for (p, first, second, [x, y]) in
            [(&PATCHES[0], 5, 7, [5, 6]), (&PATCHES[1], 4, 2, [15, 16])]
        {
            assert_eq!(
                testing::text(p.edits[1].words, 0),
                [format!("v_mov_b32 v100, v{first}")]
            );
            let text = block(p);
            assert_eq!(text[0], format!("v_mov_b32 v{second}, v100"));
            assert!(
                text[1].starts_with("v_cmp_ne_u32 ")
                    && text[1].ends_with(&format!("s101, v{x}, v0")),
                "{text:?}"
            );
            assert!(
                text[2].starts_with("v_cmp_ne_u32 ")
                    && text[2].ends_with(&format!("s102, v{y}, v1")),
                "{text:?}"
            );
            assert_eq!(text[3], "s_or_b32 s101, s101, s102");
            assert_eq!(text[4], "s_and_saveexec_b32 s100, s101");
            assert!(text[5].starts_with("s_cbranch_execz "), "{text:?}");
            assert_eq!(text[6], "s_load_dwordx8 s[24:31], s[4:5], 0x000ac0");
            assert!(
                text[8].starts_with(&format!("image_load v{second}, v[{x}:{y}], s[24:31]")),
                "{text:?}"
            );
            assert_eq!(text[10], "s_mov_b32 exec_lo, s100");
        }
    }

    #[test]
    fn the_titles_programs_take_the_patches() {
        for p in &PATCHES {
            let Some(bytes) = testing::container(p.hash) else {
                return;
            };
            testing::translates(p, &bytes, |on| {
                crate::with_translation_setting(&OVERRIDE, Some(on), || {
                    (
                        crate::emit::translate(&bytes).unwrap().dxil,
                        crate::emit::rules_for(&bytes),
                    )
                })
            });
        }
    }
}
