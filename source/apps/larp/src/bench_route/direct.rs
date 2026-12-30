//! A fresh world without menus, prologue or saved games, for a benchmark nobody attends (`LARP_BENCH_AUTOSTART=1`).
//!
//! The sites, their bytes and the scripts that must not start come from VIrage 1.0.0 (`crates/asi/src/title/direct.rs`,
//! `boot.rs` and `startup.rs`, GPL-3.0-or-later). All of them are compared before any is written.
use anyhow::{Context, Result, ensure};

struct Patch {
    at: usize,
    old: &'static [u8],
    new: &'static [u8],
}

/// Helpers come before the code that calls them.
const PATCHES: [Patch; 10] = [
    // The loading phases do not wait for the front end.
    Patch {
        at: 0x21b7097,
        old: &[0x84, 0xc0, 0x75, 0x18],
        new: &[0x84, 0xc0, 0xeb, 0x18],
    },
    Patch {
        at: 0x21b75bd,
        old: &[0x84, 0xc0, 0x75, 0x22],
        new: &[0x84, 0xc0, 0xeb, 0x22],
    },
    // Nor is it drawn.
    Patch {
        at: 0x21b8e70,
        old: &[0xe8, 0x2b, 0x0a, 0x15, 0x00],
        new: &[0x0f, 0x1f, 0x44, 0x00, 0x00],
    },
    // Scripts cannot fade the picture out.
    Patch {
        at: 0x3ce15f0,
        old: &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x70],
        new: &[0xc3, 0x57, 0x53, 0x48, 0x83, 0xec, 0x70],
    },
    // No list of saved games, so the world starts afresh.
    Patch {
        at: 0x28d12fb,
        old: &[0xe8, 0x2c, 0xe3, 0xd0, 0x02],
        new: &[0x31, 0xc0, 0x90, 0x90, 0x90],
    },
    // Requests to save a game end as done before the storage is opened (profiles are still written).
    Patch {
        at: 0x55ffd08,
        old: &[0xcc; 54],
        new: &[
            0x81, 0xbe, 0xd8, 0x03, 0x00, 0x00, 0x53, 0x41, 0x52, 0x43, 0x74, 0x1e, 0x66, 0x81, 0xbe, 0xd8,
            0x03, 0x00, 0x00, 0x47, 0x41, 0x74, 0x13, 0x8b, 0x96, 0x58, 0x07, 0x00, 0x00, 0x48, 0x8b, 0x8e,
            0x48, 0x06, 0x00, 0x00, 0x45, 0x31, 0xc0, 0x31, 0xc0, 0xc3, 0xc7, 0x06, 0x05, 0x00, 0x00, 0x00,
            0xb8, 0x01, 0x00, 0x00, 0x00, 0xc3,
        ],
    },
    Patch {
        at: 0x55ff285,
        old: &[0xcc; 58],
        new: &[
            0x81, 0xbe, 0xd8, 0x03, 0x00, 0x00, 0x53, 0x41, 0x52, 0x43, 0x74, 0x28, 0x66, 0x81, 0xbe, 0xd8,
            0x03, 0x00, 0x00, 0x47, 0x41, 0x74, 0x1d, 0x4c, 0x8b, 0x86, 0x98, 0x00, 0x00, 0x00, 0x4c, 0x8d,
            0x8e, 0xd8, 0x03, 0x00, 0x00, 0x48, 0x8d, 0x15, 0xee, 0xda, 0x17, 0x01, 0x48, 0x8d, 0x4c, 0x24,
            0x48, 0x31, 0xc0, 0xc3, 0xb8, 0x01, 0x00, 0x00, 0x00, 0xc3,
        ],
    },
    Patch {
        at: 0x28d1f49,
        old: &[
            0x8b, 0x96, 0x58, 0x07, 0x00, 0x00, 0x48, 0x8b, 0x8e, 0x48, 0x06, 0x00, 0x00, 0x45, 0x31, 0xc0,
        ],
        new: &[
            0xe8, 0xba, 0xdd, 0xd2, 0x02, 0x84, 0xc0, 0x74, 0x07, 0x31, 0xc0, 0xe9, 0x95, 0x00, 0x00, 0x00,
        ],
    },
    Patch {
        at: 0x28d2219,
        old: &[
            0x4c, 0x8b, 0x86, 0x98, 0x00, 0x00, 0x00, 0x4c, 0x8d, 0x8e, 0xd8, 0x03, 0x00, 0x00, 0x48, 0x8d,
            0x15, 0x71, 0xab, 0xea, 0x03, 0x48, 0x8d, 0x4c, 0x24, 0x40, 0xe8, 0xe8, 0xa9, 0x57, 0x02,
        ],
        new: &[
            0xe8, 0x67, 0xd0, 0xd2, 0x02, 0x84, 0xc0, 0x74, 0x0d, 0xc7, 0x06, 0x05, 0x00, 0x00, 0x00, 0xbf,
            0x01, 0x00, 0x00, 0x00, 0xeb, 0x2d, 0xe8, 0xec, 0xa9, 0x57, 0x02, 0x90, 0x90, 0x90, 0x90,
        ],
    },
    // No HUD in the picture.
    Patch {
        at: 0xfdad31,
        old: &[0xe8, 0x5a, 0xac, 0x2d, 0x02],
        new: &[0x0f, 0x1f, 0x44, 0x00, 0x00],
    },
];

/// `lea rdx, [rip+disp32]`: the function the title starts every script with, on its way to the slot all callers read.
const START_SCRIPT: (usize, [u8; 7]) = (0x29DEF1C, [0x48, 0x8D, 0x15, 0x6D, 0xFA, 0xFF, 0xFF]);

/// The opening cinematic, the prologue mission and what runs with them.
const PROLOGUE: [u32; 5] = [0xF024_C932, 0xB5DD_D565, 0x889F_3695, 0xCBC1_4F15, 0x71BD_9CF7];

/// Code that reads the list of script threads the way `intro` does: it proves the places and offsets used there.
const READ_ONLY: [(usize, &[u8]); 2] = [
    (0x3dec141, &[
        0x44, 0x0f, 0xb7, 0x05, 0x17, 0xb7, 0x00, 0x06, 0x4a, 0x8d, 0x14, 0xc1, 0xe8, 0x6e, 0x37, 0x31,
        0xfd, 0xc6, 0x05, 0xf8, 0x56, 0xad, 0x05, 0x00, 0x66, 0x83, 0x3d, 0xff, 0xb6, 0x00, 0x06, 0x00,
        0x0f, 0x84, 0xf7, 0x00, 0x00, 0x00, 0x4c, 0x8d, 0x74, 0x24, 0x58, 0x45, 0x31, 0xff, 0x48, 0x8d,
        0x74, 0x24, 0x30, 0x48, 0x8b, 0x05, 0xdd, 0xb6, 0x00, 0x06, 0x4a, 0x8b, 0x3c, 0xf8, 0x83, 0xbf,
        0x48, 0x03, 0x00, 0x00, 0x00, 0x74, 0x3a, 0x8a, 0x87, 0x44, 0x03, 0x00, 0x00, 0x3c, 0x05, 0x74,
        0x0a, 0x8a, 0x87, 0x44, 0x03, 0x00, 0x00, 0x3c, 0x06, 0x75, 0x44, 0x48, 0x8b, 0x07, 0x48, 0x89,
        0xf9, 0xff, 0x50, 0x50,
    ]),
    (0x1c1435d, &[
        0x0f, 0xb7, 0x0d, 0xfc, 0x34, 0x1e, 0x08, 0x48, 0x85, 0xc9, 0x0f, 0x84, 0xbd, 0x00, 0x00, 0x00,
        0x8b, 0x00, 0x4c, 0x8b, 0x05, 0xe2, 0x34, 0x1e, 0x08, 0x45, 0x31, 0xc9, 0x4b, 0x8b, 0x14, 0xc8,
        0x39, 0x82, 0xb8, 0x02, 0x00, 0x00, 0x0f, 0x85, 0xbe, 0x00, 0x00, 0x00,
    ]),
];

fn sites() -> impl Iterator<Item = (usize, &'static [u8])> {
    const LEA: &[u8] = &START_SCRIPT.1;
    PATCHES.iter().map(|p| (p.at, p.old)).chain([(START_SCRIPT.0, LEA)]).chain(READ_ONLY)
}

fn verify(matches: impl Fn(usize, &[u8]) -> bool) -> Result<()> {
    for (at, bytes) in sites() {
        ensure!(matches(at, bytes), "title+{at:#x} is not the code of game 1.0.2.1");
    }
    Ok(())
}

/// Answers thread 0 (not started) for the scripts of the prologue and hands every other call on untouched.
fn filter(original: usize) -> Vec<u8> {
    let mut code = Vec::new();
    for (i, hash) in PROLOGUE.iter().enumerate() {
        code.extend([0x81, 0xF9]); // cmp ecx, imm32
        code.extend(hash.to_le_bytes());
        code.extend([0x74, ((PROLOGUE.len() - i - 1) * 8 + 12) as u8]); // je refused
    }
    code.extend([0x48, 0xB8]); // mov rax, original
    code.extend(original.to_le_bytes());
    code.extend([0xFF, 0xE0]); // jmp rax
    code.extend([0x31, 0xC0, 0xC3]); // refused: xor eax, eax; ret
    code
}

/// # Safety
/// The whole validated title is mapped at `base` and none of its code has run.
pub(crate) unsafe fn install(hash: &str, base: usize) -> Result<()> {
    if !super::boot::requested() {
        return Ok(());
    }
    ensure!(hash.eq_ignore_ascii_case(larp_game::RETAIL_BLAKE3), "another build of the game");
    // SAFETY: every site is inside the image, by the contract.
    verify(|at, bytes| unsafe { std::slice::from_raw_parts((base + at) as *const u8, bytes.len()) } == bytes)?;

    let (at, lea) = START_SCRIPT;
    let next = base + at + lea.len();
    let original = next.wrapping_add_signed(i32::from_le_bytes([lea[3], lea[4], lea[5], lea[6]]) as isize);
    let stub = larp_loader::callhook::near_code(next, &filter(original))?;
    let offset = i32::try_from(stub as i64 - next as i64).context("no room near the title")?;
    let mut ours = lea;
    ours[3..].copy_from_slice(&offset.to_le_bytes());

    // SAFETY: whole instructions compared above, and nothing runs them yet. A failure stops the start.
    unsafe {
        larp_loader::patch(base + at, &lea, &ours)?;
        for p in &PATCHES {
            larp_loader::patch(base + p.at, p.old, p.new)?;
        }
    }
    tracing::info!("bench_route: autostart active");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_wrong_byte_anywhere_refuses_all() {
        verify(|_, _| true).unwrap();
        let all: Vec<_> = sites().collect();
        assert_eq!(all.len(), 13);
        for (bad, _) in &all {
            assert!(verify(|at, _| at != *bad).is_err());
        }
    }

    #[test]
    fn patches_keep_their_length_and_do_not_overlap() {
        let mut spans: Vec<_> = sites().map(|(at, b)| (at, at + b.len())).collect();
        spans.sort();
        assert!(spans.windows(2).all(|w| w[0].1 <= w[1].0));
        for p in &PATCHES {
            assert_eq!(p.old.len(), p.new.len());
            assert_ne!(p.old, p.new);
        }
    }

    /// None of HNTR's own hooks may stand where these patches go.
    #[test]
    fn no_static_patch_of_ours_is_in_the_way() {
        let text = include_str!("../../../../tools/scarlett-gut/manifests/static_byte_patches.json");
        let taken: Vec<usize> = text
            .split('"')
            .filter_map(|word| usize::from_str_radix(word.strip_prefix("0x")?, 16).ok())
            .collect();
        assert!(!taken.is_empty());
        for (at, bytes) in sites() {
            assert!(!taken.iter().any(|t| (at..at + bytes.len()).contains(t)), "{at:#x}");
        }
    }

    #[test]
    fn only_the_prologue_is_refused() {
        extern "C" fn title(hash: u64, stack: u64) -> u64 {
            hash + stack
        }
        let near = only_the_prologue_is_refused as fn() as usize;
        let stub = larp_loader::callhook::near_code(near, &filter(title as *const () as usize)).unwrap();
        // SAFETY: the stub keeps the arguments and ends in the function above or in `ret`.
        let call = unsafe { std::mem::transmute::<usize, extern "C" fn(u64, u64) -> u64>(stub) };
        for hash in PROLOGUE {
            assert_eq!(call(hash.into(), 7), 0);
        }
        assert_eq!(call(0x1234, 7), 0x123B);
    }
}
