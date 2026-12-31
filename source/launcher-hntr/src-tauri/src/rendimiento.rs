use super::*;
use larp_launcher::inside;
use serde_json::{Value, json};

fn habilitada() -> Result<()> {
    ensure!(activo("LARP_LAUNCHER_BENCH"), "Prueba desactivada.");
    Ok(())
}

fn leer(dir: &Path, nombre: &str) -> Result<Value> {
    let mut datos = Vec::new();
    // Read in one go and close before parsing: the game rewrites estado.json while we poll it.
    fs::File::open(inside(dir, Path::new(nombre))?)?
        .take((1 << 20) + 1)
        .read_to_end(&mut datos)?;
    ensure!(datos.len() <= 1 << 20, "Archivo demasiado grande.");
    Ok(serde_json::from_slice(&datos)?)
}

fn metricas(v: &Value) -> bool {
    [
        "media_fps",
        "bajo1_fps",
        "bajo01_fps",
        "peor_ms",
        "p99_ms",
        "por_encima_28_57_pct",
    ]
    .iter()
    .all(|k| v[*k].as_f64().is_some_and(|x| x >= 0.0))
        && v["cuadros"].as_u64().is_some_and(|x| x > 0)
        && ["mostrados_fps", "gpu_pct", "cpu_pct", "vram_mb", "ram_mb"]
            .iter()
            .all(|k| {
                v.get(*k)
                    .is_some_and(|x| x.is_null() || x.as_f64().is_some_and(|n| n >= 0.0))
            })
}

fn validar(v: &Value) -> Result<()> {
    ensure!(
        v["version_formato"] == 1,
        "Versión de resultado desconocida."
    );
    ensure!(
        v["ruta"] == "hntr_completo_v1",
        "El recorrido es de otra versión."
    );
    ensure!(
        v["valida"] == true,
        "{}",
        v["motivo"].as_str().unwrap_or("Prueba incompleta.")
    );
    let eq = &v["equipo"];
    let a = &v["ajustes"];
    ensure!(
        v["motivo"] == Value::Null
            && v.get("motivo").is_some()
            && v["inicio"].is_string()
            && v["version_hntr"].is_string()
            && v["duracion_s"].is_number()
            && ["grafica", "controlador", "procesador"]
                .iter()
                .all(|k| eq[*k].is_string())
            && eq["ram_mb"].is_number()
            && [
                "resolucion_salida",
                "resolucion_interna",
                "escalador",
                "generacion",
                "rt_quality"
            ]
            .iter()
            .all(|k| a[*k].is_string())
            && a["hdr"].is_boolean()
            && a["ray_regeneration"].is_boolean()
            && metricas(&v["total"]),
        "Faltan datos del resultado."
    );
    let escenas = v["escenas"].as_array().context("Faltan las escenas.")?;
    let mut nombres = std::collections::HashSet::new();
    ensure!(
        escenas.len() == 7
            && escenas.iter().all(|x| metricas(x)
                && x["nombre"]
                    .as_str()
                    .is_some_and(|n| !n.is_empty() && nombres.insert(n))),
        "Faltan escenas o sus datos están incompletos."
    );
    Ok(())
}

fn estado(dir: &Path) -> Result<Value> {
    let e = leer(dir, "estado.json")?;
    ensure!(
        matches!(
            e["fase"].as_str(),
            Some("cargando" | "escena" | "terminada" | "error")
        ) && e["escena"].is_u64()
            && e["escenas"].is_u64()
            && e["nombre"].is_string()
            && e["avance"]
                .as_f64()
                .is_some_and(|x| (0.0..=1.0).contains(&x))
            && e.get("error").is_some_and(|x| x.is_null() || x.is_string()),
        "Estado incompleto."
    );
    Ok(e)
}

fn resultado(dir: &Path) -> Result<Value> {
    if dir.join("invalida").exists() {
        anyhow::bail!(
            "{}",
            fs::read_to_string(inside(dir, Path::new("invalida"))?)?
        );
    }
    ensure!(!dir.join("cancelar").exists(), "Prueba cancelada.");
    {
        let e = estado(dir).context("Estado incompleto.")?;
        ensure!(
            e["fase"] == "terminada",
            "{}",
            e["error"]
                .as_str()
                .unwrap_or("El juego se cerró antes de terminar.")
        );
    }
    let v = leer(dir, "resultado.json").context("Falta el resultado o se cortó al escribirlo.")?;
    validar(&v)?;
    ensure!(
        inside(dir, Path::new("cuadros.csv"))?
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0),
        "Falta el registro de cuadros."
    );
    Ok(v)
}

fn fecha(id: &str) -> bool {
    id.len() == 15
        && id.bytes().enumerate().all(|(i, b)| {
            if i == 8 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

fn historial(root: &Path, actual: Option<&Path>) -> Result<Vec<Value>> {
    let base = inside(root, Path::new("benchmarks"))?;
    let mut lista = vec![];
    if !base.try_exists()? {
        return Ok(lista);
    }
    for entrada in fs::read_dir(&base)? {
        let entrada = entrada?;
        let id = entrada.file_name().to_string_lossy().into_owned();
        if !fecha(&id) || !entrada.file_type()?.is_dir() {
            continue;
        }
        let Ok(dir) = inside(&base, Path::new(&id)) else {
            continue;
        };
        if Some(dir.as_path()) == actual {
            continue;
        }
        let mut v =
            resultado(&dir).unwrap_or_else(|e| json!({"valida":false,"motivo":e.to_string()}));
        v["id"] = id.into();
        lista.push(v);
    }
    lista.sort_by(|a, b| b["id"].as_str().cmp(&a["id"].as_str()));
    Ok(lista)
}

#[tauri::command(async)]
pub fn listar_pruebas(app: State<'_, App>) -> Salida<Vec<Value>> {
    habilitada()
        .and_then(|_| historial(&app.root, app.prueba.lock().unwrap().as_deref()))
        .map_err(texto)
}

#[tauri::command(async)]
pub fn borrar_prueba(app: State<'_, App>, id: String) -> Salida<()> {
    (|| {
        habilitada()?;
        ensure!(fecha(&id), "Fecha no válida.");
        let activa = app.prueba.lock().unwrap();
        let dir = inside(&app.root, &Path::new("benchmarks").join(id))?;
        ensure!(Some(&dir) != activa.as_ref(), "La prueba sigue en marcha.");
        ensure!(
            ["resultado.json", "estado.json", "invalida", "cancelar"]
                .iter()
                .any(|n| dir.join(n).is_file()),
            "No es una prueba."
        );
        fs::remove_dir_all(dir)?;
        Ok(())
    })()
    .map_err(texto)
}

#[tauri::command(async)]
pub fn estado_prueba(app: State<'_, App>) -> Salida<Value> {
    habilitada().map_err(texto)?;
    let activa = app.prueba.lock().unwrap();
    if let Some(dir) = activa.as_ref() {
        let e = estado(dir).unwrap_or(Value::Null);
        return Ok(json!({"activa":true,"estado":e,"cancelando":dir.join("cancelar").exists()}));
    }
    Ok(
        json!({"activa":false,"abierto":app.jugando.load(Ordering::SeqCst) || launch::check_game_processes(&app.root).is_err()}),
    )
}

#[tauri::command(async)]
pub fn cancelar_prueba(app: State<'_, App>) -> Salida<()> {
    (|| {
        habilitada()?;
        let activa = app.prueba.lock().unwrap();
        let dir = activa.as_ref().context("La prueba ya terminó.")?;
        pedir_cancelar(dir)
    })()
    .map_err(texto)
}

// A second click must not turn into an error.
fn pedir_cancelar(dir: &Path) -> Result<()> {
    match fs::File::create_new(inside(dir, Path::new("cancelar"))?) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => Err(e.into()),
        _ => Ok(()),
    }
}

/// Nombre, tamaño y fecha de cada partida de Vulkan: si cambian, la prueba las ha tocado.
fn huella_partidas(dir: &Path) -> Vec<(std::path::PathBuf, u64, Option<std::time::SystemTime>)> {
    let mut lista = vec![];
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.metadata() {
            Ok(m) if m.is_dir() => lista.extend(huella_partidas(&e.path())),
            Ok(m) => lista.push((e.path(), m.len(), m.modified().ok())),
            Err(_) => {}
        }
    }
    lista.sort();
    lista
}

fn procesador() -> String {
    let mut nombre = Vec::new();
    for hoja in 0x8000_0002..=0x8000_0004 {
        let r = std::arch::x86_64::__cpuid(hoja);
        for palabra in [r.eax, r.ebx, r.ecx, r.edx] {
            nombre.extend(palabra.to_le_bytes());
        }
    }
    String::from_utf8_lossy(&nombre).trim_matches('\0').trim().to_owned()
}

/// El nombre de la carpeta es la hora UTC en que empezó: `20261231-211432`.
fn hora(id: &str) -> String {
    let p = |a: usize, b: usize| id.get(a..b).unwrap_or("00");
    format!("{}-{}-{}T{}:{}:{}Z", p(0, 4), p(4, 6), p(6, 8), p(9, 11), p(11, 13), p(13, 15))
}

fn ejecutar_vulkan(app: &App, dir: &Path) -> Result<()> {
    let partidas = crate::vulkan::carpeta(&app.root).join("saves");
    let antes = huella_partidas(&partidas);
    let equipo = app.hardware();
    let equipo = json!({"grafica": equipo.gpu.unwrap_or_default(), "controlador": "RADV, el de HNTR",
        "procesador": procesador(), "ram_mb": equipo.ram_mib});
    let inicio = hora(&dir.file_name().unwrap_or_default().to_string_lossy());
    let (cancelar, fin) = (std::sync::atomic::AtomicBool::new(false), std::sync::atomic::AtomicBool::new(false));
    let hecho = std::thread::scope(|s| {
        s.spawn(|| {
            while !fin.load(Ordering::Relaxed) {
                cancelar.store(dir.join("cancelar").exists(), Ordering::Relaxed);
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        });
        let hecho = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::vulkan::medir(&app.root, dir, &cancelar, equipo, inicio)));
        fin.store(true, Ordering::Relaxed);
        hecho.unwrap_or_else(|_| Err(anyhow::anyhow!("Fallo del lanzador.")))
    });
    ensure!(antes == huella_partidas(&partidas), "Las partidas de Vulkan cambiaron durante la prueba.");
    ensure!(!dir.join("cancelar").exists(), "Prueba cancelada.");
    hecho
}

fn ejecutar(app: &App, dir: &Path) -> Result<()> {
    let title = app.title_id();
    let antes = saves::save_fingerprints(&app.root, &title)?;
    let tmp = dir.join("temporal");
    fs::create_dir(&tmp)?;
    let fin = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<i32> {
        let data = tmp.join("data");
        fs::create_dir(&data)?;
        let config = tmp.join("lmb.toml");
        let original = inside(&app.root, Path::new("lmb.toml"))?;
        if original.try_exists()? {
            fs::copy(original, &config)?;
        } else {
            fs::write(&config, LmbConfig::default().document().to_toml())?;
        }
        let hechos = serde_json::to_string(&app.hardware())?;
        ensure!(!dir.join("cancelar").exists(), "Prueba cancelada.");
        launch::play_with_vars(
            &app.root,
            Some(&hechos),
            &[
                ("LARP_BENCH_ROUTE", "hntr-completo"),
                ("LARP_BENCH_AUTOSTART", "1"),
                ("LARP_BENCH_RESULT", dir.to_str().context("Ruta no válida")?),
                ("LARP_DATA_DIR", data.to_str().context("Carpeta no válida")?),
                ("LARP_CONFIG", config.to_str().context("Archivo no válido")?),
            ],
        )
    }));
    let borrado = fs::remove_dir_all(&tmp);
    ensure!(
        antes
            == saves::save_fingerprints(&app.root, &title)
                .context("No se pudieron verificar las partidas.")?,
        "Las partidas cambiaron durante la prueba."
    );
    borrado.context("No se pudieron borrar los archivos temporales.")?;
    ensure!(!dir.join("cancelar").exists(), "Prueba cancelada.");
    let codigo = fin.unwrap_or_else(|_| Err(anyhow::anyhow!("Fallo del lanzador.")))?;
    ensure!(
        codigo == 0,
        "El juego se cerró de forma inesperada ({codigo})."
    );
    Ok(())
}

#[tauri::command(async)]
pub fn empezar_prueba(handle: AppHandle, app: State<'_, App>) -> Salida<String> {
    (|| {
        habilitada()?;
        let _guard = app.guardar.lock().unwrap();
        // Mide el motor elegido, con sus ajustes.
        let vulkan = crate::vulkan::elegido(&app.root);
        let _lock = app.reservar()?;
        if !vulkan {
            ensure!(
                matches!(
                    native_setup::setup_status(&app.root),
                    native_setup::SetupStatus::Ready
                ),
                "Prepara primero el juego."
            );
            let origen = native_setup::recorded_source(&app.root).context("Falta el juego.")?;
            native_setup::require_texture_bake(&app.root, &origen)?;
        }
        let mut activa = app.prueba.lock().unwrap();
        ensure!(activa.is_none(), "Ya hay una prueba en marcha.");
        let id = saves::timestamp_slug();
        let base = inside(&app.root, Path::new("benchmarks"))?;
        fs::create_dir_all(&base)?;
        let dir = base.join(&id);
        fs::create_dir(&dir)?;
        ensure!(
            !app.jugando.swap(true, Ordering::SeqCst),
            "El juego ya está abierto."
        );
        *activa = Some(dir.clone());
        drop(_lock);
        std::thread::spawn(move || {
            let app = handle.state::<App>();
            let fin =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if vulkan { ejecutar_vulkan(&app, &dir) } else { ejecutar(&app, &dir) }))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("Se interrumpió la prueba.")));
            let mut activa = app.prueba.lock().unwrap();
            if let Err(e) = fin {
                let motivo = falta_archivo(&app.root).unwrap_or_else(|| texto(e));
                launch::launcher_log(&app.root, &motivo);
                use std::io::Write;
                let _ = fs::File::create_new(dir.join("invalida"))
                    .and_then(|mut f| f.write_all(motivo.as_bytes()));
            }
            *activa = None;
            app.jugando.store(false, Ordering::SeqCst);
        });
        Ok(id)
    })()
    .map_err(texto)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ejemplo(dir: &Path) -> Result<Value> {
        fs::create_dir_all(dir)?;
        let total = json!({"media_fps":40,"bajo1_fps":30,"bajo01_fps":28,"peor_ms":45,
            "p99_ms":33,"cuadros":100,"mostrados_fps":null,"gpu_pct":null,
            "cpu_pct":null,"vram_mb":null,"ram_mb":null,"por_encima_28_57_pct":10});
        let escenas: Vec<_> = (1..=7)
            .map(|i| {
                let mut e = total.clone();
                e["nombre"] = format!("Zona {i}").into();
                e
            })
            .collect();
        let v = json!({"version_formato":1,"ruta":"hntr_completo_v1","version_hntr":"1.3.0",
            "valida":true,"motivo":null,"inicio":"2026-01-01T12:00:00Z","duracion_s":420,
            "equipo":{"grafica":"","controlador":"","procesador":"","ram_mb":0},
            "ajustes":{"resolucion_salida":"","resolucion_interna":"","escalador":"",
                "generacion":"","rt_quality":"","ray_regeneration":false,"hdr":false},
            "total":total,"escenas":escenas});
        fs::write(dir.join("resultado.json"), v.to_string())?;
        fs::write(
            dir.join("estado.json"),
            json!({"fase":"terminada","escena":7,
            "escenas":7,"avance":1,"nombre":"Zona 7","error":null})
            .to_string(),
        )?;
        fs::write(dir.join("cuadros.csv"), "ms\n25\n")?;
        Ok(v)
    }

    #[test]
    fn historial_completa_cortada_cancelada() -> Result<()> {
        let d = tempfile::tempdir()?;
        let base = d.path().join("benchmarks");
        let a = base.join("20260101-120000");
        let b = base.join("20260102-120000");
        let c = base.join("20260103-120000");
        ejemplo(&a)?;
        ejemplo(&b)?;
        ejemplo(&c)?;
        fs::write(b.join("resultado.json"), "{")?;
        fs::File::create_new(c.join("cancelar"))?;
        let lista = historial(d.path(), None)?;
        assert_eq!(lista.len(), 3);
        assert_eq!(lista[0]["motivo"], "Prueba cancelada.");
        assert_eq!(lista[1]["valida"], false);
        assert_eq!(lista[2]["valida"], true);
        assert_eq!(historial(d.path(), Some(&a))?.len(), 2);
        assert!(!fecha("../20260101-120000"));
        Ok(())
    }

    #[test]
    fn la_hora_sale_del_nombre_de_la_carpeta() {
        assert_eq!(hora("20261231-211432"), "2026-12-31T21:14:32Z");
        assert!(!procesador().is_empty());
    }

    #[test]
    fn estado_a_medio_escribir_y_cancelar_dos_veces() -> Result<()> {
        let d = tempfile::tempdir()?;
        ejemplo(d.path())?;
        fs::write(d.path().join("estado.json"), r#"{"fase":"esce"#)?;
        assert!(estado(d.path()).is_err());
        assert_eq!(resultado(d.path()).unwrap_err().to_string(), "Estado incompleto.");
        pedir_cancelar(d.path())?;
        pedir_cancelar(d.path())?;
        assert!(d.path().join("cancelar").is_file());
        Ok(())
    }

    #[test]
    fn rechaza_version_ruta_datos_incompletos_y_falta_de_foco() -> Result<()> {
        let d = tempfile::tempdir()?;
        let v = ejemplo(d.path())?;
        for (campo, valor) in [
            ("version_formato", json!(2)),
            ("ruta", json!("otra")),
            ("escenas", json!([])),
        ] {
            let mut mala = v.clone();
            mala[campo] = valor;
            assert!(validar(&mala).is_err());
        }
        let mut incompleta = v.clone();
        incompleta["escenas"][0]
            .as_object_mut()
            .unwrap()
            .remove("gpu_pct");
        assert!(validar(&incompleta).is_err());
        let mut sin_foco = v;
        sin_foco["valida"] = false.into();
        sin_foco["motivo"] = "Se perdió el foco".into();
        assert_eq!(
            validar(&sin_foco).unwrap_err().to_string(),
            "Se perdió el foco"
        );
        Ok(())
    }
}
