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
//! - [`tick_start`]: the SDK's `Update`, once per game tick, on the title's
//!   update thread before the tick reads the pad. It is where the driver
//!   waits. The frame cap stays the layer's own (`maxFPS` is always 0).
//! - [`end_of_frame`]: `MarkEndOfFrameRendering`, on the thread that presents
//!   for the title, once its frame's work is submitted and before any frame
//!   is generated.
//! - [`frame_type`]: `SetFrameGenFrameType`, just before each of our
//!   Presents, on whichever thread makes it.
//! - With XeSS frame generation, whose Presents are not ours to mark, it is
//!   off.
//! - Outside a game (menus over it, loading screens) no tick runs while the
//!   title keeps presenting; and the option can be turned off there. Either
//!   way the title's presenting thread gives the driver "off" itself
//!   ([`end_of_frame`]), and the next tick turns it on again.
//! - Whether a batch of pictures is marked is settled when it is queued
//!   ([`marking`]), so a generated picture and its real one are marked alike.
//!
//! The SDK puts the two markers on the render and presentation threads while
//! `Update` runs on the input thread, so they take no lock: one that did would
//! hold a Present for as long as the driver's wait lasts.
//!
//! The interface is made at the first tick that asks for it, and only an
//! `S_OK` there counts. Otherwise the option does nothing, said once in the
//! log. With the option off nothing is looked for, loaded or called.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError, TryLockError};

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
/// The title's presents since its last game tick, counted while the driver has
/// it on.
static SINCE_TICK: AtomicU32 = AtomicU32::new(0);
/// More presents than this without a tick: no game is being played. A tick
/// runs for each frame of a game, a few presents behind at most.
const IDLE_PRESENTS: u32 = 8;

fn asked_by_env(raw: Option<&str>) -> bool {
    raw.map(str::trim).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true"))
}

/// Asks for Anti-Lag 2 or for it off, from any thread; the driver hears it at
/// the next game tick.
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

/// Asked for, and able to mark what is presented: XeSS frame generation
/// presents its frames itself.
fn asked_now() -> bool {
    wanted() && !crate::xefg::on()
}

/// Whether what is about to be presented is to be marked.
pub(crate) fn marking() -> bool {
    GIVEN.load(Relaxed) == MODE_ON
}

fn mark(flags: u32) {
    let Some(api) = API.get().and_then(|made| made.as_ref().ok()) else { return };
    let hr = api.mark(flags);
    if hr != S_OK {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(?hr, flags, "Anti-Lag 2: the driver refused a frame marker (said once)"));
    }
}

/// The title's frame is submitted and about to be presented: turns Anti-Lag 2
/// off if that is due, else the SDK's `MarkEndOfFrameRendering`.
pub(crate) fn end_of_frame() {
    settle();
    if marking() {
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

/// Whether "off" is due at a present, without waiting for a tick: the option
/// was turned off, or the ticks stopped.
fn off_due(asked: bool, since_tick: u32) -> bool {
    !asked || since_tick > IDLE_PRESENTS
}

/// Gives the driver "off" from the presenting thread when [`off_due`]. Never
/// waits: a held lock is a tick in its update, and the next present looks
/// again.
fn settle() {
    if !marking() {
        return;
    }
    let since = SINCE_TICK.fetch_add(1, Relaxed).saturating_add(1);
    if !off_due(asked_now(), since) {
        return;
    }
    let Some(api) = API.get().and_then(|made| made.as_ref().ok()) else { return };
    let _one = match GIVING.try_lock() {
        Ok(one) => one,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    // Looked at again under the lock: a tick may have run meanwhile.
    if off_due(asked_now(), SINCE_TICK.load(Relaxed)) {
        let hr = update_tick(false, &GIVEN, &REFUSED, |data| api.update(data));
        say_refused(hr, false);
    }
}

fn say_refused(hr: HRESULT, wanted: bool) {
    if hr != S_OK {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| tracing::warn!(?hr, wanted, "Anti-Lag 2: the driver refused an update (said once)"));
    }
}

/// One game tick's start, on the title's update thread, before the tick reads
/// the pad.
///
/// With the option off, and the driver not on, a tick costs two atomic loads.
pub(crate) fn tick_start() {
    let wanted = asked_now();
    if !wanted && GIVEN.load(Relaxed) != MODE_ON {
        return;
    }
    SINCE_TICK.store(0, Relaxed);
    if wanted && REFUSED.load(Relaxed) {
        return;
    }
    let Some(api) = api() else { return };
    let _one = GIVING.lock().unwrap_or_else(PoisonError::into_inner);
    let hr = update_tick(wanted, &GIVEN, &REFUSED, |data| api.update(data));
    say_refused(hr, wanted);
}

/// The SDK's `Update`: the mode when it changed, then the null call that waits.
fn update_tick(
    wanted: bool,
    given: &AtomicU32,
    refused: &AtomicBool,
    mut update: impl FnMut(Option<&mut ApiDataV1>) -> HRESULT,
) -> HRESULT {
    let previous = given.load(Relaxed);
    if !wanted && previous != MODE_ON {
        return S_OK;
    }
    let mode = if wanted { MODE_ON } else { MODE_OFF };
    if previous != mode {
        let hr = update(Some(&mut ApiDataV1::mode(mode)));
        if hr != S_OK {
            // A refused "off" is retried at the next tick: the driver is still on.
            if wanted {
                refused.store(true, Relaxed);
            }
            return hr;
        }
        tracing::info!("Anti-Lag 2 {}", if wanted { "on" } else { "off" });
        given.store(mode, Relaxed);
    }
    if !wanted {
        return S_OK;
    }
    // `Update` accepts either answer to the waiting call.
    let hr = update(None);
    if hr == S_OK || hr == S_FALSE { S_OK } else { hr }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::E_FAIL;

    fn tick(wanted: bool, given: &AtomicU32, refused: &AtomicBool, answer: HRESULT) -> (HRESULT, Vec<Option<u32>>) {
        let mut calls = Vec::new();
        let hr = update_tick(wanted, given, refused, |data| {
            calls.push(data.map(|d| d.mode));
            answer
        });
        (hr, calls)
    }

    #[test]
    fn the_mode_is_given_once_and_every_tick_on_waits() {
        let (given, refused) = (AtomicU32::new(NONE), AtomicBool::new(false));
        assert_eq!(tick(false, &given, &refused, S_OK).1, []);
        assert_eq!(tick(true, &given, &refused, S_OK).1, [Some(MODE_ON), None]);
        assert_eq!(tick(true, &given, &refused, S_OK).1, [None]);
        assert_eq!(tick(false, &given, &refused, S_OK).1, [Some(MODE_OFF)]);
        assert_eq!(tick(false, &given, &refused, S_OK).1, []);
        assert_eq!(given.load(Relaxed), MODE_OFF);
    }

    #[test]
    fn only_s_ok_turns_it_on_and_a_refusal_is_not_asked_again() {
        for answer in [S_FALSE, E_FAIL] {
            let (given, refused) = (AtomicU32::new(NONE), AtomicBool::new(false));
            assert_eq!(tick(true, &given, &refused, answer), (answer, vec![Some(MODE_ON)]));
            assert_eq!(given.load(Relaxed), NONE);
            assert!(refused.load(Relaxed));
        }
    }

    #[test]
    fn a_refused_off_is_retried_and_the_wait_accepts_s_false() {
        let (given, refused) = (AtomicU32::new(MODE_ON), AtomicBool::new(false));
        assert_eq!(tick(true, &given, &refused, S_FALSE), (S_OK, vec![None]));
        assert_eq!(tick(false, &given, &refused, E_FAIL), (E_FAIL, vec![Some(MODE_OFF)]));
        assert_eq!(given.load(Relaxed), MODE_ON);
        assert!(!refused.load(Relaxed));
        assert_eq!(tick(false, &given, &refused, S_OK).1, [Some(MODE_OFF)]);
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
    fn off_is_due_when_turned_off_or_when_the_ticks_stop() {
        assert!(!off_due(true, 0));
        assert!(!off_due(true, IDLE_PRESENTS));
        assert!(off_due(true, IDLE_PRESENTS + 1));
        assert!(off_due(false, 0));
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
