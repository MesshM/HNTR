use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::{self, Relaxed}};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

pub use super::hosted_shim::{create_context, destroy_context, dispatch, query};
use crate::object::This;

/// This run started with an upscaler in place of the title's own, which
/// `LARP_UPSCALER=off` (or `0`, its number) keeps until one is picked live.
pub fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| wanted_for(std::env::var("LARP_UPSCALER").ok().as_deref()))
}

/// [`wanted`] for the variable's value: every value but `off` or `0`, the
/// settings' off by its text or its number (`larp_hle::settings`).
pub(crate) fn wanted_for(value: Option<&str>) -> bool {
    value.is_none_or(|v| {
        let v = v.trim();
        !(v.eq_ignore_ascii_case("off") || v == "0")
    })
}

#[cfg(test)]
mod wanted_tests {
    use super::wanted_for;

    #[test]
    fn a_run_started_with_the_upscaler_off_answers_nothing_until_one_is_picked() {
        use super::{ASKED_UPSCALER, FSR, OWN, Relaxed, answers, ask_upscaler, external_active, live};
        crate::cardmem::isolated_gpu_test_env(
            concat!(module_path!(), "::a_run_started_with_the_upscaler_off_answers_nothing_until_one_is_picked"),
            None,
            &[("LARP_UPSCALER", Some("off")), ("LARP_UPSCALER_SETTLE_MS", Some("0"))],
            || {
                let request = Box::leak(Box::new(0u8));
                super::reset_hooked(std::ptr::from_mut(request) as usize);
                super::render_thread_hooked();
                super::fsr_ready_for_test();
                super::keep_own_until_asked();
                super::resetting();
                assert!(live(), "the hooks take a live pick");
                assert!(!answers() && !external_active(), "the title's own upscaler runs");
                super::render_frame_begins(1);
                assert_eq!(*request, 0, "nothing asks for a frame reset");

                ask_upscaler(Some(FSR));
                super::keep_own_until_asked();
                assert_eq!(ASKED_UPSCALER.load(Relaxed), FSR);
                super::render_frame_begins(2);
                assert_eq!(*request, 1, "the pick asks for the title's frame reset");
                assert!(!answers(), "and waits for it");
                super::resetting();
                assert!(answers() && external_active());
                assert_eq!(super::upscaler(), FSR);

                ask_upscaler(Some(OWN));
                super::resetting();
                assert!(!answers());
            },
        );
    }

    #[test]
    fn upscaler_off_by_text_or_number_starts_on_the_title_s_own() {
        assert!(wanted_for(None));
        for off in ["off", " OFF ", "0", " 0 "] {
            assert!(!wanted_for(Some(off)), "{off:?}");
        }
        for on in ["dlss", "fsr", "dittosr", "1", "2", "3", ""] {
            assert!(wanted_for(Some(on)), "{on:?}");
        }
    }
}

/// Keeps the title's own upscaler for a run started with `LARP_UPSCALER=off`
/// until the settings ask for another.
pub fn keep_own_until_asked() {
    if !wanted() {
        let _ = ASKED_UPSCALER.compare_exchange(DEFAULT, OWN, Relaxed, Relaxed);
    }
}

/// The upscalers: the title's own (TAA2), FSR, DittoSR and Intel XeSS.
pub const OWN: u32 = 0;
pub const FSR: u32 = 2;
pub const DITTO: u32 = 3;
pub const XESS: u32 = 4;
/// Asked for: the default ([`ask_upscaler`]).
pub(crate) const DEFAULT: u32 = u32::MAX;

/// What is asked for: the upscaler and the render scale (`f32` bits).
pub(crate) static ASKED_UPSCALER: AtomicU32 = AtomicU32::new(DEFAULT);
pub(crate) static ASKED_SCALE: AtomicU32 = AtomicU32::new(0x3F00_0000);

/// What the title is answered with: the scale's bits, the upscaler above
/// them ([`UPSCALER_SHIFT`]); nothing until the title first asks.
pub(crate) static TAKEN: AtomicU64 = AtomicU64::new(NOT_TAKEN);
pub(crate) const NOT_TAKEN: u64 = u64::MAX;
pub(crate) const UPSCALER_SHIFT: u32 = 32;

/// Effective render scale for sampler bias while the lighting cap is active.
pub(crate) const SCALE_NOT_TAKEN: u32 = u32::MAX;
pub(crate) static EFFECTIVE_SCALE: AtomicU32 = AtomicU32::new(SCALE_NOT_TAKEN);

/// One-shot boot frame-reset sync when the title's initial mode or context dimensions
/// were established before the configured upscaler/scale (e.g. DLAA 1.0x or Off) took effect.
pub(crate) static BOOT_RESET_PENDING: AtomicBool = AtomicBool::new(false);
pub(crate) static BOOT_MISMATCH_SYNCED: AtomicU64 = AtomicU64::new(NOT_TAKEN);

pub(crate) fn note_boot_mismatch(asked: u64) {
    if BOOT_MISMATCH_SYNCED.swap(asked, Relaxed) != asked {
        BOOT_RESET_PENDING.store(true, Relaxed);
    }
}

pub(crate) fn expected_render_for_asked(asked: u64, output: [u32; 2]) -> Option<[u32; 2]> {
    if upscaler_of(asked) == OWN || output[0] == 0 || output[1] == 0 {
        return None;
    }
    let scale = f64::from(f32::from_bits(asked as u32));
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let (w, h) = scaled_size(
        output[0] as i32,
        output[1] as i32,
        lit_scale(output[0] as i32, output[1] as i32, scale),
    );
    Some([w as u32, h as u32])
}

/// Why FSR, DittoSR and XeSS, by their number less one, cannot answer in this run.
pub(crate) static MISSING: [OnceLock<String>; 4] = [const { OnceLock::new() }; 4];

/// The title's request for its frame reset (`g_frame_reset_request`, a
/// byte), as an address; 0 where the reset is not hooked, and what is asked
/// later than the start is then for the next start.
pub(crate) static RESET_REQUEST: AtomicUsize = AtomicUsize::new(0);

/// The title's render thread tells its frames' begins
/// ([`render_frame_begins`]); without them the request is not raised.
pub(crate) static RENDER_THREAD: AtomicBool = AtomicBool::new(false);

/// Monotonic generation counters for forced upscaler temporal-history resets ([`request_reset`]).
/// When `LARP_HOT_SWAP_FILE` is unset, `RESET_REQ_GEN` stays 0 (single relaxed load on dispatch, zero RMW).
pub(crate) static RESET_REQ_GEN: AtomicU64 = AtomicU64::new(0);
pub(crate) static RESET_DONE_GEN: AtomicU64 = AtomicU64::new(0);

/// Why no upscaler of the layer's answers in this run.
pub(crate) static NOT_USED: OnceLock<String> = OnceLock::new();

/// Both sides of the title's render size are multiples of this: it makes
/// targets of a half, a quarter and a sixteenth of the size rounding down
/// and counts the 16-pixel tiles they hold rounding up.
pub(crate) const GRID: i32 = 16;

/// The most tiles of [`GRID`] pixels a side of the render size has. The
/// title's tiled lighting lists a tile as `y << 8 | x`, with nothing of `x`
/// masked (`shaders/replace/b8f3f7979d6bbc50.compute.hlsl`, its stores at
/// 0x1060): tile 256 of a row is listed as tile 0 of another, so past pixel
/// 4096 no tile is lit.
pub(crate) const MAX_TILES: i32 = 256;

#[cfg(test)]
static FSR_READY_FOR_TEST: AtomicBool = AtomicBool::new(false);

/// FSR answers as ready from here on, without its runtime.
#[cfg(test)]
pub(crate) fn fsr_ready_for_test() {
    FSR_READY_FOR_TEST.store(true, Relaxed);
}

/// Whether `upscaler` can answer in this run.
pub(crate) fn ready(upscaler: u32) -> bool {
    match upscaler {
        #[cfg(test)]
        FSR if FSR_READY_FOR_TEST.load(Relaxed) => true,
        FSR => crate::fsr::ready(crate::ffx::Library::Amd),
        DITTO => crate::fsr::ready(crate::ffx::Library::Ditto),
        XESS => crate::xess::ready(),
        _ => true,
    }
}

pub(crate) fn name(upscaler: u32) -> &'static str {
    match upscaler {
        FSR => "FSR",
        DITTO => "DittoSR",
        XESS => "XeSS",
        _ => "the title's own",
    }
}

/// The upscaler of what is asked or taken.
pub(crate) fn upscaler_of(taken: u64) -> u32 {
    (taken >> UPSCALER_SHIFT) as u32
}

pub(crate) fn resolve_upscaler(asked: u32, ready: impl Fn(u32) -> bool) -> u32 {
    match asked {
        OWN => OWN,
        DEFAULT => [FSR, XESS, DITTO].into_iter().find(|&u| ready(u)).unwrap_or(OWN),
        u if ready(u) => u,
        _ => [FSR, XESS, DITTO].into_iter().find(|&u| ready(u)).unwrap_or(OWN),
    }
}

fn frame_generation_asked() -> bool {
    if crate::xefg::presents() {
        crate::xefg::requested_generated() > 0
    } else {
        crate::framegen::asked_count() > 0
    }
}

pub(crate) fn own_yields_to_frame_generation() -> bool {
    ASKED_UPSCALER.load(Relaxed) == OWN && frame_generation_asked()
}

pub(crate) fn resolve_choice(
    asked: u32,
    frame_generation: bool,
    ready: impl Fn(u32) -> bool,
    scale_bits: impl Fn(u32) -> u32,
) -> (u32, u32) {
    if asked == OWN && frame_generation {
        let native_aa = resolve_upscaler(DEFAULT, ready);
        let scale = if native_aa == OWN { scale_bits(OWN) } else { 1.0_f32.to_bits() };
        return (native_aa, scale);
    }
    let resolved = resolve_upscaler(asked, ready);
    (resolved, scale_bits(resolved))
}

fn asked_choice() -> (u32, u32) {
    let asked = ASKED_UPSCALER.load(Relaxed);
    let (resolved, scale) = resolve_choice(asked, asked == OWN && frame_generation_asked(), ready, |_| ASKED_SCALE.load(Relaxed));
    if !matches!(asked, DEFAULT | OWN) && resolved != asked && resolved != OWN {
        static SAID_FALLBACK: AtomicU32 = AtomicU32::new(u32::MAX);
        let key = (asked << 8) | resolved;
        if SAID_FALLBACK.swap(key, Relaxed) != key {
            tracing::warn!(
                requested = name(asked),
                fallback = name(resolved),
                "upscaler: requested backend is not ready; falling back to keep upscaling and frame generation inputs active"
            );
        }
    }
    (resolved, scale)
}

pub(crate) fn asked_upscaler() -> u32 {
    asked_choice().0
}

/// The upscaler this run uses for what is asked now, after falling back from one that cannot answer.
pub fn effective_upscaler() -> u32 {
    asked_upscaler()
}

/// The selected backend before runtime availability is taken into account.
pub fn requested_upscaler() -> u32 {
    ASKED_UPSCALER.load(Relaxed)
}

/// The active upscaler for the HUD and diagnostics. A pending frame reset
/// leaves the active label in place until the new backend takes effect.
pub fn active_upscaler_label() -> &'static str {
    let active = upscaler();
    upscaler_label(active, requested_upscaler(), effective_upscaler())
}

fn upscaler_label(active: u32, requested: u32, resolved: u32) -> &'static str {
    let fallback = !matches!(requested, DEFAULT | OWN) && active == resolved && active != requested;
    match (active, fallback) {
        (FSR, false) => "FSR",
        (FSR, true) => "FSR (fallback)",
        (DITTO, false) => "DittoSR",
        (DITTO, true) => "DittoSR (fallback)",
        (XESS, false) => "XeSS",
        (XESS, true) => "XeSS (fallback)",
        (_, false) => "Native",
        (_, true) => "Native (fallback)",
    }
}

pub(crate) fn asked_for() -> u64 {
    let (upscaler, scale) = asked_choice();
    u64::from(scale) | u64::from(upscaler) << UPSCALER_SHIFT
}

/// When the settings last changed what is asked ([`crate::host::now_us`],
/// never 0); 0: nothing to wait for.
static CHANGED_AT: AtomicU64 = AtomicU64::new(0);

/// How long a change waits for another before it asks for the title's frame
/// reset, in microseconds (`LARP_UPSCALER_SETTLE_MS`, 1000; `0` asks at
/// once). Each reset makes the upscaler, Ray Regeneration's denoiser and
/// frame generation again: going through three qualities to the fourth made
/// them three times for nothing.
fn settle_us() -> u64 {
    static SETTLE: OnceLock<u64> = OnceLock::new();
    *SETTLE.get_or_init(|| parse_settle(std::env::var("LARP_UPSCALER_SETTLE_MS").ok().as_deref()))
}

fn parse_settle(raw: Option<&str>) -> u64 {
    raw.and_then(|ms| ms.trim().parse::<u64>().ok()).filter(|ms| *ms <= 10_000).unwrap_or(1_000) * 1_000
}

/// Whether a change made at `changed` has had no other for `settle`.
fn settled(changed: u64, now: u64, settle: u64) -> bool {
    changed == 0 || now.saturating_sub(changed) >= settle
}

fn note_change(changed: bool) {
    if changed {
        CHANGED_AT.store(crate::host::now_us().max(1), Relaxed);
    }
}

/// What is asked now is not waited for ([`settle_us`]).
pub(crate) fn take_at_once() {
    CHANGED_AT.store(0, Relaxed);
}

#[cfg(test)]
mod settle_tests {
    use super::{parse_settle, settled};

    #[test]
    fn changes_in_a_row_ask_for_one_reset_a_second_after_the_last() {
        const SETTLE: u64 = 1_000_000;
        // Four picks, 300 ms apart, and a render thread that looks every 25 ms.
        let picks = [1, 300_001, 600_001, 900_001];
        let resets: Vec<u64> = (0..120u64)
            .map(|frame| frame * 25_000)
            .filter(|&now| {
                let last = picks.iter().rev().find(|&&at| at <= now).copied().unwrap_or(1);
                settled(last, now, SETTLE)
            })
            .collect();
        assert_eq!(resets.first(), Some(&1_925_000));
        assert!(settled(0, 0, SETTLE), "the start waits for nothing");
        assert!(settled(5, 5, 0), "0 asks at once");
    }

    #[test]
    fn the_wait_is_a_second_unless_told_otherwise() {
        for raw in [None, Some(""), Some("soon"), Some("60000")] {
            assert_eq!(parse_settle(raw), 1_000_000, "{raw:?}");
        }
        assert_eq!(parse_settle(Some("0")), 0);
        assert_eq!(parse_settle(Some(" 250 ")), 250_000);
    }
}

/// Asks for an upscaler: [`OWN`], [`FSR`], [`DITTO`] or [`XESS`]; `None` (or any other
/// number) for the default. From any thread, taken at the title's frame
/// reset (module comment).
pub fn ask_upscaler(which: Option<u32>) {
    let which = which.filter(|w| matches!(*w, OWN | FSR | DITTO | XESS)).unwrap_or(DEFAULT);
    note_change(ASKED_UPSCALER.swap(which, Relaxed) != which);
}

static PT_RESET_PENDING: AtomicBool = AtomicBool::new(false);

pub fn request_pt_reset() {
    PT_RESET_PENDING.store(true, Ordering::Release);
}

/// `upscaler` cannot answer in this run: why, for
/// [`status`].
pub fn missing(upscaler: u32, why: &str) {
    if let Some(slot) = upscaler.checked_sub(1).and_then(|i| MISSING.get(i as usize)) {
        let _ = slot.set(why.to_owned());
    }
}

/// Asks for a render size of `scale` of the output size (to the title's
/// grid: [`render_size`]); from any thread, taken at the title's frame
/// reset.
pub fn ask_scale(scale: f64) {
    let bits = (scale as f32).to_bits();
    note_change(ASKED_SCALE.swap(bits, Relaxed) != bits);
}

/// The effective render scale, including the lighting cap.
#[cfg(test)]
pub(crate) fn render_scale() -> f32 {
    f32::from_bits(match EFFECTIVE_SCALE.load(Relaxed) {
        SCALE_NOT_TAKEN => asked_choice().1,
        bits => bits,
    })
}

/// Side-effect-free render dimensions corresponding to `(output_w, output_h)` at the current scale.
pub(crate) fn current_render_dims(output_w: u32, output_h: u32) -> (u32, u32) {
    if output_w == 0 || output_h == 0 {
        return (0, 0);
    }
    if !on() {
        return (output_w, output_h);
    }
    let scale = f64::from(current_render_scale());
    if !scale.is_finite() || scale <= 0.0 || scale >= 1.0 {
        return (output_w, output_h);
    }
    let (rw, rh) = scaled_size(output_w as i32, output_h as i32, scale);
    (rw.max(1) as u32, rh.max(1) as u32)
}

/// Public readback of the effective render scale (for hot-swap ACK & telemetry).
///
/// Returns the lighting-capped effective scale when active, otherwise the scale actually
/// taken at the title's last frame reset (`TAKEN`), falling back to the asked scale
/// before the title's first take.
pub fn current_render_scale() -> f32 {
    let eff = EFFECTIVE_SCALE.load(Relaxed);
    if eff != SCALE_NOT_TAKEN {
        return f32::from_bits(eff);
    }
    let taken = TAKEN.load(Ordering::Acquire);
    if taken != NOT_TAKEN {
        return f32::from_bits(taken as u32);
    }
    f32::from_bits(asked_choice().1)
}

#[cfg(test)]
pub(crate) fn set_taken_for_test(upscaler: Option<u32>, scale: Option<f32>) {
    match (upscaler, scale) {
        (Some(u), Some(s)) => {
            TAKEN.store(u64::from(s.to_bits()) | (u64::from(u) << UPSCALER_SHIFT), Ordering::Release);
        }
        _ => {
            TAKEN.store(NOT_TAKEN, Ordering::Release);
        }
    }
}

/// Requests a forced temporal-history reset on the next successful upscaler evaluation
/// (FSR / DittoSR / XeSS). Returns the requested reset generation.
pub fn request_reset() -> u64 {
    RESET_REQ_GEN.fetch_add(1, Ordering::AcqRel) + 1
}

/// Current requested reset generation (`0` when no hot-swap reset has been requested).
pub(crate) fn reset_req_gen() -> u64 {
    RESET_REQ_GEN.load(Ordering::Acquire)
}

/// Highest requested reset generation confirmed executed by a successful upscaler evaluation.
pub(crate) fn reset_done_gen() -> u64 {
    RESET_DONE_GEN.load(Ordering::Acquire)
}

/// Total upscaler evaluations executed with `Reset=1` so far.
pub fn reset_count() -> u64 {
    RESETS.load(Relaxed)
}

pub(crate) fn note_reset_done(req_gen: u64) {
    if req_gen != 0 {
        RESET_DONE_GEN.fetch_max(req_gen, Ordering::Release);
    }
}

pub(crate) fn evaluated_count() -> u64 {
    EVALUATED.load(Relaxed)
}

pub(crate) fn has_pending_reset() -> bool {
    let taken = TAKEN.load(Ordering::Acquire);
    taken != NOT_TAKEN && taken != asked_for()
}

/// Public readback of the active upscaler mode ([`OWN`], [`FSR`], [`DITTO`], [`XESS`]).
pub fn upscaler_mode() -> u32 {
    upscaler()
}

/// Canonical snake_case upscaler mode name used by hot-swap ACK & diagnostics.
pub fn upscaler_mode_name(upscaler: u32) -> &'static str {
    match upscaler {
        OWN => "native",
        FSR => "fsr",
        DITTO => "ditto",
        XESS => "xess",
        _ => "unknown",
    }
}

/// Whether an external upscaler (FSR, DittoSR, XeSS) is active instead of the title's own.
pub fn external_active() -> bool {
    NOT_USED.get().is_none() && upscaler_of(asked_for()) != OWN
}

/// The title's frame reset is hooked ([`resetting`] is called from it) and
/// its request is the byte at `request`.
pub fn reset_hooked(request: usize) {
    RESET_REQUEST.store(request, Relaxed);
}

/// The begin of the render thread's frames is hooked
/// ([`render_frame_begins`] is called from it).
pub fn render_thread_hooked() {
    RENDER_THREAD.store(true, Relaxed);
}

/// No upscaler of the layer's can answer in this run: why, for [`status`].
pub fn not_used(why: &str) {
    let _ = NOT_USED.set(why.to_owned());
}

/// What is asked for is taken while the title runs.
pub fn live() -> bool {
    NOT_USED.get().is_none() && RESET_REQUEST.load(Relaxed) != 0 && RENDER_THREAD.load(Relaxed)
}

/// For the settings menu: how the upscaler stands against what was asked
/// for: which answers (and FSR's version), why one asked is not there, or
/// when what is asked is taken; empty with nothing to say.
pub fn status() -> String {
    if let Some(why) = NOT_USED.get() {
        return larp_core::i18n::format("status.not_there", &[why]);
    }
    let mut said = Vec::new();
    let asked = ASKED_UPSCALER.load(Relaxed);
    if matches!(asked, FSR | DITTO | XESS) && !ready(asked) {
        let why = MISSING[asked as usize - 1]
            .get()
            .map(String::as_str)
            .unwrap_or_else(|| larp_core::i18n::text("status.not_readied"));
        said.push(larp_core::i18n::format("status.upscaler_missing", &[&name(asked), &why]));
    }
    match TAKEN.load(Relaxed) {
        taken if taken != NOT_TAKEN && taken != asked_for() => {
            let key = if live() { "status.waits_frame_reset" } else { "status.taken_next_start" };
            said.push(larp_core::i18n::text(key).to_owned());
        }
        taken => match upscaler_of(if taken == NOT_TAKEN { asked_for() } else { taken }) {
            DITTO => said.push(match crate::fsr::version(crate::ffx::Library::Ditto) {
                Some(v) => larp_core::i18n::format("status.ditto_version_answers", &[&v]),
                None => larp_core::i18n::text("status.ditto_answers").to_owned(),
            }),
            FSR => said.push(match crate::fsr::version(crate::ffx::Library::Amd) {
                Some(v) => larp_core::i18n::format("status.fsr_version_answers", &[&v]),
                None => larp_core::i18n::text("status.fsr_answers").to_owned(),
            }),
            XESS => said.push(crate::xess::version().map_or("XeSS answers.".to_owned(), |v| format!("XeSS {v} answers."))),
            _ => {}
        },
    }
    said.join(" ")
}

/// What the title is answered with: at its first question what is asked,
/// from then on what its last frame reset took ([`resetting`]).
pub(crate) fn taken() -> u64 {
    let asked = asked_for();
    match TAKEN.compare_exchange(NOT_TAKEN, asked, Relaxed, Relaxed) {
        Ok(_) => asked,
        Err(taken) => taken,
    }
}

/// The title's render thread begins a frame: while what is asked is not
/// what the title was answered with, its request for the frame reset is
/// raised, here and on this thread so that the frame's end finds it at its
/// first test (module comment), and at every frame until the reset has
/// taken it. Changes in a row are waited out first ([`settle_us`]).
pub fn render_frame_begins(token: u64) {
    crate::rr_sun::frame_posted(token);
    let request = RESET_REQUEST.load(Relaxed);
    let taken = TAKEN.load(Relaxed);
    let boot_pending = BOOT_RESET_PENDING.load(Relaxed);
    let pt_pending = PT_RESET_PENDING.load(Ordering::Acquire);
    let changed = || {
        taken != NOT_TAKEN
            && taken != asked_for()
            && settled(CHANGED_AT.load(Relaxed), crate::host::now_us(), settle_us())
    };
    if request != 0 && (boot_pending || pt_pending || changed()) {
        // SAFETY: the title's global in its mapped image, a byte its own
        // code sets to 1 (`frame_reset_request`) and reads on its update
        // and render threads.
        unsafe { (request as *mut u8).write_volatile(1) };
    }
}

/// The upscaler that answers as the title was last told, or as asked
/// before it was told anything (for the settings menu): [`OWN`], [`FSR`],
/// [`DITTO`] or [`XESS`].
pub(crate) fn upscaler() -> u32 {
    upscaler_of(match TAKEN.load(Relaxed) {
        NOT_TAKEN => asked_for(),
        taken => taken,
    })
}

/// An upscaler of the layer's answers as the title was last told, or as asked before it
/// was told anything (for the settings menu).
pub(crate) fn on() -> bool {
    upscaler() != OWN
}

/// The title's frame reset is about to set its output and render size, the
/// first thing it makes again: what is asked is taken from here on.
pub fn resetting() {
    crate::slotfree::frame_reset();
    crate::rt::staging_replaced_by_frame_reset();
    crate::rrhit::clear_camera();
    BOOT_RESET_PENDING.store(false, Relaxed);
    let asked = asked_for();
    let next_upscaler = upscaler_of(asked);
    let prev_taken = TAKEN.load(Relaxed);
    if prev_taken != asked && crate::hot_swap::enabled() {
        RESET_REQ_GEN.fetch_add(1, Ordering::AcqRel);
    }
    let pt_pending = PT_RESET_PENDING.swap(false, Ordering::AcqRel);
    crate::pt::on_frame_reset(false);
    if pt_pending {
        RESET_REQ_GEN.fetch_add(1, Ordering::AcqRel);
    }
    let was = TAKEN.swap(asked, Ordering::Release);
    if was != asked {
        tracing::info!(
            upscaler = name(next_upscaler),
            scale = f32::from_bits(asked as u32),
            "upscaler: the settings' choice taken at the title's frame reset"
        );
    }
}

/// An upscaler of the layer's answers in place of the title's own upscaler (for the
/// detour of its pick): the layer answers the title's FidelityFX path.
/// Does not prematurely latch [`TAKEN`] during early pre-world mode queries.
pub fn answers() -> bool {
    NOT_USED.get().is_none() && upscaler() != OWN
}

/// The render size on the path the layer's upscaler answers for an output of `width` x
/// `height`: the scale taken of it ([`scaled_size`]).
pub fn render_size(width: i32, height: i32) -> (i32, i32) {
    let choice = taken();
    let asked = f64::from(f32::from_bits(choice as u32));
    let scale = lit_scale(width, height, asked);
    let size = scaled_size(width, height, scale);
    let next_effective = if scale < asked { (scale as f32).to_bits() } else { SCALE_NOT_TAKEN };
    EFFECTIVE_SCALE.store(next_effective, Relaxed);
    if scale < asked {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::info!(
                asked,
                scale,
                output = format_args!("{width}x{height}"),
                render = format_args!("{}x{}", size.0, size.1),
                "upscaler: the render size is held to 4096 pixels a side, the most the title's tiled lighting reaches \
                 (said once)"
            );
        }
    }
    size
}

/// `scale`, or the largest one that keeps both sides of the render size
/// within [`MAX_TILES`]: one scale for the two, so the picture keeps its
/// shape.
pub(crate) fn lit_scale(width: i32, height: i32, scale: f64) -> f64 {
    let longest = f64::from(width.max(height).max(1));
    scale.min(f64::from(MAX_TILES * GRID) / longest)
}

/// Each side `scale` of the output's, to the nearest line of the title's
/// grid ([`GRID`]) that is not past the output's. Native 1.0x DLAA preserves
/// exact output dimensions (e.g. `1920x1080` instead of truncating to `1920x1072`, Vodka `b419376`).
pub(crate) fn scaled_size(width: i32, height: i32, scale: f64) -> (i32, i32) {
    let unit = if scale == 1.0 { 1 } else { GRID };
    let side = |output: i32| {
        let lines = (f64::from(output) * scale / f64::from(unit) + 0.5).floor() as i32;
        lines.min(output / unit).max(1) * unit
    };
    (side(width), side(height))
}

/// The title's mode pick went through the detour: `picked` is what the
/// title's function gave, `answered` what the title is told.
pub fn mode_picked(picked: u32, answered: u32) {
    const TAA2_MODE: u32 = 6;
    const FIDELITYFX_MODE: u32 = 7;
    if answered != FIDELITYFX_MODE {
        EFFECTIVE_SCALE.store(SCALE_NOT_TAKEN, Relaxed);
    }
    if RESET_REQUEST.load(Relaxed) != 0 {
        let wants_ext = answers();
        if (wants_ext && picked == TAA2_MODE && answered != FIDELITYFX_MODE)
            || (!wants_ext && answered == FIDELITYFX_MODE)
        {
            note_boot_mismatch(asked_for());
        }
    }
    static SAID: AtomicBool = AtomicBool::new(false);
    if picked != answered && !SAID.swap(true, Relaxed) {
        tracing::debug!(picked, answered, "upscaler: the title's mode pick answered with FidelityFX in place of its own, run by the chosen upscaler");
    }
    FORCED.fetch_add(u64::from(picked != answered), Relaxed);
}

pub(crate) static FORCED: AtomicU64 = AtomicU64::new(0);
/// Since the last report: evaluations, failed evaluations or creations,
/// resets asked, dispatches with nothing recorded (no host list or
/// resource), dispatches without an exposure texture, queries by type
/// (phase count, jitter, memory, other), and descriptions not known.
pub(crate) static EVALUATED: AtomicU64 = AtomicU64::new(0);
pub(crate) static FAILED: AtomicU64 = AtomicU64::new(0);
pub(crate) static RESETS: AtomicU64 = AtomicU64::new(0);
pub(crate) static SKIPPED: AtomicU64 = AtomicU64::new(0);
pub(crate) static NO_EXPOSURE: AtomicU64 = AtomicU64::new(0);
pub(crate) static QUERIES: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// The last dispatch's render and output size.
pub(crate) static SIZES: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
/// The render and output size of the last dispatch while an upscaler of the
/// layer's answers.
pub(crate) fn shown_sizes() -> Option<([u32; 2], [u32; 2])> {
    if upscaler() == OWN {
        return None;
    }
    let [w, h, ow, oh] = SIZES.each_ref().map(|side| side.load(Relaxed));
    ([w, h, ow, oh].iter().all(|&side| side > 0)).then_some(([w, h], [ow, oh]))
}

/// The jitter passed since the last report: x and y, least and most.
#[cfg(feature = "diagnostics")]
pub(crate) static JITTER: Mutex<Option<[f32; 4]>> = Mutex::new(None);
/// Diagnostics: the pre-exposure passed since the last report, least and
/// most, and how many were not finite.
#[cfg(feature = "diagnostics")]
pub(crate) static PRE_EXPOSURE: Mutex<Option<([f32; 2], u64)>> = Mutex::new(None);

pub(crate) static LIVE_CONTEXTS: Mutex<Vec<(usize, [u32; 2], [u32; 2])>> = Mutex::new(Vec::new());
pub(crate) static LIVE_MAX_RENDER_DIMS: AtomicU64 = AtomicU64::new(0);
pub(crate) static LIVE_MAX_OUTPUT_DIMS: AtomicU64 = AtomicU64::new(0);
pub(crate) static LAST_DISPATCH_RENDER_DIMS: AtomicU64 = AtomicU64::new(0);
pub(crate) static LAST_DISPATCH_OUTPUT_DIMS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn pack_dims(dims: [u32; 2]) -> u64 {
    (u64::from(dims[0]) << 32) | u64::from(dims[1])
}

pub(crate) fn unpack_dims(packed: u64) -> [u32; 2] {
    [(packed >> 32) as u32, packed as u32]
}

pub(crate) fn sync_live_max_sizes(contexts: &[(usize, [u32; 2], [u32; 2])]) {
    let mut mr = [0u32; 2];
    let mut mo = [0u32; 2];
    for &(_, r, o) in contexts {
        mr[0] = mr[0].max(r[0]);
        mr[1] = mr[1].max(r[1]);
        mo[0] = mo[0].max(o[0]);
        mo[1] = mo[1].max(o[1]);
    }
    LIVE_MAX_RENDER_DIMS.store(pack_dims(mr), std::sync::atomic::Ordering::Release);
    LIVE_MAX_OUTPUT_DIMS.store(pack_dims(mo), std::sync::atomic::Ordering::Release);
    if contexts.is_empty() {
        LAST_DISPATCH_OUTPUT_DIMS.store(0, std::sync::atomic::Ordering::Release);
        LAST_DISPATCH_RENDER_DIMS.store(0, std::sync::atomic::Ordering::Release);
    }
}

pub(crate) fn record_dispatched_sizes(render: [u32; 2], upscale: [u32; 2]) {
    if render[0] == 0 || render[1] == 0 || upscale[0] == 0 || upscale[1] == 0 {
        return;
    }
    LAST_DISPATCH_OUTPUT_DIMS.store(pack_dims(upscale), std::sync::atomic::Ordering::Release);
    LAST_DISPATCH_RENDER_DIMS.store(pack_dims(render), std::sync::atomic::Ordering::Release);
}

pub(crate) fn register_live_context(ptr: usize, render: [u32; 2], output: [u32; 2]) {
    let mut contexts = LIVE_CONTEXTS.lock().unwrap_or_else(|e| e.into_inner());
    contexts.retain(|&(p, _, _)| p != ptr);
    contexts.push((ptr, render, output));
    sync_live_max_sizes(&contexts);
}

pub(crate) fn unregister_live_context(ptr: usize) {
    let mut contexts = LIVE_CONTEXTS.lock().unwrap_or_else(|e| e.into_inner());
    contexts.retain(|&(p, _, _)| p != ptr);
    sync_live_max_sizes(&contexts);
}

/// The jitter phases of an upscaler that names none itself, as FSR counts them.
pub(crate) fn jitter_phase_count(render: u32, display: u32) -> i32 {
    let ratio = display as f32 / render.max(1) as f32;
    ((8.0f32 * ratio * ratio) as i32).max(8)
}

/// Returns the actively dispatched `(render, upscale)` dimensions (clamped up
/// to live context maxima) only when a live upscaler context has dispatched.
pub(crate) fn live_sizes() -> Option<([u32; 2], [u32; 2])> {
    let lr = LIVE_MAX_RENDER_DIMS.load(std::sync::atomic::Ordering::Acquire);
    let lo = LIVE_MAX_OUTPUT_DIMS.load(std::sync::atomic::Ordering::Acquire);
    let dr = LAST_DISPATCH_RENDER_DIMS.load(std::sync::atomic::Ordering::Acquire);
    let do_ = LAST_DISPATCH_OUTPUT_DIMS.load(std::sync::atomic::Ordering::Acquire);
    if lr == 0 || lo == 0 || dr == 0 || do_ == 0 {
        return None;
    }
    let l_render = unpack_dims(lr);
    let d_render = unpack_dims(dr);
    let output = unpack_dims(do_);
    let render = [l_render[0].max(d_render[0]), l_render[1].max(d_render[1])];
    (render[0] > 0 && render[1] > 0 && output[0] > 0 && output[1] > 0).then_some((render, output))
}

/// FSR's Halton number (`ffx_fsr3upscaler.cpp` `halton`).
pub(crate) fn halton(index: i32, base: i32) -> f32 {
    let (mut f, mut result) = (1.0f32, 0.0f32);
    let mut current = index;
    while current > 0 {
        f /= base as f32;
        result += f * (current % base) as f32;
        current = (current as f32 / base as f32).floor() as i32;
    }
    result
}

/// As [`input`], the host copy itself (for [`crate::fsr`]).
pub(crate) fn input_resource<'a>(list: &crate::host::HostList, resource: This) -> Option<&'a ID3D12Resource> {
    resolved_input(list, resource, crate::resource::alias_of(resource))
}

pub(crate) fn resolved_input<'a>(
    list: &crate::host::HostList,
    resource: This,
    source: Option<This>,
) -> Option<&'a ID3D12Resource> {
    const NON_PIXEL_SHADER_RESOURCE: u32 = 0x40;
    if resource.is_null() {
        return None;
    }
    let aliased = source.is_some_and(|source| crate::texture::alias(list, resource, source));
    #[cfg(feature = "diagnostics")]
    if !aliased
        && let Some(t) = crate::resource::host_resource(resource)
        && crate::texture::title_written(t)
    {
        crate::texture::used(resource);
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = aliased;
    crate::list::uses(list, resource, NON_PIXEL_SHADER_RESOURCE);
    crate::resource::host_resource(resource)
}

/// As [`output`], the host copy itself (for [`crate::fsr`]).
pub(crate) fn output_resource<'a>(list: &crate::host::HostList, resource: This) -> Option<&'a ID3D12Resource> {
    const UNORDERED_ACCESS: u32 = 0x8;
    if resource.is_null() {
        return None;
    }
    crate::list::uses(list, resource, UNORDERED_ACCESS);
    crate::resource::host_resource(resource)
}

/// The report's line (diagnostics builds): what was counted since the last.
#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    if !crate::fsr::ready(crate::ffx::Library::Amd) && !crate::fsr::ready(crate::ffx::Library::Ditto) {
        return;
    }
    let per = |v: &AtomicU64| v.swap(0, Relaxed) as f64 / frames;
    let jitter = JITTER.lock().unwrap_or_else(|e| e.into_inner()).take();
    let jitter = jitter.map_or("none".to_owned(), |j| format!("x {:.3}..{:.3}, y {:.3}..{:.3}", j[0], j[1], j[2], j[3]));
    let s: Vec<u32> = SIZES.iter().map(|v| v.load(Relaxed)).collect();
    let pre = PRE_EXPOSURE.lock().unwrap_or_else(|e| e.into_inner()).take();
    let pre = pre.map_or("none".to_owned(), |(p, bad)| format!("{}..{}, {bad} not finite", p[0], p[1]));
    let fsr = crate::fsr::report(frames);
    let xess = crate::xess::report(frames);
    tracing::debug!(
        "  upscaler (LARP_UPSCALER) per frame: {:.2} evaluated, {:.2} failed, {:.2} resets, {:.2} dispatches \
         with nothing recorded (no host list or resource), {:.2} without an exposure texture; {fsr}; {xess}; queries {:.2} \
         phase counts, {:.2} jitters, {:.2} memory, {:.2} other; jitter passed {jitter}; pre-exposure passed {pre}; \
         last render {}x{}, output {}x{}; since the start {} mode picks answered \
         with FidelityFX",
        per(&EVALUATED),
        per(&FAILED),
        per(&RESETS),
        per(&SKIPPED),
        per(&NO_EXPOSURE),
        per(&QUERIES[0]),
        per(&QUERIES[1]),
        per(&QUERIES[2]),
        per(&QUERIES[3]),
        s[0],
        s[1],
        s[2],
        s[3],
        FORCED.load(Relaxed),
    );
}

pub(crate) fn matrices_of(view: &crate::framegen::View) -> [[[f32; 4]; 4]; 2] {
    [crate::framegen::single(&view.from_world), crate::framegen::single(&view.to_clip)]
}

pub(crate) const PAUSE_US: u64 = 1_000_000;

pub(crate) static PAUSES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn pause(last: &AtomicU64, now_us: u64) -> Option<u64> {
    let now_us = now_us.max(1);
    let before = last.swap(now_us, Relaxed);
    let gap = now_us.saturating_sub(before);
    (before != 0 && gap > PAUSE_US).then_some(gap)
}

pub(crate) fn answering() -> u32 {
    match upscaler_of(taken()) {
        OWN => [FSR, DITTO, XESS].into_iter().find(|&u| ready(u)).unwrap_or(FSR),
        chosen => chosen,
    }
}

pub fn render_hook_ready() -> bool {
    RENDER_THREAD.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_label_distinguishes_a_fallback_from_a_pending_selection() {
        use super::{DEFAULT, FSR, XESS, upscaler_label};

        assert_eq!(upscaler_label(FSR, XESS, FSR), "FSR (fallback)");
        assert_eq!(upscaler_label(FSR, XESS, XESS), "FSR");
        assert_eq!(upscaler_label(FSR, DEFAULT, FSR), "FSR");
    }

    #[test]
    fn a_dispatch_over_a_second_after_the_last_restarts_history_once() {
        let last = std::sync::atomic::AtomicU64::new(0);
        assert_eq!(super::pause(&last, 0), None);
        assert_eq!(super::pause(&last, 16_000), None);
        assert_eq!(super::pause(&last, 1_016_000), None);
        assert_eq!(super::pause(&last, 2_016_001), Some(1_000_001));
        assert_eq!(super::pause(&last, 2_032_001), None);
        let other = std::sync::atomic::AtomicU64::new(0);
        assert_eq!(super::pause(&other, 9_000_000), None);
        assert_eq!(super::pause(&other, 9_016_000), None);
        assert_eq!(super::pause(&last, 2_000_000), None);
    }

    fn rendered(width: i32, height: i32, scale: f64) -> (i32, i32) {
        scaled_size(width, height, lit_scale(width, height, scale))
    }

    #[test]
    fn native_render_sizes_cap_the_long_side_at_4096() {
        // Issue #6093 (PR #6127): tile columns beyond 255 overlapped the row bits.
        for (width, height, expected) in [
            (5120, 1440, (4096, 1152)),
            (5120, 2160, (4096, 1728)),
            (5120, 2880, (4096, 2304)),
            (1440, 5120, (1152, 4096)),
            (2160, 5120, (1728, 4096)),
            (5120, 5120, (4096, 4096)),
            (4096, 1440, (4096, 1440)),
            (4097, 1440, (4096, 1440)),
        ] {
            assert_eq!(rendered(width, height, 1.0), expected, "{width}x{height}");
        }
        assert_eq!(rendered(7680, 2160, 2.0 / 3.0), (4096, 1152));
    }

    #[test]
    fn render_scale_reports_the_lighting_cap_to_samplers() {
        use super::{
            ASKED_SCALE, EFFECTIVE_SCALE, NOT_TAKEN, Relaxed, SCALE_NOT_TAKEN, TAKEN, ask_scale, mode_picked,
            render_scale, render_size,
        };

        const CHILD: &str = "LARP_TEST_RENDER_SCALE_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap()])
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}");
            return;
        }

        ASKED_SCALE.store(1.0_f32.to_bits(), Relaxed);
        assert_eq!(render_scale(), 1.0);
        for (width, height) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)] {
            assert_eq!(render_size(width, height), rendered(width, height, 1.0));
            assert_eq!(EFFECTIVE_SCALE.load(Relaxed), SCALE_NOT_TAKEN);
        }
        assert_eq!((render_size(5120, 1440), render_scale()), ((4096, 1152), 0.8));
        assert_eq!(EFFECTIVE_SCALE.load(Relaxed), 0.8_f32.to_bits());
        assert_eq!((render_size(4096, 1440), render_scale()), ((4096, 1440), 1.0));
        assert_eq!(EFFECTIVE_SCALE.load(Relaxed), SCALE_NOT_TAKEN);

        let quality = 0.77_f32;
        ask_scale(f64::from(quality));
        TAKEN.store(u64::from(quality.to_bits()), Relaxed);
        assert_eq!(render_size(3840, 2160), rendered(3840, 2160, f64::from(quality)));
        assert_eq!(render_scale(), quality);
        assert_eq!(EFFECTIVE_SCALE.load(Relaxed), SCALE_NOT_TAKEN);
        ask_scale(1.0);
        assert_eq!(render_scale(), 1.0);
        TAKEN.store(NOT_TAKEN, Relaxed);

        assert_eq!((render_size(5120, 1440), render_scale()), ((4096, 1152), 0.8));
        mode_picked(7, 7);
        assert_eq!(render_scale(), 0.8);
        mode_picked(7, 6);
        assert_eq!(EFFECTIVE_SCALE.load(Relaxed), SCALE_NOT_TAKEN);
        assert_eq!(render_scale(), 1.0);
    }

    #[test]
    fn the_last_lighting_tile_round_trips_through_the_packed_index() {
        for (width, height) in [(5120, 1440), (5120, 2160), (7680, 2160), (7680, 4320), (2160, 5120), (2160, 7680)] {
            for scale in [1.0, 0.95, 0.81, 0.8, 0.77, 0.58, 1.0 / 3.0] {
                let (w, h) = rendered(width, height, scale);
                assert_eq!((w % GRID, h % GRID), (0, 0));
                let tile = [(w - 1) / GRID, (h - 1) / GRID];
                assert!(tile.iter().all(|&t| t < MAX_TILES), "{width}x{height} at {scale}: {w}x{h}");
                let listed = tile[1] << 8 | tile[0];
                assert_eq!([listed & 0xff, listed >> 8], tile);
            }
        }
    }

    #[test]
    fn render_sizes_within_the_lighting_limit_keep_the_original_grid_rounding() {
        for (width, height, native) in [
            (1920, 1080, (1920, 1080)),
            (2560, 1440, (2560, 1440)),
            (3440, 1440, (3440, 1440)),
            (3840, 2160, (3840, 2160)),
        ] {
            assert_eq!(rendered(width, height, 1.0), native);
            for scale in [1.0, 0.77, 2.0 / 3.0, 0.58, 0.5, 1.0 / 3.0] {
                assert_eq!(rendered(width, height, scale), scaled_size(width, height, scale));
            }
        }
        assert_eq!(rendered(5120, 1440, f64::from(0.77f32)), (3936, 1104));
        assert_eq!(rendered(5120, 1440, f64::from(2.0f32 / 3.0)), (3408, 960));
        assert_eq!(rendered(5120, 1440, f64::from(0.58f32)), (2976, 832));
        assert_eq!(rendered(5120, 1440, 0.5), (2560, 720));
    }

    #[test]
    fn dlaa_1080p_preserves_exact_1920x1080_without_1072_truncation() {
        use super::{GRID, lit_scale, scaled_size};
        assert_eq!(scaled_size(1920, 1080, lit_scale(1920, 1080, 1.0)), (1920, 1080));
        // Scaled modes remain aligned to the 16-pixel reflection/lighting grid.
        for scale in [0.77, 2.0 / 3.0, 0.58, 0.5, 1.0 / 3.0] {
            let (w, h) = scaled_size(1920, 1080, lit_scale(1920, 1080, scale));
            assert_eq!((w % GRID, h % GRID), (0, 0), "scale={scale} -> ({w},{h})");
        }
        // Oversized >4096 displays still cap via lit_scale (< 1.0) on GRID.
        assert_eq!(scaled_size(5120, 2880, lit_scale(5120, 2880, 1.0)), (4096, 2304));
        // Non-16-aligned and ultrawide Native 1.0x modes preserve full height without bottom cropping.
        for (w, h) in [(2560, 1080), (1664, 936), (2560, 1440), (3440, 1440), (3840, 1600), (3840, 2160)] {
            assert_eq!(scaled_size(w, h, lit_scale(w, h, 1.0)), (w, h), "native {w}x{h}");
        }
        assert_eq!(scaled_size(5120, 1440, lit_scale(5120, 1440, 1.0)), (4096, 1152));
        assert_eq!(scaled_size(5120, 2160, lit_scale(5120, 2160, 1.0)), (4096, 1728));
    }

    #[test]
    fn an_unready_or_unknown_upscaler_falls_back_to_a_ready_one_keeping_fg_inputs_alive() {
        use super::{DEFAULT, DITTO, FSR, OWN, XESS, resolve_upscaler};
        assert_eq!(resolve_upscaler(OWN, |u| u == FSR), OWN);
        assert_eq!(resolve_upscaler(XESS, |u| u == FSR), FSR);
        assert_eq!(resolve_upscaler(FSR, |u| u == XESS), XESS);
        assert_eq!(resolve_upscaler(FSR, |u| u == DITTO), DITTO);
        assert_eq!(resolve_upscaler(DEFAULT, |_| true), FSR);
        assert_eq!(resolve_upscaler(DEFAULT, |u| u == XESS), XESS);
        assert_eq!(resolve_upscaler(XESS, |u| matches!(u, FSR | XESS)), XESS);
        assert_eq!(resolve_upscaler(FSR, |_| false), OWN);
    }

    #[test]
    fn the_title_s_own_upscaler_yields_to_native_aa_only_while_frames_are_generated() {
        use super::{DITTO, FSR, OWN, XESS, resolve_choice};
        const HALF: u32 = 0.5_f32.to_bits();
        const FSR_QUALITY: u32 = 0.67_f32.to_bits();
        const NATIVE: u32 = 1.0_f32.to_bits();
        assert_eq!(resolve_choice(OWN, false, |_| true, |_| HALF), (OWN, HALF));
        assert_eq!(resolve_choice(OWN, true, |_| true, |_| HALF), (FSR, NATIVE));
        assert_eq!(resolve_choice(OWN, true, |u| u == FSR, |_| FSR_QUALITY), (FSR, NATIVE));
        assert_eq!(resolve_choice(OWN, true, |u| u == XESS, |_| HALF), (XESS, NATIVE));
        assert_eq!(resolve_choice(OWN, true, |u| u == DITTO, |_| HALF), (DITTO, NATIVE));
        assert_eq!(resolve_choice(OWN, true, |_| false, |_| HALF), (OWN, HALF));
        for upscaler in [FSR, DITTO, XESS] {
            assert_eq!(resolve_choice(upscaler, true, |_| true, |_| HALF), (upscaler, HALF));
        }
    }

    #[test]
    fn toggling_frame_generation_with_the_upscaler_off_resets_the_frame_into_dlaa_and_back() {
        use super::{
            ASKED_UPSCALER, FSR, OWN, Relaxed, answers, ask_scale, ask_upscaler, asked_for, current_render_scale,
            has_pending_reset, keep_own_until_asked, own_yields_to_frame_generation, render_frame_begins, render_size, resetting,
            upscaler, upscaler_of,
        };
        crate::cardmem::isolated_gpu_test_env(
            concat!(module_path!(), "::toggling_frame_generation_with_the_upscaler_off_resets_the_frame_into_dlaa_and_back"),
            None,
            &[("LARP_UPSCALER", Some("off")), ("LARP_FRAME_GENERATION", None), ("LARP_XESS_FG", None), ("LARP_UPSCALER_SETTLE_MS", Some("0"))],
            || {
                let request = Box::leak(Box::new(0u8));
                super::reset_hooked(std::ptr::from_mut(request) as usize);
                super::render_thread_hooked();
                super::fsr_ready_for_test();
                keep_own_until_asked();
                assert_eq!(ASKED_UPSCALER.load(Relaxed), OWN);
                ask_scale(0.5);
                resetting();
                let own = asked_for();
                assert_eq!(upscaler_of(own), OWN);
                assert!(!answers() && !own_yields_to_frame_generation());

                crate::framegen::ask(1);
                assert_eq!(asked_for(), u64::from(1.0_f32.to_bits()) | u64::from(FSR) << super::UPSCALER_SHIFT);
                assert!(!answers() && has_pending_reset());
                render_frame_begins(1);
                assert_eq!(std::mem::take(request), 1);
                resetting();
                assert!(answers() && !has_pending_reset());
                assert_eq!(upscaler(), FSR);
                assert_eq!(current_render_scale(), 1.0);
                assert_eq!(render_size(3840, 2160), (3840, 2160));
                assert_eq!(ASKED_UPSCALER.load(Relaxed), OWN);

                let native_aa = asked_for();
                ask_scale(0.67);
                crate::framegen::ask(3);
                assert_eq!(asked_for(), native_aa);
                render_frame_begins(2);
                assert_eq!(*request, 0);
                ask_scale(0.5);

                crate::framegen::ask(0);
                assert_eq!(asked_for(), own);
                render_frame_begins(3);
                assert_eq!(std::mem::take(request), 1);
                resetting();
                assert!(!answers() && !has_pending_reset());
                assert_eq!((upscaler(), ASKED_UPSCALER.load(Relaxed)), (OWN, OWN));
                ask_upscaler(Some(FSR));
                keep_own_until_asked();
                assert_eq!(ASKED_UPSCALER.load(Relaxed), FSR);
            },
        );
    }

}
