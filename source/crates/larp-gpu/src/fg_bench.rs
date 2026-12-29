//! The frame generators against the true pictures of a made scene, on the card. Needs AMD's runtime:
//! `LARP_FSR_PATH=... --ignored fg_bench:: --nocapture --test-threads=1`. `LARP_FG_BENCH_OUT` names a
//! folder for the pictures (binary PGM).
//!
//! The camera pans [`PAN`] pixels a frame over a textured ground. Side by side, what generators get wrong:
//! ground its motion vectors describe; the same with no motion in them (a reflection); a near object that
//! stays in place on screen and uncovers ground; its shadow; interface drawn in the picture; particles
//! with a motion of their own; a near object that crosses ground that stays;
//! and a slow one about as far as the ground, as a car on a road.

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::ffx_card::{Card, READ, WRITE, floats, halves, noise};

const DISPLAY: [u32; 2] = [2560, 1440];
const RENDER: [u32; 2] = [1712, 960];
/// The title's frames given to a generator.
const FRAMES: usize = 14;
/// The ground's motion, in display pixels a frame, and the particles'.
const PAN: f32 = 24.0;
const DRIFT: f32 = -12.0;
const PLANES: [f32; 2] = [0.15, 10000.0];
const NEAR_AT: f32 = 2.5;
const GROUND_AT: f32 = 30.0;
/// The slow object's, and its motion.
const BESIDE_AT: f32 = 29.5;
const SLOW: f32 = 6.0;

const ZONE: u32 = DISPLAY[0] / 8;
/// The zones, and last the whole picture. `destapa` and `cruza` measure only the ground an object uncovers; `lento`, both edges of the object.
const ZONES: [&str; 9] =
    ["vectores", "reflejo", "destapa", "sombra", "interfaz", "particulas", "cruza", "lento", "imagen"];
const WHOLE: usize = 8;
/// How far from the object the ground counts as uncovered.
const BAND: std::ops::Range<f32> = 0.0..24.0;
/// Left out of the measures beside a zone's edges, where another zone's ground enters.
const MARGIN: u32 = 48;

/// The instants a generated picture is compared with, between the last two frames.
const INSTANTS: [f32; 7] = [0.0, 0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75, 1.0];

/// No texel of the scene: green full, red and blue nothing (the scene is grey).
const IMPOSSIBLE: u32 = 1023 << 10;

fn texture_of(x: f32, y: u32, cell: f32, seed: u32) -> f32 {
    let at = x / cell;
    let from = at.floor();
    let t = at - from;
    let value = |i: i32| noise(i.rem_euclid(1 << 16) as u32, (y as f32 / cell) as u32, seed);
    let (a, b) = (value(from as i32), value(from as i32 + 1));
    a + (b - a) * t * t * (3.0 - 2.0 * t)
}

/// The motion of a zone's object, in display pixels a frame.
fn speed(zone: u32) -> f32 {
    match zone {
        6 => PAN,
        7 => SLOW,
        _ => 0.0,
    }
}

/// The sides of the object that crosses its zone, from the zone's left.
fn crossing(zone: u32, time: f32) -> [f32; 2] {
    let left = 140.0 + speed(zone) * (time - (FRAMES - 1) as f32);
    [left, left + 100.0]
}

/// Whether a display pixel is a near object's.
fn object(x: u32, y: u32, time: f32) -> bool {
    let within = x % ZONE;
    (40..300).contains(&(y % 360))
        && match x / ZONE {
            2 => within.abs_diff(ZONE / 2) < 80,
            zone @ (6 | 7) => (crossing(zone, time)[0]..crossing(zone, time)[1]).contains(&(within as f32)),
            _ => false,
        }
}

fn nits(x: u32, y: u32, time: f32) -> f32 {
    let crosses = matches!(x / ZONE, 6 | 7);
    let at = x as f32 + 0.5 - if crosses { 0.0 } else { PAN * time };
    let ground = 203.0 * (0.02 + (0.7 * texture_of(at, y, 37.0, 3) + 0.3 * texture_of(at, y, 7.0, 5)).powi(2));
    match x / ZONE {
        2 | 6 | 7 if object(x, y, time) => {
            20.0 + 380.0 * texture_of(x as f32 - speed(x / ZONE) * time, y, 13.0, 7)
        }
        3 => {
            let inside = (70.0 - (x % ZONE).abs_diff(ZONE / 2) as f32) / 6.0;
            ground * (1.0 - 0.75 * inside.clamp(0.0, 1.0))
        }
        4 if y % 60 < 24 && noise(x / 4, y / 4, 11) > 0.5 => 250.0,
        5 => {
            let there = x as f32 - DRIFT * time + (y / 40) as f32 * 31.0;
            if there.rem_euclid(90.0) < 10.0 && y % 40 < 10 { 450.0 } else { ground }
        }
        _ => ground,
    }
}

/// The picture at a time, in PQ codes (grey).
fn codes(time: f32) -> Vec<u16> {
    (0..DISPLAY[1])
        .flat_map(|y| (0..DISPLAY[0]).map(move |x| (crate::hdr::pq_encode(f64::from(nits(x, y, time))) * 1023.0).round() as u16))
        .collect()
}

fn texels(codes: &[u16]) -> Vec<u8> {
    codes.iter().flat_map(|&v| (u32::from(v) * 0x10_0401 | 3 << 30).to_le_bytes()).collect()
}

struct Scene {
    frames: Vec<Vec<u16>>,
    truths: Vec<Vec<u16>>,
}

impl Scene {
    fn new() -> Scene {
        let last = (FRAMES - 1) as f32;
        let mut times: Vec<f32> = (0..FRAMES).map(|f| f as f32).collect();
        times.extend(INSTANTS.map(|t| last - 1.0 + t));
        let mut made: Vec<Vec<u16>> =
            std::thread::scope(|s| times.iter().map(|&t| s.spawn(move || codes(t))).collect::<Vec<_>>().into_iter().map(|h| h.join().unwrap()).collect());
        let truths = made.split_off(FRAMES);
        Scene { frames: made, truths }
    }
}

/// Whether a zone's measure of a picture at `time` counts a pixel: beside its edges none does, and of the
/// uncovered ground only the bands beside the object (behind it, where it is the one that moves).
fn counts(zone: usize, x: u32, y: u32, time: f32) -> bool {
    let within = x % ZONE;
    if zone == WHOLE {
        return (MARGIN..DISPLAY[0] - MARGIN).contains(&x) && (MARGIN..DISPLAY[1] - MARGIN).contains(&y);
    }
    x / ZONE == zone as u32
        && (MARGIN..ZONE - MARGIN).contains(&within)
        && (MARGIN..DISPLAY[1] - MARGIN).contains(&y)
        && match zone {
            2 => (40..300).contains(&(y % 360)) && BAND.contains(&(within.abs_diff(ZONE / 2) as f32 - 80.0)),
            6 => (40..300).contains(&(y % 360)) && BAND.contains(&(crossing(6, time)[0] - 1.0 - within as f32)),
            // (both its sides, inside and out: what is taken off the ground must not come off the object)
            7 => (40..300).contains(&(y % 360)) && crossing(7, time).iter().any(|side| (side - 0.5 - within as f32).abs() < 8.0),
            4 => y % 60 < 24,
            _ => true,
        }
}

/// A picture against a true one in a zone: the mean error in PQ codes, and how much of the true
/// picture's detail it has (two pictures laid over each other have less).
#[derive(Clone, Copy, Default)]
struct Measure {
    error: f64,
    detail: f64,
}

fn measure(made: &[u16], truth: &[u16], instant: f32) -> [Measure; 9] {
    let time = (FRAMES - 2) as f32 + instant;
    std::array::from_fn(|zone| {
        let (mut error, mut count, mut detail) = (0.0, 0u32, [0.0; 2]);
        for y in 0..DISPLAY[1] {
            for x in if zone == WHOLE { 0..DISPLAY[0] } else { zone as u32 * ZONE..(zone as u32 + 1) * ZONE } {
                if counts(zone, x, y, time) {
                    let i = (y * DISPLAY[0] + x) as usize;
                    count += 1;
                    error += f64::from(made[i].abs_diff(truth[i]));
                    detail[0] += f64::from(made[i].abs_diff(made[i + 1]));
                    detail[1] += f64::from(truth[i].abs_diff(truth[i + 1]));
                }
            }
        }
        Measure { error: error / f64::from(count), detail: detail[0] / detail[1] }
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    Fsr,
    /// With these of its rules turned on or off.
    Mvfg(u32),
}

enum Context {
    Fsr(crate::fsrfg::Context),
    Mvfg(crate::mvfg::Context),
}

struct Bench<'a> {
    card: &'a Card,
    depth: ID3D12Resource,
    vectors: ID3D12Resource,
}

impl<'a> Bench<'a> {
    fn new(card: &'a Card) -> Bench<'a> {
        let depth = card.texture(RENDER, DXGI_FORMAT_R32_FLOAT, READ);
        let vectors = card.texture(RENDER, DXGI_FORMAT_R16G16_FLOAT, READ);
        Bench { card, depth, vectors }
    }

    /// The depth and motion vectors of the frame at a time.
    fn inputs(&self, time: f32) {
        let shown = |v: u32, axis: usize| ((v as f32 + 0.5) * DISPLAY[axis] as f32 / RENDER[axis] as f32) as u32;
        let places = || (0..RENDER[1]).flat_map(|y| (0..RENDER[0]).map(move |x| (shown(x, 0), shown(y, 1))));
        let scale = -(RENDER[0] as f32) / DISPLAY[0] as f32;
        self.card.fill(&self.depth, READ, &floats(places().map(|(x, y)| PLANES[0] / match object(x, y, time) {
            true if x / ZONE == 7 => BESIDE_AT,
            true => NEAR_AT,
            false => GROUND_AT,
        })));
        let motion = |x: u32, y: u32| match x / ZONE {
            1 => 0.0,
            zone @ (6 | 7) => if object(x, y, time) { speed(zone) } else { 0.0 },
            _ => if object(x, y, time) { 0.0 } else { PAN },
        };
        self.card.fill(&self.vectors, READ, &halves(places().flat_map(|(x, y)| [scale * motion(x, y), 0.0])));
    }

    fn context(&self, of: Of) -> Context {
        match of {
            Of::Fsr => {
                crate::fsrfg::DESCRIBED.set(Some([0.0, 10000.0]));
                let flags = crate::fsrfg::DEPTH_INVERTED | crate::fsrfg::HIGH_DYNAMIC_RANGE;
                let library = crate::ffx::Library::Amd;
                Context::Fsr(crate::fsrfg::Context::make(library, DISPLAY, DXGI_FORMAT_R10G10B10A2_UNORM, RENDER, flags).unwrap())
            }
            Of::Mvfg(rules) => {
                crate::mvfg::RULES.set(Some(rules));
                Context::Mvfg(crate::mvfg::Context::make(DISPLAY, DXGI_FORMAT_R10G10B10A2_UNORM, RENDER).unwrap())
            }
        }
    }

    /// One generation, recorded; the card's milliseconds for it.
    fn generate(&self, context: &Context, picture: &ID3D12Resource, outputs: &[ID3D12Resource], reset: bool) -> Result<f64, String> {
        let (result, ms) = self.card.time(|list| match context {
            Context::Fsr(context) => context.generate(
                list,
                &crate::fsrfg::Frame {
                    swap_chain: std::ptr::null_mut(),
                    depth: &self.depth,
                    vectors: &self.vectors,
                    picture,
                    outputs,
                    size: DISPLAY,
                    format: DXGI_FORMAT_R10G10B10A2_UNORM,
                    render: RENDER,
                    jitter: [0.0; 2],
                    vectors_scale: [1.0; 2],
                    planes: PLANES,
                    fov: 0.9,
                    frame_ms: 25.0,
                    reset,
                    position: [0.0; 3],
                    up: [0.0, 1.0, 0.0],
                    right: [1.0, 0.0, 0.0],
                    forward: [0.0, 0.0, 1.0],
                    hudless: None,
                },
            ),
            Context::Mvfg(context) => context.generate(
                list,
                &crate::mvfg::Frame {
                    depth: &self.depth,
                    vectors: &self.vectors,
                    picture,
                    outputs,
                    size: DISPLAY,
                    format: DXGI_FORMAT_R10G10B10A2_UNORM,
                    render: RENDER,
                    vectors_scale: [1.0; 2],
                    planes: PLANES,
                    depth_inverted: true,
                    reset,
                },
            ),
        });
        result.map(|()| ms)
    }

    fn outputs(&self, count: usize) -> Vec<ID3D12Resource> {
        (0..count).map(|_| self.card.texture(DISPLAY, DXGI_FORMAT_R10G10B10A2_UNORM, WRITE)).collect()
    }

    /// The last frame's generated pictures; `reset`: a frame past the first that starts anew too.
    fn run(&self, scene: &Scene, of: Of, count: usize, reset: Option<usize>) -> Result<Vec<Vec<u32>>, String> {
        let context = self.context(of);
        let shown = self.card.texture(DISPLAY, DXGI_FORMAT_R10G10B10A2_UNORM, READ);
        let outputs = self.outputs(count);
        let blank: Vec<u8> = IMPOSSIBLE.to_le_bytes().repeat((DISPLAY[0] * DISPLAY[1]) as usize);
        for (at, frame) in scene.frames.iter().enumerate() {
            if at + 1 == FRAMES {
                for output in &outputs {
                    self.card.fill(output, WRITE, &blank);
                }
            }
            self.card.fill(&shown, READ, &texels(frame));
            self.inputs(at as f32);
            self.generate(&context, &shown, &outputs, at == 0 || reset == Some(at))?;
        }
        if let Context::Fsr(context) = &context {
            eprintln!("runtime: {}", context.provider);
        }
        let read = |o| self.card.read(o, WRITE).chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect();
        Ok(outputs.iter().map(read).collect())
    }

    /// The median milliseconds of a generation of `count`, over many with nothing between them.
    fn cost(&self, scene: &Scene, of: Of, count: usize) -> Result<f64, String> {
        let context = self.context(of);
        let shown = [0, 1].map(|i| {
            let texture = self.card.texture(DISPLAY, DXGI_FORMAT_R10G10B10A2_UNORM, READ);
            self.card.fill(&texture, READ, &texels(&scene.frames[FRAMES - 2 + i]));
            texture
        });
        self.inputs((FRAMES - 1) as f32);
        let outputs = self.outputs(count);
        let mut ms = (0..160).map(|i| self.generate(&context, &shown[i % 2], &outputs, i == 0)).collect::<Result<Vec<_>, _>>()?;
        let mut late = ms.split_off(60);
        late.sort_by(f64::total_cmp);
        Ok(late[late.len() / 2])
    }
}

fn keep(name: &str, codes: &[u16]) {
    if let Some(folder) = std::env::var_os("LARP_FG_BENCH_OUT") {
        let mut file = format!("P5\n{} {}\n255\n", DISPLAY[0], DISPLAY[1]).into_bytes();
        file.extend(codes.iter().map(|v| (v >> 2) as u8));
        std::fs::write(std::path::Path::new(&folder).join(format!("{name}.pgm")), file).unwrap();
    }
}

fn line(name: &str, m: &[Measure; 9]) {
    let cells: Vec<String> = m.iter().map(|m| format!("{:7.2} {:4.2}", m.error, m.detail)).collect();
    eprintln!("{name:34}| {}", cells.join(" | "));
}

/// The nearest of [`INSTANTS`] to a picture, by the ground whose motion the vectors have.
fn nearest(scene: &Scene, made: &[u16]) -> usize {
    let errors: Vec<f64> = scene.truths.iter().zip(INSTANTS).map(|(truth, t)| measure(made, truth, t)[0].error).collect();
    (0..INSTANTS.len()).min_by(|&a, &b| errors[a].total_cmp(&errors[b])).unwrap()
}

/// Prints one generator's table; whether every picture was written, is unlike the others and is
/// nearest its own instant.
fn table(bench: &Bench, scene: &Scene, name: &str, of: Of, count: usize, reset: Option<usize>) -> bool {
    let made = match bench.run(scene, of, count, reset) {
        Ok(made) => made,
        Err(why) => {
            eprintln!("{name} x{}: {why}", count + 1);
            return false;
        }
    };
    let mut right = true;
    for (k, words) in made.iter().enumerate() {
        let t = (k + 1) as f32 / (count + 1) as f32;
        let own = INSTANTS.iter().position(|i| (i - t).abs() < 1e-4).unwrap();
        let left = words.iter().filter(|&&w| w == IMPOSSIBLE).count();
        let same = made[..k].iter().any(|other| other == words);
        let codes: Vec<u16> = words.iter().map(|w| (w >> 10 & 1023) as u16).collect();
        let found = nearest(scene, &codes);
        line(&format!("{name} x{} t={t:.2}", count + 1), &measure(&codes, &scene.truths[own], t));
        keep(&format!("{name}-x{}-{}{}", count + 1, k + 1, if reset.is_some() { "-reinicio" } else { "" }), &codes);
        if left != 0 || same || found != own {
            eprintln!("    sin escribir {left}, repetida {same}, instante más parecido {:.2}", INSTANTS[found]);
            right = false;
        }
    }
    right
}

fn heading(scene: &Scene) {
    eprintln!("error medio (codigos PQ de 10 bits) y detalle (1 = el de la imagen verdadera)");
    eprintln!("{:34}| {}", "", ZONES.map(|z| format!("{z:12}")).join(" | "));
    let [a, b] = [&scene.truths[0], &scene.truths[INSTANTS.len() - 1]];
    for (at, t) in INSTANTS.iter().enumerate().skip(1).take(INSTANTS.len() - 2) {
        line(&format!("sin generar (la real mas cercana) t={t:.2}"), &measure(if *t < 0.5 { a } else { b }, &scene.truths[at], *t));
        let mixed: Vec<u16> = a.iter().zip(b).map(|(&a, &b)| (f32::from(a) * (1.0 - t) + f32::from(b) * t).round() as u16).collect();
        line(&format!("mezcla de las dos t={t:.2}"), &measure(&mixed, &scene.truths[at], *t));
        keep(&format!("verdad-{t:.2}"), &scene.truths[at]);
    }
}

/// FSR asked for one, two and three pictures of a frame. AMD documents only one: that is what must
/// hold. The rest is said, and decides whether it may be offered.
#[test]
#[ignore = "needs AMD's runtime in LARP_FSR_PATH"]
fn fsr_asked_for_several_pictures_on_the_card() {
    let card = Card::new();
    let (bench, scene) = (Bench::new(&card), Scene::new());
    crate::ffx_card::PINNED.set(Some("4."));
    heading(&scene);
    for reset in [None, Some(10), Some(FRAMES - 1)] {
        eprintln!("reinicio: {reset:?}");
        for count in 1..=3 {
            let right = table(&bench, &scene, "FSR", Of::Fsr, count, reset);
            eprintln!("  => FSR x{} {}", count + 1, if right { "BIEN" } else { "MAL" });
            assert!(right || count > 1 || reset == Some(FRAMES - 1), "one picture, half way");
        }
    }
    for count in 1..=3 {
        eprintln!("FSR x{}: {:?} ms", count + 1, bench.cost(&scene, Of::Fsr, count));
    }
}

/// MVFG on the same scene, as it is and with each of its rules against ghosting.
#[test]
#[ignore = "needs AMD's runtime in LARP_FSR_PATH"]
fn mvfg_against_the_true_pictures_on_the_card() {
    let card = Card::new();
    let (bench, scene) = (Bench::new(&card), Scene::new());
    heading(&scene);
    for (name, rules) in [
        ("MVFG", 0),
        ("MVFG-oculto", crate::mvfg::F_HIDDEN),
        ("MVFG-cercano", crate::mvfg::F_NEARER),
        ("MVFG-los-dos", crate::mvfg::F_HIDDEN | crate::mvfg::F_NEARER),
        ("MVFG-movimiento", crate::mvfg::F_MOTION),
        ("MVFG-oculto-movimiento", crate::mvfg::F_HIDDEN | crate::mvfg::F_MOTION),
        ("MVFG-todas", crate::mvfg::F_HIDDEN | crate::mvfg::F_NEARER | crate::mvfg::F_MOTION),
    ] {
        for count in 1..=2 {
            assert!(table(&bench, &scene, name, Of::Mvfg(rules), count, None), "{name} x{}", count + 1);
            eprintln!("  {:?} ms", bench.cost(&scene, Of::Mvfg(rules), count));
        }
    }
}

#[test]
fn the_scene_has_what_each_zone_says() {
    // The ground moves by the pan and the object and the interface stay.
    let y = 100;
    for x in [200, 2 * ZONE - 100] {
        assert!((nits(x, y, 0.0) - nits(x + PAN as u32, y, 1.0)).abs() < 1e-2);
    }
    let middle = 2 * ZONE + ZONE / 2;
    assert!(object(middle, y, 0.0) && nits(middle, y, 0.0) == nits(middle, y, 1.0));
    assert!(counts(2, middle + 90, y, 0.0) && !counts(2, middle, y, 0.0));
    // Behind the object that crosses there is ground that it covered the frame before.
    let (last, behind) = ((FRAMES - 1) as f32, 6 * ZONE + 139);
    assert!(object(behind, y, last - 1.0) && !object(behind, y, last) && counts(6, behind, y, last));
    assert!(nits(behind, y, last) == nits(behind, y, last + 1.0));
    assert!((nits(behind + 50, y, last) - nits(behind + 26, y, last - 1.0)).abs() < 1.0);
    let text = (4 * ZONE + 60..5 * ZONE - 60).filter(|&x| nits(x, 0, 0.0) == 250.0).collect::<Vec<_>>();
    assert!(text.len() > 50 && text.iter().all(|&x| nits(x, 0, 0.5) == 250.0));
    assert!(texels(&[1023])[..] == 0xffff_ffffu32.to_le_bytes());
}
