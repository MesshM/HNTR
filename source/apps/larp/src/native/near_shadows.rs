//! Sharper sun shadows near the camera (`graphics.near_shadows = "high"`, `LARP_NEAR_SHADOWS`; off
//! by default). Three changes that only make sense together, for High and Ultra sun shadows:
//!
//! - on foot, the first cascade covers one and a half times more room around the character;
//! - the first three cascades end farther away (9, 23 and 56 m in place of 6, 17 and 50);
//! - the High map is 3072 points wide in place of 2048, so that the first cascade is as fine as before.
//!
//! The last cascade ends where it did, so distant shadows keep their reach. The title's bytes are
//! all compared first: if any is not the one expected, nothing is changed.
//!
//! From Coroq (GPL-3.0-or-later, the Coroq contributors), `hooks/sun_shadows/sharper.rs` and `sun_shadows.rs`.

use std::sync::atomic::{AtomicUsize, Ordering::Acquire, Ordering::Release};

use larp_loader::DetourError;

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// Around the character, how many times wider the first cascade is.
const EDGES: f32 = 1.5;
/// How strongly the cascades are drawn toward the camera; the title's own is about 0.9.
const SPLIT: f32 = 0.83;
/// Points across the High map.
const WIDTH: u32 = 3072;
const TITLE_WIDTH: u32 = 2048;

/// The sun shadow quality the player chose: Low, Medium, High, Ultra.
const HIGH: i32 = 2;
const QUALITY: usize = 0x50;
const SETTINGS: usize = 0x504_C1B0;

/// The map's width for each quality.
const WIDTHS: usize = 0x63D_EFF8;
const HIGH_WIDTH: usize = WIDTHS + 4 * HIGH as usize;

const SPLITS: usize = 0xCC_1690;
const FOLLOWED: usize = 0x2E_E0F0;
const SPLIT_CALL: usize = 0x146_E065;
const SPLIT_CALLS: [u8; 5] = [0xE8, 0x26, 0x36, 0x85, 0xFF];
const EDGES_CALL: usize = 0x98_142E;
const EDGES_CALLS: [u8; 5] = [0xE8, 0xBD, 0xCC, 0x96, 0xFF];

/// Every byte the three changes rely on, those they change included.
const TITLE: [(usize, &[u8]); 9] = [
    (WIDTHS, &[0x00, 0x06, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00]),
    (
        0x1CE_8BB7,
        &[
            0xBE, 0x00, 0x04, 0x00, 0x00, 0x83, 0xFA, 0x03, 0x77, 0x0D, 0x89, 0xD0, 0x4C, 0x8D, 0x15, 0x2E, 0x64, 0x6F,
            0x04, 0x41, 0x8B, 0x34, 0x82,
        ],
    ),
    (SPLIT_CALL - 4, &[0xC5, 0xF8, 0x28, 0xC6, 0xE8, 0x26, 0x36, 0x85, 0xFF]),
    (SPLITS, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xC8, 0x01, 0x00, 0x00]),
    (
        EDGES_CALL - 21,
        &[
            0xC5, 0xFA, 0x10, 0x0D, 0x17, 0xC9, 0xB5, 0x07, 0xC5, 0xFA, 0x10, 0x15, 0xAF, 0x5A, 0x64, 0x05, 0x48, 0x8D,
            0x4C, 0x24, 0x40, 0xE8, 0xBD, 0xCC, 0x96, 0xFF,
        ],
    ),
    (FOLLOWED, &[0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xE0, 0x00, 0x00, 0x00]),
    (SETTINGS, &[0xE9, 0x0B, 0x00, 0x00, 0x00]),
    (
        0x504_C1C0,
        &[
            0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x15, 0x7B, 0xA8, 0x05, 0x48, 0x8D, 0x15, 0x3E, 0x78, 0x02, 0x00,
            0x48, 0x8B, 0x48, 0x08, 0x48, 0x8B, 0x01, 0x48, 0x8B, 0x40, 0x48, 0x48, 0x39, 0xD0, 0x75, 0x10, 0xE8, 0x29,
            0x78, 0x02, 0x00, 0x48, 0x05, 0x50, 0x04, 0x00, 0x00, 0x48, 0x83, 0xC4, 0x28, 0xC3,
        ],
    ),
    (0xCC_38BC, &[0x8B, 0x51, QUALITY as u8]),
];

static BASE: AtomicUsize = AtomicUsize::new(0);

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim().eq_ignore_ascii_case("high"))
}

/// Whether the player's sun shadows are High or Ultra now.
unsafe fn sharp(base: usize) -> bool {
    // SAFETY: the title's getter of its settings, whose entry and body were compared.
    let settings: extern "system" fn() -> usize = unsafe { std::mem::transmute(base + SETTINGS) };
    unsafe { ((settings() + QUALITY) as *const i32).read_volatile() >= HIGH }
}

extern "system" fn split(weight: f32) {
    let base = BASE.load(Acquire);
    // SAFETY: the function the replaced call named, with its one argument.
    let title: extern "system" fn(f32) = unsafe { std::mem::transmute(base + SPLITS) };
    title(if unsafe { sharp(base) } { weight.min(SPLIT) } else { weight });
}

extern "system" fn around_the_followed(sphere: usize, scale: f32, ahead: f32) -> u8 {
    let base = BASE.load(Acquire);
    // SAFETY: the function the replaced call named, with its three arguments.
    let title: extern "system" fn(usize, f32, f32) -> u8 = unsafe { std::mem::transmute(base + FOLLOWED) };
    // Any scale but one was chosen by the title's scripts, and is kept.
    let scale = if scale == 1.0 && unsafe { sharp(base) } { EDGES } else { scale };
    title(sphere, scale, ahead)
}

unsafe fn bytes<'a>(at: usize, len: usize) -> &'a [u8] {
    unsafe { std::slice::from_raw_parts(at as *const u8, len) }
}

/// Makes the three changes, or none.
///
/// # Safety
/// `base` is the mapped title, which is not running yet; `call` retargets the direct call it is given.
unsafe fn place(base: usize, call: impl Fn(usize, &[u8; 5], usize) -> Result<(), DetourError>) -> Result<(), String> {
    if let Some((at, _)) = TITLE.iter().find(|(at, want)| unsafe { bytes(base + at, want.len()) } != *want) {
        return Err(format!("title+{at:#x} is not what was expected"));
    }
    BASE.store(base, Release);
    let made = unsafe { larp_loader::patch(base + HIGH_WIDTH, &TITLE_WIDTH.to_le_bytes(), &WIDTH.to_le_bytes()) }
        .and_then(|()| call(base + SPLIT_CALL, &SPLIT_CALLS, split as *const () as usize))
        .and_then(|()| call(base + EDGES_CALL, &EDGES_CALLS, around_the_followed as *const () as usize));
    let Err(why) = made else { return Ok(()) };
    let mut why = why.to_string();
    for (at, old) in [(EDGES_CALL, &EDGES_CALLS[..]), (SPLIT_CALL, &SPLIT_CALLS), (HIGH_WIDTH, &TITLE_WIDTH.to_le_bytes())] {
        let now = unsafe { bytes(base + at, old.len()) }.to_vec();
        if now != old
            && let Err(e) = unsafe { larp_loader::patch(base + at, &now, old) }
        {
            why.push_str(&format!("; title+{at:#x} not put back: {e}"));
        }
    }
    Err(why)
}

/// Before the title runs. Without `LARP_NEAR_SHADOWS=high` nothing is read or written.
pub(super) fn install(hash: &str, base: usize) {
    if !asked(std::env::var("LARP_NEAR_SHADOWS").ok().as_deref()) {
        return;
    }
    if !hash.eq_ignore_ascii_case(BUILD) {
        tracing::warn!("near_shadows: unknown title build; near sun shadows left as they are");
        return;
    }
    // SAFETY: the mapped title of the build these sites were read from, before any title thread runs.
    match unsafe { place(base, |at, old, hook| larp_loader::call_site(at, old, hook)) } {
        Ok(()) => tracing::info!(
            "near_shadows: on for High and Ultra sun shadows (first cascade x{EDGES}, split {SPLIT}, High map {WIDTH})"
        ),
        Err(why) => tracing::warn!("near_shadows: {why}; none of the three changes is made"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, PoisonError};
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree};

    static ONE_TITLE: Mutex<()> = Mutex::new(());
    const CHANGED: [(usize, usize); 3] = [(HIGH_WIDTH, 4), (SPLIT_CALL, 5), (EDGES_CALL, 5)];

    struct Image(usize);

    impl Image {
        fn new() -> Self {
            const BYTES: usize = 0x63E_0000;
            let base = unsafe { VirtualAlloc(std::ptr::null(), BYTES, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE) };
            assert!(!base.is_null());
            let image = Image(base as usize);
            for (at, code) in TITLE {
                image.put(at, code);
            }
            image
        }

        fn put(&self, at: usize, code: &[u8]) {
            unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), (self.0 + at) as *mut u8, code.len()) };
        }

        fn title(&self) -> Vec<Vec<u8>> {
            TITLE.iter().map(|(at, code)| unsafe { bytes(self.0 + at, code.len()) }.to_vec()).collect()
        }
    }

    impl Drop for Image {
        fn drop(&mut self) {
            unsafe { VirtualFree(self.0 as *mut _, 0, MEM_RELEASE) };
        }
    }

    unsafe fn by_loader(at: usize, old: &[u8; 5], hook: usize) -> Result<(), DetourError> {
        unsafe { larp_loader::call_site(at, old, hook) }
    }

    #[test]
    fn only_high_turns_it_on() {
        assert!(asked(Some("high")) && asked(Some(" HIGH ")));
        for value in [None, Some(""), Some("original"), Some("0"), Some("1")] {
            assert!(!asked(value), "{value:?}");
        }
    }

    #[test]
    fn the_replaced_calls_named_the_functions_the_hooks_call() {
        let target = |at: usize, code: [u8; 5]| {
            (at + 5).wrapping_add_signed(i32::from_le_bytes(code[1..].try_into().unwrap()) as isize)
        };
        assert_eq!(target(SPLIT_CALL, SPLIT_CALLS), SPLITS);
        assert_eq!(target(EDGES_CALL, EDGES_CALLS), FOLLOWED);
        // The size function reads its width from the table that is changed.
        assert_eq!(0x1CE_8BB7 + 19 + 0x46F_642E, WIDTHS);
    }

    #[test]
    fn the_three_changes_are_made_together_and_only_the_high_width_changes() {
        let _one = ONE_TITLE.lock().unwrap_or_else(PoisonError::into_inner);
        let image = Image::new();
        let before = image.title();
        unsafe { place(image.0, |at, old, hook| by_loader(at, old, hook)) }.unwrap();
        let widths: Vec<u32> =
            unsafe { bytes(image.0 + WIDTHS, 16) }.chunks_exact(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
        assert_eq!(widths, [1536, 1280, 3072, 4096]);
        for (at, old) in [(SPLIT_CALL, SPLIT_CALLS), (EDGES_CALL, EDGES_CALLS)] {
            let now = unsafe { bytes(image.0 + at, 5) };
            assert!(now[0] == 0xE8 && now != old);
        }
        for (i, (at, code)) in TITLE.iter().enumerate() {
            for (k, &byte) in unsafe { bytes(image.0 + at, code.len()) }.iter().enumerate() {
                let ours = CHANGED.iter().any(|&(from, len)| (from..from + len).contains(&(at + k)));
                assert!(ours || byte == before[i][k], "title+{:#x}", at + k);
            }
        }
    }

    #[test]
    fn one_other_byte_anywhere_and_nothing_is_changed() {
        let _one = ONE_TITLE.lock().unwrap_or_else(PoisonError::into_inner);
        let image = Image::new();
        for (at, code) in TITLE {
            image.put(at + code.len() - 1, &[code[code.len() - 1] ^ 0x10]);
            let before = image.title();
            let why = unsafe { place(image.0, |_, _, _| panic!("called")) }.unwrap_err();
            assert!(why.contains(&format!("{at:#x}")), "{why}");
            assert_eq!(image.title(), before);
            image.put(at, code);
        }
    }

    #[test]
    fn a_change_that_fails_takes_the_others_back() {
        let _one = ONE_TITLE.lock().unwrap_or_else(PoisonError::into_inner);
        let image = Image::new();
        let before = image.title();
        for failing in [SPLIT_CALL, EDGES_CALL] {
            let base = image.0;
            let why = unsafe {
                place(base, |at, old, hook| {
                    if at == base + failing { Err(DetourError::Protect(at)) } else { by_loader(at, old, hook) }
                })
            }
            .unwrap_err();
            assert!(!why.contains("not put back"), "{why}");
            assert_eq!(image.title(), before, "{failing:#x}");
        }
    }

    #[test]
    fn low_and_medium_shadows_and_what_scripts_ask_stay_the_title_s() {
        let _one = ONE_TITLE.lock().unwrap_or_else(PoisonError::into_inner);
        let image = Image::new();
        let mut settings = [0u8; QUALITY + 4];
        let settings_at = settings.as_mut_ptr() as usize;
        // mov rax, settings; ret
        image.put(SETTINGS, &[&[0x48, 0xB8][..], &settings_at.to_le_bytes(), &[0xC3]].concat());
        // movss [rip + given], xmm0; ret
        const GIVEN: usize = 0x1000;
        let far = (GIVEN as i64 - (SPLITS + 8) as i64) as i32;
        image.put(SPLITS, &[&[0xF3, 0x0F, 0x11, 0x05][..], &far.to_le_bytes(), &[0xC3]].concat());
        // movss [rcx], xmm1; ret
        image.put(FOLLOWED, &[0xF3, 0x0F, 0x11, 0x09, 0xC3]);
        BASE.store(image.0, Release);
        let quality = |q: i32| unsafe { ((settings_at + QUALITY) as *mut i32).write_volatile(q) };
        let cut = |q: i32, weight: f32| {
            quality(q);
            split(weight);
            unsafe { ((image.0 + GIVEN) as *const f32).read_volatile() }
        };
        let around = |q: i32, scale: f32| {
            quality(q);
            let mut sphere = 0f32;
            around_the_followed((&raw mut sphere) as usize, scale, 0.0);
            unsafe { (&raw const sphere).read_volatile() }
        };
        assert_eq!([0, 1, 2, 3].map(|q| cut(q, 0.9)), [0.9, 0.9, SPLIT, SPLIT]);
        assert_eq!([0, 1, 2, 3].map(|q| cut(q, 0.7)), [0.7; 4], "never nearer than the title");
        assert_eq!([0, 1, 2, 3].map(|q| around(q, 1.0)), [1.0, 1.0, EDGES, EDGES]);
        assert_eq!([0, 1, 2, 3].map(|q| around(q, 0.6)), [0.6; 4], "a scale of the title's scripts");
    }
}
