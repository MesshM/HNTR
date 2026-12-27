//! Native mod DLL/ASI loader for `larp`.
//!
//! - Built-in `mods\` loader: loads every `.dll` / `.asi` in `<larp-root>\mods`, `<exe-dir>\mods`,
//!   and `%LOCALAPPDATA%\larp\mods` (deduplicated by filename). Set `LARP_NO_MODS=1` to disable.
//!   Non-proxy `.dll` and `.asi` plugins load after the title image is ready. When an optional
//!   delegated plugin host (`LARP_PLUGIN_HOST=<dll>`) loads successfully, it owns neighboring
//!   `.asi` plugins; if the host fails to load, larp still tries those plugins itself.
//! - A `winmm.dll` proxy beside `larp.exe`: `winmm.dll` is delay-loaded (`build.rs`), so it is
//!   loaded here, first, by its full path, instead of while Windows starts the process (the
//!   log and the run summary say which `winmm.dll` was loaded and from where).
//! - `LARP_HOST_NAME=<file name>` (`host_name`): the main module goes by that name while all of
//!   the above load, for mods that only start in a host program they know.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Non-system `winmm.dll` proxy loaded beside `larp.exe` by [`load_winmm`].
static WINMM_PROXY: OnceLock<PathBuf> = OnceLock::new();

#[cfg(windows)]
fn without_load_dialogs<T>(load: impl FnOnce() -> Result<T, u32>) -> Result<T, u32> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::Diagnostics::Debug::{
        GetThreadErrorMode, SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX, SetThreadErrorMode,
    };

    struct RestoreErrorMode(u32);
    impl Drop for RestoreErrorMode {
        fn drop(&mut self) {
            // SAFETY: restore the mode saved on this thread by SetThreadErrorMode.
            unsafe { SetThreadErrorMode(self.0, std::ptr::null_mut()) };
        }
    }

    let mut previous = 0;
    // SAFETY: the flags are valid and the out pointer lives through the call.
    unsafe {
        let mode = GetThreadErrorMode() | SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX;
        if SetThreadErrorMode(mode, &mut previous) == 0 {
            return Err(GetLastError());
        }
    }
    let _restore = RestoreErrorMode(previous);
    load()
}

#[cfg(windows)]
fn load_library_wide(path: &[u16]) -> Result<windows_sys::Win32::Foundation::HMODULE, u32> {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;

    assert_eq!(path.last(), Some(&0));
    without_load_dialogs(|| {
        // SAFETY: the UTF-16 name or path is NUL-terminated.
        let handle = unsafe { LoadLibraryW(path.as_ptr()) };
        if handle.is_null() {
            Err(unsafe { GetLastError() })
        } else {
            Ok(handle)
        }
    })
}

#[cfg(windows)]
fn load_library(path: &Path) -> Result<(), u32> {
    use std::os::windows::ffi::OsStrExt;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    load_library_wide(&wide).map(|_| ())
}

#[cfg(not(windows))]
fn load_library(_path: &Path) -> Result<(), u32> {
    Err(0)
}

/// Optional delegated plugin-host DLL filename (`LARP_PLUGIN_HOST=<name.dll>`).
fn configured_plugin_host() -> Option<String> {
    let raw = std::env::var("LARP_PLUGIN_HOST").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(['/', '\\']) {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

/// Matches an XInput forwarding proxy that tries to bootstrap a delegated
/// plugin host early, using both UTF-16 marker literals so unrelated XInput
/// proxies keep their startup behavior.
fn is_plugin_host_xinput_proxy(bytes: &[u8], host_dll: &str, loader_log: &str) -> bool {
    [loader_log, host_dll].into_iter().all(|text| {
        let marker: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        bytes.windows(marker.len()).any(|window| window == marker)
    })
}

/// Select XInput while it is still delay-loaded. If a forwarding proxy would
/// bootstrap a configured plugin host early, load system XInput instead and
/// let the native plugin loader run after the title image is ready.
#[cfg(windows)]
pub(crate) fn load_xinput() -> anyhow::Result<()> {
    use anyhow::Context;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

    let exe = std::env::current_exe()?;
    let Some(dir) = exe.parent() else { return Ok(()) };
    let proxy = proxy_dirs(dir)
        .into_iter()
        .map(|dir| dir.join("xinput1_4.dll"))
        .find(|proxy| proxy.is_file())
        .unwrap_or_default();
    if !proxy.is_file() {
        return Ok(());
    }
    let bytes = std::fs::read(&proxy)?;
    // A clean launch loads the system's too: left alone, Windows would find the proxy first.
    let skip_proxy = mods_disabled() || configured_plugin_host().is_some_and(|host| {
        let stem = Path::new(&host).file_stem().and_then(|s| s.to_str()).unwrap_or(&host);
        let log = format!("{stem}Loader.log");
        is_plugin_host_xinput_proxy(&bytes, &host, &log)
    });
    if skip_proxy {
        let name: Vec<u16> = "xinput1_4.dll\0".encode_utf16().collect();
        without_load_dialogs(|| {
            // SAFETY: NUL-terminated name; System32 is the only directory searched.
            let handle = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
            if handle.is_null() {
                Err(unsafe { GetLastError() })
            } else {
                Ok(())
            }
        })
        .map_err(|code| std::io::Error::from_raw_os_error(code as i32))
        .context("loading system XInput for the native plugin loader")?;
        tracing::info!(path = %proxy.display(), "using system XInput and deferring plugin host to the native mod loader");
    } else if let Err(code) = load_library(&proxy) {
        tracing::warn!(path = %proxy.display(), error = code, "XInput proxy failed to load");
    }
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn load_xinput() -> anyhow::Result<()> {
    Ok(())
}

/// Whether a `winmm.dll` beside `larp.exe` was loaded.
pub fn winmm_proxy_loaded() -> bool {
    WINMM_PROXY.get().is_some()
}

fn winmm_beside_exe() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("winmm.dll")))
}

/// Installed mods in load order after global filename deduplication.
#[derive(Default)]
struct ModPlan {
    early: Vec<PathBuf>,
    late: DeferredMods,
    skipped: Vec<PathBuf>,
}

#[derive(Default)]
pub(crate) struct DeferredMods(Vec<DeferredMod>);

enum DeferredMod {
    Library(PathBuf),
    PluginHost { dll: PathBuf, plugins: Vec<PathBuf> },
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|value| value.eq_ignore_ascii_case(ext))
}

const XINPUT_PROXIES: [&str; 6] = [
    "xinput1_1.dll",
    "xinput1_2.dll",
    "xinput1_3.dll",
    "xinput1_4.dll",
    "xinput9_1_0.dll",
    "xinputuap.dll",
];

const OTHER_PROXIES: [&str; 9] = [
    "dxgi.dll",
    "d3d9.dll",
    "d3d11.dll",
    "d3d12.dll",
    "dinput8.dll",
    "winmm.dll",
    "version.dll",
    "winhttp.dll",
    "dsound.dll",
];

fn is_xinput_proxy(name: &str) -> bool {
    XINPUT_PROXIES.contains(&name)
}

fn is_proxy_dll(name: &str) -> bool {
    is_xinput_proxy(name) || OTHER_PROXIES.contains(&name)
}

fn is_plugin_host_forwarder(path: &Path, host_dll: Option<&str>) -> bool {
    let Some(host) = host_dll else { return false };
    let stem = Path::new(host).file_stem().and_then(|s| s.to_str()).unwrap_or(host);
    let log = format!("{stem}Loader.log");
    std::fs::read(path).is_ok_and(|bytes| is_plugin_host_xinput_proxy(&bytes, host, &log))
}

fn plan_mods(folders: impl IntoIterator<Item = Vec<PathBuf>>) -> ModPlan {
    let host = configured_plugin_host();
    plan_mods_with(folders, host.as_deref(), |p| is_plugin_host_forwarder(p, host.as_deref()))
}

fn plan_mods_with(
    folders: impl IntoIterator<Item = Vec<PathBuf>>,
    plugin_host: Option<&str>,
    forwards_host: impl Fn(&Path) -> bool,
) -> ModPlan {
    let mut plan = ModPlan::default();
    let mut seen = HashSet::new();
    for mut files in folders {
        files.sort();
        let unique: Vec<_> = files
            .into_iter()
            .filter_map(|path| {
                let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
                if is_xinput_proxy(&name) && forwards_host(&path) {
                    plan.skipped.push(path);
                    return None;
                }
                seen.insert(name.clone()).then_some((path, name))
            })
            .collect();
        let has_host = plugin_host.is_some_and(|h| unique.iter().any(|(_, name)| name == h));
        let mut plugins: Vec<_> = if has_host {
            unique
                .iter()
                .filter(|(path, _)| has_ext(path, "asi"))
                .map(|(path, _)| path.clone())
                .collect()
        } else {
            Vec::new()
        };
        for (path, name) in unique {
            if plugin_host.is_some_and(|h| name == h) {
                plan.late.0.push(DeferredMod::PluginHost {
                    dll: path,
                    plugins: std::mem::take(&mut plugins),
                });
            } else if has_host && has_ext(&path, "asi") {
                // Delegated to the sibling plugin host DLL.
            } else if is_proxy_dll(&name) {
                plan.early.push(path);
            } else {
                plan.late.0.push(DeferredMod::Library(path));
            }
        }
    }
    plan
}

/// Skip macOS AppleDouble sidecars before looking at the extension.
fn is_mod_file(path: &Path) -> bool {
    path.file_name().is_some_and(|name| !name.as_encoded_bytes().starts_with(b"._")) && path.is_file()
}

/// Only include the native plugins that the mod loader can load.
fn read_dir_mods(dir: PathBuf) -> Option<Vec<PathBuf>> {
    let entries = std::fs::read_dir(dir).ok()?;
    Some(
        entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|p| is_mod_file(p) && (has_ext(p, "dll") || has_ext(p, "asi")))
            .collect(),
    )
}

/// If the exe folder itself holds a configured plugin host, only scan it and adjacent ASIs.
fn bin_plugin_host_files(bin_dir: &Path, host_dll: &str) -> Option<Vec<PathBuf>> {
    let entries: Vec<PathBuf> = std::fs::read_dir(bin_dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| is_mod_file(p))
        .collect();
    let has_host = entries
        .iter()
        .any(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(host_dll)));
    if !has_host {
        return None;
    }
    Some(
        entries
            .into_iter()
            .filter(|p| {
                p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(host_dll))
                    || has_ext(p, "asi")
            })
            .collect(),
    )
}

fn load_mod(path: &Path) -> bool {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    match load_library(path) {
        Ok(()) => {
            tracing::info!(mod_name = %name, path = %path.display(), "mod loaded");
            eprintln!("Mod {name} loaded ({}).", path.display());
            true
        }
        Err(code) => {
            tracing::warn!(mod_name = %name, path = %path.display(), error = code, "mod failed to load");
            eprintln!("Mod {name} did not load (Windows error {code}): running without it.");
            false
        }
    }
}

const EXTERNAL_ACHIEVEMENT_DLLS: &[&str] = &[
    "achievements.dll",
    "achievements-with-graphics.dll",
    "local_achievements.dll",
    "vicetrack.dll",
    "rage9_ach_notifier.dll",
    "meritline.dll",
];

fn is_external_achievement_dll(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        EXTERNAL_ACHIEVEMENT_DLLS
            .iter()
            .any(|known| name.eq_ignore_ascii_case(known))
    })
}

fn detect_external_achievement_mod(plan: &ModPlan) -> Option<String> {
    for path in &plan.early {
        if is_external_achievement_dll(path) {
            return path.file_name().map(|n| n.to_string_lossy().into_owned());
        }
    }
    for module in &plan.late.0 {
        match module {
            DeferredMod::Library(path) => {
                if is_external_achievement_dll(path) {
                    return path.file_name().map(|n| n.to_string_lossy().into_owned());
                }
            }
            DeferredMod::PluginHost { dll, plugins } => {
                for path in std::iter::once(dll).chain(plugins.iter()) {
                    if is_external_achievement_dll(path) {
                        return path.file_name().map(|n| n.to_string_lossy().into_owned());
                    }
                }
            }
        }
    }
    None
}

impl DeferredMods {
    pub(crate) fn libraries(&self) -> impl Iterator<Item = &Path> {
        self.0.iter().flat_map(|module| {
            let (dll, plugins) = match module {
                DeferredMod::Library(path) => (path, [].as_slice()),
                DeferredMod::PluginHost { dll, plugins } => (dll, plugins.as_slice()),
            };
            std::iter::once(dll).chain(plugins).map(PathBuf::as_path)
        })
    }

    pub(crate) fn contains_library(&self, name: &str) -> bool {
        self.0.iter().any(|module| {
            let path = match module {
                DeferredMod::Library(path) | DeferredMod::PluginHost { dll: path, .. } => path,
            };
            path.file_name().is_some_and(|filename| filename.eq_ignore_ascii_case(name))
        })
    }

    fn load_with(self, mut load: impl FnMut(&Path) -> bool) {
        for module in self.0 {
            match module {
                DeferredMod::Library(path) => {
                    load(&path);
                }
                DeferredMod::PluginHost { dll, plugins } => {
                    let loaded = load(&dll);
                    for plugin in plugins {
                        if loaded {
                            tracing::info!(path = %plugin.display(), host = %dll.display(), "plugin left to delegated host");
                        } else {
                            load(&plugin);
                        }
                    }
                }
            }
        }
    }

    /// Load title patching mods after image writes, while preserving the optional host alias.
    pub(crate) fn load(self) {
        if !self.0.is_empty() {
            let _host = crate::host_name::apply();
            self.load_with(load_mod);
        }
    }
}

const CLEAN_LAUNCH_ENV: [(&str, Option<&str>); 1] = [
    ("LARP_NO_MODS", Some("1")),
];

static CLEAN_LAUNCH: OnceLock<bool> = OnceLock::new();

fn no_mods_asked() -> bool {
    std::env::var("LARP_NO_MODS").is_ok_and(|v| v.trim() == "1")
}

pub(crate) fn latch_clean_launch() -> bool {
    *CLEAN_LAUNCH.get_or_init(|| {
        let clean = no_mods_asked();
        if clean {
            for (var, value) in CLEAN_LAUNCH_ENV {
                match value {
                    Some(value) => unsafe { std::env::set_var(var, value) },
                    None => unsafe { std::env::remove_var(var) },
                }
            }
        }
        clean
    })
}

pub(crate) fn clean_launch_owns(var: &str) -> bool {
    CLEAN_LAUNCH_ENV.iter().any(|(owned, _)| owned.eq_ignore_ascii_case(var))
}

fn mods_disabled() -> bool {
    CLEAN_LAUNCH.get().is_some_and(|&clean| clean) || no_mods_asked()
}

/// The converter leaves its manifest beside the game it made. There the executable is in the
/// installation's root, not in its `bin`, and everything it loads belongs to that folder.
fn is_native_install(exe_dir: &Path) -> bool {
    exe_dir.join("larp-manifest.json").is_file()
}

/// Folders of native mods, first match wins. The launcher lists and fills these two.
fn mod_dirs(exe_dir: &Path) -> Vec<PathBuf> {
    if is_native_install(exe_dir) {
        return vec![exe_dir.join("mods"), exe_dir.join("bin").join("mods")];
    }
    exe_dir.parent().map(|root| root.join("mods")).into_iter().chain([exe_dir.join("mods")]).collect()
}

/// Folders of DLLs that stand in for a system one, `bin` last.
fn proxy_dirs(exe_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![exe_dir.to_owned()];
    if is_native_install(exe_dir) {
        dirs.push(exe_dir.join("bin"));
    }
    dirs
}

#[cfg(test)]
#[test]
fn a_native_install_never_looks_for_mods_outside_its_folder() {
    let dir = std::env::temp_dir().join(format!("larp-native-mods-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(mod_dirs(&dir), [dir.parent().unwrap().join("mods"), dir.join("mods")]);
    assert_eq!(proxy_dirs(&dir), [dir.clone()]);
    std::fs::write(dir.join("larp-manifest.json"), "{}").unwrap();
    assert_eq!(mod_dirs(&dir), [dir.join("mods"), dir.join("bin").join("mods")]);
    assert_eq!(proxy_dirs(&dir), [dir.clone(), dir.join("bin")]);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn plan_installed_mods() -> ModPlan {
    if mods_disabled() {
        return ModPlan::default();
    }
    let mut folders: Vec<Vec<PathBuf>> = Vec::new();
    let exe = std::env::current_exe().ok();
    let native = exe.as_deref().and_then(Path::parent).is_some_and(is_native_install);
    if let Some(exe_dir) = exe.as_deref().and_then(Path::parent) {
        folders.extend(mod_dirs(exe_dir).into_iter().filter_map(read_dir_mods));
        let bin = proxy_dirs(exe_dir).pop().unwrap_or_default();
        let bin_dir = bin.as_path();
        if let Some(host_dll) = configured_plugin_host() {
            let already_has_host = folders.iter().flatten().any(|p| {
                p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(&host_dll))
            });
            if !already_has_host
                && let Some(beside) = bin_plugin_host_files(bin_dir, &host_dll)
            {
                folders.push(beside);
            }
        }
    }
    if !native
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
        && let Some(files) = read_dir_mods(PathBuf::from(local).join("larp").join("mods"))
    {
        folders.push(files);
    }
    plan_mods(folders)
}

/// Load early proxies and mods under the host alias. Return title patching mods
/// for the post-map phase, then restore the real host name.
pub(crate) fn load_early(host: crate::host_name::Guard) -> DeferredMods {
    let skip_adjacent_winmm = mods_disabled();
    load_winmm(host.shown_as(), skip_adjacent_winmm);
    let plan = plan_installed_mods();
    if let Some(mod_dll) = detect_external_achievement_mod(&plan) {
        tracing::info!(
            mod_dll = %mod_dll,
            "external achievement mod detected; built-in toasts and chime yield under toasts=auto while local tracking stays active"
        );
        larp_hle::achievements::set_external_mod_detected(Some(mod_dll));
    } else {
        larp_hle::achievements::set_external_mod_detected(None);
    }
    for path in &plan.skipped {
        tracing::info!(path = %path.display(), "skipping the plugin-host XInput forwarder; the native plugin loader starts it");
    }
    for path in &plan.early {
        load_mod(path);
    }
    drop(host);
    plan.late
}

/// Loads (or finds) `winmm.dll` and says which one it is: the proxy beside
/// `larp.exe`, loaded by its full path, or Windows' own.
#[cfg(windows)]
fn load_winmm(host_name: Option<&str>, skip_adjacent: bool) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetModuleHandleW, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }
    let beside = winmm_beside_exe().filter(|p| p.is_file());
    let name = wide("winmm.dll".as_ref());
    // SAFETY: NUL-terminated name.
    let mut module = unsafe { GetModuleHandleW(name.as_ptr()) };
    let already = !module.is_null();
    if module.is_null() {
        if skip_adjacent {
            // SAFETY: NUL-terminated name; System32 is the only directory searched.
            module = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        } else {
            let target = beside.as_ref().map_or(name.clone(), |p| wide(p.as_os_str()));
            module = load_library_wide(&target).unwrap_or(std::ptr::null_mut());
        }
    }
    if module.is_null() {
        tracing::warn!("winmm.dll did not load");
        eprintln!("mods: winmm.dll did not load.");
        return;
    }
    let mut path = [0u16; 520];
    // SAFETY: our own buffer and its length.
    let n = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) };
    let path = String::from_utf16_lossy(&path[..n as usize]);
    let mut system = [0u16; 260];
    // SAFETY: our own buffer and its length.
    let n = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) };
    let system = String::from_utf16_lossy(&system[..n as usize]).to_ascii_lowercase();
    let is_system = path.to_ascii_lowercase().starts_with(&system);
    if !is_system {
        let _ = WINMM_PROXY.set(PathBuf::from(&path));
    }
    let kind = if is_system { "Windows' own" } else { "proxy beside larp" };
    let when = if already { "already loaded at startup" } else { "loaded now" };
    let host = host_name.map_or("real name".to_owned(), |n| format!("shown as {n}"));
    tracing::info!(path = %path, kind, when, host = %host, "winmm.dll");
    println!("mods           winmm.dll: {path} ({kind}, {when}); program {host} while it loaded");
    if skip_adjacent && is_system {
        tracing::info!("using system winmm.dll without the adjacent winmm.dll");
    } else if skip_adjacent {
        tracing::warn!("a non-system winmm.dll was already loaded although mods are turned off");
    } else if is_system && beside.is_some() {
        tracing::warn!("a winmm.dll beside larp.exe exists, but Windows' own is the one loaded");
        println!("mods           winmm.dll beside larp.exe NOT in use: Windows' own was loaded first");
    }
}

#[cfg(not(windows))]
fn load_winmm(_host_name: Option<&str>, _skip_adjacent: bool) {}

#[cfg(all(test, windows))]
mod clean_launch_tests {
    use super::*;

    const CHILD: &str = "LARP_TEST_CLEAN_LAUNCH";
    const NAME: &str = "mods::clean_launch_tests::a_clean_launch_loads_no_proxy_or_mod_whatever_the_saved_overrides_say";

    #[test]
    fn a_clean_launch_loads_no_proxy_or_mod_whatever_the_saved_overrides_say() {
        if let Ok(case) = std::env::var(CHILD) {
            return start(&case);
        }
        for case in ["clean_blank", "clean_restored", "clean_lower_case", "modded"] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child.args(["--exact", NAME]).env(CHILD, case);
            for (var, _) in CLEAN_LAUNCH_ENV {
                child.env_remove(var);
            }
            child.env_remove("LARP_AUDIO_RING_8");
            if case != "modded" {
                child.env("LARP_NO_MODS", "1");
            }
            let output = child.output().unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success() && stdout.contains("1 passed"), "{case}: {stdout}{}", String::from_utf8_lossy(&output.stderr));
        }
    }

    fn start(case: &str) {
        use larp_hle::settings::lmb_config;
        let dir = std::env::temp_dir().join(format!("larp-clean-launch-{}", std::process::id()));
        let mods = dir.join("larp").join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("version.dll");
        let proxy = dir.join("version.dll");
        std::fs::copy(&system, &proxy).unwrap();
        std::fs::copy(&system, mods.join("example.dll")).unwrap();
        unsafe { std::env::set_var("LOCALAPPDATA", &dir) };
        let overrides = match case {
            "clean_restored" => "LARP_NO_MODS = '0'\n",
            "clean_lower_case" => "larp_no_mods = ''\n",
            _ => "LARP_NO_MODS = ''\n",
        };
        let config = dir.join("lmb.toml");
        let is_clamped = case == "clean_restored";
        std::fs::write(&config, format!("[audio]\nlegacy_audio_clamp = {is_clamped}\n[overrides]\nLARP_CUSTOM_PIN = '42'\n{overrides}")).unwrap();
        lmb_config::set_active_path(lmb_config::resolve_active_path(Some(&config)));

        let host = crate::host_name::apply();
        crate::run::menu_choices(&dir.join("title.exe"), None, None);
        let late = load_early(host);
        let plan = plan_installed_mods();
        let planned = !late.0.is_empty() || !plan.early.is_empty() || !plan.late.0.is_empty();

        assert_eq!(std::env::var("LARP_CUSTOM_PIN").as_deref(), Ok("42"), "other overrides still apply");
        assert_eq!(std::env::var("LARP_AUDIO_RING_8").as_deref() == Ok("0"), is_clamped, "only the saved clamp turns the audio ring off");
        if case == "modded" {
            assert!(planned, "the installed mod is found without a clean launch");
        } else {
            for (var, value) in CLEAN_LAUNCH_ENV {
                assert_eq!(std::env::var(var).ok().as_deref(), value, "{var}");
            }
            assert!(!planned, "no installed mod is planned");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod mod_phase_tests {
    use super::*;

    fn folder(dir: &str, files: &[&str]) -> Vec<PathBuf> {
        files.iter().map(|name| Path::new(dir).join(name)).collect()
    }

    #[test]
    fn the_load_plan_lists_every_library_with_the_plugins_of_its_host() {
        let files = ["host.dll", "native_input.dll", "truekeys.asi"].map(PathBuf::from).to_vec();
        let plan = plan_mods_with([files], Some("host.dll"), |_| false);
        let mut listed: Vec<_> = plan.late.libraries().map(Path::to_path_buf).collect();
        listed.sort();
        assert_eq!(listed, ["host.dll", "native_input.dll", "truekeys.asi"].map(PathBuf::from));
    }

    #[test]
    fn detects_only_the_native_input_dll_in_the_mod_load_plan() {
        let plan = plan_mods_with([vec![PathBuf::from("NATIVE_Input.DLL")]], None, |_| false);
        assert!(plan.late.contains_library("native_input.dll"));
        let plan = plan_mods_with([vec![PathBuf::from("native_input.asi")]], None, |_| false);
        assert!(!plan.late.contains_library("native_input.dll"));
    }

    #[test]
    fn only_the_plugin_host_xinput_proxy_is_recognised() {
        let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        assert!(!is_plugin_host_xinput_proxy(&wide("other-proxy"), "PluginHost.dll", "PluginHostLoader.log"));
        assert!(!is_plugin_host_xinput_proxy(&wide("PluginHost.dll"), "PluginHost.dll", "PluginHostLoader.log"));
        assert!(!is_plugin_host_xinput_proxy(&wide("PluginHostLoader.log"), "PluginHost.dll", "PluginHostLoader.log"));
        assert!(is_plugin_host_xinput_proxy(
            &wide("PluginHost.dll\0path\\PluginHostLoader.log\0"),
            "PluginHost.dll",
            "PluginHostLoader.log",
        ));
    }

    #[test]
    fn plugin_host_owns_neighboring_asi_after_the_title_is_ready() {
        let plan = plan_mods_with(
            [folder("mods", &["SampleMenu.asi", "pluginhost.DLL", "SampleMod.asi", "helper.dll"])],
            Some("pluginhost.dll"),
            |_| false,
        );
        assert!(plan.early.is_empty());
        let mut called = Vec::new();
        plan.late.load_with(|path| {
            called.push(path.to_owned());
            true
        });
        assert_eq!(called, folder("mods", &["helper.dll", "pluginhost.DLL"]));
    }

    #[test]
    fn standalone_mods_wait_for_the_title_and_only_proxies_load_early() {
        let plan = plan_mods([folder(
            "mods",
            &["Trainer.asi", "dinput8.dll", "ModMee.dll", "XInput1_3.dll", "version.dll", "winmm.dll.bak.asi"],
        )]);
        assert_eq!(plan.early, folder("mods", &["XInput1_3.dll", "dinput8.dll", "version.dll"]));
        let mut called = Vec::new();
        plan.late.load_with(|path| {
            called.push(path.to_owned());
            true
        });
        assert_eq!(called, folder("mods", &["ModMee.dll", "Trainer.asi", "winmm.dll.bak.asi"]));
    }

    #[test]
    fn standalone_spawn_spot_is_present_in_deferred_mods() {
        let plan = plan_mods([folder("mods", &["Spawn_Spot.DLL", "winmm.dll"])]);
        assert!(plan.late.contains_library("spawn_spot.dll"));
        assert!(!plan.late.contains_library("winmm.dll"));
    }

    fn late_paths(plan: ModPlan) -> Vec<PathBuf> {
        let mut called = Vec::new();
        plan.late.load_with(|path| {
            called.push(path.to_owned());
            true
        });
        called
    }

    #[test]
    fn only_exact_proxy_names_load_early_and_lookalike_plugins_wait_for_the_title() {
        let plan = plan_mods([folder(
            "mods",
            &[
                "XInputMapper.dll",
                "xinput1_4.dll",
                "XInput9_1_0.dll",
                "xinputplus.dll",
                "version.dll",
                "version_helper.dll",
                "dxgi.dll",
                "dxgi_wrapper.dll",
            ],
        )]);
        assert_eq!(
            plan.early,
            folder("mods", &["XInput9_1_0.dll", "dxgi.dll", "version.dll", "xinput1_4.dll"])
        );
        assert!(plan.skipped.is_empty());
        assert_eq!(
            late_paths(plan),
            folder("mods", &["XInputMapper.dll", "dxgi_wrapper.dll", "version_helper.dll", "xinputplus.dll"])
        );
        for name in XINPUT_PROXIES.iter().chain(&OTHER_PROXIES) {
            assert!(is_proxy_dll(name), "{name}");
            assert!(!is_proxy_dll(&name.replace(".dll", "x.dll")), "{name}");
        }
    }

    #[test]
    fn a_plugin_host_xinput_forwarder_in_mods_is_skipped_and_other_proxies_still_load_early() {
        let forwarder = Path::new("mods").join("xinput1_4.dll");
        let plan = plan_mods_with(
            [folder("mods", &["xinput1_4.dll", "dinput8.dll", "PluginHost.dll", "SampleMod.asi"])],
            Some("pluginhost.dll"),
            |path| path == forwarder,
        );
        assert_eq!(plan.skipped, vec![forwarder.clone()]);
        assert_eq!(plan.early, folder("mods", &["dinput8.dll"]));
        assert_eq!(late_paths(plan), folder("mods", &["PluginHost.dll"]));

        let dinput_lookalike = plan_mods_with([folder("mods", &["dinput8.dll"])], Some("pluginhost.dll"), |_| true);
        assert!(dinput_lookalike.skipped.is_empty(), "only an XInput name can be the forwarder");
        assert_eq!(dinput_lookalike.early, folder("mods", &["dinput8.dll"]));
    }

    #[test]
    fn a_skipped_forwarder_leaves_its_name_free_for_a_real_proxy_in_a_later_folder() {
        let forwarder = Path::new("mods").join("xinput1_4.dll");
        let real = Path::new("bin").join("mods").join("XInput1_4.dll");
        let plan = plan_mods_with(
            [folder("mods", &["xinput1_4.dll", "PluginHost.dll"]), vec![real.clone()]],
            Some("pluginhost.dll"),
            |path| path == forwarder,
        );
        assert_eq!(plan.skipped, vec![forwarder]);
        assert_eq!(plan.early, vec![real]);
        assert_eq!(late_paths(plan), folder("mods", &["PluginHost.dll"]));
    }

    #[test]
    fn the_forwarder_check_reads_the_dll_on_disk() {
        let dir = std::env::temp_dir().join(format!("larp-mods-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wide = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let forwarder = dir.join("xinput1_3.dll");
        let plain = dir.join("xinput1_4.dll");
        std::fs::write(&forwarder, [wide("PluginHost.dll"), wide("PluginHostLoader.log")].concat()).unwrap();
        std::fs::write(&plain, wide("XInputGetState")).unwrap();
        let plan = plan_mods_with(
            [vec![forwarder.clone(), plain.clone()]],
            Some("PluginHost.dll"),
            |p| is_plugin_host_forwarder(p, Some("PluginHost.dll")),
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(plan.skipped, vec![forwarder]);
        assert_eq!(plan.early, vec![plain]);
    }

    #[test]
    fn failed_plugin_host_falls_back_to_larp_for_its_plugins() {
        let plan = plan_mods_with(
            [folder("mods", &["SampleMenu.asi", "PluginHost.dll", "SampleMod.ASI"])],
            Some("pluginhost.dll"),
            |_| false,
        );
        assert!(plan.early.is_empty());
        let mut called = Vec::new();
        plan.late.load_with(|path| {
            called.push(path.to_owned());
            !path.ends_with("PluginHost.dll")
        });
        assert_eq!(called, folder("mods", &["PluginHost.dll", "SampleMenu.asi", "SampleMod.ASI"]));
    }

    #[test]
    fn earliest_folder_wins_and_its_plugin_host_only_owns_that_folders_plugins() {
        let plan = plan_mods_with(
            [
                folder("root", &["PluginHost.dll", "SampleMod.asi", "script_loader.dll"]),
                folder("bin", &["pluginhost.DLL", "SAMPLEMOD.ASI", "script_loader.dll", "Standalone.asi"]),
            ],
            Some("pluginhost.dll"),
            |_| false,
        );
        assert!(plan.early.is_empty());
        let mut called = Vec::new();
        plan.late.load_with(|path| {
            called.push(path.to_owned());
            true
        });
        let mut expected = folder("root", &["PluginHost.dll", "script_loader.dll"]);
        expected.extend(folder("bin", &["Standalone.asi"]));
        assert_eq!(called, expected);
    }
}

