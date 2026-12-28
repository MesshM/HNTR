//! Los ajustes salen del registro del motor: no hay ningún interruptor que HNTR no entienda.
use anyhow::{Context, Result, ensure};
use larp_settings::lmb_config::LmbConfig;
use larp_settings_core::{
    registry::{BlockKind, Kind, RAW_BLOCK_REGISTRY, REGISTRY, RawBlockDef, SettingDef, SettingId, Tab},
    toml::{LmbValue, parse_tolerant_bool},
};
use serde::Serialize;
use std::{collections::HashMap, sync::LazyLock};

const BLOQUE: &str = "raw_block";

/// Los textos en español que ya usa el menú del juego.
static TEXTOS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let json: serde_json::Value =
        serde_json::from_str(include_str!("../../../locales/es.json")).expect("locales/es.json");
    json["messages"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect()
});

#[derive(Debug, Serialize)]
pub struct Ajuste {
    pub id: String,
    pub clave: &'static str,
    pub grupo: &'static str,
    pub etiqueta: String,
    pub ayuda: String,
    pub tipo: &'static str,
    pub opciones: Vec<String>,
    pub minimo: i64,
    pub maximo: i64,
    pub paso: i64,
    pub unidad: &'static str,
    pub valor: String,
    pub defecto: String,
}

fn traducido(clave: &str, parte: &str, si_no: &str) -> String {
    TEXTOS.get(&format!("setting.{clave}.{parte}")).cloned().unwrap_or_else(|| si_no.into())
}

/// Sin actualizador propio no hay nada que elegir ahí.
fn oculto(def: &SettingDef) -> bool {
    def.section == "updates"
}

/// El registro nombra perfiles que la biblioteca no sabe aplicar o que son otro con distinto nombre.
fn sin_uso(def: &SettingDef, opcion: &str) -> bool {
    let mut cfg = LmbConfig::default();
    def.id == SettingId::GraphicsPreset
        && (cfg.apply_profile(opcion).is_err()
            || cfg.document().get(def.section, def.key).and_then(LmbValue::scalar_text).as_deref() != Some(opcion))
}

fn grupo(def: &SettingDef) -> &'static str {
    match def.tab {
        _ if def.id == SettingId::RayRegeneration => "experimental",
        Tab::Graphics => "graficos",
        Tab::DisplayHdr => "pantalla",
        Tab::Controls => "controles",
        Tab::OverlayHud => "contador",
        Tab::Experimental => "experimental",
        Tab::PreLaunch => "arranque",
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
        grupo: grupo(def),
        etiqueta: traducido(def.key, "label", def.label),
        ayuda: traducido(def.key, "about", ""),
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
        grupo: "avanzado",
        etiqueta: traducido(def.key, "label", def.label),
        ayuda: traducido(def.key, "about", ""),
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

pub fn lista(cfg: &LmbConfig) -> Vec<Ajuste> {
    let doc = cfg.document();
    REGISTRY
        .iter()
        .filter(|def| !oculto(def))
        .map(|def| de_registro(&doc, def))
        .chain(RAW_BLOCK_REGISTRY.iter().map(|def| de_bloque(&doc, def)))
        .collect()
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
        });
        return Ok(());
    }
    let def = REGISTRY
        .iter()
        .find(|d| d.section == seccion && d.key == clave && !oculto(d))
        .context("Ajuste desconocido")?;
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
    cfg.edit_document(|doc| doc.set(seccion, clave, valor));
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

    #[test]
    fn lo_desconocido_se_rechaza() {
        let mut cfg = LmbConfig::default();
        assert!(cambiar(&mut cfg, "graphics.upscaler", "dlss").is_err());
        assert!(cambiar(&mut cfg, "updates.channel", "stable").is_err());
        assert!(cambiar(&mut cfg, "nada", "1").is_err());
    }
}
