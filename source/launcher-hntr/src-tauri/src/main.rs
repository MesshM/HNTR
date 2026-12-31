#![cfg_attr(windows, windows_subsystem = "windows")]
//! Lanzador de HNTR. La carpeta del propio programa es la instalación: ajustes,
//! partidas, caché, registros y datos de la ventana viven en ella, nunca en AppData.

mod ajustes;
mod preparar;
mod rendimiento;
mod secciones;
mod textos;
mod vulkan;

use anyhow::{Context, Result, ensure};
use larp_launcher::{discover, frontier::effective_pipeline, launch, mods, native_setup, saves, store};
use larp_settings::lmb_config::LmbConfig;
use serde::Serialize;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

pub(crate) struct App {
    pub root: PathBuf,
    hardware: Mutex<Option<discover::Hardware>>,
    pub jugando: AtomicBool,
    pub preparando: AtomicBool,
    pub cancelar: Arc<AtomicBool>,
    guardar: Mutex<()>,
    prueba: Mutex<Option<PathBuf>>,
}

pub(crate) type Salida<T> = std::result::Result<T, String>;

pub(crate) fn texto(error: anyhow::Error) -> String {
    let detalle = format!("{error:#}");
    if activo("LARP_AV_NOTICE") && es_antivirus(&error, &detalle) {
        return aviso_antivirus(&detalle);
    }
    detalle
}

fn es_antivirus(error: &anyhow::Error, detalle: &str) -> bool {
    matches!(error.downcast_ref::<std::io::Error>()
        .and_then(std::io::Error::raw_os_error), Some(225 | 226))
        || ["0x800700E1", "0x800700E2", "os error 225", "os error 226"]
            .iter().any(|code| detalle.contains(*code))
}

fn aviso_antivirus(archivo: &str) -> String {
    format!("El antivirus pudo bloquear o quitar este archivo: {archivo}. Revisa la cuarentena y, si confías en los archivos, añade la carpeta de HNTR a las exclusiones del antivirus.")
}

fn falta_archivo(root: &Path) -> Option<String> {
    if !activo("LARP_AV_NOTICE") { return None; }
    let manifest = native_setup::NativeManifest::load(root).ok()?;
    manifest.output_sha256.keys().find(|name| !root.join(name).is_file())
        .map(|name| aviso_antivirus(name))
}

/// Las novedades van encendidas; con `=0` se apagan para aislar un fallo.
fn activo(nombre: &str) -> bool {
    std::env::var_os(nombre).as_deref() != Some("0".as_ref())
}

fn restablecer_en(root: &Path) -> Result<()> {
    if let Some(edit) = store::preview_lmb(root, &LmbConfig::default())? {
        store::save_with_summary(root, &[edit], Some("HNTR: Restablecer todo".into()))?;
    }
    Ok(())
}

#[tauri::command(async)]
fn restablecer(app: State<'_, App>) -> Salida<()> {
    let _guard = app.guardar.lock().unwrap();
    if !activo("LARP_RESET_SETTINGS") { return Err("Restablecimiento desactivado.".into()); }
    app.libre().and_then(|_| restablecer_en(&app.root)).map_err(texto)
}

impl App {
    fn hardware(&self) -> discover::Hardware {
        self.hardware.lock().unwrap().get_or_insert_with(discover::hardware).clone()
    }

    fn title_id(&self) -> String {
        discover::title_id(&self.root, native_setup::recorded_source(&self.root).as_deref())
    }

    /// El mismo cerrojo que toma el arranque: mientras dure, el juego no puede abrirse.
    fn reservar(&self) -> Result<fs::File> {
        self.libre()?;
        let cerrojo = larp_launcher::lock(&self.root, ".launcher-start.lock")
            .context("HNTR está abriendo el juego o guardando otra cosa. Prueba otra vez.")?;
        launch::ensure_idle(&self.root)?;
        Ok(cerrojo)
    }

    /// Partidas, mods y ajustes no se tocan mientras el juego los usa.
    fn libre(&self) -> Result<()> {
        ensure!(!self.jugando.load(Ordering::SeqCst), "Cierra el juego antes de hacer este cambio.");
        ensure!(!self.preparando.load(Ordering::SeqCst), "Espera a que termine la preparación.");
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Inicio {
    raiz: PathBuf,
    juego: Option<PathBuf>,
    listo: bool,
    detalle: String,
    grafica: Option<String>,
    vram_mib: Option<usize>,
    ram_mib: u64,
    monitores: Vec<(String, String)>,
    jugando: bool,
    preparando: bool,
    version: &'static str,
    cierre_grafica: bool,
    rendimiento: bool,
    restablecer: bool,
    antivirus: Option<String>,
    pipelines_pendientes: bool,
    /// Solo con Vulkan elegido.
    vulkan: Option<vulkan::Situacion>,
}

/// Códigos de Windows con los que el juego sale cuando falla la gráfica (colgada, retirada o reiniciada).
fn es_fallo_de_grafica(codigo: i64) -> bool {
    matches!(codigo as u32, 0x887A_0005..=0x887A_0007 | 0x887A_0020)
}

/// La última partida, según el recibo que deja el arranque.
fn cierre_de_grafica(root: &Path) -> bool {
    fs::read(root.join("logs").join("session.json"))
        .ok()
        .and_then(|datos| serde_json::from_slice::<serde_json::Value>(&datos).ok())
        .and_then(|recibo| recibo["exit_code"].as_i64())
        .is_some_and(es_fallo_de_grafica)
}

#[tauri::command(async)]
fn inicio(app: State<'_, App>) -> Inicio {
    let hw = app.hardware();
    let (listo, detalle) = match native_setup::setup_status(&app.root) {
        native_setup::SetupStatus::Ready => {
            match native_setup::recorded_source(&app.root)
                .context("Falta la carpeta del juego")
                .and_then(|dir| native_setup::require_texture_bake(&app.root, &dir))
            {
                Ok(_) => (true, String::new()),
                Err(error) => (false, texto(error)),
            }
        }
        native_setup::SetupStatus::NotStarted => (false, String::new()),
        native_setup::SetupStatus::Incomplete { .. } => (false, "La preparación quedó a medias.".into()),
        native_setup::SetupStatus::NeedsRepair { reason } => (false, reason),
    };
    let antivirus = falta_archivo(&app.root).or_else(|| {
        (activo("LARP_AV_NOTICE") && es_antivirus(&anyhow::Error::msg(detalle.clone()), &detalle))
            .then(|| aviso_antivirus(&detalle))
    });
    Inicio {
        pipelines_pendientes: listo
            && native_setup::prepare_pipelines_enabled()
            && native_setup::pipelines_outdated(&app.root, &hw),
        rendimiento: activo("LARP_LAUNCHER_BENCH"),
        restablecer: activo("LARP_RESET_SETTINGS"),
        antivirus,
        juego: native_setup::recorded_source(&app.root),
        listo,
        detalle,
        grafica: hw.gpu.clone(),
        vram_mib: hw.dedicated_mib,
        ram_mib: hw.ram_mib,
        monitores: std::iter::once(("primary".to_owned(), "Principal".to_owned()))
            .chain(hw.monitors.iter().enumerate().map(|(i, m)| ((i + 1).to_string(), m.display_label())))
            .collect(),
        jugando: app.jugando.load(Ordering::SeqCst),
        preparando: app.preparando.load(Ordering::SeqCst),
        version: env!("CARGO_PKG_VERSION"),
        cierre_grafica: cierre_de_grafica(&app.root),
        vulkan: vulkan::situacion(&app.root),
        raiz: app.root.clone(),
    }
}

/// Los ajustes, con lo que el motor hará de verdad en este equipo.
fn ajustes_de(app: &App, cfg: &LmbConfig) -> Vec<ajustes::Ajuste> {
    ajustes::lista_con(cfg, &effective_pipeline(&app.root, cfg, &app.hardware()))
}

#[tauri::command(async)]
fn leer_ajustes(app: State<'_, App>) -> Salida<Vec<ajustes::Ajuste>> {
    let _guard = app.guardar.lock().unwrap();
    Ok(ajustes_de(&app, &store::load_lmb(&app.root).map_err(texto)?))
}

#[tauri::command(async)]
fn cambiar_ajuste(app: State<'_, App>, id: String, valor: String) -> Salida<Vec<ajustes::Ajuste>> {
    let _guard = app.guardar.lock().unwrap();
    (|| {
        app.libre()?;
        // Trae los ajustes de una versión antigua antes del primer cambio, no después.
        let (mut cfg, _) = larp_launcher::migrate::migrate_if_needed(&app.root)?;
        ajustes::cambiar(&mut cfg, &id, &valor)?;
        store::save_lmb(&app.root, &cfg, &format!("HNTR: {id}"))?;
        Ok(ajustes_de(&app, &store::load_lmb(&app.root)?))
    })()
    .map_err(texto)
}

#[derive(Clone, Serialize)]
struct Fin {
    codigo: Option<i32>,
    error: Option<String>,
    segundos: u64,
}

#[tauri::command(async)]
fn jugar(handle: AppHandle, app: State<'_, App>, estable: bool) -> Salida<()> {
    let _guard = app.guardar.lock().unwrap();
    app.libre().map_err(texto)?;
    let hechos = serde_json::to_string(&app.hardware()).map_err(|e| e.to_string())?;
    if app.jugando.swap(true, Ordering::SeqCst) {
        return Err("El juego ya está abierto.".into());
    }
    std::thread::spawn(move || {
        let app = handle.state::<App>();
        let inicio = Instant::now();
        // El modo estable se pide solo para esta partida; no se guarda nada.
        let extra: &[(&str, &str)] = if estable { &[("LARP_SAFE_MODE", "1")] } else { &[] };
        // El modo estable es de DirectX 12: pedirlo abre ese motor.
        let es_vulkan = !estable && vulkan::elegido(&app.root);
        let abrir = || if es_vulkan { vulkan::jugar(&app.root) } else { launch::play_with_vars(&app.root, Some(&hechos), extra) };
        let fin = std::panic::catch_unwind(std::panic::AssertUnwindSafe(abrir))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("El lanzador falló al abrir el juego.")));
        if let Err(error) = &fin {
            let _ = launch::log_failure(&app.root, &format!("{error:#}"));
        }
        app.jugando.store(false, Ordering::SeqCst);
        let _ = handle.emit(
            "fin",
            Fin {
                codigo: fin.as_ref().ok().copied(),
                error: fin.err().map(|e| falta_archivo(&app.root).unwrap_or_else(|| texto(e))),
                segundos: inicio.elapsed().as_secs(),
            },
        );
    });
    Ok(())
}

#[tauri::command(async)]
fn progreso(app: State<'_, App>) -> Option<serde_json::Value> {
    let datos = fs::read(app.root.join("logs/prewarm-progress.json")).ok()?;
    serde_json::from_slice(&datos).ok()
}

#[derive(Serialize)]
struct Copia {
    id: String,
    fecha: u64,
    bytes: u64,
}

fn segundos(path: &Path) -> u64 {
    path.metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

#[tauri::command(async)]
fn copias(app: State<'_, App>) -> Salida<Vec<Copia>> {
    let lista = saves::list_backups(&app.root, &app.title_id()).map_err(texto)?;
    let mut lista: Vec<_> = lista
        .into_iter()
        .filter_map(|dir| {
            Some(Copia {
                id: dir.file_name()?.to_str()?.to_owned(),
                fecha: segundos(&dir),
                bytes: mods::measure_path(&dir).0,
            })
        })
        .collect();
    lista.sort_by_key(|copia| std::cmp::Reverse(copia.fecha));
    Ok(lista)
}

#[tauri::command(async)]
fn crear_copia(app: State<'_, App>) -> Salida<bool> {
    app.libre()
        .and_then(|()| saves::backup_saves_now(&app.root, &app.title_id()))
        .map(|dir| dir.is_some())
        .map_err(texto)
}

#[tauri::command(async)]
fn restaurar_copia(app: State<'_, App>, id: String) -> Salida<()> {
    (|| {
        app.libre()?;
        // Solo una copia de la lista: el nombre nunca se usa como ruta.
        let dir = saves::list_backups(&app.root, &app.title_id())?
            .into_iter()
            .find(|dir| dir.file_name().is_some_and(|name| name == id.as_str()))
            .context("Esa copia ya no existe.")?;
        saves::restore_backup(&app.root, &app.title_id(), &dir)?;
        Ok(())
    })()
    .map_err(texto)
}

#[derive(Serialize)]
struct Mod {
    id: String,
    nombre: String,
    detalle: String,
    activo: bool,
    fijo: bool,
}

fn inventario(app: &App) -> Result<mods::ModInventory> {
    Ok(mods::inventory::scan(&app.root, &store::load_lmb(&app.root)?, None))
}

#[tauri::command(async)]
fn lista_mods(app: State<'_, App>) -> Salida<Vec<Mod>> {
    Ok(inventario(&app)
        .map_err(texto)?
        .mods
        .into_iter()
        .map(|m| Mod {
            detalle: [m.loader, m.display_dir].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · "),
            id: m.id,
            nombre: m.name,
            activo: m.enabled,
            fijo: m.protected,
        })
        .collect())
}

#[tauri::command(async)]
fn alternar_mod(app: State<'_, App>, id: String) -> Salida<()> {
    (|| {
        let _cerrojo = app.reservar()?;
        let lista = inventario(&app)?;
        let entrada = lista.mods.iter().find(|m| m.id == id).context("Ese mod ya no está.")?;
        ensure!(!entrada.protected, "Ese archivo es parte de HNTR.");
        mods::inventory::toggle_mod(&app.root, entrada)?;
        Ok(())
    })()
    .map_err(texto)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Instalado {
    nombres: Vec<String>,
    avisos: Vec<String>,
    falta_vise: bool,
}

#[tauri::command(async)]
fn instalar_mods(app: State<'_, App>, rutas: Vec<PathBuf>) -> Salida<Instalado> {
    (|| {
        let _cerrojo = app.reservar()?;
        let fin = mods::router::import_paths(&app.root, &rutas, &store::load_lmb(&app.root)?)?;
        Ok(Instalado {
            nombres: fin.installed.into_iter().map(|m| m.name).collect(),
            avisos: fin.warnings,
            falta_vise: fin.needs_vise_hint,
        })
    })()
    .map_err(texto)
}

#[tauri::command(async)]
fn abrir_carpeta(app: State<'_, App>, cual: String) -> Salida<()> {
    let dir = match cual.as_str() {
        "raiz" => app.root.clone(),
        "partidas" => app.root.join("data").join(app.title_id()),
        "mods" => mods::ensure_mods_dirs(&app.root).map_err(texto)?,
        "registros" => app.root.join("logs"),
        "vulkan" => vulkan::carpeta(&app.root),
        _ => return Err("Carpeta desconocida".into()),
    };
    if !dir.is_dir() {
        return Err("Esa carpeta aún no existe.".into());
    }
    std::process::Command::new("explorer").arg(dir).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// El final del registro más reciente.
#[tauri::command(async)]
fn registro(app: State<'_, App>) -> Salida<String> {
    const MAX: u64 = 96 << 10;
    let ultimo = fs::read_dir(app.root.join("logs"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| ["log", "err", "out"].iter().any(|y| x == *y)))
        .max_by_key(|p| segundos(p));
    let Some(path) = ultimo else { return Ok(String::new()) };
    let leer = || -> std::io::Result<String> {
        let mut file = fs::File::open(&path)?;
        let largo = file.metadata()?.len();
        file.seek(SeekFrom::Start(largo.saturating_sub(MAX)))?;
        let mut datos = Vec::new();
        file.take(MAX).read_to_end(&mut datos)?;
        Ok(String::from_utf8_lossy(&datos).into_owned())
    };
    Ok(format!("{}\n\n{}", path.display(), leer().map_err(|e| e.to_string())?))
}

fn raiz() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().context("Carpeta del lanzador")?;
    larp_launcher::resolved_root(dir)
}

fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--hardware-json") {
        println!("{}", serde_json::to_string(&discover::hardware())?);
        return Ok(());
    }
    let root = raiz()?;
    // Antes de preparar: los pipelines se compilan en la misma carpeta que usará el juego.
    // SAFETY: aún no hay más hilos.
    unsafe { std::env::set_var("LARP_CACHE_DIR", root.join("cache").join("juego")) };
    if std::env::args().nth(1).as_deref() == Some("--preparar") {
        return preparar::sin_ventana(&root, std::env::args().nth(2).map(PathBuf::from));
    }
    for nombre in ["LARP_LAUNCHER_BENCH", "LARP_RESET_SETTINGS", "LARP_DAILY_SAVES", "LARP_AV_NOTICE"] {
        if !activo(nombre) {
            tracing::info!("{nombre}=0: apagado");
            launch::launcher_log(&root, &format!("{nombre}=0: apagado"));
        }
    }
    let ventana = root.join("cache").join("lanzador");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(App {
            root,
            hardware: Mutex::new(None),
            jugando: AtomicBool::new(false),
            preparando: AtomicBool::new(false),
            cancelar: Arc::new(AtomicBool::new(false)),
            guardar: Mutex::new(()),
            prueba: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            rendimiento::empezar_prueba, rendimiento::estado_prueba, rendimiento::cancelar_prueba,
            rendimiento::listar_pruebas, rendimiento::borrar_prueba, restablecer,
            inicio, leer_ajustes, cambiar_ajuste, jugar, progreso, copias, crear_copia, restaurar_copia,
            lista_mods, alternar_mod, instalar_mods, abrir_carpeta, registro,
            preparar::preparar, preparar::cancelar_preparacion,
            preparar::espacio, preparar::preparar_geometria, preparar::borrar_geometria,
            vulkan::ajustes_vulkan, vulkan::cambiar_vulkan, vulkan::preparar_vulkan, vulkan::copiar_partidas_vulkan, vulkan::borrar_cache_vulkan
        ])
        .on_window_event(|ventana, evento| {
            let tauri::WindowEvent::CloseRequested { api, .. } = evento else { return };
            let app = ventana.state::<App>();
            // El juego termina con el lanzador: cerrarlo aquí podría cortar un guardado.
            let motivo = if app.jugando.load(Ordering::SeqCst) {
                "Sal primero del juego. Si se cierra HNTR ahora, se podría dañar un guardado."
            } else if app.preparando.load(Ordering::SeqCst) {
                "Pausa la preparación antes de cerrar HNTR."
            } else {
                return;
            };
            api.prevent_close();
            let _ = ventana.emit("no-cerrar", motivo);
        })
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("HNTR")
                .decorations(false)
                .inner_size(1180.0, 760.0)
                .min_inner_size(820.0, 560.0)
                .center()
                .background_color(tauri::window::Color(0xe9, 0xdd, 0xef, 0xff))
                .data_directory(ventana.clone())
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restablecer_conserva_original() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path();
        fs::write(root.join("lmb.toml"), b"# anterior")?;
        restablecer_en(root)?;
        let id = store::snapshots(root)?.remove(0);
        assert_eq!(fs::read(root.join("settings-backup").join(id).join("0.bak"))?, b"# anterior");
        assert!(store::preview_lmb(root, &LmbConfig::default())?.is_none());
        Ok(())
    }

    #[test]
    fn aviso_identifica_archivo() {
        for code in [225, 226, 5] {
            let error = anyhow::Error::from(std::io::Error::from_raw_os_error(code));
            assert_eq!(es_antivirus(&error, ""), code != 5);
        }
        let aviso = aviso_antivirus("archivo.dll");
        assert!(aviso.contains("archivo.dll") && aviso.contains("exclusiones"));
    }

    #[test]
    fn reconoce_un_cierre_de_la_grafica() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!cierre_de_grafica(dir.path()));
        fs::create_dir_all(dir.path().join("logs")).unwrap();
        for (codigo, esperado) in [(0x887A_0006_u32 as i32, true), (0x887A_0005_u32 as i32, true), (0, false), (1, false)] {
            fs::write(dir.path().join("logs/session.json"), format!(r#"{{"exit_code":{codigo}}}"#)).unwrap();
            assert_eq!(cierre_de_grafica(dir.path()), esperado, "{codigo}");
        }
    }
}
