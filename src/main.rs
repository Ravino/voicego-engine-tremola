//! tremola-tts command line interface.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use tremola_tts::{
    load_user_stress, EngineChoice, Pack, StreamOutcome, SynthOptions, ENGINE_FORMAT,
};

fn usage() -> ! {
    eprintln!(
        "usage:
  tremola-tts say --pack DIR --text TEXT | --text-file FILE [--out FILE.wav] [--voice ID]
                  [--timbre N] [--speed N] [--rate R] [--pitch N] [--tuning N]
                  [--volume V] [--dict FILE] [--engine auto|allophon|builtin]
                  [--chunk N] [--chunk-ms MS] [--cancel-after-chunks N] [--stream]
  tremola-tts render --pack DIR --text TEXT | --text-file FILE --out FILE.wav
                  [--voice ID] [--timbre N] [--speed N] [--rate R] [--pitch N]
                  [--tuning N] [--volume V] [--dict FILE] [--engine ...]
                  [--raw-out FILE.raw] [--internal-out FILE.bin] [--stream] [--chunk N]
  tremola-tts stream --pack DIR --text TEXT | --text-file FILE [--out FILE.wav]
                  [--raw-out FILE.raw] [--chunk N] [--chunk-ms MS] [--cancel-after-chunks N]
                  [--voice ID] [--timbre N] [--speed N] [--rate R] [--pitch N]
                  [--tuning N] [--volume V] [--dict FILE] [--engine ...]
  tremola-tts cancel --pack DIR --text TEXT | --text-file FILE [--cancel-after-chunks N]
                  [--out FILE.wav] [same controls]
  tremola-tts list voices --pack DIR [--json]
  tremola-tts bench --pack DIR [--text TEXT] [--iterations N] [--voice ID] [--json]
                  [same controls]
  tremola-tts info --pack DIR [--presets]

--chunk N sets the callback chunk in samples; --chunk-ms MS selects round(MS*22.05) samples
(default 1102 = 50 ms). --cancel-after-chunks N stops after N emitted chunks."
    );
    std::process::exit(0);
}

struct Args {
    pack: Option<PathBuf>,
    text: Option<String>,
    text_file: Option<PathBuf>,
    out: Option<PathBuf>,
    raw_out: Option<PathBuf>,
    internal_out: Option<PathBuf>,
    dict: Option<PathBuf>,
    voice: Option<String>,
    timbre: i32,
    speed: i32,
    rate: f32,
    pitch: i32,
    tuning: i32,
    volume: f32,
    engine: EngineChoice,
    chunk: Option<usize>,
    chunk_ms: Option<f64>,
    cancel_after: Option<usize>,
    stream_flag: bool,
    presets: bool,
    json: bool,
    iterations: usize,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            pack: None,
            text: None,
            text_file: None,
            out: None,
            raw_out: None,
            internal_out: None,
            dict: None,
            voice: None,
            timbre: -1,
            speed: -1,
            rate: 0.0,
            pitch: -1,
            tuning: 1000,
            volume: 0.8,
            engine: EngineChoice::Auto,
            chunk: None,
            chunk_ms: None,
            cancel_after: None,
            stream_flag: false,
            presets: false,
            json: false,
            iterations: 20,
        }
    }
}

fn parse_engine(s: &str) -> Result<EngineChoice, String> {
    match s.to_lowercase().as_str() {
        "" | "auto" => Ok(EngineChoice::Auto),
        "allophon" | "allophone" | "psola" => Ok(EngineChoice::Allophon),
        "builtin" | "waveform" | "bank" => Ok(EngineChoice::Builtin),
        other => Err(format!(
            "unknown engine '{other}' (use auto, allophon or builtin)"
        )),
    }
}

fn parse_args(args: &[String]) -> Result<(String, Args), String> {
    if args.is_empty() {
        usage();
    }
    let cmd = args[0].clone();
    let mut out = Args::default();
    if let Ok(v) = std::env::var("TREMOLA_PACK_DIR") {
        if !v.is_empty() {
            out.pack = Some(PathBuf::from(v));
        }
    }
    let mut i = 1usize;
    let mut positional: Vec<String> = Vec::new();
    while i < args.len() {
        let a = &args[i];
        let mut need = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("missing value for {}", args[*i - 1]))
        };
        match a.as_str() {
            "--pack" => out.pack = Some(PathBuf::from(need(&mut i)?)),
            "--text" => out.text = Some(need(&mut i)?),
            "--text-file" => out.text_file = Some(PathBuf::from(need(&mut i)?)),
            "--out" | "-o" => out.out = Some(PathBuf::from(need(&mut i)?)),
            "--raw-out" => out.raw_out = Some(PathBuf::from(need(&mut i)?)),
            "--internal-out" => out.internal_out = Some(PathBuf::from(need(&mut i)?)),
            "--dict" => out.dict = Some(PathBuf::from(need(&mut i)?)),
            "--voice" => out.voice = Some(need(&mut i)?),
            "--timbre" => {
                out.timbre = need(&mut i)?
                    .parse()
                    .map_err(|_| "invalid --timbre".to_string())?
            }
            "--speed" => {
                out.speed = need(&mut i)?
                    .parse()
                    .map_err(|_| "invalid --speed".to_string())?
            }
            "--rate" => {
                out.rate = need(&mut i)?
                    .parse()
                    .map_err(|_| "invalid --rate".to_string())?
            }
            "--pitch" => {
                out.pitch = need(&mut i)?
                    .parse()
                    .map_err(|_| "invalid --pitch".to_string())?
            }
            "--tuning" => {
                out.tuning = need(&mut i)?
                    .parse()
                    .map_err(|_| "invalid --tuning".to_string())?
            }
            "--volume" => {
                out.volume = need(&mut i)?
                    .parse()
                    .map_err(|_| "invalid --volume".to_string())?
            }
            "--engine" => out.engine = parse_engine(&need(&mut i)?)?,
            "--chunk" => {
                out.chunk = Some(
                    need(&mut i)?
                        .parse()
                        .map_err(|_| "invalid --chunk".to_string())?,
                )
            }
            "--chunk-ms" => {
                out.chunk_ms = Some(
                    need(&mut i)?
                        .parse()
                        .map_err(|_| "invalid --chunk-ms".to_string())?,
                )
            }
            "--cancel-after-chunks" => {
                out.cancel_after = Some(
                    need(&mut i)?
                        .parse()
                        .map_err(|_| "invalid --cancel-after-chunks".to_string())?,
                )
            }
            "--stream" => out.stream_flag = true,
            "--presets" => out.presets = true,
            "--json" => out.json = true,
            "--iterations" => {
                out.iterations = need(&mut i)?
                    .parse()
                    .map_err(|_| "invalid --iterations".to_string())?
            }
            "--help" | "-h" => usage(),
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            s => positional.push(s.to_string()),
        }
        i += 1;
    }
    if cmd == "list" && !positional.is_empty() {
        return Ok((format!("list {}", positional.join(" ")), out));
    }
    Ok((cmd, out))
}

fn load_pack(args: &Args) -> Result<Pack, String> {
    let dir = args
        .pack
        .clone()
        .ok_or_else(|| "missing --pack DIR (or TREMOLA_PACK_DIR)".to_string())?;
    Pack::load(&dir)
}

fn resolve_text(args: &Args) -> Result<String, String> {
    if let Some(t) = &args.text {
        return Ok(t.clone());
    }
    if let Some(f) = &args.text_file {
        return fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()));
    }
    Err("missing --text or --text-file".into())
}

fn build_options(args: &Args) -> Result<SynthOptions, String> {
    let mut opts = SynthOptions {
        voice: args.voice.clone(),
        timbre: args.timbre,
        speed: args.speed,
        rate: args.rate,
        tuning: args.tuning,
        pitch: args.pitch,
        volume: args.volume,
        engine: args.engine,
        ..Default::default()
    };
    if let Some(c) = args.chunk {
        opts.chunk_samples = c;
    }
    if let Some(ms) = args.chunk_ms {
        if !ms.is_finite() || ms <= 0.0 {
            return Err("--chunk-ms must be positive".into());
        }
        opts.chunk_samples = ((ms * 22050.0 / 1000.0).round() as usize).max(64);
    }
    if let Some(p) = &args.dict {
        let map = load_user_stress(p).map_err(|e| format!("dictionary: {e}"))?;
        opts.user_stress = Some(std::sync::Arc::new(map));
    }
    Ok(opts)
}

fn wav_bytes(sr: u32, samples: &[i16]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut h = Vec::with_capacity(44 + samples.len() * 2);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + data_len).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes());
    h.extend_from_slice(&sr.to_le_bytes());
    h.extend_from_slice(&(sr * 2).to_le_bytes());
    h.extend_from_slice(&2u16.to_le_bytes());
    h.extend_from_slice(&16u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        h.extend_from_slice(&s.to_le_bytes());
    }
    h
}

fn write_pcm_files(args: &Args, sr: u32, samples: &[i16]) -> Result<(), String> {
    if let Some(out) = &args.out {
        tremola_tts::write_wav(out, sr, samples).map_err(|e| format!("wav: {e}"))?;
    }
    if let Some(raw) = &args.raw_out {
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for &s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        fs::write(raw, bytes).map_err(|e| format!("{}: {e}", raw.display()))?;
    }
    Ok(())
}

fn stream_run(
    pack: &Pack,
    text: &str,
    opts: &SynthOptions,
    cancel_after: Option<usize>,
) -> Result<(Vec<i16>, StreamOutcome, f64, f64), String> {
    let sr = pack.manifest.sample_rate;
    let cancel = AtomicBool::new(false);
    let mut samples: Vec<i16> = Vec::new();
    let mut chunks = 0usize;
    let t0 = Instant::now();
    let mut first_ms: Option<f64> = None;
    let outcome = pack
        .stream(text, opts, &cancel, |chunk| {
            if first_ms.is_none() {
                first_ms = Some(t0.elapsed().as_secs_f64() * 1000.0);
            }
            samples.extend_from_slice(chunk);
            chunks += 1;
            if let Some(limit) = cancel_after {
                if chunks >= limit {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    return false;
                }
            }
            true
        })
        .map_err(|e| e.to_string())?;
    let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let _ = sr;
    Ok((samples, outcome, first_ms.unwrap_or(-1.0), total_ms))
}

fn cmd_say(args: &Args, streaming: bool) -> Result<(), String> {
    let text = resolve_text(args)?;
    let opts = build_options(args)?;
    let pack = load_pack(args)?;
    let sr = pack.manifest.sample_rate;
    let (samples, outcome, first_ms, total_ms) = if streaming {
        stream_run(&pack, &text, &opts, args.cancel_after)?
    } else {
        let t0 = Instant::now();
        let s = pack.synthesize(&text, &opts).map_err(|e| e.to_string())?;
        let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let n = s.len();
        (
            s,
            StreamOutcome {
                chunks: 1,
                samples: n,
                cancelled: false,
            },
            -1.0,
            total_ms,
        )
    };
    if args.out.is_some() || args.raw_out.is_some() {
        write_pcm_files(args, sr, &samples)?;
    } else {
        let wav = wav_bytes(sr, &samples);
        std::io::stdout()
            .write_all(&wav)
            .map_err(|e| e.to_string())?;
    }
    let audio_ms = samples.len() as f64 * 1000.0 / sr as f64;
    let rtf = if total_ms > 0.0 {
        audio_ms / total_ms
    } else {
        0.0
    };
    eprintln!(
        "voice={} samples={} chunks={} audio_ms={:.1} synth_ms={:.3} rtf={:.1} first_chunk_ms={:.3} cancelled={}",
        opts.voice.as_deref().unwrap_or("default"), samples.len(), outcome.chunks,
        audio_ms, total_ms, rtf, first_ms, outcome.cancelled
    );
    Ok(())
}

fn cmd_render(args: &Args) -> Result<(), String> {
    let text = resolve_text(args)?;
    let opts = build_options(args)?;
    let pack = load_pack(args)?;
    let sr = pack.manifest.sample_rate;
    let out = args
        .out
        .clone()
        .ok_or_else(|| "render requires --out FILE.wav".to_string())?;
    let (samples, first_ms, total_ms) = if args.stream_flag || args.cancel_after.is_some() {
        let (s, _o, f, t) = stream_run(&pack, &text, &opts, args.cancel_after)?;
        (s, f, t)
    } else {
        let t0 = Instant::now();
        let s = pack.synthesize(&text, &opts).map_err(|e| e.to_string())?;
        (s, -1.0, t0.elapsed().as_secs_f64() * 1000.0)
    };
    tremola_tts::write_wav(&out, sr, &samples).map_err(|e| format!("wav: {e}"))?;
    if let Some(raw) = &args.raw_out {
        let raw_bytes = pack
            .synthesize_raw(&text, &opts)
            .map_err(|e| e.to_string())?;
        fs::write(raw, &raw_bytes).map_err(|e| format!("{}: {e}", raw.display()))?;
    }
    if let Some(internal) = &args.internal_out {
        let bytes = pack
            .synthesize_internal(&text, &opts)
            .map_err(|e| e.to_string())?;
        fs::write(internal, &bytes).map_err(|e| format!("{}: {e}", internal.display()))?;
    }
    let audio_ms = samples.len() as f64 * 1000.0 / sr as f64;
    let rtf = if total_ms > 0.0 {
        audio_ms / total_ms
    } else {
        0.0
    };
    eprintln!(
        "wrote {} ({} samples, {:.2} s, synth_ms={:.3} rtf={:.1} first_chunk_ms={:.3})",
        out.display(),
        samples.len(),
        audio_ms / 1000.0,
        total_ms,
        rtf,
        first_ms
    );
    Ok(())
}

fn cmd_stream(args: &Args) -> Result<(), String> {
    let text = resolve_text(args)?;
    let opts = build_options(args)?;
    let pack = load_pack(args)?;
    let sr = pack.manifest.sample_rate;
    let (samples, outcome, first_ms, total_ms) =
        stream_run(&pack, &text, &opts, args.cancel_after)?;
    if args.out.is_some() || args.raw_out.is_some() {
        write_pcm_files(args, sr, &samples)?;
    }
    let audio_ms = samples.len() as f64 * 1000.0 / sr as f64;
    let rtf = if total_ms > 0.0 {
        audio_ms / total_ms
    } else {
        0.0
    };
    println!(
        "chunks={} samples={} audio_ms={:.1} synth_ms={:.3} rtf={:.1} first_chunk_ms={:.3} cancelled={}",
        outcome.chunks, outcome.samples, audio_ms, total_ms, rtf, first_ms, outcome.cancelled
    );
    Ok(())
}

fn cmd_list(args: &Args, what: &str) -> Result<(), String> {
    let pack = load_pack(args)?;
    match what {
        "voices" => {
            if args.json {
                let mut s = String::from("[");
                for (i, v) in pack.voices().iter().enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    let name = v.name.replace('\\', "\\\\").replace('"', "\\\"");
                    let engine = v.engine.clone().unwrap_or_default();
                    s.push_str(&format!(
                        "{{\"id\":\"{}\",\"name\":\"{}\",\"engine\":\"{}\",\"default\":{}}}",
                        v.id, name, engine, v.default
                    ));
                }
                s.push(']');
                println!("{s}");
            } else {
                for v in pack.voices() {
                    println!(
                        "{}\t{}\t{}\t{}",
                        v.id,
                        v.name,
                        v.engine.as_deref().unwrap_or("-"),
                        if v.default { "default" } else { "" }
                    );
                }
            }
            Ok(())
        }
        other => Err(format!("unknown list target '{other}' (use: list voices)")),
    }
}

fn cmd_info(args: &Args) -> Result<(), String> {
    let pack = load_pack(args)?;
    println!(
        "pack: {} ({}) {}",
        pack.pack.id, pack.pack.name, pack.pack.format
    );
    println!("engine format: {}", ENGINE_FORMAT);
    println!(
        "sample rate: {} Hz, channels: {}",
        pack.manifest.sample_rate, pack.manifest.channels
    );
    println!(
        "units: {} (canonical groups: {})",
        pack.unit_count,
        pack.canonical.len()
    );
    println!("stress dictionary entries: {}", pack.stress.len());
    println!("voices: {}", pack.voices().len());
    if let Some(e) = &pack.engine {
        println!(
            "presets: {} pitch_table: {} fill_table: {}",
            e.presets.len(),
            e.allophon.pitch_table.len(),
            e.allophon.fill_table.len()
        );
    }
    if args.presets {
        for v in pack.voices() {
            let p = pack.preset_for_voice(v);
            println!(
                "  {:<9} {:<10} engine={} timbre={} speed={} default={}",
                v.id,
                v.name,
                p.map(|p| p.engine.as_str())
                    .or(v.engine.as_deref())
                    .unwrap_or("-"),
                p.map(|p| p.allophon_timbre_override.unwrap_or(p.timbre))
                    .or(v.timbre)
                    .unwrap_or(-1),
                p.map(|p| p.speed).or(v.speed).unwrap_or(-1),
                v.default || v.id == pack.default_voice_id()
            );
        }
    }
    Ok(())
}

fn cmd_bench(args: &Args) -> Result<(), String> {
    let text = if args.text.is_some() || args.text_file.is_some() {
        resolve_text(args)?
    } else {
        "Привет, мир! Это проверка потокового синтеза речи на длинной фразе, и ещё одно предложение для оценки скорости.".to_string()
    };
    let opts = build_options(args)?;
    let dir = args
        .pack
        .clone()
        .ok_or_else(|| "missing --pack DIR".to_string())?;
    let t_load = Instant::now();
    let pack = Pack::load(&dir).map_err(|e| e.to_string())?;
    let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
    let sr = pack.manifest.sample_rate;
    // Warm-up then timed iterations through the streaming path.
    let cancel = AtomicBool::new(false);
    let mut first_ms = -1.0f64;
    let mut samples_total = 0usize;
    let mut elapsed_ms = 0.0f64;
    let iterations = args.iterations.max(1);
    for it in 0..iterations {
        let mut n = 0usize;
        let t0 = Instant::now();
        let mut first = None;
        let outcome = pack
            .stream(&text, &opts, &cancel, |c| {
                if first.is_none() {
                    first = Some(t0.elapsed().as_secs_f64() * 1000.0);
                }
                n += c.len();
                true
            })
            .map_err(|e| e.to_string())?;
        if outcome.cancelled {
            return Err("unexpected cancellation in bench".into());
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if it == 0 {
            first_ms = first.unwrap_or(-1.0);
            samples_total = n;
            elapsed_ms = ms;
        } else {
            elapsed_ms += ms;
            samples_total = n;
        }
    }
    let avg_ms = elapsed_ms / iterations as f64;
    let audio_ms = samples_total as f64 * 1000.0 / sr as f64;
    let rtf = if avg_ms > 0.0 { audio_ms / avg_ms } else { 0.0 };
    if args.json {
        println!("{{\"pack_load_ms\":{:.3},\"iterations\":{},\"samples\":{},\"audio_ms\":{:.1},\"synth_ms\":{:.4},\"rtf\":{:.1},\"first_chunk_ms\":{:.3}}}",
            load_ms, iterations, samples_total, audio_ms, avg_ms, rtf, first_ms);
    } else {
        println!("pack_load_ms={:.3} iterations={} samples={} audio_ms={:.1} synth_ms={:.4} rtf={:.1} first_chunk_ms={:.3}",
            load_ms, iterations, samples_total, audio_ms, avg_ms, rtf, first_ms);
    }
    Ok(())
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let (cmd, args) = match parse_args(&raw) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("tremola-tts: {e}");
            std::process::exit(2);
        }
    };
    let res = match cmd.as_str() {
        "say" => cmd_say(&args, args.stream_flag || args.cancel_after.is_some()),
        "render" => cmd_render(&args),
        "stream" => cmd_stream(&args),
        "cancel" => {
            let mut a = args;
            if a.cancel_after.is_none() {
                a.cancel_after = Some(1);
            }
            cmd_stream(&a)
        }
        s if s == "list voices" || s == "list-voices" || s == "voices" => cmd_list(&args, "voices"),
        "info" => cmd_info(&args),
        "bench" => cmd_bench(&args),
        other => Err(format!("unknown command '{other}' (try --help)")),
    };
    if let Err(e) = res {
        eprintln!("tremola-tts: {e}");
        std::process::exit(1);
    }
}

#[allow(dead_code)]
fn _unused(_: &Path) -> PathBuf {
    PathBuf::new()
}
