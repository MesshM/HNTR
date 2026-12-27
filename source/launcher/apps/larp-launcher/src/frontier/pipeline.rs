use super::*;
use larp_settings_core::{
    pipeline::{
        self, EffectivePipeline, FeatureStatus, FeatureTruth, FgMultiplier, FixPatch, LatencyMode,
        PipelineIntent, RawHardwareProbe, SystemCaps, Upscaler,
    },
    registry::{Backend, SettingDef, SettingId, setting},
    toml::LmbDoc,
};

pub fn override_names(def: &SettingDef) -> impl Iterator<Item = &str> {
    use SettingId::*;
    let aliases: &[&str] = match def.id {
        FgBackend => &["LARP_FRAME_GENERATOR", "LARP_XESS_FG"],
        FgMultiplier => &["LARP_XESS_FG"],
        LatencyMode => &["LARP_FRAME_WARP"],
        FrameRate => &["LARP_FRAME_RATE"],
        SyncInterval => &["LARP_SYNC_INTERVAL"],
        SoftShadows => &["LARP_SOFT_SHADOWS_LOW"],
        Monitor => &["LARP_MONITOR"],
        Movies => &["LARP_SKIP_BINK", "LARP_SKIP_INTRO"],
        LowMemory => &["LARP_LOW_MEMORY"],
        PrewarmTier => &["LARP_PREWARM_TIER"],
        CompileSpeed => &["LARP_PIPELINE_WORKERS"],
        VramLimit => &["LARP_VRAM_LIMIT"],
        ShaderReplace => &["LARP_SHADER_REPLACE"],
        UiHalf => &["LARP_UI_HALF"],
        _ => &[],
    };
    let backend = match def.backend {
        Backend::Engine(name) if name.starts_with("LARP_") => Some(name),
        _ => None,
    };
    backend.into_iter().chain(aliases.iter().copied())
}

pub fn override_for<'a>(def: &SettingDef, overrides: &'a Map<String>) -> Option<&'a str> {
    override_names(def).find_map(|name| {
        overrides
            .keys()
            .find(|key| key.trim().eq_ignore_ascii_case(name))
            .map(String::as_str)
    })
}

fn environment(overrides: &Map<String>, name: &str) -> Option<String> {
    overrides
        .iter()
        .find(|(key, _)| key.trim().eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
}

/// Overlay explicit environment settings on a temporary document using the canonical core resolver.
pub fn pipeline_intent(doc: &LmbDoc, overrides: &Map<String>) -> PipelineIntent {
    pipeline::resolve_pipeline_intent(doc, |name| {
        overrides
            .iter()
            .find(|(key, _)| key.trim().eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    })
}

pub fn system_caps(root: &Path, hw: &discover::Hardware, cfg: &LmbConfig) -> SystemCaps {
    let monitor = environment(&cfg.overrides, "LARP_MONITOR");
    let monitor = monitor.as_deref().unwrap_or(&cfg.display.monitor);
    let xess_override = cfg
        .overrides
        .iter()
        .find(|(key, _)| key.trim().eq_ignore_ascii_case("LARP_XESS_PATH"))
        .map(|(_, value)| value.trim().into())
        .or_else(|| std::env::var_os("LARP_XESS_PATH"))
        .filter(|value: &std::ffi::OsString| !value.is_empty())
        .map(|value| root.join(value));
    pipeline::normalize_caps(&RawHardwareProbe {
        vram_mib: hw
            .dedicated_mib
            .and_then(|v| v.try_into().ok())
            .unwrap_or_default(),
        has_xess_fg_dll: pipeline::has_xess_fg(&root.join("bin"), xess_override.as_deref()),
        hdr_capable: hw.selected_hdr_capable(monitor),
        vrr_capable: hw.vrr_supported,
        refresh_hz: hw.selected_refresh(monitor),
    })
}

pub fn effective_pipeline(
    root: &Path,
    cfg: &LmbConfig,
    hw: &discover::Hardware,
) -> EffectivePipeline {
    pipeline::resolve_pipeline(
        &pipeline_intent(&cfg.document(), &cfg.overrides),
        &system_caps(root, hw, cfg),
    )
}

pub fn pipeline_features(
    p: &EffectivePipeline,
) -> [(&'static str, &'static str, &FeatureTruth); 4] {
    [
        ("upscaler", "Upscaler", &p.upscaler),
        ("fg", "Frame generation", &p.frame_gen),
        ("frame_warp", "Frame Warp", &p.frame_warp),
        ("hdr", "HDR", &p.hdr),
    ]
}

pub(super) fn pipeline_guardrails(pipeline: &EffectivePipeline, cfg: &LmbConfig) -> Vec<Guardrail> {
    pipeline_features(pipeline)
        .into_iter()
        .filter_map(|(id, feature, truth)| {
            let (severity, detail, fix) = match &truth.status {
                FeatureStatus::Blocked { reason, fix } => {
                    (GuardrailSeverity::Conflict, reason.clone(), *fix)
                }
                FeatureStatus::Adjusted { reason } => {
                    (GuardrailSeverity::Warning, reason.clone(), None)
                }
                _ => return None,
            };
            let fixes = fix
                .filter(|patch| {
                    override_for(setting(fix_setting(*patch)), &cfg.overrides).is_none()
                })
                .map(|patch| GuardrailFix {
                    label: format!(
                        "Set {} to {}",
                        setting(fix_setting(patch)).label,
                        fix_label(patch)
                    ),
                    action: GuardrailFixAction::Pipeline(patch),
                })
                .into_iter()
                .collect();
            Some(Guardrail {
                id: id.into(),
                severity,
                title: feature.into(),
                detail,
                fixes,
            })
        })
        .collect()
}

fn fix_setting(patch: FixPatch) -> SettingId {
    use SettingId::*;
    match patch {
        FixPatch::SetUpscaler(_) => Upscaler,
        FixPatch::SetFgBackend(_) => FgBackend,
        FixPatch::SetFgMultiplier(_) => FgMultiplier,
        FixPatch::SetLatencyMode(_) => LatencyMode,
        FixPatch::SetHdr(_) => Hdr,
    }
}

fn fix_label(patch: FixPatch) -> String {
    match patch {
        FixPatch::SetUpscaler(value) => match value {
            Upscaler::Off => "Off",
            Upscaler::Fsr => "FSR",
            Upscaler::DittoSr => "DittoSR",
            Upscaler::Xess => "XeSS",
        },
        FixPatch::SetFgBackend(value) => value.label(),
        FixPatch::SetFgMultiplier(FgMultiplier::Off) => "Off",
        FixPatch::SetFgMultiplier(value) => return value.as_str().replace('x', "×"),
        FixPatch::SetLatencyMode(value) => match value {
            LatencyMode::Off => "Off",
            LatencyMode::FrameWarp => "Frame Warp",
        },
        FixPatch::SetHdr(true) => "On",
        FixPatch::SetHdr(false) => "Off",
    }
    .into()
}

pub(super) fn apply_pipeline_fix(cfg: &mut LmbConfig, patch: FixPatch) {
    cfg.edit_document(|doc| {
        let mut intent = PipelineIntent::from_lmb(doc);
        pipeline::apply_fix(&mut intent, &patch);
        let switch = |value| if value { "on" } else { "off" };
        let value = match patch {
            FixPatch::SetUpscaler(_) => intent.upscaler.as_str(),
            FixPatch::SetFgBackend(_) => intent.fg_backend.as_str(),
            FixPatch::SetFgMultiplier(_) => intent.fg_multiplier.as_str(),
            FixPatch::SetLatencyMode(_) => intent.latency_mode.as_str(),
            FixPatch::SetHdr(_) => switch(intent.hdr),
        };
        let def = setting(fix_setting(patch));
        doc.set(def.section, def.key, value);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_settings_core::pipeline::FgBackend;

    #[test]
    fn fixes_name_the_choice_the_way_the_settings_page_does() {
        for (patch, expected) in [
            (FixPatch::SetUpscaler(Upscaler::Fsr), "FSR"),
            (FixPatch::SetUpscaler(Upscaler::Xess), "XeSS"),
            (FixPatch::SetFgMultiplier(FgMultiplier::X2), "2×"),
            (FixPatch::SetLatencyMode(LatencyMode::FrameWarp), "Frame Warp"),
            (FixPatch::SetHdr(false), "Off"),
        ] {
            assert_eq!(fix_label(patch), expected);
        }
    }

    #[test]
    fn clean_launch_outranks_the_no_mods_override() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for (clean, value, expected) in [
            (false, "0", Some("0")),
            (true, "0", Some("1")),
            (true, "", Some("1")),
        ] {
            for key in ["LARP_NO_MODS", " larp_no_mods "] {
                let mut cfg = LmbConfig::default();
                cfg.mods.clean_launch = clean;
                cfg.overrides.insert(key.into(), value.into());
                let (vars, _) = v07_env(dir.path(), &cfg, &Host::default())?;
                assert_eq!(vars.get("LARP_NO_MODS").map(String::as_str), expected);
            }
        }
        Ok(())
    }

    #[test]
    fn display_probes_fail_open_and_xess_needs_both_libraries() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut cfg = LmbConfig::default();
        let mut hw = discover::Hardware {
            vendor: Some(0x1002),
            gpu: Some("AMD Radeon RX 9060 XT".into()),
            dedicated_mib: Some(16 * 1024),
            ..Default::default()
        };
        let xess = root.join("bin/xess");
        fs::create_dir_all(&xess)?;
        fs::write(xess.join("libxess_fg.dll"), [])?;
        let caps = system_caps(root, &hw, &cfg);
        assert!(caps.hdr_capable && caps.vrr_capable && !caps.has_xess_fg_dll);
        assert_eq!(caps.vram_mib, 16 * 1024);

        hw.monitors.push(discover::MonitorInfo {
            hdr_capable: Some(false),
            refresh: 180,
            ..Default::default()
        });
        hw.vrr_supported = Some(false);
        fs::write(xess.join("libxell.dll"), [])?;
        let caps = system_caps(root, &hw, &cfg);
        assert!(!caps.hdr_capable && !caps.vrr_capable && caps.has_xess_fg_dll);
        assert_eq!(caps.refresh_hz, Some(180));

        fs::rename(&xess, root.join("custom-xess"))?;
        assert!(!system_caps(root, &hw, &cfg).has_xess_fg_dll);
        cfg.overrides
            .insert("larp_xess_path".into(), "custom-xess".into());
        assert!(system_caps(root, &hw, &cfg).has_xess_fg_dll);
        Ok(())
    }

    #[test]
    fn environment_overrides_match_the_engine_and_old_nvidia_names_mean_automatic() {
        let doc = LmbDoc::new();
        let resolve = |pairs: &[(&str, &str)]| {
            pipeline_intent(
                &doc,
                &pairs
                    .iter()
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect(),
            )
        };
        let intent = resolve(&[
            ("LARP_UPSCALER", "0"),
            ("LARP_FG_BACKEND", "skodar"),
            ("LARP_FRAME_GENERATION", "1"),
            ("LARP_FRAME_WARP", "yes"),
        ]);
        assert_eq!(intent.upscaler, Upscaler::Off);
        assert_eq!(intent.fg_backend, FgBackend::Auto);
        assert_eq!(intent.fg_multiplier, FgMultiplier::Off);
        assert_eq!(intent.latency_mode, LatencyMode::FrameWarp);
        let intent = resolve(&[("LARP_FG_BACKEND", "sl"), ("LARP_FRAME_GENERATION", "3")]);
        assert_eq!(intent.fg_backend, FgBackend::Auto);
        assert_eq!(intent.fg_multiplier, FgMultiplier::X3);
    }
}
