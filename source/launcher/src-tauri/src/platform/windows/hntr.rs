use crate::config::LaunchOptions;
use std::process::Command;

const PROFILES: &str = include_str!("../../../../src/hntr.json");
const FLAGS: [&str; 7] = [
    "LARP_THIN_ADAPTIVE_SHED",
    "LARP_RT_PREBUILD_MEMO",
    "LARP_PRELOAD_HNTR",
    "LARP_HEAP_DIRECT",
    "LARP_HEAP_DIRECT_SHARDED",
    "LARP_THIN_CAP_16T",
    "LARP_SUBMIT_AHEAD",
];

fn profiles() -> std::collections::BTreeMap<String, String> {
    serde_json::from_str(PROFILES).expect("embedded HNTR presets")
}

// A shortcut selects the initial state. Always launch with the visible switches.
pub(crate) fn select_hntr(options: &mut LaunchOptions, name: &str) {
    let presets = profiles();
    let Some(bits) = presets.get(name) else {
        return;
    };
    let fields = [
        &mut options.hntr_adaptive,
        &mut options.hntr_memo,
        &mut options.hntr_preload,
        &mut options.hntr_direct,
        &mut options.hntr_sharded,
        &mut options.hntr_cap,
        &mut options.hntr_ahead,
    ];
    for (field, bit) in fields.into_iter().zip(bits.bytes()) {
        *field = bit == b'1';
    }
}

pub(crate) fn apply(cmd: &mut Command, o: &LaunchOptions) {
    let enabled = [
        o.hntr_adaptive,
        o.hntr_memo,
        o.hntr_preload,
        o.hntr_direct,
        o.hntr_direct && o.hntr_sharded,
        o.hntr_cap,
        o.hntr_ahead,
    ];
    let bits: String = enabled
        .map(|on| if on { '1' } else { '0' })
        .into_iter()
        .collect();
    let name = profiles()
        .into_iter()
        .find(|(_, mask)| mask == &bits)
        .map(|(name, _)| name)
        .unwrap_or_else(|| format!("CUSTOM{bits}"));
    cmd.env("HNTR_PROFILE", name);
    for (key, on) in FLAGS.into_iter().zip(enabled) {
        // Sharding defaults on, so an explicit zero is needed for unsharded direct writes.
        if key == "LARP_HEAP_DIRECT_SHARDED" && o.hntr_direct && !on {
            cmd.env(key, "0");
        } else if on {
            cmd.env(key, "1");
        } else {
            cmd.env_remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn check(o: &LaunchOptions, expected: &str) {
        let mut cmd = Command::new("fixture");
        apply(&mut cmd, o);
        let env = cmd.get_envs().collect::<std::collections::HashMap<_, _>>();
        assert_eq!(env[std::ffi::OsStr::new("HNTR_PROFILE")].unwrap(), expected);
    }
    #[test]
    fn hntr_preset_and_config_roundtrip() {
        let mut o: LaunchOptions = serde_json::from_str("{}").unwrap();
        check(&o, "AMD");
        assert_eq!(profiles().len(), 8);
        for (name, bits) in profiles() {
            assert_eq!(bits.len(), FLAGS.len());
            select_hntr(&mut o, &name);
            let saved = serde_json::to_string(&o).unwrap();
            check(&serde_json::from_str(&saved).unwrap(), &name);
        }
        select_hntr(&mut o, "VRAM");
        o.hntr_sharded = false;
        check(&o, "CUSTOM0001000");
        let mut cmd = Command::new("fixture");
        apply(&mut cmd, &o);
        assert!(
            cmd.get_envs()
                .any(|(k, v)| k == "LARP_HEAP_DIRECT_SHARDED" && v.unwrap() == "0")
        );
        o.hntr_direct = false;
        check(&o, "CONTROL");
    }
}
