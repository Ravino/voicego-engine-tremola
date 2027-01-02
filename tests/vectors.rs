mod common;

use tremola_tts::{EngineChoice, Pack, SynthOptions};

fn parse_vectors(path: &std::path::Path) -> Vec<(String, SynthOptions, String, usize, u64)> {
    let txt = std::fs::read_to_string(path).expect("read vectors");
    let mut out = Vec::new();
    for line in txt.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 11, "vector columns: {line}");
        let opt_i32 = |s: &str, d: i32| -> i32 {
            if s == "-" || s.is_empty() {
                d
            } else {
                s.parse().unwrap()
            }
        };
        let voice = if cols[1] == "-" {
            None
        } else {
            Some(cols[1].to_string())
        };
        let engine = match cols[6] {
            "allophon" => EngineChoice::Allophon,
            "builtin" => EngineChoice::Builtin,
            _ => EngineChoice::Auto,
        };
        let opts = SynthOptions {
            voice,
            timbre: opt_i32(cols[2], -1),
            speed: opt_i32(cols[3], -1),
            rate: if cols[4] == "-" {
                0.0
            } else {
                cols[4].parse().unwrap()
            },
            pitch: opt_i32(cols[5], -1),
            volume: if cols[7] == "-" || cols[7] == "-1" {
                0.8
            } else {
                cols[7].parse().unwrap()
            },
            engine,
            ..Default::default()
        };
        let text = cols[8].to_string();
        let samples: usize = cols[9].parse().unwrap();
        let hash = u64::from_str_radix(cols[10], 16).unwrap();
        out.push((cols[0].to_string(), opts, text, samples, hash));
    }
    out
}

#[test]
fn synthetic_pack_vectors() {
    let Some(dir) = common::synth_pack() else {
        return;
    };
    let p = Pack::load(&dir).expect("load synthetic pack");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors/synthetic.tsv");
    let vecs = parse_vectors(&path);
    assert!(!vecs.is_empty());
    for (name, opts, text, samples, hash) in vecs {
        let got = p
            .synthesize(&text, &opts)
            .map(|s| (s.len(), common::samples_fnv(&s)))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(got, (samples, hash), "vector {name}");
    }
}

#[test]
fn real_pack_vectors() {
    let Some(dir) = common::real_pack() else {
        return;
    };
    let p = Pack::load(&dir).expect("load real pack");
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors/render_real.tsv");
    if !path.is_file() {
        return;
    }
    let vecs = parse_vectors(&path);
    assert!(vecs.len() >= 20);
    for (name, opts, text, samples, hash) in vecs {
        if name.starts_with("english_") && p.en_front.is_none() {
            continue;
        }
        let got = p
            .synthesize(&text, &opts)
            .map(|s| (s.len(), common::samples_fnv(&s)))
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(got, (samples, hash), "vector {name}");
    }
}
