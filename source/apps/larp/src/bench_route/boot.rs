//! Unattended runs must fail before the settings subsystem claims any files.
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};

pub(super) fn requested() -> bool {
    std::env::var_os("LARP_BENCH_AUTOSTART").as_deref() == Some(std::ffi::OsStr::new("1"))
        && super::env_route_path().is_some()
}

// Resolve junctions in the existing prefix even when the run folder is new.
fn resolved(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let mut prefix = path.as_path();
    while !prefix.try_exists()? {
        prefix = prefix
            .parent()
            .context("No se puede resolver la carpeta del banco")?;
    }
    let canonical = prefix.canonicalize()?.join(path.strip_prefix(prefix)?);
    Ok(PathBuf::from(
        canonical
            .to_str()
            .context("Ruta de datos no válida")?
            .to_lowercase(),
    ))
}

fn separate(path: &Path, normal: &Path) -> Result<()> {
    let path = resolved(path)?;
    let normal = resolved(normal)?;
    ensure!(
        !path.starts_with(&normal) && !normal.starts_with(&path),
        "El banco requiere una carpeta de datos independiente"
    );
    Ok(())
}

pub(crate) fn prepare(config: Option<PathBuf>) -> Result<Option<PathBuf>> {
    if !requested() {
        return Ok(config);
    }
    let data = std::env::var_os("LARP_DATA_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .context("El arranque del banco requiere LARP_DATA_DIR")?;
    let exe = std::env::current_exe()?;
    let root = exe
        .parent()
        .context("No se encontró la carpeta del motor")?;
    let default = larp_core::Config::default_data_dir()?;
    for normal in [root.join("data"), default] {
        separate(&data, &normal)?;
        if let Some(dir) = std::env::var_os("LARP_BENCH_RESULT").filter(|v| !v.is_empty()) {
            separate(Path::new(&dir), &normal)?;
        }
    }
    let copy = private_config(&data, config.as_deref())?;
    // SAFETY: before menu_choices, proxy DLLs and title workers.
    unsafe {
        std::env::set_var("LARP_DATA_DIR", copy.parent().unwrap());
        std::env::set_var("LARP_CONFIG", &copy);
    }
    Ok(Some(copy))
}

fn private_config(data: &Path, config: Option<&Path>) -> Result<PathBuf> {
    let private = data.join(format!("bench-{}", std::process::id()));
    std::fs::create_dir_all(data)?;
    std::fs::create_dir(&private)?;
    let copy = private.join("lmb.toml");
    let bytes = config.map(std::fs::read).transpose()?.unwrap_or_default();
    larp_hle::settings::lmb_config::write_atomic_bytes(&copy, &bytes)?;
    Ok(copy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_settings_do_not_write_back_or_reuse_saves() {
        let root = std::env::temp_dir().join(format!("hntr-isolation-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let user = root.join("lmb.toml");
        std::fs::write(&user, b"[graphics]").unwrap();
        let copy = private_config(&root, Some(&user)).unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), b"[graphics]");
        std::fs::write(copy, b"changed").unwrap();
        assert_eq!(std::fs::read(&user).unwrap(), b"[graphics]");
        assert!(private_config(&root, Some(&user)).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn normal_folders_and_aliases_are_refused() {
        let root = std::env::temp_dir();
        let normal = root.join("hntr-test-data");
        assert!(separate(&normal, &normal).is_err());
        assert!(separate(&root.join("HNTR-TEST-DATA/saves"), &normal).is_err());
        assert!(separate(&root.join("other/../hntr-test-data"), &normal).is_err());
        assert!(separate(&root.join("hntr-test-bench"), &normal).is_ok());
    }
}
