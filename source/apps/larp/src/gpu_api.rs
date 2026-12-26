//! Which graphics API draws the title: chosen once, before anything touches
//! the GPU. DirectX 12 unless asked. Vulkan runs the same layer over
//! vkd3d-proton (`larp_gpu::vulkan_host`); if it cannot start it says so and
//! never runs D3D12 instead. `vulkan-check` is the layer's own Vulkan host,
//! an experiment apart that does not draw the title.

use anyhow::Result;
use clap::ValueEnum;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum GpuApi {
    /// DirectX 12.
    Dx12,
    /// Vulkan through vkd3d-proton, experimental.
    Vulkan,
}

const VARIABLE: &str = "LARP_GPU_API";

/// The command line, else [`VARIABLE`], else DirectX 12. A value that names
/// no API is an error: the player would otherwise play on another than asked.
fn choose(line: Option<GpuApi>, variable: Option<&str>) -> Result<GpuApi> {
    if let Some(api) = line {
        return Ok(api);
    }
    match variable.map(str::trim) {
        None | Some("") => Ok(GpuApi::Dx12),
        Some(v) => GpuApi::from_str(v, true).map_err(|_| anyhow::anyhow!("{VARIABLE}={v} names no graphics API: use dx12 or vulkan")),
    }
}

/// Where the Vulkan libraries are, over `vulkan` beside the program.
const FOLDER: &str = "LARP_VULKAN_PATH";

/// Settles the API of this run and loads its libraries. Call before the
/// title, its mods or a device: an error stops the start.
pub fn select(line: Option<GpuApi>) -> Result<()> {
    let variable = std::env::var_os(VARIABLE).map(|v| v.to_string_lossy().into_owned());
    match choose(line, variable.as_deref())? {
        GpuApi::Dx12 => {
            larp_gpu::vulkan_host::load_system();
            Ok(())
        }
        GpuApi::Vulkan => vulkan().map_err(|e| {
            anyhow::anyhow!("Vulkan cannot start: {e}. DirectX 12 was not started in its place: choose it with --gpu-api dx12 or in the launcher.")
        }),
    }
}

fn vulkan() -> Result<()> {
    let folder = match std::env::var_os(FOLDER).filter(|v| !v.is_empty()) {
        Some(f) => std::path::PathBuf::from(f),
        None => std::env::current_exe()?.with_file_name("vulkan"),
    };
    let root = larp_core::config::Config::load()?.cache_subdir(CACHE)?;
    larp_gpu::vulkan_host::load(&folder, &root, Some(&root.join("vkd3d.log"))).map_err(anyhow::Error::msg)
}

/// What Vulkan derives, in the cache's folder.
const CACHE: &str = "vkd3d";

/// The translated shaders' folder, with the pipelines' beside it, of the API
/// this run is on ([`select`]): neither API reads or replaces what the other
/// made. The rest of the cache is the title's own data and is shared.
pub fn shader_cache(cfg: &larp_core::config::Config) -> Result<std::path::PathBuf> {
    if !larp_gpu::vulkan_host::active() {
        return cfg.cache_subdir("shaders");
    }
    let shaders = cfg.cache_subdir(&format!("{CACHE}/shaders"))?;
    share_history(&cfg.cache_dir.join("pipelines"), &cfg.cache_subdir(&format!("{CACHE}/pipelines"))?);
    Ok(shaders)
}

/// The title's own list of the pipelines it creates, as it described them,
/// and the keys of the ones it drew with (`larp_gpu` `pipeline::created`)
/// name no API: those DirectX 12 runs wrote are copied for Vulkan's first,
/// which then makes the ones the title draws ahead of the rest.
fn share_history(from: &std::path::Path, to: &std::path::Path) {
    // The records last: without them the shaders alone are not read.
    for name in ["drawn-pipelines.txt", "quad-pipelines.txt", "created-shaders.bin", "created-pipelines.bin"] {
        let (source, target) = (from.join(name), to.join(name));
        if target.exists() || !source.is_file() {
            continue;
        }
        let part = to.join(format!("{name}.part"));
        if let Err(error) = std::fs::copy(&source, &part).and_then(|_| std::fs::rename(&part, &target)) {
            tracing::warn!(%error, name, "Vulkan: the list of the title's pipelines was not copied; the first run writes its own");
            let _ = std::fs::remove_file(&part);
            return;
        }
    }
}

/// Runs what exists on Vulkan against the CPU and D3D12.
#[cfg(feature = "vulkan")]
pub fn check() -> Result<()> {
    use anyhow::{Context, ensure};
    use larp_gpu::detile_compare as detile;

    const GUARD: u32 = 0xcdcd_cdcd;
    ensure!(detile::HLSL.replace('\r', "") == larp_vulkan::detile::HLSL.replace('\r', ""), "the two hosts' detile shaders differ");
    let cases = detile::cases(GUARD).map_err(anyhow::Error::msg)?;
    let (luid, dx12) = detile::d3d12(&cases, GUARD).map_err(anyhow::Error::msg)?;
    let device = larp_vulkan::Device::open(Some(luid))?;
    println!("Vulkan device: {}, the adapter D3D12 uses", device.name());
    let queue = larp_vulkan::Queue::new(&device)?;
    let pass = larp_vulkan::detile::Detile::new(&device)?;
    let mut bytes = 0;
    for (case, dx12) in cases.iter().zip(&dx12) {
        let vulkan = larp_vulkan::detile::round_trip(&device, &queue, &pass, &case.tiled, case.parameters, GUARD)
            .with_context(|| case.name.clone())?;
        for (host, got) in [("D3D12", dx12), ("Vulkan", &vulkan)] {
            let wrong = got.iter().zip(&case.expected).position(|(a, b)| a != b);
            ensure!(got.len() == case.expected.len() && wrong.is_none(), "{}: {host} differs from the CPU at byte {wrong:?}", case.name);
        }
        bytes += vulkan.len();
        println!("texture detile, {}: CPU = D3D12 = Vulkan, {} bytes", case.name, vulkan.len());
    }
    // A control: the comparison must see a wrong parameter.
    let mut broken = cases[0].parameters;
    broken[8..10].swap(0, 1);
    let got = larp_vulkan::detile::round_trip(&device, &queue, &pass, &cases[0].tiled, broken, GUARD)?;
    ensure!(got != cases[0].expected, "a wrong parameter went unseen");
    // And no batch without work, or with work refused, passes.
    ensure!(queue.submit(queue.batch()?).is_err(), "an empty batch was accepted");
    let small = larp_vulkan::Buffer::new(&device, 256, larp_vulkan::Place::Card)?;
    let mut batch = queue.batch()?;
    batch.fill(&small, 0, 256, 0)?;
    ensure!(batch.fill(&small, 0, 512, 0).is_err() && queue.submit(batch).is_err(), "a batch that lost work was accepted");
    let s = queue.stats();
    ensure!(s.refused == 1 && s.dispatches == cases.len() as u64 + 1, "the counts are wrong: {s:?}");
    println!("controls: wrong parameter seen, empty batch and lost work refused");
    println!(
        "{} batches, {} copies, {} dispatches, {} barriers; recording {:.2?}, waiting {:.2?}, card {:.2?}, at most {} queued",
        s.batches, s.copies, s.dispatches, s.barriers, s.recording, s.waiting, s.card, s.deepest
    );
    // A translated program the way the title's would go, nothing kept on disk.
    let shaders = larp_vulkan::shaders::Shaders::open(&device, None)?;
    let pipelines = std::sync::Arc::new(larp_vulkan::Pipelines::open(&device, None)?);
    println!("{}", larp_vulkan::trial::run(&device, &queue, &shaders, &pipelines)?);
    println!("{}", larp_vulkan::raster::check(&device, &queue)?);
    if device.traces_rays() {
        println!("{}", larp_vulkan::rays::check(&device, &queue)?);
    }
    let folder = match std::env::var_os("LARP_FSR_PATH") {
        Some(p) => p.into(),
        None => std::env::current_exe()?.with_file_name("fsr"),
    };
    match larp_vulkan::fsr::offer(&device, &folder) {
        Ok(o) => println!("FSR for Vulkan: upscaling {}, frame generation {}", o.upscaling.join(", "), o.frame_generation.join(", ")),
        Err(e) => println!("FSR for Vulkan: not available: {e:#}"),
    }
    println!("Vulkan offers FSR only: DLSS and XeSS stay with DirectX 12.");
    let errors = larp_vulkan::validation_errors();
    ensure!(errors == 0, "{errors} Vulkan validation errors");
    println!("PASS vulkan-check: {bytes} bytes equal on the three");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dx12_unless_asked_and_the_command_line_wins() {
        for v in [None, Some(""), Some(" "), Some("dx12"), Some("DX12")] {
            assert_eq!(choose(None, v).unwrap(), GpuApi::Dx12);
        }
        assert_eq!(choose(None, Some("vulkan")).unwrap(), GpuApi::Vulkan);
        assert_eq!(choose(Some(GpuApi::Dx12), Some("vulkan")).unwrap(), GpuApi::Dx12);
        assert_eq!(choose(Some(GpuApi::Vulkan), None).unwrap(), GpuApi::Vulkan);
        assert_eq!(choose(Some(GpuApi::Dx12), Some("metal")).unwrap(), GpuApi::Dx12);
        assert!(choose(None, Some("metal")).is_err());
    }

    #[test]
    fn vulkan_without_its_libraries_stops_the_start() {
        let missing = std::env::temp_dir().join("larp-no-vulkan-here");
        let e = larp_gpu::vulkan_host::load(&missing, &missing, None).unwrap_err();
        assert!(e.contains("is missing"), "{e}");
        assert!(!larp_gpu::vulkan_host::active());
    }
}
