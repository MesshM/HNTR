//! HNTR: this engine's settings, for HNTR's launcher. `settings` prints one JSON object: the rows WingVIn's own launcher
//! would list, in its groups and sections, with their choices, what each waits for, and what the next start downloads.
//! With `--write` and `--unset` it changes `config.toml` first, in the way the pause menu does.
//!
//! The rules for which rows and choices there are follow `gui/view.rs` and `gui/mod.rs`, which are left out of this
//! build with the rest of the launcher. The words are WingVIn's Spanish, and `hntr_es.po` for what that lacks.
//!
//! Left out: WingVIn's start screen (HNTR never shows it), neural rendering (its model is NVIDIA's), folders, and the key bindings, which the pause menu edits.

use std::collections::HashMap;
use std::process::ExitCode;
use std::sync::OnceLock;

use pengvin_core::config::{Choice, Entry, Shape, Source, en};
use pengvin_core::hud::Level;
use pengvin_game::frame_rate::Interval;
use pengvin_game::resolution::{Fsr4Preset, Output, Upscaler, common_sizes};
use pengvin_gpu::settings::{FrameStart, FsrMotion};
use serde_json::{Value, json};

use crate::graphics_ui;
use crate::pengvin_menu::{config, gpu_caps, shared};
use crate::run::driver::{self, Driver};
use crate::settings::needs::{self, Blocked, Need, Now};
use crate::settings::{self, DiscordIcon, Family, FrameGeneration, RayTracing, Resolved, layout};
use crate::setup;

#[derive(clap::Args)]
pub struct Args {
    /// Write this setting into config.toml. May be given more than once.
    #[arg(long, value_name = "KEY=VALUE")]
    write: Vec<String>,
    /// Take this setting out of config.toml, so that it has its default again.
    #[arg(long, value_name = "KEY")]
    unset: Vec<String>,
    /// Write only into a new config.toml: one that is there stays as it is.
    #[arg(long)]
    if_new: bool,
}

pub fn run(args: &Args) -> ExitCode {
    let said = change(args).and_then(|()| {
        let resolved = settings::resolve(None, None, &[]).map_err(|failure| failure.message().to_owned())?;
        Ok(listed(&resolved))
    });
    match said {
        Ok(list) => {
            println!("{list}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            println!("{}", json!({ "error": why }));
            ExitCode::from(2)
        }
    }
}

fn change(args: &Args) -> Result<(), String> {
    let file = pengvin_core::paths::config_file();
    if args.write.is_empty() && args.unset.is_empty() || args.if_new && file.exists() {
        return Ok(());
    }
    let mut changes: Vec<(&str, Option<toml::Value>)> = args.unset.iter().map(|key| (key.as_str(), None)).collect();
    for pair in &args.write {
        let (key, raw) = pair.split_once('=').ok_or_else(|| format!("{pair}: expected KEY=VALUE"))?;
        changes.push((key, Some(settings::parsed(key, raw)?)));
    }
    let changes: Vec<_> = changes.iter().map(|(key, value)| (*key, value.as_ref())).collect();
    settings::write_all(&file, None, &changes).map_err(|failure| failure.message().to_owned())
}

/// The messages of a `.po` file: every `msgid` with its `msgstr`, each of one or more quoted lines.
fn messages(text: &str) -> HashMap<String, String> {
    fn quoted(line: &str) -> Option<String> {
        serde_json::from_str(line.trim()).ok()
    }
    let mut all = HashMap::new();
    let (mut id, mut own, mut in_own, mut has_context) = (String::new(), String::new(), false, false);
    for line in text.lines().chain([""]) {
        if let Some(rest) = line.strip_prefix("msgctxt ") {
            has_context = !rest.is_empty();
        } else if let Some(rest) = line.strip_prefix("msgid ") {
            (id, in_own) = (quoted(rest).unwrap_or_default(), false);
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            (own, in_own) = (quoted(rest).unwrap_or_default(), true);
        } else if line.starts_with('"') {
            let more = quoted(line).unwrap_or_default();
            if in_own { own.push_str(&more) } else { id.push_str(&more) }
        } else if line.trim().is_empty() {
            if !id.is_empty() && !own.is_empty() && !has_context {
                all.insert(std::mem::take(&mut id), std::mem::take(&mut own));
            }
            (id, own, in_own, has_context) = (String::new(), String::new(), false, false);
        }
    }
    all
}

fn say(text: &str, values: &[(&str, &str)]) -> String {
    static WORDS: OnceLock<HashMap<String, String>> = OnceLock::new();
    let words = WORDS.get_or_init(|| {
        let mut words = messages(include_str!("../../../crates/pengvin-gui/translations/es.po"));
        words.extend(messages(include_str!("hntr_es.po")));
        words
    });
    let said = words.get(text).map_or(text, String::as_str).to_owned();
    values.iter().fold(said, |said, (name, value)| said.replace(&format!("{{{name}}}"), value))
}

fn need(need: Need) -> String {
    let title = |key| say(settings::title(key), &[]);
    match need {
        Need::On(key) => say(en("Needs {setting}"), &[("setting", &title(key))]),
        Need::Off(key) => say(en("Not with {setting}"), &[("setting", &title(key))]),
        Need::Higher(key) => say(en("Needs higher {setting}"), &[("setting", &title(key))]),
        Need::Upscaler(upscaler) => say(en("Needs {setting}"), &[("setting", gpu_caps::name(upscaler))]),
    }
}

/// Whether the launcher has a place for this row now.
fn has_place(resolved: &Resolved, key: &str) -> bool {
    let display = &resolved.settings.display;
    let fsr_gen = display.frame_generation == FrameGeneration::Fsr;
    let mfg = fsr_gen && display.frame_generation_frames.get() >= 3;
    let fsr_motion_on = display.fsr_motion_available() && display.fsr_motion != FsrMotion::Off;
    let fsr_paces = display.fsr_paced || fsr_motion_on || mfg;
    match key {
        // HNTR opens the title and always leaves WingVIn's start screen out.
        "title.splash" => false,
        "game" | "input.key_binds" | "input.mouse_tune" | "title.docked_power" => false,
        key if key.starts_with("paths.") || key.starts_with("display.neural_") => false,
        "display.fsr4_model" => display.upscaler == Upscaler::Fsr4,
        "display.anti_aliasing" => display.upscaler == Upscaler::Off,
        "display.fsr_sharpness" => matches!(display.upscaler, Upscaler::Fsr4 | Upscaler::Fsr3),
        "display.upscaler_quality" => match display.upscaler {
            Upscaler::Off => false,
            Upscaler::Title => display.render_scale.is_none() && resolved.settings.title.menu,
            _ => true,
        },
        "display.frame_generation_frames" | "display.frame_generation_guard" => display.frame_generation != FrameGeneration::Off,
        "display.frame_warp" => display.supports_frame_warp() && resolved.settings.input.keyboard_mouse,
        "display.xefg_async" => display.frame_generation == FrameGeneration::Xefg && resolved.settings.dev.compute_lanes,
        "display.frame_catch_up" => display.frame_generation != FrameGeneration::Off && (!fsr_gen || fsr_paces),
        "display.fsr_graphics_present" => fsr_gen && fsr_paces,
        "display.fsr_paced" => fsr_gen && !mfg && !fsr_motion_on,
        "display.fsr_motion" => display.fsr_motion_available(),
        "display.mfg_lean" | "display.mfg_decisive" => mfg,
        "display.ray_traced_reflections" | "display.ray_traced_lighting" | "display.ray_traced_shadows" => {
            display.ray_tracing == RayTracing::Custom
        }
        "display.perf_hud_corner" | "display.perf_hud_scale" | "display.perf_hud_alpha" => display.perf_hud != Level::Off,
        "display.perf_hud_background" => !matches!(display.perf_hud, Level::Off | Level::Mini),
        "discord.custom_icon" | "discord.custom_small_icon" => resolved.settings.discord.icon == DiscordIcon::Custom,
        _ => true,
    }
}

/// What a setting without a value of its own takes.
fn unset_label(key: &str) -> &'static str {
    match key {
        "display.output" => shared::match_monitor(),
        "display.perf_hud_alpha" => en("Level default"),
        "display.hdr_peak" | "display.hdr_ui_white" | "display.render_scale" => en("Auto"),
        _ => pengvin_core::config::TITLE_DEFAULT,
    }
}

/// The settings shown as percents.
const PERCENT: &[&str] = &[
    "display.perf_hud_alpha", "display.perf_hud_background", "display.perf_hud_scale", "display.hud_scale",
    "input.light_bar_brightness", "input.rumble_strength", "input.trigger_strength",
];

/// Gives an entry the choices WingVIn's launcher gives it on Windows with an AMD card.
fn shape(resolved: &Resolved, entry: &mut Entry, family: Family) {
    // The numbers without a slider are picked from the list the pause menu has for them.
    if matches!(entry.key.as_str(), "display.hdr_peak" | "display.hdr_ui_white" | "display.render_scale" | "display.frame_latency") {
        let options = graphics_ui::menu_options(entry).0.into_iter();
        let options = options.filter_map(|pick| Some(Choice { value: pick.value?, label: pick.label.into() })).collect();
        entry.shape = Shape::Choice { options, open: false };
        return;
    }
    let display = &resolved.settings.display;
    let without = |options: &mut Vec<Choice>, value: toml::Value| options.retain(|option| option.value != value);
    match (entry.key.as_str(), &mut entry.shape) {
        ("display.upscaler", Shape::Choice { options, .. }) => {
            without(options, Choice::new(&Upscaler::Dlss, "").value);
            entry.help = en("Renders lower, then upscales. FSR 4 needs a Radeon RX 6000 or newer.");
        }
        ("display.upscaler_quality", shape) if display.upscaler == Upscaler::Title => {
            *shape = Fsr4Preset::choices(display.upscaler);
            if display.upscaler_quality == Fsr4Preset::UltraPerformance {
                entry.value = Some(Choice::new(&Fsr4Preset::Performance, "").value);
            }
        }
        ("display.frame_generation", Shape::Choice { options, .. }) => {
            let upscales = display.fidelityfx().preset().is_some();
            options.retain(|option| upscales || option.value.as_str() == Some("off"));
            for mode in [FrameGeneration::Lite, FrameGeneration::Full] {
                without(options, Choice::new(&mode, "").value);
            }
            entry.help = if upscales { en("Smoother motion, slightly more latency. Needs an upscaler.") } else { en("Choose FSR or XeSS upscaling.") };
        }
        ("display.frame_generation_frames", shape) => {
            let fsr = display.frame_generation == FrameGeneration::Fsr;
            let labels = ["2×", "3×", "4×", "5×", "6×"];
            let count = if fsr { 4 } else { labels.len() };
            if fsr {
                entry.value = Some(i64::from(display.frame_generation_frames.get()).min(count as i64 + 1).into());
            }
            let options = labels[..count].iter().enumerate().map(|(i, label)| Choice::new(&(i + 2), *label)).collect();
            *shape = Shape::Choice { options, open: false };
            entry.help = if fsr {
                en("Includes the rendered frame. The screen shows at most its refresh rate.")
            } else {
                en("Includes the rendered frame. Limited by the driver and swapchain.")
            };
        }
        ("display.frame_start", Shape::Choice { options, .. }) => {
            without(options, Choice::new(&FrameStart::Reflex, "").value);
            if family != Family::Radv {
                without(options, Choice::new(&FrameStart::AntiLag, "").value);
            }
        }
        ("display.frame_interval", shape) => {
            let mut options = vec![Choice::new(&Interval::Title, pengvin_core::config::TITLE_DEFAULT)];
            let own = display.frame_interval;
            let mut is_listed = own == Interval::Title;
            for (label, ms) in shared::RATES {
                let same = shared::same_interval(own, Interval::Ms(ms));
                is_listed |= same;
                options.push(Choice::new(&if same { own } else { Interval::Ms(shared::written_ms(ms)) }, label));
            }
            if let Interval::Ms(ms) = own
                && !is_listed
            {
                options.push(Choice::new(&own, format!("{} FPS", shared::fps(ms))));
            }
            *shape = Shape::Choice { options, open: false };
        }
        ("display.output", Shape::Choice { options, .. }) => {
            if let Some(aspect) = config::aspect_ratio_value(display.aspect_ratio.row()) {
                *options = common_sizes(aspect)
                    .iter()
                    .rev()
                    .map(|&(w, h)| Choice::new(&Output::Size(w, h), format!("{w} × {h}")))
                    .collect();
            }
        }
        ("display.perf_hud_alpha", shape) => *shape = Shape::Slider { min: 0.1, max: 1.0, step: 0.05 },
        ("display.perf_hud_background", shape) => *shape = Shape::Slider { min: 0.0, max: 1.0, step: 0.05 },
        ("display.perf_hud_scale", shape) => *shape = Shape::Slider { min: 0.5, max: 2.0, step: 0.05 },
        ("discord.icon", Shape::Choice { options, .. }) => without(options, Choice::new(&DiscordIcon::Pengvin, "").value),
        _ => {}
    }
}

/// One row as the launcher reads it. A value goes there and comes back as the TOML it is written as.
fn row(entry: &Entry, own: bool, blocked: Option<String>, picks: Option<Vec<graphics_ui::Pick>>, note: String) -> Option<(usize, usize, Value)> {
    let (place, (section, at)) = layout::find(&entry.key)?;
    if place.ui == layout::Ui::Hidden {
        return None;
    }
    let raw = |value: &toml::Value| value.to_string();
    let number = entry.value.as_ref().and_then(|v| v.as_float().or_else(|| v.as_integer().map(|n| n as f64)));
    let mut value = entry.value.as_ref().map(raw);
    let mut help = if entry.help.is_empty() { String::new() } else { say(entry.help, &[]) };
    if !note.is_empty() {
        help = if help.is_empty() { note } else { format!("{help} {note}") };
    }
    let control = if let Some(picks) = picks {
        // Unset, the preset decides: its label says what that comes to. The preset's own row has no such pick.
        if !own && picks.iter().any(|pick| pick.value.is_none()) {
            value = None;
        }
        let options: Vec<_> = picks
            .iter()
            .map(|pick| json!({ "value": pick.value.as_ref().map(raw), "label": say(&pick.label, &[]) }))
            .collect();
        json!({ "kind": "choice", "options": options })
    } else {
        match &entry.shape {
            Shape::Switch => json!({ "kind": "switch", "on": entry.value == Some(toml::Value::Boolean(true)) }),
            Shape::Slider { min, max, step } => json!({
                "kind": "slider", "min": min, "max": max, "step": step, "number": number,
                "percent": PERCENT.contains(&entry.key.as_str()), "unset": say(unset_label(&entry.key), &[]),
            }),
            Shape::Choice { options, .. } => {
                let mut list: Vec<_> = Vec::new();
                if entry.value.is_none() {
                    list.push(json!({ "value": null, "label": say(unset_label(&entry.key), &[]) }));
                }
                list.extend(options.iter().map(|option| json!({ "value": raw(&option.value), "label": say(&option.label, &[]) })));
                if let Some(value) = &entry.value
                    && !options.iter().any(|option| graphics_ui::same(&option.value, value))
                {
                    list.push(json!({ "value": raw(value), "label": graphics_ui::label(entry, value) }));
                }
                json!({ "kind": "choice", "options": list })
            }
            Shape::Text | Shape::Path => {
                let text = entry.value.as_ref().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned));
                json!({ "kind": "text", "text": text.unwrap_or_default() })
            }
        }
    };
    let mut row = json!({
        "key": entry.key,
        "group": say(place.group, &[]),
        "section": say(place.section, &[]),
        "title": say(&entry.title, &[]),
        "help": help,
        "value": value,
        "own": own,
        "blocked": blocked,
    });
    if let (Some(row), Value::Object(control)) = (row.as_object_mut(), control) {
        row.extend(control);
    }
    let group = layout::GROUPS.iter().position(|group| *group == place.group)?;
    Some((group, section * 1000 + at, row))
}

fn listed(resolved: &Resolved) -> Value {
    let gpus = driver::gpus();
    let driver = Driver::choose(&resolved.settings, &gpus);
    let regeneration = driver.supports_ray_regeneration(&resolved.settings, &gpus);
    let now = Now::of(&resolved.settings, regeneration, false);
    let values = resolved.values();
    let graphics = graphics_ui::rows(resolved, &values);
    let mut rows = Vec::new();
    let mut add = |entry: &Entry, own: bool, picks, note| {
        let blocked = match now.check(&entry.key) {
            Err(Blocked::Card) => return,
            // A slider that only tunes a switch shows once that is on.
            Err(Blocked::Needs(_)) if needs::tunes(&entry.key) => return,
            Err(Blocked::Needs(first)) => Some(need(first)),
            Ok(()) => None,
        };
        rows.extend(row(entry, own, blocked, picks, note));
    };
    for mut entry in values.current.iter().filter(|entry| !entry.key.starts_with("graphics.")).cloned() {
        if entry.diagnostic && layout::find(&entry.key).is_none() || !has_place(resolved, &entry.key) {
            continue;
        }
        shape(resolved, &mut entry, driver.family);
        let own = entry.source == Source::File;
        add(&entry, own, None, String::new());
    }
    for own in &graphics {
        add(&own.entry, own.here, Some(own.options_in(&say).0), own.source_note_in(&say));
    }
    rows.sort_by_key(|(group, at, _)| (*group, *at));
    let rows: Vec<_> = rows.into_iter().map(|(_, _, row)| row).collect();
    let downloads: Vec<_> = setup::pending(&resolved.settings)
        .into_iter()
        .filter(|step| *step != setup::Step::Dlssnr)
        .map(|step| say(step.title(), &[]))
        .collect();
    json!({ "rows": rows, "downloads": downloads })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_join_their_lines_and_leave_out_those_with_a_context() {
        let text = "msgctxt \"name\"\nmsgid \"A\"\nmsgstr \"no\"\n\n#: here\nmsgid \"\"\n\"One \"\n\"two\"\nmsgstr \"\"\n\"Uno \"\n\"\\\"dos\\\"\"\n\nmsgid \"Empty\"\nmsgstr \"\"\n";
        let all = messages(text);
        assert_eq!(all.len(), 1);
        assert_eq!(all["One two"], "Uno \"dos\"");
    }

    #[test]
    fn every_value_offered_can_be_written() {
        let resolved = settings::resolve_run(std::path::Path::new("/none/config.toml"), None).unwrap();
        let list = listed(&resolved);
        let rows = list["rows"].as_array().unwrap();
        assert!(rows.iter().any(|row| row["key"] == "display.frame_generation"));
        for row in rows {
            let key = row["key"].as_str().unwrap();
            for option in row["options"].as_array().into_iter().flatten() {
                if let Some(raw) = option["value"].as_str() {
                    settings::parsed(key, raw).unwrap_or_else(|why| panic!("{key} = {raw}: {why}"));
                }
            }
        }
    }
}
