use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use larp_settings_core::pipeline::{
    EffectivePipeline, FeatureStatus, FeatureTruth, PipelineIntent, RawHardwareProbe, normalize_caps,
    has_xess_fg, resolve_pipeline, resolve_pipeline_intent,
};
pub use larp_settings_core::lock::lock_path;
pub use larp_settings_core::pipeline::{FgBackend, SystemCaps};
use larp_settings_core::lock::{LockMarker, LockProbe, classify_marker, format_marker, parse_marker};
use larp_settings_core::registry::{BlockKind, RAW_BLOCK_REGISTRY, RawBlockDef};
use larp_settings_core::toml::{
    LmbDoc, MigrationReport, migrate_in_place, parse_tolerant_bool,
};

use super::lmb_config;

#[cfg(test)]
mod contract;

static LOCK: Mutex<Option<SettingsLock>> = Mutex::new(None);
static PIPELINE_VARS: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
static BOOT: OnceLock<Boot> = OnceLock::new();

#[derive(Clone, Debug, Default)]
struct Boot {
    intent: PipelineIntent,
    effective: Option<EffectivePipeline>,
    caps: SystemCaps,
    overridden: BTreeSet<String>,
    raw: Vec<RawStamp>,
}

/// A saved `[raw_block]` value bound for the game's settings block at every apply.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawStamp {
    pub key: &'static str,
    pub at: usize,
    pub kind: BlockKind,
    pub value: f64,
}

/// The `[raw_block]` entries of `doc` that name a known field with an accepted value.
pub fn raw_stamps(doc: &LmbDoc) -> Vec<RawStamp> {
    RAW_BLOCK_REGISTRY.iter().filter_map(|raw| raw_stamp(raw, &doc.get("raw_block", raw.key)?.scalar_text()?)).collect()
}

fn raw_stamp(raw: &'static RawBlockDef, text: &str) -> Option<RawStamp> {
    let value = if raw.kind == BlockKind::Bool {
        f64::from(u8::from(parse_tolerant_bool(text)?))
    } else {
        let number = text.trim().parse::<f64>().ok();
        let choice = raw.choices.iter().find(|choice| {
            choice.text.eq_ignore_ascii_case(text.trim()) || number.is_some_and(|n| choice.text.parse::<f64>().ok() == Some(n))
        })?;
        choice.value
    };
    Some(RawStamp { key: raw.key, at: raw.offset, kind: raw.kind, value })
}

/// Who writes the settings file this session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    Owned,
    HeldBy(u32),
}

#[derive(Debug)]
struct SettingsLock {
    path: PathBuf,
    _file: std::fs::File,
}

impl Drop for SettingsLock {
    fn drop(&mut self) {
        if cfg!(not(windows)) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Releases this session's settings claim when dropped, so startup errors and panics never
/// leave the launcher looking at a held lock.
#[derive(Debug, Default)]
pub struct ReleaseOnDrop;

impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        release_lock();
    }
}

const START_TOLERANCE_SECS: u64 = 120;

/// Claims `lmb_path` for this session, or reports the live larp process that already owns it
/// and makes the file read-only here.
pub fn acquire_lock(lmb_path: &Path) -> io::Result<Claim> {
    acquire_with(lmb_path, &own_marker(), is_live_larp_pid)
}

fn acquire_with(lmb_path: &Path, me: &LockMarker, live: impl Fn(u32, u64) -> bool) -> io::Result<Claim> {
    match claim_with(&lock_path(lmb_path), me, live)? {
        Ok(lock) => {
            *LOCK.lock().unwrap_or_else(|e| e.into_inner()) = Some(lock);
            Ok(Claim::Owned)
        }
        Err(pid) => {
            lmb_config::refuse_writes(lmb_path);
            Ok(Claim::HeldBy(pid))
        }
    }
}

fn claim_with(path: &Path, me: &LockMarker, live: impl Fn(u32, u64) -> bool) -> io::Result<Result<SettingsLock, u32>> {
    if let Ok(text) = std::fs::read_to_string(path)
        && let LockProbe::Held(holder) = classify_marker(&text, |pid, started| pid != me.pid && live(pid, started))
    {
        return Ok(Err(holder.pid));
    }
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = match open_exclusive(path) {
        Ok(file) => file,
        Err(e) if is_sharing_violation(&e) => {
            let holder = std::fs::read_to_string(path).ok().and_then(|text| parse_marker(&text)).map_or(0, |m| m.pid);
            return Ok(Err(holder));
        }
        Err(e) => return Err(e),
    };
    file.set_len(0)?;
    file.write_all(format_marker(me).as_bytes())?;
    file.sync_all()?;
    Ok(Ok(SettingsLock { path: path.to_path_buf(), _file: file }))
}

/// Drops this session's claim; the marker is removed with it.
pub fn release_lock() {
    drop(LOCK.lock().unwrap_or_else(|e| e.into_inner()).take());
}

fn own_marker() -> LockMarker {
    LockMarker {
        pid: std::process::id(),
        started_unix: own_start_unix(),
        image_hint: std::env::current_exe().map(|exe| exe.display().to_string()).unwrap_or_default(),
    }
}

fn is_live_larp_pid(pid: u32, started_unix: u64) -> bool {
    is_live_pid_of(pid, started_unix, is_larp_image)
}

fn is_live_pid_of(pid: u32, started_unix: u64, image_fits: impl Fn(&str) -> bool) -> bool {
    process_facts(pid).is_some_and(|(image, started)| image_fits(&image) && started.abs_diff(started_unix) <= START_TOLERANCE_SECS)
}

fn is_larp_image(image: &str) -> bool {
    let name = image.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
    name.starts_with("larp") && name.ends_with(".exe") && name != "larp-launcher.exe"
}

#[cfg(windows)]
fn open_exclusive(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
    use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_READ};
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(path)
}

#[cfg(not(windows))]
fn open_exclusive(path: &Path) -> io::Result<std::fs::File> {
    std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)
}

fn is_sharing_violation(e: &io::Error) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    cfg!(windows) && e.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
}

#[cfg(windows)]
fn own_start_unix() -> u64 {
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe { handle_facts(GetCurrentProcess()) }.map_or(0, |(_, started)| started)
}

#[cfg(not(windows))]
fn own_start_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

#[cfg(windows)]
fn process_facts(pid: u32) -> Option<(String, u64)> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let facts = handle_facts(handle);
        CloseHandle(handle);
        facts
    }
}

#[cfg(not(windows))]
fn process_facts(_pid: u32) -> Option<(String, u64)> {
    None
}

#[cfg(windows)]
unsafe fn handle_facts(handle: windows_sys::Win32::Foundation::HANDLE) -> Option<(String, u64)> {
    use windows_sys::Win32::Foundation::{FILETIME, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, GetProcessTimes, PROCESS_NAME_WIN32, QueryFullProcessImageNameW};
    unsafe {
        let mut code = 0u32;
        if GetExitCodeProcess(handle, &mut code) == 0 || code != STILL_ACTIVE as u32 {
            return None;
        }
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        if QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, name.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) == 0 {
            return None;
        }
        let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        Some((String::from_utf16_lossy(&name[..len as usize]), (ticks / 10_000_000).saturating_sub(11_644_473_600)))
    }
}

/// The backup written before the first migration of `lmb_path`: `<file name>.bak`.
pub fn backup_path(lmb_path: &Path) -> PathBuf {
    let mut name = lmb_path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".bak");
    lmb_path.with_file_name(name)
}

/// Rewrites `lmb_path` in the canonical layout when migration changes anything, after copying
/// the original text to the backup path unless an earlier migration already left one.
pub fn migrate_file(lmb_path: &Path) -> io::Result<Option<MigrationReport>> {
    let text = match std::fs::read_to_string(lmb_path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let before = LmbDoc::parse(&text);
    let mut after = before.clone();
    let report = migrate_in_place(&mut after);
    if after == before {
        return Ok(None);
    }
    let backup = backup_path(lmb_path);
    if !backup.try_exists()? {
        lmb_config::write_atomic_bytes(&backup, text.as_bytes())?;
    }
    lmb_config::update_atomic(lmb_path, |_| {})?;
    Ok(Some(report))
}

/// What the display and the files beside `larp.exe` allow, read through a standalone DXGI
/// factory so no D3D12 device exists yet. Anything that cannot be read counts as available, so a
/// failed probe never blocks a setting.
pub fn probe_caps(exe_dir: &Path) -> SystemCaps {
    let xess_override = std::env::var_os("LARP_XESS_PATH").filter(|v| !v.is_empty()).map(PathBuf::from);
    probed_caps(
        exe_dir,
        larp_gpu::sysprobe::display_facts(),
        xess_override.as_deref(),
        larp_gpu::monitor::chosen_refresh_hz(),
    )
}

fn probed_caps(
    exe_dir: &Path,
    display: Option<larp_gpu::sysprobe::DisplayFacts>,
    xess_override: Option<&Path>,
    refresh_hz: Option<u32>,
) -> SystemCaps {
    normalize_caps(&RawHardwareProbe {
        vram_mib: display.map_or(0, |d| mib(d.dedicated_vram)),
        has_xess_fg_dll: has_xess_fg(exe_dir, xess_override),
        hdr_capable: display.and_then(|d| d.hdr_capable),
        vrr_capable: display.and_then(|d| d.vrr_capable),
        refresh_hz,
    })
}

fn mib(bytes: u64) -> u32 {
    u32::try_from(bytes / (1024 * 1024)).unwrap_or(u32::MAX)
}

/// Environment the startup applies so the runtime starts with what the pipeline resolved: the
/// frame generation backend and multiplier, the XeSS multiplier and Frame Warp.
pub fn pipeline_env(effective: &EffectivePipeline) -> Vec<(&'static str, String)> {
    let mut env = Vec::new();
    let changed = |truth: &FeatureTruth| matches!(truth.status, FeatureStatus::Blocked { .. } | FeatureStatus::Adjusted { .. });
    if changed(&effective.upscaler) {
        env.push(("LARP_UPSCALER", effective.upscaler.effective.clone()));
    }
    let generating = effective.fg_multiplier.factor() > 1;
    if generating && !matches!(effective.fg_backend, FgBackend::Auto | FgBackend::Off) {
        env.push(("LARP_FRAME_GENERATOR", effective.fg_backend.as_str().to_owned()));
    }
    env.push(("LARP_FRAME_GENERATION", effective.fg_multiplier.as_str().to_owned()));
    let xess = if generating && effective.fg_backend == FgBackend::Xess { effective.fg_multiplier.factor().min(4) } else { 0 };
    env.push(("LARP_XESS_FG", xess.to_string()));
    if changed(&effective.frame_warp) && effective.frame_warp.effective == "off" {
        env.push(("LARP_FRAME_WARP", "off".to_owned()));
    }
    env
}

/// Resolves the startup pipeline for `doc`. The values of the `overridden` environment variable
/// and `[overrides]` names are read from the environment and replace the saved choices, so the
/// runtime starts with what they ask for.
pub fn resolve(doc: &LmbDoc, caps: SystemCaps, overridden: BTreeSet<String>) -> (PipelineIntent, EffectivePipeline) {
    let env: Vec<(String, String)> =
        overridden.iter().filter_map(|name| std::env::var(name).ok().map(|value| (name.clone(), value))).collect();
    let mut intent = pipeline_intent(doc, &env);
    intent.overridden_keys.extend(overridden.iter().cloned());
    let effective = resolve_pipeline(&intent, &caps);
    let _ = BOOT.set(Boot {
        intent: intent.clone(),
        effective: Some(effective.clone()),
        caps,
        overridden,
        raw: raw_stamps(&larp_settings_core::rt_quality::effective(doc)),
    });
    (intent, effective)
}

fn env_value(env: &[(String, String)], name: &str) -> Option<String> {
    env.iter()
        .find(|(key, _)| key.trim().eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
}

fn pipeline_intent(doc: &LmbDoc, env: &[(String, String)]) -> PipelineIntent {
    resolve_pipeline_intent(doc, |name| env_value(env, name))
}

/// Says which ray tracing tier this session runs, or which half of a hand-edited choice wins.
pub fn note_rt_quality(saved: &larp_settings_core::toml::LmbDoc) {
    use larp_settings_core::rt_quality;
    if let Some(tier) = rt_quality::tier(saved) {
        println!("settings       trazado de rayos: {}", tier.name());
        tracing::info!(escalon = tier.name(), "trazado de rayos: el escalón fija los ajustes sueltos");
    } else if let Some(why) = rt_quality::contradiction(saved) {
        tracing::warn!("trazado de rayos: {why}");
    }
}

/// Records that the startup set `var` to what the pipeline resolved.
pub fn note_pipeline_var(var: &'static str) {
    PIPELINE_VARS.lock().unwrap_or_else(|e| e.into_inner()).insert(var);
}

/// The value the startup set for `var` from the resolved pipeline, which outranks the saved choice
/// for this run.
pub fn pipeline_value(var: &str) -> Option<String> {
    let noted = PIPELINE_VARS.lock().unwrap_or_else(|e| e.into_inner()).contains(var);
    noted.then(|| std::env::var(var).ok()).flatten()
}

/// What the startup pipeline resolved this session, once the boot pipeline ran.
pub fn boot_effective() -> Option<EffectivePipeline> {
    BOOT.get().and_then(|boot| boot.effective.clone())
}

/// Capabilities probed at startup; a session without a startup probe allows everything.
pub fn boot_caps() -> SystemCaps {
    BOOT.get().map_or_else(fail_open_caps, |boot| boot.caps)
}

/// The startup intent and machine probe this session resolved, once the boot pipeline ran.
pub fn boot_pipeline() -> Option<(PipelineIntent, SystemCaps)> {
    BOOT.get().map(|boot| (boot.intent.clone(), boot.caps))
}

/// The saved raw engine values this session stamps into the settings block.
pub fn boot_raw_stamps() -> &'static [RawStamp] {
    BOOT.get().map_or(&[], |boot| boot.raw.as_slice())
}

/// Environment variable and `[overrides]` names that own pipeline settings this session.
pub fn boot_overrides() -> BTreeSet<String> {
    BOOT.get().map(|boot| boot.overridden.clone()).unwrap_or_default()
}

pub(super) fn fail_open_caps() -> SystemCaps {
    SystemCaps {
        vram_mib: 0,
        has_xess_fg_dll: true,
        hdr_capable: true,
        vrr_capable: true,
        refresh_hz: None,
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("larp-boot-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn marker_of(path: &Path) -> Option<LockMarker> {
        parse_marker(&std::fs::read_to_string(path).ok()?)
    }

    fn other(pid: u32) -> LockMarker {
        LockMarker { pid, started_unix: 1, image_hint: "other".to_owned() }
    }

    #[test]
    fn a_live_process_counts_only_with_a_larp_image_and_its_own_start_time() {
        let me = own_marker();
        let any_image = |_: &str| true;
        assert!(is_live_pid_of(me.pid, me.started_unix, any_image), "{me:?}");
        assert!(!is_live_pid_of(me.pid, me.started_unix + 10 * START_TOLERANCE_SECS, any_image), "{me:?}");
        assert!(!is_live_pid_of(me.pid, me.started_unix, |_| false), "{me:?}");
        assert!(is_larp_image("larp.exe"));
        assert!(is_larp_image("larp-znver5.exe"));
        assert!(is_larp_image(r"C:\Larp\bin\larp-znver5.exe"));
        assert!(!is_larp_image("larp-launcher.exe"));
        assert!(!is_larp_image(r"C:\Larp\larp-launcher.exe"));
        assert!(!is_larp_image(r"C:\Windows\notepad.exe"));
    }

    #[test]
    fn a_live_larp_owner_keeps_the_file_and_this_session_cannot_write_it() {
        let dir = temp_dir("live");
        let lmb = dir.join("lmb.toml");
        std::fs::write(&lmb, "[graphics]\nvignette = true\n").expect("seed lmb");
        let owner = own_marker();
        std::fs::write(lock_path(&lmb), format_marker(&owner)).expect("seed lock");
        let live = |pid, started| is_live_pid_of(pid, started, |_| true);
        assert_eq!(acquire_with(&lmb, &other(owner.pid + 1), live).expect("claim"), Claim::HeldBy(owner.pid));
        assert_eq!(marker_of(&lock_path(&lmb)), Some(owner));
        let refused = lmb_config::update_atomic(&lmb, |doc| doc.set("graphics", "vignette", lmb_config::LmbValue::Bool(false)));
        assert_eq!(refused.map_err(|e| e.kind()), Err(io::ErrorKind::PermissionDenied));
        assert_eq!(std::fs::read_to_string(&lmb).expect("lmb"), "[graphics]\nvignette = true\n");
    }

    #[test]
    fn a_marker_whose_pid_was_reused_or_died_is_taken_over() {
        let dir = temp_dir("stale");
        let path = lock_path(&dir.join("lmb.toml"));
        let reused = LockMarker { started_unix: own_marker().started_unix + 10 * START_TOLERANCE_SECS, ..own_marker() };
        std::fs::write(&path, format_marker(&reused)).expect("seed lock");
        let me = other(7);
        let lock = claim_with(&path, &me, |pid, started| is_live_pid_of(pid, started, |_| true)).expect("claim").expect("stale marker is replaced");
        assert_eq!(marker_of(&path), Some(me));
        drop(lock);
        assert!(!path.exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_second_claimer_meets_the_open_claim_even_when_the_marker_looks_dead() {
        let dir = temp_dir("exclusive");
        let path = lock_path(&dir.join("lmb.toml"));
        let first = other(11);
        let lock = claim_with(&path, &first, |_, _| false).expect("first").expect("free");
        assert_eq!(claim_with(&path, &other(12), |_, _| false).expect("second").map(|_| ()), Err(11));
        assert_eq!(marker_of(&path), Some(first));
        drop(lock);
        assert!(!path.exists());
        assert!(claim_with(&path, &other(12), |_, _| false).expect("third").is_ok());
    }

    #[test]
    fn migration_backs_up_the_original_once_and_rewrites_canonical_keys() {
        let dir = temp_dir("migrate");
        let lmb = dir.join("lmb.toml");
        let legacy = "[graphics]\nupscaler = \"dlss-rr\"\nframe_generator = \"dlss\"\nstreamline = \"on\"\nframe_generation = \"3x\"\nreflex = \"boost\"\n";
        std::fs::write(&lmb, legacy).expect("seed");
        let report = migrate_file(&lmb).expect("migrate").expect("changed");
        assert!(!report.moved_keys.is_empty());
        assert_eq!(std::fs::read_to_string(backup_path(&lmb)).expect("bak"), legacy);
        let doc = LmbDoc::parse(&std::fs::read_to_string(&lmb).expect("migrated"));
        let get = |key: &str| doc.get("graphics", key).and_then(|v| v.scalar_text());
        assert_eq!(get("upscaler").as_deref(), Some("fsr"));
        assert_eq!(get("ray_reconstruction"), None);
        assert_eq!(get("fg_backend").as_deref(), Some("auto"));
        assert_eq!(get("fg_multiplier").as_deref(), Some("3x"));
        assert_eq!(get("latency_mode"), None, "Reflex leaves nothing behind");
        for legacy_key in ["frame_generator", "streamline", "frame_generation", "reflex"] {
            assert_eq!(get(legacy_key), None, "{legacy_key}");
        }
        std::fs::write(&lmb, "[graphics]\nreflex = \"on\"\n").expect("second legacy");
        assert!(migrate_file(&lmb).expect("second").is_some());
        assert_eq!(std::fs::read_to_string(backup_path(&lmb)).expect("bak"), legacy);
    }

    #[test]
    fn blocked_and_adjusted_features_reach_the_runtime() {
        let doc = LmbDoc::parse("[graphics]\nupscaler = \"fsr\"\nfg_backend = \"fsr\"\nfg_multiplier = \"4x\"\nlatency_mode = \"frame_warp\"\n");
        let env = env_of(&resolve_pipeline(&PipelineIntent::from_lmb(&doc), &fail_open_caps()));
        let value = |var: &str| env.iter().find(|(name, _)| *name == var).map(|(_, v)| v.as_str());
        assert_eq!(value("LARP_FRAME_GENERATOR"), Some("fsr"));
        assert_eq!(value("LARP_FRAME_GENERATION"), Some("2x"), "FSR makes one frame for each of the title's");
        assert_eq!(value("LARP_XESS_FG"), Some("0"));
        assert_eq!(value("LARP_FRAME_WARP"), Some("off"), "Frame Warp waits for frame generation to be off");
        assert_eq!(value("LARP_UPSCALER"), None);
    }

    fn env_of(effective: &EffectivePipeline) -> Vec<(&'static str, String)> {
        pipeline_env(effective)
    }

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn every_resolved_backend_and_multiplier_reaches_the_runtime_variables() {
        for (text, want) in [
            ("fg_backend = \"fsr\"\nfg_multiplier = \"2x\"", [Some("fsr"), Some("2x"), Some("0")]),
            ("fg_backend = \"mvfg\"\nfg_multiplier = \"3x\"", [Some("mvfg"), Some("3x"), Some("0")]),
            ("frame_generator = \"mvfg\"\nframe_generation = \"6x\"", [Some("mvfg"), Some("6x"), Some("0")]),
            ("upscaler = \"xess\"\nfg_backend = \"xess\"\nfg_multiplier = \"6x\"", [Some("xess"), Some("4x"), Some("4")]),
            ("fg_backend = \"dlss_streamline\"\nfg_multiplier = \"2x\"", [Some("fsr"), Some("2x"), Some("0")]),
            ("fg_backend = \"fsr\"\nfg_multiplier = \"off\"", [None, Some("off"), Some("0")]),
        ] {
            let doc = LmbDoc::parse(&format!("[graphics]\n{text}\n"));
            let env = env_of(&resolve_pipeline(&PipelineIntent::from_lmb(&doc), &fail_open_caps()));
            let value = |var: &str| env.iter().find(|(name, _)| *name == var).map(|(_, v)| v.as_str());
            let got = ["LARP_FRAME_GENERATOR", "LARP_FRAME_GENERATION", "LARP_XESS_FG"].map(value);
            assert_eq!(got, want, "{text}");
        }
    }

    #[test]
    fn an_environment_override_replaces_the_saved_choice_before_resolving() {
        let doc = LmbDoc::parse("[graphics]\nupscaler = \"fsr\"\nfg_backend = \"fsr\"\nfg_multiplier = \"2x\"\nlatency_mode = \"off\"\n");
        let intent = pipeline_intent(
            &doc,
            &pairs(&[
                ("LARP_FG_BACKEND", "mvfg"),
                ("LARP_FRAME_GENERATION", "4x"),
                ("LARP_FRAME_WARP", "on"),
                ("LARP_UPSCALER", "dittosr"),
            ]),
        );
        assert_eq!(intent.fg_backend, larp_settings_core::pipeline::FgBackend::Mvfg);
        assert_eq!(intent.fg_multiplier.as_str(), "4x");
        assert_eq!(intent.latency_mode.as_str(), "frame_warp");
        assert_eq!(intent.upscaler.as_str(), "dittosr");
        for name in ["LARP_FG_BACKEND", "LARP_FRAME_GENERATION", "LARP_FRAME_WARP", "LARP_UPSCALER"] {
            assert!(intent.overridden_keys.contains(name), "{name}");
        }

        let xess = pipeline_intent(&doc, &pairs(&[("LARP_XESS_FG", "3")]));
        assert_eq!((xess.fg_backend.as_str(), xess.fg_multiplier.as_str()), ("xess", "3x"));
        let digits = pipeline_intent(&doc, &pairs(&[("LARP_FRAME_GENERATION", "3"), ("LARP_UPSCALER", "0")]));
        assert_eq!((digits.fg_multiplier.as_str(), digits.upscaler.as_str()), ("3x", "off"));
        let warp_off = pipeline_intent(
            &LmbDoc::parse("[graphics]\nlatency_mode = \"frame_warp\"\n"),
            &pairs(&[("LARP_FRAME_WARP", "off")]),
        );
        assert_ne!(warp_off.latency_mode.as_str(), "frame_warp");
        let untouched = pipeline_intent(&doc, &[]);
        assert_eq!(untouched.fg_backend.as_str(), "fsr");
        assert!(untouched.overridden_keys.is_empty());
    }

    #[test]
    fn the_machine_probe_reads_files_and_display_facts_and_fails_open() {
        let dir = temp_dir("facts");
        for rel in [
            "xess/libxess_fg.dll",
            "xess/libxell.dll",
        ] {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).expect("dir");
            std::fs::write(&path, b"").expect("dll");
        }
        let display = larp_gpu::sysprobe::DisplayFacts {
            dedicated_vram: 16 << 30,
            hdr_capable: Some(true),
            vrr_capable: Some(false),
        };
        let caps = probed_caps(&dir, Some(display), None, Some(144));
        assert_eq!(caps.vram_mib, 16 << 10);
        assert!(caps.has_xess_fg_dll && caps.hdr_capable && !caps.vrr_capable);
        let unknown = probed_caps(&temp_dir("facts-none"), None, None, None);
        assert!(unknown.hdr_capable && unknown.vrr_capable && !unknown.has_xess_fg_dll);
        assert_eq!((caps.refresh_hz, unknown.refresh_hz), (Some(144), None));
    }

    #[test]
    fn probing_the_machine_never_starts_the_d3d12_host() {
        const CHILD: &str = "LARP_TEST_PROBE_WITHOUT_HOST";
        const NAME: &str = "settings::boot::tests::probing_the_machine_never_starts_the_d3d12_host";
        if std::env::var_os(CHILD).is_none() {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", NAME])
                .env(CHILD, "1")
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        assert!(!larp_gpu::host_started(), "nothing in this child starts the host first");
        let _ = probe_caps(Path::new("."));
        assert!(!larp_gpu::host_started(), "the startup probe must not create the D3D12 host");
    }

    #[test]
    fn every_raw_choice_becomes_its_engine_number_and_unknown_entries_are_skipped() {
        for raw in RAW_BLOCK_REGISTRY {
            let texts: Vec<(String, f64)> = if raw.kind == BlockKind::Bool {
                vec![("off".to_owned(), 0.0), ("on".to_owned(), 1.0)]
            } else {
                raw.choices.iter().map(|choice| (choice.text.to_owned(), choice.value)).collect()
            };
            for (text, value) in texts {
                let doc = LmbDoc::parse(&format!("[raw_block]\n{} = \"{text}\"\n", raw.key));
                let want = RawStamp { key: raw.key, at: raw.offset, kind: raw.kind, value };
                assert_eq!(raw_stamps(&doc), vec![want], "{} {text}", raw.key);
            }
        }
        let doc = LmbDoc::parse("[raw_block]\nmirror_quality = \"insane\"\nnot_a_field = \"high\"\nasync_compute_enabled = true\n");
        let stamps = raw_stamps(&doc);
        assert_eq!(stamps.len(), 1, "{stamps:?}");
        assert_eq!((stamps[0].key, stamps[0].value), ("async_compute_enabled", 1.0));
    }
}
