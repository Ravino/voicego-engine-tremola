mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tremola_tts::{EngineChoice, Pack, StreamOutcome, SynthOptions};

fn pack() -> Option<Pack> {
    let dir = common::synth_pack()?;
    Some(Pack::load(&dir).expect("load synthetic pack"))
}

fn collect_stream(
    p: &Pack,
    text: &str,
    opts: &SynthOptions,
    cancel_after: Option<usize>,
) -> (Vec<i16>, StreamOutcome, usize, f64) {
    let cancel = AtomicBool::new(false);
    let mut got: Vec<i16> = Vec::new();
    let mut chunks = 0usize;
    let t0 = Instant::now();
    let mut first_ms = -1.0f64;
    let out = p
        .stream(text, opts, &cancel, |c| {
            if first_ms < 0.0 {
                first_ms = t0.elapsed().as_secs_f64() * 1000.0;
            }
            got.extend_from_slice(c);
            chunks += 1;
            if let Some(limit) = cancel_after {
                if chunks >= limit {
                    return false;
                }
            }
            true
        })
        .expect("stream");
    (got, out, chunks, first_ms)
}

#[test]
fn streaming_chunks_equal_full_render_for_all_chunk_sizes() {
    let Some(p) = pack() else {
        return;
    };
    let text = "Привет, мир! Это проверка потокового синтеза: 123, т.е. hello.";
    let full = p.synthesize(text, &SynthOptions::default()).unwrap();
    assert!(full.len() > 4096, "synthetic output {}", full.len());
    for chunk in [64usize, 256, 1024, 4096] {
        let opts = SynthOptions {
            chunk_samples: chunk,
            ..Default::default()
        };
        let (got, out, _, _) = collect_stream(&p, text, &opts, None);
        assert!(!out.cancelled);
        assert_eq!(out.samples, full.len());
        assert_eq!(out.chunks, full.len().div_ceil(chunk));
        assert_eq!(got, full, "chunk {chunk}");
    }
}

#[test]
fn early_first_chunk_under_50ms_on_long_text() {
    let Some(p) = pack() else {
        return;
    };
    let text = "Привет, мир! Это длинный текст для проверки раннего первого пакета. ".repeat(20);
    let opts = SynthOptions {
        chunk_samples: 256,
        ..Default::default()
    };
    let (got, out, chunks, first_ms) = collect_stream(&p, &text, &opts, None);
    assert!(!out.cancelled && chunks > 10);
    assert!(first_ms <= 50.0, "first callback {first_ms:.3} ms > 50 ms");
    assert_eq!(got.len(), out.samples);
    assert_eq!(got, p.synthesize(&text, &opts).unwrap());
}

#[test]
fn cancel_after_chunks_returns_exact_prefix() {
    let Some(p) = pack() else {
        return;
    };
    let text = "Привет, мир! Проверка отмены потока: 123, т.е. hello world. ".repeat(4);
    let base = SynthOptions {
        chunk_samples: 1024,
        ..Default::default()
    };
    let full = p.synthesize(&text, &base).unwrap();
    for n in [1usize, 2, 3, 5] {
        let (got, out, chunks, _) = collect_stream(&p, &text, &base, Some(n));
        assert!(out.cancelled, "n={n}");
        assert_eq!(out.chunks, n);
        assert_eq!(chunks, n);
        assert_eq!(got.len(), n * 1024);
        assert_eq!(&got[..], &full[..got.len()], "prefix n={n}");
    }
    // Zero audio is possible when the cancel flag is already set.
    let cancel = AtomicBool::new(true);
    let mut chunks = 0usize;
    let out = p
        .stream(&text, &base, &cancel, |_| {
            chunks += 1;
            true
        })
        .unwrap();
    assert!(out.cancelled);
    assert_eq!(out.chunks, 0);
    assert_eq!(out.samples, 0);
    assert_eq!(chunks, 0);
}

#[test]
fn cancel_flag_set_inside_callback_stops_at_chunk_boundary() {
    let Some(p) = pack() else {
        return;
    };
    let text = "Привет, мир! Проверка остановки по флагу. ".repeat(3);
    let opts = SynthOptions {
        chunk_samples: 441,
        ..Default::default()
    };
    let full = p.synthesize(&text, &opts).unwrap();
    for k in [1usize, 2, 3] {
        let cancel = AtomicBool::new(false);
        let mut got: Vec<i16> = Vec::new();
        let mut chunks = 0usize;
        let out = p
            .stream(&text, &opts, &cancel, |c| {
                got.extend_from_slice(c);
                chunks += 1;
                if chunks == k {
                    cancel.store(true, Ordering::Relaxed);
                }
                true
            })
            .unwrap();
        assert!(out.cancelled, "k={k}");
        assert_eq!(chunks, k);
        assert_eq!(got.len(), k * 441);
        assert_eq!(&got[..], &full[..got.len()]);
    }
}

#[test]
fn streaming_equals_full_across_controls_voices_and_paths() {
    let Some(p) = pack() else {
        return;
    };
    let text = "Привет, мир! Команды { Тембр 0 } и числа 42.";
    let mut opts_list = vec![
        SynthOptions::default(),
        SynthOptions {
            timbre: 0,
            ..Default::default()
        },
        SynthOptions {
            timbre: 9,
            speed: 0,
            ..Default::default()
        },
        SynthOptions {
            speed: 9,
            ..Default::default()
        },
        SynthOptions {
            pitch: 0,
            volume: 0.3,
            ..Default::default()
        },
        SynthOptions {
            pitch: 100,
            volume: 1.0,
            ..Default::default()
        },
        SynthOptions {
            rate: 2.0,
            ..Default::default()
        },
        SynthOptions {
            rate: 0.5,
            ..Default::default()
        },
        SynthOptions {
            engine: EngineChoice::Allophon,
            ..Default::default()
        },
    ];
    for v in p.voices() {
        opts_list.push(SynthOptions {
            voice: Some(v.id.clone()),
            ..Default::default()
        });
    }
    for opts in opts_list {
        let full = p.synthesize(text, &opts).unwrap();
        assert!(full.len() > 2000, "opts {opts:?}");
        for chunk in [128usize, 512, 2048] {
            let o = SynthOptions {
                chunk_samples: chunk,
                ..opts.clone()
            };
            let (got, out, _, _) = collect_stream(&p, text, &o, None);
            assert!(!out.cancelled);
            assert_eq!(got, full, "opts {opts:?} chunk {chunk}");
        }
    }
    // Repeated renders are deterministic.
    let o = SynthOptions::default();
    assert_eq!(
        p.synthesize(text, &o).unwrap(),
        p.synthesize(text, &o).unwrap()
    );
}

#[test]
fn real_pack_streaming_voices_and_cancel() {
    let Some(dir) = common::real_pack() else {
        return;
    };
    let p = Pack::load(&dir).expect("load real pack");
    let text = "Привет, мир! Это проверка потокового синтеза речи на длинной фразе, и ещё одно предложение.";
    for v in p.voices() {
        let opts = SynthOptions {
            voice: Some(v.id.clone()),
            chunk_samples: 512,
            ..Default::default()
        };
        let full = p.synthesize(text, &opts).unwrap();
        let (got, out, chunks, first_ms) = collect_stream(&p, text, &opts, None);
        assert!(
            !out.cancelled && chunks > 1,
            "voice {} first_ms={first_ms:.3}",
            v.id
        );
        assert_eq!(got, full, "voice {}", v.id);
        assert!(
            first_ms <= 50.0,
            "voice {} first callback {first_ms:.3} ms",
            v.id
        );
        let (part, o2, _, _) = collect_stream(&p, text, &opts, Some(2));
        assert!(o2.cancelled);
        assert_eq!(&part[..], &full[..part.len()]);
        assert_eq!(part.len(), 1024);
    }
}
