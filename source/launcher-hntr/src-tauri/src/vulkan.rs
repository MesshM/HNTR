//! El segundo motor: WingVIn sobre Vulkan, con su propio controlador gráfico para AMD.
//!
//! Vive entero en `vulkan`, dentro de la instalación: programa, controlador, shaders, registros y partidas. Es portátil
//! y guarda todo junto a su ejecutable, así que nunca escribe en lo que usa DirectX 12 (`cache`, `packs`, `data`).
//! Lee el juego original, no el convertido, y descomprime las texturas mientras se juega.

use crate::{App, Salida, texto};
use anyhow::{Context, Result, ensure};
use larp_launcher::{
    launch, mods,
    native_setup::{ProcessRunner, SetupCancelled, Tool, ToolCommand, ToolRunner, ToolStream, recorded_source},
    store,
};
use larp_settings::lmb_config::LmbConfig;
use larp_settings_core::{
    registry::REGISTRY,
    toml::{LmbValue, parse_tolerant_bool},
};
use serde::Serialize;
use std::{
    ffi::OsString,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::{AppHandle, Emitter, Manager, State};

const CARPETA: &str = "vulkan";
const MOTOR: &str = "hntr-vulkan.exe";
const CONTROLADOR: &str = r"deps\mesa-inst\share\vulkan\icd.d\radeon_icd.x86_64.json";
/// La deja «Preparar» al terminar, con la huella del motor y del controlador que la hicieron.
const PREPARADO: &str = r"cache\hntr-preparado.txt";

pub fn carpeta(root: &Path) -> PathBuf {
    root.join(CARPETA)
}

fn valor(cfg: &LmbConfig, seccion: &str, clave: &str) -> String {
    cfg.document()
        .get(seccion, clave)
        .and_then(LmbValue::scalar_text)
        .or_else(|| REGISTRY.iter().find(|d| d.section == seccion && d.key == clave).map(|d| d.default.into()))
        .unwrap_or_default()
}

fn encendido(cfg: &LmbConfig, seccion: &str, clave: &str) -> bool {
    parse_tolerant_bool(&valor(cfg, seccion, clave)).unwrap_or(false)
}

pub fn elegido(root: &Path) -> bool {
    store::load_lmb(root).is_ok_and(|cfg| valor(&cfg, "graphics", "renderer") == "vulkan")
}

fn instalado(root: &Path) -> Result<()> {
    let dir = carpeta(root);
    ensure!(dir.join(MOTOR).is_file(), "Falta el motor de Vulkan ({CARPETA}\\{MOTOR}).");
    ensure!(dir.join(CONTROLADOR).is_file(), "Falta el controlador gráfico de Vulkan ({CARPETA}\\{CONTROLADOR}).");
    Ok(())
}

/// Cambia con el motor y con el controlador: los shaders de uno no valen para otro.
fn huella(root: &Path) -> Result<String> {
    let dir = carpeta(root);
    [MOTOR, r"deps\mesa-inst\bin\vulkan_radeon.dll"]
        .iter()
        .map(|nombre| {
            let datos = dir.join(nombre).metadata().with_context(|| format!("Falta {CARPETA}\\{nombre}"))?;
            let fecha = datos.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_secs();
            Ok(format!("{nombre} {} {fecha}\n", datos.len()))
        })
        .collect()
}

fn preparado(root: &Path) -> bool {
    huella(root).is_ok_and(|actual| fs::read_to_string(carpeta(root).join(PREPARADO)).is_ok_and(|hecha| hecha == actual))
}

/// Lo que la ventana sabe de Vulkan cuando está elegido.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Situacion {
    instalado: bool,
    listo: bool,
    detalle: String,
}

pub fn situacion(root: &Path) -> Option<Situacion> {
    elegido(root).then(|| {
        let falta = instalado(root).err().map(|e| e.to_string());
        Situacion {
            instalado: falta.is_none(),
            listo: falta.is_none() && preparado(root),
            detalle: falta.unwrap_or_default(),
        }
    })
}

/// Con qué empieza `vulkan\config.toml`: los ajustes de DirectX 12 que tienen igual en el otro motor.
/// Después cada motor lleva los suyos.
fn semilla(cfg: &LmbConfig) -> Vec<String> {
    let mut pares = vec![
        format!("display.fullscreen={}", valor(cfg, "display", "window_mode") != "windowed"),
        format!("display.hdr={}", encendido(cfg, "display", "hdr")),
        format!("display.vsync={}", encendido(cfg, "display", "vsync")),
        // El mismo arreglo de Vodka en los dos motores. Aquel lo trae apagado y entonces apenas llueve.
        format!("title.free_roam_rain={}", encendido(cfg, "graphics", "rain_fix")),
    ];
    let resolucion = valor(cfg, "display", "resolution");
    let es_tamano = resolucion.split_once('x').is_some_and(|(an, al)| an.parse::<u32>().is_ok() && al.parse::<u32>().is_ok());
    if es_tamano {
        pares.push(format!("display.output={resolucion}"));
    }
    let fsr = usa_fsr(cfg);
    pares.push(format!("display.upscaler={}", match valor(cfg, "graphics", "upscaler").as_str() {
        "fsr" => "fsr4",
        "off" => "off",
        _ => "title",
    }));
    if fsr {
        let calidad = match valor(cfg, "graphics", "upscaler_mode").as_str() {
            "native" => "native",
            "ultra-quality" => "ultra_quality",
            "balanced" => "balanced",
            "perf" => "performance",
            "ultra-perf" => "ultra_performance",
            _ => "quality",
        };
        pares.push(format!("display.upscaler_quality={calidad}"));
    }
    let genera = fsr && valor(cfg, "graphics", "fg_backend") != "off" && valor(cfg, "graphics", "fg_multiplier") != "off";
    pares.push(format!("display.frame_generation={}", if genera { "fsr" } else { "off" }));
    pares
}

fn usa_fsr(cfg: &LmbConfig) -> bool {
    valor(cfg, "graphics", "upscaler") == "fsr"
}

/// La prueba completa con este motor: las siete escenas de DirectX 12, leídas del mismo archivo (`route/hntr.rs`).
/// El motor deja `estado.json`, `cuadros.csv` y `medida.json` en `dir`; aquí se les añade el equipo y los ajustes.
/// Juega con una copia temporal del guardado automático.
pub fn medir(root: &Path, dir: &Path, cancelar: &AtomicBool, equipo: serde_json::Value, inicio: String) -> Result<()> {
    launch::ensure_idle(root)?;
    let _cerrojo = larp_launcher::lock(root, ".launcher-start.lock").context("HNTR está abriendo el juego. Prueba otra vez.")?;
    instalado(root)?;
    ensure!(preparado(root), "Prepara Vulkan en Inicio.");
    let juego = recorded_source(root).context("Elige antes la carpeta del juego.")?;
    sembrar(root, &store::load_lmb(root)?)?;
    let ajustes = ajustes_de(&consultar(root, Vec::new())?);
    nuevo_registro(root);
    let mut args = abrir_juego(&juego);
    // El juego sin mudo y con su interfaz, como en DirectX 12.
    args.extend(["--bench", "flight", "--set", "audio.mute=false", "--set", "display.hud=true"].map(OsString::from));
    let env = vec![("HNTR_BENCH_RESULT".to_owned(), dir.to_str().context("Ruta no válida")?.to_owned())];
    let codigo = ejecutar_con(root, args, env, cancelar, &mut |_| {})?;
    let mut medida: serde_json::Value = serde_json::from_slice(
        &fs::read(dir.join("medida.json")).with_context(|| format!("El juego se cerró antes de terminar ({codigo})."))?,
    )?;
    completar(&mut medida, ajustes, equipo, inicio);
    fs::write(dir.join("resultado.json"), medida.to_string())?;
    Ok(())
}

fn completar(medida: &mut serde_json::Value, mut ajustes: serde_json::Value, equipo: serde_json::Value, inicio: String) {
    for clave in ["resolucion_interna", "resolucion_salida"] {
        ajustes[clave] = medida[clave].take();
    }
    // Sin generación, lo que se muestra es lo que se dibuja.
    if ajustes["generacion"] == "No" {
        let igual = |m: &mut serde_json::Value| m["mostrados_fps"] = m["media_fps"].clone();
        igual(&mut medida["total"]);
        medida["escenas"].as_array_mut().into_iter().flatten().for_each(igual);
    }
    medida["version_formato"] = 1.into();
    medida["ruta"] = "hntr_completo_v1".into();
    medida["motor"] = "Vulkan".into();
    medida["version_hntr"] = env!("CARGO_PKG_VERSION").into();
    medida["inicio"] = inicio.into();
    medida["equipo"] = equipo;
    medida["ajustes"] = ajustes;
}

/// Los ajustes de la prueba, con los nombres que usa la de DirectX 12.
fn ajustes_de(lista: &serde_json::Value) -> serde_json::Value {
    let valor = |clave: &str| {
        let fila = lista["rows"].as_array().into_iter().flatten().find(|f| f["key"] == clave);
        fila.and_then(|f| f["value"].as_str()).unwrap_or_default().trim_matches('"').to_owned()
    };
    let escalador = match valor("display.upscaler").as_str() {
        "fsr4" => "FSR 4".into(),
        "fsr3" => "FSR 3".into(),
        "xess" => "XeSS".into(),
        "off" => "Sin escalado".into(),
        "title" => "El del juego".into(),
        otro => otro.to_owned(),
    };
    let generacion = match valor("display.frame_generation").as_str() {
        "off" | "" => "No".into(),
        cual => format!("{} {}x", if cual == "fsr" { "FSR" } else { cual }, match valor("display.frame_generation_frames").as_str() {
            "" => "2".to_owned(),
            n => n.to_owned(),
        }),
    };
    let rayos = if valor("display.ray_tracing") == "on" { valor("display.ray_tracing_quality") } else { valor("display.ray_tracing") };
    serde_json::json!({
        "escalador": escalador, "generacion": generacion, "rt_quality": rayos,
        "hdr": valor("display.hdr") == "true", "ray_regeneration": valor("display.ray_regeneration") == "true",
    })
}

fn orden(root: &Path, args: impl IntoIterator<Item = OsString>) -> ToolCommand {
    let dir = carpeta(root);
    ToolCommand {
        // Solo es una etiqueta: el programa va aparte.
        tool: Tool::PipelineCompiler,
        program: dir.join(MOTOR),
        args: args.into_iter().collect(),
        working_dir: dir,
        env: Vec::new(),
    }
}

/// Abre el juego sin la pantalla de inicio de WingVIn: quien lo abre es HNTR.
fn abrir_juego(juego: &Path) -> Vec<OsString> {
    let mut args = con_juego(&["run", "--json"], juego);
    args.extend(["--set", "title.splash=false"].map(OsString::from));
    args
}

fn con_juego(primeros: &[&str], juego: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = primeros.iter().map(OsString::from).collect();
    args.extend(["--game".into(), juego.into()]);
    args
}

/// La respuesta de `settings`: sus filas, o por qué no.
fn respuesta(linea: &str) -> Option<Result<serde_json::Value, String>> {
    let v: serde_json::Value = serde_json::from_str(linea).ok()?;
    match v["error"].as_str() {
        Some(motivo) => Some(Err(motivo.to_owned())),
        None => v["rows"].is_array().then_some(Ok(v)),
    }
}

/// Pide al motor su lista de ajustes, después de cambiar lo que digan `cambios`.
fn consultar(root: &Path, cambios: Vec<OsString>) -> Result<serde_json::Value> {
    instalado(root)?;
    let mut args = vec![OsString::from("settings")];
    args.extend(cambios);
    let mut dicho = None;
    ProcessRunner.run(&orden(root, args), &AtomicBool::new(false), &mut |salida, linea| {
        if salida == ToolStream::Stdout {
            dicho = respuesta(linea).or(dicho.take());
        }
    })?;
    dicho.context("El motor Vulkan no dio su lista de ajustes.")?.map_err(|motivo| anyhow::anyhow!("Vulkan no admite ese cambio: {motivo}"))
}

/// Crea `config.toml` si falta. Uno que ya esté no se toca.
fn sembrar(root: &Path, cfg: &LmbConfig) -> Result<()> {
    if carpeta(root).join("config.toml").exists() {
        return Ok(());
    }
    let mut args = vec![OsString::from("--if-new")];
    for par in semilla(cfg) {
        args.extend(["--write".into(), par.into()]);
    }
    consultar(root, args).map(drop)
}

/// Los ajustes propios del motor Vulkan, como los da él.
#[tauri::command(async)]
pub fn ajustes_vulkan(app: State<'_, App>) -> Salida<serde_json::Value> {
    let _guard = app.guardar.lock().unwrap();
    store::load_lmb(&app.root)
        .and_then(|cfg| sembrar(&app.root, &cfg))
        .and_then(|()| consultar(&app.root, Vec::new()))
        .map_err(texto)
}

/// Sin `valor`, el ajuste vuelve a su valor de fábrica.
#[tauri::command(async)]
pub fn cambiar_vulkan(app: State<'_, App>, clave: String, valor: Option<String>) -> Salida<serde_json::Value> {
    let _guard = app.guardar.lock().unwrap();
    app.libre()
        .and_then(|()| {
            consultar(&app.root, match valor {
                Some(valor) => vec!["--write".into(), format!("{clave}={valor}").into()],
                None => vec!["--unset".into(), clave.into()],
            })
        })
        .map_err(texto)
}

/// Una línea de `--json`: el progreso de los shaders, un rechazo o el final.
#[derive(Debug, PartialEq)]
enum Aviso {
    Shaders { hecho: u64, total: u64 },
    Titulo,
    Rechazo(String),
}

fn leer(linea: &str) -> Option<Aviso> {
    let v: serde_json::Value = serde_json::from_str(linea).ok()?;
    match v["event"].as_str()? {
        "shaders" => Some(Aviso::Shaders { hecho: v["done"].as_u64()?, total: v["total"].as_u64()? }),
        "phase" if v["phase"] == "title" && v["state"] == "started" => Some(Aviso::Titulo),
        "refused" => Some(Aviso::Rechazo(v["message"].as_str().unwrap_or("El motor no quiso empezar.").to_owned())),
        _ => None,
    }
}

/// Ejecuta el motor, guarda todo lo que dice en `logs\vulkan.log` y da el código con el que sale.
fn ejecutar(root: &Path, args: Vec<OsString>, cancelar: &AtomicBool, ver: &mut dyn FnMut(Aviso)) -> Result<i32> {
    ejecutar_con(root, args, Vec::new(), cancelar, ver)
}

fn ejecutar_con(root: &Path, args: Vec<OsString>, env: Vec<(String, String)>, cancelar: &AtomicBool, ver: &mut dyn FnMut(Aviso)) -> Result<i32> {
    let logs = root.join("logs");
    fs::create_dir_all(&logs)?;
    let mut registro = fs::OpenOptions::new().create(true).append(true).open(logs.join("vulkan.log"))?;
    let mut rechazo = None;
    let mut ultima = String::new();
    let fin = ProcessRunner.run(&ToolCommand { env, ..orden(root, args) }, cancelar, &mut |salida, linea| {
        let _ = writeln!(registro, "{linea}");
        if salida == ToolStream::Stderr && !linea.trim().is_empty() {
            ultima = linea.to_owned();
        }
        match leer(linea) {
            Some(Aviso::Rechazo(motivo)) => rechazo = Some(motivo),
            Some(aviso) => ver(aviso),
            None => {}
        }
    })?;
    let codigo = fin.code.unwrap_or(-1);
    if rechazo.as_deref().is_some_and(|m| m.contains("story autosave")) {
        anyhow::bail!("La prueba empieza en tu guardado automático y en Vulkan no hay ninguno. Copia tus partidas o juega hasta el primero.");
    }
    if let Some(motivo) = rechazo {
        anyhow::bail!("{motivo}");
    }
    // 2 a 40 son del motor antes de abrir el juego (configuración, controlador, archivos, descargas).
    ensure!(!matches!(codigo, 2 | 10..=14 | 20 | 30 | 40), "Vulkan no pudo empezar ({codigo}). {ultima}");
    Ok(codigo)
}

fn nuevo_registro(root: &Path) {
    let logs = root.join("logs");
    let _ = fs::rename(logs.join("vulkan.log"), logs.join("vulkan-anterior.log"));
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Paso {
    etapa: &'static str,
    hecho: u64,
    total: u64,
    bytes: u64,
    bytes_total: u64,
}

impl Paso {
    fn de(etapa: &'static str, hecho: u64, total: u64) -> Self {
        Self { etapa, hecho, total, bytes: 0, bytes_total: 0 }
    }
}

fn preparar(root: &Path, cancelar: &AtomicBool, avisar: &dyn Fn(Paso)) -> Result<()> {
    instalado(root)?;
    let juego = recorded_source(root).context("Elige antes la carpeta del juego.")?;
    let cfg = store::load_lmb(root)?;
    nuevo_registro(root);
    let actual = huella(root)?;
    sembrar(root, &cfg)?;
    // Sin nombres, instala lo que pidan sus ajustes y falte: FSR, su generación de cuadros, XeSS, Ray Regeneration…
    if consultar(root, Vec::new())?["downloads"].as_array().is_some_and(|faltan| !faltan.is_empty()) {
        avisar(Paso::de("VulkanComponentes", 0, 0));
        let codigo = ejecutar(root, vec!["setup".into()], cancelar, &mut |_| {})?;
        ensure!(codigo == 0, "No se pudieron descargar los componentes de Vulkan ({codigo}).");
    }
    // Solo la primera vez: después cada motor sigue con las suyas.
    if !carpeta(root).join("saves").exists() && root.join("data").is_dir() {
        avisar(Paso::de("VulkanPartidas", 0, 0));
        importar(root, &juego, cancelar)?;
    }
    avisar(Paso::de("VulkanShaders", 0, 0));
    let mut args = con_juego(&["shaders", "--json"], &juego);
    args.push("compile".into());
    let codigo = ejecutar(root, args, cancelar, &mut |aviso| {
        if let Aviso::Shaders { hecho, total } = aviso {
            avisar(Paso::de("VulkanShaders", hecho, total));
        }
    })?;
    ensure!(codigo == 0, "No se compilaron todos los shaders de Vulkan ({codigo}).");
    let marca = carpeta(root).join(PREPARADO);
    fs::create_dir_all(marca.parent().context("carpeta de caché")?)?;
    fs::write(marca, actual)?;
    Ok(())
}

/// Copia las partidas de DirectX 12. El motor solo lee esa carpeta; lo que sustituya en la suya queda guardado aparte.
fn importar(root: &Path, juego: &Path, cancelar: &AtomicBool) -> Result<()> {
    let mut args = con_juego(&["import-saves"], juego);
    args.extend(["--from".into(), root.join("data").into()]);
    let codigo = ejecutar(root, args, cancelar, &mut |_| {})?;
    ensure!(codigo == 0, "No se pudieron copiar todas las partidas ({codigo}).");
    Ok(())
}

/// Abre el juego y espera a que se cierre.
pub fn jugar(root: &Path) -> Result<i32> {
    launch::ensure_idle(root)?;
    let _cerrojo = larp_launcher::lock(root, ".launcher-start.lock")
        .context("HNTR está abriendo el juego o guardando otra cosa. Prueba otra vez.")?;
    instalado(root)?;
    let juego = recorded_source(root).context("Elige antes la carpeta del juego.")?;
    sembrar(root, &store::load_lmb(root)?)?;
    nuevo_registro(root);
    // Lo mismo que deja DirectX 12, para que Inicio enseñe la carga sin saber qué motor es.
    let avance = root.join("logs/prewarm-progress.json");
    let _ = fs::remove_file(&avance);
    let args = abrir_juego(&juego);
    ejecutar(root, args, &AtomicBool::new(false), &mut |aviso| {
        let datos = match aviso {
            Aviso::Shaders { hecho, total } => serde_json::json!({ "phase": "prewarm", "done": hecho, "total": total }),
            _ => serde_json::json!({ "phase": "done", "done": 1, "total": 1 }),
        };
        let _ = fs::write(&avance, datos.to_string());
    })
}

/// Como «Preparar», con su barra y su pausa: avisa con `preparar` y acaba con `preparado`.
#[tauri::command(async)]
pub fn preparar_vulkan(handle: AppHandle, app: State<'_, App>) -> Salida<()> {
    let _guard = app.guardar.lock().unwrap();
    if app.jugando.load(Ordering::SeqCst) {
        return Err("Cierra el juego antes de preparar los archivos.".into());
    }
    if app.preparando.swap(true, Ordering::SeqCst) {
        return Err("La preparación ya está en marcha.".into());
    }
    app.cancelar.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let app = handle.state::<App>();
        let avisar = |paso: Paso| {
            let _ = handle.emit("preparar", paso);
        };
        launch::launcher_log(&app.root, "Preparando Vulkan");
        let fin = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| preparar(&app.root, &app.cancelar, &avisar)))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("La preparación falló de forma inesperada.")));
        app.preparando.store(false, Ordering::SeqCst);
        let error = fin.err().map(|e| {
            if e.is::<SetupCancelled>() {
                return "Preparación en pausa. Al seguir, continúa donde quedó.".to_owned();
            }
            launch::launcher_log(&app.root, &format!("Vulkan: {e:#}"));
            texto(e)
        });
        let _ = handle.emit("preparado", error);
    });
    Ok(())
}

/// Trae otra vez las partidas de DirectX 12.
#[tauri::command(async)]
pub fn copiar_partidas_vulkan(app: State<'_, App>) -> Salida<()> {
    let _guard = app.guardar.lock().unwrap();
    (|| {
        let _cerrojo = app.reservar()?;
        instalado(&app.root)?;
        let juego = recorded_source(&app.root).context("Elige antes la carpeta del juego.")?;
        importar(&app.root, &juego, &AtomicBool::new(false))
    })()
    .map_err(texto)
}

/// Solo su caché: ni el motor, ni sus partidas, ni nada de DirectX 12.
#[tauri::command(async)]
pub fn borrar_cache_vulkan(app: State<'_, App>) -> Salida<()> {
    let _guard = app.guardar.lock().unwrap();
    (|| {
        let _cerrojo = app.reservar()?;
        let cache = carpeta(&app.root).join("cache");
        let Ok(datos) = fs::symlink_metadata(&cache) else { return Ok(()) };
        ensure!(datos.is_dir() && !datos.is_symlink(), "La carpeta {} no es de HNTR.", cache.display());
        fs::remove_dir_all(&cache).with_context(|| format!("No se pudo borrar {}", cache.display()))
    })()
    .map_err(texto)
}

pub fn ocupa(root: &Path) -> u64 {
    mods::measure_path(&carpeta(root).join("cache")).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(texto: &str) -> Vec<String> {
        semilla(&LmbConfig::parse(texto).unwrap())
    }

    #[test]
    fn pasa_los_ajustes_con_los_nombres_del_otro_motor() {
        let pares = con("[display]\nresolution = \"2560x1440\"\nhdr = true\nwindow_mode = \"fullscreen\"\n\n[graphics]\nupscaler = \"fsr\"\nupscaler_mode = \"perf\"\nfg_backend = \"auto\"\nfg_multiplier = \"2x\"\n");
        for par in ["display.output=2560x1440", "display.hdr=true", "display.fullscreen=true", "display.upscaler=fsr4", "display.upscaler_quality=performance", "display.frame_generation=fsr", "title.free_roam_rain=true"] {
            assert!(pares.iter().any(|p| p == par), "{par} en {pares:?}");
        }
    }

    #[test]
    fn sin_fsr_no_genera_cuadros_ni_fija_calidad() {
        let pares = con("[display]\nresolution = \"match_monitor\"\nwindow_mode = \"windowed\"\n\n[graphics]\nupscaler = \"off\"\nfg_multiplier = \"2x\"\n");
        assert!(pares.contains(&"display.frame_generation=off".into()) && pares.contains(&"display.fullscreen=false".into()));
        assert!(!pares.iter().any(|p| p.starts_with("display.output") || p.starts_with("display.upscaler_quality")));
    }

    #[test]
    fn entiende_los_avisos_del_motor_y_deja_pasar_el_resto() {
        assert_eq!(leer(r#"{"event":"shaders","done":3,"total":9,"failed":0}"#), Some(Aviso::Shaders { hecho: 3, total: 9 }));
        assert_eq!(leer(r#"{"event":"phase","phase":"title","state":"started","code":null}"#), Some(Aviso::Titulo));
        assert_eq!(leer(r#"{"event":"refused","kind":"driver","code":11,"message":"no"}"#), Some(Aviso::Rechazo("no".into())));
        assert_eq!(leer("una línea cualquiera"), None);
        assert_eq!(leer(r#"{"event":"note","text":"hola"}"#), None);
    }

    #[test]
    fn distingue_la_lista_de_un_rechazo_y_de_otra_linea() {
        assert!(respuesta(r#"{"rows":[],"downloads":[]}"#).unwrap().is_ok());
        assert_eq!(respuesta(r#"{"error":"no"}"#).unwrap().unwrap_err(), "no");
        assert!(respuesta(r#"{"event":"note"}"#).is_none() && respuesta("texto").is_none());
    }

    #[test]
    fn el_juego_se_abre_sin_la_pantalla_de_wingvin() {
        let args = abrir_juego(Path::new("juego"));
        assert!(args.windows(2).any(|a| a[0] == "--set" && a[1] == "title.splash=false"));
        assert!(args[0] == "run" && args.iter().any(|a| a == "--game"));
    }

    #[test]
    fn la_medida_se_completa_como_la_de_directx() {
        let lista = serde_json::json!({ "rows": [
            { "key": "display.upscaler", "value": "\"fsr4\"" }, { "key": "display.frame_generation", "value": "\"off\"" },
            { "key": "display.ray_tracing", "value": "\"on\"" }, { "key": "display.ray_tracing_quality", "value": "\"console\"" },
            { "key": "display.hdr", "value": "true" },
        ] });
        let ajustes = ajustes_de(&lista);
        assert_eq!((ajustes["escalador"].as_str(), ajustes["rt_quality"].as_str()), (Some("FSR 4"), Some("console")));
        assert!(ajustes["hdr"] == true && ajustes["ray_regeneration"] == false);
        let escena = serde_json::json!({ "media_fps": 40.0, "mostrados_fps": null });
        let mut medida = serde_json::json!({ "resolucion_interna": "1696x960", "resolucion_salida": "2560x1440", "total": escena, "escenas": [escena] });
        completar(&mut medida, ajustes, serde_json::json!({}), "2026-12-31T21:14:32Z".into());
        assert_eq!((medida["ajustes"]["resolucion_interna"].as_str(), medida["motor"].as_str()), (Some("1696x960"), Some("Vulkan")));
        assert!(medida["total"]["mostrados_fps"] == 40.0 && medida["escenas"][0]["mostrados_fps"] == 40.0);
    }

    #[test]
    fn sin_motor_no_esta_listo() {
        let dir = tempfile::tempdir().unwrap();
        assert!(situacion(dir.path()).is_none(), "DirectX 12 es lo de fábrica");
        fs::write(dir.path().join("lmb.toml"), "[graphics]\nrenderer = \"vulkan\"\n").unwrap();
        let s = situacion(dir.path()).unwrap();
        assert!(!s.instalado && !s.listo && s.detalle.contains(MOTOR));
    }
}
