//! The title's frame as its threads hand it on, and the shown-frame cap
//! ([`crate::pacing`]) enforced at each game tick by the frame clock.
//!
//! The update thread runs a tick ([`tick_begin`], [`tick_end`]) and flips
//! the frame heaps in it ([`frame_built`]); the render thread posts the
//! frame ([`frame_posted`]); the submit thread begins it at the origin
//! event ([`submit_begin`]) and presents it ([`present_begin`]). Each step
//! is noted in `larp_core::phase`.

use std::time::Duration;

fn generator_name() -> &'static str {
    if crate::xefg::on() {
        "xefg"
    } else {
        crate::framegen::running().map_or("none", crate::framegen::Generator::name)
    }
}

fn names() -> (&'static str, &'static str) {
    (generator_name(), "clock")
}

fn observed() -> crate::pacing::Observed {
    let generated = crate::framegen::generated_each();
    crate::pacing::Observed {
        refresh: crate::pacing::refresh(),
        requested_generated: generated,
        confirmed_generated: generated,
        vendor_pacer: crate::xefg::on(),
        dynamic_target: false,
        title_interval_ns: nanoseconds(crate::frame::title_schedule()),
    }
}

fn nanoseconds(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

/// Gives `plan`'s interval to the frame clock, and says how many generated
/// frames the interval then in force leaves room for.
fn enforce(plan: &crate::pacing::CapPlan) {
    let clock = plan.clock_override();
    crate::frame::set_pacing_override(clock);
    let enforced = nanoseconds(crate::frame::title_schedule()).max(clock.map_or(0, nanoseconds));
    crate::pacing::arm(crate::pacing::armed_generated(plan, enforced));
}

fn paced_tick() {
    crate::outputrate::on_tick();
    crate::pacing::transitions::say_queued();
    let request = crate::pacing::request();
    let (plan, changed) = crate::pacing::refresh_plan(request, observed(), names());
    enforce(&plan);
    if changed {
        crate::pacing::say_plan(request, names(), &plan);
    }
}

fn say_unpaced_boot() {
    if crate::pacing::boot_said() {
        return;
    }
    let request = crate::pacing::request();
    let plan = crate::pacing::plan(request, observed(), 0, crate::pacing::CapPolicy::default());
    crate::pacing::say_plan(request, names(), &plan);
}

/// The title's update thread is about to run a game tick.
pub fn tick_begin() {
    if crate::pacing::active() {
        paced_tick();
    } else {
        say_unpaced_boot();
    }
    larp_core::phase::tick_begin(0);
}

/// The game tick [`tick_begin`] opened has returned.
pub fn tick_end() {
    larp_core::phase::tick_end();
}

/// The update thread flips the frame heaps: the tick's frame is built.
pub fn frame_built() {
    larp_core::phase::flip();
}

/// The render thread posts a frame's token item.
pub fn frame_posted() {
    larp_core::phase::frame_posted();
}

/// The title's submit thread begins a frame at the origin event.
pub(crate) fn submit_begin() {
    larp_core::phase::submit_begin();
}

/// The title presents.
pub(crate) fn present_begin() {
    larp_core::phase::present_begin();
}

#[cfg(test)]
pub(crate) mod testing {
    pub(crate) fn tick(plan: &crate::pacing::CapPlan) {
        super::enforce(plan);
    }
}
