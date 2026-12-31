//! Compilar antes de jugar los pipelines que el juego pediría al abrir (`larp precompile`).
//!
//! La orden guarda cada pipeline por el nombre de su contenido en el mismo paquete que lee el
//! arranque (`<caché>\pipelines\blobs-windows-v1-<gráfica>-<controlador>-plain`). Para que los
//! nombres coincidan recibe las variables y las carpetas con las que arrancaría el juego
//! (`launch::pipeline_plan`) y aplica `lmb.toml` como él. Lo ya compilado se salta, así que
//! pausar y seguir, o repetirlo tras cambiar el controlador o los shaders, continúa solo.

use super::*;
use std::{ffi::OsString, sync::atomic::AtomicBool};

/// Con `1`, «Preparar» termina compilando los pipelines. Apagada de fábrica.
pub const PREPARE_PIPELINES_VAR: &str = "LARP_PREPARE_PIPELINES";

pub fn prepare_pipelines_enabled() -> bool {
    std::env::var_os(PREPARE_PIPELINES_VAR).is_some_and(|value| value == "1")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipelineOutcome {
    /// La instalación no trae `hntr-precompile.exe`.
    NoTool,
    /// Todavía no hay lista de pipelines: se compilan al jugar.
    NoRecipes,
    Compiled {
        made: u64,
        kept: u64,
    },
    /// No impide jugar: el arranque compila lo que falte.
    Failed(String),
}

#[derive(Debug, PartialEq, Eq)]
enum Line {
    Skipped,
    /// Ya compilados y por compilar.
    Plan {
        warm: u64,
        pending: u64,
    },
    Progress(u64),
    Summary {
        made: u64,
        kept: u64,
    },
}

fn parse(line: &str) -> Option<Line> {
    let rest = line.strip_prefix("precompile: ")?;
    if rest.starts_with("skipped (") {
        return Some(Line::Skipped);
    }
    let field = |suffix: &str| {
        rest.split(", ")
            .find_map(|part| part.strip_suffix(suffix)?.parse::<u64>().ok())
    };
    if let (Some(warm), Some(pending)) = (field(" already compiled"), field(" to compile")) {
        return Some(Line::Plan { warm, pending });
    }
    let value = |key: &str| {
        rest.split(' ')
            .find_map(|part| part.strip_prefix(key)?.parse::<u64>().ok())
    };
    if let (Some(made), Some(kept)) = (value("made="), value("skipped_warm=")) {
        return Some(Line::Summary { made, kept });
    }
    let (count, tail) = rest.split_once(' ')?;
    let (done, _) = count.split_once('/')?;
    tail.starts_with("compiled,")
        .then(|| done.parse::<u64>().ok().map(Line::Progress))?
}

fn record(root: &Path, journal: &SetupJournal, hw: &discover::Hardware) -> PipelineRecord {
    PipelineRecord {
        done: false,
        gpu: hw.gpu.clone(),
        driver: hw.driver,
        runtime_sha256: journal
            .conversion
            .as_ref()
            .map(|key| key.runtime_sha256.clone())
            .unwrap_or_default(),
        hdr: store::load_lmb(root).is_ok_and(|cfg| ShaderSettings::of(&cfg).hdr),
    }
}

/// Se compilaron alguna vez y ahora falta algo: quedó a medias, o cambiaron la gráfica, su
/// controlador, el motor o el HDR.
pub fn pipelines_outdated(root: &Path, hw: &discover::Hardware) -> bool {
    let Ok(Some(journal)) = SetupJournal::load(root) else {
        return false;
    };
    let Some(last) = &journal.pipelines else {
        return false;
    };
    // Sin dato de la gráfica no se avisa: no se sabe si cambió.
    let changed = |before: bool, now: bool, same: bool| before && now && !same;
    let now = record(root, &journal, hw);
    !last.done
        || changed(last.gpu.is_some(), now.gpu.is_some(), last.gpu == now.gpu)
        || changed(
            last.driver.is_some(),
            now.driver.is_some(),
            last.driver == now.driver,
        )
        || last.runtime_sha256 != now.runtime_sha256
        || last.hdr != now.hdr
}

fn save_record(root: &Path, hw: &discover::Hardware, done: bool) -> Result<()> {
    let mut journal = SetupJournal::load(root)?.context("Setup has not been run")?;
    journal.pipelines = Some(PipelineRecord {
        done,
        ..record(root, &journal, hw)
    });
    journal.save(root)
}

/// Última etapa de «Preparar», después de [`bake_texture_packs`].
pub fn compile_pipelines(
    request: &SetupRequest,
    hw: &discover::Hardware,
    runner: &dyn ToolRunner,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(SetupProgress),
) -> Result<PipelineOutcome> {
    let root =
        resolved_root(&request.install_dir).context("Cannot open the installation folder")?;
    let _setup = wait_out_contention(|| lock(&root, SETUP_LOCK))
        .context("Setup is already running for this installation")?;
    // El arranque toma este mismo cerrojo: mientras dure, el juego no se abre.
    let _textures = texture_bake_lock(&root)
        .context("This installation is playing or already baking texture packs")?;
    launch::ensure_idle(&root)?;
    let program = root.join(PIPELINE_COMPILER);
    if !program.is_file() {
        return Ok(PipelineOutcome::NoTool);
    }
    let plan = launch::pipeline_plan(&root, hw)?;
    let mut log = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(root.join("logs").join(SETUP_LOG))
        .ok();
    let mut args: Vec<OsString> = vec!["precompile".into()];
    for (flag, path) in [
        ("--cache-dir", &plan.cache_dir),
        ("--settings", &plan.settings_ini),
        ("--config", &root.join("lmb.toml")),
        ("--title-exe", &plan.title_exe),
    ] {
        args.push(flag.into());
        args.push(path.into());
    }
    args.push("--skip-missing-catalog".into());
    // Una instalación nueva: las recetas del paquete, con los shaders del juego del usuario.
    let recipes = root.join(RECIPES_DIR);
    if recipes.join("created-pipelines.bin").is_file() {
        args.push("--recipes".into());
        args.push(recipes.into());
        args.push("--game".into());
        args.push(plan.game_dir.into());
    }
    if let Some(log) = &mut log {
        let _ = writeln!(
            log,
            "{PREPARE_PIPELINES_VAR}=1: {PIPELINE_COMPILER} {args:?}"
        );
    }
    save_record(&root, hw, false)?;
    let mut say = |done: u64, total: u64| {
        on_progress(SetupProgress {
            stage: SetupStage::CompilingPipelines,
            step_index: 1,
            step_total: 1,
            item_current: done,
            item_total: total,
            message: "Compiling pipelines".into(),
            bytes_done: 0,
            bytes_total: 0,
        });
    };
    say(0, 0);
    let command = ToolCommand {
        tool: Tool::PipelineCompiler,
        program,
        args,
        working_dir: root.clone(),
        env: plan.vars,
    };
    let (mut warm, mut total, mut made, mut kept, mut skipped) = (0, 0, 0, 0, false);
    let mut errors = Vec::new();
    let exit = runner.run(&command, cancel, &mut |stream, line| {
        if let Some(log) = &mut log {
            let _ = writeln!(log, "{line}");
        }
        match parse(line) {
            Some(Line::Skipped) => skipped = true,
            Some(Line::Plan {
                warm: ready,
                pending,
            }) => {
                (warm, total) = (ready, ready + pending);
                say(warm, total);
            }
            Some(Line::Progress(done)) => say(warm + done, total),
            Some(Line::Summary {
                made: new,
                kept: old,
            }) => (made, kept) = (new, old),
            None => {
                if stream == ToolStream::Stderr && line.starts_with("Error") {
                    errors.push(line.to_owned());
                }
            }
        }
    })?;
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(SetupCancelled.into());
    }
    if !exit.success() {
        let code = exit
            .code
            .map_or("no exit code".into(), |code| format!("exit code {code}"));
        return Ok(PipelineOutcome::Failed(format!(
            "{PIPELINE_COMPILER}: {code}. {}",
            errors.join(" ")
        )));
    }
    save_record(&root, hw, true)?;
    if skipped {
        return Ok(PipelineOutcome::NoRecipes);
    }
    say(total, total);
    Ok(PipelineOutcome::Compiled { made, kept })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_setup::testing::{Install, put};

    #[test]
    fn reads_the_lines_of_the_precompile_command() {
        assert_eq!(
            parse(
                "precompile: 90 recipes listed, 88 chosen, 8 already compiled, 80 to compile, 2 without shaders"
            ),
            Some(Line::Plan {
                warm: 8,
                pending: 80
            })
        );
        assert_eq!(
            parse("precompile: 40/80 compiled, 40 made, 0 faulty, 12.5/s"),
            Some(Line::Progress(40))
        );
        assert_eq!(
            parse(
                "precompile: compiled=80 made=79 skipped_warm=8 faulty_skipped=1 wall_s=3.00 rate_per_s=26.7"
            ),
            Some(Line::Summary { made: 79, kept: 8 })
        );
        assert_eq!(
            parse(
                "precompile: skipped (no created-pipelines.bin in C:\\x yet; first boot builds on demand)"
            ),
            Some(Line::Skipped)
        );
        for other in [
            "precompile: translated 3 of 3 shaders (0 failed) and 0 quad mask variants in 1.0 s",
            "precompile: workers finished 80 records in 3.00 s",
            "something else",
        ] {
            assert_eq!(parse(other), None, "{other}");
        }
    }

    fn hardware(driver: u64) -> discover::Hardware {
        discover::Hardware {
            vendor: Some(0x1002),
            gpu: Some("Radeon".into()),
            driver: Some(driver),
            ..Default::default()
        }
    }

    #[test]
    fn compiles_with_the_game_environment_and_notices_a_new_driver() {
        let install = Install::new();
        install.set_up();
        let request = install.request();
        let run = |events: &mut Vec<(u64, u64)>| {
            compile_pipelines(
                &request,
                &hardware(1),
                &install.tools,
                &install.tools.cancel,
                &mut |p| events.push((p.item_current, p.item_total)),
            )
        };
        let mut events = Vec::new();
        assert_eq!(run(&mut events).unwrap(), PipelineOutcome::NoTool);
        assert!(!pipelines_outdated(&install.root, &hardware(2)));

        put(&install.root.join(PIPELINE_COMPILER), "precompile");
        assert_eq!(
            run(&mut events).unwrap(),
            PipelineOutcome::Compiled { made: 3, kept: 1 }
        );
        assert_eq!(events, [(0, 0), (1, 4), (3, 4), (4, 4)]);
        let (args, env) = install.tools.precompiled();
        assert!(!args.iter().any(|arg| arg == "--recipes"), "the package brought none");
        for flag in [
            "--cache-dir",
            "--settings",
            "--config",
            "--title-exe",
            "--skip-missing-catalog",
        ] {
            assert!(args.iter().any(|arg| arg == flag), "{flag} {args:?}");
        }
        let value = |key: &str| env.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        let cache = value("LARP_CACHE_DIR").unwrap();
        let after = |flag: &str| &args[args.iter().position(|a| a == flag).unwrap() + 1];
        assert_eq!(after("--cache-dir"), cache);
        assert_eq!(value("LARP_REBAR_UPLOADED"), Some("1"));
        assert!(after("--settings").ends_with("settings.ini"));

        assert!(!pipelines_outdated(&install.root, &hardware(1)));
        assert!(pipelines_outdated(&install.root, &hardware(2)));
        // Sin versión de controlador no se sabe si cambió.
        let unknown = discover::Hardware {
            driver: None,
            ..hardware(1)
        };
        assert!(!pipelines_outdated(&install.root, &unknown));
    }

    #[test]
    fn old_settings_choose_the_folder_before_there_is_a_lmb_toml() {
        let install = Install::new();
        install.set_up();
        let _ = fs::remove_file(install.root.join("lmb.toml"));
        let elsewhere = install.root.join("elsewhere");
        put(
            &install.root.join("env.ini"),
            format!("LARP_PIPELINE_CACHE_DIR = {}\n", elsewhere.display()),
        );
        put(&install.root.join(PIPELINE_COMPILER), "precompile");
        compile_pipelines(
            &install.request(),
            &hardware(1),
            &install.tools,
            &install.tools.cancel,
            &mut |_| {},
        )
        .unwrap();
        assert!(install.root.join("lmb.toml").is_file());
        let (_, env) = install.tools.precompiled();
        assert!(env.contains(&(
            "LARP_PIPELINE_CACHE_DIR".into(),
            elsewhere.display().to_string()
        )));
    }

    #[test]
    fn a_pause_leaves_the_pipelines_pending() {
        let install = Install::new();
        install.set_up();
        put(&install.root.join(PIPELINE_COMPILER), "precompile");
        install.tools.cancel_when_starting.set(Some("precompile"));
        let paused = compile_pipelines(
            &install.request(),
            &hardware(1),
            &install.tools,
            &install.tools.cancel,
            &mut |_| {},
        );
        assert!(paused.unwrap_err().is::<SetupCancelled>());
        assert!(pipelines_outdated(&install.root, &hardware(1)));
    }
}
