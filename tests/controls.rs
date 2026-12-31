mod common;

use std::sync::Arc;
use tremola_tts::{load_user_stress, EngineChoice, Pack, SynthError, SynthOptions, VOICE_IDS};

fn pack() -> Option<Pack> {
    let dir = common::synth_pack()?;
    Some(Pack::load(&dir).expect("load synthetic pack"))
}

#[test]
fn voices_are_exactly_the_ten_character_ids() {
    let Some(p) = pack() else {
        return;
    };
    let ids: Vec<&str> = p.voices().iter().map(|v| v.id.as_str()).collect();
    assert_eq!(ids, VOICE_IDS.to_vec());
    assert_eq!(p.default_voice_id(), "diktor");
    assert_eq!(p.voices().iter().filter(|v| v.default).count(), 1);
    assert!(p.find_voice("Диктор").is_some());
    assert!(p.find_voice("petrovich").is_some());
    assert!(p.find_voice("nope").is_none());
}

#[test]
fn unknown_voice_is_invalid_and_missing_pack_is_io() {
    let Some(p) = pack() else {
        return;
    };
    let opts = SynthOptions {
        voice: Some("nonexistent".into()),
        ..Default::default()
    };
    match p.synthesize("Привет", &opts) {
        Err(SynthError::Invalid(msg)) => assert!(msg.contains("unknown voice"), "{msg}"),
        other => panic!("unexpected {other:?}"),
    }
    let missing = Pack::load(std::path::Path::new("target/test-tmp/does-not-exist-pack"));
    assert!(missing.is_err());
}

#[test]
fn text_commands_override_voice_and_controls() {
    let Some(p) = pack() else {
        return;
    };
    let base = SynthOptions::default();
    let plain = p.synthesize("Привет", &base).unwrap();
    let cmd = p
        .synthesize("{ Тембр 0 Скорость 9 } Привет", &base)
        .unwrap();
    assert_ne!(plain, cmd);
    let (par, speech) = p.parse_commands("{ Тембр 3 Скорость 7 } Привет");
    assert_eq!((par.timbre, par.speed), (3, 7));
    assert_eq!(speech.trim(), "Привет");
    let (par, _) = p.parse_commands("{ Петрович } Привет");
    assert_eq!(par.timbre, 2);
    let (par, _) = p.parse_commands("{ Диктор } Привет");
    assert_eq!(par.timbre, 1);
    let voice_cmd = p.synthesize("{ Петрович } Привет", &base).unwrap();
    let voice_opt = p
        .synthesize(
            "Привет",
            &SynthOptions {
                voice: Some("petrovich".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(voice_cmd, voice_opt);
}

#[test]
fn controls_change_output_and_rate_scales_duration() {
    let Some(p) = pack() else {
        return;
    };
    let text = "Привет, мир! Проверка управления синтезом.";
    let d = SynthOptions::default();
    let base = p.synthesize(text, &d).unwrap();
    let variants = [
        SynthOptions {
            timbre: 9,
            ..d.clone()
        },
        SynthOptions {
            speed: 0,
            ..d.clone()
        },
        SynthOptions {
            speed: 9,
            ..d.clone()
        },
        SynthOptions {
            pitch: 0,
            ..d.clone()
        },
        SynthOptions {
            pitch: 100,
            ..d.clone()
        },
        SynthOptions {
            volume: 0.3,
            ..d.clone()
        },
        SynthOptions {
            rate: 2.0,
            ..d.clone()
        },
        SynthOptions {
            rate: 0.5,
            ..d.clone()
        },
        SynthOptions {
            voice: Some("gremlin".into()),
            ..d.clone()
        },
    ];
    for o in variants {
        let s = p.synthesize(text, &o).unwrap();
        assert_ne!(s, base, "control did not change output: {o:?}");
    }
    let fast = p
        .synthesize(
            "Привет, мир!",
            &SynthOptions {
                rate: 2.0,
                ..Default::default()
            },
        )
        .unwrap();
    let slow = p
        .synthesize(
            "Привет, мир!",
            &SynthOptions {
                rate: 0.5,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        fast.len() < slow.len(),
        "rate 2.0 {} vs rate 0.5 {}",
        fast.len(),
        slow.len()
    );
    // volume 0 mutes
    let muted = p
        .synthesize(
            "Привет",
            &SynthOptions {
                volume: 0.0,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(muted.iter().all(|&s| s == 0));
}

#[test]
fn user_dictionary_overrides_stress() {
    let Some(p) = pack() else {
        return;
    };
    let text = "привет мир";
    let base = p.synthesize(text, &SynthOptions::default()).unwrap();
    let marked = "/приве+т/\n".replace('/', "");
    // Load from a temporary file under target/test-tmp.
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-tmp/dicts");
    std::fs::create_dir_all(&dir).unwrap();
    let f1 = dir.join("user_marked.tsv");
    std::fs::write(&f1, "при+вет\n").unwrap();
    let map = load_user_stress(&f1).unwrap();
    assert_eq!(map.get("привет"), Some(&0));
    let opts = SynthOptions {
        user_stress: Some(Arc::new(map)),
        ..Default::default()
    };
    let changed = p.synthesize(text, &opts).unwrap();
    assert_ne!(
        base, changed,
        "user dictionary stress override should change PCM ({marked:?})"
    );
    let f2 = dir.join("user_ordinal.tsv");
    std::fs::write(&f2, "привет\t1\nмир\t1\n").unwrap();
    let map2 = load_user_stress(&f2).unwrap();
    assert_eq!(map2.get("привет"), Some(&0));
    assert_eq!(map2.get("мир"), Some(&0));
    // Directory loading merges all dictionaries in sorted order.
    let map_dir = load_user_stress(&dir).unwrap();
    assert_eq!(map_dir.get("привет"), Some(&0));
    assert!(map_dir.get("мир").is_some());
}

#[test]
fn engine_override_allophon_and_builtin() {
    let Some(dir) = common::real_pack() else {
        return;
    };
    let p = Pack::load(&dir).expect("load real pack");
    let text = "Привет, мир!";
    // diktor defaults to ALLOPHON; forcing builtin changes the output.
    let a = p
        .synthesize(
            text,
            &SynthOptions {
                voice: Some("diktor".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let b = p
        .synthesize(
            text,
            &SynthOptions {
                voice: Some("diktor".into()),
                engine: EngineChoice::Builtin,
                ..Default::default()
            },
        )
        .unwrap();
    assert_ne!(a, b);
    // petrovich defaults to builtin; forced ALLOPHON uses the PSOLA path.
    let c = p
        .synthesize(
            text,
            &SynthOptions {
                voice: Some("petrovich".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let d = p
        .synthesize(
            text,
            &SynthOptions {
                voice: Some("petrovich".into()),
                engine: EngineChoice::Allophon,
                ..Default::default()
            },
        )
        .unwrap();
    assert_ne!(c, d);
    assert!(d.len() > 1000);
}
