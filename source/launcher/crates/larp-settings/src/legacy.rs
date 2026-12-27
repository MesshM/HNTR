use crate::*;
pub const V07: &str = "v0.7";
pub const V08: &str = "v0.8";
pub const V09: &str = "v0.9";

pub const REQUIREMENT: &str =
    "This launcher requires a v0.9.x (or compatible v0.8.x or v0.7.x) runtime install.";

/// Parse an engine version tag (`"v0.7.0"`, `"0.7.1-rc1"`, `"v0.7"`, `"v0.6.3"`, etc.) into semver.
pub fn parse_engine_version(tag: &str) -> Option<semver::Version> {
    let trimmed = tag.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    if let Ok(v) = semver::Version::parse(stripped) {
        return Some(v);
    }
    // Support short major.minor tags like "v0.6", "v0.7", "v0.6-rc1", "v0.7-dev"
    let (core, rest) = match stripped.find(['-', '+']) {
        Some(idx) => (&stripped[..idx], &stripped[idx..]),
        None => (stripped, ""),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    semver::Version::parse(&format!("{major}.{minor}.0{rest}")).ok()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineCompat {
    V09(semver::Version),
    V08(semver::Version),
    V07(semver::Version),
    Unsupported(String),
}

impl EngineCompat {
    pub fn native_series(&self) -> Option<(u64, u64)> {
        match self {
            EngineCompat::V09(v) | EngineCompat::V08(v) | EngineCompat::V07(v) => {
                Some((v.major, v.minor))
            }
            EngineCompat::Unsupported(_) => None,
        }
    }

    pub fn is_native(&self) -> bool {
        self.native_series().is_some()
    }
}

pub fn check_engine_version(tag: &str) -> EngineCompat {
    match parse_engine_version(tag) {
        Some(v) if v.major == 0 && v.minor == 9 => EngineCompat::V09(v),
        Some(v) if v.major == 0 && v.minor == 8 => EngineCompat::V08(v),
        Some(v) if v.major == 0 && v.minor == 7 => EngineCompat::V07(v),
        _ => EngineCompat::Unsupported(tag.trim().to_string()),
    }
}

pub fn canonical(tag: &str) -> &str {
    match check_engine_version(tag) {
        EngineCompat::V09(_) => V09,
        EngineCompat::V08(_) => V08,
        EngineCompat::V07(_) => V07,
        EngineCompat::Unsupported(_) => tag,
    }
}

/// Identifies a known CPU variant leaf binary.
pub fn identify(version: &str, leaf: &str) -> Option<&'static str> {
    match check_engine_version(version) {
        EngineCompat::V09(_) | EngineCompat::V08(_) | EngineCompat::V07(_) => match leaf {
            "larp.exe" => Some("x86-64-v3"),
            "larp-znver5.exe" => Some("znver5"),
            "larp-alderlake.exe" => Some("alderlake"),
            _ => None,
        },
        EngineCompat::Unsupported(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_engine_compat_accepts_v07_and_rejects_v06() {
        assert!(matches!(
            check_engine_version("v0.7.0"),
            EngineCompat::V07(_)
        ));
        assert!(matches!(
            check_engine_version("v0.7.4-hotfix.1"),
            EngineCompat::V07(_)
        ));
        assert!(matches!(
            check_engine_version("0.7.99"),
            EngineCompat::V07(_)
        ));
        assert!(matches!(
            check_engine_version("v0.6.3"),
            EngineCompat::Unsupported(_)
        ));
        assert!(matches!(
            check_engine_version("v0.5.3"),
            EngineCompat::Unsupported(_)
        ));
        assert!(matches!(
            check_engine_version("v0.10.0"),
            EngineCompat::Unsupported(_)
        ));
        assert_eq!(
            identify("v0.7.0", "larp-alderlake.exe"),
            Some("alderlake")
        );
        assert_eq!(
            identify("v0.7.0", "larp-znver5.exe"),
            Some("znver5")
        );
        assert_eq!(identify("v0.7.0", "larp.exe"), Some("x86-64-v3"));
    }

    #[test]
    fn v09_and_v08_runtimes_are_native_while_v07_stays_supported() {
        for tag in ["v0.9.0", "0.9.0", "0.9.0-moonshot", "v0.9.1-rc1", "v0.9"] {
            let compat = check_engine_version(tag);
            assert!(matches!(compat, EngineCompat::V09(_)), "{tag}");
            assert_eq!(compat.native_series(), Some((0, 9)), "{tag}");
            assert_eq!(canonical(tag), V09, "{tag}");
            assert_eq!(
                identify(tag, "larp-znver5.exe"),
                Some("znver5"),
                "{tag}"
            );
        }
        for tag in [
            "v0.8.0",
            "0.8.1",
            "v0.8.3",
            "v0.8.1-hotfix.1",
            "v0.8.0-rc1",
            "v0.8",
        ] {
            let compat = check_engine_version(tag);
            assert!(matches!(compat, EngineCompat::V08(_)), "{tag}");
            assert!(compat.is_native(), "{tag}");
            assert_eq!(compat.native_series(), Some((0, 8)), "{tag}");
            assert_eq!(canonical(tag), V08, "{tag}");
            assert_eq!(
                identify(tag, "larp.exe"),
                Some("x86-64-v3"),
                "{tag}"
            );
            assert_eq!(
                identify(tag, "larp-znver5.exe"),
                Some("znver5"),
                "{tag}"
            );
            assert_eq!(
                identify(tag, "larp-alderlake.exe"),
                Some("alderlake"),
                "{tag}"
            );
            assert_eq!(identify(tag, "title.exe"), None, "{tag}");
        }
        for tag in ["v0.7.0", "v0.7.1", "0.7.2-rc1"] {
            let compat = check_engine_version(tag);
            assert!(matches!(compat, EngineCompat::V07(_)), "{tag}");
            assert_eq!(compat.native_series(), Some((0, 7)), "{tag}");
            assert_eq!(canonical(tag), V07, "{tag}");
            assert_eq!(
                identify(tag, "larp.exe"),
                Some("x86-64-v3"),
                "{tag}"
            );
        }
        for tag in ["v0.5.0", "v0.6.3", "v0.10.0", "1.0.0", "v1.9.0", "v0.90.0", "garbage"] {
            let compat = check_engine_version(tag);
            assert!(matches!(compat, EngineCompat::Unsupported(_)), "{tag}");
            assert!(!compat.is_native(), "{tag}");
            assert_eq!(canonical(tag), tag, "{tag}");
            assert_eq!(identify(tag, "larp.exe"), None, "{tag}");
        }
        assert!(REQUIREMENT.contains("v0.9.x"));
        assert!(!REQUIREMENT.contains("requires a v0.7.x (or compatible v0.6.x)"));
    }
}
