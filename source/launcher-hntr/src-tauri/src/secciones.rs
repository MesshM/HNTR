//! En qué sección y apartado sale cada ajuste, y en qué orden. Lo que no esté aquí va a «Avanzado».

/// Apartado de los campos internos del juego.
pub const INTERNOS: &str = "Ajustes internos del juego";

pub static SECCIONES: &[(&str, &str, &[&str])] = &[
    ("pantalla", "Imagen", &["display.monitor", "display.resolution", "display.window_mode"]),
    ("pantalla", "HDR y color", &["display.hdr", "display.hdr_auto", "display.hdr_tonemap", "display.hdr_peak_nits", "display.hdr_paper_white", "display.hdr_brightness", "display.gamma"]),
    ("pantalla", "Fluidez", &["display.vsync", "display.no_tearing", "display.frame_pacing", "display.frame_rate", "display.sync_interval", "display.background_fps", "display.menu_fps_limit"]),
    ("graficos", "Preajuste", &["meta.profile", "meta.console"]),
    ("graficos", "Población", &["graphics.traffic_density", "graphics.crowd_density"]),
    ("graficos", "Distancia y detalle", &["graphics.view_distance", "graphics.tree_distance", "graphics.tree_tessellation", "graphics.texture_detail", "graphics.texture_bias", "graphics.screen_res_textures", "graphics.aniso_16"]),
    ("graficos", "Sombras", &["graphics.directional_shadow_quality", "graphics.local_shadow_quality", "graphics.soft_shadows", "graphics.hair_tile_shadows"]),
    ("graficos", "Agua y ambiente", &["graphics.water_quality", "graphics.volumetrics_quality", "graphics.fog_smooth", "graphics.heatwave"]),
    ("graficos", "Efectos de cine", &["graphics.motion_blur", "graphics.motion_blur_scale", "graphics.motion_blur_limit", "graphics.depth_of_field", "graphics.vignette", "graphics.aim_vignette"]),
    ("graficos", "Imagen del juego", &["graphics.taa", "graphics.scaling_mode"]),
    ("escalado", "Escalado", &["graphics.upscaler", "graphics.upscaler_mode", "graphics.sharpening"]),
    ("escalado", "Generación de fotogramas", &["graphics.fg_backend", "graphics.fg_multiplier", "graphics.fg_camera", "graphics.ui_half"]),
    ("rayos", "Iluminación", &["raw_block.lighting_quality", "raw_block.global_illumination_quality", "graphics.reflection_quality"]),
    ("rayos", "Trazado de rayos", &["graphics.rt_quality", "raw_block.rt_directional_shadows", "raw_block.rt_local_shadows", "raw_block.bvh_quality", "graphics.rt_ultra"]),
    ("rayos", "Experimental", &["graphics.ray_regeneration"]),
    ("latencia", "Respuesta", &["graphics.anti_lag_2", "graphics.latency_mode", "graphics.frame_warp_with_fg"]),
    ("interfaz", "Contador de FPS", &["ui.perf_overlay", "ui.panel_corner"]),
    ("interfaz", "Menú y avisos", &["ui.overlay_style", "ui.pad_chord", "ui.boot_hint", "ui.shader_toast", "ui.reduce_motion", "achievements.enabled"]),
    ("controles", "Teclado y ratón", &["controls.kbm_enabled", "controls.mixed_input", "controls.keyboard_driving", "controls.preset", "controls.prompts"]),
    ("controles", "Cámara", &["controls.first_person", "controls.first_person_fov", "controls.pad_first_person"]),
    ("controles", "DualSense", &["controls.ds_haptics", "controls.ds_haptics_gain", "controls.ds_triggers", "controls.ds_trigger_strength", "controls.ds_trigger_rumble", "controls.ds_speaker", "controls.ds_speaker_gain", "controls.ds_police_radio", "controls.ds_lightbar", "controls.ds_touchpad_map", "controls.ds_ps5_feel"]),
    ("contenido", "Arranque", &["graphics.movies", "graphics.prewarm_tier", "graphics.compile_speed", "graphics.prepared_pieces"]),
    ("contenido", "Misiones", &["graphics.script_fixes"]),
    ("contenido", "Tu contenido", &["addons.ultimate_edition", "addons.vice_city_pack"]),
    ("avanzado", "Motor", &["graphics.renderer", "graphics.fast_waits", "graphics.load_ahead"]),
    ("avanzado", "Diagnóstico", &["diag.safe_mode", "diag.gpu_crash_details"]),
    ("avanzado", "Memoria", &["graphics.vram_limit", "graphics.card_budget", "graphics.stream_budget", "graphics.low_memory"]),
    ("avanzado", "Arreglos", &["graphics.shader_replace", "graphics.weather_fix", "graphics.rain_fix", "graphics.water_disturber_order", "audio.legacy_audio_clamp"]),
];

/// Posición en la lista (para ordenar), sección y apartado.
pub fn lugar(id: &str) -> (usize, &'static str, &'static str) {
    let mut n = 0;
    for &(seccion, apartado, ids) in SECCIONES {
        if let Some(i) = ids.iter().position(|x| *x == id) {
            return (n + i, seccion, apartado);
        }
        n += ids.len();
    }
    let apartado = if id.starts_with("raw_block.") { INTERNOS } else { "Otros" };
    (usize::MAX, "avanzado", apartado)
}
