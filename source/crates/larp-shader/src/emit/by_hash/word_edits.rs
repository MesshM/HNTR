//! Stretches of one program's GFX10 code written otherwise, for the rules by hash that are off
//! unless their variable asks for them ([`super::one_texel`], [`super::early_reads`]).
//!
//! A program is changed whole or not at all: every stretch has to hold the title's words, by
//! their [`super::code_key`], before the first one is written.

use crate::dxbc::{Container, FourCC};
use crate::native::native_programs;
use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

pub(in crate::emit) struct Edit {
    /// The bytes replaced, `from..to`: `words`, then `s_nop` up to `to`.
    pub from: usize,
    pub to: usize,
    /// The [`super::code_key`] of the title's bytes there.
    pub was: u64,
    pub words: &'static [u32],
}

pub(in crate::emit) struct Patch {
    /// The container's hash.
    pub hash: u64,
    /// The length of the program's code as stored.
    pub len: usize,
    pub edits: &'static [Edit],
    /// Code put behind the program's, whose branches are written for that place.
    pub tail: &'static [&'static [u32]],
}

impl Patch {
    /// Whether every stretch of `code` is as the title has it. Another rule may have put code of
    /// its own behind the program: only a patch without a tail fits then.
    pub fn fits(&self, code: &[u8]) -> bool {
        (code.len() == self.len || code.len() > self.len && self.tail.is_empty())
            && self.edits.iter().all(|e| {
                code.get(e.from..e.to)
                    .is_some_and(|b| super::code_key(b) == e.was)
            })
    }

    /// Writes the patch where it fits.
    pub fn write(&self, code: &mut Vec<u8>) -> bool {
        if !self.fits(code) {
            return false;
        }
        for e in self.edits {
            let words = e
                .words
                .iter()
                .copied()
                .chain(std::iter::repeat(super::S_NOP));
            for (at, word) in (e.from..e.to).step_by(4).zip(words) {
                code[at..at + 4].copy_from_slice(&word.to_le_bytes());
            }
        }
        code.extend(
            self.tail
                .iter()
                .copied()
                .flatten()
                .flat_map(|w| w.to_le_bytes()),
        );
        true
    }
}

/// The patch among `patches` of the program in `c`, whose hash is `hash`, if its code fits.
/// Says so in the log, once for each program and `var`.
pub(in crate::emit) fn applying(
    patches: &'static [Patch],
    var: &'static str,
    c: &Container,
    hash: u64,
) -> Option<&'static Patch> {
    let patch = patches.iter().find(|p| p.hash == hash)?;
    let programs = c
        .part(FourCC::DXIL)
        .and_then(|part| native_programs(part.data).ok())
        .unwrap_or_default();
    let fits = programs.iter().any(|p| patch.fits(&p.code));
    note(
        var,
        hash,
        if fits {
            "applied"
        } else {
            "NOT applied, the program has another code"
        },
    );
    fits.then_some(patch)
}

/// Whether the variable `name` turns a rule on.
pub(in crate::emit) fn asked(name: &str) -> bool {
    turns_on(std::env::var(name).ok().as_deref())
}

fn turns_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "true" | "yes"
        )
    })
}

/// A line in the log, once for each program and `var`.
pub(in crate::emit) fn note(var: &'static str, hash: u64, what: &str) {
    static SAID: Mutex<BTreeSet<(&str, u64)>> = Mutex::new(BTreeSet::new());
    if SAID
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert((var, hash))
    {
        eprintln!("larp-shader: {var}: {what} to {hash:016x}");
    }
}

#[cfg(test)]
pub(in crate::emit) mod testing {
    use super::*;

    /// The first instruction of `words`, decoded without those behind it: the decoder follows
    /// branches, and theirs lead out of the piece.
    fn first(words: &[u32]) -> crate::gfx10::Instruction {
        (1..=words.len().min(5))
            .find_map(|n| {
                let code: Vec<u8> = words[..n]
                    .iter()
                    .chain(&[0xbf81_0000])
                    .flat_map(|w| w.to_le_bytes())
                    .collect();
                let inst = crate::gfx10::decode(&code).ok()?.swap_remove(0);
                (inst.words.len() == n).then_some(inst)
            })
            .unwrap()
    }

    /// The instructions of `words`, which stand at `at`, with their places. A branch out of them
    /// is written as the byte it goes to, against the start of the program.
    pub fn text(words: &[u32], at: usize) -> Vec<String> {
        let mut out = Vec::new();
        let mut k = 0;
        while k < words.len() {
            let word = words[k];
            if (0xbf82..=0xbf89).contains(&(word >> 16)) {
                let to = (at + 4 * k + 4)
                    .checked_add_signed(4 * isize::from(word as u16 as i16))
                    .unwrap();
                let name = [
                    "s_branch",
                    "",
                    "s_cbranch_scc0",
                    "s_cbranch_scc1",
                    "",
                    "",
                    "s_cbranch_execz",
                    "",
                ];
                out.push(format!("{} {to:#x}", name[(word >> 16) as usize - 0xbf82]));
                k += 1;
                continue;
            }
            let inst = first(&words[k..]);
            k += inst.words.len();
            out.push(inst.text(false));
        }
        out
    }

    /// The patch is well made: its stretches lie apart in the program, their words fit them, and
    /// each branch goes to the program's own code or to an instruction of the patch.
    pub fn check(p: &Patch) {
        let mut starts = BTreeSet::new();
        let mut pieces: Vec<(usize, Vec<u32>)> =
            p.edits.iter().map(|e| (e.from, e.words.to_vec())).collect();
        let mut ends: Vec<(usize, usize)> = p.edits.iter().map(|e| (e.from, e.to)).collect();
        ends.sort_unstable();
        assert!(
            ends.windows(2).all(|w| w[0].1 <= w[1].0),
            "{:016x}: stretches overlap",
            p.hash
        );
        for e in p.edits {
            assert!(
                e.from % 4 == 0
                    && e.to % 4 == 0
                    && e.to <= p.len
                    && 4 * e.words.len() <= e.to - e.from
            );
        }
        let mut at = p.len;
        for part in p.tail {
            pieces.push((at, part.to_vec()));
            at += 4 * part.len();
        }
        let mut targets = Vec::new();
        for (from, words) in &pieces {
            let mut k = 0;
            while k < words.len() {
                let here = from + 4 * k;
                starts.insert(here);
                let word = words[k];
                if (0xbf82..=0xbf89).contains(&(word >> 16)) {
                    targets.push(
                        (here + 4)
                            .checked_add_signed(4 * isize::from(word as u16 as i16))
                            .unwrap(),
                    );
                    k += 1;
                } else {
                    k += first(&words[k..]).words.len();
                }
            }
        }
        for to in targets {
            let own = to < p.len && !p.edits.iter().any(|e| (e.from + 1..e.to).contains(&to));
            assert!(
                starts.contains(&to) || own,
                "{:016x}: a branch to {to:#x}",
                p.hash
            );
        }
    }

    /// The container `hash` of the title, where a folder with them is given
    /// (`LARP_CORPUS_DXBC_DIR`).
    pub fn container(hash: u64) -> Option<Vec<u8>> {
        let folder = std::env::var_os("LARP_CORPUS_DXBC_DIR")?;
        Some(
            std::fs::read(std::path::Path::new(&folder).join(format!("{hash:016x}.dxbc"))).unwrap(),
        )
    }

    /// The title's program takes the patch, and what is translated from it is another shader with
    /// the same stores.
    pub fn translates(p: &Patch, bytes: &[u8], with: impl Fn(bool) -> (Vec<u8>, [u8; 32])) {
        let c = Container::parse(bytes).unwrap();
        assert_eq!(super::super::hash(&c), p.hash);
        let native = native_programs(c.part(FourCC::DXIL).unwrap().data)
            .unwrap()
            .swap_remove(0);
        assert!(p.fits(&native.code), "{:016x}", p.hash);
        let ((off, off_key), (on, on_key)) = (with(false), with(true));
        assert_ne!(off, on);
        assert_ne!(off_key, on_key);
    }

    #[test]
    fn a_rule_is_on_only_where_its_variable_says_so() {
        for on in ["1", "on", "TRUE", " yes "] {
            assert!(turns_on(Some(on)), "{on:?}");
        }
        for off in [None, Some(""), Some("0"), Some("off"), Some("2")] {
            assert!(!turns_on(off), "{off:?}");
        }
    }

    #[test]
    fn a_program_with_one_other_word_is_left_whole() {
        // The keys of the bytes of [1] and of [2, 3], as [`super::super::code_key`] gives them.
        const ONE: u64 = 0xad2a_ca77_4798_5764;
        const TWO: u64 = 0x06cd_822b_3b57_9854;
        static EDITS: [Edit; 2] = [
            Edit {
                from: 0,
                to: 4,
                was: ONE,
                words: &[7],
            },
            Edit {
                from: 8,
                to: 16,
                was: TWO,
                words: &[9],
            },
        ];
        static TAIL: Patch = Patch {
            hash: 0,
            len: 16,
            edits: &EDITS,
            tail: &[&[5, 6]],
        };
        static PLAIN: Patch = Patch {
            hash: 0,
            len: 16,
            edits: &EDITS,
            tail: &[],
        };
        let bytes = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        let title = bytes(&[1, 4, 2, 3]);
        let mut code = title.clone();
        assert!(TAIL.write(&mut code));
        assert_eq!(code, bytes(&[7, 4, 9, 0xbf80_0000, 5, 6]));
        for k in [0, 2, 3] {
            let mut other = title.clone();
            other[4 * k] ^= 1;
            let before = other.clone();
            assert!(!TAIL.write(&mut other));
            assert_eq!(other, before);
        }
        let mut longer = bytes(&[1, 4, 2, 3, 8]);
        assert!(
            !TAIL.write(&mut longer),
            "the tail's branches are for another place"
        );
        assert!(PLAIN.write(&mut longer));
        assert_eq!(longer, bytes(&[7, 4, 9, 0xbf80_0000, 8]));
    }
}
