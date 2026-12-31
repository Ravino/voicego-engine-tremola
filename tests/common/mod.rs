#![allow(dead_code)]
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

pub fn synth_pack() -> Option<PathBuf> {
    static PACK: OnceLock<Option<PathBuf>> = OnceLock::new();
    PACK.get_or_init(|| {
        if let Ok(v) = std::env::var("TREMOLA_SYNTHETIC_TEST_PACK") {
            let p = PathBuf::from(v);
            if p.join("pack.json").is_file() {
                return Some(p);
            }
        }
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let local = root.join("build/ci-pack/full");
        if local.join("pack.json").is_file() {
            return Some(local);
        }
        let out = root.join("target/test-tmp/synthetic-pack/full");
        if !out.join("pack.json").is_file() {
            let script = root.join("scripts/make_synthetic_pack.py");
            let status = Command::new("python3")
                .arg("-I")
                .arg(&script)
                .arg(&out)
                .arg("full")
                .status()
                .ok()?;
            if !status.success() {
                return None;
            }
        }
        Some(out)
    })
    .clone()
}

pub fn real_pack() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("TREMOLA_TEST_PACK") {
        let p = PathBuf::from(v);
        if p.join("pack.json").is_file() {
            return Some(p);
        }
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let voices = root.join("voices/full");
    if voices.join("pack.json").is_file() {
        return Some(voices);
    }
    None
}

pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

pub fn samples_fnv(samples: &[i16]) -> u64 {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for s in samples {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    fnv1a64(&bytes)
}

pub fn fnv_wav_pcm(wav: &[u8]) -> Option<(usize, u64)> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let mut off = 12usize;
    while off + 8 <= wav.len() {
        let id = &wav[off..off + 4];
        let len = u32::from_le_bytes(wav[off + 4..off + 8].try_into().ok()?) as usize;
        let data = off + 8;
        if id == b"data" {
            if data + len > wav.len() || len % 2 != 0 {
                return None;
            }
            return Some((len / 2, fnv1a64(&wav[data..data + len])));
        }
        off = data + len + (len & 1);
    }
    None
}
