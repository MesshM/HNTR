//! Population scaling from VIctory Bogdy's crowds.rs (Vodka via Darner).

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use larp_game::hooks::{Function, Population};

use crate::guards::title_code::{self, Site};

static PEOPLE: AtomicU32 = AtomicU32::new(1f32.to_bits());
static CARS: AtomicU32 = AtomicU32::new(1f32.to_bits());

fn density(name: &str, value: Option<&str>) -> f32 {
    let Some(raw) = value else { return 1.0 };
    match raw.trim().parse::<f32>() {
        Ok(scale) if (0.5..=1.0).contains(&scale) => scale,
        _ => {
            tracing::warn!("population: invalid {name}={raw:?}, expected 0.5 to 1, using 1");
            1.0
        }
    }
}

fn set_densities(traffic: f32, pedestrians: f32) {
    CARS.store(traffic.to_bits(), Ordering::Release);
    PEOPLE.store(pedestrians.to_bits(), Ordering::Release);
}

// Preserve register arguments and flags. Only the returned scalar changes.
macro_rules! times {
    ($($ours:ident, $engines:ident, $by:ident;)*) => {$(
        static $engines: AtomicUsize = AtomicUsize::new(0);
        #[unsafe(naked)]
        extern "C" fn $ours() {
            core::arch::naked_asm!(
                "pushfq",
                "sub rsp, 0x20",
                "call qword ptr [rip + {engines}]",
                "vmulss xmm0, xmm0, dword ptr [rip + {by}]",
                "add rsp, 0x20",
                "popfq",
                "ret",
                engines = sym $engines,
                by = sym $by,
            )
        }
    )*};
}
times! {
    people_at_once, PEOPLE_AT_ONCE, PEOPLE;
    people, PEOPLE_THERE, PEOPLE;
    people_busy, PEOPLE_BUSY, PEOPLE;
    cars, CARS_THERE, CARS;
    cars_parked, CARS_PARKED, CARS;
}

type Hook = (Function, extern "C" fn(), &'static AtomicUsize, f32);

fn plan(p: Population, traffic: f32, pedestrians: f32) -> [Hook; 5] {
    [
        (p.ped_desired_scale, people_at_once, &PEOPLE_AT_ONCE, pedestrians),
        (p.ped_density, people, &PEOPLE_THERE, pedestrians),
        (p.ped_scenario_density, people_busy, &PEOPLE_BUSY, pedestrians),
        (p.vehicle_density, cars, &CARS_THERE, traffic),
        (p.vehicle_parked_density, cars_parked, &CARS_PARKED, traffic),
    ]
}

fn sites(hooks: &[Hook; 5]) -> [Site; 5] {
    hooks.map(|(f, ..)| Site { at: f.rva, bytes: f.entry })
}

unsafe fn verify(base: usize, hooks: &[Hook; 5]) -> Result<(), String> {
    // SAFETY: the caller supplies the mapped image for this build.
    unsafe { title_code::compare(base, &sites(hooks).each_ref()) }
}

/// # Safety
/// The matching image is mapped at base and no title thread has started.
unsafe fn place(base: usize, p: Population, traffic: f32, pedestrians: f32) -> anyhow::Result<()> {
    let hooks = plan(p, traffic, pedestrians);
    // Check even the inactive group before publishing either multiplier.
    if let Err(why) = unsafe { verify(base, &hooks) } {
        tracing::warn!("population: {why}, all five sites skipped");
        return Ok(());
    }
    set_densities(traffic, pedestrians);

    let mut undo: Vec<(usize, Vec<u8>, &'static [u8])> = Vec::new();
    for (f, hook, original, scale) in hooks {
        if scale == 1.0 {
            continue;
        }
        let at = base + f.rva;
        // SAFETY: verified whole instructions and RIP operands for this build.
        if let Err(error) = unsafe { larp_loader::detour(at, f.entry, f.rip_relative, hook as usize, original) } {
            tracing::warn!("population: detour failed ({error}), restoring original code");
            for (target, jump, entry) in undo.into_iter().rev() {
                // A failed restore must stop startup before any partial set runs.
                unsafe { larp_loader::patch(target, &jump, entry) }?;
            }
            return Ok(());
        }
        // Keep the installed bytes so rollback only replaces our own jump.
        let jump = unsafe { std::slice::from_raw_parts(at as *const u8, f.entry.len()) }.to_vec();
        undo.push((at, jump, f.entry));
    }
    tracing::info!("population: active traffic={traffic} pedestrians={pedestrians}");
    Ok(())
}

/// # Safety
/// Called once on the mapped title before it runs.
pub(crate) unsafe fn install(hash: &str, base: usize) -> anyhow::Result<()> {
    let read = |name: &str| {
        let raw = std::env::var_os(name);
        density(name, raw.as_ref().map(|s| s.to_string_lossy()).as_deref())
    };
    let traffic = read("LARP_TRAFFIC_DENSITY");
    let pedestrians = read("LARP_PED_DENSITY");
    if traffic == 1.0 && pedestrians == 1.0 {
        return Ok(());
    }
    let Some(p) = larp_game::hooks::hooks(hash).and_then(|h| h.population) else {
        tracing::warn!("population: unsupported build, skipped");
        return Ok(());
    };
    // SAFETY: by contract.
    unsafe { place(base, p, traffic, pedestrians) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use title_code::image::Image;

    fn retail() -> Population {
        larp_game::hooks::hooks(larp_game::RETAIL_BLAKE3).unwrap().population.unwrap()
    }

    #[test]
    fn density_defaults_to_stock_and_rejects_invalid_values() {
        assert_eq!(density("test", None), 1.0);
        for raw in ["", "abc", "NaN", "inf", "-0.5", "0.49", "1.01", "1"] {
            assert_eq!(density("test", Some(raw)), 1.0);
        }
        assert_eq!(density("test", Some("0.5")), 0.5);
        assert_eq!(density("test", Some(" 0.875 ")), 0.875);
    }

    #[test]
    fn every_byte_is_required_even_for_traffic_alone() {
        let hooks = plan(retail(), 0.75, 1.0);
        assert_eq!(hooks.map(|h| h.3), [1.0, 1.0, 1.0, 0.75, 0.75]);
        let all = sites(&hooks);
        let image = Image::new(&all.each_ref());
        // SAFETY: the test image contains all five entries.
        unsafe { verify(image.base, &hooks) }.unwrap();
        image.refuses_other_code(&all.each_ref(), |base| unsafe { verify(base, &plan(retail(), 0.75, 1.0)) });
    }

    #[test]
    fn each_hook_scales_the_original_result_and_forwards_register_arguments() {
        if !std::arch::is_x86_feature_detected!("avx") {
            return;
        }
        extern "C" fn original(a: f32, b: u32) -> f32 {
            a * b as f32
        }
        let hooks = plan(retail(), 0.5, 0.75);
        set_densities(0.5, 0.75);
        let results = hooks.map(|(_, hook, slot, _)| {
            slot.store(original as *const () as usize, Ordering::Release);
            // SAFETY: the naked wrapper forwards both registers to original.
            let call = unsafe { std::mem::transmute::<extern "C" fn(), extern "C" fn(f32, u32) -> f32>(hook) };
            let result = call(0.5, 4);
            slot.store(0, Ordering::Release);
            result
        });
        set_densities(1.0, 1.0);
        assert_eq!(results, [1.5, 1.5, 1.5, 1.0, 1.0]);
    }
}
