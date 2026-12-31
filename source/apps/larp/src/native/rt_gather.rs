//! The walk that turns a ray-tracing scene's entities into instances (title+0x3261FD0), done by us in the title's place
//! (`larp-rt-gather`): `LARP_RT_GATHER=check|1|helper`, off without it.
//!
//! - `check`: the title's walk runs as always, and every call it makes is compared with what ours would have asked for.
//!   Ours only reads ([`beside`]).
//! - `1`: ours. A block of records is looked at (reads only) and at once committed in the title's order, on the walk's
//!   thread, through the title's own functions.
//! - `helper`: the same, with a thread of ours that looks at blocks ahead of the walk's thread ([`helpers`]). The commit
//!   never leaves the walk's thread.
//!
//! The walk's one call belongs to `rt_scene`, which asks [`walk`] here. In `1` and `helper` no other byte of the title
//! changes; `check` also redirects the calls inside the title's walk. All of those calls are compared first in every mode.
//! What HNTR has in the functions the walk calls stays: they are called at their own entries. Only the prefetch that the
//! converted executable has inside the title's walk (title+0x3262703) is not used by ours, which asks for its own lines.
//!
//! From EngineHook 3.3.0 (`enginehook-adapter/src/rt_gather` and `sites/rt-gather.toml`), Copyright (C) 2026 the
//! EngineHook project, GPL-3.0-or-later.

#[path = "rt_gather/asked.rs"]
mod asked;
#[path = "rt_gather/beside.rs"]
mod beside;
#[path = "rt_gather/hand.rs"]
mod hand;
#[path = "rt_gather/helpers.rs"]
mod helpers;
#[path = "rt_gather/places.rs"]
mod places;

use std::cell::RefCell;
use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicU8, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use larp_rt_gather::commit::Walk;
use larp_rt_gather::compare::ARMS;
use larp_rt_gather::head::head;
use larp_rt_gather::lanes;
use larp_rt_gather::mem::Process;
use larp_rt_gather::vec;
use larp_rt_gather::walk::{Looks, end, look, look_block, records};

use crate::cpu_timing;
use crate::guards::title_code;
use asked::Asked;
use hand::Hand;
use places::{PLACES, Places};

const SWITCH: &str = "LARP_RT_GATHER";
/// Records of a block: looked at together, then committed.
const BLOCK: u32 = 64;

/// Who does the walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Mode {
    Title = 0,
    Check = 1,
    Ours = 2,
    Helped = 3,
}

impl Mode {
    /// `None`: a value that says nothing.
    fn of(value: Option<&str>) -> Option<Self> {
        match value.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            None | Some("" | "0" | "off" | "false" | "no") => Some(Self::Title),
            Some("check") => Some(Self::Check),
            Some("1" | "on" | "true" | "yes") => Some(Self::Ours),
            Some("helper") => Some(Self::Helped),
            Some(_) => None,
        }
    }

    fn now() -> Self {
        Self::numbered(MODE.load(Acquire))
    }

    fn numbered(number: u8) -> Self {
        match number {
            1 => Self::Check,
            2 => Self::Ours,
            3 => Self::Helped,
            _ => Self::Title,
        }
    }
}

static MODE: AtomicU8 = AtomicU8::new(Mode::Title as u8);
/// The title's functions (absolute), set before the mode: "find or make the geometry", "add an instance", the function of
/// each arm (in the order of [`ARMS`]), the simple models' for a strand, "near", the walk's last one and the row of the
/// tagged kinds.
static GEOMETRY: AtomicUsize = AtomicUsize::new(0);
static INSTANCE: AtomicUsize = AtomicUsize::new(0);
static GIVEN: [AtomicUsize; ARMS.len()] = [const { AtomicUsize::new(0) }; ARMS.len()];
static PART: AtomicUsize = AtomicUsize::new(0);
static NEAR: AtomicUsize = AtomicUsize::new(0);
static TAIL: AtomicUsize = AtomicUsize::new(0);
static TAGGED: AtomicUsize = AtomicUsize::new(0);
/// [`PLACES`] as addresses.
static HERE: OnceLock<Places> = OnceLock::new();

type GeometryFn = extern "system" fn(
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
) -> usize;
type InstanceFn = extern "system" fn(
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
) -> usize;
type GivenFn = extern "system" fn(usize, usize, usize, usize, usize, usize, usize, usize) -> usize;
type NearFn = extern "system" fn(usize, usize, usize, usize, usize, usize, usize, usize) -> usize;
type TailFn = extern "system" fn(usize) -> usize;
type TaggedFn = extern "system" fn(usize, usize, usize) -> usize;

/// A function of the title at `at` (absolute), as `F`.
///
/// # Safety
/// `at` is the address of a function of the title with the signature `F`.
unsafe fn title<F: Copy>(at: usize) -> F {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: by contract.
    unsafe { std::mem::transmute_copy(&at) }
}

/// The title's function kept in `slot`, as `F`.
///
/// # Safety
/// `F` is the signature of the function whose address [`place`] puts there, and that has run.
unsafe fn kept<F: Copy>(slot: &AtomicUsize) -> F {
    // SAFETY: by contract.
    unsafe { title(slot.load(Acquire)) }
}

/// A direct call inside the title's walk: where, what it calls, where that function's address is kept and what the call is
/// sent to in `check`.
struct Call {
    at: usize,
    to: usize,
    kept: &'static AtomicUsize,
    check: usize,
}

impl Call {
    fn bytes(&self) -> [u8; 5] {
        let mut bytes = [0xE8; 5];
        bytes[1..].copy_from_slice(&((self.to as i64 - self.at as i64 - 5) as i32).to_le_bytes());
        bytes
    }
}

/// Every call of the title's walk (and of its closures) that the commit makes itself.
fn calls() -> [Call; 19] {
    let call = |at, to, kept, check| Call {
        at,
        to,
        kept,
        check,
    };
    let instance = |at, check| call(at, 0x4E9_3BD0, &INSTANCE, check);
    let given = |at, to, arm: usize| call(at, to, &GIVEN[arm], beside::given_hook(arm));
    [
        call(
            0x326_AF31,
            0x29_1A00,
            &GEOMETRY,
            beside::geometry as *const () as usize,
        ),
        instance(0x326_B1BC, beside::instance as *const () as usize),
        instance(0x326_447F, beside::spot as *const () as usize),
        instance(0x326_578C, beside::strand as *const () as usize),
        instance(0x326_5669, beside::body_within as *const () as usize),
        instance(0x326_5910, beside::body_apart as *const () as usize),
        instance(0x326_5FBF, beside::scene_instance as *const () as usize),
        // In the order of `ARMS`.
        given(0x326_28E2, 0x326_6D10, 0),
        given(0x326_2985, 0x6A_8870, 1),
        given(0x326_293F, 0x515_F6E0, 2),
        given(0x326_2997, 0x326_8480, 3),
        given(0x326_5D75, 0x536_D5F0, 4),
        given(0x326_2B2C, 0x326_8D30, 5),
        given(0x326_2B54, 0x326_94E0, 6),
        call(
            0x326_3480,
            0x536_D5F0,
            &PART,
            beside::part as *const () as usize,
        ),
        call(
            0x326_306E,
            0x326_9CD0,
            &NEAR,
            beside::near_entity as *const () as usize,
        ),
        call(
            0x326_4DDF,
            0x326_9CD0,
            &NEAR,
            beside::near_strand as *const () as usize,
        ),
        call(
            0x326_5FE5,
            0x326_BE60,
            &TAIL,
            beside::tail as *const () as usize,
        ),
        call(
            0x326_37B9,
            0x6A_8720,
            &TAGGED,
            beside::tagged as *const () as usize,
        ),
    ]
}

/// # Safety
/// `base` is the mapped image of the build, before any title thread runs.
unsafe fn place(base: usize, mode: Mode) -> Result<(), String> {
    let calls = calls();
    for call in &calls {
        // SAFETY: inside the image, by the contract.
        if unsafe { ((base + call.at) as *const [u8; 5]).read() } != call.bytes() {
            return Err(format!(
                "title+{:#x} is not the call this walk was written for",
                call.at
            ));
        }
    }
    if !lanes::fits() || !vec::fits() {
        return Err("the processor has no AVX2, FMA and F16C".to_owned());
    }
    for call in &calls {
        call.kept.store(base + call.to, Release);
    }
    let _ = HERE.set(PLACES.at(base));
    if mode == Mode::Check {
        for call in &calls {
            // SAFETY: a direct call compared above; its hook takes and answers what the title's function does.
            unsafe { larp_loader::call_site(base + call.at, &call.bytes(), call.check) }
                .map_err(|e| e.to_string())?;
        }
    }
    MODE.store(mode as u8, Release);
    Ok(())
}

/// Reads the switch and gets ready for [`walk`], in the image at `base` whose original's hash is `blake3_hex`. Call once,
/// before the title runs. Answers whether the walk's time goes to the log.
pub fn install(blake3_hex: &str, base: usize) -> bool {
    let value = std::env::var(SWITCH).ok();
    let Some(mode) = Mode::of(value.as_deref()) else {
        tracing::warn!(
            "RT gather: {SWITCH} takes check, 1 or helper; the title gathers them itself"
        );
        return false;
    };
    if mode == Mode::Title {
        return false;
    }
    if !blake3_hex.eq_ignore_ascii_case(title_code::BUILD) {
        tracing::warn!("RT gather: the game is of another build; it gathers the objects itself");
        return false;
    }
    // SAFETY: the mapped image of the build, before any title thread runs.
    if let Err(why) = unsafe { place(base, mode) } {
        tracing::warn!("RT gather: not placed: {why}; the title gathers the objects itself");
        return false;
    }
    match mode {
        Mode::Check => tracing::info!(
            "RT gather: the title's walk, every call compared with ours ({SWITCH}=check)"
        ),
        _ => tracing::info!(
            form = lanes::form().0,
            helper = mode == Mode::Helped,
            "RT gather: our walk gathers the objects for the rays ({SWITCH}=0 gives the title's back)"
        ),
    }
    larp_hle::modules::lifecycle::log_at_exit(match mode {
        Mode::Check => beside::report_exit,
        _ => helpers::report_exit,
    });
    true
}

/// The walk of the scene at `scene`, for `rt_scene`: the title's, `original`, or ours.
///
/// # Safety
/// The calling thread stands at the title's one call of its walk, `original` is that walk and `scene` its argument.
pub unsafe fn walk(scene: usize, original: unsafe extern "system" fn(usize)) {
    // SAFETY: by the contract.
    let title = || unsafe { original(scene) };
    match (Mode::now(), HERE.get()) {
        (Mode::Check, Some(places)) => beside::walk(places, scene, || cpu_timing::walk(title)),
        (mode @ (Mode::Ours | Mode::Helped), Some(places)) => {
            cpu_timing::walk(|| ours(places, scene, mode == Mode::Helped));
        }
        _ => cpu_timing::walk(title),
    }
}

/// `n` a walk, for the log.
fn calls_a_walk(n: u64, walks: u64) -> f64 {
    (n as f64 / walks.max(1) as f64 * 10.0).round() / 10.0
}

thread_local! {
    /// This thread's looks, kept between walks.
    static LOOKS: RefCell<Looks> = RefCell::new(Looks::default());
}

/// Our walk of the scene at `scene`, on the thread and at the place of the title's; `help`: with the helper, when it is free
/// and the scene has blocks for it.
fn ours(places: &'static Places, scene: usize, help: bool) {
    // SAFETY: the walk reads and writes what the title's walk does, on the thread that was about to run it.
    let (m, mut hand) = unsafe { (Process::new(), Hand::new(places)) };
    let s = scene as u64;
    LOOKS.with_borrow_mut(|looks| {
        let (world, asked) = (places.world(&m), Asked(places));
        let seen = head(&m, &asked, &world, s);
        let again = |hand: &Hand, record: u64, fresh: &mut Looks| {
            look(hand, &asked, &world, &seen, s, record, fresh)
        };
        let size = records(&m, s);
        // With a helper the walk's end is found first, and only the blocks before it are handed out.
        let last = if help { end(&m, s, size) } else { size };
        let mut helper = if help {
            helpers::open(places, s, world, seen, last)
        } else {
            None
        };
        let mut walk = Walk::begin(&mut hand, &world, s);
        let mut from = 0;
        loop {
            let to = last.min(from + BLOCK);
            let (rows, on): (&Looks, bool) = match &mut helper {
                Some(helper) => {
                    let rows = helper.fetch((from / BLOCK) as usize, looks, |k, rows| {
                        rows.clear();
                        let from = k as u32 * BLOCK;
                        look_block(
                            &m,
                            &asked,
                            &world,
                            &seen,
                            s,
                            from,
                            last.min(from + BLOCK),
                            rows,
                        );
                    });
                    (rows, true)
                }
                None => {
                    looks.clear();
                    let on = look_block(&m, &asked, &world, &seen, s, from, to, looks);
                    (&*looks, on)
                }
            };
            walk.block(&mut hand, &asked, &world, s, rows, again);
            if !on || to >= last {
                break;
            }
            from = to;
        }
        if let Some(helper) = helper {
            helper.close(walk.late);
        }
        Walk::end(&mut hand, &world, s);
    });
    helpers::WALKS.fetch_add(1, Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_rt_gather::entry::Unported;

    #[test]
    fn the_switch_names_the_mode_and_anything_else_leaves_the_title_alone() {
        for (value, mode) in [
            (None, Some(Mode::Title)),
            (Some(""), Some(Mode::Title)),
            (Some("0"), Some(Mode::Title)),
            (Some(" CHECK "), Some(Mode::Check)),
            (Some("1"), Some(Mode::Ours)),
            (Some("Helper"), Some(Mode::Helped)),
            (Some("2"), None),
        ] {
            assert_eq!(Mode::of(value), mode, "{value:?}");
        }
        for mode in [Mode::Title, Mode::Check, Mode::Ours, Mode::Helped] {
            assert_eq!(Mode::numbered(mode as u8), mode);
        }
    }

    #[test]
    fn the_calls_are_the_bytes_of_the_supported_build() {
        let calls = calls();
        let bytes = |at: usize| calls.iter().find(|call| call.at == at).unwrap().bytes();
        for (at, expected) in [
            (0x326_AF31, [0xE8, 0xCA, 0x6A, 0x02, 0xFD]),
            (0x326_B1BC, [0xE8, 0x0F, 0x8A, 0xC2, 0x01]),
            (0x326_447F, [0xE8, 0x4C, 0xF7, 0xC2, 0x01]),
            (0x326_578C, [0xE8, 0x3F, 0xE4, 0xC2, 0x01]),
            (0x326_5669, [0xE8, 0x62, 0xE5, 0xC2, 0x01]),
            (0x326_5910, [0xE8, 0xBB, 0xE2, 0xC2, 0x01]),
            (0x326_5FBF, [0xE8, 0x0C, 0xDC, 0xC2, 0x01]),
            (0x326_28E2, [0xE8, 0x29, 0x44, 0x00, 0x00]),
            (0x326_2985, [0xE8, 0xE6, 0x5E, 0x44, 0xFD]),
            (0x326_293F, [0xE8, 0x9C, 0xCD, 0xEF, 0x01]),
            (0x326_2997, [0xE8, 0xE4, 0x5A, 0x00, 0x00]),
            (0x326_5D75, [0xE8, 0x76, 0x78, 0x10, 0x02]),
            (0x326_2B2C, [0xE8, 0xFF, 0x61, 0x00, 0x00]),
            (0x326_2B54, [0xE8, 0x87, 0x69, 0x00, 0x00]),
            (0x326_3480, [0xE8, 0x6B, 0xA1, 0x10, 0x02]),
            (0x326_306E, [0xE8, 0x5D, 0x6C, 0x00, 0x00]),
            (0x326_4DDF, [0xE8, 0xEC, 0x4E, 0x00, 0x00]),
            (0x326_5FE5, [0xE8, 0x76, 0x5E, 0x00, 0x00]),
            (0x326_37B9, [0xE8, 0x62, 0x4F, 0x44, 0xFD]),
        ] {
            assert_eq!(bytes(at), expected, "{at:#x}");
        }
        let mut sites: Vec<_> = calls.iter().map(|call| call.at).collect();
        sites.sort_unstable();
        sites.dedup();
        assert_eq!(sites.len(), calls.len(), "each call once");
    }

    #[test]
    fn the_functions_of_the_arms_are_kept_in_the_arms_own_order() {
        assert!(
            ARMS.iter()
                .enumerate()
                .all(|(at, (arm, _))| *arm as usize == at)
        );
        let of = |arm: Unported| {
            let kept: *const AtomicUsize = &GIVEN[arm as usize];
            calls()
                .iter()
                .find(|call| std::ptr::eq(call.kept, kept))
                .unwrap()
                .to
        };
        assert_eq!(of(Unported::Kind0Or21), 0x326_6D10);
        assert_eq!(of(Unported::Composite), 0x6A_8870);
        assert_eq!(of(Unported::Kind25), 0x515_F6E0);
        assert_eq!(of(Unported::Kind8), 0x326_8480);
        assert_eq!(of(Unported::SimpleModel), 0x536_D5F0);
        assert_eq!(of(Unported::Kind2), 0x326_8D30);
        assert_eq!(of(Unported::Kind23), 0x326_94E0);
    }

    #[test]
    fn places_move_with_the_image_and_slots_do_not() {
        let moved = PLACES.at(0x1000);
        assert_eq!(
            (moved.tan, moved.slot_shape),
            (PLACES.tan + 0x1000, PLACES.slot_shape)
        );
        assert_eq!(
            (moved.kept_heap, moved.kept_heap_begin_at),
            (PLACES.kept_heap + 0x1000, PLACES.kept_heap_begin_at)
        );
        assert_eq!(
            (moved.kind9_pool, moved.kind9_key_at),
            (PLACES.kind9_pool + 0x1000, PLACES.kind9_key_at)
        );
    }

    #[cfg(windows)]
    #[test]
    fn other_code_is_refused_and_only_the_check_changes_the_titles_calls() {
        use crate::guards::title_code::image::Image;
        let fresh = || {
            let image = Image::new(&[]);
            calls()
                .iter()
                .for_each(|call| image.write(call.at, &call.bytes()));
            image
        };
        let sites = |image: &Image| {
            calls()
                .iter()
                .map(|call| image.read(call.at, 5))
                .collect::<Vec<_>>()
        };
        for call in calls() {
            for mode in [Mode::Check, Mode::Ours, Mode::Helped] {
                let image = fresh();
                image.write(call.at + 4, &[call.bytes()[4] ^ 1]);
                let before = sites(&image);
                // SAFETY: the test's own image.
                assert!(
                    unsafe { place(image.base, mode) }.is_err(),
                    "{:#x}",
                    call.at
                );
                assert_eq!((sites(&image), Mode::now()), (before, Mode::Title));
            }
        }
        if !lanes::fits() || !vec::fits() {
            return;
        }
        for (mode, changes) in [
            (Mode::Ours, false),
            (Mode::Helped, false),
            (Mode::Check, true),
        ] {
            let image = fresh();
            let before = sites(&image);
            // SAFETY: as above.
            unsafe { place(image.base, mode) }.unwrap();
            MODE.store(Mode::Title as u8, Release);
            assert!(
                sites(&image)
                    .iter()
                    .zip(&before)
                    .all(|(now, was)| (now != was) == changes),
                "{mode:?}"
            );
        }
    }
}
