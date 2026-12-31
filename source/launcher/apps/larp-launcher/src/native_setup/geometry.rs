//! La geometría, las animaciones y las rutas ya descomprimidas (`packs-rpf`): prepararlas,
//! borrarlas y decir cuánto ocupa cada cosa que HNTR prepara.
//!
//! Las hace `larp-baker rpf-bake`, que continúa donde quedó y deja siempre 40 GB libres. El juego
//! las usa solo con el ajuste «Geometría preparada»; lo que falte lo lee de sus archivos.

use super::*;
use std::{ffi::OsString, sync::atomic::AtomicBool};

/// Lo que ocupa preparada entera, aproximado: para avisar antes de empezar.
pub const GEOMETRY_BYTES: u64 = 127_000_000_000;

/// Archivos del juego que no se convierten: sonido, vídeos y los rayos de la consola.
const SKIPPED: [&str; 3] = ["audio.rpf", "movies.rpf", "core_bvh4.rpf"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiskUse {
    pub textures: u64,
    pub geometry: u64,
    pub shaders: u64,
    /// Sitio libre en el disco de la instalación.
    pub free: Option<u64>,
}

/// No sigue enlaces ni uniones: lo que esté en otro sitio no se cuenta.
pub fn disk_use(root: &Path) -> DiskUse {
    let size = |relative: &str| mods::measure_path(&root.join(relative)).0;
    DiskUse {
        textures: size(PACKS_DIR),
        geometry: size(RPF_PACKS_DIR),
        // Sin `cache\lanzador`, que son los datos de la ventana.
        shaders: size(BAKED_CACHE_DIR) + size("cache/juego"),
        free: free_bytes(root),
    }
}

fn free_bytes(dir: &Path) -> Option<u64> {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
    let mut free = 0;
    // SAFETY: a terminated path and one live output.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir), Some(&mut free), None, None) }
        .ok()
        .map(|()| free)
}

/// `RPF_PROGRESS hechas total bytes segundos`.
fn progress(line: &str) -> Option<(u64, u64, u64)> {
    let mut words = line.strip_prefix("RPF_PROGRESS ")?.split_ascii_whitespace();
    let mut next = || words.next()?.parse::<u64>().ok();
    Some((next()?, next()?, next()?))
}

/// Los cerrojos de «Preparar» y del arranque: mientras duren, el juego no se abre.
fn reserve(root: &Path) -> Result<(fs::File, TextureBakeLock)> {
    let setup = wait_out_contention(|| lock(root, SETUP_LOCK))
        .context("Setup is already running for this installation")?;
    let textures = texture_bake_lock(root)
        .context("This installation is playing or already baking texture packs")?;
    launch::ensure_idle(root)?;
    Ok((setup, textures))
}

/// Prepara lo que falte en `packs-rpf`. Cancelar la pausa: lo hecho se conserva.
pub fn bake_geometry(
    request: &SetupRequest,
    runner: &dyn ToolRunner,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(SetupProgress),
) -> Result<()> {
    let root =
        resolved_root(&request.install_dir).context("Cannot open the installation folder")?;
    let _locks = reserve(&root)?;
    let tools_dir = std::path::absolute(&request.tools_dir)?;
    let program = tools_dir.join(NativeNames::of_tools(&tools_dir).texture_baker);
    ensure!(
        program.is_file(),
        "This installation is missing the tool that prepares geometry. Update or reinstall the launcher package"
    );
    check_output(&root.join(RPF_PACKS_DIR))?;
    let mut args: Vec<OsString> = vec!["rpf-bake".into()];
    args.push("--game-dir".into());
    args.push(request.source_dir.clone().into());
    args.push("--out-dir".into());
    args.push(root.join(RPF_PACKS_DIR).into());
    for archive in SKIPPED {
        args.push("--skip".into());
        args.push(archive.into());
    }
    let mut say = |done: u64, total: u64, bytes: u64| {
        on_progress(SetupProgress {
            stage: SetupStage::PreparingGeometry,
            step_index: 1,
            step_total: 1,
            item_current: done,
            item_total: total,
            message: "Preparing geometry".into(),
            bytes_done: bytes,
            bytes_total: 0,
        });
    };
    say(0, 0, 0);
    let command = ToolCommand {
        tool: Tool::TextureBaker,
        program,
        args,
        working_dir: root.clone(),
        env: Vec::new(),
    };
    let mut errors = Vec::new();
    let exit = runner.run(&command, cancel, &mut |stream, line| {
        if let Some((done, total, bytes)) = progress(line) {
            say(done, total, bytes);
        } else if stream == ToolStream::Stderr && !line.trim().is_empty() {
            errors.push(line.trim().to_owned());
        }
    })?;
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(SetupCancelled.into());
    }
    ensure!(
        exit.success(),
        "Preparing geometry stopped with {}. {}",
        exit.code
            .map_or("no exit code".into(), |code| format!("exit code {code}")),
        errors.join(" ")
    );
    Ok(())
}

/// Borra las piezas de `packs-rpf` y las carpetas que queden vacías. No sigue ningún enlace ni
/// toca otro tipo de archivo.
pub fn delete_geometry(root: &Path) -> Result<()> {
    let root = resolved_root(root)?;
    let _locks = reserve(&root)?;
    let dir = root.join(RPF_PACKS_DIR);
    if !dir.try_exists()? {
        return Ok(());
    }
    no_link(&dir)
        .context("packs-rpf is a link to another place. Delete its contents there by hand")?;
    remove_pieces(&dir, &dir)?;
    let _ = fs::remove_dir(&dir);
    Ok(())
}

/// El baker crea y trunca sus temporales: a través de un enlace escribiría fuera de la
/// instalación. Se rechaza cualquiera, y los temporales a medias se quitan antes.
fn check_output(out: &Path) -> Result<()> {
    no_link(out)
        .context("packs-rpf is a link to another place. Remove the link, then try again")?;
    if !out.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(out)? {
        let path = entry?.path();
        no_link(&path).with_context(|| {
            format!(
                "{} is a link to another place. Remove the link, then try again",
                path.display()
            )
        })?;
        if path.is_dir() {
            check_output(&path)?;
        } else if is_part(&path) {
            fs::remove_file(&path).with_context(|| format!("Cannot remove {}", path.display()))?;
        }
    }
    Ok(())
}

/// Justo antes de borrar: ninguna carpeta desde `packs-rpf` hasta `dir` se ha vuelto un enlace.
fn still_inside(base: &Path, dir: &Path) -> Result<()> {
    for folder in dir
        .ancestors()
        .take_while(|folder| folder.starts_with(base))
    {
        no_link(folder).with_context(|| format!("{} became a link", folder.display()))?;
    }
    Ok(())
}

fn remove_pieces(base: &Path, dir: &Path) -> Result<()> {
    still_inside(base, dir)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if no_link(&path).is_err() {
            continue;
        }
        if entry.file_type()?.is_dir() {
            remove_pieces(base, &path)?;
            still_inside(base, dir)?;
            // Falla, y se queda, si guarda algo que no es una pieza.
            let _ = fs::remove_dir(&path);
        } else if is_piece(&path) {
            still_inside(base, dir)?;
            fs::remove_file(&path).with_context(|| format!("Cannot remove {}", path.display()))?;
        }
    }
    Ok(())
}

fn lower_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn is_part(path: &Path) -> bool {
    lower_name(path).ends_with(".rpp.part")
}

fn is_piece(path: &Path) -> bool {
    lower_name(path).ends_with(".rpp") || is_part(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_setup::testing::{Install, put};

    #[test]
    fn reads_the_progress_of_the_baker() {
        assert_eq!(progress("RPF_PROGRESS 3 167 1234 9"), Some((3, 167, 1234)));
        assert_eq!(progress("rpf-bake PASS archives=1"), None);
        assert_eq!(progress("RPF_PROGRESS 3"), None);
    }

    #[test]
    fn bakes_the_source_into_the_installation_without_the_skipped_archives() {
        let install = Install::new();
        let mut seen = Vec::new();
        bake_geometry(
            &install.request(),
            &install.tools,
            &install.tools.cancel,
            &mut |p| seen.push((p.item_current, p.item_total, p.bytes_done)),
        )
        .unwrap();
        assert_eq!(seen, [(0, 0, 0), (1, 2, 100), (2, 2, 200)]);
        let calls = install.tools.calls.borrow();
        let (tool, args) = calls.last().unwrap();
        assert_eq!(*tool, Tool::TextureBaker);
        assert_eq!(args[0], "rpf-bake");
        assert!(
            args.windows(2)
                .any(|a| a[0] == "--out-dir" && a[1].ends_with(RPF_PACKS_DIR))
        );
        for archive in SKIPPED {
            assert!(args.windows(2).any(|a| a[0] == "--skip" && a[1] == archive));
        }
    }

    #[test]
    fn baking_refuses_a_junction_and_drops_half_made_parts() {
        let install = Install::new();
        let packs = install.root.join(RPF_PACKS_DIR);
        let outside = install.root.join("outside");
        put(&outside.join("000.rpp.part"), "not ours to truncate");
        put(&packs.join("levels/001.rpp.part"), "half");
        let junction = packs.join("levels/linked");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&junction, &outside])
            .output()
            .unwrap();
        assert!(made.status.success());
        let bake = || {
            bake_geometry(
                &install.request(),
                &install.tools,
                &install.tools.cancel,
                &mut |_| {},
            )
        };
        assert!(bake().is_err());
        assert!(
            install.tools.calls.borrow().is_empty(),
            "the baker was not started"
        );
        assert!(outside.join("000.rpp.part").is_file());

        fs::remove_dir(&junction).unwrap();
        bake().unwrap();
        assert!(!packs.join("levels/001.rpp.part").exists());
    }

    #[test]
    fn deleting_removes_only_pieces_and_follows_no_junction() {
        let install = Install::new();
        let packs = install.root.join(RPF_PACKS_DIR);
        put(&packs.join("levels/000.rpp"), "piece");
        put(&packs.join("levels/001.rpp.part"), "half");
        put(&packs.join("notes/mine.txt"), "keep");
        let outside = install.root.join("outside");
        put(&outside.join("000.rpp"), "not ours to remove");
        let junction = packs.join("linked");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&junction, &outside])
            .output()
            .unwrap();
        assert!(made.status.success());

        delete_geometry(&install.root).unwrap();
        assert!(!packs.join("levels").exists());
        assert!(packs.join("notes/mine.txt").is_file());
        assert!(outside.join("000.rpp").is_file());
        assert!(junction.join("000.rpp").is_file());
        assert_eq!(disk_use(&install.root).geometry, 4);

        // La propia carpeta como enlace: no se toca nada.
        fs::remove_dir(&junction).unwrap();
        fs::remove_dir_all(&packs).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&packs, &outside])
            .output()
            .unwrap();
        assert!(made.status.success());
        assert!(delete_geometry(&install.root).is_err());
        assert!(outside.join("000.rpp").is_file());
        fs::remove_dir(&packs).unwrap();
    }
}
