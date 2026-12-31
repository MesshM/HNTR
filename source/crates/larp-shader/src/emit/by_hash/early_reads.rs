//! `LARP_GI_EARLY_READS`: the indirect light over time starts the reads whose places are known
//! together.
//!
//! The program (`CS_ScreenProbes_TemporalResolve_ReflectiveCaustics`) reads some twenty textures
//! in groups, one behind the other, most of them at the pixel itself or at the place it had in the
//! picture before, which are known long before. The driver's compiler waits for each group where it
//! stands. Here such reads start in three pieces, and the old places take what they gave:
//!
//! 1. at the pixel (0x248): the four reads that stood there, the motion (from 0x4ac), the flags
//!    (from 0x11ec) and, only for the lanes with two even coordinates as in the title, the small
//!    picture (from 0x1ba0);
//! 2. at its place in the picture before (0x57c): the four gathers that stood there, the three of
//!    the light and the one of the depth (from 0xdec);
//! 3. of the light seen through the pixel (0x1474): the two reads that stood there and, only for
//!    the lanes with a history as in the title, the three gathers (from 0x1508).
//!
//! Every read is one that the same lanes made before, of the same view, sampler and place, and the
//! program writes none of these views; so each gives the same number. What is read early waits in
//! v100 to v120, which nothing in the program uses, nor s80 to s87 and s96 to s101.
//!
//! Each piece stands behind a question, or AMD's compiler puts each read back in front of its first
//! use. The answer is always the same and the compiler does not know it: of a number (the group's,
//! kept in s100) and the next one is even, so their product is, also where it wraps. The registers
//! are 0 where it would not be.
//!
//! The idea, the three pieces and the question are EngineHook's
//! (`crates/enginehook-shader-tuning/src/early_reads.rs`, GPL-3.0-or-later), written here anew for
//! the title's own code. `LARP_GI_STEADY` replaces the whole program, and then this does nothing.

use super::word_edits::{Edit, Patch, applying, asked};
use crate::dxbc::Container;
use std::cell::Cell;
use std::sync::OnceLock;

const VAR: &str = "LARP_GI_EARLY_READS";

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

const PATCHES: [Patch; 1] = [Patch {
    hash: 0x34fb_51b8_a031_2e82,
    len: 0x1e80,
    edits: &[
        Edit {
            from: 0x248,
            to: 0x2b0,
            was: 0x603c_88b7_4e57_0c98,
            words: &[0xbf82070d],
        },
        Edit {
            from: 0x4ac,
            to: 0x4b4,
            was: 0xeefe_77d6_19b5_4747,
            words: &[0x7e0e0365, 0x7e100366],
        },
        Edit {
            from: 0x57c,
            to: 0x59c,
            was: 0x8eae_c70d_59ea_2ed0,
            words: &[0xbf820684],
        },
        Edit {
            from: 0xdec,
            to: 0xe0c,
            was: 0x7ade_615e_2cf0_5f34,
            words: &[0xbf8204a8],
        },
        Edit {
            from: 0x11ec,
            to: 0x11f4,
            was: 0xe0f8_a5f7_2023_0529,
            words: &[0x7e280364],
        },
        Edit {
            from: 0x1474,
            to: 0x1484,
            was: 0xf1ff_87e6_962c_056f,
            words: &[0xbf820317],
        },
        Edit {
            from: 0x1508,
            to: 0x1520,
            was: 0x8420_0f53_c1e8_2128,
            words: &[0xbf82031d],
        },
        Edit {
            from: 0x1ba0,
            to: 0x1ba8,
            was: 0x7cca_f992_3954_c932,
            words: &[0x7e000367],
        },
    ],
    tail: &[PIXEL, BEFORE, BEFORE_USED, THROUGH, THROUGH_USED],
}];

// The pixel: at 0x248, on to 0x2b0.
const PIXEL: &[u32] = &[
    0xd54b000a, 0x03c9eb19, 0xbee40306, 0xf40c0224, 0xfa000040, 0xf40c1424, 0xfa0000c0, 0xf4080002,
    0xfa0002e0, 0xf40c0402, 0xfa000740, 0xf40c0a24, 0xfa0001e0, 0xbf8cc07f, 0xf4241280, 0xfa000000,
    0x7e0a0280, 0x7e0c0280, 0x7e0e0280, 0x7e100280, 0x7e340280, 0x7e160280, 0x7e180280, 0x7e1a0280,
    0x7ec80280, 0x7eca0280, 0x7ecc0280, 0x7ece0280, 0x81658164, 0x93656564, 0x87658165, 0xbf850022,
    0xf0001708, 0x00020500, 0xf0001108, 0x00140800, 0xf0001208, 0x00041a00, 0xf0001708, 0x000a0b00,
    0xf40c0202, 0xfa000820, 0xb0600092, 0xbee103ff, 0x00c00000, 0xbee20ba8, 0xbee30380, 0xf40c0424,
    0xfa000100, 0xf40c1424, 0xfa000180, 0xbf8cc07f, 0xf09c0308, 0x03026518, 0xf0001208, 0x00046400,
    0xbee5037e, 0x38d00101, 0x36d0d081, 0x7da4d080, 0xbf880004, 0x2cd00081, 0x2cd20281, 0xf0001108,
    0x00146768, 0xbefe0365, 0xbf8c3f70, 0xbf82f8c8,
];
// Its place in the picture before: at 0x57c, on to 0x59c.
const BEFORE: &[u32] = &[
    0x7e400280, 0x7e420280, 0x7e440280, 0x7e460280, 0x7e480280, 0x7e4a0280, 0x7e4c0280, 0x7e4e0280,
    0x7e500280, 0x7e520280, 0x7e540280, 0x7e560280, 0x7e580280, 0x7e5a0280, 0x7e5c0280, 0x7e5e0280,
    0x7ed20280, 0x7ed40280, 0x7ed60280, 0x7ed80280, 0x7eda0280, 0x7edc0280, 0x7ede0280, 0x7ee00280,
    0x7ee20280, 0x7ee40280, 0x7ee60280, 0x7ee80280, 0x7eea0280, 0x7eec0280, 0x7eee0280, 0x7ef00280,
    0x81658164, 0x93656564, 0x87658165, 0xbf85001b, 0xf40c1424, 0xfa000120, 0xb0600092, 0xbee103ff,
    0x00c00000, 0xbee203ff, 0x14500000, 0xbee30380, 0xf11c0108, 0x01b62008, 0xf11c0108, 0x01aa2408,
    0xf11c0208, 0x01aa2808, 0xf11c0108, 0x01a22c08, 0xf40c1624, 0xfa0000e0, 0xbf8cc07f, 0xf11c0108,
    0x03146908, 0xf11c0208, 0x03146d08, 0xf11c0408, 0x03147108, 0xf11c0208, 0x03167518, 0xbf82f943,
];
// What the reads at 0xdec gave: on to 0xe0c.
const BEFORE_USED: &[u32] = &[
    0x7e520369, 0x7e54036a, 0x7e56036b, 0x7e58036c, 0x7e5a036d, 0x7e5c036e, 0x7e5e036f, 0x7e600370,
    0x7e620371, 0x7e640372, 0x7e660373, 0x7e680374, 0x7e6a0375, 0x7e6c0376, 0x7e6e0377, 0x7e700378,
    0xbf82fb4e,
];
// The light seen through it: at 0x1474, on to 0x1484.
const THROUGH: &[u32] = &[
    0x7e180280, 0x7e1a0280, 0x7e1c0280, 0x7ed20280, 0x7ed40280, 0x7ed60280, 0x7ed80280, 0x7eda0280,
    0x7edc0280, 0x7ede0280, 0x7ee00280, 0x7ee20280, 0x7ee40280, 0x7ee60280, 0x7ee80280, 0x81658164,
    0x93656564, 0x87658165, 0xbf850017, 0xf40c1424, 0xfa0000a0, 0xb0600092, 0xbee103ff, 0x00c00000,
    0xbee203ff, 0x14500000, 0xbee30380, 0xf0001708, 0x00000c00, 0xf0001108, 0x40020f0f, 0xbee5037e,
    0x7c224480, 0xbf880007, 0xbf8cc07f, 0xf11c0108, 0x03146908, 0xf11c0208, 0x03146d08, 0xf11c0408,
    0x03147108, 0xbefe0365, 0xbf82fcc1,
];
// What the reads at 0x1508 gave: on to 0x1520.
const THROUGH_USED: &[u32] = &[
    0x7e200369, 0x7e22036a, 0x7e24036b, 0x7e26036c, 0x7e30036d, 0x7e32036e, 0x7e34036f, 0x7e360370,
    0x7e480371, 0x7e4a0372, 0x7e4c0373, 0x7e4e0374, 0xbf82fcdb,
];

#[cfg(test)]
mod tests {
    use super::super::word_edits::testing;
    use super::*;

    /// Each piece of the tail with the place it stands at.
    fn pieces() -> Vec<(usize, &'static [u32])> {
        let mut at = PATCHES[0].len;
        let place = |words: &&'static [u32]| {
            let here = at;
            at += 4 * words.len();
            (here, *words)
        };
        PATCHES[0].tail.iter().map(place).collect()
    }

    #[test]
    fn each_piece_is_entered_at_its_place_and_goes_on_behind_it() {
        testing::check(&PATCHES[0]);
        for ((at, words), (from, on)) in pieces().into_iter().zip([
            (0x248, 0x2b0),
            (0x57c, 0x59c),
            (0xdec, 0xe0c),
            (0x1474, 0x1484),
            (0x1508, 0x1520),
        ]) {
            let edit = PATCHES[0].edits.iter().find(|e| e.from == from).unwrap();
            assert_eq!(
                testing::text(edit.words, from),
                [format!("s_branch {at:#x}")]
            );
            assert_eq!(
                testing::text(words, at).last().unwrap(),
                &format!("s_branch {on:#x}")
            );
        }
    }

    #[test]
    fn the_question_has_one_answer_for_every_group() {
        for group in [
            0,
            1,
            2,
            3,
            639,
            0x7fff_ffff,
            0x8000_0000,
            u32::MAX - 1,
            u32::MAX,
        ] {
            assert_eq!(group.wrapping_mul(group.wrapping_add(1)) & 1, 0, "{group}");
        }
        for (at, words) in pieces()
            .into_iter()
            .filter(|p| [PIXEL, BEFORE, THROUGH].contains(&p.1))
        {
            let text = testing::text(words, at);
            let ask = text
                .iter()
                .position(|t| t == "s_mul_i32 s101, s100, s101")
                .unwrap();
            assert_eq!(text[ask - 1], "s_add_i32 s101, s100, 1");
            assert_eq!(text[ask + 1], "s_and_b32 s101, s101, 1");
            assert!(text[ask + 2].starts_with("s_cbranch_scc1 "), "{text:?}");
            // Nothing is read in front of the question, and what is read behind it was 0 there.
            let image = |t: &String| t.starts_with("image_");
            assert!(!text[..ask].iter().any(image));
            let zero = text[..ask]
                .iter()
                .filter(|t| t.starts_with("v_mov_b32 v") && t.ends_with(", 0"))
                .count();
            let read: u32 = text[ask..]
                .iter()
                .filter(|t| image(t))
                .map(|t| dwords(t))
                .sum();
            // The coordinate of the last one's second read is its own register, and 0 already.
            assert_eq!(zero as u32 + u32::from(words == THROUGH), read);
        }
    }

    /// How many registers an image read writes.
    fn dwords(text: &str) -> u32 {
        let to = text.split(' ').nth(1).unwrap().trim_end_matches(',');
        let Some((from, last)) = to
            .strip_prefix("v[")
            .and_then(|r| r.strip_suffix(']'))
            .and_then(|r| r.split_once(':'))
        else {
            return 1;
        };
        last.parse::<u32>().unwrap() - from.parse::<u32>().unwrap() + 1
    }

    #[test]
    fn the_old_places_take_what_was_read_early() {
        let old = |from: usize| {
            let edit = PATCHES[0].edits.iter().find(|e| e.from == from).unwrap();
            testing::text(edit.words, from)
        };
        assert_eq!(old(0x4ac), ["v_mov_b32 v7, v101", "v_mov_b32 v8, v102"]);
        assert_eq!(old(0x11ec), ["v_mov_b32 v20, v100"]);
        assert_eq!(old(0x1ba0), ["v_mov_b32 v0, v103"]);
        let moved = |words: &[u32]| {
            let mut text = testing::text(words, 0x2000);
            text.pop();
            text
        };
        let from = |first: u32, to: u32, n: u32| {
            (0..n).map(move |k| format!("v_mov_b32 v{}, v{}", to + k, first + k))
        };
        assert_eq!(moved(BEFORE_USED), from(105, 41, 16).collect::<Vec<_>>());
        assert_eq!(
            moved(THROUGH_USED),
            from(105, 16, 4)
                .chain(from(109, 24, 4))
                .chain(from(113, 36, 4))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_titles_program_takes_the_patch() {
        let Some(bytes) = testing::container(PATCHES[0].hash) else {
            return;
        };
        testing::translates(&PATCHES[0], &bytes, |on| {
            crate::with_translation_setting(&OVERRIDE, Some(on), || {
                (
                    crate::emit::translate(&bytes).unwrap().dxil,
                    crate::emit::rules_for(&bytes),
                )
            })
        });
    }
}
