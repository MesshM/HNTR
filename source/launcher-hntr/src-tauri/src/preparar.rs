//! Conversión del juego, shaders y texturas con la misma biblioteca que usa el arranque.
use crate::{App, Salida, texto};
use larp_launcher::native_setup::{
    ProcessRunner, SetupCancelled, SetupProgress, SetupRequest, ShaderMode, bake_texture_packs, prepare_core, recorded_source,
};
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
        }))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("La preparación falló de forma inesperada.")));
        app.preparando.store(false, Ordering::SeqCst);
        let error = fin.err().map(|e| {
            if e.is::<SetupCancelled>() { "Preparación en pausa. Al seguir, continúa donde quedó.".into() } else { crate::falta_archivo(&app.root).unwrap_or_else(|| texto(e)) }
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
    Ok(())
}
