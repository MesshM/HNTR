//! Facts about the machine and child processes shared by the launcher.
use super::*;

#[cfg(any(test, debug_assertions))]
thread_local! {
    static WINE_OVERRIDE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(any(test, debug_assertions))]
pub struct WineTestGuard(Option<bool>);

#[cfg(any(test, debug_assertions))]
impl Drop for WineTestGuard {
    fn drop(&mut self) {
        WINE_OVERRIDE.with(|c| c.set(self.0));
    }
}

#[cfg(any(test, debug_assertions))]
pub fn override_wine_for_test(val: bool) -> WineTestGuard {
    let prev = WINE_OVERRIDE.with(|c| c.replace(Some(val)));
    WineTestGuard(prev)
}

/// Detect Wine/Proton via `ntdll!wine_get_version` (matches engine `host.rs::on_wine`).
pub fn is_running_under_wine() -> bool {
    #[cfg(any(test, debug_assertions))]
    if let Some(val) = WINE_OVERRIDE.with(|c| c.get()) {
        return val;
    }
    #[cfg(windows)]
    {
        static WINE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *WINE.get_or_init(|| {
            use windows::{
                Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress},
                core::s,
            };
            unsafe {
                match GetModuleHandleA(s!("ntdll.dll")) {
                    Ok(ntdll) if !ntdll.is_invalid() => {
                        GetProcAddress(ntdll, s!("wine_get_version")).is_some()
                    }
                    _ => false,
                }
            }
        })
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Wait for a child at most `limit`, then stop it.
pub(crate) fn bounded(
    child: &mut std::process::Child,
    limit: std::time::Duration,
) -> Result<std::process::ExitStatus> {
    use wait_timeout::ChildExt;
    if let Some(status) = child.wait_timeout(limit)? {
        return Ok(status);
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into())
}
