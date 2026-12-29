use std::collections::BTreeSet;
use std::fs;

use larp_settings_core::pipeline::*;
use larp_settings_core::presets::*;
use larp_settings_core::registry::*;
use larp_settings_core::toml::*;

#[test]
fn schema_is_unique_and_block_fields_fit_without_aliases() {
    let mut ids = BTreeSet::new();
    let mut keys = BTreeSet::new();
    let mut occupied = [false; BLOCK_SIZE];
    let mut occupy = |offset: usize, kind: BlockKind| {
        for byte in &mut occupied[offset..offset + kind.size()] {
            assert!(!*byte, "overlap at {offset:#x}");
            *byte = true;
        }
    };
    for def in REGISTRY {
        assert!(ids.insert(def.id));
        assert!(keys.insert((def.section, def.key)));
        assert_eq!(setting(def.id).key, def.key);
        assert!(def.accepts(def.default), "invalid default for {}", def.key);
        assert_eq!(
            def.surface == Surface::LauncherOnly,
            def.tab == Tab::PreLaunch
        );
        if let Backend::GameBlock { offset, kind } = def.backend {
            occupy(offset, kind);
        }
    }
    const STARTUP_ONLY: [&str; 13] = [
        "async_compute_enabled",
        "desired_fps",
        "hair_gpu_memory_budget",
        "map_msaa",
        "rt_directional_shadows",
        "rt_dynamic_shadows",
        "rt_local_shadows",
        "rt_lod_light_shadows",
        "tessellation",
        "texture_quality",
        "transfer_queues_enabled",
        "vrs_enabled",
        "water_tessellation_quality",
    ];
    for key in STARTUP_ONLY {
        assert!(RAW_BLOCK_REGISTRY.iter().any(|raw| raw.key == key), "{key}");
    }
    for raw in RAW_BLOCK_REGISTRY {
        assert!(keys.insert(("raw_block", raw.key)));
        assert!(!raw.choices.is_empty());
        if STARTUP_ONLY.contains(&raw.key) {
            assert_eq!(raw.when, When::Restart, "startup-only raw field {}", raw.key);
        } else {
            assert!(
                matches!(raw.when, When::Live | When::FrameReset),
                "expected Live or FrameReset for {}, got {:?}",
                raw.key,
                raw.when
            );
        }
        occupy(raw.offset, raw.kind);
    }
    assert_eq!(RAW_BLOCK_REGISTRY.len(), 76);
    for (id, offset, kind) in [
        (SettingId::Resolution, 0x654, BlockKind::Resolution),
        (SettingId::DirectionalShadowQuality, 0x4a0, BlockKind::I32),
        (SettingId::LocalShadowQuality, 0x4b8, BlockKind::I32),
        (SettingId::VolumetricsQuality, 0x4d8, BlockKind::I32),
        (SettingId::ReflectionQuality, 0x4c4, BlockKind::I32),
        (SettingId::WaterQuality, 0x4dc, BlockKind::I32),
    ] {
        assert_eq!(setting(id).backend, Backend::GameBlock { offset, kind });
    }
    assert_eq!(
        setting(SettingId::StreamBudget).backend,
        Backend::Engine("--stream-budget")
    );
}

#[test]
fn slash_search_obeys_surface_and_raw_visibility() {
    let hits = |query, raw, surface| search_settings(query, raw, surface);
    assert_eq!(
        hits("/sun quality", false, SurfaceFilter::F10)[0].tier(),
        Tier::Standard
    );
    assert_eq!(
        hits("/first-person fov", false, SurfaceFilter::Launcher)[0].tier(),
        Tier::Experimental
    );
    assert_eq!(
        hits("/decoration texture", true, SurfaceFilter::F10)[0].tier(),
        Tier::RawBlock
    );
    assert!(hits("/decoration texture", false, SurfaceFilter::Launcher).is_empty());
    assert!(
        hits("/monitor", false, SurfaceFilter::F10)
            .iter()
            .all(|hit| hit.key() != "monitor")
    );
    assert!(
        hits("/monitor", false, SurfaceFilter::Launcher)
            .iter()
            .any(|hit| hit.key() == "monitor")
    );
}

fn hardware() -> [SystemCaps; 2] {
    let full = SystemCaps {
        vram_mib: 16384,
        has_xess_fg_dll: true,
        hdr_capable: true,
        vrr_capable: true,
        refresh_hz: Some(144),
    };
    [full, SystemCaps { vram_mib: 8192, has_xess_fg_dll: false, hdr_capable: false, ..full }]
}

fn features(pipeline: &EffectivePipeline) -> [&FeatureTruth; 4] {
    [&pipeline.upscaler, &pipeline.frame_gen, &pipeline.frame_warp, &pipeline.hdr]
}

#[test]
fn exhaustive_pipeline_matrix_has_no_silent_noops_or_broken_fixes() {
    let mut intent = PipelineIntent::default();
    let (mut states, mut fixes) = (0, 0);
    for caps in hardware() {
        for upscaler in [Upscaler::Off, Upscaler::Fsr, Upscaler::DittoSr, Upscaler::Xess] {
            for backend in [FgBackend::Auto, FgBackend::Off, FgBackend::Fsr, FgBackend::Xess, FgBackend::Mvfg] {
                for mult in ["off", "2x", "3x", "4x", "5x", "6x"].map(|m| FgMultiplier::from_token(m).unwrap()) {
                    for (warp, with_fg, vsync, hdr) in
                        (0..16).map(|bits| (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0))
                    {
                        intent.upscaler = upscaler;
                        intent.fg_backend = backend;
                        intent.fg_multiplier = mult;
                        intent.latency_mode = if warp { LatencyMode::FrameWarp } else { LatencyMode::Off };
                        (intent.frame_warp_with_fg, intent.vsync, intent.hdr) = (with_fg, vsync, hdr);
                        intent.frame_rate = if states % 7 == 0 { 60 } else { 0 };
                        let caps = SystemCaps { refresh_hz: caps.refresh_hz.filter(|_| states % 3 == 0), ..caps };
                        let pipeline = resolve_pipeline(&intent, &caps);
                        for (index, truth) in features(&pipeline).into_iter().enumerate() {
                            if truth.requested != "off" && truth.effective == "off" {
                                assert!(
                                    matches!(&truth.status, FeatureStatus::Blocked { reason, .. } if !reason.is_empty()),
                                    "{intent:?} {caps:?} {truth:?}"
                                );
                            }
                            if let FeatureStatus::Blocked { fix: Some(fix), .. } = &truth.status {
                                fixes += 1;
                                let mut repaired = intent.clone();
                                apply_fix(&mut repaired, fix);
                                let after = resolve_pipeline(&repaired, &caps);
                                assert!(
                                    !matches!(features(&after)[index].status, FeatureStatus::Blocked { .. }),
                                    "{intent:?} {caps:?} {truth:?} still blocked"
                                );
                            }
                        }
                        assert!(
                            pipeline.frame_warp.effective == "off" || pipeline.fg_backend == FgBackend::Off || with_fg
                        );
                        assert!(pipeline.fg_backend != FgBackend::Xess || caps.has_xess_fg_dll);
                        assert!(pipeline.fg_backend != FgBackend::Fsr || pipeline.fg_multiplier.factor() <= 2);
                        assert!(pipeline.fg_multiplier.factor() <= larp_settings_core::pipeline::FG_MOST.factor());
                        assert!(pipeline.fg_backend != FgBackend::Mvfg || larp_settings_core::pipeline::MVFG_OFFERED);
                        states += 1;
                    }
                }
            }
        }
    }
    assert_eq!(states, 3_840);
    assert!(fixes > 0);
}

#[test]
fn frame_generation_without_an_active_upscaler_is_blocked_with_a_working_fix() {
    let backends = [FgBackend::Auto, FgBackend::Xess, FgBackend::Fsr, FgBackend::Mvfg];
    let without_upscaler = hardware().into_iter().map(|caps| (Upscaler::Off, caps));
    for (upscaler, caps) in without_upscaler {
        for fg_backend in backends {
            for fg_multiplier in [FgMultiplier::X2, FgMultiplier::X4] {
                let mut intent = PipelineIntent {
                    upscaler,
                    fg_backend,
                    fg_multiplier,
                    ..PipelineIntent::default()
                };
                let case = format!("{upscaler:?} {fg_backend:?} {fg_multiplier:?} on {caps:?}");
                let pipeline = resolve_pipeline(&intent, &caps);
                assert_eq!(pipeline.fg_backend, FgBackend::Off, "{case}");
                assert_eq!(pipeline.fg_multiplier, FgMultiplier::Off, "{case}");
                let FeatureStatus::Blocked {
                    reason,
                    fix: Some(fix),
                } = &pipeline.frame_gen.status
                else {
                    panic!("{case}: {:?}", pipeline.frame_gen);
                };
                assert!(
                    reason.contains("requires an active upscaler"),
                    "{case}: {reason}"
                );
                apply_fix(&mut intent, fix);
                let fixed = resolve_pipeline(&intent, &caps);
                assert!(
                    !matches!(fixed.frame_gen.status, FeatureStatus::Blocked { .. }),
                    "{case}: {:?}",
                    fixed.frame_gen
                );
            }
        }
    }
    let caps = hardware()[0];
    for (upscaler, fg_backend, fg_multiplier, expected) in [
        (
            Upscaler::Fsr,
            FgBackend::Auto,
            FgMultiplier::X2,
            FgBackend::Fsr,
        ),
        (
            Upscaler::Fsr,
            FgBackend::Fsr,
            FgMultiplier::X2,
            FgBackend::Fsr,
        ),
        (
            Upscaler::Xess,
            FgBackend::Auto,
            FgMultiplier::X2,
            FgBackend::Xess,
        ),
        (
            Upscaler::Xess,
            FgBackend::Xess,
            FgMultiplier::X2,
            FgBackend::Xess,
        ),
    ] {
        let intent = PipelineIntent {
            upscaler,
            fg_backend,
            fg_multiplier,
            ..PipelineIntent::default()
        };
        let pipeline = resolve_pipeline(&intent, &caps);
        assert_eq!(pipeline.fg_backend, expected, "{upscaler:?} {fg_backend:?}");
        assert_eq!(
            pipeline.fg_multiplier, fg_multiplier,
            "{upscaler:?} {fg_backend:?}"
        );
        assert!(
            !matches!(pipeline.frame_gen.status, FeatureStatus::Blocked { .. }),
            "{upscaler:?} {fg_backend:?}: {:?}",
            pipeline.frame_gen
        );
    }
}

#[test]
fn codec_round_trips_unknown_values_quoted_keys_and_tables() {
    let input = r####"
title = "Larp"
[display]
hdr = on ; Notepad
vsync = 0
[controls.bindings]
"key.with.dots" = "A;B#C"
["section.with.dots"]
nested.key = { txt = "x", pair = [1, 2.5], flags = { valid = true } }
numbers = [1_000, 0xFF, 0o755, 0b1000, 4e2]
dates = [2024-02-29, 07:32:00.999, 1979-05-27T07:32:00Z]
multiline = """
abc
def"""
[[future.entries]]
value = "first"
[future.entries.child]
value = 'kept'
[[future.entries]]
value = "second"
"####;
    let (mut doc, issues) = LmbDoc::parse_with_issues(input);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(
        doc.get("display", "hdr").and_then(LmbValue::as_bool),
        Some(true)
    );
    assert_eq!(
        doc.get("display", "vsync").and_then(LmbValue::as_bool),
        Some(false)
    );
    assert_eq!(
        doc.get("controls.bindings", "key.with.dots")
            .and_then(LmbValue::as_str),
        Some("A;B#C")
    );
    assert_eq!(
        doc.get(r#""section.with.dots""#, "multiline")
            .and_then(LmbValue::as_str),
        Some("abc\ndef")
    );
    migrate_in_place(&mut doc);
    let serialized = doc.to_toml();
    let (round_trip, issues) = LmbDoc::parse_with_issues(&serialized);
    assert!(issues.is_empty(), "{serialized}\n{issues:?}");
    assert_eq!(round_trip, doc);
    assert_eq!(round_trip.to_toml(), serialized);
    assert!(serialized.contains("hdr = true"));
    assert!(serialized.contains("vsync = false"));
}

#[test]
fn codec_tolerates_bom_comments_unescaped_paths_and_damaged_lines() {
    let input = format!(
        "\u{feff}{}",
        r#"; opening comment
[meta]
cache_dir = "C:\new\render\tmp" ; a comment
dotted = "\\server\share\new"
preserve_hash = 'C:\folder#one\semi;colon'
folder = "C:\games\" ; trailing slash
broken line
unknown = "a \"b\" c"
[display]
hdr = "YES"
frame_rate = 60
"#
    );
    let (doc, issues) = LmbDoc::parse_with_issues(&input);
    assert_eq!(issues.len(), 1);
    for (key, expected) in [
        ("cache_dir", r"C:\new\render\tmp"),
        ("folder", r"C:\games\"),
        ("dotted", r"\\server\share\new"),
        ("preserve_hash", r"C:\folder#one\semi;colon"),
        ("unknown", "a \"b\" c"),
    ] {
        assert_eq!(
            doc.get("meta", key).and_then(LmbValue::as_str),
            Some(expected)
        );
        assert_eq!(
            LmbDoc::parse(&doc.to_toml())
                .get("meta", key)
                .and_then(LmbValue::as_str),
            Some(expected)
        );
    }
    assert_eq!(
        doc.get("display", "hdr").and_then(LmbValue::as_bool),
        Some(true)
    );
}

#[test]
fn notepad_corruption_fuzz_yields_deterministic_toml() {
    let initial = "[graphics.game]\r\nwater_quality=\"high\"\r\n[future.test]\r\nchecked = [\"a\", \"b\", 42]\r\n";
    let corruptions = [
        ";", "\"", "'", "#", "[", "]", ",", "=", "\n", "\r", "X", "\u{feff}", "\x00", "é", "\\",
    ];
    for cut in initial.char_indices().map(|(index, _)| index) {
        for corruption in corruptions {
            let damaged = format!("{}{}{}", &initial[..cut], corruption, &initial[cut + 1..]);
            let canonical = LmbDoc::parse(&damaged).to_toml();
            let (parsed, issues) = LmbDoc::parse_with_issues(&canonical);
            assert!(
                issues.is_empty(),
                "{damaged:?} -> {canonical:?}: {issues:?}"
            );
            assert_eq!(parsed.to_toml(), canonical, "{damaged:?}");
        }
    }
}

#[test]
fn codec_atomic_save_replaces_existing_document() {
    let dir = std::env::temp_dir().join(format!("larp-settings-contract-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("lmb.toml");
    fs::write(&path, "[display]\nhdr = false\n").unwrap();
    let doc = LmbDoc::parse("[display]\nhdr = on\n");
    save_atomic(&path, &doc).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "[display]\nhdr = true\n");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migration_collapses_duplicates_and_retains_unknown_and_override_data() {
    let mut doc = LmbDoc::parse(
        r#"
[graphics]
upscaler = "dlss-rr"
directional_shadow_quality = "high"
sun_shadow_sharpness = "150%"
frame_generation = "3x"
[graphics.game]
upscaler = "fsr"
resolution = "1920x1080"
directional_shadow_quality = "ultra"
shadow_soft_shadows = "medium"
volumetrics_quality = "low"
tree_tessellation_enabled = on
water_simulation_quality = "medium"
future_field = { a = 1 }
[raw_block]
water_simulation_quality = "ultra"
[overrides]
LARP_FG_BACKEND = "ngx"
"#,
    );
    let report = migrate_in_place(&mut doc);
    assert_eq!(report.removed_duplicates.len(), 3);
    assert_eq!(
        doc.get("graphics", "sun_shadow_sharpness").and_then(LmbValue::as_str),
        Some("150")
    );
    for (section, key, expected) in [
        ("graphics", "upscaler", "fsr"),
        ("graphics", "directional_shadow_quality", "high"),
        ("graphics", "volumetrics_quality", "low"),
        ("graphics", "soft_shadows", "medium"),
        ("display", "resolution", "1920x1080"),
        ("raw_block", "water_simulation_quality", "ultra"),
        ("overrides", "LARP_FG_BACKEND", "ngx"),
        ("graphics", "fg_multiplier", "3x"),
    ] {
        assert_eq!(
            doc.get(section, key).and_then(LmbValue::as_str),
            Some(expected),
            "{key}"
        );
    }
    assert_eq!(
        doc.get("graphics", "tree_tessellation"),
        Some(&LmbValue::Bool(true))
    );
    assert!(matches!(
        doc.get("graphics.game", "future_field"),
        Some(LmbValue::InlineTable(_))
    ));
    assert_eq!(doc.section("graphics.game").count(), 1);
    assert_eq!(migrate_in_place(&mut doc), MigrationReport::default());
}

#[test]
fn migration_normalizes_overlay_style_and_retires_unknown_values() {
    for (raw, want) in [
        ("modern", "modern"),
        ("quick", "modern"),
        ("Default", "modern"),
        ("classic", "classic"),
        ("full", "classic"),
        ("Legacy", "classic"),
        ("og", "classic"),
        ("v0.6.3", "classic"),
    ] {
        let mut doc = LmbDoc::parse(&format!("[ui]\noverlay_style = \"{raw}\"\n"));
        let report = migrate_in_place(&mut doc);
        assert!(report.removed_retired.is_empty(), "{raw}");
        assert_eq!(doc.get("ui", "overlay_style"), Some(&LmbValue::from(want)), "{raw}");
        assert_eq!(migrate_in_place(&mut doc), MigrationReport::default(), "{raw}");
    }

    let mut doc = LmbDoc::parse(
        "[ui]\noverlay_style = sideways\nperf_overlay = mini\n[graphics.game]\noverlay_style = full\n",
    );
    let report = migrate_in_place(&mut doc);
    assert_eq!(report.removed_retired, ["ui.overlay_style"]);
    assert_eq!(doc.get("ui", "overlay_style"), Some(&LmbValue::from("classic")));
    assert_eq!(doc.get("graphics.game", "overlay_style"), None);
    assert_eq!(doc.get("ui", "perf_overlay"), Some(&"mini".into()));
    assert_eq!(migrate_in_place(&mut doc), MigrationReport::default());

    let mut doc = LmbDoc::parse("[graphics.game]\noverlay_style = 7\n");
    let report = migrate_in_place(&mut doc);
    assert_eq!(report.removed_retired, ["graphics.game.overlay_style"]);
    assert_eq!(doc.get("ui", "overlay_style"), None);
}

#[test]
fn migration_drops_a_saved_standalone_gi() {
    for section in ["graphics", "graphics.game"] {
        for saved in [true, false] {
            let mut doc = LmbDoc::parse("[graphics]\nstandalone_rtao = true\n");
            doc.set(section, "pt_gi_only", LmbValue::Bool(saved));
            let report = migrate_in_place(&mut doc);
            assert_eq!(report.removed_retired, [format!("{section}.pt_gi_only")]);
            assert_eq!(doc.get(section, "pt_gi_only"), None);
            assert_eq!(doc.get("graphics", "standalone_rtao"), Some(&LmbValue::Bool(true)));
            assert_eq!(migrate_in_place(&mut doc), MigrationReport::default());
        }
    }
}

#[test]
fn migration_drops_the_raw_reflection_settings_and_moves_the_synced_camera_to_real() {
    for section in ["graphics", "graphics.game"] {
        let mut doc = LmbDoc::parse(&format!("[{section}]\nrr_raw = true\nrr_rt_blend = \"on\"\nfg_camera = \"synced\"\n"));
        let report = migrate_in_place(&mut doc);
        assert_eq!(report.removed_retired, [format!("{section}.rr_raw"), format!("{section}.rr_rt_blend")]);
        for section in ["graphics", "graphics.game"] {
            assert_eq!(doc.get(section, "rr_raw"), None);
            assert_eq!(doc.get(section, "rr_rt_blend"), None);
        }
        assert_eq!(doc.get("graphics", "fg_camera"), Some(&LmbValue::from("real")));
        assert_eq!(migrate_in_place(&mut doc), MigrationReport::default());
    }
}

#[test]
fn the_fg_camera_defaults_to_real_and_a_saved_projection_choice_survives_migration() {
    assert_eq!(setting(SettingId::FgCamera).default, "real");
    assert_eq!(setting(SettingId::FgCamera).when, When::Live);
    for (saved, kept) in [("projection", "projection"), ("real", "real"), ("auto", "real"), ("gpu", "real")] {
        let mut doc = LmbDoc::parse(&format!("[graphics]\nfg_camera = \"{saved}\"\n"));
        migrate_in_place(&mut doc);
        assert_eq!(doc.get("graphics", "fg_camera"), Some(&LmbValue::from(kept)), "{saved}");
    }
}

#[test]
fn presets_never_touch_the_f10_menu_style() {
    assert_eq!(setting(SettingId::OverlayStyle).preset_scope, PresetScope::UserPersonal);
    assert_eq!(setting(SettingId::OverlayStyle).default, "modern");
    for preset in BUILTIN_PRESETS.iter() {
        let mut doc = LmbDoc::parse("[ui]\noverlay_style = \"classic\"\n");
        apply_preset(&mut doc, preset);
        assert_eq!(
            doc.get("ui", "overlay_style"),
            Some(&LmbValue::from("classic")),
            "preset {} changed the F10 menu style",
            preset.name
        );
    }
}

#[test]
fn all_legacy_frame_gen_routes_keep_their_identity() {
    for (legacy, backend, mult) in [
        (
            "frame_generator = dlss\nstreamline = auto\nframe_generation = 2x",
            "auto",
            "2x",
        ),
        (
            "frame_generator = dlss\nstreamline = on\nframe_generation = 4x",
            "auto",
            "4x",
        ),
        (
            "frame_generator = dlss\nstreamline = off\nframe_generation = 2x",
            "auto",
            "2x",
        ),
        (
            "frame_generator = dlss\nfg_backend = ngx\nframe_generation = 2x",
            "auto",
            "2x",
        ),
        (
            "frame_generator = skodar\nstreamline = on\nframe_generation = 6x",
            "auto",
            "6x",
        ),
        (
            "frame_generator = fsr\nstreamline = on\nframe_generation = 2x",
            "fsr",
            "2x",
        ),
        ("frame_generator = xess", "xess", "2x"),
        (
            "frame_generator = mvfg\nframe_generation = 6x",
            "mvfg",
            "6x",
        ),
        (
            "frame_generator = mvfg\nstreamline = on\nxess_fg = 2x\nframe_generation = 3x",
            "mvfg",
            "3x",
        ),
        (
            "frame_generator = xess\nxess_fg = off\nframe_generation = 2x",
            "off",
            "off",
        ),
        (
            "frame_generator = fsr\nxess_fg = 3x\nframe_generation = 2x",
            "xess",
            "3x",
        ),
        (
            "frame_generator = xess\nxess_fg = 4x\nframe_generation = off",
            "xess",
            "off",
        ),
        (
            "fg_backend = dlss_ngx\nfg_multiplier = 3x\nframe_generator = fsr",
            "auto",
            "3x",
        ),
    ] {
        let mut doc = LmbDoc::parse(&format!("[graphics]\n{legacy}\nreflex = boost\nframe_warp = on\n"));
        migrate_in_place(&mut doc);
        assert_eq!(
            doc.get("graphics", "fg_backend").and_then(LmbValue::as_str),
            Some(backend)
        );
        assert_eq!(
            doc.get("graphics", "fg_multiplier")
                .and_then(LmbValue::as_str),
            Some(mult)
        );
        assert_eq!(
            doc.get("graphics", "latency_mode")
                .and_then(LmbValue::as_str),
            Some("frame_warp")
        );
        assert_eq!(doc.section("graphics").count(), 3);
        assert_eq!(migrate_in_place(&mut doc), MigrationReport::default());
    }
    let mut unsupported =
        LmbDoc::parse("[graphics]\nframe_generator = ditto\nframe_generation = 3x\n");
    let report = migrate_in_place(&mut unsupported);
    assert_eq!(report.unmapped_keys, ["graphics.frame_generator"]);
    assert_eq!(
        unsupported
            .get("graphics", "frame_generator")
            .and_then(LmbValue::as_str),
        Some("ditto")
    );
}

#[test]
fn each_builtin_applies_detects_and_validates_on_its_target_gpu() {
    let gpus = hardware();
    let mut doc =
        LmbDoc::parse("[display]\nmonitor = secondary\n[overrides]\nLARP_TEST = preserve\n");
    for (preset, gpu) in BUILTIN_PRESETS
        .iter()
        .zip([gpus[0], gpus[0], gpus[1], gpus[1], gpus[0]])
    {
        // Reuse the same document to exercise clearing prior preset-owned fields.
        apply_preset(&mut doc, preset);
        assert_eq!(
            detect_active_preset(&doc, &BUILTIN_PRESETS[..]),
            preset.name
        );
        let intent = PipelineIntent::from_lmb(&doc);
        let pipeline = resolve_pipeline(&intent, &gpu);
        assert!(
            features(&pipeline)
                .iter()
                .all(|truth| !matches!(truth.status, FeatureStatus::Blocked { .. })),
            "{}: {}",
            preset.name,
            pipeline.format_boot_receipt()
        );
        assert_eq!(pipeline.fg_multiplier, FgMultiplier::X2);
        assert_eq!(
            doc.get("display", "monitor"),
            Some(&LmbValue::from("secondary"))
        );
        assert_eq!(
            doc.get("overrides", "LARP_TEST"),
            Some(&LmbValue::from("preserve"))
        );
        let exported = export_preset(&doc, &preset.name);
        let imported = import_preset(&exported).unwrap();
        assert_eq!(imported.preset.name, preset.name);
        assert!(imported.stripped_keys.is_empty());
        doc.set("graphics", "fg_multiplier", "4x");
        assert_eq!(detect_active_preset(&doc, &BUILTIN_PRESETS[..]), "Custom");
    }
    let low = BUILTIN_PRESETS
        .iter()
        .find(|preset| preset.name == "low_spec_8gb")
        .unwrap();
    apply_preset(&mut doc, low);
    assert_eq!(
        doc.get("graphics", "stream_budget"),
        Some(&LmbValue::Int(3600))
    );
    assert_eq!(
        doc.get("graphics", "vram_limit"),
        Some(&LmbValue::from("85"))
    );
    assert_eq!(
        doc.get("graphics", "low_memory"),
        Some(&LmbValue::from("on"))
    );
    assert_eq!(
        doc.get("graphics", "ui_half"),
        Some(&LmbValue::from("default"))
    );
}

#[test]
fn retired_ownership_keys_are_dropped_and_neighbours_survive() {
    let former_pack = ["vice", "city", "pack"].join("_");
    let text = format!(
        "dlc_ultimate_edition = true\n[display]\nframe_rate = 75\n[Addons]\nultimate_edition = true\n\
         extra_ids = [\"LEGACYID\"]\n[graphics]\n{former_pack} = true\nupscaler = \"fsr\"\n\
         [graphics.game]\nextra_ids = [\"OLDID\"]\n[overrides]\nLarp_Owned = \"LEGACYID\"\nLARP_CUSTOM_FLAG = \"keep\"\n"
    );
    let mut doc = LmbDoc::parse(&text);
    let before = format!("{doc:?}").to_ascii_lowercase();
    let retired = ["addons", "dlc_", "ultimate_edition", "extra_ids", former_pack.as_str(), "larp_owned", "legacyid", "oldid"];
    for key in retired {
        assert!(before.contains(key), "{key} must start in the file");
    }
    migrate_in_place(&mut doc);
    let after = format!("{doc:?}").to_ascii_lowercase();
    for key in retired {
        assert!(!after.contains(key), "{key} survived: {after}");
    }
    assert_eq!(doc.get("display", "frame_rate"), Some(&LmbValue::Int(75)));
    assert_eq!(doc.get("graphics", "upscaler"), Some(&LmbValue::from("fsr")));
    assert_eq!(doc.get("overrides", "LARP_CUSTOM_FLAG"), Some(&LmbValue::from("keep")));
}

#[test]
fn only_the_two_known_addons_can_be_declared_as_bought() {
    let mut doc = LmbDoc::parse(
        "[addons]\nultimate_edition = true\nvice_city_pack = false\nextra_ids = [\"LEGACYID\"]\nother = true\n",
    );
    migrate_in_place(&mut doc);
    assert_eq!(doc.get("addons", "ultimate_edition"), Some(&LmbValue::Bool(true)));
    assert_eq!(doc.get("addons", "vice_city_pack"), Some(&LmbValue::Bool(false)));
    assert_eq!(doc.get("addons", "extra_ids"), None);
    assert_eq!(doc.get("addons", "other"), None);

    let imported = import_preset(
        "[addons]\nultimate_edition = true\n[graphics]\nupscaler = \"fsr\"\n",
    )
    .unwrap();
    assert_eq!(imported.preset.settings.get("addons", "ultimate_edition"), None);
}

#[test]
fn presets_strip_paths_machine_fields_unknowns_and_overrides() {
    let input = r#"
[meta]
name = "My settings"
cache_dir = 'C:\cache'
[graphics]
upscaler = "fsr"
view_distance = 1.25
fg_camera = 'C:\bin\inject.dll'
loader_path = '/tmp/a'
[display]
vsync = true
monitor = 3
[addons]
ultimate_edition = true
extra_ids = ["id"]
[updates]
channel = "experimental"
[raw_block]
particle_quality = "high"
future = "data"
[overrides]
LARP_UPSCALER = "off"
[overrides.hidden]
LARP_RR_MODE = "off"
"#;
    let imported = import_preset(input).unwrap();
    assert!(imported.stripped_keys.contains(&"addons.ultimate_edition".into()));
    assert!(!imported.stripped_keys.contains(&"addons.extra_ids".into()));
    for stripped in [
        "meta.cache_dir",
        "graphics.fg_camera",
        "graphics.loader_path",
        "display.monitor",
        "updates.channel",
        "raw_block.future",
        "overrides.LARP_UPSCALER",
        "overrides.hidden.LARP_RR_MODE",
    ] {
        assert!(
            imported.stripped_keys.iter().any(|key| key == stripped),
            "{stripped}"
        );
    }
    assert_eq!(
        imported.preset.settings.get("graphics", "upscaler"),
        Some(&LmbValue::from("fsr"))
    );
    assert_eq!(
        imported
            .preset
            .settings
            .get("raw_block", "particle_quality"),
        Some(&LmbValue::from("high"))
    );
    let exported = export_preset(&LmbDoc::parse(input), "My settings");
    assert_eq!(
        exported,
        imported.preset.settings.to_toml().replacen(
            "[display]",
            "[meta]\nname = \"My settings\"\n\n[display]",
            1
        )
    );
    for unsafe_fragment in [
        "cache_dir",
        "inject.dll",
        "monitor",
        "edition",
        "extra_ids",
        "[updates]",
        "overrides",
        "/tmp",
    ] {
        assert!(!exported.contains(unsafe_fragment), "{unsafe_fragment}");
    }
}

#[test]
fn preset_validation_rejects_invalid_values_and_incomplete_input() {
    for input in [
        "[graphics]\nfg_backend = 'other'\n",
        "[graphics]\nsharpening = 0.55\n",
        "[display]\nvsync = 12\n",
        "[controls]\nfirst_person_fov = 58\n",
        "[raw_block]\nbvh_quality = 'turbo'\n",
        "[graphics]\nfg_backend = ['auto']\n",
    ] {
        assert!(
            matches!(import_preset(input), Err(PresetError::InvalidValue { .. })),
            "{input}"
        );
    }
    assert!(matches!(
        import_preset("[graphics]\nupscaler = ["),
        Err(PresetError::Parse(_))
    ));
    assert_eq!(
        import_preset("[overrides]\nLARP_UPSCALER = 'fsr'"),
        Err(PresetError::Empty)
    );
}

#[test]
fn see_through_shadows_are_never_given_the_half_resolution_ultra_level() {
    for preset in BUILTIN_PRESETS.iter() {
        let value = preset.settings.get("raw_block", "shadow_alpha_shadow_quality");
        assert_ne!(value, Some(&LmbValue::from("ultra")), "{}", preset.name);
    }
    let value = |name: &str| {
        BUILTIN_PRESETS
            .iter()
            .find(|preset| preset.name == name)
            .unwrap()
            .settings
            .get("raw_block", "shadow_alpha_shadow_quality")
            .cloned()
    };
    assert_eq!(value("high_end_pc"), Some(LmbValue::from("high")));
    assert_eq!(value("ps5_pro"), Some(LmbValue::from("high")));
}

#[test]
fn the_hidden_lighting_and_raymarch_quality_fields_are_raw_block_settings() {
    for (key, offset) in [
        ("ambient_lighting_quality", 0x494),
        ("particle_lighting_quality", 0x578),
        ("volumetrics_raymarch_quality", 0x5e4),
    ] {
        let raw = RAW_BLOCK_REGISTRY
            .iter()
            .find(|raw| raw.key == key)
            .unwrap_or_else(|| panic!("{key} is not registered"));
        assert_eq!(raw.offset, offset, "{key}");
        assert_eq!(raw.kind, BlockKind::I32, "{key}");
        let offered: Vec<&str> = raw.choices.iter().map(|choice| choice.text).collect();
        assert_eq!(offered, ["low", "medium", "high", "ultra"], "{key}");
    }
    let offsets: Vec<usize> = RAW_BLOCK_REGISTRY.iter().map(|raw| raw.offset).collect();
    assert!(offsets.windows(2).all(|w| w[0] < w[1]), "raw block fields are in block order");
}

#[test]
fn toxic_dirty_config_preset_reset_wipes_all_quality_and_raw_keeps_user_personal() {
    let mut dirty = LmbDoc::new();
    // Seed EVERY REGISTRY row to a non-default toxic value.
    for def in REGISTRY {
        let toxic: LmbValue = match def.id {
            SettingId::LodScale => LmbValue::from("4"),
            SettingId::ViewDistance => LmbValue::Float(1.5),
            SettingId::RtUltra => LmbValue::from("max"),
            SettingId::RtGiUltra => LmbValue::Bool(true),
            SettingId::TextureDetail => LmbValue::from("2 levels down"),
            SettingId::TextureBias => LmbValue::from("2"),
            SettingId::Sharpening => LmbValue::Float(0.9),
            SettingId::Vignette => LmbValue::Bool(false),
            SettingId::AimVignette => LmbValue::Bool(false),
            SettingId::MotionBlur => LmbValue::Bool(false),
            SettingId::MotionBlurScale => LmbValue::Float(2.0),
            SettingId::MotionBlurLimit => LmbValue::Float(32.0),
            SettingId::DepthOfField => LmbValue::Bool(false),
            SettingId::Heatwave => LmbValue::Bool(false),
            SettingId::Monitor => LmbValue::from("DELL-PRIMARY-2"),
            SettingId::FrameRate => LmbValue::Int(90),
            SettingId::SyncInterval => LmbValue::Int(2),
            SettingId::FirstPersonFov => LmbValue::Int(95),
            _ => match def.kind {
                Kind::Bool => LmbValue::Bool(parse_tolerant_bool(def.default) == Some(false)),
                Kind::Enum(choices) => {
                    let pick = choices
                        .iter()
                        .rev()
                        .find(|c| !c.text.eq_ignore_ascii_case(def.default))
                        .unwrap();
                    LmbValue::from(pick.text)
                }
                Kind::IntRange { min, max, .. } => {
                    let def_num: i64 = def.default.parse().unwrap_or(min);
                    LmbValue::Int(if def_num == max { min } else { max })
                }
                Kind::FloatStep { values } => {
                    let def_num: f64 = def.default.parse().unwrap_or(values[0]);
                    let pick = *values
                        .iter()
                        .rev()
                        .find(|&&v| (v - def_num).abs() > 1e-6)
                        .unwrap();
                    LmbValue::Float(pick)
                }
                Kind::Text => LmbValue::from("custom-text"),
            },
        };
        dirty.set(def.section, def.key, toxic);
    }
    // Seed ALL 73 RAW_BLOCK_REGISTRY rows to non-default values.
    for raw in RAW_BLOCK_REGISTRY {
        let val = if raw.kind == BlockKind::Bool {
            LmbValue::Bool(true)
        } else {
            LmbValue::from(raw.choices.last().unwrap().text)
        };
        dirty.set("raw_block", raw.key, val);
    }
    // Seed personal non-registry sections that presets must never touch.
    dirty.set("controls.bindings", "jump", "Space");
    dirty.set("overrides", "LARP_SENTINEL", "keep");
    dirty.set("mods", "custom_mod", LmbValue::Bool(true));

    let personal_snapshot: Vec<(&str, &str, LmbValue)> = REGISTRY
        .iter()
        .filter(|def| def.preset_scope == PresetScope::UserPersonal)
        .map(|def| {
            (
                def.section,
                def.key,
                dirty.get(def.section, def.key).unwrap().clone(),
            )
        })
        .collect();

    for preset in BUILTIN_PRESETS.iter() {
        let mut doc = dirty.clone();
        apply_preset(&mut doc, preset);

        // 1. Zero leaked Quality keys: every Quality key not in preset.settings must be removed.
        for def in REGISTRY
            .iter()
            .filter(|def| def.preset_scope == PresetScope::Quality)
        {
            assert_eq!(
                doc.get(def.section, def.key),
                preset.settings.get(def.section, def.key),
                "preset {} leaked or misapplied quality key {}.{}",
                preset.name,
                def.section,
                def.key
            );
        }
        // 2. Zero leaked raw_block keys.
        for raw in RAW_BLOCK_REGISTRY {
            assert_eq!(
                doc.get("raw_block", raw.key),
                preset.settings.get("raw_block", raw.key),
                "preset {} leaked raw_block.{}",
                preset.name,
                raw.key
            );
        }
        // 3. Every UserPersonal key & personal section must survive untouched!
        for (section, key, expected) in &personal_snapshot {
            assert_eq!(
                doc.get(section, key),
                Some(expected),
                "preset {} clobbered UserPersonal key {}.{}",
                preset.name,
                section,
                key
            );
        }
        assert_eq!(
            doc.get("controls.bindings", "jump"),
            Some(&LmbValue::from("Space"))
        );
        assert_eq!(
            doc.get("overrides", "LARP_SENTINEL"),
            Some(&LmbValue::from("keep"))
        );
        assert_eq!(doc.get("mods", "custom_mod"), Some(&LmbValue::Bool(true)));
        assert_eq!(
            detect_active_preset(&doc, &BUILTIN_PRESETS[..]),
            preset.name,
            "active preset mismatch for {}",
            preset.name
        );
    }

    // 4. Switching PS5 Pro -> High End PC must NEVER downgrade any of the 11 RT/lighting keys.
    let ps5 = BUILTIN_PRESETS
        .iter()
        .find(|p| p.name == "ps5_pro")
        .unwrap();
    let high = BUILTIN_PRESETS
        .iter()
        .find(|p| p.name == "high_end_pc")
        .unwrap();
    let mut ps5_doc = LmbDoc::parse("[graphics]\nrt_ultra = 'max'\n");
    apply_preset(&mut ps5_doc, ps5);
    for (key, value) in [
        ("texture_streaming_quality", "high"),
        ("texture_quality", "high"),
        ("ped_max_texture_quality", "ultra"),
        ("ped_prop_max_texture_quality", "ultra"),
        ("weapon_max_texture_quality", "high"),
        ("max_tex_upgrades_per_frame", "20"),
        ("volumetrics_lighting_quality", "medium"),
        ("rt_directional_shadows", "low"),
    ] {
        assert_eq!(ps5_doc.get("raw_block", key), Some(&LmbValue::from(value)), "{key}");
    }
    for (key, value) in [
        ("upscaler_mode", "balanced"),
        ("directional_shadow_quality", "high"),
        ("local_shadow_quality", "medium"),
        ("reflection_quality", "high"),
    ] {
        assert_eq!(ps5_doc.get("graphics", key), Some(&LmbValue::from(value)), "{key}");
    }
    let mut high_doc = ps5_doc.clone();
    high_doc.set("graphics", "rt_ultra", "max");
    apply_preset(&mut high_doc, high);
    for doc in [&ps5_doc, &high_doc] {
        assert_eq!(doc.get("graphics", "rt_ultra"), Some(&LmbValue::from("crisp")));
    }

    let rank = |section: &str, key: &str, doc: &LmbDoc| -> f64 {
        let val = doc
            .get(section, key)
            .unwrap_or_else(|| panic!("missing {section}.{key} in preset"));
        if section == "raw_block" {
            let raw = RAW_BLOCK_REGISTRY.iter().find(|r| r.key == key).unwrap();
            if raw.kind == BlockKind::Bool {
                return if val.as_bool().unwrap() { 1.0 } else { 0.0 };
            }
            let text = val.scalar_text().unwrap();
            raw.choices
                .iter()
                .find(|c| c.text.eq_ignore_ascii_case(&text))
                .unwrap()
                .value
        } else {
            let def = REGISTRY
                .iter()
                .find(|d| d.section == section && d.key == key)
                .unwrap();
            let Kind::Enum(choices) = def.kind else {
                panic!("expected enum for {section}.{key}");
            };
            let text = val.scalar_text().unwrap();
            choices
                .iter()
                .find(|c| c.text.eq_ignore_ascii_case(&text))
                .unwrap()
                .value
        }
    };

    for (section, key) in [
        ("raw_block", "lighting_quality"),
        ("raw_block", "rt_directional_shadows"),
        ("raw_block", "rt_lod_light_shadows"),
        ("raw_block", "rt_dynamic_shadows"),
        ("raw_block", "global_illumination_quality"),
        ("graphics", "reflection_quality"),
        ("raw_block", "mirror_quality"),
        ("raw_block", "shadow_alpha_tinted_shadows"),
        ("raw_block", "map_msaa"),
        ("raw_block", "directional_screen_space_shadow_quality"),
    ] {
        let p_val = rank(section, key, &ps5_doc);
        let h_val = rank(section, key, &high_doc);
        assert!(
            h_val >= p_val,
            "High End PC downgraded {section}.{key}: ps5_pro={p_val} high_end_pc={h_val}"
        );
    }
    // Lower shift = higher texture resolution for decoration_resolution_shift.
    assert!(
        rank("raw_block", "decoration_resolution_shift", &high_doc)
            <= rank("raw_block", "decoration_resolution_shift", &ps5_doc)
    );
}

#[test]
fn migration_produces_100_percent_registry_valid_docs_and_strips_poison() {
    let mut doc = LmbDoc::parse(
        r#"
[display]
vsync = true
sync_interval = 0

[graphics]
graphics_preset = "ultra"
fg_backend = "skodar"

[raw_block]
async_compute_enabled = "true"
damage_models_enabled = "false"
map_msaa = "on"
vrs_enabled = "off"
rt_lod_light_shadows = "true"
rt_dynamic_shadows = "false"
shadow_alpha_tinted_shadows = "true"
shadow_long_shadows = "false"
shadow_particle_shadows = "true"
transfer_queues_enabled = "false"
volumetrics_raymarch_resolution_unclamped = "true"
water_reflection_ssr = "false"
"#,
    );
    let report = migrate_in_place(&mut doc);
    assert!(
        report
            .removed_retired
            .contains(&"display.sync_interval".to_owned()),
        "{report:?}"
    );
    assert_eq!(doc.get("display", "sync_interval"), None);
    assert_eq!(doc.get("meta", "profile"), Some(&LmbValue::from("high_end_pc")));
    assert_eq!(
        doc.get("graphics", "fg_backend"),
        Some(&LmbValue::from("auto"))
    );
    assert!(!setting(SettingId::FgBackend).accepts("skodar"));
    assert_eq!(FgBackend::parse("Skodar"), Some(FgBackend::Auto));
    assert_eq!(FgBackend::parse("mvfg"), Some(FgBackend::Mvfg));
    assert_eq!(FgBackend::Mvfg.label(), "MVFG");

    // Every BlockKind::Bool in [raw_block] must be normalized to native LmbValue::Bool.
    for raw in RAW_BLOCK_REGISTRY
        .iter()
        .filter(|raw| raw.kind == BlockKind::Bool)
    {
        assert!(
            matches!(doc.get("raw_block", raw.key), Some(LmbValue::Bool(_))),
            "raw_block.{} was not normalized to Bool: {:?}",
            raw.key,
            doc.get("raw_block", raw.key)
        );
    }

    // Every REGISTRY key present in the migrated doc must be accepted by REGISTRY.
    for def in REGISTRY {
        if let Some(text) = doc
            .get(def.section, def.key)
            .and_then(LmbValue::scalar_text)
        {
            assert!(
                def.accepts(&text),
                "migrated {}.{} = {text} rejected by REGISTRY",
                def.section,
                def.key
            );
        }
    }

    // Second migration is strictly idempotent.
    assert_eq!(migrate_in_place(&mut doc), MigrationReport::default());
}

#[test]
fn comfort_toggles_are_user_personal_and_survive_preset_switches() {
    for id in [
        SettingId::MotionBlur,
        SettingId::MotionBlurScale,
        SettingId::DepthOfField,
        SettingId::Vignette,
        SettingId::AimVignette,
    ] {
        assert_eq!(
            setting(id).preset_scope,
            PresetScope::UserPersonal,
            "{id:?} must be UserPersonal so presets never override player comfort toggles"
        );
    }

    let high = BUILTIN_PRESETS
        .iter()
        .find(|p| p.name == "high_end_pc")
        .unwrap();
    let ps5 = BUILTIN_PRESETS
        .iter()
        .find(|p| p.name == "ps5_pro")
        .unwrap();

    let mut doc = LmbDoc::new();
    apply_preset(&mut doc, high);
    doc.set("graphics", "vignette", LmbValue::Bool(false));
    doc.set("graphics", "aim_vignette", LmbValue::Bool(false));
    doc.set("graphics", "motion_blur", LmbValue::Bool(false));
    doc.set("graphics", "motion_blur_scale", LmbValue::Float(0.5));
    doc.set("graphics", "depth_of_field", LmbValue::Bool(false));
    assert_eq!(detect_active_preset(&doc, &BUILTIN_PRESETS[..]), "high_end_pc");

    apply_preset(&mut doc, ps5);
    assert_eq!(detect_active_preset(&doc, &BUILTIN_PRESETS[..]), "ps5_pro");
    assert_eq!(doc.get("graphics", "vignette"), Some(&LmbValue::Bool(false)));
    assert_eq!(doc.get("graphics", "aim_vignette"), Some(&LmbValue::Bool(false)));
    assert_eq!(doc.get("graphics", "motion_blur"), Some(&LmbValue::Bool(false)));
    assert_eq!(doc.get("graphics", "motion_blur_scale"), Some(&LmbValue::Float(0.5)));
    assert_eq!(doc.get("graphics", "depth_of_field"), Some(&LmbValue::Bool(false)));

    apply_preset(&mut doc, high);
    assert_eq!(detect_active_preset(&doc, &BUILTIN_PRESETS[..]), "high_end_pc");
    assert_eq!(doc.get("graphics", "vignette"), Some(&LmbValue::Bool(false)));
    assert_eq!(doc.get("graphics", "motion_blur"), Some(&LmbValue::Bool(false)));
}

#[test]
fn resolve_pipeline_intent_covers_all_10_env_override_divergences() {
    let base = LmbDoc::parse(
        "[graphics]\nupscaler = \"fsr\"\nfg_backend = \"auto\"\nfg_multiplier = \"2x\"\n",
    );
    let run = |pairs: &[(&str, &str)]| {
        resolve_pipeline_intent(&base, |name| {
            pairs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| (*v).to_owned())
        })
    };

    // 1 & 2: LARP_UPSCALER=0 and LARP_UPSCALER=false -> Off
    assert_eq!(run(&[("LARP_UPSCALER", "0")]).upscaler, Upscaler::Off);
    assert_eq!(run(&[("LARP_UPSCALER", "false")]).upscaler, Upscaler::Off);

    // 3 & 4: the retired NVIDIA backends read as Auto
    for name in ["sl", "native", "skodar", "dlss_ngx"] {
        assert_eq!(run(&[("LARP_FG_BACKEND", name)]).fg_backend, FgBackend::Auto, "{name}");
    }

    // 5: LARP_FRAME_GENERATOR records canonical env var name in overridden_keys
    let fg_gen = run(&[("LARP_FRAME_GENERATOR", "fsr")]);
    assert_eq!(fg_gen.fg_backend, FgBackend::Fsr);
    assert!(fg_gen.overridden_keys.contains("LARP_FRAME_GENERATOR"));

    // 6: LARP_FRAME_GENERATION=1 -> Off (1x = no generated frames)
    assert_eq!(
        run(&[("LARP_FRAME_GENERATION", "1")]).fg_multiplier,
        FgMultiplier::Off
    );

    // 7, 8, 9, 10: LARP_FRAME_WARP=yes and =2 -> FrameWarp + LARP_FRAME_WARP in overridden_keys
    for val in ["yes", "2"] {
        let warp = run(&[("LARP_FRAME_WARP", val)]);
        assert_eq!(warp.latency_mode, LatencyMode::FrameWarp, "val={val}");
        assert!(warp.overridden_keys.contains("LARP_FRAME_WARP"), "val={val}");
    }

}

#[test]
fn quality_presets_keep_the_manual_card_budget() {
    let mut doc = LmbDoc::parse("[graphics]\ncard_budget = 6144\n");
    for preset in BUILTIN_PRESETS.iter() {
        apply_preset(&mut doc, preset);
        assert_eq!(doc.get("graphics", "card_budget"), Some(&LmbValue::Int(6144)), "{}", preset.name);
    }
}

#[test]
fn registry_bounds_and_low_spec_export_import_roundtrip() {
    // Aligned bounds checks
    assert!(setting(SettingId::CardBudget).accepts("65536"));
    assert!(!setting(SettingId::CardBudget).accepts("65537"));
    assert!(setting(SettingId::StreamBudget).accepts("65536"));
    assert!(!setting(SettingId::StreamBudget).accepts("65537"));
    assert!(setting(SettingId::HdrPaperWhite).accepts("500"));
    assert!(!setting(SettingId::HdrPaperWhite).accepts("501"));
    assert!(setting(SettingId::HdrPeakNits).accepts("10000"));
    assert!(setting(SettingId::VramLimit).accepts("95"));
    assert_eq!(setting(SettingId::VramLimit).backend, Backend::Engine("LARP_CARD_BUDGET_PERCENT"));
    assert_eq!(setting(SettingId::CardBudget).preset_scope, PresetScope::UserPersonal);

    let low = BUILTIN_PRESETS
        .iter()
        .find(|p| p.name == "low_spec_8gb")
        .unwrap();
    let mut src = LmbDoc::new();
    apply_preset(&mut src, low);

    let exported = export_preset(&src, "My 8GB");
    let imported = import_preset(&exported).unwrap();
    assert!(imported.stripped_keys.is_empty(), "{:?}", imported.stripped_keys);
    assert_eq!(
        imported.preset.settings.get("meta", "console"),
        Some(&LmbValue::from("series-s"))
    );
    assert_eq!(
        imported.preset.settings.get("graphics", "low_memory"),
        Some(&LmbValue::from("on"))
    );
    assert_eq!(
        imported.preset.settings.get("graphics", "vram_limit"),
        Some(&LmbValue::from("85"))
    );
    assert_eq!(
        imported.preset.settings.get("graphics", "ui_half"),
        Some(&LmbValue::from("default"))
    );
    assert_eq!(
        imported.preset.settings.get("graphics", "stream_budget"),
        Some(&LmbValue::Int(3600))
    );
}

fn builtin_preset(name: &str) -> &'static Preset {
    BUILTIN_PRESETS
        .iter()
        .find(|preset| preset.name == name)
        .unwrap()
}

const PERSONAL: &str = "[controls]\nfirst_person_fov = 90\nkbm_enabled = false\n[ui]\nperf_overlay = \"medium\"\n";

#[test]
fn builtin_preset_scrubs_misplaced_quality_keys_from_raw_block_and_keeps_personal_ones() {
    let low = builtin_preset("low_spec_8gb");
    let mut doc = LmbDoc::parse(&format!(
        "{PERSONAL}[raw_block]\nreflection_quality = \"ultra\"\nvolumetrics_quality = \"ultra\"\ntexture_quality = \"ultra\"\nnot_a_title_field = 3\n"
    ));
    apply_preset(&mut doc, low);

    let mut expected = LmbDoc::parse(PERSONAL);
    apply_preset(&mut expected, low);
    assert_eq!(doc, expected);
    assert_eq!(doc.section("raw_block").count(), 0);
    for (section, key) in [("graphics", "reflection_quality"), ("graphics", "volumetrics_quality")] {
        assert_eq!(doc.get(section, key), None, "{section}.{key}");
    }
    assert_eq!(doc.get("controls", "first_person_fov"), Some(&LmbValue::Int(90)));
    assert_eq!(doc.get("controls", "kbm_enabled"), Some(&LmbValue::Bool(false)));
    assert_eq!(doc.get("ui", "perf_overlay"), Some(&LmbValue::from("medium")));
    assert_eq!(detect_active_preset(&doc, &BUILTIN_PRESETS[..]), "low_spec_8gb");
}

#[test]
fn builtin_preset_keeps_misplaced_personal_title_fields_by_rehoming_them() {
    let low = builtin_preset("low_spec_8gb");
    let mut doc = LmbDoc::parse("[raw_block]\nmotion_blur = false\ngamma = 20\nreflection_quality = \"ultra\"\n");
    apply_preset(&mut doc, low);

    let mut expected = LmbDoc::parse("[graphics]\nmotion_blur = false\n[display]\ngamma = 20\n");
    apply_preset(&mut expected, low);
    assert_eq!(doc, expected);
    assert_eq!(doc.get("graphics", "motion_blur"), Some(&LmbValue::Bool(false)));
    assert_eq!(doc.get("display", "gamma"), Some(&LmbValue::Int(20)));
}

#[test]
fn imported_preset_leaves_the_raw_block_table_alone() {
    let mut doc = LmbDoc::parse("[raw_block]\ntexture_quality = \"ultra\"\nnot_a_title_field = 3\n");
    let before = doc.clone();
    apply_preset(&mut doc, &Preset::new("mine", LmbDoc::parse("[graphics]\nupscaler = \"fsr\"\n")));
    assert_eq!(doc.section("raw_block").collect::<Vec<_>>(), before.section("raw_block").collect::<Vec<_>>());
}

#[test]
fn migration_rehomes_misplaced_raw_block_title_fields_unless_the_canonical_key_is_set() {
    let mut doc = LmbDoc::parse(
        "[graphics]\nvolumetrics_quality = \"low\"\n[raw_block]\nreflection_quality = \"ultra\"\nvolumetrics_quality = \"ultra\"\ntexture_quality = \"high\"\n",
    );
    let report = migrate_in_place(&mut doc);

    let expected = LmbDoc::parse(
        "[graphics]\nvolumetrics_quality = \"low\"\nreflection_quality = \"ultra\"\n[raw_block]\ntexture_quality = \"high\"\n",
    );
    assert_eq!(doc, expected);
    assert_eq!(report.moved_keys, vec!["raw_block.reflection_quality".to_owned()]);
    assert_eq!(report.removed_duplicates, vec!["raw_block.volumetrics_quality".to_owned()]);
    assert_eq!(migrate_in_place(&mut doc), MigrationReport::default());
}

#[test]
fn an_explicit_other_frame_generator_ignores_an_inherited_xess_fg() {
    let base = LmbDoc::parse(
        "[graphics]\nupscaler = \"fsr\"\nfg_backend = \"auto\"\nfg_multiplier = \"2x\"\n",
    );
    let run = |pairs: &[(&str, &str)]| {
        resolve_pipeline_intent(&base, |name| {
            pairs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| (*v).to_owned())
        })
    };
    for (var, value, backend) in [
        ("LARP_FG_BACKEND", "fsr", FgBackend::Fsr),
        ("LARP_FG_BACKEND", "mvfg", FgBackend::Mvfg),
        ("LARP_FG_BACKEND", "ngx", FgBackend::Auto),
        ("LARP_FG_BACKEND", "off", FgBackend::Off),
        ("LARP_FG_BACKEND", "0", FgBackend::Off),
        ("LARP_FG_BACKEND", "false", FgBackend::Off),
        ("LARP_FRAME_GENERATOR", "fsr", FgBackend::Fsr),
    ] {
        let intent = run(&[(var, value), ("LARP_XESS_FG", "3")]);
        assert_eq!(intent.fg_backend, backend, "{var}={value}");
        assert_eq!(intent.fg_multiplier, FgMultiplier::X2, "{var}={value}");
        assert!(!intent.overridden_keys.contains("LARP_XESS_FG"), "{var}={value}");
        let effective = resolve_pipeline(&intent, &hardware()[0]);
        assert_ne!(effective.fg_backend, FgBackend::Xess, "{var}={value}");
    }
    let xess = run(&[("LARP_FG_BACKEND", "xess"), ("LARP_XESS_FG", "3")]);
    assert_eq!((xess.fg_backend, xess.fg_multiplier), (FgBackend::Xess, FgMultiplier::X3));
    let auto = run(&[("LARP_FG_BACKEND", "auto"), ("LARP_XESS_FG", "3")]);
    assert_eq!(auto.fg_multiplier, FgMultiplier::X3);
    let inherited = run(&[("LARP_XESS_FG", "2")]);
    assert_eq!(inherited.fg_backend, FgBackend::Xess);
}

#[test]
fn the_former_huds_own_looks_are_dropped_and_the_counters_settings_kept() {
    let mut doc = LmbDoc::parse(
        "[ui]\nperf_overlay = \"1\"\nperf_overlay_style = \"classic\"\nhud_specs = true\npanel_color = \"plum\"\n\
         panel_small_detail = \"0\"\npanel_corner = \"bottom-left\"\npanel_scale = 120\n",
    );
    let report = migrate_in_place(&mut doc);
    for key in ["perf_overlay_style", "hud_specs", "panel_color", "panel_small_detail"] {
        assert_eq!(doc.get("ui", key), None, "{key}");
        assert!(report.removed_retired.contains(&format!("ui.{key}")), "{key}");
    }
    assert_eq!(doc.get("ui", "perf_overlay"), Some(&LmbValue::from("medium")));
    assert_eq!(doc.get("ui", "panel_corner"), Some(&LmbValue::from("bottom-left")));
    assert_eq!(doc.get("ui", "panel_scale"), Some(&LmbValue::Int(120)));
    assert!(migrate_in_place(&mut doc).removed_retired.is_empty(), "once");
}
