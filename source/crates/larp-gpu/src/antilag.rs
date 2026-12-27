//! AMD Radeon Anti-Lag 2 for DirectX 12 (`graphics.anti_lag_2`, the F10 menu's
//! row, or `LARP_ANTI_LAG_2=1`; off by default): the AMD driver
//! (`amdxc64.dll`, `AmdExtD3DCreateInterface`) delays each game tick so the
//! title reads its input as late as the card allows.
//!
//! Ported from Vodka Continued's `crates/larp-gpu/src/antilag.rs` (GPL-3.0;
//! itself from larpcity's and `eikkapine/jaxe`'s), with the calls and layouts
//! checked against AMD's `ffx_antilag2_dx12.h` (MIT). Unlike that port, it
//! stays on while frames are generated and marks them for the driver:
//!
//! - [`end_of_frame`]: once per image of the title's, on the thread that
//!   presents it, its work submitted and before any frame is generated. It
//!   decides for that image: gives the driver the mode when it changes, and
//!   marks `MarkEndOfFrameRendering`.
//! - [`tick_start`]: the SDK's waiting `Update`, once per game tick, on the
//!   title's update thread before the tick reads the pad. The frame cap stays
//!   the layer's own (`maxFPS` is always 0).
//! - [`frame_type`]: `SetFrameGenFrameType`, just before each of our
//!   Presents, on whichever thread makes it.
//! - With XeSS frame generation, whose Presents are not ours to mark, it is
//!   off; and outside a game (menus over it, loading screens), where the title
//!   keeps presenting and no tick runs.
//! - The pictures of an image are marked all or none, as decided when they
//!   were queued ([`marking`]); and "off" waits until none that is to be
//!   marked is still to be shown. Images queued meanwhile are not marked.
//!
//! The SDK puts the two markers on the render and presentation threads while
//! `Update` runs on the input thread, so they take no lock: one that did would
//! hold a Present for as long as the driver's wait lasts.
//!
//! The interface is made at the first tick that asks for it, and only an
//! `S_OK` there counts. Otherwise the option does nothing, said once in the
//! log. With the option off nothing is looked for, loaded or called.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{S_FALSE, S_OK};
use windows::core::{GUID, HRESULT, Interface};

/// `IAmdExtAntiLagApi` (`44085fbe-e839-40c5-bf38-0ebc5ab4d0a6`).
const IID_ANTI_LAG: GUID = GUID::from_u128(0x44085fbe_e839_40c5_bf38_0ebc5ab4d0a6);

/// SDK `APIData_v1`: the mode, 32 bytes.
#[repr(C)]
struct ApiDataV1 {
    size: u32,
    version: u32,
    /// [`MODE_ON`] or [`MODE_OFF`].
    mode: u32,
    control: *const u8,
    control_len: u32,
    max_fps: u32,
}
const _: () = {
    assert!(std::mem::size_of::<ApiDataV1>() == 32);
    assert!(std::mem::offset_of!(ApiDataV1, mode) == 8);
    assert!(std::mem::offset_of!(ApiDataV1, control) == 16);
    assert!(std::mem::offset_of!(ApiDataV1, control_len) == 24);
    assert!(std::mem::offset_of!(ApiDataV1, max_fps) == 28);
};

/// The SDK's modes.
const MODE_ON: u32 = 1;
const MODE_OFF: u32 = 2;
/// Nothing given to the driver yet.
const NONE: u32 = 0;

/// SDK `APIData_v2`: the frame generation markers, 176 bytes.
#[repr(C)]
struct ApiDataV2 {
    size: u32,
    version: u32,
    flags: u32,
    frame: u64,
    reserved: [u64; 19],
}
const _: () = {
    assert!(std::mem::size_of::<ApiDataV2>() == 176);
    assert!(std::mem::offset_of!(ApiDataV2, flags) == 8);
    assert!(std::mem::offset_of!(ApiDataV2, frame) == 16);
};

/// `APIData_v2::Flags` bits.
const SIGNAL_FG_FRAME_TYPE: u32 = 1 << 2;
const IS_INTERPOLATED_FRAME: u32 = 1 << 3;
const SIGNAL_END_OF_FRAME: u32 = 1 << 5;

impl ApiDataV1 {
    fn mode(mode: u32) -> ApiDataV1 {
        ApiDataV1 { size: 32, version: 1, mode, control: std::ptr::null(), control_len: 0, max_fps: 0 }
    }
}

impl ApiDataV2 {
    fn marker(flags: u32) -> ApiDataV2 {
        ApiDataV2 { size: std::mem::size_of::<ApiDataV2>() as u32, version: 2, flags, frame: 0, reserved: [0; 19] }
    }
}

const fn frame_type_flags(generated: bool) -> u32 {
    SIGNAL_FG_FRAME_TYPE | if generated { IS_INTERPOLATED_FRAME } else { 0 }
}

/// `IUnknown` + `UpdateAntiLagState`.
#[repr(C)]
struct Vtbl {
    _query: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(this: *mut c_void) -> u32,
    update: unsafe extern "system" fn(this: *mut c_void, data: *mut c_void) -> HRESULT,
}

/// The driver's interface; releases its one reference when dropped.
struct Api(*mut c_void);
// SAFETY: a driver interface the SDK calls from the input, render and
// presentation threads of a title; it is not tied to the thread that made it.
unsafe impl Send for Api {}
// SAFETY: as above. `Update` calls are serialized by GIVING; the markers run
// beside them, as in the SDK's own use.
unsafe impl Sync for Api {}

impl Api {
    /// `UpdateAntiLagState`: a record to mark or change state, null to wait.
    fn call(&self, data: *mut c_void) -> HRESULT {
        // SAFETY: a live interface with this vtable; the driver accepts null or
        // one of the SDK's records, valid through the call.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).update)(self.0, data)
        }
    }

    fn update(&self, data: Option<&mut ApiDataV1>) -> HRESULT {
        self.call(data.map_or(std::ptr::null_mut(), |d| std::ptr::from_mut(d).cast()))
    }

    fn mark(&self, flags: u32) -> HRESULT {
        let mut data = ApiDataV2::marker(flags);
        self.call((&mut data as *mut ApiDataV2).cast())
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        // SAFETY: `Api` owns the one reference the driver handed out.
        unsafe {
            let vtbl = *(self.0 as *const *const Vtbl);
            ((*vtbl).release)(self.0);
        }
    }
}

/// What the settings ask for: `LARP_ANTI_LAG_2` until [`set`] says otherwise.
static WANTED: LazyLock<AtomicBool> =
    LazyLock::new(|| AtomicBool::new(asked_by_env(std::env::var("LARP_ANTI_LAG_2").ok().as_deref())));
/// The last mode the driver accepted, or [`NONE`].
static GIVEN: AtomicU32 = AtomicU32::new(NONE);
/// The driver refused to turn on: not asked again until the option is
/// toggled.
static REFUSED: AtomicBool = AtomicBool::new(false);
/// Serializes the mode changes and waits.
static GIVING: Mutex<()> = Mutex::new(());
/// Whether the image being presented is to be marked ([`end_of_frame`]).
static MARKING: AtomicBool = AtomicBool::new(false);
/// The title's images since its last game tick.
static SINCE_TICK: AtomicU32 = AtomicU32::new(0);
/// The last game tick noted, by [`now_ms`]; 0 is none yet.
static LAST_TICK: AtomicU64 = AtomicU64::new(0);
/// No game is being played once more images than this came without a tick,
/// and for this long. A tick runs for each frame of a game, a few images
/// behind at most; a hitch of the simulation alone is not enough.
const IDLE_PRESENTS: u32 = 8;
const IDLE_TIME: Duration = Duration::from_millis(250);

/// Milliseconds since the first call, from 1.
fn now_ms() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    u64::try_from(START.elapsed().as_millis()).unwrap_or(u64::MAX - 1) + 1
}

fn asked_by_env(raw: Option<&str>) -> bool {
    raw.map(str::trim).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true"))
}

/// Asks for Anti-Lag 2 or for it off, from any thread; the driver hears it at
/// the next image.
pub fn set(on: bool) {
    if WANTED.swap(on, Relaxed) != on {
        REFUSED.store(false, Relaxed);
    }
}

/// Whether Anti-Lag 2 is asked for, for the menu.
pub fn wanted() -> bool {
    WANTED.load(Relaxed)
}

/// The driver's interface, or why there is none.
static API: OnceLock<Result<Api, String>> = OnceLock::new();

/// The driver's interface, made on the first call once the host device exists.
fn api() -> Option<&'static Api> {
    if let Some(made) = API.get() {
        return made.as_ref().ok();
    }
    // No device yet: nothing is settled, the next tick looks again.
    let device = crate::host::host()?.device.clone();
    API.get_or_init(|| {
        let made = create(&device);
        if let Err(why) = &made {
            tracing::info!("Anti-Lag 2 requested but unavailable: {why}");
        }
        made
    })
    .as_ref()
    .ok()
}

/// The SDK's `Initialize`: the interface, then the mode set to off, each of
/// which must answer `S_OK`.
fn create(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) -> Result<Api, String> {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows::core::s;
    type Create = unsafe extern "system" fn(
        outer: *mut c_void,
        riid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT;
    // SAFETY: queries the AMD D3D12 user-mode driver if it is loaded.
    let module = unsafe { GetModuleHandleA(s!("amdxc64.dll")) }.map_err(|_| "amdxc64.dll not loaded".to_owned())?;
    // SAFETY: resolves the AMD extension factory export.
    let proc = unsafe { GetProcAddress(module, s!("AmdExtD3DCreateInterface")) }
        .ok_or_else(|| "driver does not export AmdExtD3DCreateInterface".to_owned())?;
    // SAFETY: the factory signature of the SDK.
    let create_fn: Create = unsafe { std::mem::transmute(proc) };
    let mut out = std::ptr::null_mut();
    // SAFETY: the host D3D12 device as the outer IUnknown; `out` is local.
    let hr = unsafe { create_fn(device.as_raw(), &IID_ANTI_LAG, &mut out) };
    if hr != S_OK || out.is_null() {
        return Err(format!("driver returned no IAmdExtAntiLagApi ({hr:?})"));
    }
    let api = Api(out);
    let hr = api.update(Some(&mut ApiDataV1::mode(MODE_OFF)));
    if hr != S_OK {
        return Err(format!("driver refused the Anti-Lag 2 state ({hr:?})"));
    }
    Ok(api)
}

/// Whether the image being presented is to be marked: the one decision of
/// [`end_of_frame`], for what is queued or presented of it.
pub(crate) fn marking() -> bool {
    MARKING.load(Relaxed)
}

fn mark(flags: u32) {
    let Some(api) = API.get().and_then(|made| made.as_ref().ok()) else { return };
    let hr = api.mark(flags);
    if hr != S_OK {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(?hr, flags, "Anti-Lag 2: the driver refused a frame marker (said once)"));
    }
}

/// Why Anti-Lag 2 is to be off at an image, if it is. `quiet` is the time
/// since the last game tick, none before the first.
fn off_reason(asked: bool, xefg: bool, images: u32, quiet: Option<Duration>) -> Option<&'static str> {
    if !asked {
        return Some("turned off");
    }
    if xefg {
        return Some("XeSS frame generation");
    }
    match quiet {
        None => Some("no game tick yet"),
        Some(quiet) if images > IDLE_PRESENTS && quiet >= IDLE_TIME => Some("no game ticks"),
        Some(_) => None,
    }
}

/// An image's one step: gives the driver the mode if it is to change, and
/// says whether the image is marked. `give` answers none when the driver
/// cannot be asked now; the next image asks again.
fn step(
    off: Option<&'static str>,
    pending: impl FnOnce() -> bool,
    given: &AtomicU32,
    refused: &AtomicBool,
    give: impl FnOnce(u32) -> Option<HRESULT>,
) -> bool {
    let on = given.load(Relaxed) == MODE_ON;
    let Some(why) = off else {
        if on {
            return true;
        }
        if refused.load(Relaxed) {
            return false;
        }
        return match give(MODE_ON) {
            Some(S_OK) => {
                tracing::info!("Anti-Lag 2 on");
                given.store(MODE_ON, Relaxed);
                true
            }
            Some(hr) => {
                refused.store(true, Relaxed);
                say_refused(hr);
                false
            }
            None => false,
        };
    };
    // Off waits for the pictures that are still to be marked.
    if on && !pending() {
        match give(MODE_OFF) {
            Some(S_OK) => {
                tracing::info!("Anti-Lag 2 off: {why}");
                given.store(MODE_OFF, Relaxed);
            }
            // Still on: asked again at the next image.
            Some(hr) => say_refused(hr),
            None => {}
        }
    }
    false
}

fn say_refused(hr: HRESULT) {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::warn!(?hr, "Anti-Lag 2: the driver refused an update (said once)"));
}

/// XeSS frame generation runs, or Intel's swap chain still presents after it was turned off.
fn xefg() -> bool {
    crate::xefg::on() || crate::xefg::presents()
}

/// The title's frame is submitted and about to be presented.
pub(crate) fn end_of_frame() {
    // With the option off, and the driver not on, this is all it costs.
    if !wanted() && GIVEN.load(Relaxed) != MODE_ON {
        MARKING.store(false, Relaxed);
        // Turned on again, it waits for a tick of the game's.
        LAST_TICK.store(0, Relaxed);
        return;
    }
    let images = SINCE_TICK.fetch_add(1, Relaxed).saturating_add(1);
    let last = LAST_TICK.load(Relaxed);
    let quiet = (last != 0).then(|| Duration::from_millis(now_ms().saturating_sub(last)));
    let off = off_reason(wanted(), xefg(), images, quiet);
    // The interface is made at the first image that turns it on.
    let interface = if off.is_none() { api() } else { API.get().and_then(|made| made.as_ref().ok()) };
    let marked = interface.is_some_and(|api| {
        step(off, crate::framegen::marked_pending, &GIVEN, &REFUSED, |mode| {
            // Not waited for: a tick holds it through the driver's wait.
            let _one = match GIVING.try_lock() {
                Ok(one) => one,
                Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
                Err(TryLockError::WouldBlock) => return None,
            };
            let hr = api.update(Some(&mut ApiDataV1::mode(mode)));
            if hr == S_OK {
                // Before the lock goes: a tick looks at it once it has it.
                GIVEN.store(mode, Relaxed);
            }
            Some(hr)
        })
    });
    MARKING.store(marked, Relaxed);
    if marked {
        mark(SIGNAL_END_OF_FRAME);
    }
}

/// Just before one of our Presents of a batch that is `marked` (what
/// [`marking`] said when it was queued): whether its picture is a generated
/// one (the SDK's `SetFrameGenFrameType`).
pub(crate) fn frame_type(generated: bool, marked: bool) {
    if marked {
        mark(frame_type_flags(generated));
    }
}

/// One game tick's start, on the title's update thread, before the tick reads
/// the pad: where the driver waits, while it is on.
pub(crate) fn tick_start() {
    let on = GIVEN.load(Relaxed) == MODE_ON;
    if !wanted() && !on {
        return;
    }
    SINCE_TICK.store(0, Relaxed);
    LAST_TICK.store(now_ms(), Relaxed);
    if !on || !wanted() || xefg() {
        return;
    }
    let Some(api) = API.get().and_then(|made| made.as_ref().ok()) else { return };
    let _one = GIVING.lock().unwrap_or_else(PoisonError::into_inner);
    // The presenting thread may have given "off" meanwhile.
    if GIVEN.load(Relaxed) != MODE_ON {
        return;
    }
    // `Update` accepts either answer to the waiting call.
    let hr = api.update(None);
    if hr != S_OK && hr != S_FALSE {
        say_refused(hr);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::E_FAIL;

    /// One image: whether it is marked, and the modes the driver was given.
    fn image(
        off: Option<&'static str>,
        pending: bool,
        given: &AtomicU32,
        refused: &AtomicBool,
        answer: Option<HRESULT>,
    ) -> (bool, Vec<u32>) {
        let mut modes = Vec::new();
        let marked = step(off, || pending, given, refused, |mode| {
            modes.push(mode);
            answer
        });
        (marked, modes)
    }

    #[test]
    fn the_mode_is_given_once_when_it_changes() {
        let (given, refused) = (AtomicU32::new(NONE), AtomicBool::new(false));
        let off = Some("turned off");
        assert_eq!(image(off, false, &given, &refused, Some(S_OK)), (false, vec![]));
        assert_eq!(image(None, false, &given, &refused, Some(S_OK)), (true, vec![MODE_ON]));
        assert_eq!(image(None, true, &given, &refused, Some(S_OK)), (true, vec![]));
        assert_eq!(image(off, false, &given, &refused, Some(S_OK)), (false, vec![MODE_OFF]));
        assert_eq!(image(off, false, &given, &refused, Some(S_OK)), (false, vec![]));
    }

    #[test]
    fn off_waits_for_the_marked_pictures_and_marks_no_new_ones() {
        let (given, refused) = (AtomicU32::new(MODE_ON), AtomicBool::new(false));
        let off = Some("turned off");
        for _ in 0..3 {
            assert_eq!(image(off, true, &given, &refused, Some(S_OK)), (false, vec![]));
            assert_eq!(given.load(Relaxed), MODE_ON);
        }
        assert_eq!(image(off, false, &given, &refused, Some(S_OK)), (false, vec![MODE_OFF]));
        assert_eq!(given.load(Relaxed), MODE_OFF);
    }

    #[test]
    fn a_driver_that_cannot_be_asked_now_is_asked_at_the_next_image() {
        let (given, refused) = (AtomicU32::new(NONE), AtomicBool::new(false));
        assert_eq!(image(None, false, &given, &refused, None), (false, vec![MODE_ON]));
        assert_eq!(image(None, false, &given, &refused, Some(S_OK)), (true, vec![MODE_ON]));
        assert_eq!(image(Some("x"), false, &given, &refused, None), (false, vec![MODE_OFF]));
        assert_eq!(given.load(Relaxed), MODE_ON);
    }

    #[test]
    fn only_s_ok_turns_it_on_and_a_refusal_is_not_asked_again() {
        for answer in [S_FALSE, E_FAIL] {
            let (given, refused) = (AtomicU32::new(NONE), AtomicBool::new(false));
            assert_eq!(image(None, false, &given, &refused, Some(answer)), (false, vec![MODE_ON]));
            assert_eq!(given.load(Relaxed), NONE);
            assert_eq!(image(None, false, &given, &refused, Some(S_OK)), (false, vec![]));
        }
    }

    #[test]
    fn a_refused_off_is_asked_again() {
        let (given, refused) = (AtomicU32::new(MODE_ON), AtomicBool::new(false));
        assert_eq!(image(Some("x"), false, &given, &refused, Some(E_FAIL)), (false, vec![MODE_OFF]));
        assert_eq!(given.load(Relaxed), MODE_ON);
        assert!(!refused.load(Relaxed));
        assert_eq!(image(Some("x"), false, &given, &refused, Some(S_OK)), (false, vec![MODE_OFF]));
    }

    #[test]
    fn a_game_is_left_only_after_enough_images_and_time_without_a_tick() {
        let long = Some(IDLE_TIME);
        let short = Some(IDLE_TIME - Duration::from_millis(1));
        assert_eq!(off_reason(true, false, 1, Some(Duration::ZERO)), None);
        assert_eq!(off_reason(true, false, IDLE_PRESENTS + 1, short), None);
        assert_eq!(off_reason(true, false, IDLE_PRESENTS, long), None);
        assert_eq!(off_reason(true, false, IDLE_PRESENTS + 1, long), Some("no game ticks"));
        assert_eq!(off_reason(true, false, 1, None), Some("no game tick yet"));
        assert_eq!(off_reason(false, false, 1, long), Some("turned off"));
        assert_eq!(off_reason(true, true, 1, long), Some("XeSS frame generation"));
    }

    #[test]
    fn markers_are_the_sdk_bitfields() {
        assert_eq!(frame_type_flags(true), 0b1100);
        assert_eq!(frame_type_flags(false), 0b0100);
        assert_eq!(SIGNAL_END_OF_FRAME, 0b10_0000);
        let data = ApiDataV2::marker(SIGNAL_END_OF_FRAME);
        assert_eq!((data.size, data.version, data.frame), (176, 2, 0));
    }

    #[test]
    fn the_cap_stays_the_layers() {
        assert_eq!(ApiDataV1::mode(MODE_ON).max_fps, 0);
    }

    #[test]
    fn the_variable_is_off_unless_it_says_on() {
        for raw in [None, Some(""), Some("0"), Some("off"), Some("x")] {
            assert!(!asked_by_env(raw), "{raw:?}");
        }
        for raw in ["1", " on ", "TRUE"] {
            assert!(asked_by_env(Some(raw)), "{raw}");
        }
    }
}
