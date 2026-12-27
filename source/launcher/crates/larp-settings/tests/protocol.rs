use ed25519_dalek::{Signer, SigningKey};
use larp_settings::*;
use serde_json::json;
fn manifest() -> Manifest {
    let h = "1".repeat(64);
    serde_json::from_value(json!({
"format":"larp.launcher","major":1,"minor":4,"release":"0.6.0","commit":"fixture","min_launcher":"0.1.0",
"required":["run-v1"],"features":["run-v1"],"binaries":{"x86-64-v3":{"path":"bin/larp.exe","sha256":h}},
"select":"cpu-variant","files":{"bin/larp.exe":h,"bin/settings-schema.json":h,"bin/conflicts.json":h},
"requires":{"always":[],"streamline":[],"skodar":[]},
"paths":{"title_hint":"game-dir.txt","options":"options.ini","game_settings":"data/1234ABCD/settings.ini","bindings":"bindings.ini","controls":"controls.ini","env":"env.ini","ui":"launcher.ini","data":"data","saves":"saves","logs":"logs","cache_default":"cache"},
"launch":{"protocol":"run-v1","cwd":"root","console":"series-x","mutex":"one","channel":0},
"catalog":{"schema":"bin/settings-schema.json","conflicts":"bin/conflicts.json","presets":[],"query":false},
"cache":{"shader_hash":h,"pack":h,"tune":h,"abi":"v1","segments":{}},
"updates":{"channel":"off"},"issues":"https://github.com/larp-more-better/larp-more-better/issues/new","extensions":{"future":[]}
})).unwrap()
}
#[test]
fn duplicate_depth_and_finite() {
    for bad in [
        r#"{"a":1,"\u0061":2}"#,
        r#"{"extensions":{"k":false,"k":true}}"#,
        "1e999",
        "NaN",
        "\u{feff}{}",
        &format!("{}0{}", "[".repeat(33), "]".repeat(33)),
    ] {
        assert!(parse::<Value>(bad.as_bytes()).is_err())
    }
    assert!(parse::<Value>(&vec![b' '; (4 << 20) + 1]).is_err())
}
#[test]
fn traversal() {
    for p in [
        "",
        "/root",
        "bin//exe",
        "bin/../exe",
        "C:/exe",
        "host:file",
        "bin\\a",
        ".. /x",
        "aux.txt",
        "./a",
        "x/",
    ] {
        assert!(!relative(p), "{p}")
    }
}
#[test]
fn signature_negotiation() {
    let mut m = manifest();
    let b = canonical(&m).unwrap();
    assert_eq!(b.last(), Some(&b'\n'));
    let signing = SigningKey::from_bytes(&[9; 32]);
    let sig = signing.sign(&b).to_bytes();
    let pk = signing.verifying_key().to_bytes();
    assert!(Manifest::signed(&b, &sig, &pk, &["run-v1"]).is_ok());
    assert!(Manifest::signed(&b, &sig, &pk, &[]).is_err());
    assert!(Manifest::signed(&b, &[0; 64], &pk, &["run-v1"]).is_err());
    m.major = 2;
    assert!(m.validate(&["run-v1"]).is_err());
    m.major = 1;
    m.requires.skodar.push("missing.dll".into());
    assert!(m.validate(&["run-v1"]).is_err())
}
#[test]
fn unknown_and_type() {
    let mut m = serde_json::to_value(manifest()).unwrap();
    m["launch"]["extra"] = json!(true);
    assert!(parse::<Manifest>(&canonical(&m).unwrap()).is_err());
    let d = Domain::Decimal {
        min: 0.1,
        max: 1.0,
        step: 0.1,
    };
    assert!(d.accepts(&json!(0.3)));
    assert!(!d.accepts(&json!(0.31)));
    assert!(!d.accepts(&json!("0.3")))
}
