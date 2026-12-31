//! HNTR: the launcher's full benchmark on this engine. It flies the seven scenes of the Direct3D 12 engine from the very
//! same file (`apps/larp/src/bench_route/hntr_completo_v1.route`): cameras, hours, weather, crowds and explosions.
//!
//! `HNTR_BENCH_RESULT=<folder>` turns it on, over `--bench flight`. The flight does the loading, the camera and the end;
//! this module says where the camera is, sets each scene's conditions and writes what was measured into that folder:
//! `estado.json` while it runs, `cuadros.csv` and `medida.json` at the end. HNTR's launcher makes its result of them.
//! The figures are worked out as in `apps/larp/src/bench_route/result.rs`: only frames the title rendered count.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use pengvin_probe::Mutex;
use pengvin_vk::frame;
use serde_json::{Value, json};

use super::flight::{Area, Pose, Waypoint};
use super::{World as _, call, f, lock, vector};
use crate::script_hook::{Native, Natives};

const ROUTE: &str = include_str!("../../../../../apps/larp/src/bench_route/hntr_completo_v1.route");
/// Where the player waits: the first place of `config/routes/streets.txt`. The camera carries the streaming.
const PLAYER: [f32; 3] = [-652.87, -182.82, 2.39];
/// The other engine also waits, up to 10 s, until loading goes quiet: about this much more in its runs.
const LOADS: f32 = 2.0;
/// Longest wait for the first scene.
const LOADING: Duration = Duration::from_secs(300);
const EXPLOSIONS: [(&str, u64); 7] =
    [("car", 5), ("petrol", 7), ("gas", 15), ("motorbike", 35), ("rocket", 38), ("tanker", 39), ("truck", 45)];

#[derive(Debug, Default)]
struct Zone {
    name: String,
    seconds: f32,
    settle: f32,
    clock: Vec<(f32, u32, u32)>,
    weather: Vec<(f32, u32)>,
    people: Vec<(f32, f32)>,
    traffic: Vec<(f32, f32)>,
    explosions: Vec<(f32, u64, [f32; 3])>,
    /// Seconds, x, y, z, pitch and yaw.
    points: Vec<[f32; 6]>,
}

#[derive(Debug)]
struct Route {
    fov: f32,
    zones: Vec<Zone>,
}

fn parse(text: &str) -> Option<Route> {
    let mut route = Route { fov: 50.0, zones: Vec::new() };
    let mut settle = 3.0;
    for line in text.lines() {
        let mut words = line.split('#').next()?.split_whitespace();
        let Some(key) = words.next() else { continue };
        let rest: Vec<&str> = words.collect();
        let v: Vec<f32> = rest.iter().filter_map(|w| w.parse().ok()).collect();
        if key == "zone" {
            route.zones.push(Zone { name: (*rest.first()?).to_owned(), seconds: *v.last()?, settle, ..Zone::default() });
            continue;
        }
        let Some(zone) = route.zones.last_mut() else {
            match key {
                "fov" => route.fov = *v.first()?,
                "settle" => settle = *v.first()?,
                "route" | "start" => {}
                _ => return None,
            }
            continue;
        };
        // One value holds from the start of the scene; with two, the first says when.
        let timed = || match v[..] {
            [value] => Some((0.0, value)),
            [at, value] => Some((at, value)),
            _ => None,
        };
        match key {
            "settle" => zone.settle = *v.first()?,
            "clock" => zone.clock.push(match v[..] {
                [h] => (0.0, h as u32, 0),
                [at, h] => (at, h as u32, 0),
                [h, m, _] => (0.0, h as u32, m as u32),
                [at, h, m, _] => (at, h as u32, m as u32),
                _ => return None,
            }),
            "weather" => zone.weather.push((
                if rest.len() > 1 { *v.first()? } else { 0.0 },
                super::downtown::joaat(rest.last()?.to_ascii_lowercase().as_bytes()),
            )),
            "people" => zone.people.push(timed()?),
            "traffic" => zone.traffic.push(timed()?),
            "explosion" => {
                let kind = EXPLOSIONS.iter().find(|(name, _)| rest.get(1) == Some(name))?.1;
                let [at, x, y, z] = v[..] else { return None };
                zone.explosions.push((at, kind, [x, y, z]));
            }
            "point" => zone.points.push(v.try_into().ok()?),
            _ => return None,
        }
    }
    (!route.zones.is_empty() && route.zones.iter().all(|z| z.points.len() > 1 && z.seconds > 0.0)).then_some(route)
}

fn label(name: &str) -> &str {
    match name {
        "costa_amanecer" => "Costa al amanecer",
        "campo_niebla" => "Campo con niebla",
        "multitud_mediodia" => "Multitud al mediodía",
        "multitud_noche_lluvia" => "Multitud bajo la lluvia nocturna",
        "espejos_tormenta" => "Espejos en la tormenta",
        "interior" => "Interior",
        "persecucion" => "Persecución",
        _ => name,
    }
}

// The camera's path, as `sample_path` of the other engine has it: straight between points, its angles eased.

fn turn(a: f32, b: f32) -> f32 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}

const PITCH: usize = 4;
const YAW: usize = 5;

/// The angle at point `i`, counted on from the one before it, so that a turn never goes the long way round.
fn step(points: &[[f32; 6]], col: usize, i: usize) -> f32 {
    let (a, b) = (points[i - 1][col], points[i][col]);
    if col == YAW { turn(a, b) } else { b - a }
}

fn slope(points: &[[f32; 6]], col: usize, k: usize) -> f32 {
    if k == 0 || k + 1 >= points.len() {
        return 0.0;
    }
    let (h0, h1) = (points[k][0] - points[k - 1][0], points[k + 1][0] - points[k][0]);
    if h0 <= 0.0 || h1 <= 0.0 {
        return 0.0;
    }
    let (d0, d1) = (step(points, col, k) / h0, step(points, col, k + 1) / h1);
    if d0 * d1 <= 0.0 {
        return 0.0;
    }
    let (w0, w1) = (2.0 * h1 + h0, h1 + 2.0 * h0);
    (w0 + w1) / (w0 / d0 + w1 / d1)
}

fn sample(points: &[[f32; 6]], t: f32) -> Pose {
    let i = points.partition_point(|p| p[0] <= t).clamp(1, points.len() - 1);
    let (a, b) = (&points[i - 1], &points[i]);
    let span = b[0] - a[0];
    let k = if span > 0.0 { ((t - a[0]) / span).clamp(0.0, 1.0) } else { 1.0 };
    let angle = |col: usize| {
        let (m0, m1) = (slope(points, col, i - 1) * span, slope(points, col, i) * span);
        let (k2, k3) = (k * k, k * k * k);
        a[col] + (3.0 * k2 - 2.0 * k3) * step(points, col, i) + (k3 - 2.0 * k2 + k) * m0 + (k3 - k2) * m1
    };
    let moving = (t >= 0.0 && span > 0.0 && k < 1.0).then_some(span);
    Pose {
        at: std::array::from_fn(|n| a[n + 1] + (b[n + 1] - a[n + 1]) * k),
        heading: angle(YAW),
        pitch: angle(PITCH),
        velocity: std::array::from_fn(|n| moving.map_or(0.0, |span| (b[n + 1] - a[n + 1]) / span)),
    }
}

/// What the last of `events` up to `t` asks for.
fn last_at(events: &[(f32, f32)], t: f32) -> Option<f32> {
    events.iter().take_while(|e| e.0 <= t).last().map(|e| e.1)
}

struct Run {
    route: Route,
    tell: mpsc::Sender<Event>,
    zone: Option<usize>,
    flying: bool,
    since: Instant,
    filled: bool,
    cap: f32,
    clocks: usize,
    weathers: usize,
    blasts: usize,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);

fn folder() -> Option<PathBuf> {
    std::env::var_os("HNTR_BENCH_RESULT").filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| folder().is_some())
}

pub(super) fn fov() -> Option<f32> {
    lock(&RUN).as_ref().map(|run| run.route.fov)
}

/// The scenes as areas of a flight, each held while it loads; starts the thread that writes what is measured.
pub(super) fn areas() -> Option<Vec<Area>> {
    let dir = folder()?;
    let Some(route) = parse(ROUTE) else {
        tracing::error!("HNTR benchmark: its route cannot be read");
        return None;
    };
    let areas = route.zones.iter().enumerate().map(|(i, zone)| {
        let at = |t: f32, seconds: f32| {
            let p = sample(&zone.points, t);
            Waypoint { name: zone.name.clone(), at: p.at, heading: p.heading, pitch: p.pitch, seconds }
        };
        Area {
            name: Some(zone.name.clone()),
            route: vec![at(0.0, zone.settle + LOADS), at(zone.seconds, zone.seconds)],
            player: (i == 0).then_some(PLAYER),
        }
    });
    let areas = areas.collect();
    let scenes = route.zones.iter().map(|z| Scene::new(label(&z.name), z.seconds)).collect();
    let (tell, told) = mpsc::channel();
    if let Err(why) = std::thread::Builder::new().name("hntr benchmark".into()).spawn(move || Report::new(dir, scenes).run(&told)) {
        tracing::error!(%why, "HNTR benchmark: its thread did not start");
        return None;
    }
    *lock(&RUN) = Some(Run {
        route, tell, zone: None, flying: false, since: Instant::now(), filled: false, cap: 1.0, clocks: 0, weathers: 0, blasts: 0,
    });
    Some(areas)
}

/// The camera `t` seconds into scene `k`; below 0 the scene still loads.
pub(super) fn pose(k: usize, t: f32) -> Option<Pose> {
    let run = lock(&RUN);
    Some(sample(&run.as_ref()?.route.zones.get(k)?.points, t))
}

/// Every frame of the title, `t` seconds into scene `k`.
pub(super) fn tick(n: &Natives<'_>, k: usize, t: f32) {
    let mut run = lock(&RUN);
    let Some(run) = run.as_mut() else { return };
    let now = frame::monotonic_ns();
    if run.zone != Some(k) {
        (run.zone, run.flying, run.filled, run.since) = (Some(k), false, false, Instant::now());
        (run.clocks, run.weathers, run.blasts) = (0, 0, 0);
        let _ = run.tell.send(Event::Scene { k, flying: false, at_ns: now });
    }
    let zone = &run.route.zones[k];
    let at = t.max(0.0);
    while let Some(&(when, h, m)) = zone.clock.get(run.clocks) && when <= at {
        n.set_clock(h, m);
        run.clocks += 1;
    }
    while let Some(&(when, hash)) = zone.weather.get(run.weathers) && when <= at {
        // Held at once. The other engine hands it to the title's schedule, but the flight has held a sunny day by now
        // (`benchmark_conditions`), and that one would stay.
        n.set_weather(hash);
        run.weathers += 1;
    }
    let (people, traffic) = (last_at(&zone.people, at), last_at(&zone.traffic, at));
    let cap = traffic.unwrap_or(1.0).max(1.0);
    if cap != run.cap {
        run.cap = cap;
        call(n, Native::SetVehicleDensityCap, &[f(cap)], 0);
    }
    if let Some(times) = people {
        call(n, Native::SetPedDensityThisFrame, &[f(times)], 0);
    }
    if let Some(times) = traffic {
        call(n, Native::SetVehicleDensityThisFrame, &[f(times)], 0);
        call(n, Native::SetVehicleDensityOnRoadsThisFrame, &[f(times)], 0);
    }
    // Once the camera, and the streaming with it, has been there for a moment.
    if !run.filled && run.since.elapsed() > Duration::from_secs(1) && (people.is_some() || traffic.is_some()) {
        run.filled = true;
        call(n, Native::FillPedPopulation, &[], 0);
        call(n, Native::FillVehiclePopulation, &[], 0);
    }
    if t < 0.0 {
        return;
    }
    while let Some(&(when, kind, place)) = zone.explosions.get(run.blasts) && when <= t {
        let [xy, z] = vector(place);
        // Full damage, heard and seen, and no shake: the camera goes the same way every time.
        call(n, Native::AddExplosion, &[xy, z, kind, f(1.0), 1, 0, f(0.0)], 0);
        run.blasts += 1;
    }
    if !run.flying {
        run.flying = true;
        let _ = run.tell.send(Event::Scene { k, flying: true, at_ns: now });
    }
    let _ = run.tell.send(Event::Tick { t, focused: pengvin_win32::window::focused() });
}

/// The route ended; returns once the files are written, as the process may end right after.
pub(super) fn finish(lost: Option<&str>) {
    let Some(run) = lock(&RUN).take() else { return };
    let (done, written) = mpsc::channel();
    let why = lost.map(|why| format!("El recorrido se interrumpió: {why}"));
    if run.tell.send(Event::End { why, done }).is_ok() {
        let _ = written.recv_timeout(Duration::from_secs(10));
    }
}

enum Event {
    Scene { k: usize, flying: bool, at_ns: u64 },
    Tick { t: f32, focused: bool },
    End { why: Option<String>, done: mpsc::Sender<()> },
}

struct Scene {
    name: String,
    seconds: f32,
    ms: Vec<f32>,
    shown: u64,
    /// The card's load, the processor's (both percent), and card memory and RAM in MB.
    readings: Vec<[Option<f64>; 4]>,
}

impl Scene {
    fn new(name: &str, seconds: f32) -> Self {
        Self { name: name.to_owned(), seconds, ms: Vec::new(), shown: 0, readings: Vec::new() }
    }

    fn stats(&self) -> Value {
        let mut sorted = self.ms.clone();
        sorted.sort_by(f32::total_cmp);
        let n = sorted.len();
        let total: f64 = sorted.iter().map(|&ms| f64::from(ms)).sum();
        // FPS over the slowest `n / part` frames.
        let low = |part: usize| {
            let count = (n / part).max(1).min(n);
            let slow: f64 = sorted[n - count..].iter().map(|&ms| f64::from(ms)).sum();
            if slow > 0.0 { count as f64 * 1000.0 / slow } else { 0.0 }
        };
        let mean = |i: usize| {
            let values: Vec<f64> = self.readings.iter().filter_map(|r| r[i]).collect();
            (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
        };
        json!({
            "nombre": self.name, "cuadros": n,
            "media_fps": if total > 0.0 { n as f64 * 1000.0 / total } else { 0.0 },
            "bajo1_fps": low(100), "bajo01_fps": low(1000),
            "peor_ms": sorted.last().copied().unwrap_or(0.0),
            "p99_ms": sorted.get(n.saturating_sub(1).saturating_sub(n / 100)).copied().unwrap_or(0.0),
            "por_encima_28_57_pct": 100.0 * sorted.iter().filter(|&&ms| ms > 28.57).count() as f64 / n.max(1) as f64,
            "mostrados_fps": (self.shown > 0 && total > 0.0).then(|| self.shown as f64 * 1000.0 / total),
            "gpu_pct": mean(0), "cpu_pct": mean(1), "vram_mb": mean(2), "ram_mb": mean(3),
        })
    }
}

/// How busy the PC's processor was since the last call, in percent.
#[cfg(windows)]
fn processor(last: &mut Option<[u64; 2]>) -> Option<f64> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    }
    let (mut idle, mut kernel, mut user) = (0u64, 0u64, 0u64);
    // SAFETY: three live places of a FILETIME's size and layout (two little-endian halves).
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    // The kernel's time counts the idle time in.
    let now = [idle, kernel + user];
    let [idle, total] = last.replace(now).map(|old| [now[0] - old[0], now[1] - old[1]])?;
    (total > 0).then(|| 100.0 * (1.0 - idle as f64 / total as f64))
}

#[cfg(not(windows))]
fn processor(_last: &mut Option<[u64; 2]>) -> Option<f64> {
    None
}

struct Report {
    dir: PathBuf,
    scenes: Vec<Scene>,
    frames: String,
    current: Option<usize>,
    flying: bool,
    from_ns: u64,
    previous: Option<(u64, u64)>,
    progress: f32,
    error: Option<String>,
    began: Instant,
    began_ns: u64,
}

/// Whole or not at all: the launcher reads it meanwhile.
fn write(path: &Path, value: &Value) {
    let new = path.with_extension("nuevo");
    let done = fs::File::create(&new).and_then(|mut file| file.write_all(value.to_string().as_bytes()));
    // A reader in the way holds the old one for a moment.
    if done.is_err() || !(0..20).any(|_| fs::rename(&new, path).is_ok() || { std::thread::sleep(Duration::from_millis(10)); false }) {
        tracing::warn!(path = %path.display(), "HNTR benchmark: not written");
    }
}

impl Report {
    fn new(dir: PathBuf, scenes: Vec<Scene>) -> Self {
        Self {
            dir, scenes, frames: "escena,ms_desde_inicio,ms_cuadro\n".into(), current: None, flying: false, from_ns: 0,
            previous: None, progress: 0.0, error: None, began: Instant::now(), began_ns: frame::monotonic_ns(),
        }
    }

    fn status(&self, ended: bool) {
        let phase = match (ended, &self.error, self.flying) {
            (true, Some(_), _) => "error",
            (true, None, _) => "terminada",
            (_, _, true) => "escena",
            _ => "cargando",
        };
        write(&self.dir.join("estado.json"), &json!({
            "fase": phase, "escena": self.current.map_or(0, |k| k + 1), "escenas": self.scenes.len(),
            "nombre": self.current.map_or("", |k| &self.scenes[k].name), "avance": self.progress, "error": self.error,
        }));
    }

    /// Whether the route goes on.
    fn event(&mut self, event: Event) -> Option<mpsc::Sender<()>> {
        match event {
            Event::Scene { k, flying, at_ns } => {
                (self.current, self.flying, self.from_ns, self.previous) = (Some(k), flying, at_ns, None);
                self.progress = k as f32 / self.scenes.len() as f32;
            }
            Event::Tick { t, focused } => {
                if let Some(k) = self.current {
                    self.progress = (k as f32 + (t / self.scenes[k].seconds).clamp(0.0, 1.0)) / self.scenes.len() as f32;
                }
                if !focused {
                    self.error.get_or_insert_with(|| "La ventana perdió el foco durante la medida".into());
                }
            }
            Event::End { why, done } => {
                self.error = why.or(self.error.take());
                return Some(done);
            }
        }
        None
    }

    /// A frame the title rendered was presented; the generated ones are only in the count of frames shown.
    fn frame(&mut self, at_ns: u64) {
        let Some(k) = self.current.filter(|_| self.flying && at_ns >= self.from_ns) else { return };
        let shown = pengvin_vk::upscaler::hntr_shown();
        let Some((last, count)) = self.previous.replace((at_ns, shown)) else { return };
        let ms = at_ns.saturating_sub(last) as f32 / 1e6;
        if ms > 0.0 {
            let scene = &mut self.scenes[k];
            scene.ms.push(ms);
            scene.shown += shown.saturating_sub(count);
            let since = at_ns.saturating_sub(self.began_ns) as f64 / 1e6;
            self.frames.push_str(&format!("{},{since:.6},{ms:.6}\n", k + 1));
        }
    }

    fn end(&mut self) {
        if self.scenes.iter().any(|scene| scene.ms.is_empty()) {
            self.error.get_or_insert_with(|| "Escena sin cuadros medidos".into());
        } else if self.error.is_none() {
            self.progress = 1.0;
        }
        let mut all = Scene::new("Total", 0.0);
        for scene in &self.scenes {
            all.ms.extend(&scene.ms);
            all.shown += scene.shown;
            all.readings.extend(&scene.readings);
        }
        let (render, output) = pengvin_vk::hud::hntr_sizes();
        let size = |(w, h): (u32, u32)| format!("{w}x{h}");
        if let Err(why) = fs::write(self.dir.join("cuadros.csv"), &self.frames) {
            tracing::error!(%why, "HNTR benchmark: the frames were not written");
            self.error.get_or_insert_with(|| "No se pudieron escribir los resultados".into());
        }
        write(&self.dir.join("medida.json"), &json!({
            "valida": self.error.is_none(), "motivo": self.error, "duracion_s": self.began.elapsed().as_secs_f64(),
            "resolucion_interna": size(render), "resolucion_salida": size(output),
            "total": all.stats(), "escenas": self.scenes.iter().map(Scene::stats).collect::<Vec<_>>(),
        }));
        self.status(true);
    }

    fn run(mut self, told: &mpsc::Receiver<Event>) {
        let presents = frame::PRESENTS.subscribe(4096);
        let mut second = Instant::now();
        let mut load = None;
        self.status(false);
        loop {
            let present = presents.recv_timeout(Duration::from_millis(50));
            // First what the script said: a cut to another scene comes before the frame that shows it.
            while let Ok(event) = told.try_recv() {
                if let Some(done) = self.event(event) {
                    self.end();
                    let _ = done.send(());
                    return;
                }
            }
            match present {
                Ok(present) if present.accepted => self.frame(present.at_ns),
                Err(RecvTimeoutError::Disconnected) => {
                    self.error.get_or_insert_with(|| "Se perdieron cuadros durante la medida".into());
                    std::thread::sleep(Duration::from_millis(50));
                }
                _ => {}
            }
            if second.elapsed() >= Duration::from_secs(1) {
                second = Instant::now();
                let cpu = processor(&mut load);
                if let Some(k) = self.current.filter(|_| self.flying) {
                    let [card, vram, ram] = pengvin_vk::hud::hntr_readings();
                    self.scenes[k].readings.push([card, cpu, vram, ram]);
                }
                self.status(false);
                if self.current.is_none() && self.began.elapsed() > LOADING {
                    self.error = Some("El juego no llegó a la primera escena".into());
                    self.end();
                    pengvin_win32::psm::end_title("HNTR benchmark: the first scene was not reached");
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_engines_route_is_read_whole() {
        let route = parse(ROUTE).expect("the route");
        assert_eq!((route.zones.len(), route.fov), (7, 50.0));
        assert!(route.zones.iter().all(|z| !z.clock.is_empty() && !z.weather.is_empty() && label(&z.name) != z.name));
        let chase = &route.zones[6];
        assert_eq!((chase.seconds, chase.explosions.len(), chase.clock.len(), chase.weather.len()), (194.4, 14, 3, 2));
        assert_eq!((chase.clock[1], chase.settle, route.zones[2].settle), ((109.0, 19, 30), 5.0, 8.0));
        assert_eq!(chase.weather[1], (128.0, super::super::downtown::joaat(b"rain")));
    }

    #[test]
    fn the_camera_passes_through_its_points_and_turns_the_short_way() {
        let points = [[0.0, 0.0, 0.0, 0.0, -5.0, 170.0], [2.0, 10.0, 0.0, 0.0, -5.0, -170.0], [4.0, 20.0, 0.0, 0.0, 0.0, -160.0]];
        let half = sample(&points, 1.0);
        assert!((half.at[0] - 5.0).abs() < 1e-4 && (half.velocity[0] - 5.0).abs() < 1e-4);
        assert!((170.0..=190.0).contains(&half.heading), "{}", half.heading);
        assert!((sample(&points, 2.0).pitch + 5.0).abs() < 1e-4);
        assert_eq!(sample(&points, -3.0).velocity, [0.0; 3]);
    }

    #[test]
    fn lows_are_those_of_the_slowest_frames() {
        let mut scene = Scene::new("x", 1.0);
        scene.ms = [vec![10.0; 1980], vec![30.0; 18], vec![40.0, 60.0]].concat();
        let stats = scene.stats();
        assert!((stats["bajo1_fps"].as_f64().unwrap() - 20_000.0 / 640.0).abs() < 1e-3);
        assert_eq!((stats["bajo01_fps"].as_f64(), stats["peor_ms"].as_f64(), stats["p99_ms"].as_f64()), (Some(20.0), Some(60.0), Some(10.0)));
        assert!(stats["mostrados_fps"].is_null() && stats["gpu_pct"].is_null());
        assert_eq!(Scene::new("", 1.0).stats()["cuadros"], 0);
    }
}
