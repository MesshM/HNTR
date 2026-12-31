//! Conversión del juego, shaders y texturas con la misma biblioteca que usa el arranque.
use crate::{App, Salida, texto};
use larp_launcher::native_setup::{
    GEOMETRY_BYTES, PipelineOutcome, ProcessRunner, SetupCancelled, SetupProgress, SetupRequest, ShaderMode,
    bake_geometry, bake_texture_packs, compile_pipelines, delete_geometry, disk_use, prepare_core,
    prepare_pipelines_enabled, recorded_source,
};
use larp_launcher::{discover, launch};
use serde::Serialize;
use anyhow::{Context, Result};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Paso {
    etapa: String,
    hecho: u64,
    total: u64,
    bytes: u64,
    bytes_total: u64,
}

impl From<SetupProgress> for Paso {
    fn from(p: SetupProgress) -> Self {
        Self {
            etapa: format!("{:?}", p.stage),
            hecho: p.item_current,
            total: p.item_total,
            bytes: p.bytes_done,
            bytes_total: p.bytes_total,
        }
    }
}

fn peticion(root: &Path, origen: &Path) -> SetupRequest {
    let mut pedido = SetupRequest::new(root, origen);
    pedido.shader_mode = ShaderMode::LocalBaker { profile: "auto".into(), tune_table: None, catalog: None };
    pedido
}

/// La última etapa, apagada salvo con `LARP_PREPARE_PIPELINES=1`. Que falle no impide jugar:
/// el juego compila al abrir lo que falte. Devuelve el aviso si algo falló.
fn pipelines(
    pedido: &SetupRequest,
    cancelar: &AtomicBool,
    avisar: &mut dyn FnMut(SetupProgress),
) -> Result<Option<String>> {
    if !prepare_pipelines_enabled() {
        return Ok(None);
    }
    let fin = compile_pipelines(pedido, &discover::hardware(), &ProcessRunner, cancelar, avisar);
    let registrar = |linea: String| launch::launcher_log(&pedido.install_dir, &linea);
    let aviso = match fin {
        Ok(fin) => {
            registrar(format!("Pipelines antes de jugar: {fin:?}"));
            match fin {
                PipelineOutcome::Failed(motivo) => Some(motivo),
                _ => None,
            }
        }
        Err(error) if error.is::<SetupCancelled>() => return Err(error),
        Err(error) => {
            registrar(format!("Pipelines antes de jugar: {error:#}"));
            Some(format!("{error:#}"))
        }
    };
    Ok(aviso.map(|motivo| format!("Todo listo, pero no se compilaron todos los pipelines; el juego lo hará al abrir. {motivo}")))
}

/// «Sistema → Espacio».
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Espacio {
    texturas: u64,
    geometria: u64,
    shaders: u64,
    libre: Option<u64>,
    /// Lo que ocupa la geometría entera, aproximado.
    geometria_entera: u64,
    /// La caché del motor Vulkan.
    vulkan: u64,
}

#[tauri::command(async)]
pub fn espacio(app: State<'_, App>) -> Espacio {
    let uso = disk_use(&app.root);
    Espacio {
        texturas: uso.textures,
        geometria: uso.geometry,
        shaders: uso.shaders,
        libre: uso.free,
        geometria_entera: GEOMETRY_BYTES,
        vulkan: crate::vulkan::ocupa(&app.root),
    }
}

#[tauri::command(async)]
pub fn borrar_geometria(app: State<'_, App>) -> Salida<()> {
    let _guard = app.guardar.lock().unwrap();
    app.libre().and_then(|()| delete_geometry(&app.root)).map_err(texto)
}

/// Como «Preparar», con su barra y su pausa: avisa con `preparar` y acaba con `preparado`.
#[tauri::command(async)]
pub fn preparar_geometria(handle: AppHandle, app: State<'_, App>) -> Salida<()> {
    let _guard = app.guardar.lock().unwrap();
    let origen = recorded_source(&app.root).ok_or("Prepara antes el juego.")?;
    if app.jugando.load(Ordering::SeqCst) {
        return Err("Cierra el juego antes de preparar los archivos.".into());
    }
    if app.preparando.swap(true, Ordering::SeqCst) {
        return Err("La preparación ya está en marcha.".into());
    }
    app.cancelar.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let app = handle.state::<App>();
        let pedido = peticion(&app.root, &origen);
        let mut avisar = |p: SetupProgress| {
            let _ = handle.emit("preparar", Paso::from(p));
        };
        launch::launcher_log(&app.root, "Preparando la geometría (packs-rpf)");
        let fin = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            bake_geometry(&pedido, &ProcessRunner, &app.cancelar, &mut avisar)
        }))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("La preparación falló de forma inesperada.")));
        app.preparando.store(false, Ordering::SeqCst);
        let error = fin.err().map(|e| {
            if e.is::<SetupCancelled>() {
                return "Preparación en pausa. Al seguir, continúa donde quedó.".into();
            }
            let detalle = format!("{e:#}");
            launch::launcher_log(&app.root, &format!("Geometría: {detalle}"));
            if detalle.contains("not enough room") {
                "No hay sitio: deben quedar 40 GB libres. Lo preparado se conserva.".into()
            } else {
                crate::falta_archivo(&app.root).unwrap_or_else(|| texto(e))
            }
        });
        let _ = handle.emit("preparado", error);
    });
    Ok(())
}

#[tauri::command(async)]
pub fn preparar(handle: AppHandle, app: State<'_, App>, origen: PathBuf) -> Salida<()> {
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
        let pedido = peticion(&app.root, &origen);
        let mut avisar = |p: SetupProgress| {
            let _ = handle.emit("preparar", Paso::from(p));
        };
        // Pase lo que pase en el hilo, la ventana no se queda en «Preparando».
        let fin = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            prepare_core(&pedido, &ProcessRunner, &app.cancelar, &mut avisar)
                .and_then(|_| bake_texture_packs(&pedido, &ProcessRunner, &app.cancelar, &mut avisar))
                .and_then(|_| pipelines(&pedido, &app.cancelar, &mut avisar))
        }))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("La preparación falló de forma inesperada.")));
        app.preparando.store(false, Ordering::SeqCst);
        let error = fin.unwrap_or_else(|e| {
            Some(if e.is::<SetupCancelled>() { "Preparación en pausa. Al seguir, continúa donde quedó.".into() } else { crate::falta_archivo(&app.root).unwrap_or_else(|| texto(e)) })
        });
        let _ = handle.emit("preparado", error);
    });
    Ok(())
}

#[tauri::command]
pub fn cancelar_preparacion(app: State<'_, App>) {
    app.cancelar.store(true, Ordering::SeqCst);
}

/// `HNTR.exe --preparar [carpeta del juego]`: lo mismo sin abrir la ventana, para `scripts/compilar-hntr.ps1`.
pub fn sin_ventana(root: &Path, origen: Option<PathBuf>) -> Result<()> {
    let origen = origen.or_else(|| recorded_source(root)).context("Falta la carpeta del juego")?;
    let pedido = peticion(root, &origen);
    let seguir = AtomicBool::new(false);
    let mut etapa = None;
    let mut avisar = |p: SetupProgress| {
        if etapa != Some(p.stage) {
            println!("{:?}", p.stage);
            etapa = Some(p.stage);
        }
    };
    prepare_core(&pedido, &ProcessRunner, &seguir, &mut avisar)?;
    let fin = bake_texture_packs(&pedido, &ProcessRunner, &seguir, &mut avisar)?;
    println!("Listo: {} texturas nuevas, {} ya hechas", fin.textures_baked, fin.textures_kept);
    if let Some(aviso) = pipelines(&pedido, &seguir, &mut avisar)? {
        println!("{aviso}");
    }
    Ok(())
}
