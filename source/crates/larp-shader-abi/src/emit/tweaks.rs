//! The rules for single programs that are off unless their variable asks for them: which programs
//! each is for, and what a kept translation of one is keyed by while its rule is on. The rules
//! themselves are the translator's (`larp-shader`, `emit/by_hash`).
//!
//! With a rule off, nothing here changes any key: neither that of its programs nor that of a pack.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::sync::{Mutex, OnceLock, PoisonError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tweak {
    OneTexel,
    LateLines,
    EarlyReads,
}

const WORD_EDITS: &str = "emit/by_hash/word_edits.rs";

impl Tweak {
    pub const ALL: [Self; 3] = [Self::OneTexel, Self::LateLines, Self::EarlyReads];

    pub const fn var(self) -> &'static str {
        match self {
            Self::OneTexel => "LARP_GI_ONE_TEXEL",
            Self::LateLines => "LARP_LIGHT_LATE_LINES",
            Self::EarlyReads => "LARP_GI_EARLY_READS",
        }
    }

    /// The programs, by the first 16 digits of the container's hash.
    pub const fn programs(self) -> &'static [u64] {
        match self {
            Self::OneTexel => &[0x2dc3_64df_5d32_78b8, 0x940c_2635_dc13_12f4],
            Self::LateLines => &[0x1cd9_bc63_4417_a981, 0x48e7_4d16_cbfa_45e3, 0x6118_bc6c_af96_212f],
            Self::EarlyReads => &[0x34fb_51b8_a031_2e82],
        }
    }

    /// The translator's files that make the rule.
    pub const fn sources(self) -> [&'static str; 2] {
        let own = match self {
            Self::OneTexel => "emit/by_hash/one_texel.rs",
            Self::LateLines => "emit/by_hash/late_lines.rs",
            Self::EarlyReads => "emit/by_hash/early_reads.rs",
        };
        [WORD_EDITS, own]
    }

    pub fn on(self) -> bool {
        static ENV: OnceLock<[bool; 3]> = OnceLock::new();
        let set = OVERRIDE
            .get()
            .unwrap_or_else(|| *ENV.get_or_init(|| Self::ALL.map(|t| t.asked(|name| std::env::var_os(name)))));
        set[self as usize]
    }

    fn asked(self, var: impl Fn(&str) -> Option<OsString>) -> bool {
        var(self.var()).is_some_and(|v| {
            matches!(v.to_string_lossy().trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes")
        })
    }

    /// Whether the rule is on for the program `hash`.
    pub fn changes(self, hash: u64) -> bool {
        self.programs().contains(&hash) && self.on()
    }

    fn digests(self) -> impl Iterator<Item = (&'static str, [u8; 32])> {
        self.sources().into_iter().map(|name| {
            let found = crate::SCOPED_SOURCE_DIGESTS.iter().find(|(n, _)| *n == name);
            *found.expect("a rule's file is a scoped source")
        })
    }

    fn feed(self, hash: &mut blake3::Hasher) {
        hash.update(self.var().as_bytes());
        for (name, digest) in self.digests() {
            hash.update(name.as_bytes());
            hash.update(&digest);
        }
    }
}

thread_local! {
    static OVERRIDE: Cell<Option<[bool; 3]>> = const { Cell::new(None) };
}

/// `f` with `tweak` alone on, or none (for tests).
pub fn with_tweak<R>(tweak: Option<Tweak>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<[bool; 3]>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OVERRIDE.set(self.0);
        }
    }
    let _restore = Restore(OVERRIDE.replace(Some(Tweak::ALL.map(|t| Some(t) == tweak))));
    f()
}

/// Adds what the rules that are on make of the program `program` to the key of its translation;
/// nothing for any other program. Says once in the log that a rule is on for it.
pub fn feed_program(program: u64, hash: &mut blake3::Hasher) {
    for tweak in Tweak::ALL.into_iter().filter(|t| t.changes(program)) {
        note(tweak, program, "on for");
        tweak.feed(hash);
    }
}

/// `scoped` without the files of these rules, which key a pack only while their rule is on
/// ([`feed_profile`]).
pub fn without_tweaks<'a>(scoped: &[(&'a str, [u8; 32])]) -> Vec<(&'a str, [u8; 32])> {
    scoped.iter().copied().filter(|(name, _)| !is_tweak_source(name)).collect()
}

pub fn is_tweak_source(name: &str) -> bool {
    Tweak::ALL.iter().any(|t| t.sources().contains(&name))
}

/// Adds the rules `var` turns on to the profile of a pack.
pub fn feed_profile(var: impl Fn(&str) -> Option<OsString>, hash: &mut blake3::Hasher) {
    Tweak::ALL.into_iter().filter(|t| t.asked(&var)).for_each(|t| t.feed(hash));
}

/// A line in the log, once for each rule, program and message.
pub fn note(tweak: Tweak, program: u64, what: &'static str) {
    static SAID: Mutex<BTreeSet<(&str, u64, &str)>> = Mutex::new(BTreeSet::new());
    let new = SAID.lock().unwrap_or_else(PoisonError::into_inner).insert((tweak.var(), program, what));
    if new {
        eprintln!("larp-shader: {}: {what} {program:016x}", tweak.var());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_is_on_only_where_its_own_variable_says_so() {
        for tweak in Tweak::ALL {
            let with = |value: Option<&str>| {
                Tweak::ALL.map(|t| t.asked(|name| value.filter(|_| name == tweak.var()).map(OsString::from)))
            };
            for on in ["1", "on", "TRUE", " yes "] {
                assert_eq!(with(Some(on)), Tweak::ALL.map(|t| t == tweak), "{on:?}");
            }
            for off in [None, Some(""), Some("0"), Some("off"), Some("2")] {
                assert_eq!(with(off), [false; 3], "{off:?}");
            }
        }
    }

    #[test]
    fn a_rule_keys_its_own_programs_and_only_while_it_is_on() {
        let key = |program: u64| {
            let mut h = blake3::Hasher::new();
            feed_program(program, &mut h);
            h.finalize()
        };
        let nothing = blake3::Hasher::new().finalize();
        for tweak in Tweak::ALL {
            for other in Tweak::ALL {
                for &program in other.programs() {
                    assert_eq!(with_tweak(None, || key(program)), nothing);
                    assert_eq!(with_tweak(Some(tweak), || key(program)) != nothing, tweak == other);
                }
            }
            assert_eq!(with_tweak(Some(tweak), || key(0)), nothing);
        }
    }
}
