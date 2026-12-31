//! The title's fill of the lists of batches, with plain stores.
//!
//! For each batch the card culls, the title writes one 32-bit value N times, once for each 64 instances. Its compiler made
//! one loop of it that stores eight lanes a turn through a mask (`vpmaskmovd`), also when the mask is full. On AMD
//! processors that store is 42 micro-operations. Plain stores write the same values at the same places, in the same order.
//!
//! The new loop stands in the bytes of the old one: no call, nothing of ours on the way. The set-up before it, the whole
//! loop and its way out are compared first; if any byte differs nothing is written.
//!
//! From EngineHook 3.3.0 (`enginehook-adapter/src/batch_list_fill` and `sites/batch-list-fill.toml`), Copyright (C) 2026
//! the EngineHook project, GPL-3.0-or-later. In HNTR it is off unless `LARP_BATCH_FILL_PLAIN=1`.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::cpu_timing::{self, Tally};
use crate::guards::title_code::{self, Site, Unset};

/// What the title does before the loop: the registers the new loop takes over.
const SET_UP: Site = Site {
    at: 0x25D_8888,
    bytes: &[
        0x44, 0x89, 0xE1, 0xC5, 0xFE, 0x6F, 0x7C, 0x24, 0x70, 0xC4, 0xE2, 0x7D, 0x22, 0x25, 0x66,
        0xAF, 0x96, 0x03, 0xC4, 0xE2, 0x7D, 0x22, 0x2D, 0x61, 0xAF, 0x96, 0x03, 0xC4, 0x41, 0x3D,
        0x76, 0xC0, 0x4C, 0x8D, 0x41, 0xFF, 0x48, 0x8D, 0x51, 0x07, 0xC4, 0xC1, 0xF9, 0x6E, 0xC0,
        0x48, 0x83, 0xE2, 0xF8, 0xC4, 0xE2, 0x7D, 0x59, 0xC8, 0xC5, 0xF9, 0x6E, 0xC0, 0x31, 0xC0,
        0xC4, 0xE2, 0x7D, 0x58, 0xC0, 0xC5, 0xF5, 0xEF, 0xCF,
    ],
};
/// The title's loop: the part that is written over, whole instructions.
const LOOP: Site = Site {
    at: 0x25D_88CD,
    bytes: &[
        0xC4, 0xE1, 0xF9, 0x6E, 0xD0, 0xC4, 0xE2, 0x7D, 0x59, 0xD2, 0xC5, 0xED, 0xEB, 0xDC, 0xC5,
        0xED, 0xEB, 0xD5, 0xC5, 0xED, 0xEF, 0xD7, 0xC5, 0xE5, 0xEF, 0xDF, 0xC4, 0xE2, 0x6D, 0x37,
        0xD1, 0xC4, 0xE2, 0x65, 0x37, 0xD9, 0xC5, 0xE5, 0x6B, 0xD2, 0xC5, 0xBD, 0xEF, 0xD2, 0xC4,
        0xE3, 0x7D, 0x39, 0xD3, 0x01,
    ],
};
/// The rest of the loop, then the title's `jmp +2; xor ecx, ecx` between it and the code after it.
const LOOP_END: Site = Site {
    at: 0x25D_88FF,
    bytes: &[
        0xC5, 0xE9, 0x6B, 0xD3, 0xC5, 0xF9, 0x70, 0xD2, 0xD8, 0xC4, 0xE2, 0x7D, 0x33, 0xD2, 0xC5,
        0xED, 0x72, 0xF2, 0x1F, 0xC4, 0xC2, 0x6D, 0x8E, 0x04, 0x86, 0x48, 0x83, 0xC0, 0x08, 0x48,
        0x39, 0xC2, 0x75, 0xAC, 0xEB, 0x02, 0x31, 0xC9,
    ],
};
const WRITTEN: usize = LOOP.bytes.len();
/// From the loop's start to the code after it.
const TO_AFTER: usize = WRITTEN + LOOP_END.bytes.len();
/// `int3`: what is left of the written bytes, never executed.
const FILL: u8 = 0xCC;

/// The loop's place holds the value eight times in ymm0, N in rcx (at least 1, zero-extended), the destination in r14 and 0
/// in rax. Eight lanes at a time while eight are left, then one at a time: rising addresses, nothing at or past N. Changes
/// rax, rdx and the flags, which the title's loop changes too. Both ways out go to the code after the loop.
const PLAIN: [u8; 45] = [
    0x48, 0x89, 0xCA, // mov rdx, rcx
    0x48, 0x83, 0xE2, 0xF8, // and rdx, -8
    0x74, 0x0F, // je the rest
    0xC4, 0xC1, 0x7E, 0x7F, 0x04, 0x86, // eight: vmovdqu [r14+rax*4], ymm0
    0x48, 0x83, 0xC0, 0x08, // add rax, 8
    0x48, 0x39, 0xD0, // cmp rax, rdx
    0x75, 0xF1, // jne eight
    0x48, 0x39, 0xC8, // the rest: cmp rax, rcx
    0x74, 0x3B, // je the end
    0xC4, 0xC1, 0x79, 0x7E, 0x04, 0x86, // one: vmovd [r14+rax*4], xmm0
    0x48, 0xFF, 0xC0, // inc rax
    0x48, 0x39, 0xC8, // cmp rax, rcx
    0x75, 0xF2, // jne one
    0xEB, 0x2B, // jmp the end
];

/// The bytes written over the start of the title's loop.
const fn plain_loop() -> [u8; WRITTEN] {
    let mut new = [FILL; WRITTEN];
    let mut n = 0;
    while n < PLAIN.len() {
        new[n] = PLAIN[n];
        n += 1;
    }
    new
}

/// The loop, the title's or ours, as a routine of its own that counts how long it takes (`LARP_RT_GATHER_TIME`). It leaves
/// what the loop leaves; r8 to r11 are free there: the title calls a function right before the set-up and gives them new
/// values after the loop.
fn timed_loop(plain: bool, tally: &'static Tally) -> Vec<u8> {
    const NOW: [u8; 12] = [
        0x0F, 0xAE, 0xE8, // lfence
        0x0F, 0x31, // rdtsc
        0x48, 0xC1, 0xE2, 0x20, // shl rdx, 32
        0x48, 0x09, 0xD0, // or rax, rdx
    ];
    let mut code = vec![0x49, 0x89, 0xD2]; // mov r10, rdx
    code.extend(NOW);
    code.extend([0x49, 0x89, 0xC3]); // mov r11, rax
    code.extend([0x4C, 0x89, 0xD2]); // mov rdx, r10
    code.extend([0x31, 0xC0]); // xor eax, eax
    let body = code.len();
    if plain {
        code.extend(plain_loop());
    } else {
        code.extend(LOOP.bytes);
    }
    code.extend(LOOP_END.bytes);
    // Both ways out of either loop lead here; rcx, which the code after the loop reads, is as it was.
    debug_assert_eq!(code.len(), body + TO_AFTER);
    code.extend(NOW);
    code.extend([0x4C, 0x29, 0xD8]); // sub rax, r11
    code.extend([0x49, 0xBB]); // mov r11, tally
    code.extend((std::ptr::from_ref(tally) as u64).to_le_bytes());
    code.extend([0xF0, 0x49, 0x01, 0x03]); // lock add [r11], rax
    code.extend([0xF0, 0x49, 0x01, 0x4B, 0x08]); // lock add [r11+8], rcx
    code.extend([0xF0, 0x49, 0xFF, 0x43, 0x10]); // lock inc qword [r11+16]
    code.push(0xC3); // ret
    code
}

/// Written over the start of the title's loop: a call of `routine`, then on to the code after the loop.
fn call_and_go_on(routine: usize, from: usize) -> Result<[u8; WRITTEN], String> {
    let distance = i32::try_from(routine as i64 - (from as i64 + 5))
        .map_err(|_| "the routine is too far".to_owned())?;
    let mut new = [FILL; WRITTEN];
    new[0] = 0xE8;
    new[1..5].copy_from_slice(&distance.to_le_bytes());
    new[5..7].copy_from_slice(&[0xEB, (TO_AFTER - 7) as u8]);
    Ok(new)
}

/// # Safety
/// `base` is the mapped image of the build, before any title thread runs.
unsafe fn place(base: usize, plain: bool, tally: Option<&'static Tally>) -> Result<(), String> {
    // SAFETY: by the contract.
    unsafe { title_code::compare(base, &[&SET_UP, &LOOP, &LOOP_END]) }?;
    let at = base + LOOP.at;
    let new = match tally {
        Some(tally) => {
            let routine = larp_loader::callhook::near_code(at, &timed_loop(plain, tally))
                .map_err(|e| e.to_string())?;
            call_and_go_on(routine, at)?
        }
        None => plain_loop(),
    };
    // SAFETY: whole instructions compared above, entered only at their first; no title thread runs yet.
    unsafe { larp_loader::patch(at, LOOP.bytes, &new) }.map_err(|e| e.to_string())
}

/// Puts the loop in the image at `base`, if it is the build it was written for. Call once, before the title runs and after
/// [`cpu_timing::start`].
pub fn install(blake3_hex: &str, base: usize) {
    static PLAIN_PLACED: AtomicBool = AtomicBool::new(false);
    let tally = cpu_timing::on().then_some(&cpu_timing::BATCHES);
    title_code::guard(
        blake3_hex,
        "LARP_BATCH_FILL_PLAIN",
        Unset::Off,
        "plain stores in the batch lists",
        "the title fills them with its own masked stores",
        || {
            // SAFETY: the mapped image of the build, before any title thread runs.
            unsafe { place(base, true, tally) }?;
            PLAIN_PLACED.store(true, Relaxed);
            Ok(())
        },
    );
    if tally.is_some()
        && !PLAIN_PLACED.load(Relaxed)
        && blake3_hex.eq_ignore_ascii_case(title_code::BUILD)
    {
        // SAFETY: as above; nothing was written yet.
        match unsafe { place(base, false, tally) } {
            Ok(()) => tracing::info!("batch lists: the title's own loop is timed"),
            Err(why) => tracing::warn!("batch lists: the title's own loop is not timed: {why}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITES: [&Site; 3] = [&SET_UP, &LOOP, &LOOP_END];

    #[test]
    fn the_sites_touch_and_the_new_loop_leaves_where_the_titles_does() {
        assert_eq!(SET_UP.at + SET_UP.bytes.len(), LOOP.at);
        assert_eq!(LOOP.at + LOOP.bytes.len(), LOOP_END.at);
        assert_eq!((WRITTEN, TO_AFTER), (50, 88));
        // The title's backward branch goes to the loop's first byte.
        let whole = [LOOP.bytes, LOOP_END.bytes].concat();
        assert_eq!(whole[82..84], [0x75, 0u8.wrapping_sub(84)]);
        assert_eq!(whole[84..], [0xEB, 0x02, 0x31, 0xC9]);
        assert_eq!(
            (29 + usize::from(PLAIN[28]), 45 + usize::from(PLAIN[44])),
            (TO_AFTER, TO_AFTER)
        );
    }

    #[cfg(windows)]
    mod run {
        use super::*;
        use crate::guards::title_code::image::Image;
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
        };

        /// `loop_code` on a page of its own, then `ret` where the title's code goes on.
        fn code(loop_code: &[u8]) -> usize {
            // SAFETY: a fresh page, left to the end of the test process.
            let page = unsafe {
                VirtualAlloc(
                    std::ptr::null(),
                    0x1000,
                    MEM_RESERVE | MEM_COMMIT,
                    PAGE_EXECUTE_READWRITE,
                )
            } as usize;
            assert_ne!(page, 0);
            let bytes = [loop_code, &[0xC3]].concat();
            // SAFETY: inside the page.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), page as *mut u8, bytes.len()) };
            page
        }

        /// Runs a loop with the registers the title's set-up gives it. Returns what the code after it reads, and a live
        /// register neither loop may change.
        #[inline(never)]
        fn fill(code: usize, to: usize, n: u32, value: u32) -> (u64, usize, u64) {
            let last = u64::from(n).wrapping_sub(1) ^ (1 << 63);
            let (sign, last) = ([1u64 << 63; 4], [last; 4]);
            let (low, high, ones, values) =
                ([0u64, 1, 2, 3], [4u64, 5, 6, 7], [u64::MAX; 4], [value; 8]);
            let (rcx, r14, live): (u64, usize, u64);
            // SAFETY: a leaf function of its own convention, called with every register it reads; what either loop changes
            // is named.
            unsafe {
                std::arch::asm!(
                    "vmovdqu ymm0, [{values}]", "vmovdqu ymm1, [{last}]", "vmovdqu ymm4, [{low}]", "vmovdqu ymm5, [{high}]",
                    "vmovdqu ymm7, [{sign}]", "vmovdqu ymm8, [{ones}]", "vmovq xmm6, {mark}",
                    "call {code}",
                    "vmovq {live}, xmm6", "vzeroupper",
                    values = in(reg) values.as_ptr(), last = in(reg) last.as_ptr(), low = in(reg) low.as_ptr(),
                    high = in(reg) high.as_ptr(), sign = in(reg) sign.as_ptr(), ones = in(reg) ones.as_ptr(),
                    mark = in(reg) MARK, code = in(reg) code, live = lateout(reg) live,
                    inout("rcx") u64::from(n) => rcx, inout("r14") to => r14,
                    inout("rax") 0u64 => _, inout("rdx") (u64::from(n) + 7) & !7 => _,
                    out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _, out("xmm6") _,
                    out("xmm7") _, out("xmm8") _,
                );
            }
            (rcx, r14, live)
        }

        const MARK: u64 = 0x0123_4567_89AB_CDEF;

        #[test]
        fn the_new_loop_writes_what_the_titles_writes_and_leaves_the_same_registers() {
            if !std::arch::is_x86_feature_detected!("avx2") {
                return;
            }
            const GUARD: u8 = 0xA5;
            let old = code(&[LOOP.bytes, LOOP_END.bytes].concat());
            let new = code(&[&plain_loop()[..], LOOP_END.bytes].concat());
            for n in (1..=300u32).chain([1000, 1023, 1024, 1025, 4095, 4096, 4097, 65_535, 65_543])
            {
                // The title's list is aligned to 4; the last two are not.
                for shift in [0usize, 4, 8, 12, 20, 28, 60, 1, 7] {
                    let value = 0x8000_0001 ^ n.wrapping_mul(0x9E37_79B9);
                    let wanted: Vec<u8> = value.to_le_bytes().repeat(n as usize);
                    for code in [old, new] {
                        let mut bytes = vec![GUARD; n as usize * 4 + 256];
                        let to = bytes.as_mut_ptr() as usize + 64 + shift;
                        assert_eq!(
                            fill(code, to, n, value),
                            (u64::from(n), to, MARK),
                            "n {n} shift {shift}"
                        );
                        let (from, end) = (64 + shift, 64 + shift + wanted.len());
                        assert!(bytes[from..end] == wanted, "n {n} shift {shift}");
                        assert!(
                            bytes[..from]
                                .iter()
                                .chain(&bytes[end..])
                                .all(|&b| b == GUARD),
                            "n {n} shift {shift}"
                        );
                    }
                }
            }
        }

        #[test]
        fn only_the_start_of_the_loop_changes_and_other_code_is_left_alone() {
            let image = Image::new(&SITES);
            // SAFETY: the test's own image.
            unsafe { place_plain(image.base) }.unwrap();
            assert_eq!(image.read(SET_UP.at, SET_UP.bytes.len()), SET_UP.bytes);
            assert_eq!(image.read(LOOP.at, WRITTEN), plain_loop());
            assert_eq!(
                image.read(LOOP_END.at, LOOP_END.bytes.len()),
                LOOP_END.bytes
            );
            Image::new(&SITES).refuses_other_code(&SITES, place_plain);
        }

        /// # Safety
        /// As [`place`].
        unsafe fn place_plain(base: usize) -> Result<(), String> {
            // SAFETY: by the contract.
            unsafe { place(base, true, None) }
        }

        #[test]
        fn a_timed_loop_writes_the_same_counts_itself_and_goes_on_where_the_title_does() {
            if !std::arch::is_x86_feature_detected!("avx2") {
                return;
            }
            for plain in [false, true] {
                let tally: &'static Tally = Box::leak(Box::new(Tally::new()));
                let image = Image::new(&SITES);
                // SAFETY: the test's own image.
                unsafe { place(image.base, plain, Some(tally)) }.unwrap();
                image.write(LOOP.at + TO_AFTER, &[0xC3]);
                assert_eq!(
                    image.read(LOOP_END.at, LOOP_END.bytes.len()),
                    LOOP_END.bytes
                );
                let (mut fills, mut values) = (0, 0);
                for n in (1..=40u32).chain([1000, 4097]) {
                    let mut words = vec![7u32; n as usize + 8];
                    let to = words.as_mut_ptr() as usize;
                    assert_eq!(
                        fill_timed(image.base + LOOP.at, to, n, 0xC0DE),
                        (u64::from(n), to, MARK),
                        "{plain} {n}"
                    );
                    assert!(
                        words[..n as usize].iter().all(|&word| word == 0xC0DE),
                        "{plain} {n}"
                    );
                    assert!(
                        words[n as usize..].iter().all(|&word| word == 7),
                        "{plain} {n}"
                    );
                    (fills, values) = (fills + 1, values + u64::from(n));
                }
                assert_eq!(
                    (tally.fills.load(Relaxed), tally.values.load(Relaxed)),
                    (fills, values)
                );
                assert!(tally.ticks.load(Relaxed) > 0);
            }
        }

        /// [`fill`], for code that also changes r10 and r11.
        #[inline(never)]
        fn fill_timed(code: usize, to: usize, n: u32, value: u32) -> (u64, usize, u64) {
            // push r10; push r11; sub rsp, 8; mov r10, code; call r10; add rsp, 8; pop r11; pop r10; ret
            let mut keeps = vec![0x41, 0x52, 0x41, 0x53, 0x48, 0x83, 0xEC, 0x08, 0x49, 0xBA];
            keeps.extend(code.to_le_bytes());
            keeps.extend([
                0x41, 0xFF, 0xD2, 0x48, 0x83, 0xC4, 0x08, 0x41, 0x5B, 0x41, 0x5A,
            ]);
            fill(self::code(&keeps), to, n, value)
        }
    }
}
