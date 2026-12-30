use super::*;
use crate::ffx_card::{self, Card, floats, halves, noise, of_halves};
use crate::framegen::Camera;

type Change = Box<dyn Fn(&mut Dispatch)>;
thread_local! {
    /// The runtime refuses every frame.
    pub(super) static REFUSES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What a test does to a dispatch before the runtime has it.
    pub(super) static CHANGED: std::cell::RefCell<Change> = std::cell::RefCell::new(Box::new(|_| {}));
}

thread_local! {
    static ROUGH: std::cell::Cell<f32> = const { std::cell::Cell::new(0.4) };
    static THRESHOLD: std::cell::Cell<f32> = const { std::cell::Cell::new(SAME_SURFACE) };
    static FARTHEST: std::cell::Cell<f32> = const { std::cell::Cell::new(15.0) };
    static STEPS: std::cell::Cell<[f32; 3]> = const { std::cell::Cell::new([0.0, STEP, 0.002]) };
    /// What the light is multiplied by, in the title's units.
    static UNITS: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
    /// The share of texels with no ray of their own, and what they are given.
    static HOLES: std::cell::Cell<(f32, Hole)> = const { std::cell::Cell::new((0.0, Hole::Nearest)) };
    /// The share of the light that comes in one ray of 200.
    static GLINTS: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    static CONTRAST: std::cell::Cell<f32> = const { std::cell::Cell::new(0.4) };
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hole {
    /// The ray of the texel beside it, as the resolve does.
    Nearest,
    /// No light, as if that were what a ray had seen.
    Dark,
}

const SIZE: [u32; 2] = [640, 360];
const PLANES: [f32; 2] = [0.15, 10000.0];
const FOV: f32 = 50.0;
const HEIGHT: f32 = 2.0;
/// What the camera drives along with, as the player's car: still on the screen, moving in the world.
const CAR: [std::ops::Range<u32>; 2] = [240..400, 200..320];
const CAR_METRES: f32 = 4.0;
/// How far the camera goes in a frame: 30 m/s at 40 frames a second.
const STEP: f32 = 0.75;

fn camera(frame: u32) -> View {
    let [sideways, forwards, turn] = STEPS.get();
    let (s, c) = (turn * frame as f32).sin_cos();
    let camera = Camera {
        // Right, up, back and the eye.
        matrix: [[c, 0.0, -s, 0.0], [0.0, 1.0, 0.0, 0.0], [s, 0.0, c, 0.0], [3000.0 + sideways * frame as f32, HEIGHT, -500.0 - forwards * frame as f32, 1.0]],
        near: PLANES[0],
        far: PLANES[1],
        fov_degrees: FOV,
        aspect: SIZE[0] as f32 / SIZE[1] as f32,
    };
    View::of_parts(&camera, PLANES, FOV.to_radians(), true).unwrap()
}

/// How high the ceiling the ground reflects is over it.
const CEILING: f32 = 5.0;

/// The surface at a texel's centre: how deep, its normal, and what a mirror there shows: a place of the
/// ceiling (or of what the car carries along) and how far it is.
struct Site {
    metres: f32,
    place: [f32; 2],
    hit: f32,
    normal: [f32; 3],
    car: bool,
}

fn site(view: &View, x: u32, y: u32) -> Option<Site> {
    let ndc = [(x as f32 + 0.5) / SIZE[0] as f32 * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / SIZE[1] as f32 * 2.0];
    let [right, up, forward, eye] = view.axes();
    if CAR[0].contains(&x) && CAR[1].contains(&y) {
        return Some(Site { metres: CAR_METRES, place: [ndc[0] * 3.0, ndc[1] * 3.0], hit: 6.0, normal: forward.map(|v| -v), car: true });
    }
    let ray: [f32; 3] = std::array::from_fn(|i| {
        forward[i] + right[i] * ndc[0] / view.to_clip[0][0] as f32 + up[i] * ndc[1] / view.to_clip[1][1] as f32
    });
    let metres = -eye[1] / ray[1];
    // The ray leaves the ground as steeply as it came.
    let on = CEILING / -ray[1];
    let length = ray.iter().map(|v| v * v).sum::<f32>().sqrt();
    (metres > 0.0 && metres < 60.0).then(|| Site {
        metres,
        place: [eye[0] - 3000.0 + ray[0] * (metres + on), eye[2] + 500.0 + ray[2] * (metres + on)],
        hit: on * length,
        normal: [0.0, 1.0, 0.0],
        car: false,
    })
}

/// The light a surface reflects, with no noise.
fn light(site: &Site) -> [f32; 3] {
    let [u, v] = site.place.map(|v| (v * 0.6).sin());
    let c = 0.6 + CONTRAST.get() * u * v;
    [c, 0.8 * c + 0.1, 0.5].map(|c| c * UNITS.get())
}

fn pack(c: [f32; 3]) -> u32 {
    let peak = c.into_iter().fold(6.103_515_6e-5, f32::max);
    let exponent = (peak.log2().floor() as i32 + 16).clamp(0, 31);
    let unit = 2f32.powi(exponent - 24);
    let [r, g, b] = c.map(|v| ((v / unit).round() as u32).min(511));
    r | g << 9 | b << 18 | (exponent as u32) << 27
}

fn unpack(word: u32) -> [f32; 3] {
    let unit = 2f32.powi((word >> 27) as i32 - 24);
    [word, word >> 9, word >> 18].map(|m| (m & 511) as f32 * unit)
}

/// The title's smoothness and 24-bit octahedral normal.
fn title_normal([x, y, z]: [f32; 3], rough: f32) -> [u8; 4] {
    let l = x.abs() + y.abs() + z.abs();
    let sign = |v: f32| if v >= 0.0 { 1.0 } else { -1.0 };
    let (mut u, mut v) = (x / l, y / l);
    if z < 0.0 {
        (u, v) = ((1.0 - v.abs()) * sign(u), (1.0 - u.abs()) * sign(v));
    }
    let [u, v] = [u, v].map(|e| ((e * 0.5 + 0.5) * 4095.0).round() as u32);
    [((1.0 - rough) * 255.0).round() as u8, (u & 255) as u8, (u >> 8 | (v & 15) << 4) as u8, (v >> 4) as u8]
}

fn texels() -> impl Iterator<Item = (u32, u32)> {
    (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y)))
}

/// Texels of the sky that the title says have a ray, and the light of it: nothing to denoise.
fn unseen(x: u32, y: u32) -> bool {
    x < 16 && y < 16
}

const UNSEEN: [f32; 3] = [0.5, 0.25, 0.75];

struct Scene {
    reflections: ID3D12Resource,
    metres: ID3D12Resource,
    depth: ID3D12Resource,
    normal: ID3D12Resource,
    stencil: ID3D12Resource,
    specular: ID3D12Resource,
    vectors: ID3D12Resource,
}

impl Scene {
    fn new(card: &Card) -> Self {
        let made = |format| card.texture(SIZE, format, READ);
        Self {
            reflections: card.texture(SIZE, DXGI_FORMAT_R32_UINT, WRITE),
            metres: made(DXGI_FORMAT_R32_UINT),
            depth: made(DXGI_FORMAT_R32_FLOAT),
            normal: made(DXGI_FORMAT_R8G8B8A8_UNORM),
            stencil: made(DXGI_FORMAT_R8G8_UINT),
            specular: made(DXGI_FORMAT_R8G8B8A8_UNORM),
            vectors: made(DXGI_FORMAT_R16G16_FLOAT),
        }
    }

    /// One frame's inputs, a ray a texel with the noise of one.
    fn fill(&self, card: &Card, frame: u32) {
        let (now, before) = (camera(frame), camera(frame.saturating_sub(1)));
        let to_prev = now.clip_to_clip_of(&before);
        let sites: Vec<_> = texels().map(|(x, y)| site(&now, x, y)).collect();
        let words = |words: Vec<u32>| words.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
        let (holes, hole) = HOLES.get();
        let ray = |x, y| {
            let glint = if noise(x, y, 7001 + frame) < 0.005 { 200.0 } else { 0.0 };
            -(1.0 - 0.9999 * noise(x, y, 91 + frame)).ln() * (1.0 - GLINTS.get()) + glint * GLINTS.get()
        };
        let blind = |x, y| noise(x, y, 4001 + frame) < holes;
        card.fill(&self.reflections, WRITE, &words(texels().zip(&sites).map(|((x, y), site)| {
            if unseen(x, y) {
                return pack(UNSEEN);
            }
            let from = match hole {
                _ if !blind(x, y) => Some((x, y)),
                Hole::Dark => None,
                Hole::Nearest => [(0, 1), (2, 1), (1, 0), (1, 2), (0, 0), (2, 0), (0, 2), (2, 2)]
                    .map(|(i, j)| ((x + i).saturating_sub(1), (y + j).saturating_sub(1)))
                    .into_iter()
                    .find(|&(x, y)| !blind(x, y)),
            };
            site.as_ref().map_or(0, |site| pack(light(site).map(|c| c * from.map_or(0.0, |(x, y)| ray(x, y)))))
        }).collect()));
        card.fill(&self.metres, READ, &words(texels().zip(&sites).map(|((x, y), site)| {
            if unseen(x, y) { 3f32.to_bits() } else { site.as_ref().map_or(0, |site| site.hit.to_bits()) }
        }).collect()));
        let raw = |metres: f32| now.to_clip[2][2] + now.to_clip[3][2] / f64::from(metres);
        card.fill(&self.depth, READ, &floats(sites.iter().map(|site| site.as_ref().map_or(0.0, |site| raw(site.metres) as f32))));
        let normals = sites.iter().flat_map(|site| title_normal(site.as_ref().map_or([0.0, 0.0, 1.0], |site| site.normal), ROUGH.get()));
        card.fill(&self.normal, READ, &normals.collect::<Vec<_>>());
        card.fill(&self.stencil, READ, &texels().zip(&sites).flat_map(|((x, y), site)| [0, u8::from(site.is_some() || unseen(x, y))]).collect::<Vec<_>>());
        card.fill(&self.specular, READ, &sites.iter().flat_map(|_| [140, 140, 140, 255]).collect::<Vec<_>>());
        card.fill(&self.vectors, READ, &halves(texels().zip(&sites).flat_map(|((x, y), site)| {
            let Some(site) = site.as_ref().filter(|site| !site.car && frame != 0) else { return [0.0; 2] };
            let ndc = [(f64::from(x) + 0.5) / 640.0 * 2.0 - 1.0, 1.0 - (f64::from(y) + 0.5) / 360.0 * 2.0];
            let at = [ndc[0], ndc[1], raw(site.metres), 1.0];
            let clip: [f64; 4] = std::array::from_fn(|j| (0..4).map(|i| at[i] * to_prev[i][j]).sum());
            [((clip[0] / clip[3] - ndc[0]) * 320.0) as f32, ((ndc[1] - clip[1] / clip[3]) * 180.0) as f32]
        })));
    }

    fn inputs(&self) -> Inputs<'_> {
        let seen = Seen::new;
        Inputs {
            reflections: &self.reflections,
            metres: seen(&self.metres, DXGI_FORMAT_R32_UINT),
            depth: seen(&self.depth, DXGI_FORMAT_R32_FLOAT),
            normal: seen(&self.normal, DXGI_FORMAT_R8G8B8A8_UNORM),
            stencil: Some(seen(&self.stencil, DXGI_FORMAT_R8G8_UINT)),
            specular: Some(seen(&self.specular, DXGI_FORMAT_R8G8B8A8_UNORM)),
            coat: None,
            vectors: Some(seen(&self.vectors, DXGI_FORMAT_R16G16_FLOAT)),
        }
    }

    /// The root mean square error of the reflections against the light without noise, on the ground
    /// and on the car.
    fn error(&self, card: &Card, frame: u32) -> [f64; 2] {
        let view = camera(frame);
        let words = card.read(&self.reflections, WRITE);
        let mut sums = [(0.0, 0u32); 2];
        for ((x, y), word) in texels().zip(words.chunks_exact(4)) {
            let got = unpack(u32::from_le_bytes(word.try_into().unwrap()));
            if unseen(x, y) {
                assert!(got.iter().zip(UNSEEN).all(|(a, b)| (a - b).abs() < 0.01), "a ray with no depth keeps its light: {got:?}");
            }
            let Some(site) = site(&view, x, y).filter(|site| site.metres < FARTHEST.get()) else { continue };
            let (sum, count) = &mut sums[usize::from(site.car)];
            *sum += got.iter().zip(light(&site)).map(|(a, b)| f64::from(a - b).powi(2)).sum::<f64>() / 3.0;
            *count += 1;
        }
        sums.map(|(sum, count)| (sum / f64::from(count)).sqrt())
    }
}

/// The error the rays come with, and the one after `FRAMES` frames of the denoiser.
fn denoised(card: &Card, scene: &Scene, side: f32, change: Change) -> [[f64; 2]; 2] {
    const FRAMES: u32 = 24;
    CHANGED.set(change);
    let mut denoiser = Denoiser::with(&card.device, SIZE, false, true).unwrap();
    denoiser.side = side;
    denoiser.set(DISOCCLUSION_THRESHOLD, THRESHOLD.get()).unwrap();
    let mut before = [0.0; 2];
    for frame in 0..FRAMES {
        scene.fill(card, frame);
        if frame == FRAMES - 1 {
            before = scene.error(card, frame);
        }
        let earlier = (frame != 0).then(|| camera(frame - 1));
        let cameras = Cameras { now: camera(frame), earlier, jitter: [0.0; 2] };
        let heap = Heap::new(&card.device, denoiser.passes.mirror).unwrap();
        card.run(|cmd| unsafe { denoiser.record(&mut held(&denoiser.running), cmd, &heap, &scene.inputs(), &cameras) }).unwrap();
    }
    CHANGED.set(Box::new(|_| {}));
    [before, scene.error(card, FRAMES - 1)]
}

#[test]
#[ignore = "needs AMD's runtime in LARP_FSR_PATH"]
fn noise_goes_only_with_the_motion_and_depths_we_give_on_the_card() {
    let card = Card::new();
    let scene = Scene::new(&card);
    let run = |name: &str, side: f32, change: Change| {
        let [before, after] = denoised(&card, &scene, side, change);
        eprintln!("{name}: ground {:.4} -> {:.4}, car {:.4} -> {:.4}", before[0], after[0], before[1], after[1]);
        assert!(after[1] < 0.05 * before[1], "what stands still on the screen loses its noise");
        after[0]
    };
    // A light the same everywhere: any error is the noise that is left, or light the denoiser made up.
    CONTRAST.set(0.0);
    FARTHEST.set(45.0);
    assert!(run("even light", RIGHT_HANDED, Box::new(|_| {})) < 0.025);
    THRESHOLD.set(0.01);
    assert!(run("even light, the runtime's own threshold", RIGHT_HANDED, Box::new(|_| {})) > 0.08);
    THRESHOLD.set(SAME_SURFACE);
    // A ceiling with a pattern, in a floor that is nearly a mirror.
    (ROUGH.set(0.1), CONTRAST.set(0.4), FARTHEST.set(15.0));
    let given = run("ceiling", RIGHT_HANDED, Box::new(|_| {}));
    let left_handed = run("ceiling, left-handed", 1.0, Box::new(|_| {}));
    let backwards = run("ceiling, motion backwards", RIGHT_HANDED, Box::new(|d| d.motion_vector_scale = [-1.0, -1.0, 1.0]));
    let alone = run("ceiling, no history", RIGHT_HANDED, Box::new(|d| d.flags |= DISPATCH_RESET));
    assert!((given - left_handed).abs() < 0.005);
    assert!(given < backwards && given < alone);
}

#[test]
fn a_packed_light_comes_back() {
    for c in [[0.25, 1.0, 0.0], [300.0, 2.0, 0.5], [1e-3, 2e-3, 3e-3]] {
        let peak = c.into_iter().fold(0.0, f32::max);
        assert!(unpack(pack(c)).iter().zip(c).all(|(a, b)| (a - b).abs() <= peak / 256.0));
    }
}

#[test]
fn halves_are_shared_with_the_card() {
    assert_eq!(of_halves(&ffx_card::halves([0.5, -3.0])), [0.5, -3.0]);
}

#[test]
fn the_setting_is_off_unless_it_is_asked_for() {
    for off in [None, Some(""), Some("0"), Some("off"), Some("auto")] {
        assert!(!asked(off));
    }
    assert!(asked(Some("1")) && asked(Some(" On ")));
    assert_eq!(debug_view_from(Some("overview")), Some(Shown::Overview));
    assert_eq!(debug_view_from(Some("11")), Some(Shown::Viewport(11)));
    assert_eq!([None, Some("12"), Some("off")].map(debug_view_from), [None; 3]);
}

#[test]
fn only_a_runtime_that_takes_our_descriptions_is_used() {
    assert!(["FSR Ray Regeneration - 1.2.1", "1.2.1", "1.2.4"].into_iter().all(takes_ours));
    for other in ["FSR Ray Regeneration - 1.2.0", "1.1.0", "1.3.0", "2.2.1", "1.2", "FSR Ray Regeneration", ""] {
        assert!(!takes_ours(other), "{other:?}");
    }
    // Whatever the runtime would take by itself, which may be the first.
    let offered = [(3, "1.3.0"), (2, "1.2.2"), (1, "1.2.1")].map(|(id, name)| (id, name.to_owned()));
    assert_eq!(ours(&offered).map(|(id, _)| *id), Some(2));
    assert_eq!(ours(&offered[..1]), None);
}

#[test]
fn without_amd_s_file_the_title_goes_on_denoising() {
    let folder = std::env::temp_dir().join(format!("larp-no-denoiser-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let name = concat!(module_path!(), "::without_amd_s_file_the_title_goes_on_denoising");
    let env = [("LARP_FSR_PATH", folder.to_str()), ("LARP_RAY_REGENERATION", Some("1"))];
    crate::cardmem::isolated_gpu_test_env(name, None, &env, || {
        assert!(requested());
        assert!(!denoising() && !ready());
        assert!(take(SIZE, camera(0), [0.0; 2]).is_none());
        assert!(!crate::rrdecode::frontdoor::opaque_cut_active());
    });
    let _ = std::fs::remove_dir(&folder);
}

pub(crate) fn refuse(on: bool) {
    REFUSES.set(on);
}

#[test]
fn the_runtime_is_given_a_right_handed_view_and_its_projection() {
    let view = camera(3);
    let [to_view, to_clip] = matrices(&view, RIGHT_HANDED);
    let mul = |v: [f32; 4], m: [[f32; 4]; 4]| -> [f32; 4] { std::array::from_fn(|j| (0..4).map(|i| v[i] * m[i][j]).sum()) };
    let [right, up, forward, eye] = view.axes();
    let ahead: [f32; 3] = std::array::from_fn(|i| eye[i] + 10.0 * forward[i] + right[i] + 2.0 * up[i]);
    let seen = mul([ahead[0], ahead[1], ahead[2], 1.0], to_view);
    assert!(seen.iter().zip([1.0, 2.0, -10.0, 1.0]).all(|(a, b)| (a - b).abs() < 2e-3), "{seen:?}");
    let clip = mul([1.0, 2.0, -10.0, 1.0], to_clip);
    assert!((clip[3] - 10.0).abs() < 1e-5 && clip[0] > 0.0 && clip[1] > 0.0);
    let r = to_view;
    let determinant = r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1]) - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
        + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0]);
    assert!((determinant - 1.0).abs() < 1e-5);
}

/// Why the resolve bounds no ray for AMD's and gives a texel with none the one beside it, whole.
#[test]
#[ignore = "needs AMD's runtime in LARP_FSR_PATH"]
fn raw_rays_keep_their_light_and_a_hole_takes_none_of_it_on_the_card() {
    let card = Card::new();
    let scene = Scene::new(&card);
    // A light the same everywhere: the error is what is lost of it, or the noise that is left.
    CONTRAST.set(0.0);
    let run = |name: &str| {
        let [before, after] = denoised(&card, &scene, RIGHT_HANDED, Box::new(|_| {})).map(|errors| errors.map(|error| error / f64::from(UNITS.get())));
        eprintln!("{name}: ground {:.4} -> {:.4}, car {:.4} -> {:.4}", before[0], after[0], before[1], after[1]);
        after[0].max(after[1])
    };
    GLINTS.set(0.1);
    assert!(run("a tenth of the light in one ray of 200") < 0.04);
    GLINTS.set(0.0);
    HOLES.set((0.25, Hole::Nearest));
    assert!(run("a quarter with the ray beside it") < 0.03);
    HOLES.set((0.25, Hole::Dark));
    assert!(run("a quarter dark") > 0.1);
    HOLES.set((0.0, Hole::Nearest));
    UNITS.set(1000.0);
    assert!(run("a thousand times the light") < 0.05);
}

#[test]
#[ignore = "needs AMD's runtime in LARP_FSR_PATH"]
fn mirror_rectangles_keep_raw_light_and_rough_texels_match_on_the_card() {
    let card = Card::new();
    let scene = Scene::new(&card);
    const ROUGH_START: usize = 200 * 4;
    let run = |mirror| {
        let denoiser = Denoiser::with_mirror(&card.device, SIZE, false, true, mirror).unwrap();
        let mut results = Vec::new();
        for peak in [10.0, 100.0, 1000.0] {
            for (frame, left) in [64, 64, 96, 128].into_iter().enumerate() {
                scene.fill(&card, 0);
                let raw: Vec<_> = texels().flat_map(|(x, y)| {
                    let bright = (left..left + 48).contains(&x) && (280..320).contains(&y);
                    pack([if bright { peak } else { 1.0 }; 3]).to_le_bytes()
                }).collect();
                card.fill(&scene.reflections, WRITE, &raw);
                let view = camera(0);
                let normals: Vec<_> = texels().flat_map(|(x, y)| {
                    let normal = site(&view, x, y).map_or([0.0, 0.0, 1.0], |s| s.normal);
                    title_normal(normal, if x < 200 { 0.02 } else { 0.4 })
                }).collect();
                card.fill(&scene.normal, READ, &normals);
                let cameras = Cameras { now: camera(0), earlier: (frame > 0).then(|| camera(0)), jitter: [0.0; 2] };
                let heap = Heap::new(&card.device, denoiser.passes.mirror).unwrap();
                card.run(|cmd| unsafe { denoiser.record(&mut held(&denoiser.running), cmd, &heap, &scene.inputs(), &cameras) }).unwrap();
                let got = card.read(&scene.reflections, WRITE);
                if mirror {
                    for y in 280..320 {
                        let at = y * SIZE[0] as usize * 4;
                        assert_eq!(&got[at..at + ROUGH_START], &raw[at..at + ROUGH_START], "peak {peak}, frame {frame}, row {y}");
                    }
                }
                results.push(got);
            }
        }
        results
    };
    // The most a byte of the rough part differs, and how many do. AMD's filter need not answer the same twice, so the
    // switch may change it no more than a second run without it does.
    let apart = |a: &[Vec<u8>], b: &[Vec<u8>]| {
        let row = SIZE[0] as usize * 4;
        a.iter().zip(b).flat_map(|(a, b)| a.chunks_exact(row).zip(b.chunks_exact(row)))
            .flat_map(|(a, b)| a[ROUGH_START..].iter().zip(&b[ROUGH_START..]))
            .filter(|(a, b)| a != b)
            .count()
    };
    let off = run(false);
    let again = apart(&off, &run(false));
    let switched = apart(&off, &run(true));
    println!("rough bytes apart: {again} without the switch, {switched} with it");
    assert!(switched <= again + again / 4, "{switched} bytes changed, {again} on their own");
}

/// Writes AMD's debug view of each way of moving, as raw halves, to `LARP_TEST_OUT`.
#[test]
#[ignore = "needs AMD's runtime in LARP_FSR_PATH"]
fn amd_s_debug_view_on_the_card() {
    let Some(out) = std::env::var_os("LARP_TEST_OUT") else { return };
    let card = Card::new();
    let scene = Scene::new(&card);
    for (name, steps) in [("forwards", [0.0, STEP, 0.0]), ("turn", [0.0, 0.0, 0.004]), ("sideways", [0.1, 0.0, 0.0])] {
        STEPS.set(steps);
        let denoiser = Denoiser::with(&card.device, SIZE, true, true).unwrap();
        for frame in 0..12 {
            scene.fill(&card, frame);
            let cameras = Cameras { now: camera(frame), earlier: (frame != 0).then(|| camera(frame - 1)), jitter: [0.0; 2] };
            let heap = Heap::new(&card.device, denoiser.passes.mirror).unwrap();
            card.run(|cmd| unsafe { denoiser.record(&mut held(&denoiser.running), cmd, &heap, &scene.inputs(), &cameras) }).unwrap();
        }
        let texels = card.read(denoiser.textures.debug.as_ref().unwrap(), WRITE);
        std::fs::write(std::path::Path::new(&out).join(format!("{name}.raw")), texels).unwrap();
    }
}

#[test]
fn a_new_denoiser_waits_for_the_one_before_it_and_not_forever() {
    use std::time::Duration;
    let there = Arc::new(());
    let seen = Arc::downgrade(&there);
    assert!(!gone(&seen, Duration::from_millis(5)));
    let holder = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        drop(there);
    });
    assert!(gone(&seen, Duration::from_secs(10)));
    holder.join().unwrap();
}

/// The debug view's pass binds a null stencil: with the first plane named, the
/// software device is removed as the card's was.
#[test]
fn views_with_nothing_bound_do_not_remove_the_device() {
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};
    assert_eq!(unbound_plane(DXGI_FORMAT_X32_TYPELESS_G8X24_UINT), 1);
    assert_eq!(unbound_plane(DXGI_FORMAT_X24_TYPELESS_G8_UINT), 1);
    assert_eq!(unbound_plane(COLOUR), 0);
    // SAFETY: plain creations on the software adapter.
    let device = unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
        let adapter: IDXGIAdapter = factory.EnumWarpAdapter().unwrap();
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).expect("a software D3D12 device");
        device.unwrap()
    };
    // Not one of the pool's, which are the card's.
    let desc = D3D12_DESCRIPTOR_HEAP_DESC {
        Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
        NumDescriptors: VIEWS as u32,
        Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
        NodeMask: 0,
    };
    let nothing = [COLOUR, DXGI_FORMAT_X32_TYPELESS_G8X24_UINT, DXGI_FORMAT_R32_UINT].map(|format| (None, format));
    // SAFETY: a heap of the test's own, and room in it.
    unsafe {
        let heap: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&desc).unwrap();
        put_views(&device, &heap, 0, &nothing, &[]);
        device.GetDeviceRemovedReason().expect("the device lives");
    }
}
