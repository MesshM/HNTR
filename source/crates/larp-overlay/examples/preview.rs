//! Draws the counter in its two sizes over a plain street-like ground, one PNG each.
//! Run `cargo run -p larp-overlay --example preview -- <folder>`.

use std::error::Error;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

use larp_overlay::perf::{Cpu, FrameGeneration, Full, Gpu, Lows, Pipelines};
use larp_overlay::{PerfView, Picture, Pool, Theme, Vram};

fn main() -> Result<(), Box<dyn Error>> {
    let folder = std::env::args_os().nth(1).ok_or("Usage: preview <output-folder>")?;
    let folder = Path::new(&folder);
    fs::create_dir_all(folder)?;
    // The scale of a 2560 x 1440 output, at the default opacity.
    const SCALE: f32 = 1.28;
    const OPACITY: u32 = 80;
    let theme = Theme::EMBER.for_opacity(OPACITY);
    let mut view = PerfView {
        version: env!("CARGO_PKG_VERSION").into(),
        fps: Some(38.0),
        frame_ms: Some(26.3),
        frames_ms: frames(),
        render: Some(([1712, 960], [2560, 1440])),
        lows: Some(Lows { one_percent_ms: 34.5, tenth_percent_ms: 41.7, longest_ms: 48.2 }),
        gpu: Some(Gpu { percent: Some(97.0), clock_mhz: Some(3130), watts: Some(165.0), celsius: Some(58.0) }),
        ..Default::default()
    };
    let save = |name: &str, view: &PerfView| png(&folder.join(name), &view.draw_with_opacity(&theme, SCALE, OPACITY));
    save("simple.png", &view)?;
    view.full = Some(Box::new(full()));
    save("completo.png", &view)?;
    view.frame_generation = Some(FrameGeneration { backend: "FSR".into(), ratio: 2.0, fps: 76.0 });
    save("completo-fsr-2x.png", &view)?;
    view.full = None;
    save("simple-fsr-2x.png", &view)
}

fn frames() -> Vec<f32> {
    let mut frames: Vec<f32> = (0..456)
        .map(|i| {
            let t = i as f32;
            26.3 + 1.2 * (t / 9.0).sin() + 1.6 * (t * 2.6).sin()
        })
        .collect();
    for (at, ms) in [(68, 41.7), (222, 44.0), (223, 48.2), (368, 42.6)] {
        frames[at] = ms;
    }
    frames
}

fn full() -> Full {
    let mb = |n: u64| n << 20;
    let pools: Vec<_> = [
        ("Streamed", 3458), ("Textures", 2536), ("Ray tracing", 1126), ("Geometry", 917), ("Frame generation", 410), ("Other", 607),
    ]
    .into_iter()
    .map(|(name, size)| Pool { name: name.into(), bytes: mb(size) })
    .collect();
    Full {
        copied_mb: Some(18.4),
        cpu: Some(Cpu { own: 76.0, pc: 83.0, busiest_thread: Some(55.0) }),
        ram: mb(11469),
        ram_total: mb(32768),
        vram: Some(Vram { used: pools.iter().map(|p| p.bytes).sum(), target: Some(mb(14200)), budget: mb(15300), pools }),
        pipelines: Pipelines { ready: 18_204, making: 4, queued: 37 },
        ..Default::default()
    }
}

/// The picture with a margin, blended over a gradient as the game's frame would be.
fn png(path: &Path, picture: &Picture) -> Result<(), Box<dyn Error>> {
    const MARGIN: u32 = 22;
    let (w, h) = (picture.width + 2 * MARGIN, picture.height + 2 * MARGIN);
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let ground = [110 + x * 60 / w, 140 + y * 40 / h, 170 - y * 50 / h];
            let (px, py) = (x.wrapping_sub(MARGIN), y.wrapping_sub(MARGIN));
            let (over, alpha) = if px < picture.width && py < picture.height {
                let i = (py * picture.width + px) as usize;
                (picture.pixels[i], u32::from(picture.alpha[i]))
            } else {
                ([0; 3], 0)
            };
            out.extend((0..3).map(|i| (u32::from(over[i]) + ground[i] * (255 - alpha) / 255).min(255) as u8));
        }
    }
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&out)?;
    Ok(())
}
