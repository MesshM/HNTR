//! `graphics.rt_quality`: un solo ajuste para los que gobiernan el trazado de rayos.
//!
//! El escalón se superpone a lo guardado cada vez que se lee el archivo y nunca se escribe encima:
//! al volver a `custom` reaparecen los valores sueltos que el usuario tenía. Si el usuario cambia a
//! mano uno de los ajustes que fija el escalón, los valores del escalón pasan a ser los suyos y el
//! ajuste vuelve a `custom`.

use crate::toml::{LmbDoc, LmbValue, parse_tolerant_bool};

pub const SECTION: &str = "graphics";
pub const KEY: &str = "rt_quality";
pub const CUSTOM: &str = "custom";

const RAW: &str = "raw_block";
const GI: (&str, &str) = (RAW, "global_illumination_quality");
const GI_ULTRA: (&str, &str) = (SECTION, "rt_gi_ultra");
const FINISH: (&str, &str) = (SECTION, "rt_ultra");

/// Todo lo que fija un escalón, en el orden de [`Tier::values`].
pub const OWNED: [(&str, &str); 8] = [
    GI,
    GI_ULTRA,
    (SECTION, "reflection_quality"),
    (RAW, "bvh_quality"),
    (RAW, "rt_directional_shadows"),
    (RAW, "rt_local_shadows"),
    FINISH,
    (SECTION, "rt_distant_full"),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tier {
    Performance,
    Balanced,
    Quality,
    Ultra,
}

impl Tier {
    pub const ALL: [Self; 4] = [Self::Performance, Self::Balanced, Self::Quality, Self::Ultra];

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        Self::ALL.into_iter().find(|tier| tier.name().eq_ignore_ascii_case(text))
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Performance => "performance",
            Self::Balanced => "balanced",
            Self::Quality => "quality",
            Self::Ultra => "ultra",
        }
    }

    /// Los valores del escalón, en el orden de [`OWNED`]. `Performance` es lo medido en la 1.1.0.
    /// Las sombras del sol con rayos no pasan de «low»: en «medium» desaparece la mancha de sol que
    /// entra por las ventanas. Las de luces tampoco: en otra RX 9000 dieron bloques en interiores con
    /// «medium» y «high» (pruebas de Victory, 16-12-2026).
    /// Las lejanas completas, tampoco: dibujan bloques rectangulares con el sol bajo (29-12-2026).
    pub const fn values(self) -> [&'static str; OWNED.len()] {
        match self {
            Self::Performance => ["medium", "off", "low", "high", "low", "low", "off", "off"],
            Self::Balanced => ["high", "off", "medium", "high", "low", "low", "crisp", "off"],
            Self::Quality => ["high", "off", "high", "ultra", "low", "low", "crisp", "off"],
            Self::Ultra => ["ultra", "on", "ultra", "ultra+", "low", "low", "crisp", "off"],
        }
    }

    fn write(self, doc: &mut LmbDoc) {
        for ((section, key), value) in OWNED.into_iter().zip(self.values()) {
            // `rt_ultra` también admite "off", pero es una lista de textos y no un interruptor.
            let value = match parse_tolerant_bool(value) {
                Some(on) if (section, key) != FINISH => LmbValue::Bool(on),
                _ => LmbValue::from(value),
            };
            doc.set(section, key, value);
        }
    }
}

fn text(doc: &LmbDoc, (section, key): (&str, &str)) -> Option<String> {
    Some(doc.get(section, key)?.scalar_text()?.trim().to_ascii_lowercase())
}

fn is_ultra(quality: &str) -> bool {
    matches!(quality, "ultra" | "3")
}

/// El escalón guardado; ninguno con `custom`, sin la clave o con un valor desconocido.
pub fn tier(doc: &LmbDoc) -> Option<Tier> {
    Tier::parse(&text(doc, (SECTION, KEY))?)
}

/// `doc` tal y como lo usa el motor: con el escalón superpuesto. `raw`, `rr` y `auto` de `rt_ultra`
/// ya no se ofrecen; un archivo que aún los tenga usa `crisp`, que traza lo mismo y sí filtra.
pub fn effective(doc: &LmbDoc) -> LmbDoc {
    let mut out = doc.clone();
    if text(&out, FINISH).is_some_and(|v| matches!(v.as_str(), "raw" | "rr" | "auto")) {
        out.set(FINISH.0, FINISH.1, "crisp");
    }
    if let Some(tier) = tier(doc) {
        tier.write(&mut out);
    }
    out
}

/// Guarda una elección del usuario. Tocar un ajuste del escalón convierte el escalón en `custom`, y
/// la iluminación global «ultra» y `rt_gi_ultra` se mueven juntas.
pub fn set(doc: &mut LmbDoc, section: &str, key: &str, value: Option<LmbValue>) {
    let at = (section, key);
    if OWNED.contains(&at)
        && let Some(tier) = tier(doc)
    {
        tier.write(doc);
        doc.set(SECTION, KEY, CUSTOM);
    }
    match value {
        Some(value) => doc.set(section, key, value),
        None => drop(doc.remove(section, key)),
    }
    let gi = text(doc, GI);
    let allowed = text(doc, GI_ULTRA).as_deref().and_then(parse_tolerant_bool);
    if at == GI
        && let Some(gi) = gi
    {
        if is_ultra(&gi) {
            doc.set(GI_ULTRA.0, GI_ULTRA.1, LmbValue::Bool(true));
        } else if allowed == Some(true) {
            doc.set(GI_ULTRA.0, GI_ULTRA.1, LmbValue::Bool(false));
        }
    } else if at == GI_ULTRA
        && let Some(gi) = gi
    {
        let wanted = if allowed == Some(true) { "ultra" } else { "high" };
        if is_ultra(&gi) != (allowed == Some(true)) {
            doc.set(GI.0, GI.1, wanted);
        }
    }
}

/// Lo que un archivo editado a mano pide a medias sobre la iluminación global, para el registro.
pub fn contradiction(doc: &LmbDoc) -> Option<&'static str> {
    let ultra = is_ultra(&text(doc, GI)?);
    let allowed = text(doc, GI_ULTRA).as_deref().and_then(parse_tolerant_bool).unwrap_or(false);
    match (ultra, allowed) {
        (true, false) => Some("global_illumination_quality = ultra sin rt_gi_ultra: se usa High"),
        (false, true) => Some("rt_gi_ultra con una global_illumination_quality menor: manda la calidad guardada"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{RAW_BLOCK_REGISTRY, REGISTRY};

    fn doc(body: &str) -> LmbDoc {
        LmbDoc::parse(body)
    }

    fn all(doc: &LmbDoc) -> [Option<String>; OWNED.len()] {
        OWNED.map(|at| text(doc, at))
    }

    const MIXED: &str = "[graphics]\nrt_ultra = \"max\"\nrt_gi_ultra = true\nreflection_quality = \"high\"\nvignette = false\n[raw_block]\nbvh_quality = \"low\"\ntree_quality = \"high\"\n";

    #[test]
    fn custom_missing_and_unknown_tiers_change_nothing() {
        for choice in ["", "rt_quality = \"custom\"\n", "rt_quality = \"typo\"\n"] {
            let saved = doc(&MIXED.replacen("[graphics]\n", &format!("[graphics]\n{choice}"), 1));
            assert_eq!(effective(&saved), saved, "{choice}");
        }
        assert_eq!(effective(&LmbDoc::new()), LmbDoc::new());
    }

    #[test]
    fn performance_is_exactly_what_was_measured() {
        let got = effective(&doc("[graphics]\nrt_quality = \"performance\"\n"));
        let want = ["medium", "false", "low", "high", "low", "low", "off", "false"];
        assert_eq!(all(&got).map(Option::unwrap), want.map(str::to_owned));
    }

    #[test]
    fn every_tier_is_accepted_whole_and_never_contradicts_itself() {
        for tier in Tier::ALL {
            let saved = doc(&MIXED.replacen("[graphics]\n", &format!("[graphics]\nrt_quality = \"{}\"\n", tier.name()), 1));
            let got = effective(&saved);
            assert_eq!(contradiction(&got), None, "{tier:?}");
            assert_eq!(text(&got, (RAW, "rt_directional_shadows")).as_deref(), Some("low"), "{tier:?}");
            assert_eq!(text(&got, ("graphics", "vignette")).as_deref(), Some("false"));
            assert_eq!(text(&got, ("raw_block", "tree_quality")).as_deref(), Some("high"));
            for (section, key) in OWNED {
                let token = text(&got, (section, key)).unwrap();
                let ok = if section == RAW {
                    RAW_BLOCK_REGISTRY.iter().any(|raw| raw.key == key && raw.accepts(&token))
                } else {
                    REGISTRY.iter().any(|def| (def.section, def.key) == (section, key) && def.accepts(&token))
                };
                assert!(ok, "{tier:?} {section}.{key} = {token}");
            }
        }
    }

    #[test]
    fn retired_finishes_run_as_crisp_and_the_file_keeps_its_text() {
        for old in ["raw", "rr", "auto"] {
            let saved = doc(&format!("[graphics]\nrt_ultra = \"{old}\"\n"));
            assert_eq!(text(&effective(&saved), FINISH).as_deref(), Some("crisp"));
            assert_eq!(text(&saved, FINISH).as_deref(), Some(old));
        }
        assert_eq!(text(&effective(&doc("[graphics]\nrt_ultra = \"max\"\n")), FINISH).as_deref(), Some("max"));
    }

    #[test]
    fn touching_an_owned_setting_turns_the_tier_into_the_users_own_values() {
        let mut saved = doc("[graphics]\nrt_quality = \"quality\"\nrt_ultra = \"max\"\n");
        set(&mut saved, "graphics", "vignette", Some(LmbValue::Bool(false)));
        assert_eq!(tier(&saved), Some(Tier::Quality), "an unrelated setting keeps the tier");
        let before = all(&effective(&saved));
        set(&mut saved, "graphics", "reflection_quality", Some("low".into()));
        assert_eq!(tier(&saved), None);
        let mut want = before;
        want[2] = Some("low".into());
        assert_eq!(all(&effective(&saved)), want);
    }

    #[test]
    fn ultra_light_and_its_permission_move_together() {
        let mut saved = LmbDoc::new();
        let gi = |doc: &LmbDoc| (text(doc, GI), text(doc, GI_ULTRA));
        let pair = |a: &str, b: &str| (Some(a.to_owned()), Some(b.to_owned()));
        set(&mut saved, GI.0, GI.1, Some("ultra".into()));
        assert_eq!(gi(&saved), pair("ultra", "true"));
        set(&mut saved, GI.0, GI.1, Some("medium".into()));
        assert_eq!(gi(&saved), pair("medium", "false"));
        set(&mut saved, GI_ULTRA.0, GI_ULTRA.1, Some(LmbValue::Bool(true)));
        assert_eq!(gi(&saved), pair("ultra", "true"));
        set(&mut saved, GI_ULTRA.0, GI_ULTRA.1, Some(LmbValue::Bool(false)));
        assert_eq!(gi(&saved), pair("high", "false"));
        let mut unset = LmbDoc::new();
        set(&mut unset, GI_ULTRA.0, GI_ULTRA.1, Some(LmbValue::Bool(true)));
        assert_eq!(gi(&unset), (None, Some("true".to_owned())), "without a saved quality there is nothing to correct");
        assert!(contradiction(&doc("[raw_block]\nglobal_illumination_quality = \"ultra\"\n")).is_some());
        assert_eq!(contradiction(&LmbDoc::new()), None);
    }
}
