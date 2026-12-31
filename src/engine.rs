//! Clean-room implementation of the Tremola ALLOPHON/frontend engine.
//! Implements the PSOLA grain selector, pitch-mark handling, click filter,
//! built-in engine output-stage resampler/low-pass, and preset/command mapping.
//! Only format facts and user-extracted data are used.

use crate::builtin::BuiltinFile;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
pub struct EngineFile {
    pub format: String,
    pub allophon: AllophonTables,
    pub presets: Vec<Preset>,
    pub phone_groups: HashMap<String, PhoneGroup>,
    #[serde(default)]
    pub builtin: Option<BuiltinFile>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AllophonTables {
    pub fill_table: Vec<u8>,
    pub pitch_table: Vec<i32>,
    pub timbre_index_offset: i32,
    pub speed_base: i32,
    pub speed_divisor: i32,
    pub resample_increment: i32,
    pub resample_modulus: i32,
    pub click_threshold: i32,
    pub prd_dedup_min_interval: i32,
    pub tail_0x7f_bytes: usize,
    pub clause_pause_internal_bytes: usize,
    pub clause_pause_value: u8,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Preset {
    pub index: usize,
    pub name_ru: String,
    pub aliases: Vec<String>,
    pub timbre: i32,
    pub speed: i32,
    pub engine: String,
    pub allophon_timbre_override: Option<i32>,
    pub class_bits: HashMap<String, i32>,
    #[serde(default)]
    pub detune_a: Option<i32>,
    #[serde(default)]
    pub detune_b: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PhoneGroup {
    pub unit: String,
    pub variants: Vec<String>,
    pub a: i32,
    pub p1: Option<i32>,
    pub p2: Option<i32>,
    pub vowel: bool,
    pub post_unit: Option<String>,
    pub post_a: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct Params {
    pub timbre: i32,
    pub speed: i32,
    pub tuning: i32,
    pub reverb: i32,
    pub noise: i32,
    pub class_bits: [i32; 3],
    pub forced_engine: Option<String>,
    pub det_a: i32,
    pub det_b: i32,
    /// Continuous rate multiplier (1.0 normal); None uses the speed grid.
    pub rate: Option<f32>,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            timbre: 1,
            speed: 5,
            tuning: 1000,
            reverb: 0,
            noise: 0,
            class_bits: [0, 0, 0],
            forced_engine: None,
            det_a: 300,
            det_b: 299,
            rate: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Record {
    pub unit: String,
    pub a: i32,
    pub p1: Option<i32>,
    pub p2: Option<i32>,
}

impl Record {
    pub fn is_vowel(&self) -> bool {
        self.unit
            .as_bytes()
            .first()
            .map(|b| *b >= b'8')
            .unwrap_or(false)
    }
}

pub fn trunc_div(a: i32, b: i32) -> i32 {
    if b == 0 {
        return 0;
    }
    a / b
}

/// Exact synthetic ALLOPHON unit renderer. `payload` is the SSS payload
/// (8-bit unsigned PCM centered at 0x80, header stripped); `marks` are PRD
/// pitch marks. `rec7` is the scaled duration parameter.
pub fn render_allophon_record(
    payload: &[u8],
    marks_in: &[u16],
    fill: &[u8],
    rec7: i32,
    p1: i32,
    p2: i32,
    is_vowel: bool,
    dedup_min: i32,
) -> Vec<u8> {
    let len = payload.len();
    // Fallback path (no marks / zero pitch parameter).
    if marks_in.is_empty() || p1 <= 0 || p2 <= 0 || len == 0 {
        let fac = if is_vowel { 100 } else { rec7.clamp(0, 100) };
        let n = (len as i64 * fac as i64 / 100) as usize;
        return payload[..n.min(len)].to_vec();
    }
    // Buffer includes the 5-byte SSS header; PRD marks are relative to payload
    // start so position 5 is the first sample and header is prepended.
    let mut buf = vec![0u8; 5];
    buf.extend_from_slice(payload);
    let mut marks: Vec<i32> = marks_in.iter().map(|&m| m as i32).collect();
    let mut count = marks.len() as i32 - 1;
    marks.push(0); // sentinel
                   // Remove pitch marks closer than the minimum interval (0x1e samples).
                   // Original loop increments cx after every iteration, including after a
                   // removal (so the shifted-in neighbour at the same index is not checked
                   // again).  On runs of 1-sample marks near the payload end this leaves two
                   // marks where a naive dedup leaves one; e.g. unit 510101 in `два` needs
                   // the original's count=6 for byte-exact output.
    let mut cx = 0i32;
    while cx < count {
        if marks[(cx + 1) as usize] - marks[cx as usize] < dedup_min {
            let mut si = cx;
            while si < count {
                marks[si as usize] = marks[(si + 1) as usize];
                si += 1;
            }
            marks[count as usize] = 0;
            count -= 1;
            if count < 0 {
                count = 0;
            }
        }
        cx += 1;
    }
    let di = if count != 0 {
        marks[count as usize] - marks[0]
    } else {
        len as i32
    };
    let l = if is_vowel {
        rec7 * 1000 / 96
    } else {
        di * rec7 / 100
    };
    let rate1 = (1_000_000 / p1) / 96;
    let rate2 = (1_000_000 / p2) / 96;
    let denom = rate1 + rate2;
    let mut n = (2 * l + denom - 1) / denom;
    if n < 2 {
        n = 2;
    }

    let grain = |out: &mut Vec<u8>, e: i32, d: i32, n: i32| {
        let si = rate1 + trunc_div((rate2 - rate1) * e, n);
        let dsrc = marks[(d + 1) as usize] - marks[d as usize];
        let src_off = marks[d as usize].max(0) as usize;
        let copy_from = src_off.min(buf.len());
        if dsrc >= si {
            let want = si.max(0) as usize;
            let avail = buf.len().saturating_sub(src_off).min(want);
            out.extend_from_slice(&buf[copy_from..copy_from + avail]);
            // If payload was shorter than grain, pad with silence (defensive).
            if avail < want {
                out.extend(std::iter::repeat(0x80).take(want - avail));
            }
        } else {
            let dsrc_u = dsrc.max(0) as usize;
            let avail = buf.len().saturating_sub(src_off).min(dsrc_u);
            out.extend_from_slice(&buf[copy_from..copy_from + avail]);
            // Source period running past the payload end is padded with
            // silence (0x80); when src_off itself is past buf.len() the whole
            // interval (dsrc) is missing, not want_end - buf.len().
            if avail < dsrc_u {
                out.extend(std::iter::repeat(0x80).take(dsrc_u - avail));
            }
            let mut extra = si - dsrc;
            if extra < 0 {
                extra = 0;
            }
            let extra_u = extra as usize;
            if extra_u <= fill.len() {
                out.extend_from_slice(&fill[..extra_u]);
            } else {
                out.extend_from_slice(fill);
                out.extend(std::iter::repeat(0x80).take(extra_u - fill.len()));
            }
        }
    };

    let mut out = Vec::new();
    let sum_rates = |nn: i32| -> i64 {
        let mut s = 0i64;
        for i in 0..nn {
            s += (rate1 + trunc_div((rate2 - rate1) * i, nn)) as i64;
        }
        s
    };
    if n <= count {
        // Grain compression: skip interior pitch marks.
        if sum_rates(n) < l as i64 {
            n += 1;
        }
        let skip = count - n;
        let half_n = n / 2;
        for si in 0..half_n {
            grain(&mut out, si, si, n);
        }
        let mut d = half_n + skip;
        let mut e = half_n;
        while d < count {
            grain(&mut out, e, d, n);
            e += 1;
            d += 1;
        }
    } else {
        // Grain extension: repeat the middle pitch mark.  The same sum-rate
        // check as the compression branch also applies here: if the N grains
        // fall short of L, add one extra repeated grain (fixes terminal-dot
        // boundary cases such as the final record of `Привет.`).
        if sum_rates(n) < l as i64 {
            n += 1;
        }
        let extras = n - count;
        let half_c = count / 2;
        for si in 0..half_c {
            grain(&mut out, si, si, n);
        }
        for k in 0..extras {
            grain(&mut out, half_c + k, half_c, n);
        }
        for d in half_c..count {
            let e = half_c + extras + (d - half_c);
            grain(&mut out, e, d, n);
        }
    }
    out
}

pub fn apply_click_filter(buf: &mut [u8], threshold: i32) {
    if buf.len() < 3 {
        return;
    }
    for i in 0..buf.len() - 2 {
        let d1 = (buf[i + 1] as i32 - buf[i] as i32).abs();
        let d2 = (buf[i + 2] as i32 - buf[i + 1] as i32).abs();
        if d1 > threshold && d2 > threshold {
            buf[i + 1] = ((buf[i] as u32 + buf[i + 2] as u32) / 2) as u8;
        }
    }
}

/// built-in engine output stage: 2-tap low-pass + held-sample resampler to 22050 Hz,
/// producing 8-bit unsigned PCM identical to the original output stream
/// (without device lead/tail padding).
pub fn output_stage(internal: &[u8], increment: i32, modulus: i32, tuning: i32) -> Vec<u8> {
    let inc = increment + (tuning - 1000);
    let mut raw = Vec::with_capacity(internal.len() * 3);
    let mut phase = 0i32;
    let mut prev: i32 = 0x80;
    for &cur in internal {
        let mut k = 0;
        while phase <= modulus {
            phase += inc;
            k += 1;
        }
        phase -= modulus;
        if k <= 0 {
            continue;
        }
        // The 2-tap low-pass in ord193 averages the previous held sample with
        // the new one, then holds the new sample for the remaining outputs.
        let avg = ((prev + cur as i32) / 2) as u8;
        raw.push(avg);
        for _ in 1..k {
            raw.push(cur);
        }
        prev = cur as i32;
    }
    raw
}

pub fn internal_to_wav_samples(
    internal: &[u8],
    increment: i32,
    modulus: i32,
    tuning: i32,
) -> Vec<i16> {
    let raw = output_stage(internal, increment, modulus, tuning);
    raw.into_iter()
        .map(|b| (((b as i32) - 128) << 8) as i16)
        .collect()
}

/// Exact ALLOPHON renderer for one clause (records + 0x7f tail + click filter).
pub fn render_clause(
    tabs: &AllophonTables,
    records: &[Record],
    payloads: &HashMap<String, (Vec<u8>, Vec<u16>)>,
    params: &Params,
) -> Vec<u8> {
    render_clause_impl(tabs, records, payloads, params, false)
}

/// Render records whose `a` is already the final rec7 duration (as emitted by
/// frontend seg8 at the chosen speed); no additional speed scaling is applied.
pub fn render_clause_prescaled(
    tabs: &AllophonTables,
    records: &[Record],
    payloads: &HashMap<String, (Vec<u8>, Vec<u16>)>,
    params: &Params,
) -> Vec<u8> {
    render_clause_impl(tabs, records, payloads, params, true)
}

fn render_clause_impl(
    tabs: &AllophonTables,
    records: &[Record],
    payloads: &HashMap<String, (Vec<u8>, Vec<u16>)>,
    params: &Params,
    prescaled: bool,
) -> Vec<u8> {
    let mut chunk = Vec::new();
    for r in records {
        let Some((payload, marks)) = payloads.get(&r.unit) else {
            continue;
        };
        let rec7 = if prescaled {
            r.a
        } else if let Some(rate) = params.rate {
            ((r.a as f64) / (rate as f64)).round() as i32
        } else {
            trunc_div((tabs.speed_base - params.speed) * r.a, tabs.speed_divisor)
        };
        let is_vowel = r.is_vowel();
        // Pitch table index = base index + timbre - 2, clamped.
        let pval = |base: Option<i32>| -> i32 {
            match base {
                None => 0,
                Some(b) => {
                    let idx = (b + params.timbre + tabs.timbre_index_offset)
                        .clamp(0, (tabs.pitch_table.len() as i32) - 1)
                        as usize;
                    tabs.pitch_table[idx]
                }
            }
        };
        let p1 = pval(r.p1);
        let p2 = pval(r.p2);
        let out = render_allophon_record(
            payload,
            marks,
            &tabs.fill_table,
            rec7,
            p1,
            p2,
            is_vowel,
            tabs.prd_dedup_min_interval,
        );
        chunk.extend_from_slice(&out);
    }
    chunk.extend(std::iter::repeat(0x7f).take(tabs.tail_0x7f_bytes));
    apply_click_filter(&mut chunk, tabs.click_threshold);
    chunk
}

pub fn find_preset<'a>(eng: &'a EngineFile, token: &str) -> Option<&'a Preset> {
    let t = token
        .trim()
        .trim_matches(|c| c == '{' || c == '}')
        .to_lowercase();
    for p in &eng.presets {
        if p.aliases.iter().any(|a| a.to_lowercase() == t) || p.name_ru.to_lowercase() == t {
            return Some(p);
        }
    }
    None
}
