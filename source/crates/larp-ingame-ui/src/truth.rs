use larp_settings_core::pipeline::{
    EffectivePipeline, FeatureStatus, FeatureTruth, FgBackend, FgMultiplier, FixPatch, LatencyMode,
    PipelineIntent, SystemCaps, Upscaler, resolve_pipeline,
};

use crate::line::Line;
use crate::settings::{IdSet, SettingId, Settings};

/// The startup pipeline the host resolved at boot and the machine it resolved it for.
#[derive(Clone, Debug)]
pub struct PipelineBase {
    pub intent: PipelineIntent,
    pub caps: SystemCaps,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Feature {
    Upscaler,
    FrameGen,
    FrameWarp,
    Hdr,
}

impl Feature {
    pub const ALL: [Feature; 4] = [
        Feature::Upscaler,
        Feature::FrameGen,
        Feature::FrameWarp,
        Feature::Hdr,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Feature::Upscaler => "Upscaler",
            Feature::FrameGen => "Frame Generation",
            Feature::FrameWarp => "Frame Warp",
            Feature::Hdr => "HDR",
        }
    }

    pub fn involves(self) -> &'static [SettingId] {
        match self {
            Feature::Upscaler => &[SettingId::Upscaler],
            Feature::FrameGen => &[SettingId::FrameGen, SettingId::StreamlineFg],
            Feature::FrameWarp => &[SettingId::FrameWarpWithFg, SettingId::FrameWarp],
            Feature::Hdr => &[SettingId::Hdr],
        }
    }

    fn of(self, p: &EffectivePipeline) -> &FeatureTruth {
        match self {
            Feature::Upscaler => &p.upscaler,
            Feature::FrameGen => &p.frame_gen,
            Feature::FrameWarp => &p.frame_warp,
            Feature::Hdr => &p.hdr,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Status {
    #[default]
    Active,
    Off,
    Adjusted(Line<160>),
    Blocked {
        reason: Line<160>,
        fix: Option<(SettingId, u16)>,
    },
    Overridden(Line<64>),
}

impl Status {
    pub fn is_warning(&self) -> bool {
        matches!(self, Status::Adjusted(_) | Status::Blocked { .. })
    }

    pub fn fix(&self) -> Option<(SettingId, u16)> {
        match self {
            Status::Blocked { fix, .. } => *fix,
            _ => None,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Status::Adjusted(reason) | Status::Blocked { reason, .. } => reason.as_str(),
            Status::Overridden(var) => var.as_str(),
            Status::Active | Status::Off => "",
        }
    }
}

/// What the startup pipeline makes of the sheet's values on this machine, one status per feature.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Truth([Status; Feature::ALL.len()]);

impl Truth {
    /// Resolves `s` over the host's boot pipeline; `locked` rows keep the value the host pinned.
    pub fn resolve(s: &Settings, base: &PipelineBase, locked: &IdSet) -> Self {
        let intent = intent(s, base, locked);
        let effective = resolve_pipeline(&intent, &base.caps);
        Self(Feature::ALL.map(|f| status(f.of(&effective), locked)))
    }

    pub fn status(&self, f: Feature) -> &Status {
        &self.0[f as usize]
    }

    pub fn warnings(&self) -> impl Iterator<Item = (Feature, &Status)> {
        Feature::ALL
            .into_iter()
            .map(|f| (f, self.status(f)))
            .filter(|(_, s)| s.is_warning())
    }

    pub fn is_empty(&self) -> bool {
        self.warnings().next().is_none()
    }

    pub fn count(&self) -> u32 {
        self.warnings().count() as u32
    }

    pub fn first(&self) -> Option<(Feature, &Status)> {
        self.warnings().next()
    }

    pub fn first_fix(&self) -> Option<(SettingId, u16)> {
        self.warnings().find_map(|(_, s)| s.fix())
    }

    pub fn involves(&self, id: SettingId) -> bool {
        self.warnings().any(|(f, _)| f.involves().contains(&id))
    }
}

/// The startup intent with every known, unlocked sheet value laid over the host's boot intent.
pub fn intent(s: &Settings, base: &PipelineBase, locked: &IdSet) -> PipelineIntent {
    let mut intent = base.intent.clone();
    let token = |id: SettingId| {
        let v = s.known(id).filter(|_| !locked.contains(id))?;
        id.canon()?.tokens.get(usize::from(v)).copied()
    };
    let flag = |id: SettingId| token(id).map(|t| t == "on");
    if let Some(u) = token(SettingId::Upscaler).and_then(Upscaler::from_token) {
        intent.upscaler = u;
    }
    if let Some(b) = token(SettingId::StreamlineFg).and_then(FgBackend::from_token) {
        intent.fg_backend = b;
    }
    if let Some(m) = token(SettingId::FrameGen).and_then(FgMultiplier::from_token) {
        intent.fg_multiplier = m;
    }
    if let Some(l) = token(SettingId::FrameWarp).and_then(LatencyMode::from_token) {
        intent.latency_mode = l;
    }
    if let Some(on) = flag(SettingId::FrameWarpWithFg) {
        intent.frame_warp_with_fg = on;
    }
    if let Some(on) = flag(SettingId::Hdr) {
        intent.hdr = on;
    }
    if let Some(on) = flag(SettingId::Vsync) {
        intent.vsync = on;
    }
    if let Some(fps) = token(SettingId::Refresh).and_then(|t| t.parse().ok()) {
        intent.frame_rate = fps;
    }
    intent
}

fn status(truth: &FeatureTruth, locked: &IdSet) -> Status {
    match &truth.status {
        FeatureStatus::Active => Status::Active,
        FeatureStatus::Off => Status::Off,
        FeatureStatus::Adjusted { reason } => Status::Adjusted(Line::format(format_args!("{reason}"))),
        FeatureStatus::Blocked { reason, fix } => Status::Blocked {
            reason: Line::format(format_args!("{reason}")),
            fix: fix.and_then(row_fix).filter(|(id, _)| !locked.contains(*id)),
        },
        FeatureStatus::OverriddenByEnv { env_var } => Status::Overridden(Line::format(format_args!("{env_var}"))),
    }
}

/// The sheet edit that carries `patch`, or `None` when no row can express it.
pub fn row_fix(patch: FixPatch) -> Option<(SettingId, u16)> {
    let flag = |on: bool| if on { "on" } else { "off" };
    let (id, token) = match patch {
        FixPatch::SetUpscaler(u) => (SettingId::Upscaler, u.as_str()),
        FixPatch::SetFgBackend(b) => (SettingId::StreamlineFg, b.as_str()),
        FixPatch::SetFgMultiplier(m) => (SettingId::FrameGen, m.as_str()),
        FixPatch::SetLatencyMode(l) => (SettingId::FrameWarp, l.as_str()),
        FixPatch::SetHdr(on) => (SettingId::Hdr, flag(on)),
    };
    let v = id.canon()?.tokens.iter().position(|t| *t == token)?;
    Some((id, u16::try_from(v).ok()?))
}

#[cfg(test)]
mod tests {
    use larp_settings_core::pipeline::apply_fix;

    use super::*;
    use crate::settings::value;
    use crate::showcase::full_caps;

    fn base(caps: SystemCaps) -> PipelineBase {
        PipelineBase { intent: PipelineIntent::default(), caps }
    }

    fn machines() -> [SystemCaps; 3] {
        let full = full_caps();
        [
            full,
            SystemCaps { hdr_capable: false, has_xess_fg_dll: false, ..full },
            SystemCaps { refresh_hz: Some(60), ..full },
        ]
    }

    fn sweep() -> impl Iterator<Item = Settings> {
        let axes: [(SettingId, u16); 6] = [
            (SettingId::Upscaler, 4),
            (SettingId::FrameGen, 4),
            (
                SettingId::StreamlineFg,
                SettingId::StreamlineFg.spec().options.len() as u16,
            ),
            (SettingId::FrameWarp, 2),
            (SettingId::Hdr, 2),
            (SettingId::FrameWarpWithFg, 2),
        ];
        let total: usize = axes.iter().map(|(_, n)| usize::from(*n)).product();
        (0..total).map(move |mut i| {
            let mut s = Settings::defaults();
            for (id, n) in axes {
                s = s.with(id, (i % usize::from(n)) as u16);
                i /= usize::from(n);
            }
            s
        })
    }

    fn intent_text(i: &PipelineIntent) -> String {
        format!("{i:?}")
    }

    #[test]
    fn defaults_resolve_clean_on_a_capable_machine() {
        let truth = Truth::resolve(&Settings::defaults(), &base(full_caps()), &IdSet::default());
        assert!(truth.is_empty(), "{truth:?}");
    }

    #[test]
    fn locked_and_unknown_rows_keep_the_boot_intent() {
        let mut boot = base(full_caps());
        boot.intent.fg_multiplier = FgMultiplier::X4;
        boot.intent.frame_rate = 40;
        let s = Settings::defaults().with(SettingId::FrameGen, value::FG_2X).with_unknown(SettingId::Refresh);
        let locked: IdSet = [SettingId::FrameGen].into_iter().collect();
        let i = intent(&s, &boot, &locked);
        assert_eq!(i.fg_multiplier, FgMultiplier::X4);
        assert_eq!(i.frame_rate, 40);
    }

    #[test]
    fn every_row_fix_lands_the_same_intent_as_the_core_patch() {
        let mut checked = 0usize;
        for caps in machines() {
            let boot = base(caps);
            for s in sweep() {
                let before = intent(&s, &boot, &IdSet::default());
                let effective = resolve_pipeline(&before, &caps);
                for f in Feature::ALL {
                    let FeatureStatus::Blocked { fix: Some(patch), .. } = &f.of(&effective).status else {
                        continue;
                    };
                    let mut want = before.clone();
                    apply_fix(&mut want, patch);
                    let mut after = s;
                    for _ in 0..2 {
                        if intent_text(&intent(&after, &boot, &IdSet::default())) == intent_text(&want) {
                            break;
                        }
                        let (id, v) = row_fix(*patch).unwrap_or_else(|| panic!("{patch:?} has no row on {after:?}"));
                        after = after.with(id, v);
                    }
                    assert_eq!(
                        intent_text(&intent(&after, &boot, &IdSet::default())),
                        intent_text(&want),
                        "{f:?} {patch:?} {caps:?}"
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 500, "{checked}");
    }

    #[test]
    fn the_card_fix_is_the_core_fix_mapped_onto_a_row() {
        let s = Settings::defaults().with(SettingId::Hdr, value::ON);
        let truth = Truth::resolve(&s, &base(machines()[1]), &IdSet::default());
        assert_eq!(truth.first().map(|(f, _)| f), Some(Feature::Hdr));
        assert_eq!(truth.first_fix(), Some((SettingId::Hdr, value::OFF)));
    }
}
