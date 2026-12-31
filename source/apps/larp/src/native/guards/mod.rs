//! Guards of the title's own code: places where the game ends, or writes past its memory, that the engine now gets
//! it past. Each knows one build, compares the bytes it changes (and those around it) first, does nothing but say so
//! when they differ, and has a switch of its own. What each does and what it says: `docs/hntr-estabilidad.md`.
//!
//! `water_glass` and `script_rate` are not about crashes but put in the same way; they are off unless asked for.

mod entity_components;
mod event_pool;
mod instance_list;
mod interior_bounds;
mod model_check;
mod page_transitions;
mod script_rate;
pub(crate) mod title_code;
mod vehicle_lod_distances;
mod water_glass;

/// Puts every guard in the image at `base`, whose original's hash is `blake3_hex`. Call once, before the title runs
/// and after the engine's own hooks: a place that one of those has changed is left alone.
///
/// # Safety
/// `base` is the mapped title image, and no title code runs yet.
pub unsafe fn install(blake3_hex: &str, base: usize) {
    larp_loader::script_guard_unless_off(blake3_hex, base);
    larp_loader::script_null_unless_off(blake3_hex, base);
    larp_loader::pool_wait_unless_off(blake3_hex, base);
    // SAFETY: by the contract.
    unsafe { larp_loader::kind_lookup_guard_unless_off(blake3_hex, base) };
    instance_list::install(blake3_hex, base);
    event_pool::install(blake3_hex, base);
    vehicle_lod_distances::install(blake3_hex, base);
    interior_bounds::install(blake3_hex, base);
    entity_components::install(blake3_hex, base);
    page_transitions::install(blake3_hex, base);
    model_check::install(blake3_hex, base);
    water_glass::install(blake3_hex, base);
    // Before script_rate, which stays out when the script fixes make the mission times follow the frame time: the two
    // correct the same thing.
    // SAFETY: by the contract.
    if unsafe { crate::script_fixes::install(blake3_hex, base) } {
        tracing::info!("guard: script frame rate left out (LARP_SCRIPT_RATE): the script fixes' mission times do it");
    } else {
        script_rate::install(blake3_hex, base);
    }
}

/// Once a frame.
pub fn frame() {
    model_check::frame();
}
