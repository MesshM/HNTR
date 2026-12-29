use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use crate::registry::{SettingId, setting};
use crate::toml::{LmbDoc, LmbValue, migrate_in_place, parse_tolerant_bool};

macro_rules! tokens {
    ($name:ident, $default:ident, $($variant:ident => $text:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum $name { $($variant),+ }
        impl Default for $name {
            fn default() -> Self { Self::$default }
        }
        impl $name {
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }
            pub fn from_token(token: &str) -> Option<Self> {
                match token { $($text => Some(Self::$variant)),+, _ => None }
            }
        }
    };
}

tokens!(Upscaler, Fsr, Off => "off", Fsr => "fsr", DittoSr => "dittosr", Xess => "xess");
tokens!(FgMultiplier, Off, Off => "off", X2 => "2x", X3 => "3x", X4 => "4x", X5 => "5x", X6 => "6x");
tokens!(LatencyMode, Off, Off => "off", FrameWarp => "frame_warp");

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FgBackend {
    #[default]
    Auto,
    Off,
    Fsr,
    Xess,
    Mvfg,
}

impl FgBackend {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Off => "off",
            Self::Fsr => "fsr",
            Self::Xess => "xess",
            Self::Mvfg => "mvfg",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Off => "Off",
            Self::Fsr => "FSR",
            Self::Xess => "XeSS",
            Self::Mvfg => "MVFG",
        }
    }

    /// Parses a canonical token.
    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "auto" => Some(Self::Auto),
            "off" => Some(Self::Off),
            "fsr" => Some(Self::Fsr),
            "xess" => Some(Self::Xess),
            "mvfg" => Some(Self::Mvfg),
            _ => None,
        }
    }

    /// Case-insensitive parser. The names of the retired NVIDIA backends mean `Auto`.
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "dlss" | "dlss_streamline" | "dlss_ngx" | "streamline" | "sl" | "on" | "skodar" | "ngx" | "native" => {
                Some(Self::Auto)
            }
            other => Self::from_token(other),
        }
    }
}

impl FgMultiplier {
    pub const fn factor(self) -> u8 {
        match self {
            Self::Off => 1,
            Self::X2 => 2,
            Self::X3 => 3,
            Self::X4 => 4,
            Self::X5 => 5,
            Self::X6 => 6,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PipelineIntent {
    pub upscaler: Upscaler,
    pub fg_backend: FgBackend,
    pub fg_multiplier: FgMultiplier,
    pub latency_mode: LatencyMode,
    pub frame_warp_with_fg: bool,
    pub hdr: bool,
    pub vsync: bool,
    /// A zero cap means automatic/unlimited.
    pub frame_rate: u32,
    /// Environment variable names or canonical keys whose values have already
    /// been substituted by the caller. A name alone conveys no override value.
    pub overridden_keys: BTreeSet<String>,
}

impl Default for PipelineIntent {
    fn default() -> Self {
        Self::from_lmb(&LmbDoc::new())
    }
}

impl PipelineIntent {
    /// Read settings and inherited defaults from either current or legacy TOML.
    /// Callers with environment overrides should use [`resolve_pipeline_intent`].
    pub fn from_lmb(doc: &LmbDoc) -> Self {
        use SettingId::*;
        let mut doc = doc.clone();
        migrate_in_place(&mut doc);
        let value = |id| {
            let def = setting(id);
            doc.get(def.section, def.key)
                .and_then(LmbValue::scalar_text)
                .unwrap_or_else(|| def.default.to_owned())
        };
        let flag = |id| parse_tolerant_bool(&value(id)).unwrap_or(false);
        Self {
            upscaler: crate::pipeline::Upscaler::from_token(&value(Upscaler)).unwrap_or_default(),
            fg_backend: crate::pipeline::FgBackend::from_token(&value(FgBackend)).unwrap_or_default(),
            fg_multiplier: crate::pipeline::FgMultiplier::from_token(&value(FgMultiplier)).unwrap_or_default(),
            latency_mode: crate::pipeline::LatencyMode::from_token(&value(LatencyMode)).unwrap_or_default(),
            frame_warp_with_fg: flag(FrameWarpWithFg),
            hdr: flag(Hdr),
            vsync: flag(Vsync),
            frame_rate: value(FrameRate).parse().unwrap_or_default(),
            overridden_keys: BTreeSet::new(),
        }
    }
}

fn env_multiplier_token(value: &str) -> String {
    match value {
        "off" | "false" | "no" | "0" | "1" | "1x" => "off".to_owned(),
        "on" | "true" | "yes" | "2" | "2x" => "2x".to_owned(),
        "3" | "3x" => "3x".to_owned(),
        "4" | "4x" => "4x".to_owned(),
        "5" | "5x" => "5x".to_owned(),
        "6" | "6x" => "6x".to_owned(),
        _ => value.to_owned(),
    }
}

fn env_switched_off(value: &str) -> bool {
    matches!(value, "auto" | "off" | "0" | "false" | "no")
}

fn env_names_another_generator(value: &str) -> bool {
    use crate::pipeline::FgBackend;
    value != "auto"
        && (env_switched_off(value) || FgBackend::parse(value).is_some_and(|backend| backend != FgBackend::Xess))
}

fn env_warp_enabled(value: &str) -> bool {
    matches!(value, "1" | "2" | "on" | "true" | "yes" | "native" | "ngx")
}

/// Single canonical pipeline intent builder shared by engine and launcher.
///
/// Applies environment / `[overrides]` variables on top of `doc` using one deterministic
/// set of parsing rules (covering `LARP_UPSCALER=0/false`, `LARP_FG_BACKEND=sl/native/skodar`,
/// `LARP_FRAME_GENERATOR`, `LARP_FRAME_GENERATION=1`, `LARP_FRAME_WARP=yes/2`, etc.).
pub fn resolve_pipeline_intent(
    doc: &LmbDoc,
    env_lookup: impl Fn(&str) -> Option<String>,
) -> PipelineIntent {
    use SettingId::*;
    let env = |name: &str| {
        env_lookup(name)
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty())
    };
    let mut effective = doc.clone();
    migrate_in_place(&mut effective);
    let set = |doc: &mut LmbDoc, id, value: LmbValue| {
        let def = setting(id);
        doc.set(def.section, def.key, value);
    };
    let mut overridden = BTreeSet::new();

    for (id, name) in [
        (Upscaler, "LARP_UPSCALER"),
        (Hdr, "LARP_HDR"),
        (Vsync, "LARP_VSYNC"),
        (FrameWarpWithFg, "LARP_FRAME_WARP_WITH_FG"),
        (FrameRate, "LARP_FRAME_RATE"),
    ] {
        let Some(value) = env(name) else { continue };
        overridden.insert(name.to_owned());
        let token = match (id, parse_tolerant_bool(&value)) {
            (Upscaler, Some(false)) => "off",
            _ => value.as_str(),
        };
        set(&mut effective, id, token.into());
    }

    let generator = env("LARP_FRAME_GENERATOR");
    let backend = env("LARP_FG_BACKEND");
    let another_generator = generator
        .as_deref()
        .or(backend.as_deref())
        .is_some_and(env_names_another_generator);
    let xess = env("LARP_XESS_FG").filter(|value| !another_generator && !env_switched_off(value));
    if let Some(value) = backend {
        let token = match value.as_str() {
            "off" | "0" | "false" | "no" | "native" | "auto"
                if generator.as_deref() == Some("mvfg") =>
            {
                overridden.insert("LARP_FRAME_GENERATOR".to_owned());
                "mvfg"
            }
            "0" | "false" | "no" => "off",
            value => crate::pipeline::FgBackend::parse(value).map_or(value, |b| b.as_str()),
        };
        set(&mut effective, FgBackend, token.into());
        overridden.insert("LARP_FG_BACKEND".to_owned());
    } else if xess.is_some() {
        set(&mut effective, FgBackend, "xess".into());
        overridden.insert("LARP_XESS_FG".to_owned());
    } else if let Some(value) = generator {
        let token = match value.as_str() {
            "dlss" | "skodar" => "auto",
            value => value,
        };
        set(&mut effective, FgBackend, token.into());
        overridden.insert("LARP_FRAME_GENERATOR".to_owned());
    }
    if let Some(value) = env("LARP_FRAME_GENERATION").or(xess) {
        set(
            &mut effective,
            FgMultiplier,
            env_multiplier_token(&value).as_str().into(),
        );
        overridden.insert("LARP_FRAME_GENERATION".to_owned());
    }

    let warp = env("LARP_FRAME_WARP");
    if warp.as_deref().is_some_and(env_warp_enabled) {
        set(&mut effective, LatencyMode, "frame_warp".into());
        overridden.insert("LARP_FRAME_WARP".to_owned());
    } else if warp.is_some() {
        if effective
            .get("graphics", "latency_mode")
            .and_then(LmbValue::as_str)
            == Some("frame_warp")
        {
            set(
                &mut effective,
                LatencyMode,
                setting(LatencyMode).default.into(),
            );
        }
        overridden.insert("LARP_FRAME_WARP".to_owned());
    }

    let mut intent = PipelineIntent::from_lmb(&effective);
    intent.overridden_keys = overridden;
    intent
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SystemCaps {
    pub vram_mib: u32,
    pub has_xess_fg_dll: bool,
    pub hdr_capable: bool,
    pub vrr_capable: bool,
    /// Set when the display refresh is known. A 60 fps cap can also limit frame generation.
    pub refresh_hz: Option<u32>,
}

/// Whether the XeSS frame generation libraries are in the runtime `bin/` directory or `LARP_XESS_PATH`.
pub fn has_xess_fg(bin_dir: &Path, xess_override_dir: Option<&Path>) -> bool {
    resolve_xess_dir(bin_dir, xess_override_dir, &XESS_FG_DLLS).is_some()
}

/// The two libraries required by XeSS frame generation.
pub const XESS_FG_DLLS: [&str; 2] = ["libxess_fg.dll", "libxell.dll"];

/// Finds a XeSS directory containing all the required libraries. An explicit
/// override takes precedence, even if its libraries are missing.
pub fn resolve_xess_dir(exe_dir: &Path, override_dir: Option<&Path>, required: &[&str]) -> Option<std::path::PathBuf> {
    let complete = |dir: &Path| required.iter().all(|dll| dir.join(dll).is_file());
    let override_dir = override_dir.map(|dir| dir.to_str().map_or(dir, |text| Path::new(text.trim())));
    if let Some(dir) = override_dir.filter(|dir| !dir.as_os_str().is_empty()) {
        return complete(dir).then(|| dir.to_path_buf());
    }
    let hosted = exe_dir.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.eq_ignore_ascii_case("bin"));
    let hosted_root = exe_dir.parent().filter(|_| hosted);
    [
        Some(exe_dir.join("xess")),
        Some(exe_dir.join("bin").join("xess")),
        Some(exe_dir.to_path_buf()),
        hosted_root.map(|root| root.join("xess")),
    ]
    .into_iter()
    .flatten()
    .find(|dir| complete(dir))
}

/// Raw display and library facts shared by engine and launcher.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RawHardwareProbe {
    pub vram_mib: u32,
    pub has_xess_fg_dll: bool,
    pub hdr_capable: Option<bool>,
    pub vrr_capable: Option<bool>,
    pub refresh_hz: Option<u32>,
}

/// [`RawHardwareProbe`] with unknown display capabilities taken as present.
pub fn normalize_caps(probe: &RawHardwareProbe) -> SystemCaps {
    SystemCaps {
        vram_mib: probe.vram_mib,
        has_xess_fg_dll: probe.has_xess_fg_dll,
        hdr_capable: probe.hdr_capable.unwrap_or(true),
        vrr_capable: probe.vrr_capable.unwrap_or(true),
        refresh_hz: probe.refresh_hz,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FixPatch {
    SetUpscaler(Upscaler),
    SetFgBackend(FgBackend),
    SetFgMultiplier(FgMultiplier),
    SetLatencyMode(LatencyMode),
    SetHdr(bool),
}

pub fn apply_fix(intent: &mut PipelineIntent, fix: &FixPatch) {
    match *fix {
        FixPatch::SetUpscaler(value) => intent.upscaler = value,
        FixPatch::SetFgBackend(value) => intent.fg_backend = value,
        FixPatch::SetFgMultiplier(value) => intent.fg_multiplier = value,
        FixPatch::SetLatencyMode(value) => intent.latency_mode = value,
        FixPatch::SetHdr(value) => intent.hdr = value,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FeatureStatus {
    Active,
    Off,
    Adjusted {
        reason: String,
    },
    Blocked {
        reason: String,
        fix: Option<FixPatch>,
    },
    OverriddenByEnv {
        env_var: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeatureTruth {
    pub requested: String,
    pub effective: String,
    pub status: FeatureStatus,
}

impl FeatureTruth {
    fn resolved(requested: &str, effective: &str, reason: Option<&str>) -> Self {
        let status = match reason {
            Some(reason) => FeatureStatus::Adjusted {
                reason: reason.into(),
            },
            None if effective == "off" => FeatureStatus::Off,
            None => FeatureStatus::Active,
        };
        Self {
            requested: requested.into(),
            effective: effective.into(),
            status,
        }
    }

    fn blocked(requested: &str, reason: &str, fix: Option<FixPatch>) -> Self {
        Self {
            requested: requested.into(),
            effective: "off".into(),
            status: FeatureStatus::Blocked {
                reason: reason.into(),
                fix,
            },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EffectivePipeline {
    pub upscaler: FeatureTruth,
    pub frame_gen: FeatureTruth,
    pub frame_warp: FeatureTruth,
    pub hdr: FeatureTruth,
    pub fg_backend: FgBackend,
    pub fg_multiplier: FgMultiplier,
}

impl EffectivePipeline {
    pub fn format_boot_receipt(&self) -> String {
        let mut receipt = String::from("Settings pipeline\n");
        for (name, truth) in [
            ("Upscaler", &self.upscaler),
            ("Frame generation", &self.frame_gen),
            ("Frame Warp", &self.frame_warp),
            ("HDR", &self.hdr),
        ] {
            let _ = write!(
                receipt,
                "{name}: {} -> {}",
                truth.requested, truth.effective
            );
            match &truth.status {
                FeatureStatus::Blocked { reason, .. } => {
                    let _ = write!(receipt, " (blocked: {reason})");
                }
                FeatureStatus::Adjusted { reason } => {
                    let _ = write!(receipt, " ({reason})");
                }
                FeatureStatus::OverriddenByEnv { env_var } => {
                    let _ = write!(receipt, " (environment: {env_var})");
                }
                FeatureStatus::Active | FeatureStatus::Off => {}
            }
            receipt.push('\n');
        }
        receipt
    }
}

const UPSCALER: &[(&str, &str)] = &[("upscaler", "LARP_UPSCALER")];
const FG_BACKEND: &[(&str, &str)] = &[
    ("fg_backend", "LARP_FG_BACKEND"),
    ("frame_generator", "LARP_FRAME_GENERATOR"),
    ("xess_fg", "LARP_XESS_FG"),
];
const FG_MULT: &[(&str, &str)] = &[
    ("fg_multiplier", "LARP_FRAME_GENERATION"),
    ("frame_generation", "LARP_FRAME_GENERATION"),
];
const LATENCY: &[(&str, &str)] = &[
    ("latency_mode", "LARP_FRAME_WARP"),
    ("frame_warp", "LARP_FRAME_WARP"),
];
const WARP_WITH_FG: &[(&str, &str)] = &[("frame_warp_with_fg", "LARP_FRAME_WARP_WITH_FG")];
const HDR: &[(&str, &str)] = &[("hdr", "LARP_HDR")];

impl PipelineIntent {
    fn overridden(&self, names: &[(&str, &'static str)]) -> Option<&'static str> {
        names.iter().find_map(|(key, env)| {
            (self.overridden_keys.contains(*key) || self.overridden_keys.contains(*env))
                .then_some(*env)
        })
    }

    fn fix(&self, keys: &[(&str, &'static str)], patch: FixPatch) -> Option<FixPatch> {
        self.overridden(keys).is_none().then_some(patch)
    }

    fn mark_override(&self, truth: &mut FeatureTruth, keys: &[(&str, &'static str)]) {
        if matches!(truth.status, FeatureStatus::Active | FeatureStatus::Off)
            && let Some(var) = self.overridden(keys)
        {
            truth.status = FeatureStatus::OverriddenByEnv {
                env_var: var.to_owned(),
            };
        }
    }
}

fn token(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

fn fg_requirements(backend: FgBackend, caps: &SystemCaps) -> Option<&'static str> {
    (backend == FgBackend::Xess && !caps.has_xess_fg_dll)
        .then_some("Install libxess_fg.dll and libxell.dll in bin/xess or turn off frame generation")
}

fn auto_backend(intent: &PipelineIntent, caps: &SystemCaps) -> FgBackend {
    if intent.upscaler == Upscaler::Xess && caps.has_xess_fg_dll { FgBackend::Xess } else { FgBackend::Fsr }
}

/// The most any backend is asked for in this version. The menus, the startup and the generators
/// (`larp_gpu::framegen`, `larp_gpu::xefg`) all take their limit from here.
pub const FG_MOST: FgMultiplier = FgMultiplier::X2;

/// Whether MVFG generates in this version. It leaves a second outline behind what moves, and its error in
/// reflections, shadows and interface is far above FSR's (`larp_gpu::fg_bench`), so the menus do not list it and
/// a saved `mvfg` runs FSR.
pub const MVFG_OFFERED: bool = false;

/// The most a backend is asked for, and why: [`FG_MOST`], less where the backend makes less.
pub const fn fg_most(backend: FgBackend) -> (FgMultiplier, &'static str) {
    match (backend, FG_MOST) {
        (FgBackend::Fsr, _) => (FgMultiplier::X2, "This backend supports up to 2x"),
        (_, FgMultiplier::X2) => (FG_MOST, "This version supports up to 2x"),
        _ => (FG_MOST, "This version supports up to 3x"),
    }
}

struct FrameGeneration {
    backend: FgBackend,
    multiplier: FgMultiplier,
    truth: FeatureTruth,
}

fn frame_generation(intent: &PipelineIntent, caps: &SystemCaps) -> FrameGeneration {
    let requested = intent.fg_multiplier;
    let backend = match intent.fg_backend {
        FgBackend::Auto => auto_backend(intent, caps),
        FgBackend::Mvfg if !MVFG_OFFERED => FgBackend::Fsr,
        named => named,
    };
    let replaced = (backend == FgBackend::Fsr && intent.fg_backend == FgBackend::Mvfg)
        .then_some("MVFG leaves ghosting and is not offered in this version: FSR is used");
    let make_off = |truth| FrameGeneration { backend: FgBackend::Off, multiplier: FgMultiplier::Off, truth };
    if requested == FgMultiplier::Off {
        return make_off(FeatureTruth::resolved("off", "off", None));
    }
    let requested_text = format!("{} {}", intent.fg_backend.as_str(), requested.as_str());
    let blocked = |reason| {
        let fix = intent.fix(FG_MULT, FixPatch::SetFgMultiplier(FgMultiplier::Off));
        make_off(FeatureTruth::blocked(&requested_text, reason, fix))
    };
    if intent.upscaler == Upscaler::Off {
        return blocked("Frame generation requires an active upscaler (use FSR or XeSS at Native AA for native resolution)");
    }
    if backend == FgBackend::Off {
        return blocked("Frame generation backend is off. Select a backend or turn off the multiplier");
    }
    if let Some(reason) = fg_requirements(backend, caps) {
        return blocked(reason);
    }
    let limit_for_pacing = intent.vsync
        && caps
            .refresh_hz
            .or_else(|| (intent.frame_rate != 0).then_some(intent.frame_rate))
            .is_some_and(|hz| hz <= 60);
    let (multiplier, reason) = match backend {
        _ if requested.factor() < 3 => (requested, None),
        _ if limit_for_pacing => (FgMultiplier::X2, Some("VSync at 60 Hz or below limits frame generation to 2x")),
        _ if requested.factor() > fg_most(backend).0.factor() => (fg_most(backend).0, Some(fg_most(backend).1)),
        // libxess reports the supported multiplier at runtime.
        FgBackend::Xess => (requested, Some("XeSS will check 3x support at runtime on this GPU")),
        _ => (requested, None),
    };
    let effective = format!("{} {}", backend.as_str(), multiplier.as_str());
    let reason = replaced.or(reason);
    FrameGeneration { backend, multiplier, truth: FeatureTruth::resolved(&requested_text, &effective, reason) }
}

/// Resolve settings against an already collected capability snapshot.
pub fn resolve_pipeline(intent: &PipelineIntent, caps: &SystemCaps) -> EffectivePipeline {
    let mut upscaler = FeatureTruth::resolved(intent.upscaler.as_str(), intent.upscaler.as_str(), None);
    let FrameGeneration { backend, multiplier, truth: mut frame_gen } = frame_generation(intent, caps);
    let wants_warp = intent.latency_mode == LatencyMode::FrameWarp;
    let mut frame_warp = if wants_warp && backend != FgBackend::Off && !intent.frame_warp_with_fg {
        FeatureTruth::blocked(
            "on",
            "Set the frame generation multiplier to Off or allow Frame Warp with FG",
            intent.fix(FG_MULT, FixPatch::SetFgMultiplier(FgMultiplier::Off)),
        )
    } else {
        FeatureTruth::resolved(token(wants_warp), token(wants_warp), None)
    };
    let mut hdr = if intent.hdr && !caps.hdr_capable {
        FeatureTruth::blocked(
            "on",
            "Select an HDR-capable display or turn off HDR",
            intent.fix(HDR, FixPatch::SetHdr(false)),
        )
    } else {
        FeatureTruth::resolved(token(intent.hdr), token(intent.hdr), None)
    };

    intent.mark_override(&mut upscaler, UPSCALER);
    intent.mark_override(&mut frame_gen, FG_BACKEND);
    intent.mark_override(&mut frame_gen, FG_MULT);
    intent.mark_override(&mut frame_warp, LATENCY);
    intent.mark_override(&mut frame_warp, WARP_WITH_FG);
    intent.mark_override(&mut hdr, HDR);

    EffectivePipeline {
        upscaler,
        frame_gen,
        frame_warp,
        hdr,
        fg_backend: backend,
        fg_multiplier: multiplier,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xess_probe_and_loader_agree_for_rooted_hosted_and_override_layouts() {
        let root = std::env::temp_dir().join(format!("larp-xess-probe-{}", std::process::id()));
        let bin = root.join("bin");
        let packaged = bin.join("xess");
        let custom = root.join("Custom XeSS");
        for dir in [&packaged, &custom] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("libxess.dll"), []).unwrap();
            std::fs::write(dir.join(XESS_FG_DLLS[0]), []).unwrap();
        }
        for (exe_dir, override_dir, dir) in [
            (root.as_path(), None, packaged.as_path()),
            (bin.as_path(), None, packaged.as_path()),
            (root.as_path(), Some(custom.as_path()), custom.as_path()),
        ] {
            let probe = || has_xess_fg(exe_dir, override_dir);
            assert!(!probe());
            assert_eq!(resolve_xess_dir(exe_dir, override_dir, &["libxess.dll"]).as_deref(), Some(dir));
            std::fs::write(dir.join(XESS_FG_DLLS[1]), []).unwrap();
            assert!(probe());
            assert_eq!(resolve_xess_dir(exe_dir, override_dir, &XESS_FG_DLLS).as_deref(), Some(dir));
            std::fs::remove_file(dir.join(XESS_FG_DLLS[1])).unwrap();
        }
        std::fs::write(packaged.join(XESS_FG_DLLS[1]), []).unwrap();
        assert!(!has_xess_fg(&root, Some(&custom)));
        assert_eq!(resolve_xess_dir(&root, Some(Path::new(" \t ")), &XESS_FG_DLLS).as_deref(), Some(packaged.as_path()));
        let padded = format!("  {}  ", custom.display());
        assert_eq!(resolve_xess_dir(&root, Some(Path::new(&padded)), &["libxess.dll"]).as_deref(), Some(custom.as_path()));

        let root_xess = root.join("xess");
        std::fs::rename(&packaged, &root_xess).unwrap();
        assert_eq!(resolve_xess_dir(&bin, None, &XESS_FG_DLLS).as_deref(), Some(root_xess.as_path()));
        let nested_install = root.join("standalone");
        std::fs::create_dir(&nested_install).unwrap();
        assert_eq!(resolve_xess_dir(&nested_install, None, &XESS_FG_DLLS), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn no_backend_is_asked_for_more_than_it_makes_and_the_reason_says_so() {
        let caps = SystemCaps { has_xess_fg_dll: true, ..SystemCaps::default() };
        for (upscaler, backend) in
            [(Upscaler::Fsr, FgBackend::Auto), (Upscaler::Fsr, FgBackend::Fsr), (Upscaler::Fsr, FgBackend::Mvfg), (Upscaler::Xess, FgBackend::Xess)]
        {
            for asked in ["2x", "3x", "4x", "5x", "6x"].map(|m| FgMultiplier::from_token(m).unwrap()) {
                let mut intent = PipelineIntent::from_lmb(&LmbDoc::new());
                (intent.upscaler, intent.fg_backend, intent.fg_multiplier) = (upscaler, backend, asked);
                let resolved = resolve_pipeline(&intent, &caps);
                let (most, why) = fg_most(resolved.fg_backend);
                assert!(MVFG_OFFERED || resolved.fg_backend != FgBackend::Mvfg);
                assert_eq!(resolved.fg_multiplier.factor(), asked.factor().min(most.factor()), "{backend:?} {asked:?}");
                if backend == FgBackend::Mvfg && !MVFG_OFFERED {
                    assert_eq!(resolved.fg_backend, FgBackend::Fsr);
                    assert!(
                        matches!(&resolved.frame_gen.status, FeatureStatus::Adjusted { reason, .. } if reason.contains("ghosting")),
                        "{:?}",
                        resolved.frame_gen
                    );
                } else if asked.factor() > most.factor() {
                    assert!(
                        matches!(&resolved.frame_gen.status, FeatureStatus::Adjusted { reason, .. } if reason == why),
                        "{backend:?} {asked:?}: {:?}",
                        resolved.frame_gen
                    );
                }
            }
        }
    }

    #[test]
    fn the_defaults_are_fsr_with_every_generator_named_by_nvidia_read_as_auto() {
        let intent = PipelineIntent::default();
        assert_eq!((intent.upscaler, intent.latency_mode), (Upscaler::Fsr, LatencyMode::Off));
        for name in ["dlss", "skodar", "streamline", "ngx"] {
            assert_eq!(FgBackend::parse(name), Some(FgBackend::Auto), "{name}");
        }
        let old = LmbDoc::parse(
            "[graphics]\nupscaler = 'dlss'\nlatency_mode = 'reflex_boost'\nfg_backend = 'dlss_streamline'\nfg_multiplier = '4x'\n",
        );
        let intent = PipelineIntent::from_lmb(&old);
        assert_eq!((intent.upscaler, intent.latency_mode), (Upscaler::Fsr, LatencyMode::Off));
        let resolved = resolve_pipeline(&intent, &SystemCaps::default());
        assert_eq!((resolved.fg_backend, resolved.fg_multiplier), (FgBackend::Fsr, FgMultiplier::X2));
    }

    #[test]
    fn unknown_display_caps_fail_open() {
        let caps = normalize_caps(&RawHardwareProbe::default());
        assert!(caps.hdr_capable && caps.vrr_capable);
        let told = RawHardwareProbe { hdr_capable: Some(false), vrr_capable: Some(false), ..Default::default() };
        let caps = normalize_caps(&told);
        assert!(!caps.hdr_capable && !caps.vrr_capable);
    }
}
