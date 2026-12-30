//! Los ajustes salen del registro del motor: no hay ningún interruptor que HNTR no entienda.
use anyhow::{Context, Result, ensure};
use larp_settings::lmb_config::LmbConfig;
use larp_settings_core::{
    pipeline::{self, EffectivePipeline, FG_MOST, FgBackend, FgMultiplier, MVFG_OFFERED, PipelineIntent, SystemCaps, fg_most},
    registry::{BlockKind, Kind, RAW_BLOCK_REGISTRY, REGISTRY, RawBlockDef, SettingDef, SettingId, When},
    toml::{LmbValue, parse_tolerant_bool},
};
use serde::Serialize;

use crate::{secciones, textos};
use std::collections::HashMap;

const BLOQUE: &str = "raw_block";

#[derive(Debug, Serialize)]
pub struct Ajuste {
    pub id: String,
    pub clave: &'static str,
    pub grupo: &'static str,
    pub apartado: &'static str,
    pub reinicia: bool,
    /// Aviso cuando otra opción hace que esta no cuente.
    pub nota: &'static str,
    /// Lo decide otro ajuste: se ve pero no se cambia.
    pub bloqueado: bool,
    /// Solo en el multiplicador: lo que de verdad aplica el motor («off» o «2x»).
    pub efectivo: &'static str,
    pub nombre: &'static str,
    pub etiqueta: &'static str,
    pub leyenda: &'static str,
    pub coste: &'static str,
    pub tipo: &'static str,
    pub opciones: Vec<String>,
    pub minimo: i64,
    pub maximo: i64,
    pub paso: i64,
    pub unidad: &'static str,
    pub valor: String,
    pub defecto: String,
}

/// Sin actualizador propio no hay nada que elegir ahí. La nitidez de sombras del sol no
/// se ofrece; `lod_scale` va dentro de «Distancia de dibujado». Lo que ya esté guardado se conserva.
fn oculto(def: &SettingDef) -> bool {
    // `rt_gi_ultra` va dentro de «Luz rebotada»: su «Ultra» enciende las dos cosas.
    def.section == "updates" || matches!(def.id, SettingId::SunShadowSharpness | SettingId::LodScale | SettingId::RtGiUltra)
}

/// Campos del juego que no se ha visto que lea nadie.
const SIN_LECTOR: [&str; 4] = ["desired_fps", "graphics_quality_preset", "texture_quality", "sharpen_intensity"];

/// `view_distance` y `lod_scale` mueven el mismo valor del juego: una sola lista para los dos.
const DISTANCIAS: [&str; 8] = ["0.25", "0.5", "0.75", "1", "1.25", "1.5", "2", "4"];

/// Con un escalón de «Calidad del trazado de rayos» el motor pone estos por su cuenta.
const CON_ESCALON: [&str; 7] = [
    "raw_block.global_illumination_quality",
    "graphics.reflection_quality",
    "raw_block.bvh_quality",
    "raw_block.rt_directional_shadows",
    "raw_block.rt_local_shadows",
    "graphics.rt_ultra",
    "graphics.rt_distant_full",
];

fn lo_decide_el_escalon(escalon: &str, id: &str) -> bool {
    escalon != "custom" && CON_ESCALON.contains(&id)
}

/// El registro nombra perfiles que la biblioteca no sabe aplicar o que son otro con distinto
/// nombre, y generadores y multiplicadores que esta versión no ofrece.
fn sin_uso(def: &SettingDef, opcion: &str) -> bool {
    match def.id {
        SettingId::GraphicsPreset => {
            let mut cfg = LmbConfig::default();
            cfg.apply_profile(opcion).is_err()
                || cfg.document().get(def.section, def.key).and_then(LmbValue::scalar_text).as_deref() != Some(opcion)
        }
        SettingId::FgBackend => !MVFG_OFFERED && FgBackend::parse(opcion) == Some(FgBackend::Mvfg),
        SettingId::FgMultiplier => FgMultiplier::from_token(opcion).is_some_and(|m| m.factor() > FG_MOST.factor()),
        _ => false,
    }
}

fn normal(texto: String, bool: bool) -> String {
    if bool {
        return parse_tolerant_bool(&texto).map_or(texto, |on| if on { "on" } else { "off" }.into());
    }
    texto
}

fn de_registro(cfg: &larp_settings_core::toml::LmbDoc, def: &'static SettingDef) -> Ajuste {
    let es_bool = def.kind == Kind::Bool;
    let valor = cfg.get(def.section, def.key).and_then(LmbValue::scalar_text).unwrap_or_else(|| def.default.into());
    let mut a = Ajuste {
        id: format!("{}.{}", def.section, def.key),
        clave: def.key,
        grupo: "",
        apartado: "",
        reinicia: def.when == When::Restart,
        nota: "",
        bloqueado: false,
        efectivo: "",
        // Un ajuste sin texto propio sale con el nombre del motor; hay una prueba que lo impide.
        nombre: def.label,
        etiqueta: "",
        leyenda: "",
        coste: "",
        tipo: "texto",
        opciones: vec![],
        minimo: 0,
        maximo: 0,
        paso: 1,
        unidad: "",
        valor: normal(valor, es_bool),
        defecto: normal(def.default.into(), es_bool),
    };
    match def.kind {
        Kind::Bool => a.tipo = "interruptor",
        Kind::Enum(lista) => {
            a.tipo = "lista";
            a.opciones = lista.iter().map(|c| c.text).filter(|t| !sin_uso(def, t)).map(Into::into).collect();
        }
        Kind::FloatStep { values } => {
            a.tipo = "lista";
            a.opciones = values.iter().map(f64::to_string).collect();
            // El archivo guarda algunos en precisión simple: 0.55 vuelve como 0.55000001.
            if let Ok(leido) = a.valor.parse::<f64>()
                && let Some(v) = values.iter().find(|v| (*v - leido).abs() < 1e-4)
            {
                a.valor = v.to_string();
            }
        }
        Kind::IntRange { min, max, step, unit } => {
            a.tipo = if max > 10_000 { "numero" } else { "deslizador" };
            (a.minimo, a.maximo, a.paso, a.unidad) = (min, max, step, unit);
        }
        Kind::Text if def.id == SettingId::Monitor => a.tipo = "monitor",
        Kind::Text => {}
    }
    a
}

fn de_bloque(cfg: &larp_settings_core::toml::LmbDoc, def: &'static RawBlockDef) -> Ajuste {
    let valor = cfg.get(BLOQUE, def.key).and_then(LmbValue::scalar_text).unwrap_or_else(|| "default".into());
    Ajuste {
        id: format!("{BLOQUE}.{}", def.key),
        clave: def.key,
        grupo: "",
        apartado: "",
        reinicia: def.when == When::Restart,
        nota: "",
        bloqueado: false,
        efectivo: "",
        nombre: def.label,
        etiqueta: "",
        leyenda: "",
        coste: "",
        tipo: "lista",
        opciones: std::iter::once("default".into()).chain(def.choices.iter().map(|c| c.text.into())).collect(),
        minimo: 0,
        maximo: 0,
        paso: 1,
        unidad: "",
        valor: normal(valor, def.kind == BlockKind::Bool),
        defecto: "default".into(),
    }
}

/// Retoca lo que depende de otros ajustes: qué se ofrece y qué valor manda.
fn ajustar(a: &mut Ajuste, doc: &larp_settings_core::toml::LmbDoc) {
    if let Some(t) = textos::de(&a.id) {
        (a.nombre, a.etiqueta, a.leyenda, a.coste) = (t.nombre, t.etiqueta, t.leyenda, t.coste);
    }
    (_, a.grupo, a.apartado) = secciones::lugar(&a.id);
    let guardado = |clave: &str| doc.get("graphics", clave).and_then(LmbValue::scalar_text);
    match a.clave {
        "global_illumination_quality" if guardado("rt_gi_ultra").and_then(|v| parse_tolerant_bool(&v)) == Some(true) => {
            a.valor = "ultra".into();
        }
        // Los valores de antes se usan como `crisp`; en el archivo se quedan como están.
        "rt_ultra" if ["raw", "rr", "auto"].contains(&a.valor.as_str()) => a.valor = "crisp".into(),
        "fg_multiplier" => match guardado("fg_backend").and_then(|v| FgBackend::parse(&v)) {
            Some(FgBackend::Off) => a.opciones = vec!["off".into()],
            otro => {
                let most = fg_most(otro.unwrap_or(FgBackend::Auto)).0.factor();
                a.opciones.retain(|o| FgMultiplier::from_token(o).is_some_and(|m| m.factor() <= most));
            }
        },
        "view_distance" => {
            a.opciones = DISTANCIAS.map(String::from).to_vec();
            if let Some(objetos) = guardado("lod_scale").and_then(|v| v.parse::<f64>().ok())
                && objetos > 0.0
            {
                a.valor = objetos.to_string();
            }
        }
        _ => {}
    }
}

/// Qué otra opción manda sobre esta, según lo que hay guardado.
fn nota(id: &str, valor: &str, de: &HashMap<String, String>) -> &'static str {
    let v = |id: &str| de.get(id).map_or("", String::as_str);
    let si = |id: &str| v(id) == "on";
    let escala = v("graphics.upscaler") != "off";
    let genera = v("graphics.fg_multiplier") != "off" && v("graphics.fg_backend") != "off";
    match id {
        "graphics.upscaler_mode" | "graphics.sharpening" if !escala => "Solo cuenta con el escalado activado.",
        "graphics.taa" | "graphics.scaling_mode" if escala => "Con el escalado activado no se usa.",
        "graphics.fg_multiplier" if valor != "off" && !escala => "La generación necesita el escalado activado.",
        "graphics.fg_multiplier" if valor != "off" && v("graphics.fg_backend") == "off" => {
            "El generador está en «No»: no se generan fotogramas."
        }
        "graphics.fg_multiplier" if valor != "off" && v("efectivo") == "off" => {
            "Con esta configuración no se generan fotogramas."
        }
        "graphics.fg_multiplier" if valor != "off" && valor != v("efectivo") => "En esta versión se queda en ×2.",
        "graphics.fg_backend" if !MVFG_OFFERED && valor == "mvfg" => "MVFG no se usa en esta versión: se genera con FSR.",
        "graphics.fg_camera" if !genera => "Solo cuenta con la generación activada.",
        "graphics.standalone_rtao" if !["fsr", "xess"].contains(&v("graphics.upscaler")) => "Necesita FSR o XeSS.",
        "graphics.latency_mode" if valor != "off" && genera && !si("graphics.frame_warp_with_fg") => {
            "Con generación de fotogramas, activa también «Frame Warp con generación»."
        }
        "graphics.frame_warp_with_fg" if v("graphics.latency_mode") == "off" => "Solo cuenta con Frame Warp activado.",
        "graphics.ray_regeneration" | "graphics.path_tracing" if si("graphics.ray_regeneration") && si("graphics.path_tracing") => {
            "Path tracing y Reflejos con IA no se pueden usar a la vez: apaga uno."
        }
        "display.hdr_tonemap" | "display.hdr_peak_nits" | "display.hdr_paper_white" | "display.hdr_brightness"
            if !si("display.hdr") && !si("display.hdr_auto") =>
        {
            "Solo cuenta con HDR activado."
        }
        "display.vsync" | "display.frame_rate" if v("display.frame_pacing") == "auto_vrr" => {
            "El modo VRR automático lo controla."
        }
        "graphics.motion_blur_scale" | "graphics.motion_blur_limit" if !si("graphics.motion_blur") => {
            "Solo cuenta con el desenfoque activado."
        }
        "graphics.aim_vignette" if !si("graphics.vignette") => "No se ve con «Bordes oscuros» apagado.",
        "controls.ds_haptics_gain" if !si("controls.ds_haptics") => "Solo cuenta con la vibración detallada activada.",
        "controls.ds_trigger_strength" | "controls.ds_trigger_rumble" if !si("controls.ds_triggers") => {
            "Solo cuenta con los gatillos con resistencia activados."
        }
        "controls.ds_speaker_gain" | "controls.ds_police_radio" if !si("controls.ds_speaker") => {
            "Solo cuenta con el altavoz del mando activado."
        }
        _ => "",
    }
}

/// La lista sin saber nada del equipo.
pub fn lista(cfg: &LmbConfig) -> Vec<Ajuste> {
    let intento = PipelineIntent::from_lmb(&cfg.document());
    lista_con(cfg, &pipeline::resolve_pipeline(&intento, &SystemCaps::default()))
}

/// `resuelto` es lo que el motor hará con estos ajustes en este equipo.
pub fn lista_con(cfg: &LmbConfig, resuelto: &EffectivePipeline) -> Vec<Ajuste> {
    let doc = cfg.document();
    let mut lista: Vec<Ajuste> = REGISTRY
        .iter()
        .filter(|def| !oculto(def))
        .map(|def| de_registro(&doc, def))
        .chain(RAW_BLOCK_REGISTRY.iter().filter(|def| !SIN_LECTOR.contains(&def.key)).map(|def| de_bloque(&doc, def)))
        .map(|mut a| {
            ajustar(&mut a, &doc);
            a
        })
        .collect();
    let mut valores: HashMap<String, String> = lista.iter().map(|a| (a.id.clone(), a.valor.clone())).collect();
    valores.insert("efectivo".into(), resuelto.fg_multiplier.as_str().into());
    let escalon = valores.get("graphics.rt_quality").map_or("custom", String::as_str);
    for a in &mut lista {
        a.nota = nota(&a.id, &a.valor, &valores);
        if a.clave == "fg_multiplier" {
            a.efectivo = resuelto.fg_multiplier.as_str();
        }
        a.bloqueado = lo_decide_el_escalon(escalon, &a.id);
        if a.bloqueado {
            a.nota = "Lo decide «Calidad del trazado de rayos»: el valor de aquí no se usa. Ponla en «Personalizada» para cambiarlo.";
        }
    }
    lista.sort_by_cached_key(|a| secciones::lugar(&a.id).0);
    lista
}

pub fn cambiar(cfg: &mut LmbConfig, id: &str, valor: &str) -> Result<()> {
    let (seccion, clave) = id.split_once('.').context("Ajuste desconocido")?;
    if seccion == BLOQUE {
        let def = RAW_BLOCK_REGISTRY.iter().find(|d| d.key == clave).context("Ajuste desconocido")?;
        ensure!(valor == "default" || def.accepts(valor), "Valor no admitido: {valor}");
        cfg.edit_document(|doc| {
            if valor == "default" {
                doc.remove(BLOQUE, clave);
            } else if def.kind == BlockKind::Bool {
                doc.set(BLOQUE, clave, LmbValue::Bool(parse_tolerant_bool(valor).unwrap_or_default()));
            } else {
                doc.set(BLOQUE, clave, valor);
            }
            if clave == "global_illumination_quality" {
                if valor == "ultra" {
                    doc.set("graphics", "rt_gi_ultra", LmbValue::Bool(true));
                } else if doc.get("graphics", "rt_gi_ultra").is_some() {
                    doc.set("graphics", "rt_gi_ultra", LmbValue::Bool(false));
                }
            }
        });
        return Ok(());
    }
    let def = REGISTRY
        .iter()
        .find(|d| d.section == seccion && d.key == clave && !oculto(d))
        .context("Ajuste desconocido")?;
    if def.id == SettingId::ViewDistance {
        // Lo que no cabe en `view_distance` se guarda como detalle de objetos, que manda sobre él.
        ensure!(DISTANCIAS.contains(&valor), "Valor no admitido: {valor}");
        cfg.edit_document(|doc| {
            let cabe = def.accepts(valor);
            doc.set(seccion, clave, if cabe { valor } else { def.default });
            if cabe {
                doc.remove(seccion, "lod_scale");
            } else {
                doc.set(seccion, "lod_scale", valor);
            }
        });
        return Ok(());
    }
    ensure!(def.accepts(valor), "Valor no admitido: {valor}");
    match def.id {
        SettingId::GraphicsPreset => return cfg.apply_profile(valor),
        // Guarda o repone VSync y quita el límite de FPS al entrar en VRR automático.
        SettingId::FramePacing => {
            cfg.set_frame_pacing(valor);
            return Ok(());
        }
        SettingId::Resolution => {
            cfg.set_resolution(valor);
            return Ok(());
        }
        SettingId::ControlPreset if valor != "custom" => cfg.apply_controls_preset(valor),
        _ => {}
    }
    cfg.edit_document(|doc| {
        doc.set(seccion, clave, valor);
        // Path tracing y Ray Regeneration no van juntos: encender uno apaga el otro.
        let otro = match clave {
            "path_tracing" => "ray_regeneration",
            "ray_regeneration" => "path_tracing",
            _ => return,
        };
        if parse_tolerant_bool(valor) == Some(true) && doc.get("graphics", otro).is_some() {
            doc.set("graphics", otro, LmbValue::Bool(false));
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada opción que enseña la ventana se guarda y se vuelve a leer igual.
    #[test]
    fn cada_opcion_se_guarda_y_se_lee_igual() {
        let base = LmbConfig::default();
        let mut fallos = vec![];
        for a in lista(&base) {
            let valores = match a.tipo {
                "interruptor" => vec!["on".into(), "off".into()],
                "lista" => a.opciones.clone(),
                "deslizador" | "numero" => vec![a.maximo.to_string()],
                _ => continue,
            };
            for valor in valores {
                let mut cfg = base.clone();
                if let Err(e) = cambiar(&mut cfg, &a.id, &valor) {
                    fallos.push(format!("{} = {valor}: {e}", a.id));
                    continue;
                }
                let cfg = LmbConfig::parse(&cfg.serialize()).unwrap();
                let leido = lista(&cfg).into_iter().find(|b| b.id == a.id).unwrap().valor;
                if leido != valor {
                    fallos.push(format!("{} = {valor}, leído {leido}", a.id));
                }
            }
        }
        assert!(fallos.is_empty(), "{fallos:#?}");
    }

    #[test]
    fn el_vrr_automatico_guarda_y_repone_vsync() {
        let valor = |cfg: &LmbConfig, id: &str| lista(cfg).into_iter().find(|a| a.id == id).unwrap().valor;
        let mut cfg = LmbConfig::default();
        cambiar(&mut cfg, "display.vsync", "on").unwrap();
        cambiar(&mut cfg, "display.frame_pacing", "auto_vrr").unwrap();
        assert_eq!(valor(&cfg, "display.vsync"), "off");
        cambiar(&mut cfg, "display.frame_pacing", "manual").unwrap();
        assert_eq!(valor(&cfg, "display.vsync"), "on");
    }

    fn ajuste(cfg: &LmbConfig, id: &str) -> Ajuste {
        lista(cfg).into_iter().find(|a| a.id == id).unwrap()
    }

    #[test]
    fn no_hay_mas_de_x2_ni_mvfg() {
        for (generador, esperado) in [("auto", &["off", "2x"][..]), ("fsr", &["off", "2x"]), ("xess", &["off", "2x"]), ("off", &["off"])] {
            let mut cfg = LmbConfig::default();
            cambiar(&mut cfg, "graphics.fg_backend", generador).unwrap();
            assert_eq!(ajuste(&cfg, "graphics.fg_multiplier").opciones, esperado, "{generador}");
        }
        assert!(!ajuste(&LmbConfig::default(), "graphics.fg_backend").opciones.iter().any(|o| o == "mvfg"));
    }

    #[test]
    fn un_mvfg_o_x3_guardado_se_lee_se_conserva_y_corre_a_x2() {
        let mut cfg = LmbConfig::parse("[graphics]\nfg_backend = \"mvfg\"\nfg_multiplier = \"3x\"\n").unwrap();
        let multiplicador = ajuste(&cfg, "graphics.fg_multiplier");
        assert_eq!((multiplicador.valor.as_str(), multiplicador.efectivo), ("3x", "2x"));
        assert!(!multiplicador.nota.is_empty());
        assert!(!ajuste(&cfg, "graphics.fg_backend").nota.is_empty());
        cambiar(&mut cfg, "display.vsync", "on").unwrap();
        for (clave, valor) in [("fg_backend", "mvfg"), ("fg_multiplier", "3x")] {
            assert_eq!(cfg.document().get("graphics", clave).and_then(LmbValue::scalar_text).as_deref(), Some(valor), "{clave}");
        }
    }

    #[test]
    fn inicio_no_anuncia_una_generacion_que_el_motor_no_aplica() {
        let efectivo = |texto: &str| ajuste(&LmbConfig::parse(texto).unwrap(), "graphics.fg_multiplier").efectivo;
        assert_eq!(efectivo("[graphics]\nfg_multiplier = \"2x\"\n"), "2x");
        assert_eq!(efectivo("[graphics]\nupscaler = \"off\"\nfg_multiplier = \"2x\"\n"), "off");
        assert_eq!(efectivo("[graphics]\nfg_backend = \"off\"\nfg_multiplier = \"2x\"\n"), "off");
        assert_eq!(efectivo("[graphics]\nfg_backend = \"xess\"\nfg_multiplier = \"2x\"\n"), "off");
    }

    #[test]
    fn un_valor_guardado_que_ya_no_se_ofrece_se_conserva() {
        let texto = "[graphics]\nfg_multiplier = \"4x\"\nrt_ultra = \"rr\"\nsun_shadow_sharpness = \"200\"\n";
        let mut cfg = LmbConfig::parse(texto).unwrap();
        assert_eq!(ajuste(&cfg, "graphics.fg_multiplier").valor, "4x");
        assert_eq!(ajuste(&cfg, "graphics.rt_ultra").valor, "crisp");
        // Cambiar otra cosa no lo toca.
        cambiar(&mut cfg, "display.vsync", "on").unwrap();
        let cfg = LmbConfig::parse(&cfg.serialize()).unwrap();
        for (clave, valor) in [("fg_multiplier", "4x"), ("rt_ultra", "rr"), ("sun_shadow_sharpness", "200")] {
            assert_eq!(cfg.document().get("graphics", clave).and_then(LmbValue::scalar_text).as_deref(), Some(valor), "{clave}");
        }
    }

    #[test]
    fn la_distancia_de_dibujado_es_un_solo_control() {
        let mut cfg = LmbConfig::default();
        let ids: Vec<_> = lista(&cfg).into_iter().map(|a| a.id).collect();
        assert!(!ids.iter().any(|id| id == "graphics.lod_scale"));
        for valor in DISTANCIAS {
            cambiar(&mut cfg, "graphics.view_distance", valor).unwrap();
            assert_eq!(ajuste(&cfg, "graphics.view_distance").valor, valor);
        }
        // Un detalle de objetos guardado antes manda y se ve en el mismo control.
        let cfg = LmbConfig::parse("[graphics]\nview_distance = \"1.5\"\nlod_scale = \"4\"\n").unwrap();
        assert_eq!(ajuste(&cfg, "graphics.view_distance").valor, "4");
    }

    #[test]
    fn lo_que_nadie_lee_no_se_ofrece() {
        let cfg = LmbConfig::default();
        for a in lista(&cfg) {
            assert!(!SIN_LECTOR.contains(&a.clave) && a.clave != "sun_shadow_sharpness", "{}", a.id);
        }
    }

    #[test]
    fn cada_ajuste_visible_tiene_nombre_y_leyenda_en_espanol() {
        let sin_texto: Vec<_> = lista(&LmbConfig::default())
            .into_iter()
            .filter(|a| textos::de(&a.id).is_none_or(|t| t.nombre.is_empty() || t.etiqueta.is_empty() || t.leyenda.is_empty()))
            .map(|a| a.id)
            .collect();
        assert!(sin_texto.is_empty(), "{sin_texto:#?}");
        let mut vistos = std::collections::HashSet::new();
        let repetidos: Vec<_> = textos::TEXTOS.iter().filter(|t| !vistos.insert(t.id)).map(|t| t.id).collect();
        assert!(repetidos.is_empty(), "{repetidos:?}");
    }

    #[test]
    fn cada_ajuste_tiene_seccion() {
        let sueltos: Vec<_> = lista(&LmbConfig::default())
            .into_iter()
            .filter(|a| a.apartado == "Otros")
            .map(|a| a.id)
            .collect();
        assert!(sueltos.is_empty(), "{sueltos:?}");
        let mut vistos = std::collections::HashSet::new();
        let repetidos: Vec<_> = secciones::SECCIONES.iter().flat_map(|s| s.2).filter(|id| !vistos.insert(**id)).collect();
        assert!(repetidos.is_empty(), "{repetidos:?}");
    }

    #[test]
    fn avisa_de_lo_que_depende_de_otra_opcion() {
        let mut cfg = LmbConfig::default();
        assert_eq!(ajuste(&cfg, "graphics.upscaler_mode").nota, "");
        cambiar(&mut cfg, "graphics.upscaler", "off").unwrap();
        assert!(!ajuste(&cfg, "graphics.upscaler_mode").nota.is_empty());
        cambiar(&mut cfg, "graphics.fg_multiplier", "2x").unwrap();
        assert!(!ajuste(&cfg, "graphics.fg_multiplier").nota.is_empty());
    }

    #[test]
    fn luz_rebotada_ultra_enciende_y_apaga_las_dos_cosas() {
        let gi = "raw_block.global_illumination_quality";
        let extra = |cfg: &LmbConfig| cfg.document().get("graphics", "rt_gi_ultra").and_then(LmbValue::scalar_text);
        let mut cfg = LmbConfig::default();
        cambiar(&mut cfg, gi, "ultra").unwrap();
        assert_eq!(extra(&cfg).as_deref(), Some("true"));
        cambiar(&mut cfg, gi, "high").unwrap();
        assert_eq!(extra(&cfg).as_deref(), Some("false"));
        assert_eq!(ajuste(&cfg, gi).valor, "high");
        assert!(!lista(&cfg).iter().any(|a| a.id == "graphics.rt_gi_ultra"));
        let cfg = LmbConfig::parse("[graphics]\nrt_gi_ultra = true\n").unwrap();
        assert_eq!(ajuste(&cfg, gi).valor, "ultra");
    }

    #[test]
    fn toda_clave_de_las_secciones_existe_en_el_registro_del_lanzador() {
        // Sin excepciones: lo que el registro no conoce no saldría, y en silencio.
        let conocidas: std::collections::HashSet<String> = REGISTRY
            .iter()
            .map(|d| format!("{}.{}", d.section, d.key))
            .chain(RAW_BLOCK_REGISTRY.iter().map(|d| format!("{BLOQUE}.{}", d.key)))
            .collect();
        let faltan: Vec<_> = secciones::SECCIONES.iter().flat_map(|s| s.2).filter(|id| !conocidas.contains(**id)).collect();
        assert!(faltan.is_empty(), "{faltan:?}");
    }

    #[test]
    fn la_poblacion_se_elige_por_separado_y_al_reiniciar() {
        let mut cfg = LmbConfig::default();
        for id in ["graphics.traffic_density", "graphics.crowd_density"] {
            let a = ajuste(&cfg, id);
            assert_eq!(a.valor, "100");
            assert_eq!(a.defecto, "100");
            assert!(a.reinicia);
            assert_eq!(a.opciones, ["100", "90", "75", "50"]);
            cambiar(&mut cfg, id, "75").unwrap();
            assert_eq!(ajuste(&cfg, id).valor, "75");
        }
    }

    #[test]
    fn las_opciones_de_la_1_2_0_se_ven() {
        let ids: Vec<_> = lista(&LmbConfig::default()).into_iter().map(|a| a.id).collect();
        for id in [
            "graphics.screen_res_textures", "graphics.tree_distance",
            "graphics.rt_quality", "display.menu_fps_limit", "diag.gpu_crash_details", "diag.safe_mode",
        ] {
            assert!(ids.iter().any(|x| x == id), "{id}");
        }
    }

    #[test]
    fn un_escalon_de_rayos_bloquea_los_ajustes_que_manda() {
        let mandados = [
            "raw_block.global_illumination_quality", "graphics.reflection_quality", "raw_block.bvh_quality",
            "raw_block.rt_directional_shadows", "raw_block.rt_local_shadows", "graphics.rt_ultra",
        ];
        let mut cfg = LmbConfig::default();
        for (escalon, bloqueado) in [("custom", false), ("performance", true), ("ultra", true)] {
            cambiar(&mut cfg, "graphics.rt_quality", escalon).unwrap();
            for id in mandados {
                assert_eq!(ajuste(&cfg, id).bloqueado, bloqueado, "{escalon} {id}");
            }
            assert!(!ajuste(&cfg, "graphics.upscaler").bloqueado);
        }
    }

    #[test]
    fn el_diagnostico_sobrevive_a_un_cambio_hecho_por_fuera() {
        let antes = LmbConfig::default();
        let mut mio = antes.clone();
        cambiar(&mut mio, "diag.gpu_crash_details", "on").unwrap();
        let mut disco = antes.clone();
        cambiar(&mut disco, "display.vsync", "on").unwrap();
        mio.rebase_document(&antes, &disco);
        assert_eq!(ajuste(&mio, "diag.gpu_crash_details").valor, "on");
        assert_eq!(ajuste(&mio, "display.vsync").valor, "on");
    }

    #[test]
    fn lo_desconocido_se_rechaza() {
        let mut cfg = LmbConfig::default();
        assert!(cambiar(&mut cfg, "graphics.upscaler", "dlss").is_err());
        assert!(cambiar(&mut cfg, "updates.channel", "stable").is_err());
        assert!(cambiar(&mut cfg, "nada", "1").is_err());
    }
}
