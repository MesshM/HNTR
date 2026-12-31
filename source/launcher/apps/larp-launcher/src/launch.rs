use super::*;
use discover::{LaunchTarget, Release};
use larp_settings::lmb_config::{LmbConfig, is_retired_ownership_override};
use larp_settings_core::lock::{LockProbe, classify_marker, lock_path};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PrewarmProgress {
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub done: u32,
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub pid: u32,
}

/// Read the engine's atomic `--progress-file` (`logs/prewarm-progress.json`) for the Launching view.
pub fn read_prewarm_progress(root: &Path) -> Option<PrewarmProgress> {
    let path = inside(root, Path::new("logs/prewarm-progress.json")).ok()?;
    let bytes = read(&path, 65536).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn same_installation(root: &Path, image: Option<&Path>) -> Result<bool> {
    let Some(path) = image.and_then(|p| p.canonicalize().ok()) else {
        eprintln!("warning: running game image could not be identified");
        return Ok(false);
    };
    Ok(path.starts_with(root.canonicalize()?))
}
#[test]
fn positive_match_only() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    assert!(!same_installation(r, None).unwrap());
    assert!(!same_installation(r, Some(&r.join("unknown"))).unwrap());
    assert!(same_installation(r, Some(r)).unwrap())
}
/// Enumerate processes only on the startup worker, refresh workers, or
/// for an explicit operation such as launch. Never cache the settings lock.
pub fn check_game_processes(root: &Path) -> Result<()> {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    let candidates: Vec<_> = sys
        .processes()
        .values()
        .filter(|p| is_game_process(p.name()))
        .map(|p| p.pid())
        .collect();
    if !candidates.is_empty() {
        sys.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&candidates),
            true,
            sysinfo::ProcessRefreshKind::nothing()
                .with_cmd(sysinfo::UpdateKind::Always)
                .with_exe(sysinfo::UpdateKind::Always),
        );
    }
    for p in sys.processes().values() {
        if is_game_process(p.name()) {
            // The read-only profile/cpu-variant queries use the same executable as the game.
            if p.cmd()
                .get(1)
                .is_some_and(|arg| arg == "nv-profile" || arg == "cpu-variant")
            {
                continue;
            }
            ensure!(
                !same_installation(root, p.exe())?,
                GameRunning {
                    since: Some(p.start_time())
                }
            )
        }
    }
    Ok(())
}

/// The game holds this installation, so files the launcher shares with it must not change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameRunning {
    pub since: Option<u64>,
}

impl std::fmt::Display for GameRunning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("game already running at this installation")?;
        match self.since {
            Some(since) => write!(f, " since {since}"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for GameRunning {}

pub fn ensure_idle(root: &Path) -> Result<()> {
    ensure_idle_with(root, || check_game_processes(root))
}

pub fn ensure_settings_idle(root: &Path, process_running: bool) -> Result<()> {
    ensure_idle_with(root, || {
        ensure!(!process_running, GameRunning { since: None });
        Ok(())
    })
}

fn ensure_idle_with(root: &Path, check_processes: impl FnOnce() -> Result<()>) -> Result<()> {
    let marker = lock_path(&root.join("lmb.toml"));
    let marker = inside(
        root,
        Path::new(marker.file_name().context("settings lock name")?),
    )?;
    let stale = match fs::read(&marker) {
        Ok(bytes) => match classify_marker(
            std::str::from_utf8(&bytes).unwrap_or_default(),
            is_live_larp_pid,
        ) {
            LockProbe::Held(_) => anyhow::bail!(GameRunning { since: None }),
            LockProbe::Stale(_) => Some(bytes),
            LockProbe::Free => None,
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err).context("Read settings lock"),
    };
    check_processes()?;
    // Recheck after the process scan in case a game claimed settings in the meantime.
    match fs::read(&marker) {
        Ok(current) if stale.as_ref() == Some(&current) => {
            let _ = fs::remove_file(marker);
        }
        Ok(current) => ensure!(
            !matches!(
                classify_marker(
                    std::str::from_utf8(&current).unwrap_or_default(),
                    is_live_larp_pid
                ),
                LockProbe::Held(_)
            ),
            GameRunning { since: None }
        ),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err).context("Recheck settings lock"),
    }
    Ok(())
}

fn is_larp_image(image: &Path) -> bool {
    image.file_name().is_some_and(|name| {
        if native_setup::is_package_tool(name) {
            return false;
        }
        let name = name.to_string_lossy().to_ascii_lowercase();
        (cfg!(not(windows)) && name == "larp")
            || name == discover::LEGACY_NATIVE_IMAGE
            || (name.starts_with("larp")
                && name.ends_with(".exe")
                && !name.starts_with("larp-launcher")
                && !name.starts_with("larp_launcher"))
    })
}

fn marker_start_matches(created_unix: u64, started_unix: u64) -> bool {
    // The engine records the time it claims settings, which can be after its
    // process creation. A reused PID was created after that claim. Allow one
    // second for timestamp resolution around the boundary.
    started_unix == 0 || created_unix <= started_unix.saturating_add(1)
}

#[cfg(windows)]
fn is_live_larp_pid(pid: u32, started_unix: u64) -> bool {
    use std::os::windows::ffi::OsStringExt;
    use windows::{
        Win32::{
            Foundation::{FILETIME, WAIT_TIMEOUT},
            System::Threading::{
                GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
                WaitForSingleObject,
            },
        },
        core::{Owned, PWSTR},
    };

    // Retain one handle for the name, creation time and liveness queries.
    unsafe {
        let Ok(handle) = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            pid,
        ) else {
            return false;
        };
        let handle = Owned::new(handle);
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        if QueryFullProcessImageNameW(
            *handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        )
        .is_err()
            || !is_larp_image(Path::new(&std::ffi::OsString::from_wide(
                &path[..len as usize],
            )))
        {
            return false;
        }

        if started_unix != 0 {
            let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
            if GetProcessTimes(*handle, &mut created, &mut exited, &mut kernel, &mut user).is_ok() {
                let ticks =
                    (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
                let created_unix = (ticks / 10_000_000).saturating_sub(11_644_473_600);
                if !marker_start_matches(created_unix, started_unix) {
                    return false;
                }
            }
        }
        WaitForSingleObject(*handle, 0) == WAIT_TIMEOUT
    }
}

#[cfg(not(windows))]
fn is_live_larp_pid(pid: u32, started_unix: u64) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    system.process(pid).is_some_and(|process| {
        !matches!(
            process.status(),
            ProcessStatus::Dead | ProcessStatus::Zombie
        ) && process.exe().is_some_and(is_larp_image)
            && marker_start_matches(process.start_time(), started_unix)
    })
}

fn is_game_process(name: &std::ffi::OsStr) -> bool {
    matches!(
        name.to_string_lossy().to_ascii_lowercase().as_str(),
        "larp.exe"
            | "larp-znver5.exe"
            | "larp-alderlake.exe"
            | "larp"
            | discover::LEGACY_NATIVE_IMAGE
    )
}

/// Build v0.7.0 engine CLI arguments with `--config <root>\lmb.toml` and
/// `--progress-file <root>\logs\prewarm-progress.json`.
pub fn args_v07(root: &Path, title: &Path, cfg: &LmbConfig) -> Result<Vec<String>> {
    let console = cfg.effective_console();
    ensure!(title.is_absolute() && matches!(console, "series-s" | "series-x"));
    let config_path = root.join("lmb.toml");
    let progress_path = root.join("logs").join("prewarm-progress.json");
    let mut args = vec![
        "run".into(),
        title.to_str().context("title")?.into(),
        "--execute".into(),
        "--console".into(),
        console.into(),
        "--config".into(),
        config_path.to_str().context("config path")?.into(),
        "--progress-file".into(),
        progress_path.to_str().context("progress path")?.into(),
    ];
    for (flag, value) in [
        ("--stream-budget", cfg.graphics.stream_budget),
        ("--card-budget", cfg.graphics.card_budget),
    ] {
        if value > 0 {
            args.extend([flag.into(), value.to_string()]);
        }
    }
    args.push("--".into());
    Ok(args)
}

struct NativeLaunch {
    ready: native_setup::NativeReady,
    source: native_setup::SourceFiles,
    packs_sealed: bool,
}

fn is_overridden(cfg: &LmbConfig, key: &str) -> bool {
    cfg.overrides
        .keys()
        .any(|name| name.trim().eq_ignore_ascii_case(key))
}

fn absolute_text(root: &Path, path: impl AsRef<Path>) -> Result<String> {
    let path = root.join(path);
    ensure!(path.is_absolute(), "{} is not a full path", path.display());
    Ok(path
        .to_str()
        .with_context(|| format!("{} is not valid Unicode", path.display()))?
        .to_owned())
}

impl NativeLaunch {
    fn local_pack(&self, cfg: &LmbConfig) -> Option<&native_setup::LocalPack> {
        match &self.ready.shaders {
            native_setup::ReadyShaders::LocalPack(pack)
                if pack.hdr == native_setup::ShaderSettings::of(cfg).hdr =>
            {
                Some(pack)
            }
            _ => None,
        }
    }

    fn apply(
        &self,
        root: &Path,
        cfg: &LmbConfig,
        cache_dir: &Path,
        local_pack: Option<&native_setup::LocalPack>,
        vars: &mut Map<String>,
        warnings: &mut Vec<String>,
    ) -> Result<()> {
        let mut default = |key: &str, value: String| {
            if !is_overridden(cfg, key) {
                vars.insert(key.into(), value);
            }
        };
        if self.packs_sealed {
            default("LARP_TTPF_PACKS_SEAL", "preflight".into());
        }
        if native_setup::has_direct_storage(root) {
            default("LARP_PC_DSTORAGE", "1".into());
        } else {
            warnings.push(
                "The texture packs are not used because the DirectStorage files are missing beside the game"
                    .into(),
            );
        }
        for (key, directory) in [
            ("LARP_RPF_PACKS", root.join(native_setup::RPF_PACKS_DIR)),
            ("LARP_FSR_PATH", root.join("bin/fsr")),
            ("LARP_XESS_PATH", root.join("bin/xess")),
        ] {
            if directory.is_dir() && std::env::var_os(key).is_none() {
                default(key, absolute_text(root, directory)?);
            }
        }
        if let Some(pack) = local_pack {
            for (key, value) in &pack.switches {
                default(key, value.clone());
            }
            if let Some(path) = &pack.tune_table {
                default("LARP_SHADER_TUNE_JSON", absolute_text(root, path)?);
            }
        } else if matches!(self.ready.shaders, native_setup::ReadyShaders::LocalPack(_)) {
            warnings.push(
                "The pre-baked shaders were made with a different HDR setting, so shaders compile while you play. Pre-bake them again to use them"
                    .into(),
            );
        }
        if cfg.graphics.prewarm_tier != "full" {
            default("LARP_PREWARM_TIER", cfg.graphics.prewarm_tier.clone());
        }
        vars.entry("LARP_SHADER_PACK_ONLY".into())
            .or_insert_with(|| "0".into());
        let data_dir = vars
            .get("LARP_DATA_DIR")
            .map_or(Path::new("data"), Path::new);
        let data_dir = absolute_text(root, data_dir)?;
        let cache_dir = absolute_text(
            root,
            local_pack.map_or(cache_dir, |pack| pack.cache_dir.as_path()),
        )?;
        for (key, value) in [
            ("LARP_GAME_DIR", absolute_text(root, &self.source.dir)?),
            (
                "LARP_TTPF_PACKS",
                absolute_text(root, native_setup::PACKS_DIR)?,
            ),
            ("LARP_DATA_DIR", data_dir),
            ("LARP_CACHE_DIR", cache_dir),
            (
                "LARP_PROGRESS_FILE",
                absolute_text(root, Path::new("logs").join("prewarm-progress.json"))?,
            ),
            ("LARP_CONFIG", absolute_text(root, "lmb.toml")?),
        ] {
            vars.insert(key.into(), value);
        }
        vars.retain(|key, _| !is_retired_ownership_override(key));
        Ok(())
    }
}

/// `lmb.toml` como lo verá el arranque: la primera vez lo crea, importando los ajustes antiguos.
fn settings_for_start(
    root: &Path,
    lock: &fs::File,
    hw: &discover::Hardware,
    native: bool,
) -> Result<(LmbConfig, migrate::MigrationReport)> {
    let first_settings = native
        && !root.join("lmb.toml").try_exists()?
        && !root.join("options.ini").try_exists()?;
    // Ensure lmb.toml exists (migrating from legacy v0.6 once if needed)
    let (mut cfg, mig) = migrate::migrate_if_needed_locked_with_hardware(root, lock, Some(hw))?;
    if first_settings && cfg.graphics.prewarm_tier == "full" {
        cfg.graphics.prewarm_tier = "smart".into();
        if let Some(edit) = store::preview_lmb(root, &cfg)? {
            store::save_locked(root, &[edit])?;
        }
    }
    Ok((cfg, mig))
}

/// Con qué arrancaría el juego ahora, para compilar antes sus pipelines.
pub(crate) struct PipelinePlan {
    pub vars: Vec<(String, String)>,
    pub cache_dir: PathBuf,
    pub settings_ini: PathBuf,
    pub title_exe: PathBuf,
    pub game_dir: PathBuf,
}

/// Las mismas variables y carpetas que [`prepare_run`] da a una instalación nativa, sin abrir
/// nada. Los ajustes se resuelven como en el arranque: si aún no hay `lmb.toml`, se crea ya,
/// porque los antiguos pueden mandar los pipelines a otra carpeta.
pub(crate) fn pipeline_plan(root: &Path, hw: &discover::Hardware) -> Result<PipelinePlan> {
    let cfg = {
        let lock = lock(root, ".launcher-start.lock").context("Another launch or save is in progress")?;
        if root.join("settings-backup/pending.json").try_exists()? {
            store::recover_for_play(root)?;
        }
        let (mut cfg, _) = settings_for_start(root, &lock, hw, true)?;
        migrate::normalize_missing_shader_replace(root, &mut cfg);
        if let Some(edit) = store::preview_lmb(root, &cfg)? {
            store::save_locked(root, &[edit])?;
        }
        cfg
    };
    let ready = native_setup::recorded_state(root)?;
    let source = native_setup::launch_source(root, &ready)?;
    let packs_sealed = native_setup::require_texture_bake(root, &source.dir)?.sealed;
    let native = NativeLaunch {
        ready,
        source,
        packs_sealed,
    };
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let inherited = frontier::inherited_env_cache_dir();
    let mut host = frontier::Host::probe(hw.clone());
    if let Some(dir) = &inherited {
        host.inherited
            .entry("LARP_CACHE_DIR".into())
            .or_insert_with(|| dir.to_string_lossy().into_owned());
    }
    let (mut vars, mut warnings) = frontier::v07_env(root, &cfg, &host)?;
    let cache_dir = frontier::resolved_cache_dir_with_inherited(
        root,
        &cfg,
        local_app_data.as_deref(),
        inherited.as_deref(),
    );
    native.apply(root, &cfg, &cache_dir, native.local_pack(&cfg), &mut vars, &mut warnings)?;
    add_engine_defaults(root, &mut vars)?;
    let text = |key: &str| vars.get(key).map(PathBuf::from).with_context(|| format!("Missing {key}"));
    let cache_dir = text("LARP_CACHE_DIR")?;
    let title_id = discover::title_id(root, Some(&native.source.exe));
    let settings_ini = text("LARP_DATA_DIR")?.join(title_id).join("settings.ini");
    Ok(PipelinePlan {
        vars: vars.into_iter().collect(),
        cache_dir,
        settings_ini,
        title_exe: native.source.exe.clone(),
        game_dir: native.source.dir.clone(),
    })
}

/// Lo que el motor nativo pone por su cuenta al arrancar, antes de leer `lmb.toml`
/// (`apps/larp/src/direct.rs`, `initialize`): cambia los shaders que se compilan.
fn add_engine_defaults(root: &Path, vars: &mut Map<String>) -> Result<()> {
    let tune = root.join(native_setup::TUNE_TABLE);
    if tune.is_file() {
        vars.entry("LARP_SHADER_TUNE_JSON".into())
            .or_insert(absolute_text(root, tune)?);
    }
    let manifest = root.join(native_setup::MANIFEST_FILE);
    if manifest.is_file() {
        let manifest: serde_json::Value = serde_json::from_slice(&fs::read(manifest)?)
            .context("Cannot understand the installation manifest")?;
        if let Some(switches) = manifest
            .pointer("/flags/direct_shader_switches")
            .and_then(|v| v.as_object())
        {
            for (key, value) in switches {
                if let Some(value) = value.as_str() {
                    vars.entry(key.clone()).or_insert_with(|| value.to_owned());
                }
            }
        }
    }
    vars.entry("LARP_REBAR_UPLOADED".into())
        .or_insert_with(|| "1".into());
    Ok(())
}

/// How many crashed sessions' logs are kept.
pub(crate) const CRASHED_SESSIONS: usize = 5;

/// Where the logs of the `n`th newest crashed session are kept, from 1.
pub(crate) fn crashed_session_dir(log: &Path, n: usize) -> PathBuf {
    match n {
        1 => log.join("crashed-session"),
        n => log.join(format!("crashed-session-{n}")),
    }
}

/// Moves the kept crashed sessions one place back to free the first; the
/// oldest goes. A folder with files that are not ours is left where it is,
/// whole, and the others go round it. False: the first is not free.
fn make_room_for_crashed_session(log: &Path) -> bool {
    let place = |n| crashed_session_dir(log, n);
    let free = (2..=CRASHED_SESSIONS).find(|&n| matches!(place(n).try_exists(), Ok(false)));
    let Some(free) = free.or_else(|| (2..=CRASHED_SESSIONS).rev().find(|&n| holds_only_ours(&place(n)))) else {
        return false;
    };
    let folder = place(free);
    if folder.is_dir() {
        for name in CRASHED_SESSION_FILES {
            let _ = fs::remove_file(folder.join(name));
        }
        if fs::remove_dir(&folder).is_err() {
            return false;
        }
    }
    // Into the free place, the nearest before it that can move, and so on.
    let mut to = free;
    for n in (1..free).rev() {
        if n > 1 && !holds_only_ours(&place(n)) {
            continue;
        }
        if clean(&place(n)).is_err() || fs::rename(place(n), place(to)).is_err() {
            return false;
        }
        to = n;
    }
    true
}

/// `folder` is a real one with no other files than a kept session's.
fn holds_only_ours(folder: &Path) -> bool {
    clean(folder).is_ok()
        && fs::read_dir(folder).is_ok_and(|mut entries| {
            entries.all(|entry| {
                entry.is_ok_and(|e| {
                    e.file_type().is_ok_and(|t| t.is_file()) && CRASHED_SESSION_FILES.iter().any(|name| e.file_name() == *name)
                })
            })
        })
}

const CRASHED_SESSION_FILES: [&str; 3] = ["session.json", "play.log", "play.log.err"];

fn preserve_crashed_session(log: &Path) {
    let session_path = log.join("session.json");
    if clean(&session_path).is_err() || !session_path.is_file() {
        return;
    }
    let Ok(raw) = read(&session_path, 65536) else {
        return;
    };
    let Ok(val) = parse::<serde_json::Value>(&raw) else {
        return;
    };
    let crashed = !val["pending"].as_bool().unwrap_or(true)
        && !val["spawn_failed"].as_bool().unwrap_or(false)
        && val["exit_code"].as_i64().is_some_and(|code| code != 0)
        && val["launch_id"]
            .as_str()
            .is_some_and(|id| !id.trim().is_empty());
    if !crashed {
        return;
    }
    let dest = crashed_session_dir(log, 1);
    let id = |raw: &[u8]| parse::<serde_json::Value>(raw).ok().and_then(|v| v["launch_id"].as_str().map(str::to_owned));
    let kept = dest.join("session.json");
    let kept = (clean(&kept).is_ok() && kept.is_file()).then(|| read(&kept, 65536).ok()).flatten();
    // The same crash seen again takes its own place, not another's.
    if kept.is_some_and(|raw| id(&raw) != id(&read(&session_path, 65536).unwrap_or_default()))
        && !make_room_for_crashed_session(log)
    {
        // The one kept stays; this one's logs are still the `.prev` ones.
        return;
    }
    if clean(&dest).is_err() || fs::create_dir_all(&dest).is_err() {
        return;
    }
    for name in CRASHED_SESSION_FILES {
        let target = dest.join(name);
        if clean(&target).is_ok() && target.try_exists().unwrap_or(false) {
            let _ = fs::remove_file(&target);
        }
        let src = log.join(name);
        if clean(&src).is_ok() && src.is_file() {
            let _ = fs::copy(&src, &target);
        }
    }
}

pub(crate) fn rotate_logs_for_launch(root: &Path) -> Result<(fs::File, fs::File)> {
    let log = root.join("logs");
    clean(&log)?;
    fs::create_dir_all(&log)?;
    preserve_crashed_session(&log);
    let session = log.join("session.json");
    clean(&session)?;
    if session.try_exists()? {
        let prev_session = log.join("session.json.prev");
        clean(&prev_session)?;
        fs::rename(&session, prev_session)?;
    }
    let open = |name: &str| -> Result<fs::File> {
        let p = log.join(name);
        clean(&p)?;
        if p.try_exists()? {
            let prev = log.join(format!("{name}.prev"));
            clean(&prev)?;
            fs::rename(&p, prev)?
        }
        Ok(fs::File::create_new(p)?)
    };
    Ok((open("play.log")?, open("play.log.err")?))
}

fn logs(root: &Path) -> Result<(fs::File, fs::File)> {
    rotate_logs_for_launch(root)
}
pub struct LaunchPlan {
    title_id: String,
    base: PathBuf,
    r: Release,
    argv: Vec<String>,
    vars: Map<String>,
    env: Map<String>,
    game: Map<String>,
    warnings: Vec<String>,
    clean_launch: bool,
    mods_active: bool,
    auto_backup_saves: bool,
    slot: Option<frontier::LaunchSlot>,
    _lock: fs::File,
    #[cfg(windows)]
    _mutex: std::os::windows::io::OwnedHandle,
}

impl LaunchPlan {
    pub fn release(&self) -> &Release {
        &self.r
    }

    pub fn runtime_variables(&self) -> &Map<String> {
        &self.vars
    }
}

#[test]
fn the_last_five_crashed_sessions_are_kept_newest_first() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let log = dir.path().join("logs");
    fs::create_dir_all(&log)?;
    let end = |n: usize, code: i64| -> Result<()> {
        fs::write(log.join("session.json"), format!(r#"{{"exit_code":{code},"launch_id":"run-{n}","pending":false}}"#))?;
        fs::write(log.join("play.log"), format!("out {n}"))?;
        Ok(fs::write(log.join("play.log.err"), format!("err {n}"))?)
    };
    for n in 1..=7 {
        end(n, -2005270522)?;
        preserve_crashed_session(&log);
        // Seen twice: still one place.
        preserve_crashed_session(&log);
    }
    end(8, 0)?;
    preserve_crashed_session(&log);
    for (place, run) in (1..=CRASHED_SESSIONS).zip((3..=7).rev()) {
        let kept = crashed_session_dir(&log, place);
        assert_eq!(fs::read_to_string(kept.join("play.log.err"))?, format!("err {run}"), "place {place}");
        assert!(fs::read_to_string(kept.join("session.json"))?.contains(&format!("run-{run}")));
    }
    assert!(!crashed_session_dir(&log, CRASHED_SESSIONS + 1).exists());
    Ok(())
}

#[test]
fn a_crashed_session_with_a_file_of_the_users_is_never_touched() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let log = dir.path().join("logs");
    fs::create_dir_all(&log)?;
    let crash = |n: usize| -> Result<()> {
        fs::write(log.join("session.json"), format!(r#"{{"exit_code":-2005270522,"launch_id":"run-{n}","pending":false}}"#))?;
        fs::write(log.join("play.log.err"), format!("err {n}"))?;
        preserve_crashed_session(&log);
        Ok(())
    };
    let kept = |place: usize| fs::read_to_string(crashed_session_dir(&log, place).join("play.log.err")).unwrap_or_default();
    let all = || (1..=CRASHED_SESSIONS).map(|n| kept(n).replace("err ", "")).collect::<Vec<_>>().join(" ");
    (1..=5).try_for_each(crash)?;
    assert_eq!(all(), "5 4 3 2 1");
    // In the oldest: it stays whole, and the next oldest goes.
    fs::write(crashed_session_dir(&log, 5).join("notes.txt"), "mine")?;
    crash(6)?;
    assert_eq!(all(), "6 5 4 3 1");
    assert_eq!(fs::read_to_string(crashed_session_dir(&log, 5).join("notes.txt"))?, "mine");
    // In one of the middle: the others go round it.
    fs::write(crashed_session_dir(&log, 3).join("notes.txt"), "mine")?;
    crash(7)?;
    assert_eq!(all(), "7 6 4 5 1");
    // In every place but the first: nothing is written over.
    for place in [2, 4] {
        fs::write(crashed_session_dir(&log, place).join("notes.txt"), "mine")?;
    }
    crash(8)?;
    assert_eq!(all(), "7 6 4 5 1");
    Ok(())
}

#[test]
fn legacy_lmb_ownership_keys_load_without_rewrite_or_emission() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let path = root.join("lmb.toml");
    let legacy = r#"
dlc_ultimate_edition = true
[display]
frame_rate = 75
[Addons]
ultimate_edition = true
addon_content_pack = true
extra_ids = ["LEGACYID"]
[graphics.game]
extra_ids = ["OLDID"]
[overrides]
Larp_Owned = "LEGACYID"
LARP_CUSTOM_FLAG = "keep"
"#;
    fs::write(&path, legacy)?;
    let cfg = store::load_lmb(root)?;
    assert_eq!(cfg.display.frame_rate, 75);
    assert_eq!(
        cfg.overrides,
        Map::from([("LARP_CUSTOM_FLAG".into(), "keep".into())])
    );
    assert_eq!(fs::read_to_string(&path)?, legacy);

    store::save_lmb(root, &cfg, "Save settings")?;
    let saved = fs::read_to_string(&path)?.to_ascii_lowercase();
    for key in [
        "[addons]",
        "dlc_",
        "extra_ids",
        "ultimate_edition",
        "addon_content_pack",
        "larp_owned",
    ] {
        assert!(!saved.contains(key), "{key} persisted in lmb.toml");
    }

    let (env, _) = frontier::v07_env(root, &cfg, &frontier::Host::default())?;
    assert!(!env.keys().any(|key| is_retired_ownership_override(key)));
    assert_eq!(env["LARP_CUSTOM_FLAG"], "keep");

    let legacy_env = "larp_owned = LEGACYID\nLARP_CUSTOM_FLAG = keep\n";
    let parsed = migrate::parse_legacy_env_ini(legacy_env);
    assert_eq!(parsed, cfg.overrides);
    Ok(())
}

#[test]
fn play_uses_verified_engine_capabilities_and_migrates_under_its_launch_lock() -> Result<()> {
    for version in ["v0.8.0", "v0.7.0-ux-preview"] {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir_all(root.join("bin"))?;
        fs::create_dir_all(root.join("data/1234ABCD"))?;
        fs::write(
            root.join("bin/version.json"),
            format!(r#"{{"version":"{version}"}}"#),
        )?;
        fs::write(root.join("bin/larp.exe"), b"engine")?;
        fs::write(root.join("title.exe"), b"title")?;
        for name in discover::GAME_FILES {
            fs::write(root.join(name), [])?;
        }
        fs::write(root.join("options.ini"), "ds_speaker = off\n")?;
        let settings = root.join("data/1234ABCD/settings.ini");
        fs::write(&settings, "[picture]\nhdr_vignette = 0.50\n")?;
        let pack = root.join("bin/shader-replace");
        fs::create_dir_all(&pack)?;
        fs::write(pack.join("abc123.dxil"), b"dxil")?;
        fs::write(
            pack.join("MANIFEST.json"),
            format!(
                r#"{{"schema":1,"release":"{version}","version":"{version}","compat_version":"{version}","files":{{"abc123.dxil":"sha"}}}}"#
            ),
        )?;
        let plan = prepare(root, None, true, || {
            Ok(discover::Hardware {
                vendor: Some(0x1002),
                ..Default::default()
            })
        })?;
        for flag in ["--config", "--progress-file"] {
            assert!(plan.argv.iter().any(|arg| arg == flag));
        }
        drop(plan);
        assert!(!settings.exists());
        assert!(!root.join("options.ini").exists());
        let log = fs::read_to_string(root.join("logs/system.log"))?;
        assert!(!log.contains("check[game.files]"), "{log}");
        assert!(log.contains("check[game.build] Warning"), "{log}");
        let mut cfg = store::load_lmb(root)?;
        assert!(!cfg.controls.ds_speaker && cfg.graphics.vignette);
        cfg.ui.reduce_motion = true;
        store::save_lmb(root, &cfg, "Reduce motion")?;
        assert_eq!(store::load_lmb(root)?.graphics.game["hdr_vignette"], "0.50");
        assert!(
            pack.join("abc123.dxil").is_file(),
            "{version} pack quarantined"
        );
    }
    Ok(())
}

pub fn preflight(root: &Path, hw: &discover::Hardware) -> Result<LaunchPlan> {
    prepare(root, None, false, || Ok(hw.clone()))
}

fn prepare(
    root: &Path,
    profile: Option<&str>,
    force_v3: bool,
    hardware: impl FnOnce() -> Result<discover::Hardware>,
) -> Result<LaunchPlan> {
    prepare_run(root, profile, force_v3, false, hardware)
}

fn prepare_run(
    root: &Path,
    profile: Option<&str>,
    force_v3: bool,
    isolated: bool,
    hardware: impl FnOnce() -> Result<discover::Hardware>,
) -> Result<LaunchPlan> {
    let base = resolved_root(root)?;
    let root = base.as_path();
    inside(root, Path::new("logs"))?;
    #[cfg(windows)]
    let _mutex = win::mutex()?;
    let mut r = discover::verify_for_launch_with_options(root, force_v3)?;
    let _lock =
        lock(root, ".launcher-start.lock").context("Another launch or save is in progress")?;
    ensure_idle(root)?;
    let recovered_saves = if isolated { 0 } else { saves::recover_interrupted_locked(root)? };
    if recovered_saves > 0 {
        launcher_log(root, "Put back saves from an interrupted import or restore");
    }
    if let Ok(restored) = mods::inventory::restore_stashed_proxies(root)
        && !restored.is_empty()
    {
        launcher_log(
            root,
            &format!(
                "Recovered stashed clean-session proxies: {}",
                restored.join(", ")
            ),
        );
    }
    if root.join("settings-backup/pending.json").try_exists()? {
        ensure!(!isolated, "Hay ajustes pendientes. Abre primero el juego normalmente.");
        store::recover_for_play(root)?;
        r = discover::verify_for_launch_with_options(root, force_v3)?;
    }

    let native = if r.launch_target() == LaunchTarget::NativeDirect {
        if !r.stamp.unchanged()? {
            r = discover::verify_for_launch_with_options(root, force_v3)?;
        }
        if let Err(error) = native_setup::retire_legacy_shaders_locked(root) {
            launcher_log(
                root,
                &format!("Older shader files were left in place: {error:#}"),
            );
        }
        let ready = native_setup::recorded_state(root)?;
        let source = native_setup::launch_source(root, &ready)?;
        let packs_sealed = native_setup::require_texture_bake(root, &source.dir)?.sealed;
        Some(NativeLaunch {
            ready,
            source,
            packs_sealed,
        })
    } else {
        None
    };
    let title = match &native {
        Some(native) => native.source.exe.clone(),
        None => discover::game_to_launch(root, &discover::steam_roots(), &discover::xbox_roots())?,
    };
    let title_id = discover::title_id(root, Some(&title));

    let hw = hardware()?;
    let (mut cfg, mig) = if isolated {
        (store::load_lmb(root)?, migrate::MigrationReport::default())
    } else {
        let (mut cfg, mut mig) = settings_for_start(root, &_lock, &hw, native.is_some())?;
        if let Some(notice) = migrate::check_and_quarantine_shader_replace(root, &r.version)? {
            mig.warnings.push(format!(
                "Quarantined stale shader-replace to {}: {}",
                notice.quarantined_to.display(),
                notice.reason
            ));
        }
        if let Some(msg) = migrate::normalize_missing_shader_replace(root, &mut cfg) {
            if let Some(edit) = store::preview_lmb(root, &cfg)? {
                store::save_locked(root, &[edit])?;
            }
            mig.warnings.push(msg);
        }
        if let Some(p) = profile {
            let presets = preset_library::discover(root);
            let preset =
                preset_library::find(&presets, p).with_context(|| format!("Unknown preset {p}"))?;
            preset_library::apply(&mut cfg, preset);
            if let Some(edit) = store::preview_lmb(root, &cfg)? {
                store::save_locked(root, &[edit])?;
            }
        } else if !root.join("lmb.toml").is_file() {
            if let Some(edit) = store::preview_lmb(root, &cfg)? {
                store::save_locked(root, &[edit])?;
            }
        }
        (cfg, mig)
    };

    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let inherited_cache_dir = frontier::inherited_env_cache_dir();
    let local_pack = native.as_ref().and_then(|native| native.local_pack(&cfg));
    let reconciled = if local_pack.is_some() {
        frontier::CacheReconcile::default()
    } else {
        frontier::reconcile_cache_epoch_with_inherited(
            root,
            &mut cfg,
            frontier::ReleaseShaders::of(&r),
            local_app_data.as_deref(),
            inherited_cache_dir.as_deref(),
        )
    };
    if !isolated && reconciled.changed
        && let Some(edit) = store::preview_lmb(root, &cfg)?
    {
        store::save_locked(root, &[edit])?;
    }

    let runtime_exes = match &native {
        Some(_) => vec![r.exe.clone()],
        None => preflight::runtime_exe_paths(root),
    };
    let _ = preflight::ensure_gpu_preference(&runtime_exes);
    let _ = preflight::ensure_game_bar_registration(&runtime_exes);
    let _ = preflight::run_health_checks(root, &cfg, &hw, title.parent());

    let mut host = frontier::Host::probe(hw.clone());
    if let Some(ref cache_dir) = inherited_cache_dir {
        host.inherited
            .entry("LARP_CACHE_DIR".into())
            .or_insert_with(|| cache_dir.to_string_lossy().into_owned());
    }
    let (mut vars, mut warnings) = frontier::v07_env(root, &cfg, &host)?;
    let mod_inv = {
        // A native install only loads mods from its own folder.
        let shared = host.local.as_deref().filter(|_| native.is_none());
        mods::inventory::scan(root, &cfg, shared)
    };
    let clean_launch = cfg.mods.clean_launch;
    let mods_active = mod_inv.mods_active(clean_launch);
    let auto_backup_saves = !clean_launch
        && cfg.mods.auto_backup_saves
        && mod_inv.has_trainer_or_mod_active()
        && !saves::has_backup_with_prefix(root, &title_id, "pre-mods-");

    if clean_launch {
        vars.insert("LARP_NO_MODS".into(), "1".into());
        vars.insert("VISE_XINPUT_NO_BOOTSTRAP".into(), "1".into());
        vars.insert("VISE_DISABLE_BOOTSTRAP".into(), "1".into());
    } else if mod_inv.has_reshade
        && mod_inv.vise_active()
        && !vars.contains_key("VISE_MENU_OVERLAY")
    {
        vars.insert("VISE_MENU_OVERLAY".into(), "dx12".into());
    }

    warnings.extend(mig.warnings);
    let argv = match &native {
        Some(native) => {
            let cache_dir = frontier::resolved_cache_dir_with_inherited(
                root,
                &cfg,
                local_app_data.as_deref(),
                inherited_cache_dir.as_deref(),
            );
            native.apply(root, &cfg, &cache_dir, local_pack, &mut vars, &mut warnings)?;
            Vec::new()
        }
        None => args_v07(root, &title, &cfg)?,
    };
    let slot = if local_pack.is_some() {
        None
    } else {
        frontier::LaunchSlot::of_with_inherited(
            root,
            &cfg,
            local_app_data.as_deref(),
            inherited_cache_dir.as_deref(),
            reconciled.carry,
        )
    };
    Ok(LaunchPlan {
        title_id,
        base,
        r,
        argv,
        vars,
        env: cfg.overrides.clone(),
        game: cfg.graphics.game.clone(),
        warnings,
        clean_launch,
        mods_active,
        auto_backup_saves,
        slot,
        _lock,
        #[cfg(windows)]
        _mutex,
    })
}

pub fn launcher_log(root: &Path, message: &str) {
    use std::io::Write;
    let write = || -> Result<()> {
        let p = inside(root, Path::new("logs/launcher.log"))?;
        fs::create_dir_all(p.parent().unwrap())?;
        if p.metadata().is_ok_and(|md| md.len() > 256 * 1024) {
            let prev = inside(root, Path::new("logs/launcher.log.prev"))?;
            fs::rename(&p, prev)?;
        }
        writeln!(
            fs::OpenOptions::new().create(true).append(true).open(p)?,
            "{} {}",
            time::OffsetDateTime::now_utc().unix_timestamp(),
            message.chars().take(1536).collect::<String>()
        )?;
        Ok(())
    };
    let _ = write();
}

#[cfg(any(windows, test))]
fn isolated_hardware(
    root: &Path,
    cmd: &mut std::process::Command,
    limit: std::time::Duration,
) -> Result<discover::Hardware> {
    let mut probe = || -> Result<_> {
        let mut child = cmd.stdout(std::process::Stdio::piped()).spawn()?;
        let status = crate::host::bounded(&mut child, limit)?;
        ensure!(status.success(), "Hardware probe exited with {status}");
        Ok(serde_json::from_reader(
            child.stdout.take().context("Hardware probe output")?,
        )?)
    };
    probe()
        .context("Hardware probe failed")
        .inspect_err(|e| launcher_log(root, &format!("{e:#}")))
}
fn play_hardware(
    facts: Option<&str>,
    cold: impl FnOnce() -> Result<discover::Hardware>,
) -> Result<discover::Hardware> {
    match facts {
        Some(json) => Ok(serde_json::from_str(json)?),
        None => cold(),
    }
}
#[test]
fn hardware_pass_through() -> Result<()> {
    let hw = discover::Hardware {
        refresh: Some(144),
        ram_mib: 32563,
        gpu: Some("Test GPU".into()),
        ..Default::default()
    };
    let data = serde_json::to_string(&hw)?;
    let got = play_hardware(Some(&data), || panic!("unexpected probe"))?;
    assert_eq!(serde_json::to_string(&got)?, data);
    assert_eq!(
        frontier::Host::probe(got).gpu.ram_mib,
        32563
    );
    assert!(play_hardware(Some("invalid"), || panic!()).is_err());
    Ok(())
}
#[test]
fn hardware_timeout() -> Result<()> {
    if std::env::var_os("LARP_PROBE_SLEEP").is_some() {
        std::thread::sleep(std::time::Duration::from_secs(5));
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.args(["--exact", "launch::hardware_timeout"])
        .env("LARP_PROBE_SLEEP", "1");
    let now = std::time::Instant::now();
    let err = play_hardware(None, || {
        isolated_hardware(dir.path(), &mut cmd, std::time::Duration::from_millis(100))
    })
    .unwrap_err();
    assert_eq!(
        err.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::TimedOut
    );
    assert!(now.elapsed().as_secs() < 3);
    assert!(
        fs::read_to_string(dir.path().join("logs/launcher.log"))?.contains("Hardware probe failed")
    );
    Ok(())
}

fn claim_cache_slot(
    root: &Path,
    slot: Option<frontier::LaunchSlot>,
) -> Result<Option<frontier::LaunchClaim>> {
    let Some(slot) = slot else {
        return Ok(None);
    };
    let claim = slot
        .claim()
        .context("The shader cache is busy in another launcher. Close it and press Play again")?;
    if let Err(e) = &claim.carried {
        launcher_log(root, &format!("Pipeline catalog not carried: {e:#}"));
    }
    Ok(Some(claim))
}

#[cfg(not(windows))]
#[test]
fn a_launch_that_never_starts_leaves_the_catalog_carry_for_the_retry() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("bin"))?;
    fs::write(root.join("bin/larp.exe"), b"engine")?;
    fs::write(root.join("title.exe"), b"title")?;
    for name in discover::GAME_FILES {
        fs::write(root.join(name), [])?;
    }
    let ship = |epoch: &str, hash: &str| {
        fs::write(
            root.join("bin/version.json"),
            format!(r#"{{"version":"v0.7.0","cache_epoch":"{epoch}","shader_hash":"{hash}"}}"#),
        )
    };
    let radeon = discover::Hardware {
        vendor: Some(0x1002),
        ..Default::default()
    };
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let cache = |root: &Path| -> Result<PathBuf> {
        Ok(frontier::resolved_cache_dir(
            root,
            &store::load_lmb(root)?,
            local.as_deref(),
        ))
    };

    ship("v070-a", "aa")?;
    drop(prepare(root, None, true, || Ok(radeon.clone()))?);
    let old = cache(root)?;
    fs::create_dir_all(old.join("pipelines"))?;
    for (name, list) in [
        ("created-pipelines.bin", &b"pipeline list"[..]),
        ("created-shaders.bin", b"shader list"),
    ] {
        fs::write(old.join("pipelines").join(name), list)?;
    }

    ship("v070-b", "bb")?;
    drop(prepare(root, None, true, || Ok(radeon.clone()))?);
    let fresh = cache(root)?;
    assert_ne!(
        fresh, old,
        "the abandoned launch did not record the new slot"
    );
    assert!(!fresh.join("pipelines").exists());

    let mut plan = prepare(root, None, true, || Ok(radeon))?;
    let frontier::LaunchClaim { carried, .. } =
        plan.slot.take().context("managed slot")?.claim()?;
    carried?;
    assert_eq!(
        fs::read(fresh.join("pipelines/created-pipelines.bin"))?,
        b"pipeline list"
    );
    assert_eq!(
        fs::read(fresh.join("pipelines/created-shaders.bin"))?,
        b"shader list"
    );
    drop(plan);

    let mut plan = prepare(root, None, true, || {
        Ok(discover::Hardware {
            vendor: Some(0x1002),
            ..Default::default()
        })
    })?;
    let frontier::LaunchClaim { carried, .. } =
        plan.slot.take().context("managed slot")?.claim()?;
    carried?;
    assert_eq!(fs::read_dir(fresh.join("pipelines"))?.count(), 2);
    Ok(())
}

pub fn play(root: &Path, facts: Option<&str>) -> Result<i32> {
    play_with_options(root, facts, None, false)
}

/// Whether a direct `--play` that failed with `error` opens the launcher to pick the game folder.
pub fn asks_for_game_folder(error: &anyhow::Error, started_by_launcher: bool) -> bool {
    !started_by_launcher && error.is::<discover::GameFolderMissing>()
}

pub fn play_with_options(
    root: &Path,
    facts: Option<&str>,
    profile: Option<&str>,
    force_v3: bool,
) -> Result<i32> {
    play_inner(root, facts, profile, force_v3, &[])
}

/// Como [`play`], con variables para esta partida y ninguna más.
pub fn play_with_vars(root: &Path, facts: Option<&str>, extra: &[(&str, &str)]) -> Result<i32> {
    play_inner(root, facts, None, false, extra)
}

/// Las variables de esta partida, sobre las del plan. El arranque limpia las `LARP_*`
/// heredadas, así que lo que se pida para una partida tiene que entrar aquí.
fn with_run_vars(mut vars: Map<String>, extra: &[(&str, &str)]) -> Map<String> {
    vars.extend(extra.iter().map(|&(key, value)| (key.to_owned(), value.to_owned())));
    vars
}

fn play_inner(
    root: &Path,
    facts: Option<&str>,
    profile: Option<&str>,
    force_v3: bool,
    extra: &[(&str, &str)],
) -> Result<i32> {
    let _textures = if discover::launch_target(root) == LaunchTarget::NativeDirect {
        Some(
            native_setup::texture_bake_lock(&resolved_root(root)?)
                .context("Wait for texture baking to finish before playing")?,
        )
    } else {
        None
    };
    let benchmark = extra.iter().find(|(k, _)| *k == "LARP_BENCH_RESULT").map(|(_, v)| Path::new(v));
    let plan = prepare_run(root, profile, force_v3, benchmark.is_some(), || {
        play_hardware(facts, || {
            #[cfg(windows)]
            return isolated_hardware(
                root,
                std::process::Command::new(std::env::current_exe()?).arg("--hardware-json"),
                std::time::Duration::from_secs(5),
            );
            #[cfg(not(windows))]
            Ok(discover::hardware())
        })
    })?;
    let LaunchPlan {
        title_id,
        base,
        r,
        argv,
        vars,
        env,
        game,
        warnings,
        clean_launch,
        mods_active,
        auto_backup_saves,
        slot,
        _lock,
        #[cfg(windows)]
        _mutex,
    } = plan;
    let vars = with_run_vars(vars, extra);
    let root = base.as_path();
    let _slot = claim_cache_slot(root, slot)?;

    if benchmark.is_none() && std::env::var_os("LARP_DAILY_SAVES").as_deref() != Some("0".as_ref()) {
        saves::daily_backup(root, &title_id, &saves::local_day())
            .context("No se pudo comprobar la copia diaria de las partidas")?;
    }
    // Once, before the first modded launch. The game must not start while its saves are being read.
    if benchmark.is_none() && auto_backup_saves {
        saves::backup_saves_with_prefix(root, &title_id, "pre-mods-")
            .context("The saves could not be backed up before playing with mods")?;
    }

    // Crash-safe Clean Launch proxy stash with unconditional Drop restoration
    struct CleanStashGuard {
        root: PathBuf,
        active: bool,
    }
    impl Drop for CleanStashGuard {
        fn drop(&mut self) {
            if self.active
                && let Err(e) = mods::inventory::restore_stashed_proxies(&self.root)
            {
                launcher_log(
                    &self.root,
                    &format!("Failed to restore clean-session proxies: {e:#}"),
                );
            }
        }
    }
    let _stash_guard = if clean_launch {
        let moved = mods::inventory::stash_proxies_for_clean_launch(root)?;
        CleanStashGuard {
            root: base.clone(),
            active: !moved.is_empty(),
        }
    } else {
        CleanStashGuard {
            root: base.clone(),
            active: false,
        }
    };

    if let Some(dir) = benchmark {
        ensure!(!dir.join("cancelar").exists(), "Prueba cancelada.");
    }
    let files = logs(root)?;
    // Remove stale progress JSON before launch so Launching UI starts clean
    let progress_file = root.join("logs/prewarm-progress.json");
    if progress_file.is_file() {
        let _ = fs::remove_file(&progress_file);
    }
    let rate = env
        .get("LARP_FRAME_RATE")
        .or_else(|| game.get("frame_rate"));
    let custom = rate.filter(|v| {
        frontier::custom_rate(v) && !matches!(v.as_str(), "30" | "40" | "60" | "120" | "240")
    });
    let mut session = serde_json::json!({
        "warnings": warnings,
        "custom_frame_rate": custom,
        "cpu_variant": r.cpu_variant,
        "launch_id": nonce(),
        "image": r.exe.file_name().unwrap().to_string_lossy(),
        "build": r.version,
        "sha256": r.hash,
        "custom_binary_bypass": r.custom_binary_bypass,
        "start": time::OffsetDateTime::now_utc().unix_timestamp(),
        "pending": true,
        "mods_active": mods_active,
        "clean_launch": clean_launch
    });
    atomic(&root.join("logs/session.json"), &canonical(&session)?)?;
    let working_dir = match r.launch_target() {
        LaunchTarget::NativeDirect => r.exe.parent().context("game folder")?,
        LaunchTarget::Hosted => root,
    };
    let mut child = match spawn(working_dir, &r.exe, &argv, &vars, &env, files) {
        Ok(child) => child,
        Err(e) => {
            session["pending"] = false.into();
            session["spawn_failed"] = true.into();
            let _ = atomic(&root.join("logs/session.json"), &canonical(&session)?);
            if std::env::var_os("LARP_AV_NOTICE").as_deref() != Some("0".as_ref()) {
                return Err(e).with_context(|| r.exe.display().to_string());
            }
            return Err(e);
        }
    };
    drop(vars);
    drop(r);
    drop(argv);
    drop(env);
    drop(game);
    #[cfg(windows)]
    if let Some(dir) = benchmark {
        child.wait_benchmark(&dir.join("cancelar"))?;
    }
    let code = child.wait()?;
    drop(_stash_guard);
    session["pending"] = false.into();
    session["exit_code"] = code.into();
    if let Err(e) = atomic(&root.join("logs/session.json"), &canonical(&session)?) {
        eprintln!("session receipt: {e}")
    }
    Ok(code)
}
#[cfg(not(windows))]
struct Child(std::process::Child);
#[cfg(not(windows))]
impl Child {
    fn wait(&mut self) -> Result<i32> {
        use std::os::unix::process::ExitStatusExt;
        let status = self.0.wait()?;
        Ok(status
            .code()
            .unwrap_or_else(|| 128 + status.signal().unwrap_or(0)))
    }
}
#[cfg(not(windows))]
fn spawn(
    root: &Path,
    exe: &Path,
    args: &[String],
    env: &Map<String>,
    overrides: &Map<String>,
    files: (fs::File, fs::File),
) -> Result<Child> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(exe);
    for (k, _) in std::env::vars_os() {
        let upper = k.to_string_lossy().trim().to_ascii_uppercase();
        if upper.starts_with("LARP_")
            || upper == "VISE_XINPUT_NO_BOOTSTRAP"
            || upper == "VISE_DISABLE_BOOTSTRAP"
        {
            cmd.env_remove(k);
        }
    }
    for (k, v) in overrides {
        if v.is_empty() {
            let upper = k.trim().to_ascii_uppercase();
            cmd.env_remove(k);
            cmd.env_remove(upper);
        }
    }
    Ok(Child(
        cmd.args(args)
            .current_dir(root)
            .envs(
                env.iter()
                    .filter(|(key, _)| !is_retired_ownership_override(key)),
            )
            .stdin(Stdio::null())
            .stdout(files.0)
            .stderr(files.1)
            .spawn()?,
    ))
}
#[cfg(windows)]
use win::spawn;
#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    };
    use windows::{
        Win32::{Foundation::*, System::Threading::*},
        core::{HSTRING, PWSTR, w},
    };
    pub fn mutex() -> Result<OwnedHandle> {
        unsafe {
            let m = CreateMutexW(None, false, w!("Local\\larp-start"))?;
            let last = GetLastError();
            let guard = OwnedHandle::from_raw_handle(m.0);
            ensure!(last != ERROR_ALREADY_EXISTS, "another launch in progress");
            Ok(guard)
        }
    }
    struct List(LPPROC_THREAD_ATTRIBUTE_LIST);
    impl Drop for List {
        fn drop(&mut self) {
            unsafe { DeleteProcThreadAttributeList(self.0) }
        }
    }
    pub struct Child {
        process: OwnedHandle,
        _job: OwnedHandle,
    }
    impl Child {
        // Keep the original handle throughout cancellation. A PID can be reused.
        pub fn wait_benchmark(&self, cancel: &Path) -> Result<()> {
            unsafe {
                let process = HANDLE(self.process.as_raw_handle());
                while WaitForSingleObject(process, 250) == WAIT_TIMEOUT {
                    if let Ok(marker) = cancel.metadata() {
                        let elapsed = marker.modified().ok().and_then(|t| t.elapsed().ok())
                            .unwrap_or_default();
                        let remaining = std::time::Duration::from_secs(20).saturating_sub(elapsed);
                        if WaitForSingleObject(process, remaining.as_millis() as u32) == WAIT_TIMEOUT {
                            TerminateProcess(process, 1)?;
                        }
                        break;
                    }
                }
            }
            Ok(())
        }

        pub fn wait(&mut self) -> Result<i32> {
            unsafe {
                let process = HANDLE(self.process.as_raw_handle());
                // Discard cold setup pages once before the kernel wait.
                use windows::Win32::System::Memory::*;
                let me = GetCurrentProcess();
                let (mut min, mut max, mut flags) = (0, 0, 0);
                let bounded = GetProcessWorkingSetSizeEx(me, &mut min, &mut max, &mut flags)
                    .as_bool()
                    && SetProcessWorkingSetSizeEx(
                        me,
                        64 << 10,
                        2 << 20,
                        QUOTA_LIMITS_HARDWS_MAX_ENABLE,
                    )
                    .is_ok();
                let _ = SetProcessWorkingSetSize(me, usize::MAX, usize::MAX);
                let wait = WaitForSingleObject(process, INFINITE);
                if bounded {
                    let restore = if flags & QUOTA_LIMITS_HARDWS_MAX_ENABLE.0 != 0 {
                        QUOTA_LIMITS_HARDWS_MAX_ENABLE
                    } else {
                        QUOTA_LIMITS_HARDWS_MAX_DISABLE
                    };
                    let _ = SetProcessWorkingSetSizeEx(me, min, max, restore);
                }
                ensure!(wait == WAIT_OBJECT_0, "wait for game");
                let mut code = 0;
                GetExitCodeProcess(process, &mut code)?;
                Ok(code as i32)
            }
        }
    }
    pub fn spawn(
        root: &Path,
        exe: &Path,
        args: &[String],
        vars: &Map<String>,
        overrides: &Map<String>,
        files: (fs::File, fs::File),
    ) -> Result<Child> {
        let mut env = std::collections::BTreeMap::new();
        for (k, v) in std::env::vars_os() {
            let k = k.to_string_lossy().to_ascii_uppercase();
            if !k.trim_start().starts_with("LARP_")
                && k != "VISE_XINPUT_NO_BOOTSTRAP"
                && k != "VISE_DISABLE_BOOTSTRAP"
            {
                env.insert(k, v);
            }
        }
        for (k, v) in overrides {
            if v.is_empty() {
                env.remove(&k.trim().to_ascii_uppercase());
            }
        }
        for (k, v) in vars {
            if !is_retired_ownership_override(k) {
                env.insert(k.clone(), v.into());
            }
        }
        let mut block = vec![];
        for (k, v) in env {
            block.extend(k.encode_utf16());
            block.push(61);
            block.extend(v.encode_wide());
            block.push(0)
        }
        block.push(0);
        let mut line = vec![];
        for arg in
            std::iter::once(exe.to_str().context("exe")?).chain(args.iter().map(String::as_str))
        {
            ensure!(!arg.contains(['"', '\0']) && !arg.ends_with('\\'));
            if !line.is_empty() {
                line.push(32)
            }
            line.push(34);
            line.extend(arg.encode_utf16());
            line.push(34)
        }
        line.push(0);
        let input = fs::File::open("NUL")?;
        let handles = [&input, &files.0, &files.1].map(|f| HANDLE(f.as_raw_handle()));
        unsafe {
            for h in handles {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)?
            }
            let mut bytes = 0;
            let _ = InitializeProcThreadAttributeList(None, 1, None, &mut bytes);
            ensure!(bytes > 0);
            let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
            let ptr = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
            InitializeProcThreadAttributeList(Some(ptr), 1, None, &mut bytes)?;
            let list = List(ptr);
            UpdateProcThreadAttribute(
                list.0,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                Some(handles.as_ptr().cast()),
                size_of_val(&handles),
                None,
                None,
            )?;
            let mut info = STARTUPINFOEXW::default();
            info.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            info.StartupInfo.hStdInput = handles[0];
            info.StartupInfo.hStdOutput = handles[1];
            info.StartupInfo.hStdError = handles[2];
            info.lpAttributeList = list.0;
            let mut pi = PROCESS_INFORMATION::default();
            use windows::Win32::System::JobObjects::*;
            let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                HANDLE(job.as_raw_handle()),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&limits) as u32,
            )?;
            CreateProcessW(
                &HSTRING::from(exe),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                true,
                CREATE_SUSPENDED
                    | CREATE_NO_WINDOW
                    | CREATE_UNICODE_ENVIRONMENT
                    | EXTENDED_STARTUPINFO_PRESENT,
                Some(block.as_ptr().cast()),
                &HSTRING::from(root),
                &info.StartupInfo,
                &mut pi,
            )?;
            let _thread = OwnedHandle::from_raw_handle(pi.hThread.0);
            let process = OwnedHandle::from_raw_handle(pi.hProcess.0);
            if let Err(e) = AssignProcessToJobObject(HANDLE(job.as_raw_handle()), pi.hProcess) {
                let _ = TerminateProcess(pi.hProcess, 1);
                return Err(e.into());
            }
            ensure!(ResumeThread(pi.hThread) != u32::MAX);
            Ok(Child { process, _job: job })
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn v07_args() {
        let root = std::env::current_dir().unwrap();
        let mut cfg = LmbConfig::default();
        cfg.meta.console = "series-x".into();
        cfg.graphics.card_budget = 512;
        let v07 = args_v07(&root, &root.join("Title.exe"), &cfg).unwrap();
        assert_eq!(v07[0], "run");
        assert_eq!(v07[2], "--execute");
        assert_eq!(v07[5], "--config");
        assert!(v07[6].ends_with("lmb.toml"));
        assert_eq!(v07[7], "--progress-file");
        assert!(v07[8].ends_with("prewarm-progress.json"));
        assert_eq!(&v07[9..], ["--card-budget", "512", "--"]);
    }
    #[test]
    fn safe_mode_reaches_the_child_for_that_run_only() {
        if std::env::var_os("LARP_TEST_SAFE_CHILD").is_some() {
            std::process::exit(if std::env::var("LARP_SAFE_MODE").as_deref() == Ok("1") { 38 } else { 39 });
        }
        let plan = Map::from([("LARP_TEST_SAFE_CHILD".into(), "yes".into())]);
        for (extra, code) in [(&[("LARP_SAFE_MODE", "1")][..], 38), (&[][..], 39)] {
            let d = tempfile::tempdir().unwrap();
            let mut child = spawn(
                d.path(),
                &std::env::current_exe().unwrap(),
                &["--exact".into(), "launch::tests::safe_mode_reaches_the_child_for_that_run_only".into()],
                &with_run_vars(plan.clone(), extra),
                &Map::new(),
                logs(d.path()).unwrap(),
            )
            .unwrap();
            assert_eq!(child.wait().unwrap(), code);
        }
    }
    #[test]
    fn parked_child() {
        if std::env::var_os("LARP_TEST_CHILD").is_some() {
            assert_eq!(std::env::var("LARP_FRAME_RATE").unwrap(), "60");
            println!("child log");
            std::thread::sleep(std::time::Duration::from_millis(150));
            std::process::exit(37);
        }
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let mut child = spawn(
            root,
            &std::env::current_exe().unwrap(),
            &[
                "--exact".into(),
                "launch::tests::parked_child".into(),
                "--nocapture".into(),
            ],
            &Map::from([
                ("LARP_TEST_CHILD".into(), "yes".into()),
                ("LARP_FRAME_RATE".into(), "60".into()),
            ]),
            &Map::new(),
            logs(root).unwrap(),
        )
        .unwrap();
        assert_eq!(child.wait().unwrap(), 37);
        assert!(
            fs::read_to_string(root.join("logs/play.log"))
                .unwrap()
                .contains("child log")
        )
    }
}

pub fn log_failure(root: &Path, message: &str) -> Result<()> {
    let p = inside(root, Path::new("logs/play.log.err"))?;
    fs::create_dir_all(p.parent().unwrap())?;
    writeln!(
        fs::OpenOptions::new().create(true).append(true).open(p)?,
        "{message}"
    )?;
    Ok(())
}
#[test]
fn only_a_direct_play_without_a_game_folder_opens_the_launcher() {
    let missing = anyhow::Error::new(discover::GameFolderMissing { configured: true });
    assert!(asks_for_game_folder(&missing, false));
    assert!(!asks_for_game_folder(&missing, true));
    assert!(!asks_for_game_folder(&anyhow::anyhow!("other"), false));
}
#[test]
fn append_failure() {
    let dir = tempfile::tempdir().unwrap();
    for m in ["one", "two"] {
        log_failure(dir.path(), m).unwrap()
    }
    assert_eq!(
        fs::read_to_string(dir.path().join("logs/play.log.err")).unwrap(),
        "one\ntwo\n"
    )
}

#[cfg(windows)]
#[test]
fn deny_write() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("image.exe");
    fs::write(&path, b"image").unwrap();
    let handle = pinned(&path, &digest(b"image")).unwrap();
    assert!(fs::write(&path, b"replacement").is_err());
    drop(handle);
    fs::write(path, b"replacement").unwrap()
}

#[test]
fn the_next_launch_puts_back_saves_from_an_interrupted_restore() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("bin"))?;
    fs::write(root.join("bin/version.json"), br#"{"version":"v0.7.0"}"#)?;
    fs::write(root.join("bin/larp.exe"), b"engine")?;
    fs::write(root.join("title.exe"), b"title")?;
    for name in discover::GAME_FILES {
        fs::write(root.join(name), [])?;
    }
    let title = root.join("data/1234ABCD");
    let pending = title.join(".save-transaction");
    for (path, bytes) in [
        (title.join("saves/account/slot1.sav"), &b"half restored"[..]),
        (pending.join("old/account/slot1.sav"), b"progress"),
        (pending.join("old/account/slot2.sav"), b"more progress"),
        (pending.join("new/account/slot3.sav"), b"never published"),
        (
            pending.join("journal.json"),
            br#"{"displaced":["account/slot1.sav","account/slot2.sav"],
                "installed":["account/slot1.sav","account/slot3.sav"],"created_dirs":[]}"#,
        ),
    ] {
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, bytes)?;
    }
    let hw = discover::Hardware {
        vendor: Some(0x1002),
        ..Default::default()
    };
    drop(prepare(root, None, true, || Ok(hw))?);
    assert_eq!(
        fs::read(title.join("saves/account/slot1.sav"))?,
        b"progress"
    );
    assert_eq!(
        fs::read(title.join("saves/account/slot2.sav"))?,
        b"more progress"
    );
    assert!(!title.join("saves/account/slot3.sav").exists());
    assert!(!pending.exists());
    Ok(())
}

#[test]
fn stale_marker_does_not_block_play_save_or_update() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("bin"))?;
    fs::write(root.join("bin/version.json"), br#"{"version":"v0.7.0"}"#)?;
    fs::write(root.join("bin/larp.exe"), b"engine")?;
    fs::write(root.join("title.exe"), b"title")?;
    for name in discover::GAME_FILES {
        fs::write(root.join(name), [])?;
    }

    let marker = lock_path(&root.join("lmb.toml"));
    let non_game_owner = format!("pid = {}\nstarted_unix = 0\n", std::process::id());
    for stale in [
        b"pid = 4294967295\nstarted_unix = 1\n".as_slice(),
        non_game_owner.as_bytes(),
        b"\xffcorrupt",
        b"",
    ] {
        fs::write(&marker, stale)?;
        ensure_idle(root)?;
        assert!(!marker.exists());

        fs::write(&marker, stale)?;
        let hw = discover::Hardware {
            vendor: Some(0x1002),
            ..Default::default()
        };
        let plan = prepare(root, None, true, || Ok(hw))?;
        assert!(!marker.exists());
        drop(plan);

        fs::write(&marker, stale)?;
        let mut cfg = store::load_lmb(root)?;
        cfg.ui.reduce_motion = !cfg.ui.reduce_motion;
        let edit = store::preview_lmb(root, &cfg)?.context("settings edit")?;
        assert!(store::save(root, &[edit])?.is_some());
        assert!(!marker.exists());
        assert_eq!(
            store::load_lmb(root)?.ui.reduce_motion,
            cfg.ui.reduce_motion
        );

        fs::write(&marker, stale)?;
        updater::ensure_idle_for_update(root)?;
        assert!(!marker.exists());
    }
    Ok(())
}

#[test]
fn lock_start_time_accepts_startup_delay_and_rejects_pid_reuse() {
    assert!(marker_start_matches(1_700_000_000, 0));
    assert!(marker_start_matches(1_700_000_000, 1_700_000_300));
    assert!(marker_start_matches(1_700_000_001, 1_700_000_000));
    assert!(!marker_start_matches(1_700_000_002, 1_700_000_000));
}

#[test]
fn clean_launch_and_reshade_vise_env_plumbing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir_all(root.join("bin"))?;
    fs::create_dir_all(root.join("data/1234ABCD/saves/0009000000000001"))?;
    fs::write(
        root.join("data/1234ABCD/saves/0009000000000001/slot0.sav"),
        b"save-bytes",
    )?;
    fs::write(root.join("bin/version.json"), r#"{"version":"v0.7.0"}"#)?;
    fs::write(root.join("bin/larp.exe"), b"engine")?;
    fs::write(root.join("title.exe"), b"title")?;
    for name in discover::GAME_FILES {
        fs::write(root.join(name), [])?;
    }

    // Install VISE + ReShade dxgi.dll
    let zip = mods::vise::build_synthetic_vise_zip("0.8.0", false);
    let mut cfg = LmbConfig::default();
    cfg.meta.setup_done = true;
    mods::vise::install_vise_from_zip_bytes(root, &zip, None, &cfg)?;
    fs::write(root.join("bin/dxgi.dll"), mods::pe::synthetic_reshade_dll())?;
    store::save_lmb(root, &cfg, "init")?;

    // Modded launch: VISE_MENU_OVERLAY=dx12 set, mods_active=true, auto_backup_saves=true
    let plan = prepare(root, None, true, || {
        Ok(discover::Hardware {
            vendor: Some(0x1002),
            ..Default::default()
        })
    })?;
    assert!(!plan.clean_launch);
    assert!(plan.mods_active);
    assert!(plan.auto_backup_saves);
    assert_eq!(
        plan.vars.get("VISE_MENU_OVERLAY").map(String::as_str),
        Some("dx12")
    );
    assert!(!plan.vars.contains_key("LARP_NO_MODS"));
    assert!(!plan.vars.contains_key("VISE_XINPUT_NO_BOOTSTRAP"));
    drop(plan);

    // Clean Launch enabled: injects LARP_NO_MODS + VISE_* bypasses, mods_active=false
    cfg.mods.clean_launch = true;
    store::save_lmb(root, &cfg, "clean")?;
    let clean_plan = prepare(root, None, true, || {
        Ok(discover::Hardware {
            vendor: Some(0x1002),
            ..Default::default()
        })
    })?;
    assert!(clean_plan.clean_launch);
    assert!(!clean_plan.mods_active);
    assert!(!clean_plan.auto_backup_saves);
    assert_eq!(
        clean_plan.vars.get("LARP_NO_MODS").map(String::as_str),
        Some("1")
    );
    assert_eq!(
        clean_plan
            .vars
            .get("VISE_XINPUT_NO_BOOTSTRAP")
            .map(String::as_str),
        Some("1")
    );
    assert_eq!(
        clean_plan
            .vars
            .get("VISE_DISABLE_BOOTSTRAP")
            .map(String::as_str),
        Some("1")
    );
    assert!(!clean_plan.vars.contains_key("VISE_MENU_OVERLAY"));
    drop(clean_plan);

    for name in discover::GAME_FILES {
        fs::remove_file(root.join(name))?;
    }
    let absent = root.join("not on this pc");
    for (game_dir, configured) in [("", false), (absent.to_str().context("path")?, true)] {
        cfg.meta.game_dir = game_dir.into();
        store::save_lmb(root, &cfg, "shared")?;
        let shared = fs::read(root.join("lmb.toml"))?;
        let error = prepare(root, None, true, || {
            panic!("stops before the hardware probe")
        })
        .err()
        .context("launch must stop")?;
        assert_eq!(
            error.downcast_ref(),
            Some(&discover::GameFolderMissing { configured })
        );
        assert_eq!(fs::read(root.join("lmb.toml"))?, shared);
    }
    Ok(())
}

#[cfg(test)]
mod native_tests {
    use super::*;
    use native_setup::{
        DIRECT_STORAGE_DLLS, NATIVE_EXE, PACKS_DIR, SHADER_PACK_DIR, SOURCE_EXE,
        testing::{Install, put, settled},
    };

    fn hardware() -> Result<discover::Hardware> {
        Ok(discover::Hardware {
            vendor: Some(0x1002),
            ..Default::default()
        })
    }

    fn plan(root: &Path) -> LaunchPlan {
        settled(|| prepare(root, None, false, hardware)).unwrap()
    }

    fn refused(root: &Path) -> anyhow::Error {
        settled(|| {
            prepare(root, None, false, || {
                panic!("stops before the hardware probe")
            })
        })
        .err()
        .unwrap()
    }

    fn add_direct_storage(root: &Path) {
        for name in DIRECT_STORAGE_DLLS {
            put(&root.join(name), "library");
        }
    }

    fn text(path: PathBuf) -> String {
        path.to_str().unwrap().into()
    }

    fn save(root: &Path, change: impl FnOnce(&mut LmbConfig)) {
        let mut cfg = store::load_lmb(root).unwrap_or_default();
        change(&mut cfg);
        settled(|| store::save_lmb(root, &cfg, "test")).unwrap();
    }

    fn found<const N: usize>(vars: &Map<String>, keys: [&str; N]) -> [Option<String>; N] {
        keys.map(|key| vars.get(key).cloned())
    }

    #[test]
    fn a_finished_setup_launches_the_game_directly_with_runtime_compilation() {
        let install = Install::new();
        install.set_up();
        let root = &install.root;
        add_direct_storage(root);
        let plan = plan(root);
        assert_eq!(plan.r.launch_target(), LaunchTarget::NativeDirect);
        assert_eq!(plan.r.exe, root.join(NATIVE_EXE));
        assert!(plan.argv.is_empty(), "{:?}", plan.argv);
        assert_eq!(plan.title_id, "1A2B3C4D");
        let expected = [
            ("LARP_GAME_DIR", text(install.source.clone())),
            ("LARP_DATA_DIR", text(root.join("data"))),
            (
                "LARP_PROGRESS_FILE",
                text(root.join("logs").join("prewarm-progress.json")),
            ),
            ("LARP_CONFIG", text(root.join("lmb.toml"))),
            ("LARP_TTPF_PACKS", text(root.join(PACKS_DIR))),
            ("LARP_TTPF_PACKS_SEAL", "preflight".into()),
            ("LARP_PC_DSTORAGE", "1".into()),
            ("LARP_SHADER_PACK_ONLY", "0".into()),
            ("LARP_PREWARM_TIER", "smart".into()),
        ];
        for (key, value) in expected {
            assert_eq!(plan.vars.get(key), Some(&value), "{key}");
        }
        let cache = Path::new(&plan.vars["LARP_CACHE_DIR"]);
        assert!(cache.is_absolute());
        assert_ne!(cache, root.join("cache"));
        assert!(plan.slot.is_some());
        assert!(
            !plan
                .warnings
                .iter()
                .any(|warning| warning.contains("DirectStorage")),
            "{:?}",
            plan.warnings
        );
    }

    #[test]
    fn a_saved_prewarm_choice_is_kept() {
        let install = Install::new();
        install.set_up();
        save(&install.root, |cfg| {
            cfg.graphics.prewarm_tier = "full".into()
        });
        let plan = plan(&install.root);
        assert_ne!(
            plan.vars.get("LARP_PREWARM_TIER").map(String::as_str),
            Some("smart")
        );
        assert_eq!(
            store::load_lmb(&install.root)
                .unwrap()
                .graphics
                .prewarm_tier,
            "full"
        );
    }

    #[test]
    fn zero_partial_and_complete_bakes_gate_native_play_and_resume() -> Result<()> {
        use native_setup::{bake_texture_packs, prepare_core, testing::ARCHIVES};

        for partial in [23, 37] {
            let install = Install::new();
            let root = &install.root;
            let request = install.request();
            for archive in ARCHIVES {
                fs::remove_file(install.source.join(archive))?;
            }
            for index in 0..55 {
                put(
                    &install.source.join(format!("textures/{index:02}.ttpf")),
                    format!("source {index}"),
                );
            }
            prepare_core(&request, &install.tools, &install.tools.cancel, &mut |_| {})?;
            assert!(refused(root).to_string().contains("0 / 55"));
            assert!(launch_play_error(root).contains("0 / 55"));

            install.tools.fail_after_archives.set(Some(partial));
            assert!(
                bake_texture_packs(&request, &install.tools, &install.tools.cancel, &mut |_| {})
                    .is_err()
            );
            assert!(
                refused(root)
                    .to_string()
                    .contains(&format!("{partial} / 55"))
            );
            assert!(launch_play_error(root).contains(&format!("{partial} / 55")));
            let first = root.join(PACKS_DIR).join("textures/00.txp");
            let written = first.metadata()?.modified()?;

            install.tools.fail_after_archives.set(None);
            let report =
                bake_texture_packs(&request, &install.tools, &install.tools.cancel, &mut |_| {})?;
            assert_eq!(
                (report.textures_kept, report.textures_baked),
                (partial, 55 - partial)
            );
            assert_eq!(first.metadata()?.modified()?, written);
            save(root, |cfg| {
                cfg.overrides
                    .insert("LARP_TTPF_PACKS".into(), "other-packs".into());
            });
            assert_eq!(
                plan(root).vars["LARP_TTPF_PACKS"],
                text(root.join(PACKS_DIR))
            );
        }
        Ok(())
    }

    fn install_with_a_partly_recorded_bake(recorded: usize) -> Install {
        use native_setup::{JOURNAL_FILE, testing::ARCHIVES};
        let install = Install::new();
        install.set_up();
        for archive in ARCHIVES {
            install.put_baked_pack(archive, 6);
        }
        native_setup::bake_texture_packs(
            &install.request(),
            &install.tools,
            &install.tools.cancel,
            &mut |_| {},
        )
        .unwrap();
        let mut journal = install.journal();
        journal.textures.finished = None;
        while journal.textures.verified.len() > recorded {
            journal.textures.verified.pop_last();
        }
        journal.save(&install.root).unwrap();
        assert!(install.root.join(JOURNAL_FILE).is_file());
        install.tools.forget_calls();
        install
    }

    #[test]
    fn existing_packs_from_this_source_play_without_setup_and_are_checked_by_the_runtime() {
        for recorded in [0, 2] {
            let install = install_with_a_partly_recorded_bake(recorded);
            for dll in DIRECT_STORAGE_DLLS {
                put(&install.root.join(dll), "dll");
            }
            let vars = plan(&install.root).vars;
            assert_eq!(vars["LARP_TTPF_PACKS"], text(install.root.join(PACKS_DIR)));
            assert_eq!(vars["LARP_PC_DSTORAGE"], "1");
            assert_eq!(vars.get("LARP_TTPF_PACKS_SEAL"), None);
            assert_eq!(install.tools.started("ttpf-bake"), 0);
        }
        let install = install_with_a_partly_recorded_bake(5);
        assert_eq!(plan(&install.root).vars["LARP_TTPF_PACKS_SEAL"], "preflight");
    }

    #[test]
    fn existing_packs_from_another_source_or_cut_short_still_block_play() {
        use native_setup::testing::ARCHIVES;
        let install = install_with_a_partly_recorded_bake(2);
        let short = install.pack(ARCHIVES[4]).with_extension("txp");
        let bytes = fs::read(&short).unwrap();
        fs::write(&short, &bytes[..bytes.len() - 1]).unwrap();
        assert!(refused(&install.root).to_string().contains("4 / 5"));

        let install = install_with_a_partly_recorded_bake(2);
        fs::File::options()
            .write(true)
            .open(install.source.join(ARCHIVES[4]))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000))
            .unwrap();
        assert!(refused(&install.root).to_string().contains("4 / 5"));
    }

    #[test]
    fn setup_keeps_existing_packs_baked_at_another_level() -> Result<()> {
        use native_setup::testing::ARCHIVES;
        let install = install_with_a_partly_recorded_bake(2);
        let pack = install.pack(ARCHIVES[4]).with_extension("txp");
        let before = fs::read(&pack)?;
        assert_eq!((&before[..8], before[20]), (b"NVTXP001".as_slice(), 6));
        let report = native_setup::bake_texture_packs(
            &install.request(),
            &install.tools,
            &install.tools.cancel,
            &mut |_| {},
        )?;
        assert_eq!((report.textures_baked, report.textures_kept), (0, 5));
        assert_eq!(fs::read(&pack)?, before);
        assert_eq!(plan(&install.root).vars["LARP_TTPF_PACKS_SEAL"], "preflight");
        Ok(())
    }

    fn launch_play_error(root: &Path) -> String {
        format!("{:#}", play(root, None).unwrap_err())
    }

    #[test]
    fn pack_loss_corruption_and_missing_or_invalid_records_block_until_repaired() -> Result<()> {
        use native_setup::{JOURNAL_FILE, bake_texture_packs, testing::PACKS};

        let install = Install::new();
        install.set_up();
        let root = &install.root;
        let request = install.request();
        let repair =
            || bake_texture_packs(&request, &install.tools, &install.tools.cancel, &mut |_| {});
        let missing = install.pack(PACKS[0]);
        let corrupt = install.pack(PACKS[1]);
        fs::remove_file(&missing)?;
        let original = fs::read(&corrupt)?;
        let original_time = corrupt.metadata()?.modified()?;
        fs::write(&corrupt, vec![0; original.len()])?;
        fs::File::options()
            .write(true)
            .open(&corrupt)?
            .set_modified(original_time)?;
        put(&root.join(PACKS_DIR).join("unrelated.txp"), "extra");
        assert!(refused(root).to_string().contains("3 / 5"));
        assert_eq!(repair()?.textures_baked, 2);
        assert_eq!(fs::read(&corrupt)?, original);
        drop(plan(root));

        let journal_file = root.join(JOURNAL_FILE);
        fs::remove_file(&journal_file)?;
        assert!(refused(root).to_string().contains("0 / 5"));
        assert_eq!(repair()?.textures_baked, 0);
        drop(plan(root));

        let mut journal = install.journal();
        journal.textures.finished.as_mut().unwrap().archive_count = 4;
        journal.save(root)?;
        assert!(refused(root).to_string().contains("5 / 5"));
        repair()?;
        drop(plan(root));

        fs::write(&journal_file, b"invalid setup records")?;
        assert!(format!("{:#}", refused(root)).contains("Cannot understand"));
        assert_eq!(install.set_up().textures_baked, 0);
        drop(plan(root));

        for archive in native_setup::testing::ARCHIVES {
            fs::remove_file(install.source.join(archive))?;
        }
        assert!(
            refused(root)
                .to_string()
                .contains("Check the source texture archives")
        );
        Ok(())
    }

    #[test]
    fn direct_storage_needs_both_libraries_and_respects_an_override() {
        let install = Install::new();
        install.set_up();
        let root = &install.root;
        for name in DIRECT_STORAGE_DLLS {
            put(&root.join(name), "library");
            let plan = plan(root);
            assert_eq!(plan.vars.get("LARP_PC_DSTORAGE"), None, "{name}");
            assert!(
                plan.warnings
                    .iter()
                    .any(|warning| warning.contains("DirectStorage"))
            );
            fs::remove_file(root.join(name)).unwrap();
        }
        add_direct_storage(root);
        save(root, |cfg| {
            for (key, value) in [("LARP_PC_DSTORAGE", "0"), ("LARP_TTPF_PACKS_SEAL", "lazy")] {
                cfg.overrides.insert(key.into(), value.into());
            }
        });
        assert_eq!(
            found(
                &plan(root).vars,
                ["LARP_PC_DSTORAGE", "LARP_TTPF_PACKS_SEAL"]
            ),
            [Some("0".into()), Some("lazy".into())]
        );
    }

    #[test]
    fn a_local_shader_pack_is_the_cache_the_game_reads_and_the_compiler_stays_on() {
        let install = Install::new();
        let request = install.local_baker();
        install.set_up_with(&request).0.unwrap();
        let root = &install.root;
        let plan = plan(root);
        let tune_table = root.join("Shader Config").join("tune table.json");
        for (key, value) in [
            ("LARP_SHADER_PACK_ONLY", "0".to_owned()),
            ("LARP_PREWARM_TIER", "smart".into()),
            ("LARP_CACHE_DIR", text(root.join("cache/baked"))),
            ("LARP_TEST_SWITCH", "7".into()),
            ("LARP_SHADER_TUNE_JSON", text(tune_table)),
        ] {
            assert_eq!(plan.vars.get(key), Some(&value), "{key}");
        }
        let read_by_game = Path::new(&plan.vars["LARP_CACHE_DIR"]).join("shaders");
        assert_eq!(
            native_setup::pack_format(&read_by_game).unwrap(),
            native_setup::PackFormat::Bindless
        );
        assert!(!root.join("cache").join("shaders").exists());
        assert!(plan.slot.is_none());
        drop(plan);
        fs::remove_dir_all(read_by_game).unwrap();
        let message = format!("{:#}", refused(root));
        assert!(
            message.contains("shader pack") && message.contains("run setup again"),
            "{message}"
        );
    }

    #[test]
    fn a_pack_baked_for_another_hdr_setting_is_not_used() {
        let install = Install::new();
        let root = &install.root;
        install.set_up_with(&install.local_baker()).0.unwrap();
        let baked = text(root.join("cache/baked"));
        assert_eq!(plan(root).vars["LARP_CACHE_DIR"], baked);
        save(root, |cfg| cfg.display.hdr = true);
        let other = plan(root);
        assert_ne!(other.vars["LARP_CACHE_DIR"], baked);
        assert_eq!(other.vars["LARP_SHADER_PACK_ONLY"], "0");
        assert_eq!(other.vars.get("LARP_TEST_SWITCH"), None);
        assert!(other.slot.is_some());
        assert!(other.warnings.iter().any(|warning| warning.contains("HDR")));
        drop(other);
        install.set_up_with(&install.local_baker()).0.unwrap();
        assert_eq!(plan(root).vars["LARP_CACHE_DIR"], baked);
        save(root, |cfg| cfg.display.hdr = false);
        assert_ne!(plan(root).vars["LARP_CACHE_DIR"], baked);
    }

    #[test]
    fn an_older_shader_pack_never_reaches_the_game() {
        let install = Install::new();
        install.leave_an_older_shader_pack();
        let root = &install.root;
        let pack = root.join("cache").join(SHADER_PACK_DIR);
        assert!(pack.join("shaders.data").is_file());
        let plan = plan(root);
        assert_eq!(plan.vars["LARP_SHADER_PACK_ONLY"], "0");
        let cache = Path::new(&plan.vars["LARP_CACHE_DIR"]);
        assert!(!cache.starts_with(root.join("cache")));
        assert!(plan.slot.is_some());
        assert!(!pack.join("shaders.data").exists() && !pack.join("shaders.index").exists());
        assert!(install.tools.calls.borrow().is_empty());
    }

    #[test]
    fn retired_ownership_settings_never_reach_the_game() {
        let install = Install::new();
        let request = install.local_baker();
        let profile = install.root.join("Shader Config").join("gpu profile.json");
        let allowed = fs::read(&profile).unwrap();
        let retired = ["LARP_OWNED", "larp_owned"];
        put(&profile, r#"{"switches":{"LARP_OWNED":"1"}}"#);
        let error = install.set_up_with(&request).0.unwrap_err();
        assert!(
            format!("{error:#}").contains("unsupported switch"),
            "{error:#}"
        );
        put(&profile, allowed);
        install.set_up_with(&request).0.unwrap();
        save(&install.root, |cfg| {
            for key in retired {
                cfg.overrides.insert(key.into(), "1".into());
            }
        });
        let vars = plan(&install.root).vars;
        assert_eq!(vars["LARP_TEST_SWITCH"], "7");
        let leaked: Vec<_> = vars
            .keys()
            .filter(|key| {
                is_retired_ownership_override(key) || key.to_ascii_uppercase().contains("OWNED")
            })
            .collect();
        assert!(leaked.is_empty(), "{leaked:?}");
    }

    #[test]
    fn a_moved_source_folder_stops_before_launch_and_can_be_chosen_again() {
        let install = Install::new();
        install.set_up();
        let root = &install.root;
        let moved = install.source.with_file_name("Moved Files");
        fs::rename(&install.source, &moved).unwrap();
        let error = refused(root);
        assert_eq!(
            error.downcast_ref(),
            Some(&discover::GameFolderMissing { configured: true })
        );
        assert!(asks_for_game_folder(&error, false));
        assert!(
            format!("{error:#}").contains("choose the folder again"),
            "{error:#}"
        );
        save(root, |cfg| cfg.meta.game_dir = text(moved.clone()));
        assert!(refused(root).to_string().contains("5 / 5"));
        let request = native_setup::SetupRequest::new(root, &moved);
        let report = install.set_up_with(&request).0.unwrap();
        assert_eq!((report.textures_baked, report.textures_kept), (0, 5));
        assert_eq!(plan(root).vars["LARP_GAME_DIR"], text(moved.clone()));

        put(&moved.join(SOURCE_EXE), "updated title code");
        let message = format!("{:#}", refused(root));
        assert!(message.contains("changed since setup"), "{message}");
    }

    #[test]
    fn unfinished_or_damaged_setups_do_not_launch() {
        let install = Install::new();
        assert!(format!("{:#}", refused(&install.root)).contains("run setup"));
        let stop_at = |action| {
            install.tools.cancel_when_starting.set(Some(action));
            install.set_up_with(&install.local_baker()).0.unwrap_err();
            install.tools.cancel_when_starting.set(None);
            let cancel = &install.tools.cancel;
            cancel.store(false, std::sync::atomic::Ordering::Relaxed);
        };
        stop_at("verify");
        assert!(format!("{:#}", refused(&install.root)).contains("run setup"));
        stop_at("bake");
        let mut finished = install.journal();
        let mut publishing = finished.clone();
        publishing.pending = Some(native_setup::PendingPublish {
            staging: "cache/.moonshot-staging".into(),
            target: "cache/baked".into(),
            files: Vec::new(),
        });
        publishing.save(&install.root).unwrap();
        assert!(format!("{:#}", refused(&install.root)).contains("Setup has not finished"));
        finished.save(&install.root).unwrap();
        assert!(refused(&install.root).to_string().contains("0 / 5"));
        install.set_up();
        drop(plan(&install.root));
        put(&install.root.join(native_setup::RUNTIME_DLL), "replaced");
        assert!(format!("{:#}", refused(&install.root)).contains(native_setup::RUNTIME_DLL));
    }

    #[test]
    fn running_games_are_recognised_by_image_name() {
        for name in [
            "Native-VI.exe",
            "native-vi.EXE",
            "larp.exe",
            "larp-znver5.exe",
        ] {
            assert!(
                is_larp_image(&Path::new("some folder").join(name)),
                "{name}"
            );
            assert!(is_game_process(name.as_ref()), "{name}");
        }
        for name in [
            "native-vi-convert.exe",
            "native-vi-baker.exe",
            "larp-convert.exe",
            "larp-baker.exe",
            "Larp-Shader-Baker.exe",
            "larp-launcher.exe",
            "other.exe",
        ] {
            assert!(!is_larp_image(Path::new(name)), "{name}");
            assert!(!is_game_process(name.as_ref()), "{name}");
        }
    }
}
