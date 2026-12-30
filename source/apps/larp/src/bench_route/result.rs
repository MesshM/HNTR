//! Route reports. The present and script threads never wait for disk I/O.
use larp_gpu::overlay::perf;
use larp_hle::settings::lmb_config;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

enum Event {
    Scene(usize, bool),
    Progress(f32),
    Frame(Instant, u64),
    LostFocus,
    Finish(Option<&'static str>),
}

static EVENTS: OnceLock<mpsc::Sender<Event>> = OnceLock::new();

fn send(event: Event) {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.send(event);
    }
}

pub(super) fn scene(zone: usize, flying: bool) {
    send(Event::Scene(zone, flying));
    if flying && !larp_gpu::frame::window_focused() {
        send(Event::LostFocus);
    }
}

pub(super) fn progress(seconds: f32) {
    send(Event::Progress(seconds));
}

pub(super) fn finish(error: Option<&'static str>) {
    if EVENTS.get().is_some() {
        send(Event::Finish(error));
    } else if super::boot::requested() {
        larp_hle::modules::lifecycle::finish_benchmark();
    }
}

fn label(name: &str) -> String {
    if name.contains(['/', '\\', ':']) {
        return String::new();
    }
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
    .into()
}

fn utc() -> String {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    // SAFETY: t is writable for the duration of the call.
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTime(&mut t) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

fn equipment() -> Value {
    let (card, version) = crate::advisor::detected_gpu().unwrap_or_default();
    let mut brand = Vec::new();
    for leaf in 0x80000002..=0x80000004 {
        let r = std::arch::x86_64::__cpuid(leaf);
        for word in [r.eax, r.ebx, r.ecx, r.edx] {
            brand.extend(word.to_le_bytes());
        }
    }
    json!({"grafica":card, "controlador":version.unwrap_or_default(),
        "procesador":String::from_utf8_lossy(&brand).trim_matches('\0').trim(),
        "ram_mb":perf::physical_ram_mb()})
}

fn settings() -> Value {
    let sizes = perf::bench_sizes();
    let output = sizes
        .map(|s| s.1)
        .or_else(|| larp_hle::settings::effective_resolution().map(|(w, h)| [w, h]));
    let resolution = |[w, h]: [u32; 2]| format!("{w}x{h}");
    let tier = lmb_config::active_path()
        .and_then(|p| lmb_config::LmbDocument::load_file(&p).ok())
        .and_then(|doc| doc.get_str("graphics", "rt_quality"))
        .unwrap_or_default();
    let generation = larp_gpu::framegen::running()
        .map(|g| format!("{} {}x", g.name(), 1 + larp_gpu::framegen::generated_each()));
    json!({"resolucion_salida":output.map(resolution).unwrap_or_default(),
        "resolucion_interna":sizes.map(|s|resolution(s.0)).unwrap_or_default(),
        "escalador":larp_gpu::upscaling::active_upscaler_label(),
        "generacion":generation.unwrap_or_else(||"off".into()),"rt_quality":label(&tier),
        "ray_regeneration":larp_gpu::denoiser::denoising(),"hdr":larp_gpu::hdr::hdr_enabled()})
}

#[derive(Default)]
struct Samples {
    ms: Vec<f32>,
    shown: u64,
    readings: Vec<[Option<f64>; 4]>,
}

impl Samples {
    fn stats(&self, name: &str) -> Value {
        let mut sorted = self.ms.clone();
        sorted.sort_by(f32::total_cmp);
        let n = sorted.len();
        let k = (n / 1000).max(1).min(n);
        let slow = sorted[n - k..].iter().map(|&v| f64::from(v)).sum::<f64>();
        let elapsed = sorted.iter().map(|&v| f64::from(v)).sum::<f64>();
        let (avg, low, worst, _, p99) = super::sorted_frame_numbers(&sorted, elapsed as f32);
        let seconds = elapsed / 1000.;
        let mean = |i: usize| {
            let values = self.readings.iter().filter_map(|v| v[i]);
            let (sum, count) = values.fold((0., 0usize), |(s, n), v| (s + v, n + 1));
            (count > 0).then(|| sum / count as f64)
        };
        let above = sorted.iter().filter(|&&ms| ms > 28.57).count();
        json!({"nombre":name,"media_fps":avg,"bajo1_fps":low,
            "bajo01_fps":if slow>0. { k as f64*1000./slow } else {0.},
            "peor_ms":worst,"p99_ms":p99,"cuadros":n,
            "mostrados_fps":(self.shown>0 && seconds>0.).then(||self.shown as f64/seconds),
            "gpu_pct":mean(0),"cpu_pct":mean(1),"vram_mb":mean(2),"ram_mb":mean(3),
            "por_encima_28_57_pct":100.*above as f64/n.max(1) as f64})
    }
}

struct Report {
    dir: PathBuf,
    csv: BufWriter<File>,
    route: String,
    scenes: Vec<(String, f32, Samples)>,
    index: Option<usize>,
    flying: bool,
    progress: f32,
    previous: Option<(Instant, u64)>,
    start: Instant,
    utc: String,
    error: Option<&'static str>,
}

/// Whoever reads the old file keeps it from being replaced for a moment.
fn atomic(path: &Path, value: &Value, tries: u32) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    let mut left = tries;
    loop {
        match lmb_config::write_atomic_bytes(path, &bytes) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && left > 1 => {
                left -= 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            done => return done,
        }
    }
}

/// Longest wait for the first scene when nobody attends.
const LOADING: Duration = Duration::from_secs(300);

const CANCELLED: &str = "Prueba cancelada por el usuario";

impl Report {
    fn new(dir: PathBuf, route: &super::Route) -> io::Result<Self> {
        fs::create_dir_all(&dir)?;
        let mut csv = BufWriter::new(File::create(dir.join("cuadros.csv"))?);
        writeln!(csv, "escena,ms_desde_inicio,ms_cuadro")?;
        csv.flush()?;
        let report = Self {
            dir,
            csv,
            route: label(&route.name),
            scenes: route
                .zones
                .iter()
                .map(|z| (label(&z.name), z.seconds, Samples::default()))
                .collect(),
            index: None,
            flying: false,
            progress: 0.,
            previous: None,
            start: Instant::now(),
            utc: utc(),
            error: None,
        };
        report.status(false)?;
        Ok(report)
    }

    fn status(&self, done: bool) -> io::Result<()> {
        let phase = match (done, self.error, self.flying) {
            (true, Some(_), _) => "error",
            (true, None, _) => "terminada",
            (_, _, true) => "escena",
            _ => "cargando",
        };
        let index = self.index.map_or(0, |i| i + 1);
        let name = self.index.map_or("", |i| self.scenes[i].0.as_str());
        let written = atomic(
            &self.dir.join("estado.json"),
            &json!({"fase":phase,"escena":index,
            "escenas":self.scenes.len(),"nombre":name,"avance":self.progress,"error":self.error}),
            if done { 100 } else { 3 },
        );
        match written {
            // The next second says it again: a reader in the way must not end the measurement.
            Err(error) if !done && error.kind() == io::ErrorKind::PermissionDenied => Ok(()),
            result => result,
        }
    }

    fn event(&mut self, event: Event) -> io::Result<bool> {
        match event {
            Event::Scene(i, flying) => {
                self.previous = None;
                self.index = Some(i);
                self.flying = flying;
                self.progress = i as f32 / self.scenes.len() as f32;
                self.csv.flush()?;
                self.status(false)?;
            }
            Event::Progress(t) => {
                if let Some(i) = self.index {
                    self.progress = (i as f32 + (t / self.scenes[i].1).clamp(0., 1.))
                        / self.scenes.len() as f32;
                }
            }
            Event::Frame(now, shown) if self.flying => {
                if let Some((last, count)) = self.previous.replace((now, shown)) {
                    let ms = now.saturating_duration_since(last).as_secs_f32() * 1000.;
                    if ms > 0. {
                        let i = self.index.unwrap();
                        let samples = &mut self.scenes[i].2;
                        samples.ms.push(ms);
                        samples.shown += shown.saturating_sub(count);
                        writeln!(
                            self.csv,
                            "{},{:.6},{ms:.6}",
                            i + 1,
                            now.duration_since(self.start).as_secs_f64() * 1000.
                        )?;
                    }
                }
            }
            Event::LostFocus if self.flying && self.error.is_none() => {
                self.error = Some("La ventana perdió el foco durante la medida");
                self.status(false)?;
            }
            Event::Finish(error) => {
                self.error = error.or(self.error);
                if error.is_none() {
                    self.progress = 1.;
                }
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }

    fn cancelled(&mut self) -> bool {
        if self.dir.join("cancelar").exists() {
            self.error = Some(CANCELLED);
            return true;
        }
        false
    }

    fn complete(&mut self, equipment: Value, settings: Value) -> io::Result<()> {
        self.csv.flush()?;
        let mut total = Samples::default();
        let mut scenes = Vec::new();
        for (name, _, samples) in &self.scenes {
            if samples.ms.is_empty() {
                self.error.get_or_insert("Escena sin cuadros medidos");
            }
            scenes.push(samples.stats(name));
            total.ms.extend_from_slice(&samples.ms);
            total.shown += samples.shown;
            total.readings.extend_from_slice(&samples.readings);
        }
        let value = json!({"version_formato":1,"ruta":self.route,"version_hntr":perf::HNTR_VERSION,
            "valida":self.error.is_none(),"motivo":self.error,"inicio":self.utc,
            "duracion_s":self.start.elapsed().as_secs_f64(),"equipo":equipment,"ajustes":settings,
            "total":total.stats("Total"),"escenas":scenes});
        atomic(&self.dir.join("resultado.json"), &value, 100)?;
        self.status(true)
    }

    fn run(&mut self, rx: mpsc::Receiver<Event>) -> io::Result<()> {
        let mut sampler = perf::BenchSampler::default();
        let mut refresh = Instant::now();
        let mut poll = refresh;
        loop {
            let now = Instant::now();
            if now >= poll {
                if self.cancelled() {
                    break;
                }
                if super::boot::requested() && self.index.is_none() && self.start.elapsed() > LOADING {
                    self.error = Some("El juego no llegó a la primera escena");
                    break;
                }
                poll = now + Duration::from_millis(100);
            }
            if now >= refresh {
                if self.flying
                    && let Some(i) = self.index
                {
                    self.scenes[i].2.readings.push(sampler.sample());
                }
                self.csv.flush()?;
                self.status(false)?;
                refresh = now + Duration::from_secs(1);
            }
            if let Ok(event) = rx.recv_timeout(poll.saturating_duration_since(Instant::now()))
                && self.event(event)?
            {
                self.cancelled();
                break;
            }
        }
        self.complete(equipment(), settings())
    }
}

pub(super) fn start(route: &super::Route) -> io::Result<()> {
    let Some(dir) = std::env::var_os("LARP_BENCH_RESULT").filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    let mut report = Report::new(dir.into(), route)?;
    let (tx, rx) = mpsc::channel();
    EVENTS
        .set(tx)
        .map_err(|_| io::Error::other("benchmark already started"))?;
    let _ = larp_gpu::frame::BENCH_FOCUS_LOST.set(|| send(Event::LostFocus));
    std::thread::Builder::new()
        .name("hntr-bench".into())
        .spawn(move || {
            perf::record_title_frames(|at, count| send(Event::Frame(at, count)));
            tracing::info!("bench_route: results active");
            let outcome = report.run(rx);
            let cancelled = report.error == Some(CANCELLED);
            perf::stop_recording();
            if let Err(error) = outcome {
                tracing::error!(%error,"bench_route: writing results failed");
                report.error = Some("No se pudieron escribir los resultados");
                let _ = report.status(true);
            }
            if super::boot::requested() || cancelled {
                larp_hle::modules::lifecycle::finish_benchmark();
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lows_use_the_elapsed_time_of_the_slowest_frames() {
        let mut data = Samples::default();
        data.ms = vec![10.; 1980];
        data.ms.extend([30.; 18]);
        data.ms.extend([40., 60.]);
        data.readings = vec![[Some(60.), None, None, None], [Some(80.), None, None, None]];
        let stats = data.stats("Interior");
        assert!((stats["bajo1_fps"].as_f64().unwrap() - 20000. / 640.).abs() < 0.001);
        assert_eq!(stats["bajo01_fps"], 20.);
        assert_eq!(stats["p99_ms"], 10.);
        assert_eq!(stats["peor_ms"], 60.);
        assert_eq!(stats["por_encima_28_57_pct"], 1.);
        assert_eq!(stats["gpu_pct"], 70.);
        assert!(stats["cpu_pct"].is_null());
        assert_eq!(Samples::default().stats("")["cuadros"], 0);
    }

    fn fixture(name: &str) -> Report {
        let dir = std::env::temp_dir().join(format!(
            "hntr-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut route = super::super::parse_route(super::super::FULL_ROUTE.1).unwrap();
        route.zones.truncate(1);
        Report::new(dir, &route).unwrap()
    }

    fn read(r: &Report, file: &str) -> Value {
        serde_json::from_slice(&fs::read(r.dir.join(file)).unwrap()).unwrap()
    }

    fn clean(r: Report) {
        let path = r.dir.clone();
        drop(r);
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn only_whole_title_intervals_during_flight_reach_the_csv() {
        let mut r = fixture("frames");
        let at = r.start;
        assert_eq!(read(&r, "estado.json")["fase"], "cargando");
        for e in [
            Event::Frame(at, 0),
            Event::Scene(0, false),
            Event::Frame(at, 1),
            Event::Scene(0, true),
            Event::Frame(at + Duration::from_secs(1), 2),
            Event::Frame(at + Duration::from_millis(1020), 4),
            Event::Finish(None),
        ] {
            r.event(e).unwrap();
        }
        r.complete(json!({}), json!({})).unwrap();
        let result = read(&r, "resultado.json");
        assert_eq!(result["valida"], true);
        assert_eq!(result["version_formato"], 1);
        assert_eq!(result["ruta"], "hntr_completo_v1");
        assert_eq!(result["escenas"][0]["nombre"], "Costa al amanecer");
        assert_eq!(result["total"]["cuadros"], 1);
        assert_eq!(result["total"]["media_fps"], 50.);
        assert_eq!(result["total"]["mostrados_fps"], 100.);
        assert_eq!(read(&r, "estado.json")["fase"], "terminada");
        let csv = fs::read_to_string(r.dir.join("cuadros.csv")).unwrap();
        assert_eq!(
            csv,
            "escena,ms_desde_inicio,ms_cuadro\n1,1020.000000,20.000000\n"
        );
        clean(r);
    }

    #[test]
    fn cancellation_and_camera_failure_invalidate_the_result() {
        let mut r = fixture("cancel");
        assert!(!r.cancelled());
        fs::write(r.dir.join("cancelar"), b"").unwrap();
        assert!(r.cancelled());
        r.complete(Value::Null, Value::Null).unwrap();
        assert_eq!(read(&r, "resultado.json")["motivo"], CANCELLED);
        assert_eq!(read(&r, "estado.json")["fase"], "error");
        clean(r);
        let mut r = fixture("camera");
        assert!(r.event(Event::Finish(Some("Sin cámara"))).unwrap());
        r.complete(Value::Null, Value::Null).unwrap();
        assert_eq!(read(&r, "resultado.json")["valida"], false);
        assert_eq!(read(&r, "resultado.json")["motivo"], "Sin cámara");
        clean(r);
    }

    #[test]
    fn focus_loss_is_latched_only_in_flight_and_status_is_replaced_atomically() {
        let mut r = fixture("focus");
        r.event(Event::LostFocus).unwrap();
        assert!(r.error.is_none());
        let old = File::open(r.dir.join("estado.json")).unwrap();
        r.event(Event::Scene(0, true)).unwrap();
        r.event(Event::LostFocus).unwrap();
        assert!(r.error.unwrap().contains("foco"));
        // Kept from replacing it, the measurement goes on and the reader has the whole old one.
        assert_eq!(
            serde_json::from_reader::<_, Value>(old).unwrap()["fase"],
            "cargando"
        );
        r.status(false).unwrap();
        assert_eq!(read(&r, "estado.json")["fase"], "escena");
        assert_eq!(fs::read_dir(&r.dir).unwrap().count(), 2);
        clean(r);
    }
}
