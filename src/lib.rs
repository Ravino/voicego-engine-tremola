//! Clean-room Tremola speech synthesis engine library.
//!
//! Implements two synthesis paths behind a common pack loader:
//! - ALLOPHON PSOLA grain engine with a Russian frontend (stress lexicon,
//!   rules, numbers/dates/abbreviations, Latin transliteration, commands);
//! - a waveform-bank/formant engine used by the character voice presets.
//!
//! Voice data is external (see `docs/VOICE_PACKS.md`); no voice samples are
//! shipped in this crate. The default API path is clause-incremental
//! streaming with cancellation and a stable C ABI in `ffi`.

pub mod builtin;
pub mod builtin_front;
pub mod en_front;
pub mod engine;
pub mod ffi;
pub mod front;
pub mod front_tables;
pub mod seg8;

use builtin::{render_clause, BuiltinParams};
use engine::{EngineFile, Params, Preset, Record};
use front::{FrontCtx, FrontTables};
use serde::Deserialize;
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const PACK_FORMAT: &str = "voicego.tremola.voicepack";
pub const MANIFEST_FORMAT: &str = "tremola-pack/1";
pub const ENGINE_FORMAT: &str = "tremola-engine/1";
pub const SAMPLE_RATE: u32 = 22050;
pub const VOICE_IDS: [&str; 10] = [
    "diktor",
    "petrovich",
    "faraon",
    "gremlin",
    "kingkong",
    "mysh",
    "elfy",
    "titan",
    "pyero",
    "kapitan",
];

#[derive(Debug, Clone)]
pub enum SynthError {
    Invalid(String),
    Io(String),
    Synth(String),
}

impl fmt::Display for SynthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SynthError::Invalid(s) => write!(f, "invalid argument: {s}"),
            SynthError::Io(s) => write!(f, "io error: {s}"),
            SynthError::Synth(s) => write!(f, "synthesis error: {s}"),
        }
    }
}
impl std::error::Error for SynthError {}

impl From<String> for SynthError {
    fn from(s: String) -> Self {
        SynthError::Synth(s)
    }
}
impl From<&str> for SynthError {
    fn from(s: &str) -> Self {
        SynthError::Synth(s.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineChoice {
    Auto,
    Allophon,
    Builtin,
}
impl Default for EngineChoice {
    fn default() -> Self {
        EngineChoice::Auto
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamStatus {
    Done,
    Cancelled,
}

#[derive(Debug, Clone, Default)]
pub struct StreamOutcome {
    pub chunks: usize,
    pub samples: usize,
    pub cancelled: bool,
}

#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub pcm_file: String,
    pub units: Vec<UnitManifest>,
    #[serde(default)]
    pub dictionaries: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
pub struct UnitManifest {
    pub id: String,
    #[serde(default)]
    pub pcm_offset: usize,
    #[serde(default)]
    pub pcm_samples: usize,
    #[serde(default)]
    pub pitch_marks: Vec<u16>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PackJson {
    pub format: String,
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub sample_rate: u32,
    #[serde(default)]
    pub channels: u16,
    #[serde(default)]
    pub meta_file: Option<String>,
    #[serde(default)]
    pub manifest_file: Option<String>,
    #[serde(default)]
    pub engine_file: Option<String>,
    #[serde(default)]
    pub frontend_file: Option<String>,
    #[serde(default)]
    pub pcm_file: Option<String>,
    #[serde(default)]
    pub banks_file: Option<String>,
    #[serde(default)]
    pub dictionaries: HashMap<String, String>,
    #[serde(default)]
    pub voices: Vec<VoiceInfo>,
    #[serde(default)]
    pub default_voice: Option<String>,
    #[serde(default)]
    pub preset_table: Vec<Vec<i32>>,
    #[serde(default)]
    pub license: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct VoiceInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub preset_index: Option<usize>,
    #[serde(default)]
    pub engine: Option<String>,
    #[serde(default)]
    pub timbre: Option<i32>,
    #[serde(default)]
    pub speed: Option<i32>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub default: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RulesData {
    /// category -> block index -> [(plain ending, stress delta)]
    pub blocks: HashMap<String, Vec<Vec<(String, i32)>>>,
    /// (category, plain ending) -> [(block, stress delta, base-form ending, form index)]
    pub ending_index: HashMap<(String, String), Vec<(usize, i32, String, usize)>>,
    /// (category, base word) -> explicit c3 paradigm id
    pub c3: HashMap<(String, String), usize>,
}

pub struct Pack {
    pub manifest: Manifest,
    pub pack: PackJson,
    pub payloads: HashMap<String, (Vec<u8>, Vec<u16>)>,
    pub unit_count: usize,
    pub canonical: HashMap<String, String>,
    pub stress: HashMap<String, usize>,
    pub owndict: HashMap<String, String>,
    pub own_stress_exact: HashMap<String, usize>,
    pub own_stress_prefix: Vec<(String, usize)>,
    pub rules: RulesData,
    pub engine: Option<EngineFile>,
    pub builtin_banks: Vec<u8>,
    pub front: Option<FrontCtx>,
    pub seg8_tables: Option<seg8::Seg8Tables>,
    pub en_front: Option<en_front::EnFront>,
    pub voices: Vec<VoiceInfo>,
}

#[derive(Debug, Clone)]
pub struct SynthOptions {
    /// Voice preset id (`diktor`, `petrovich`, ...), display name or alias.
    pub voice: Option<String>,
    /// 0..9; -1 selects the voice preset default.
    pub timbre: i32,
    /// 0..9; -1 selects the voice preset default.
    pub speed: i32,
    /// Continuous rate multiplier (1.0 normal, 2.0 twice as fast); 0.0 uses
    /// the discrete speed grid.
    pub rate: f32,
    /// Raw tuning value (default 1000; 0..2000).
    pub tuning: i32,
    /// 0..100 pitch control mapping to tuning = pitch * 20; -1 uses `tuning`.
    pub pitch: i32,
    pub reverb: i32,
    pub noise: i32,
    pub volume: f32,
    pub chunk_samples: usize,
    pub engine: EngineChoice,
    /// Optional user stress dictionary overrides (loaded from `dict_path`).
    pub user_stress: Option<Arc<HashMap<String, usize>>>,
}

impl Default for SynthOptions {
    fn default() -> Self {
        Self {
            voice: None,
            timbre: -1,
            speed: -1,
            rate: 0.0,
            tuning: 1000,
            pitch: -1,
            reverb: 0,
            noise: 0,
            volume: 0.8,
            chunk_samples: 1102,
            engine: EngineChoice::Auto,
            user_stress: None,
        }
    }
}

impl SynthOptions {
    pub fn normalized(mut self, sr: u32) -> Self {
        if !self.volume.is_finite() {
            self.volume = 0.8;
        }
        if self.chunk_samples == 0 {
            self.chunk_samples = (sr as usize / 20).max(64);
        }
        if self.rate.is_finite() && self.rate > 0.0 {
            self.rate = self.rate.clamp(0.25, 4.0);
        } else {
            self.rate = 0.0;
        }
        self
    }
    pub fn effective_tuning(&self) -> i32 {
        if self.pitch >= 0 {
            self.pitch.clamp(0, 100) * 20
        } else {
            self.tuning.clamp(0, 2000)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Unit(String),
    Silence(usize),
}

pub fn is_cyr_letter(c: char) -> bool {
    matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')
}
pub fn is_vowel_char(c: char) -> bool {
    matches!(
        c.to_lowercase().next().unwrap_or(c),
        'а' | 'е' | 'ё' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я'
    )
}

/// Stress preprocessing tokenization: whitespace and standard clause
/// punctuation plus hyphen split words; '=', ellipsis/quotes and other
/// non-CP1251 symbols stay inside a token and suppress dictionary stress.
fn front_stress_word_char(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, '.' | ',' | '!' | '?' | ':' | ';' | '-')
}

fn latin_letter_name(c: char) -> &'static str {
    match c.to_ascii_lowercase() {
        'a' => "эй",
        'b' => "би",
        'c' => "си",
        'd' => "ди",
        'e' => "и",
        'f' => "эф",
        'g' => "джи",
        'h' => "эйч",
        'i' => "ай",
        'j' => "джей",
        'k' => "кей",
        'l' => "эл",
        'm' => "эм",
        'n' => "эн",
        'o' => "оу",
        'p' => "пи",
        'q' => "кью",
        'r' => "ар",
        's' => "эс",
        't' => "ти",
        'u' => "ю",
        'v' => "ви",
        'w' => "даблъю",
        'x' => "экс",
        'y' => "уай",
        'z' => "зи",
        _ => "",
    }
}

/// Standalone Latin letter transliteration (pre-stressed Cyrillic output).
fn latin_single_letter(c: char) -> &'static str {
    match c.to_ascii_lowercase() {
        'a' => "а",
        'b' => "би+",
        'c' => "си+",
        'd' => "ди+",
        'e' => "и+",
        'f' => "э+ф",
        'g' => "джи+",
        'h' => "э+йч",
        'i' => "а+й",
        'j' => "джэ+й",
        'k' => "кэ+й",
        'l' => "э+л",
        'm' => "э+м",
        'n' => "э+н",
        'o' => "о+у",
        'p' => "пи+",
        'q' => "кю+у",
        'r' => "а+р",
        's' => "э+с",
        't' => "ти+",
        'u' => "ю+у",
        'v' => "ви+",
        'w' => "",
        'x' => "э+кс",
        'y' => "уа+й",
        'z' => "зи+",
        _ => "",
    }
}

fn latin_stress_first_vowel(s: String) -> String {
    if s.contains('+') {
        return s;
    }
    let mut out = String::with_capacity(s.len() + 1);
    let mut done = false;
    for c in s.chars() {
        out.push(c);
        if !done && is_vowel_char(c) {
            out.push('+');
            done = true;
        }
    }
    out
}

/// Latin preprocessing: Latin words use pronounceable transliteration with
/// stress marks; single letters use the letter spelling; '+' between letters
/// switches to letter names joined by a space (a+b -> "эй би").
fn transliterate_latin(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            while i + 1 < chars.len() && chars[i] == '+' && chars[i + 1].is_ascii_alphabetic() {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_alphabetic() {
                    i += 1;
                }
            }
            let seq: String = chars[start..i].iter().collect();
            if seq.contains('+') {
                let mut parts: Vec<String> = Vec::new();
                for part in seq.split('+') {
                    if part.is_empty() {
                        continue;
                    }
                    let cyr = if part.chars().count() == 1 {
                        latin_letter_name(part.chars().next().unwrap()).to_string()
                    } else {
                        builtin_front::latin_to_cyrillic(part).unwrap_or_else(|| part.to_string())
                    };
                    parts.push(latin_stress_first_vowel(cyr));
                }
                out.push_str(&parts.join(" "));
            } else if seq.chars().count() == 1 {
                out.push_str(latin_single_letter(seq.chars().next().unwrap()));
            } else {
                let lower = seq.to_lowercase();
                if let Some(known) = builtin_front::latin_word_stressed(&lower) {
                    out.push_str(known);
                } else {
                    let cyr = builtin_front::latin_to_cyrillic(&lower).unwrap_or(seq);
                    out.push_str(&latin_stress_first_vowel(cyr));
                }
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// CP1251 character map: Cyrillic uppercase lowercases, '=' and unsupported
/// ASCII punctuation become ',', quotes/parens become ',', '\'' becomes the
/// '+' stress marker, and bytes outside the table collapse to a single space
/// (leading/trailing unknown runs drop).  Hyphen '1-й' is removed after a
/// digit before a letter; other hyphens become spaces.
fn normalize_front_chars(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 4);
    let mut prev_known = false;
    for (idx, &c) in chars.iter().enumerate() {
        if c == '-' {
            let prev = if idx > 0 { Some(chars[idx - 1]) } else { None };
            let next = if idx + 1 < chars.len() {
                Some(chars[idx + 1])
            } else {
                None
            };
            if prev.map(|p| p.is_ascii_digit()).unwrap_or(false)
                && next
                    .map(|n| n.is_ascii_alphabetic() || is_cyr_letter(n))
                    .unwrap_or(false)
            {
                continue;
            }
            if prev_known {
                out.push(' ');
                prev_known = false;
            }
            continue;
        }
        let mapped: Option<char> = if c.is_ascii() {
            let b = c as u8;
            match b {
                b'=' | b'"' | b'(' | b')' => Some(','),
                b'\'' => Some('+'),
                b'.' | b',' | b'!' | b'?' | b':' | b'+' | b';' | b'/' | b'>' | b'<' | b'#'
                | b'\\' => Some(c),
                b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => Some(c),
                b' ' => None,
                0x21..=0x40 => Some(','),
                0x5b..=0x60 | 0x7b..=0x7f | 0x00..=0x1f => None,
                _ => None,
            }
        } else if is_cyr_letter(c) {
            Some(c.to_lowercase().next().unwrap_or(c))
        } else if c == '|' {
            Some('|')
        } else if c == '\u{0301}' {
            Some('+')
        } else {
            None
        };
        match mapped {
            Some(mc) => {
                out.push(mc);
                prev_known = true;
            }
            None => {
                if prev_known {
                    out.push(' ');
                    prev_known = false;
                }
            }
        }
    }
    out
}

/// Drops a numeric run immediately followed (optionally through spaces) by a
/// comma, leaving the comma: "2, 3." -> ", 3.".
fn drop_number_before_comma(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let mut j = i;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            let mut k = j;
            while k < chars.len() && chars[k] == ' ' {
                k += 1;
            }
            if k < chars.len() && chars[k] == ',' {
                for &sp in &chars[j..k] {
                    out.push(sp);
                }
                i = k;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn vowel_base(c: char, stressed: bool) -> Option<char> {
    let l = c.to_lowercase().next().unwrap_or(c);
    let base = match l {
        'а' | 'я' => 'а',
        'о' | 'ё' => 'о',
        'у' | 'ю' => 'у',
        'ы' => 'ы',
        'э' => 'э',
        'е' => {
            if stressed {
                'э'
            } else {
                'и'
            }
        }
        'и' => 'и',
        _ => return None,
    };
    Some(base)
}
fn group_for_vowel(base: char, stressed: bool) -> &'static str {
    let d = match base {
        'а' => '1',
        'у' => '2',
        'и' => '3',
        'ы' => '4',
        'э' => '5',
        'о' => '6',
        _ => '1',
    };
    match (stressed, d) {
        (true, '1') => "81",
        (true, '2') => "82",
        (true, '3') => "83",
        (true, '4') => "84",
        (true, '5') => "85",
        (true, '6') => "86",
        (false, '1') => "91",
        (false, '2') => "92",
        (false, '3') => "93",
        (false, '4') => "94",
        (false, '5') => "95",
        (false, '6') => "96",
        _ => "91",
    }
}
fn consonant_group(c: char, soft: bool) -> Option<&'static str> {
    let l = c.to_lowercase().next().unwrap_or(c);
    let (hard, softg) = match l {
        'б' => ("01", "04"),
        'в' => ("51", "56"),
        'г' => ("03", "06"),
        'д' => ("02", "05"),
        'ж' => ("24", "36"),
        'з' => ("22", "32"),
        'й' => ("71", "71"),
        'к' => ("13", "16"),
        'л' => ("52", "57"),
        'м' => ("41", "43"),
        'н' => ("42", "44"),
        'п' => ("11", "14"),
        'р' => ("61", "62"),
        'с' => ("21", "31"),
        'т' => ("12", "15"),
        'ф' => ("26", "35"),
        'х' => ("54", "55"),
        'ц' => ("25", "25"),
        'ч' => ("34", "34"),
        'ш' => ("23", "23"),
        'щ' => ("33", "33"),
        _ => return None,
    };
    Some(if soft { softg } else { hard })
}
fn is_always_hard(c: char) -> bool {
    matches!(c.to_lowercase().next().unwrap_or(c), 'ж' | 'ш' | 'ц')
}
fn is_always_soft(c: char) -> bool {
    matches!(c.to_lowercase().next().unwrap_or(c), 'ч' | 'щ' | 'й')
}

fn dict_path(
    dir: &Path,
    manifest: &Manifest,
    pack: &PackJson,
    keys: &[&str],
    defaults: &[&str],
) -> Option<PathBuf> {
    for k in keys {
        if let Some(rel) = manifest
            .dictionaries
            .get(*k)
            .or_else(|| pack.dictionaries.get(*k))
        {
            let p = dir.join(rel);
            if p.is_file() {
                return Some(p);
            }
            if let Some(base) = rel.rsplit('/').next() {
                let p = dir.join(base);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    for rel in defaults {
        let p = dir.join(rel);
        if p.is_file() {
            return Some(p);
        }
        if let Some(base) = rel.rsplit('/').next() {
            let p = dir.join(base);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn is_pack_dir(p: &Path) -> bool {
    p.join("pack.json").is_file()
}

fn find_pack_in(p: &Path) -> Option<PathBuf> {
    if is_pack_dir(p) {
        return Some(p.to_path_buf());
    }
    for sub in ["full", "tremola", "tremola-full", "default"] {
        let q = p.join(sub);
        if is_pack_dir(&q) {
            return Some(q);
        }
    }
    None
}

/// Resolve a pack directory argument (`None` searches standard locations and
/// `TREMOLA_PACK_DIR` / `TREMOLA_PACKS_DIR` environment variables).
pub fn resolve_pack_path(arg: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(p) = arg {
        if let Some(q) = find_pack_in(p) {
            return Ok(q);
        }
        return Err(format!("no pack.json under {}", p.display()));
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(v) = std::env::var("TREMOLA_PACK_DIR") {
        if !v.is_empty() {
            roots.push(PathBuf::from(v));
        }
    }
    if let Ok(v) = std::env::var("TREMOLA_PACKS_DIR") {
        if !v.is_empty() {
            let base = PathBuf::from(v);
            roots.push(base.join("full"));
            roots.push(base.join("tremola"));
            roots.push(base);
        }
    }
    let data_home = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| PathBuf::from(h).join(".local/share"))
        });
    if let Some(base) = data_home {
        let eng = base.join("voicego/engines/tremola/data");
        roots.push(eng.join("full"));
        roots.push(eng.join("tremola"));
        roots.push(eng.clone());
        roots.push(base.join("voicego/voices/tremola/full"));
        roots.push(base.join("voicego/voices/tremola"));
    }
    roots.push(PathBuf::from("voices/full"));
    roots.push(PathBuf::from("voices/tremola"));
    roots.push(PathBuf::from("tremola-pack"));
    roots.push(PathBuf::from("."));
    for r in roots {
        if let Some(q) = find_pack_in(&r) {
            return Ok(q);
        }
    }
    Err("no tremola voice pack found (set TREMOLA_PACK_DIR or pass a pack directory)".into())
}

impl Pack {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let pack_path = dir.join("pack.json");
        let pack_txt = fs::read_to_string(&pack_path)
            .map_err(|e| format!("read {}: {e}", pack_path.display()))?;
        let pack: PackJson =
            serde_json::from_str(&pack_txt).map_err(|e| format!("parse pack.json: {e}"))?;
        if pack.format != PACK_FORMAT {
            return Err(format!("unsupported pack format {}", pack.format));
        }
        if pack.version != 1 {
            return Err(format!("unsupported pack version {}", pack.version));
        }
        if pack.engine != "tremola" {
            return Err(format!("pack engine {} is not tremola", pack.engine));
        }
        let man_rel = pack
            .manifest_file
            .clone()
            .unwrap_or_else(|| "manifest.json".into());
        let man_path = dir.join(&man_rel);
        let man_txt = fs::read_to_string(&man_path)
            .map_err(|e| format!("read {}: {e}", man_path.display()))?;
        let manifest: Manifest =
            serde_json::from_str(&man_txt).map_err(|e| format!("parse manifest: {e}"))?;
        if manifest.format != MANIFEST_FORMAT {
            return Err(format!("unsupported manifest format {}", manifest.format));
        }
        if manifest.channels != 1 || manifest.sample_rate == 0 {
            return Err("pack must be mono with nonzero sample rate".into());
        }
        if pack.sample_rate != 0 && pack.sample_rate != manifest.sample_rate {
            return Err("pack.json sample_rate differs from manifest".into());
        }
        let pcm_rel = pack
            .pcm_file
            .clone()
            .unwrap_or_else(|| manifest.pcm_file.clone());
        let pcm_path = dir.join(&pcm_rel);
        let pcm = fs::read(&pcm_path).map_err(|e| format!("read {}: {e}", pcm_path.display()))?;
        let mut payloads: HashMap<String, (Vec<u8>, Vec<u16>)> =
            HashMap::with_capacity(manifest.units.len());
        let mut groups: HashMap<String, Vec<String>> = HashMap::new();
        for u in &manifest.units {
            let end = u
                .pcm_offset
                .checked_add(4)
                .ok_or_else(|| format!("unit {} offset overflow", u.id))?;
            if end > pcm.len() {
                return Err(format!("unit {} pcm_offset out of range", u.id));
            }
            let n = u32::from_le_bytes(pcm[u.pcm_offset..end].try_into().unwrap()) as usize;
            let data_end = end
                .checked_add(n.saturating_mul(2))
                .ok_or_else(|| format!("unit {} size overflow", u.id))?;
            if n != u.pcm_samples || data_end > pcm.len() {
                return Err(format!("unit {} block size mismatch", u.id));
            }
            let block = &pcm[end..data_end];
            let payload: Vec<u8> = block
                .chunks_exact(2)
                .map(|c| {
                    let s = i16::from_le_bytes([c[0], c[1]]);
                    (((s as i32) >> 8) + 128) as u8
                })
                .collect();
            if u.id.len() >= 2 {
                groups
                    .entry(u.id[..2].to_string())
                    .or_default()
                    .push(u.id.clone());
            }
            payloads.insert(u.id.clone(), (payload, u.pitch_marks.clone()));
        }
        let unit_count = manifest.units.len();
        for v in groups.values_mut() {
            v.sort();
        }
        let mut canonical = HashMap::with_capacity(groups.len());
        for (g, ids) in groups {
            if let Some(c) = ids.first() {
                canonical.insert(g, c.clone());
            }
        }
        let mut stress = HashMap::with_capacity(160_000);
        if let Some(stress_file) = dict_path(
            dir,
            &manifest,
            &pack,
            &["stress_base", "ru_stress_base"],
            &["dicts/ru_stress_base.tsv", "ru_stress_base.tsv"],
        ) {
            if let Ok(txt) = fs::read_to_string(&stress_file) {
                load_stress_text(&txt, &mut stress);
            }
        }
        if let Some(dict_file) = dict_path(
            dir,
            &manifest,
            &pack,
            &["stress_dict", "ru_stress_dict"],
            &["dicts/ru_stress_dict.tsv", "ru_stress_dict.tsv"],
        ) {
            if let Ok(txt) = fs::read_to_string(&dict_file) {
                load_stress_text_first(&txt, &mut stress);
            }
        }
        for rel in [
            "dicts/ru_stress_extra.tsv",
            "ru_stress_extra.tsv",
            "ru_stress_common.tsv",
        ] {
            let p = dir.join(rel);
            if let Ok(txt) = fs::read_to_string(&p) {
                load_stress_text(&txt, &mut stress);
            }
        }
        let eng_rel = pack
            .engine_file
            .clone()
            .unwrap_or_else(|| "engine.json".into());
        let eng_path = dir.join(&eng_rel);
        let txt = fs::read_to_string(&eng_path)
            .map_err(|e| format!("read {}: {e}", eng_path.display()))?;
        let ef: EngineFile =
            serde_json::from_str(&txt).map_err(|e| format!("parse engine.json: {e}"))?;
        if ef.format != ENGINE_FORMAT {
            return Err(format!("unsupported engine format {}", ef.format));
        }
        let engine = Some(ef);
        let mut builtin_banks = Vec::new();
        if let Some(ef) = &engine {
            if let Some(bt) = &ef.builtin {
                let rel = pack
                    .banks_file
                    .clone()
                    .unwrap_or_else(|| bt.banks_file.clone());
                let mut p = dir.join(&rel);
                if !p.is_file() {
                    if let Some(base) = rel.rsplit('/').next() {
                        p = dir.join(base);
                    }
                }
                builtin_banks = fs::read(&p).map_err(|e| format!("read {}: {e}", p.display()))?;
                let need = bt.male.bank_offset + bt.male.bank_len;
                let needf = bt.female.bank_offset + bt.female.bank_len;
                if builtin_banks.len() < need.max(needf) {
                    return Err("builtin bank file too short".into());
                }
            }
        }
        let mut front_ctx: Option<FrontCtx> = None;
        let mut seg8_tables: Option<seg8::Seg8Tables> = None;
        let front_rel = pack
            .frontend_file
            .clone()
            .unwrap_or_else(|| "frontend_tables.json".into());
        let sconv_path = dir.join(&front_rel);
        if sconv_path.is_file() {
            let txt = fs::read_to_string(&sconv_path)
                .map_err(|e| format!("read {}: {e}", sconv_path.display()))?;
            let v: serde_json::Value = serde_json::from_str(&txt)
                .map_err(|e| format!("parse frontend_tables.json: {e}"))?;
            let spt: front_tables::FrontendTables =
                serde_json::from_value(v.clone()).map_err(|e| format!("parse seg5 tables: {e}"))?;
            let seg5 = spt.into_ctx();
            if let Some(fv) = v.get("front").cloned() {
                let ft: FrontTables =
                    serde_json::from_value(fv).map_err(|e| format!("parse front tables: {e}"))?;
                front_ctx = Some(ft.into_ctx(seg5));
            }
            if let Some(sv) = v.get("seg8").cloned() {
                let st: seg8::Seg8Tables =
                    serde_json::from_value(sv).map_err(|e| format!("parse seg8 tables: {e}"))?;
                seg8_tables = Some(st);
            }
        }
        let mut en_front = None;
        if let Some(en_file) = dict_path(
            dir,
            &manifest,
            &pack,
            &["en_front"],
            &["dicts/en_front.bin", "en_front.bin"],
        ) {
            let data =
                fs::read(&en_file).map_err(|e| format!("read {}: {e}", en_file.display()))?;
            en_front = Some(
                en_front::EnFront::from_bytes(&data)
                    .map_err(|e| format!("{}: {e}", en_file.display()))?,
            );
        }
        let mut owndict = HashMap::new();
        if let Some(own_file) = dict_path(
            dir,
            &manifest,
            &pack,
            &["owndict"],
            &["dicts/owndict_yo.tsv", "owndict_yo.tsv"],
        ) {
            if let Ok(txt) = fs::read_to_string(&own_file) {
                for line in txt.lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let mut it = line.split('\t');
                    if let (Some(k), Some(v)) = (it.next(), it.next()) {
                        if !k.is_empty() && !v.is_empty() {
                            owndict.insert(k.to_lowercase(), v.to_lowercase());
                        }
                    }
                }
            }
        }
        let mut own_stress_exact = HashMap::new();
        let mut own_stress_prefix = Vec::new();
        if let Some(own_stress_file) = dict_path(
            dir,
            &manifest,
            &pack,
            &["owndict_stress"],
            &["dicts/owndict_stress.tsv", "owndict_stress.tsv"],
        ) {
            if let Ok(txt) = fs::read_to_string(&own_stress_file) {
                for line in txt.lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let mut it = line.split('\t');
                    let kind = it.next().and_then(|x| x.parse::<u8>().ok()).unwrap_or(0);
                    let flag = it.next().and_then(|x| x.parse::<usize>().ok()).unwrap_or(0);
                    let word = it.next().unwrap_or("").to_lowercase();
                    if word.is_empty() || flag == 0 {
                        continue;
                    }
                    let pos = flag - 1;
                    if kind == 1 {
                        own_stress_exact.insert(word, pos);
                    } else if kind == 2 {
                        own_stress_prefix.push((word, pos));
                    }
                }
            }
        }
        own_stress_prefix.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));

        let mut rules = RulesData::default();
        if let Some(c3_file) = dict_path(
            dir,
            &manifest,
            &pack,
            &["stress_c3", "ru_stress_c3"],
            &["dicts/ru_stress_c3.tsv", "ru_stress_c3.tsv"],
        ) {
            if let Ok(txt) = fs::read_to_string(&c3_file) {
                for line in txt.lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let cols: Vec<&str> = line.split('\t').collect();
                    if cols.len() >= 4 {
                        if let Ok(c3) = cols[3].parse::<usize>() {
                            rules
                                .c3
                                .insert((cols[2].to_string(), cols[0].to_lowercase()), c3);
                        }
                    }
                }
            }
        }
        if let Some(rules_file) = dict_path(
            dir,
            &manifest,
            &pack,
            &["rules_blocks", "ru_rules_blocks"],
            &["dicts/ru_rules_blocks.tsv", "ru_rules_blocks.tsv"],
        ) {
            if let Ok(txt) = fs::read_to_string(&rules_file) {
                for line in txt.lines() {
                    let line = line.trim_end();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let cols: Vec<&str> = line.split('\t').collect();
                    if cols.len() < 3 {
                        continue;
                    }
                    let cat = cols[0].to_string();
                    if cat == "ADJECTIV" {
                        continue;
                    }
                    let bi = match cols[1].parse::<usize>() {
                        Ok(v) => v,
                        Err(_) => continue,
                    };
                    let parsed: Vec<(String, i32)> = cols[2..]
                        .iter()
                        .map(|t| {
                            let mut plain = String::new();
                            let mut delta = 0i32;
                            for ch in t.chars() {
                                match ch {
                                    '<' => delta -= 1,
                                    '>' => delta += 1,
                                    '|' => {}
                                    '-' => {}
                                    _ => plain.push(ch),
                                }
                            }
                            (plain, delta)
                        })
                        .collect();
                    if parsed.is_empty() {
                        continue;
                    }
                    let bl = rules.blocks.entry(cat.clone()).or_default();
                    if bi >= bl.len() {
                        bl.resize_with(bi + 1, Vec::new);
                    }
                    bl[bi] = parsed.clone();
                    let e0 = parsed[0].0.clone();
                    for (fi, (plain, delta)) in parsed.iter().enumerate() {
                        let list = rules
                            .ending_index
                            .entry((cat.clone(), plain.clone()))
                            .or_default();
                        list.push((bi, *delta, e0.clone(), fi));
                    }
                }
            }
        }
        let mut voices = pack.voices.clone();
        if voices.is_empty() {
            // Fallback voice table for minimal packs without an explicit list.
            if let Some(ef) = &engine {
                let id_for_name = |name: &str| -> Option<&'static str> {
                    match name.to_lowercase().as_str() {
                        "диктор" => Some("diktor"),
                        "петрович" => Some("petrovich"),
                        "фараон" => Some("faraon"),
                        "гремлин" => Some("gremlin"),
                        "кингконг" => Some("kingkong"),
                        "мышь" => Some("mysh"),
                        "эльфы" => Some("elfy"),
                        "титан" => Some("titan"),
                        "пьеро" => Some("pyero"),
                        "капитан" => Some("kapitan"),
                        _ => None,
                    }
                };
                for p in &ef.presets {
                    let vid = id_for_name(&p.name_ru)
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("voice{}", p.index));
                    voices.push(VoiceInfo {
                        id: vid,
                        name: p.name_ru.clone(),
                        preset_index: Some(p.index),
                        engine: Some(p.engine.clone()),
                        timbre: Some(p.timbre),
                        speed: Some(p.speed),
                        aliases: p.aliases.clone(),
                        default: p.index == 6,
                    });
                }
            }
        }
        Ok(Pack {
            manifest,
            pack,
            payloads,
            unit_count,
            canonical,
            stress,
            owndict,
            own_stress_exact,
            own_stress_prefix,
            rules,
            engine,
            builtin_banks,
            front: front_ctx,
            seg8_tables,
            en_front,
            voices,
        })
    }

    pub fn load_stress_file(&mut self, path: &Path) -> Result<(), String> {
        let entries = load_user_stress(path)?;
        for (w, s) in entries {
            self.stress.insert(w, s);
        }
        Ok(())
    }

    /// Voice preset descriptors from pack.json (10 voices for the reference pack).
    pub fn voices(&self) -> &[VoiceInfo] {
        &self.voices
    }

    pub fn default_voice_id(&self) -> String {
        if let Some(d) = &self.pack.default_voice {
            return d.clone();
        }
        if let Some(v) = self.voices.iter().find(|v| v.default) {
            return v.id.clone();
        }
        self.voices
            .first()
            .map(|v| v.id.clone())
            .unwrap_or_else(|| "diktor".into())
    }

    pub fn find_voice(&self, query: &str) -> Option<&VoiceInfo> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return None;
        }
        self.voices.iter().find(|v| {
            v.id.eq_ignore_ascii_case(&q)
                || v.name.to_lowercase() == q
                || v.aliases.iter().any(|a| a.to_lowercase() == q)
        })
    }

    pub fn preset_for_voice(&self, voice: &VoiceInfo) -> Option<&Preset> {
        let eng = self.engine.as_ref()?;
        if let Some(idx) = voice.preset_index {
            if let Some(p) = eng.presets.iter().find(|p| p.index == idx) {
                return Some(p);
            }
        }
        engine::find_preset(eng, &voice.id).or_else(|| engine::find_preset(eng, &voice.name))
    }

    pub fn canonical_unit(&self, group: &str) -> Option<&str> {
        self.canonical.get(group).map(|s| s.as_str())
    }

    /// Rule/paradigm stress lookup (RULES block endings + DIC base stress).
    /// Returns a 0-based vowel ordinal.
    pub fn rule_stress(&self, word: &str) -> Option<usize> {
        if word.is_empty() || self.rules.ending_index.is_empty() {
            return None;
        }
        let chars: Vec<char> = word.chars().collect();
        let n = chars.len();
        if n < 2 {
            return None;
        }
        let nv = chars.iter().filter(|&&c| is_vowel_char(c)).count();
        if nv == 0 {
            return None;
        }
        let no_yo = word.replace('ё', "е");
        let lookup_base = |base: &str| -> Option<usize> {
            self.stress.get(base).copied().or_else(|| {
                if base.contains('ё') {
                    self.stress.get(&base.replace('ё', "е")).copied()
                } else {
                    None
                }
            })
        };
        for cat in ["NOUN", "VERB", "NUMERAL"] {
            let mut best: Option<(i32, i32, usize)> = None;
            let max_suf = 6usize.min(n);
            for sl in 0..=max_suf {
                let suffix: String = chars[n - sl..].iter().collect();
                let list = match self.rules.ending_index.get(&(cat.to_string(), suffix)) {
                    Some(v) => v,
                    None => continue,
                };
                let stem: String = chars[..n - sl].iter().collect();
                if stem.is_empty() && sl < n { /* allow zero stem only for very short? */ }
                for (bi, delta, e0, fi) in list.iter() {
                    if *fi == 0 {
                        continue;
                    }
                    let base = format!("{}{}", stem, e0);
                    if base == *word || base == no_yo || base.len() < 2 {
                        continue;
                    }
                    let st = match lookup_base(&base) {
                        Some(v) => v,
                        None => continue,
                    };
                    let explicit = self.rules.c3.get(&(cat.to_string(), base.clone())) == Some(bi);
                    let score = (if explicit { 1_000_000 } else { 0 })
                        + (sl as i32) * 100
                        + (e0.chars().count() as i32) * 10
                        - (*fi as i32);
                    if best.map(|(s, _, _)| score > s).unwrap_or(true) {
                        best = Some((score, *delta, st));
                    }
                }
            }
            if let Some((_, delta, st)) = best {
                let target = (st as i32 + delta).clamp(0, nv as i32 - 1) as usize;
                return Some(target);
            }
        }
        None
    }

    pub fn presets(&self) -> &[Preset] {
        self.engine
            .as_ref()
            .map(|e| e.presets.as_slice())
            .unwrap_or(&[])
    }

    fn group_info(&self, g: &str) -> Option<&engine::PhoneGroup> {
        self.engine.as_ref().and_then(|e| e.phone_groups.get(g))
    }

    fn record_for_group(&self, g: &str, stress_a_scale: f32) -> Vec<Record> {
        if let Some(pi) = self.group_info(g) {
            let a = (pi.a as f32 * stress_a_scale).round() as i32;
            let mut out = vec![Record {
                unit: pi.unit.clone(),
                a,
                p1: pi.p1,
                p2: pi.p2,
            }];
            if let (Some(pu), Some(pa)) = (&pi.post_unit, pi.post_a) {
                out.push(Record {
                    unit: pu.clone(),
                    a: pa,
                    p1: None,
                    p2: None,
                });
            }
            out
        } else if let Some(u) = self.canonical_unit(g) {
            let is_vowel = g.as_bytes().first().map(|b| *b >= b'8').unwrap_or(false);
            vec![Record {
                unit: u.to_string(),
                a: if is_vowel { 110 } else { 90 },
                p1: if is_vowel { Some(8) } else { None },
                p2: if is_vowel { Some(12) } else { None },
            }]
        } else {
            Vec::new()
        }
    }

    /// Parse `{ ... }` command blocks, returning effective params and speech text.
    /// Apply extracted OWNDICT user pairs (case-insensitive whole words).
    /// Keeps punctuation and spacing; only alphabetic tokens are replaced.
    pub fn apply_owndict(&self, text: &str) -> String {
        if self.owndict.is_empty() {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len());
        let mut word = String::new();
        let flush = |word: &mut String, out: &mut String| {
            if word.is_empty() {
                return;
            }
            let low = word.to_lowercase();
            if let Some(rep) = self.owndict.get(&low) {
                out.push_str(rep);
            } else {
                out.push_str(word);
            }
            word.clear();
        };
        for c in text.chars() {
            let is_word = ('а'..='я').contains(&c)
                || ('А'..='Я').contains(&c)
                || c == 'ё'
                || c == 'Ё'
                || c == '+'
                || c == '\u{0301}'
                || c.is_ascii_alphabetic();
            if is_word {
                word.push(c);
            } else {
                flush(&mut word, &mut out);
                out.push(c);
            }
        }
        flush(&mut word, &mut out);
        out
    }

    pub fn parse_commands(&self, text: &str) -> (Params, String) {
        self.parse_commands_from(text, Params::default())
    }

    pub fn parse_commands_from(&self, text: &str, mut params: Params) -> (Params, String) {
        let mut speech = String::new();
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '{' {
                let mut j = i + 1;
                while j < chars.len() && chars[j] != '}' {
                    j += 1;
                }
                let block: String = chars[i + 1..j.min(chars.len())].iter().collect();
                self.apply_command_block(&block, &mut params);
                i = if j < chars.len() { j + 1 } else { j };
            } else {
                speech.push(chars[i]);
                i += 1;
            }
        }
        (params, speech)
    }

    fn apply_command_block(&self, block: &str, params: &mut Params) {
        let toks: Vec<&str> = block
            .split(|c: char| c.is_whitespace() || c == ';' || c == ',')
            .filter(|s| !s.is_empty())
            .collect();
        let mut k = 0;
        while k < toks.len() {
            let raw_t = toks[k].trim_matches(|c| c == '{' || c == '}' || c == ':' || c == '=');
            // support attached numeric suffix, e.g. "Тембр9"/"Speed0"
            let split_at = raw_t
                .char_indices()
                .rev()
                .take_while(|(_, c)| c.is_ascii_digit() || *c == '-')
                .last()
                .map(|(i, _)| i)
                .unwrap_or(raw_t.len());
            let (t, attached_num) = if split_at < raw_t.len() && split_at > 0 {
                (&raw_t[..split_at], Some(&raw_t[split_at..]))
            } else {
                (raw_t, None)
            };
            let low = t.to_lowercase();
            // preset name?
            if let Some(eng) = &self.engine {
                if let Some(p) = engine::find_preset(eng, t) {
                    params.timbre = p.allophon_timbre_override.unwrap_or(p.timbre);
                    params.speed = p.speed;
                    params.rate = None;
                    params.forced_engine = Some(p.engine.clone());
                    params.det_a = p.detune_a.unwrap_or(300);
                    params.det_b = p.detune_b.unwrap_or(299);
                    for (key, val) in &p.class_bits {
                        match key.as_str() {
                            "4322" => params.class_bits[0] = *val,
                            "4321" => params.class_bits[1] = *val,
                            "4320" => params.class_bits[2] = *val,
                            _ => {}
                        }
                    }
                    k += 1;
                    continue;
                }
            }
            // tokens with numeric argument
            let numeric_cmd = match low.as_str() {
                "тембр" | "timbre" => Some(0),
                "скорость" | "temp" | "speed" | "темп" => Some(1),
                "мелод" | "detune" | "melod" | "мелодия" => Some(2),
                "эхо" | "реверб" | "reverb" | "echo" | "реверберация" => {
                    Some(3)
                }
                "выборфильтра" | "noise" | "фильтр" => Some(4),
                "настройка" | "setvoice" | "tuning" | "высота" => Some(5),
                _ => None,
            };
            let is_class = match low.as_str() {
                "male" | "мужской" | "мужчина" => Some(0),
                "female" | "женский" | "женщина" => Some(1),
                "giant" | "великан" | "гигант" => Some(2),
                "large" | "тёща" | "теща" => Some(3),
                "boy" | "мальчик" | "пацан" => Some(4),
                "girl" | "девочка" => Some(5),
                _ => None,
            };
            if let Some(cmd) = numeric_cmd {
                let mut consumed = 1;
                let arg_opt = if let Some(n) = attached_num {
                    Some(n.to_string())
                } else if k + 1 < toks.len() {
                    consumed = 2;
                    Some(
                        toks[k + 1]
                            .trim_matches(|c: char| !(c.is_ascii_digit() || c == '-'))
                            .to_string(),
                    )
                } else {
                    None
                };
                if let Some(arg_s) = arg_opt {
                    if let Ok(n) = arg_s.parse::<i32>() {
                        match cmd {
                            0 => params.timbre = n.rem_euclid(10),
                            1 => {
                                params.speed = n.rem_euclid(10);
                                params.rate = None;
                            }
                            2 => {
                                // Built-in detune table (built-in detune table):
                                // numeric digit selects the 5 preset detune pairs.
                                let pairs = [(300, 299), (200, 199), (100, 99), (30, 29), (20, 19)];
                                let (a, b) = match n.rem_euclid(10) {
                                    0 => (300, 299),
                                    1 => (300, 299),
                                    2 => (200, 199),
                                    3 => (100, 99),
                                    4 => (30, 29),
                                    5 => (20, 19),
                                    6 => (1, 2),
                                    7 => (1, 4),
                                    8 => (1, 1),
                                    _ => (300, 299),
                                };
                                params.det_a = a;
                                params.det_b = b;
                                let _ = pairs;
                            }
                            3 => params.reverb = n,
                            4 => params.noise = n,
                            5 => params.tuning = (n.rem_euclid(101)) * 20,
                            _ => {}
                        }
                        k += consumed;
                        continue;
                    }
                }
            }
            if let Some(cls) = is_class {
                params.class_bits = [(cls >> 2) & 1, (cls >> 1) & 1, cls & 1];
            }
            k += 1;
        }
    }

    #[allow(dead_code)]
    fn resolve_stress(&self, word: &[char], explicit: Option<usize>) -> usize {
        let vowels = word.iter().filter(|&&c| is_vowel_char(c)).count();
        if vowels == 0 {
            return 0;
        }
        if let Some(s) = explicit {
            if s < vowels {
                return s;
            }
        }
        let lower: String = word.iter().flat_map(|c| c.to_lowercase()).collect();
        if let Some(&s) = self.stress.get(&lower) {
            return s.min(vowels - 1);
        }
        let no_yo = lower.replace('ё', "е");
        if let Some(&s) = self.stress.get(&no_yo) {
            return s.min(vowels - 1);
        }
        let mut ordinal = 0;
        for &c in word {
            if is_vowel_char(c) {
                if c == 'ё' || c == 'Ё' {
                    return ordinal;
                }
                ordinal += 1;
            }
        }
        if vowels == 1 {
            0
        } else {
            vowels - 1
        }
    }

    /// Build ALLOPHON records for one word.
    pub fn word_to_records(&self, word: &[char], stressed_vowel: usize) -> Vec<Record> {
        let mut out: Vec<Record> = Vec::new();
        let n = word.len();
        let mut vowel_ord = 0usize;
        let mut prev_was_vowel = false;
        let mut i = 0usize;
        let lower: Vec<char> = word
            .iter()
            .map(|c| c.to_lowercase().next().unwrap_or(*c))
            .collect();
        while i < n {
            let c = lower[i];
            if c == 'ь' || c == 'ъ' {
                i += 1;
                continue;
            }
            if is_vowel_char(c) {
                let stressed = vowel_ord == stressed_vowel || c == 'ё';
                vowel_ord += 1;
                if matches!(c, 'е' | 'ё' | 'ю' | 'я') {
                    let prev = if i == 0 { None } else { Some(lower[i - 1]) };
                    let need_j = match prev {
                        None => true,
                        Some(p) => is_vowel_char(p) || p == 'ь' || p == 'ъ',
                    };
                    if need_j {
                        out.extend(self.record_for_group("71", 1.0));
                    }
                }
                if let Some(base) = vowel_base(c, stressed) {
                    let g = group_for_vowel(base, stressed);
                    out.extend(self.record_for_group(g, 1.0));
                }
                prev_was_vowel = true;
                i += 1;
                continue;
            }
            // Simple consonant digraphs.
            if c == 'с' && i + 1 < n && lower[i + 1] == 'ч' {
                out.extend(self.record_for_group("33", 1.0));
                prev_was_vowel = false;
                i += 2;
                continue;
            }
            if c == 'з' && i + 1 < n && lower[i + 1] == 'ч' {
                out.extend(self.record_for_group("33", 1.0));
                prev_was_vowel = false;
                i += 2;
                continue;
            }
            if let Some(base_g) = consonant_group(c, false) {
                let mut soft = is_always_soft(c);
                if !is_always_hard(c) && !soft {
                    if let Some(&nx) = lower.get(i + 1) {
                        if nx == 'ь' || matches!(nx, 'е' | 'ё' | 'и' | 'ю' | 'я') {
                            soft = true;
                        }
                    }
                }
                let g = consonant_group(c, soft).unwrap_or(base_g);
                // Closure unit before voiceless stops: word-initial or after vowel.
                let voiceless_stop = matches!(c, 'п' | 'т' | 'к');
                if voiceless_stop && (i == 0 || prev_was_vowel) {
                    out.push(Record {
                        unit: "100000".into(),
                        a: if i == 0 { 80 } else { 100 },
                        p1: None,
                        p2: None,
                    });
                }
                out.extend(self.record_for_group(g, 1.0));
                prev_was_vowel = false;
                i += 1;
                continue;
            }
            prev_was_vowel = false;
            i += 1;
        }
        out
    }

    /// Parse text into clauses of records. Punctuation splits clauses.
    pub fn text_to_clauses(&self, text: &str) -> Vec<Vec<Record>> {
        self.text_to_clauses_overlay(text, None)
    }

    pub fn text_to_clauses_overlay(
        &self,
        text: &str,
        overlay: Option<&HashMap<String, usize>>,
    ) -> Vec<Vec<Record>> {
        let sr = self.manifest.sample_rate as usize;
        let _ = sr;
        let mut clauses: Vec<Vec<Record>> = Vec::new();
        let mut clause: Vec<Record> = Vec::new();
        // Build words with stress marks; treat punctuation as clause separators.
        let chars: Vec<char> = text.chars().collect();
        let mut word: Vec<char> = Vec::new();
        let mut explicit: Option<usize> = None;
        let flush_word = |word: &mut Vec<char>,
                          explicit: &mut Option<usize>,
                          clause: &mut Vec<Record>,
                          stress: &HashMap<String, usize>| {
            if word.is_empty() {
                return;
            }
            let stress_idx = {
                let vowels = word.iter().filter(|&&c| is_vowel_char(c)).count();
                if vowels == 0 {
                    0
                } else if let Some(s) = *explicit {
                    s.min(vowels - 1)
                } else {
                    let lower: String = word.iter().flat_map(|c| c.to_lowercase()).collect();
                    if let Some(s) = overlay
                        .and_then(|m| m.get(&lower).copied())
                        .or_else(|| stress.get(&lower).copied())
                    {
                        s.min(vowels - 1)
                    } else {
                        let no_yo = lower.replace('ё', "е");
                        if let Some(s) = overlay
                            .and_then(|m| m.get(&no_yo).copied())
                            .or_else(|| stress.get(&no_yo).copied())
                        {
                            s.min(vowels - 1)
                        } else if let Some(s) = self.rule_stress(&lower) {
                            s.min(vowels - 1)
                        } else {
                            let mut ord = 0usize;
                            let mut res = None;
                            for &c in word.iter() {
                                if is_vowel_char(c) {
                                    if c == 'ё' || c == 'Ё' {
                                        res = Some(ord);
                                        break;
                                    }
                                    ord += 1;
                                }
                            }
                            res.unwrap_or(if vowels == 1 { 0 } else { vowels - 1 })
                        }
                    }
                }
            };
            let mut recs = self.word_to_records(word, stress_idx);
            clause.append(&mut recs);
            word.clear();
            *explicit = None;
        };
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if is_cyr_letter(c) {
                word.push(c);
                i += 1;
                continue;
            }
            if c.is_ascii_digit() {
                flush_word(&mut word, &mut explicit, &mut clause, &self.stress);
                let mut j = i;
                let mut val: u64 = 0;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    val = val
                        .saturating_mul(10)
                        .saturating_add(chars[j] as u64 - '0' as u64);
                    j += 1;
                }
                for w in number_to_words(val).split_whitespace() {
                    word.clear();
                    word.extend(w.chars());
                    flush_word(&mut word, &mut explicit, &mut clause, &self.stress);
                }
                i = j;
                continue;
            }
            if c == '\u{0301}' {
                if !word.is_empty() {
                    let vo = word.iter().filter(|&&x| is_vowel_char(x)).count();
                    if vo > 0 {
                        explicit = Some(vo - 1);
                    }
                }
                i += 1;
                continue;
            }
            if c == '+' {
                if !word.is_empty() && word.last().map(|&x| is_vowel_char(x)).unwrap_or(false) {
                    let vo = word.iter().filter(|&&x| is_vowel_char(x)).count();
                    explicit = Some(vo.saturating_sub(1));
                    i += 1;
                    continue;
                }
            }
            if is_cyr_letter(c) || c == '+' {
                i += 1;
                continue;
            }
            flush_word(&mut word, &mut explicit, &mut clause, &self.stress);
            if matches!(c, ',' | ';' | ':' | '.' | '!' | '?' | '…' | '\n') {
                if !clause.is_empty() {
                    clauses.push(std::mem::take(&mut clause));
                }
            }
            i += 1;
        }
        flush_word(&mut word, &mut explicit, &mut clause, &self.stress);
        if !clause.is_empty() {
            clauses.push(clause);
        }
        if clauses.is_empty() {
            clauses.push(Vec::new());
        }
        clauses
    }

    pub fn text_to_tokens(&self, text: &str) -> Vec<Token> {
        let clauses = self.text_to_clauses(text);
        let mut out = Vec::new();
        for (ci, cl) in clauses.iter().enumerate() {
            if ci > 0 {
                out.push(Token::Silence(6249));
            }
            for r in cl {
                out.push(Token::Unit(r.unit.clone()));
            }
        }
        out
    }

    /// Render one clause to internal 8-bit stream (records + 0x7f tail + click filter).
    fn render_clause_internal(&self, recs: &[Record], params: &Params) -> Vec<u8> {
        let Some(eng) = &self.engine else {
            return Vec::new();
        };
        engine::render_clause(&eng.allophon, recs, &self.payloads, params).to_vec()
    }

    /// built-in engine-style stress preprocessing before frontend: insert '+' after the
    /// stressed vowel of unstressed words using the Pack lexicon/RULES.  Words
    /// with explicit stress or ё are left for the native frontend rules.
    pub fn prestress_text(&self, text: &str) -> String {
        self.prestress_text_overlay(text, None)
    }

    pub fn prestress_text_overlay(
        &self,
        text: &str,
        overlay: Option<&HashMap<String, usize>>,
    ) -> String {
        fn is_word_char(c: char) -> bool {
            is_cyr_letter(c) || c == 'ё' || c == 'Ё' || c == '|' || c == '+' || c == '\u{0301}'
        }
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len() + chars.len() / 4);
        let mut i = 0usize;
        let flush = |run: &mut Vec<char>,
                     out: &mut String,
                     stress: &HashMap<String, usize>,
                     overlay: Option<&HashMap<String, usize>>,
                     rules: &dyn Fn(&str) -> Option<usize>| {
            if run.is_empty() {
                return;
            }
            let has_explicit = run.iter().any(|&c| c == '+' || c == '\u{0301}');
            if has_explicit || !run.iter().all(|c| is_cyr_letter(*c)) {
                out.extend(run.iter());
                run.clear();
                return;
            }
            let lower: String = run.iter().flat_map(|c| c.to_lowercase()).collect();
            let lchars: Vec<char> = lower.chars().collect();
            let lvowels: Vec<usize> = lchars
                .iter()
                .enumerate()
                .filter(|(_, &c)| is_vowel_char(c))
                .map(|(i, _)| i)
                .collect();
            let ov = |w: &str| overlay.and_then(|m| m.get(w).copied());
            let sidx = ov(&lower)
                .or_else(|| {
                    builtin_front::own_stress_vowel(
                        &lower,
                        &lchars,
                        &lvowels,
                        &self.own_stress_exact,
                        &self.own_stress_prefix,
                    )
                })
                .or_else(|| stress.get(&lower).copied())
                .or_else(|| {
                    let no_yo = lower.replace('ё', "е");
                    stress.get(&no_yo).copied()
                })
                .or_else(|| rules(&lower))
                .or_else(|| {
                    lchars
                        .iter()
                        .position(|&c| c == 'ё')
                        .and_then(|ci| lvowels.iter().position(|&vi| vi == ci))
                })
                .or_else(|| builtin_front::morph_stress(&lchars, stress, overlay))
                .or_else(|| {
                    if lvowels.len() >= 2 {
                        Some(lvowels.len() - 1)
                    } else {
                        None
                    }
                });
            if let Some(target) = sidx {
                let mut ord = 0usize;
                let mut vowel_total = 0usize;
                for &c in run.iter() {
                    if is_vowel_char(c) {
                        vowel_total += 1;
                    }
                }
                if target < vowel_total {
                    for &c in run.iter() {
                        out.push(c);
                        if is_vowel_char(c) {
                            if ord == target {
                                out.push('+');
                            }
                            ord += 1;
                        }
                    }
                    run.clear();
                    return;
                }
            }
            out.extend(run.iter());
            run.clear();
        };
        let rule_fn = |w: &str| self.rule_stress(w);
        let mut run: Vec<char> = Vec::new();
        while i < chars.len() {
            let c = chars[i];
            if is_word_char(c) {
                run.push(c);
                i += 1;
                continue;
            }
            flush(&mut run, &mut out, &self.stress, overlay, &rule_fn);
            out.push(c);
            i += 1;
        }
        flush(&mut run, &mut out, &self.stress, overlay, &rule_fn);
        out
    }

    /// Stress preprocessing before the ALLOPHON frontend: insert '+' after
    /// the stressed vowel of unstressed words using the pack lexicon/RULES.
    /// Words with explicit stress or ё are left for the native rules.
    pub fn prestress_for_frontend(&self, text: &str) -> String {
        self.prestress_frontend_overlay(text, None)
    }

    fn prestress_frontend_overlay(
        &self,
        text: &str,
        overlay: Option<&HashMap<String, usize>>,
    ) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len() + chars.len() / 4);
        let mut i = 0usize;
        let flush = |run: &mut Vec<char>,
                     out: &mut String,
                     stress: &HashMap<String, usize>,
                     overlay: Option<&HashMap<String, usize>>,
                     rules: &dyn Fn(&str) -> Option<usize>| {
            if run.is_empty() {
                return;
            }
            if run.iter().any(|&c| c == '\u{0301}') {
                out.extend(run.iter());
                run.clear();
                return;
            }
            let mut has_valid_plus = false;
            for (idx, &c) in run.iter().enumerate() {
                if c == '+' {
                    let pv = idx > 0 && is_vowel_char(run[idx - 1]);
                    let nv = idx + 1 < run.len() && is_vowel_char(run[idx + 1]);
                    if pv || nv {
                        has_valid_plus = true;
                        break;
                    }
                }
            }
            if has_valid_plus {
                out.extend(run.iter());
                run.clear();
                return;
            }
            // A '+' between consonants is ignored by the frontend; drop it
            // for dictionary/rules lookup but preserve it in the output.
            let cleaned: Vec<char> = run.iter().copied().filter(|&c| c != '+').collect();
            if cleaned.is_empty() || !cleaned.iter().all(|c| is_cyr_letter(*c)) {
                out.extend(run.iter());
                run.clear();
                return;
            }
            let lower: String = cleaned.iter().flat_map(|c| c.to_lowercase()).collect();
            let lchars: Vec<char> = lower.chars().collect();
            let lvowels: Vec<usize> = lchars
                .iter()
                .enumerate()
                .filter(|(_, &c)| is_vowel_char(c))
                .map(|(i, _)| i)
                .collect();
            let ov = |w: &str| overlay.and_then(|m| m.get(w).copied());
            let sidx = ov(&lower)
                .or_else(|| {
                    builtin_front::own_stress_vowel(
                        &lower,
                        &lchars,
                        &lvowels,
                        &self.own_stress_exact,
                        &self.own_stress_prefix,
                    )
                })
                .or_else(|| stress.get(&lower).copied())
                .or_else(|| {
                    let no_yo = lower.replace('ё', "е");
                    stress.get(&no_yo).copied()
                })
                .or_else(|| rules(&lower))
                .or_else(|| {
                    lchars
                        .iter()
                        .position(|&c| c == 'ё')
                        .and_then(|ci| lvowels.iter().position(|&vi| vi == ci))
                })
                .or_else(|| builtin_front::morph_stress(&lchars, stress, overlay))
                .or_else(|| {
                    if lvowels.len() >= 2 {
                        Some(lvowels.len() - 1)
                    } else {
                        None
                    }
                });
            if let Some(target) = sidx {
                let mut ord = 0usize;
                let mut vowel_total = 0usize;
                for &c in run.iter() {
                    if is_vowel_char(c) {
                        vowel_total += 1;
                    }
                }
                if target < vowel_total {
                    for &c in run.iter() {
                        out.push(c);
                        if is_vowel_char(c) {
                            if ord == target {
                                out.push('+');
                            }
                            ord += 1;
                        }
                    }
                    run.clear();
                    return;
                }
            }
            out.extend(run.iter());
            run.clear();
        };
        let rule_fn = |w: &str| self.rule_stress(w);
        let mut run: Vec<char> = Vec::new();
        while i < chars.len() {
            let c = chars[i];
            if front_stress_word_char(c) {
                run.push(c);
                i += 1;
                continue;
            }
            flush(&mut run, &mut out, &self.stress, overlay, &rule_fn);
            out.push(c);
            i += 1;
        }
        flush(&mut run, &mut out, &self.stress, overlay, &rule_fn);
        out
    }

    fn transliterate_latin_for_pack(&self, text: &str) -> String {
        if let Some(en) = &self.en_front {
            en.transliterate(text)
        } else {
            transliterate_latin(text)
        }
    }

    /// Full clean-room frontend pipeline: public-layer preprocessing
    /// (lowercase, Latin transliteration, stress marking, CP1251 character
    /// mapping, numeric-comma rule, terminal comma), seg12/seg4/seg7
    /// frontend + seg8 context/duration emission.
    fn prepare_allophon_phones(
        &self,
        speech: &str,
        _params: &Params,
        overlay: Option<&HashMap<String, usize>>,
    ) -> Option<Vec<Vec<u8>>> {
        let front = self.front.as_ref()?;
        if self.seg8_tables.is_none() || self.engine.is_none() {
            return None;
        }
        let lower = speech.to_lowercase();
        let translit = self.transliterate_latin_for_pack(&lower);
        let stressed = self.prestress_frontend_overlay(&translit, overlay);
        let mapped = normalize_front_chars(&stressed);
        let mut norm = drop_number_before_comma(&mapped);
        let last_ns = norm.chars().rev().find(|c| !c.is_whitespace());
        if !norm.trim().is_empty()
            && last_ns
                .map(|c| !matches!(c, '.' | ',' | '!' | '?' | ':' | ';'))
                .unwrap_or(true)
        {
            norm.push(',');
        }
        let trimmed = norm.trim();
        if trimmed.is_empty() {
            return Some(Vec::new());
        }
        if trimmed
            .chars()
            .all(|c| c.is_ascii_digit() || c == ',' || c.is_whitespace())
        {
            return Some(Vec::new());
        }
        let phones = front.text_to_phones_preserve_empty(&norm);
        if phones.is_empty() {
            return Some(Vec::new());
        }
        Some(phones)
    }

    fn render_allophon_phone(&self, ph: &[u8], params: &Params) -> Vec<u8> {
        let (Some(seg8t), Some(eng)) = (self.seg8_tables.as_ref(), self.engine.as_ref()) else {
            return Vec::new();
        };
        let pitch_tab = &eng.allophon.pitch_table;
        let off = eng.allophon.timbre_index_offset;
        let conv_pitch = |v: Option<i32>| -> Option<i32> {
            v.and_then(|x| {
                pitch_tab
                    .iter()
                    .position(|&p| p == x)
                    .map(|idx| idx as i32 - params.timbre - off)
            })
        };
        let gen_speed = if params.rate.is_some() {
            5
        } else {
            params.speed
        };
        let pregs = seg8::generate_records_phone(seg8t, ph, None, params.timbre, gen_speed);
        let rate = params.rate;
        let recs: Vec<Record> = pregs
            .into_iter()
            .map(|r| Record {
                unit: r.unit,
                a: if let Some(rt) = rate {
                    ((r.a as f64) / (rt as f64)).round() as i32
                } else {
                    r.a
                },
                p1: conv_pitch(r.p1),
                p2: conv_pitch(r.p2),
            })
            .collect();
        engine::render_clause_prescaled(&eng.allophon, &recs, &self.payloads, params)
    }

    fn synthesize_allophon_frontend(
        &self,
        speech: &str,
        params: &Params,
        overlay: Option<&HashMap<String, usize>>,
    ) -> Option<Vec<u8>> {
        let eng = self.engine.as_ref()?;
        let phones = self.prepare_allophon_phones(speech, params, overlay)?;
        if phones.is_empty() {
            return Some(Vec::new());
        }
        let mut internal = Vec::new();
        for (i, ph) in phones.iter().enumerate() {
            if i > 0 {
                internal.extend(
                    std::iter::repeat(eng.allophon.clause_pause_value)
                        .take(eng.allophon.clause_pause_internal_bytes),
                );
            }
            if ph.is_empty() {
                continue;
            }
            internal.extend_from_slice(&self.render_allophon_phone(ph, params));
        }
        Some(internal)
    }

    fn apply_preset_to_params(&self, p: &Preset, params: &mut Params) {
        params.timbre = p.allophon_timbre_override.unwrap_or(p.timbre);
        params.speed = p.speed;
        params.rate = None;
        params.forced_engine = Some(p.engine.clone());
        params.det_a = p.detune_a.unwrap_or(300);
        params.det_b = p.detune_b.unwrap_or(299);
        for (key, val) in &p.class_bits {
            match key.as_str() {
                "4322" => params.class_bits[0] = *val,
                "4321" => params.class_bits[1] = *val,
                "4320" => params.class_bits[2] = *val,
                _ => {}
            }
        }
    }

    fn resolve_params(
        &self,
        text: &str,
        opts: &SynthOptions,
    ) -> Result<(Params, String), SynthError> {
        let query = opts
            .voice
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let mut base = Params::default();
        let mut found_preset: Option<&Preset> = None;
        let mut found_voice: Option<&VoiceInfo> = None;
        if let Some(q) = query {
            found_voice = self.find_voice(q);
            if found_voice.is_none() {
                found_preset = self.engine.as_ref().and_then(|e| engine::find_preset(e, q));
            }
            if found_voice.is_none() && found_preset.is_none() {
                let avail: Vec<&str> = self.voices.iter().map(|v| v.id.as_str()).collect();
                return Err(SynthError::Invalid(format!(
                    "unknown voice '{q}' (available: {})",
                    avail.join(", ")
                )));
            }
        } else {
            let def = self.default_voice_id();
            found_voice = self.find_voice(&def);
        }
        if let Some(v) = found_voice {
            if let Some(p) = self.preset_for_voice(v) {
                found_preset = Some(p);
            } else {
                if let Some(t) = v.timbre {
                    base.timbre = t.rem_euclid(10);
                }
                if let Some(s) = v.speed {
                    base.speed = s.rem_euclid(10);
                }
                if let Some(e) = &v.engine {
                    base.forced_engine = Some(e.clone());
                }
            }
        }
        if let Some(p) = found_preset {
            self.apply_preset_to_params(p, &mut base);
        }
        if opts.timbre >= 0 {
            base.timbre = opts.timbre.rem_euclid(10);
        }
        if opts.speed >= 0 {
            base.speed = opts.speed.rem_euclid(10);
            base.rate = None;
        }
        if opts.rate.is_finite() && opts.rate > 0.0 {
            base.rate = Some(opts.rate.clamp(0.25, 4.0));
            base.speed = 5;
        }
        if opts.pitch >= 0 || opts.tuning != 1000 {
            base.tuning = opts.effective_tuning();
        }
        match opts.engine {
            EngineChoice::Allophon => base.forced_engine = Some("allophon".into()),
            EngineChoice::Builtin => base.forced_engine = Some("builtin".into()),
            EngineChoice::Auto => {}
        }
        let (params, speech) = self.parse_commands_from(text, base);
        let speech = self.apply_owndict(&speech);
        Ok((params, speech))
    }

    fn builtin_params(&self, params: &Params) -> BuiltinParams {
        BuiltinParams {
            female: (params.class_bits[0] & 1) as u8,
            boy: (params.class_bits[1] & 1) as u8,
            giant: (params.class_bits[2] & 1) as u8,
            timbre: params.timbre.rem_euclid(10) as u8,
            tuning: params.tuning.clamp(0, 65535) as u16,
            det_a: params.det_a.clamp(1, 65535) as u16,
            det_b: params.det_b.clamp(1, 65535) as u16,
            reverb: params.reverb.clamp(0, 65535) as u16,
            filt_mode: params.noise.clamp(0, 2) as u16,
            smooth: 0,
        }
    }

    fn builtin_speed(&self, params: &Params) -> u8 {
        if let Some(rate) = params.rate {
            let sp = (15.0f64 - 10.0 / (rate as f64)).round().clamp(0.0, 9.0);
            sp as u8
        } else {
            params.speed.rem_euclid(10) as u8
        }
    }

    fn synthesize_builtin_internal(
        &self,
        speech: &str,
        params: &Params,
        overlay: Option<&HashMap<String, usize>>,
    ) -> Result<Vec<u8>, SynthError> {
        let Some(eng) = &self.engine else {
            return Err(SynthError::Synth("pack missing engine.json".into()));
        };
        let Some(bt) = &eng.builtin else {
            return Err(SynthError::Synth("pack missing builtin engine".into()));
        };
        let Some(score_t) = &bt.score else {
            return Err(SynthError::Synth("builtin score tables missing".into()));
        };
        let Some(g2p_t) = &bt.g2p else {
            return Err(SynthError::Synth("builtin g2p tables missing".into()));
        };
        let bp = self.builtin_params(params);
        let speed = self.builtin_speed(params);
        let rule_fn = |w: &str| self.rule_stress(w);
        let prepared;
        let speech_in = if self.en_front.is_some() {
            prepared = self.transliterate_latin_for_pack(&speech.to_lowercase());
            prepared.as_str()
        } else {
            speech
        };
        let clauses = builtin_front::text_to_phone_clauses(
            speech_in,
            &self.stress,
            overlay,
            &self.own_stress_exact,
            &self.own_stress_prefix,
            &rule_fn,
            g2p_t,
        );
        let mut internal = Vec::new();
        for (i, ph) in clauses.iter().enumerate() {
            let scores = builtin_front::score_clauses(score_t, ph, bp.female, speed);
            if i > 0 && !internal.is_empty() {
                internal.extend(std::iter::repeat(0x80u8).take(10591));
            }
            for sc in scores {
                internal.extend_from_slice(&render_clause(bt, &self.builtin_banks, &sc, &bp));
            }
        }
        Ok(internal)
    }

    pub fn synthesize_internal(
        &self,
        text: &str,
        opts: &SynthOptions,
    ) -> Result<Vec<u8>, SynthError> {
        let Some(eng) = &self.engine else {
            return Err(SynthError::Synth("pack missing engine.json".into()));
        };
        let (params, speech) = self.resolve_params(text, opts)?;
        let overlay = opts.user_stress.as_deref();
        if params.forced_engine.as_deref() == Some("builtin") {
            if eng
                .builtin
                .as_ref()
                .and_then(|b| b.score.as_ref())
                .is_some()
                && eng.builtin.as_ref().and_then(|b| b.g2p.as_ref()).is_some()
            {
                return self.synthesize_builtin_internal(&speech, &params, overlay);
            }
        }
        if let Some(internal) = self.synthesize_allophon_frontend(&speech, &params, overlay) {
            return Ok(internal);
        }
        let clauses = self.text_to_clauses_overlay(&speech, overlay);
        let mut internal = Vec::new();
        for (i, cl) in clauses.iter().enumerate() {
            if i > 0 {
                internal.extend(
                    std::iter::repeat(eng.allophon.clause_pause_value)
                        .take(eng.allophon.clause_pause_internal_bytes),
                );
            }
            internal.extend_from_slice(&self.render_clause_internal(cl, &params));
        }
        Ok(internal)
    }

    pub fn synthesize_raw(&self, text: &str, opts: &SynthOptions) -> Result<Vec<u8>, SynthError> {
        let Some(eng) = &self.engine else {
            return Err(SynthError::Synth("pack missing engine.json".into()));
        };
        let (params, speech) = self.resolve_params(text, opts)?;
        let overlay = opts.user_stress.as_deref();
        if params.forced_engine.as_deref() == Some("builtin") {
            if eng
                .builtin
                .as_ref()
                .and_then(|b| b.score.as_ref())
                .is_some()
                && eng.builtin.as_ref().and_then(|b| b.g2p.as_ref()).is_some()
            {
                let internal = self.synthesize_builtin_internal(&speech, &params, overlay)?;
                let mut raw = Vec::with_capacity(internal.len() + 1);
                raw.push(0x80);
                raw.extend_from_slice(&internal);
                return Ok(raw);
            }
        }
        let internal = self.synthesize_internal(text, opts)?;
        Ok(engine::output_stage(
            &internal,
            eng.allophon.resample_increment,
            eng.allophon.resample_modulus,
            params.tuning,
        ))
    }

    /// Synthesize the whole utterance through the streaming path (default API).
    pub fn synthesize(&self, text: &str, opts: &SynthOptions) -> Result<Vec<i16>, SynthError> {
        let cancel = AtomicBool::new(false);
        let mut out = Vec::new();
        let outcome = self.stream(text, opts, &cancel, |chunk| {
            out.extend_from_slice(chunk);
            true
        })?;
        let _ = outcome;
        Ok(out)
    }

    /// Clause-incremental streaming synthesis with chunk callbacks and
    /// deterministic cancellation. PCM is emitted as each clause is rendered;
    /// the concatenated output is identical to `synthesize`.
    pub fn stream<F>(
        &self,
        text: &str,
        opts: &SynthOptions,
        cancel: &AtomicBool,
        sink: F,
    ) -> Result<StreamOutcome, SynthError>
    where
        F: FnMut(&[i16]) -> bool,
    {
        let opts = opts.clone().normalized(self.manifest.sample_rate);
        let Some(eng) = &self.engine else {
            return Err(SynthError::Synth("pack missing engine.json".into()));
        };
        let (params, speech) = self.resolve_params(text, &opts)?;
        let overlay = opts.user_stress.as_deref();
        let volume = opts.volume;
        let mut em = Emitter::new(opts.chunk_samples.max(1), cancel, sink);
        if cancel.load(Ordering::Relaxed) {
            em.cancelled = true;
            em.stopped = true;
            return Ok(em.outcome());
        }
        let builtin_ok = eng
            .builtin
            .as_ref()
            .and_then(|b| b.score.as_ref())
            .is_some()
            && eng.builtin.as_ref().and_then(|b| b.g2p.as_ref()).is_some();
        if params.forced_engine.as_deref() == Some("builtin") && builtin_ok {
            self.stream_builtin(&speech, &params, overlay, volume, &mut em)?;
            em.finish();
            return Ok(em.outcome());
        }
        let mut stage = OutputStage::new(
            eng.allophon.resample_increment,
            eng.allophon.resample_modulus,
            params.tuning,
        );
        let mut scratch: Vec<i16> = Vec::new();
        if let Some(phones) = self.prepare_allophon_phones(&speech, &params, overlay) {
            let pause =
                vec![eng.allophon.clause_pause_value; eng.allophon.clause_pause_internal_bytes];
            for (i, ph) in phones.iter().enumerate() {
                if em.check_cancel() {
                    break;
                }
                if i > 0 {
                    scratch.clear();
                    stage.process(&pause, volume, &mut scratch);
                    em.push(&scratch);
                }
                if em.stopped {
                    break;
                }
                if ph.is_empty() {
                    continue;
                }
                let internal = self.render_allophon_phone(ph, &params);
                scratch.clear();
                stage.process(&internal, volume, &mut scratch);
                em.push(&scratch);
            }
            em.finish();
            return Ok(em.outcome());
        }
        // Fallback record-based ALLOPHON path.
        let clauses = self.text_to_clauses_overlay(&speech, overlay);
        let pause = vec![eng.allophon.clause_pause_value; eng.allophon.clause_pause_internal_bytes];
        for (i, cl) in clauses.iter().enumerate() {
            if em.check_cancel() {
                break;
            }
            if i > 0 {
                scratch.clear();
                stage.process(&pause, volume, &mut scratch);
                em.push(&scratch);
            }
            if em.stopped {
                break;
            }
            let internal = self.render_clause_internal(cl, &params);
            scratch.clear();
            stage.process(&internal, volume, &mut scratch);
            em.push(&scratch);
        }
        em.finish();
        Ok(em.outcome())
    }

    fn stream_builtin<F>(
        &self,
        speech: &str,
        params: &Params,
        overlay: Option<&HashMap<String, usize>>,
        volume: f32,
        em: &mut Emitter<'_, F>,
    ) -> Result<(), SynthError>
    where
        F: FnMut(&[i16]) -> bool,
    {
        let Some(eng) = &self.engine else {
            return Err(SynthError::Synth("pack missing engine.json".into()));
        };
        let Some(bt) = &eng.builtin else {
            return Err(SynthError::Synth("pack missing builtin engine".into()));
        };
        let Some(score_t) = &bt.score else {
            return Err(SynthError::Synth("builtin score tables missing".into()));
        };
        let Some(g2p_t) = &bt.g2p else {
            return Err(SynthError::Synth("builtin g2p tables missing".into()));
        };
        let bp = self.builtin_params(params);
        let speed = self.builtin_speed(params);
        let rule_fn = |w: &str| self.rule_stress(w);
        let prepared;
        let speech_in = if self.en_front.is_some() {
            prepared = self.transliterate_latin_for_pack(&speech.to_lowercase());
            prepared.as_str()
        } else {
            speech
        };
        let clauses = builtin_front::text_to_phone_clauses(
            speech_in,
            &self.stress,
            overlay,
            &self.own_stress_exact,
            &self.own_stress_prefix,
            &rule_fn,
            g2p_t,
        );
        em.push(&[0i16]);
        let pause_int = vec![0x80u8; 10591];
        let mut pause_pcm: Vec<i16> = Vec::with_capacity(pause_int.len());
        maybe_cache_builtin_pause(volume, &pause_int, &mut pause_pcm);
        let mut any_internal = false;
        let mut scratch: Vec<i16> = Vec::new();
        for (i, ph) in clauses.iter().enumerate() {
            if em.check_cancel() {
                break;
            }
            if i > 0 && any_internal {
                em.push(&pause_pcm);
                if em.stopped {
                    break;
                }
            }
            let scores = builtin_front::score_clauses(score_t, ph, bp.female, speed);
            for sc in scores {
                if em.check_cancel() {
                    break;
                }
                let bytes = render_clause(bt, &self.builtin_banks, &sc, &bp);
                if !bytes.is_empty() {
                    any_internal = true;
                }
                scratch.clear();
                scratch.extend(bytes.iter().map(|&b| scale_sample(b, volume)));
                em.push(&scratch);
                if em.stopped {
                    break;
                }
            }
            if em.stopped {
                break;
            }
        }
        Ok(())
    }
}

#[inline]
fn scale_sample(b: u8, volume: f32) -> i16 {
    let s = ((b as i32) - 128) << 8;
    ((s as f32) * volume).round().clamp(-32768.0, 32767.0) as i16
}

fn maybe_cache_builtin_pause(volume: f32, internal: &[u8], out: &mut Vec<i16>) {
    out.clear();
    out.extend(internal.iter().map(|&b| scale_sample(b, volume)));
}

struct OutputStage {
    inc: i32,
    modulus: i32,
    phase: i32,
    prev: i32,
}

impl OutputStage {
    fn new(increment: i32, modulus: i32, tuning: i32) -> Self {
        let inc = (increment + (tuning - 1000)).max(1);
        Self {
            inc,
            modulus: modulus.max(1),
            phase: 0,
            prev: 0x80,
        }
    }

    fn process(&mut self, internal: &[u8], volume: f32, out: &mut Vec<i16>) {
        for &cur in internal {
            let mut k = 0i32;
            while self.phase <= self.modulus {
                self.phase += self.inc;
                k += 1;
            }
            self.phase -= self.modulus;
            if k <= 0 {
                continue;
            }
            let avg = ((self.prev + cur as i32) / 2) as u8;
            out.push(scale_sample(avg, volume));
            for _ in 1..k {
                out.push(scale_sample(cur, volume));
            }
            self.prev = cur as i32;
        }
    }
}

struct Emitter<'a, F: FnMut(&[i16]) -> bool> {
    pending: Vec<i16>,
    chunk: usize,
    cancel: &'a AtomicBool,
    sink: F,
    chunks: usize,
    samples: usize,
    cancelled: bool,
    stopped: bool,
}

impl<'a, F: FnMut(&[i16]) -> bool> Emitter<'a, F> {
    fn new(chunk: usize, cancel: &'a AtomicBool, sink: F) -> Self {
        Self {
            pending: Vec::with_capacity(chunk * 2),
            chunk,
            cancel,
            sink,
            chunks: 0,
            samples: 0,
            cancelled: false,
            stopped: false,
        }
    }

    fn check_cancel(&mut self) -> bool {
        if self.stopped {
            return true;
        }
        if self.cancel.load(Ordering::Relaxed) {
            self.cancelled = true;
            self.stopped = true;
            self.pending.clear();
            return true;
        }
        false
    }

    fn push(&mut self, samples: &[i16]) {
        if self.stopped || samples.is_empty() {
            return;
        }
        self.pending.extend_from_slice(samples);
        while !self.stopped && self.pending.len() >= self.chunk {
            if self.cancel.load(Ordering::Relaxed) {
                self.cancelled = true;
                self.stopped = true;
                self.pending.clear();
                return;
            }
            let accepted = (self.sink)(&self.pending[..self.chunk]);
            self.chunks += 1;
            self.samples += self.chunk;
            self.pending.drain(..self.chunk);
            if !accepted {
                self.cancelled = true;
                self.stopped = true;
                self.pending.clear();
                return;
            }
        }
    }

    fn finish(&mut self) {
        if self.stopped {
            return;
        }
        if self.cancel.load(Ordering::Relaxed) {
            self.cancelled = true;
            self.stopped = true;
            self.pending.clear();
            return;
        }
        if !self.pending.is_empty() {
            let n = self.pending.len();
            let accepted = (self.sink)(&self.pending[..n]);
            self.chunks += 1;
            self.samples += n;
            self.pending.clear();
            if !accepted {
                self.cancelled = true;
            }
        }
        self.stopped = true;
    }

    fn outcome(&self) -> StreamOutcome {
        StreamOutcome {
            chunks: self.chunks,
            samples: self.samples,
            cancelled: self.cancelled,
        }
    }
}

fn plural_form(n: u64, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    let last2 = n % 100;
    if (11..=14).contains(&last2) {
        return many;
    }
    match n % 10 {
        1 => one,
        2..=4 => few,
        _ => many,
    }
}

fn triad_words(mut n: u64, feminine: bool) -> String {
    let ones = [
        "",
        "один",
        "два",
        "три",
        "четыре",
        "пять",
        "шесть",
        "семь",
        "восемь",
        "девять",
    ];
    let ones_f = [
        "",
        "одна",
        "две",
        "три",
        "четыре",
        "пять",
        "шесть",
        "семь",
        "восемь",
        "девять",
    ];
    let teens = [
        "десять",
        "одиннадцать",
        "двенадцать",
        "тринадцать",
        "четырнадцать",
        "пятнадцать",
        "шестнадцать",
        "семнадцать",
        "восемнадцать",
        "девятнадцать",
    ];
    let tens = [
        "",
        "",
        "двадцать",
        "тридцать",
        "сорок",
        "пятьдесят",
        "шестьдесят",
        "семьдесят",
        "восемьдесят",
        "девяносто",
    ];
    let hundreds = [
        "",
        "сто",
        "двести",
        "триста",
        "четыреста",
        "пятьсот",
        "шестьсот",
        "семьсот",
        "восемьсот",
        "девятьсот",
    ];
    let mut out: Vec<&str> = Vec::new();
    if n >= 100 {
        out.push(hundreds[(n / 100) as usize]);
        n %= 100;
    }
    if n >= 20 {
        out.push(tens[(n / 10) as usize]);
        n %= 10;
    } else if n >= 10 {
        out.push(teens[(n - 10) as usize]);
        n = 0;
    }
    if n > 0 {
        out.push(if feminine {
            ones_f[n as usize]
        } else {
            ones[n as usize]
        });
    }
    out.join(" ")
}

fn number_to_words(n: u64) -> String {
    if n == 0 {
        return "ноль".into();
    }
    let scales: [(u64, bool, &str, &str, &str); 3] = [
        (1_000_000_000, false, "миллиард", "миллиарда", "миллиардов"),
        (1_000_000, false, "миллион", "миллиона", "миллионов"),
        (1_000, true, "тысяча", "тысячи", "тысяч"),
    ];
    let mut parts: Vec<String> = Vec::new();
    let mut rem = n;
    for (scale, feminine, one, few, many) in scales {
        if rem >= scale {
            let group = rem / scale;
            rem %= scale;
            let words = triad_words(group, feminine);
            let form = plural_form(group, one, few, many);
            if words.is_empty() {
                parts.push(form.to_string());
            } else {
                parts.push(format!("{words} {form}"));
            }
        }
    }
    if rem > 0 {
        let words = triad_words(rem, false);
        if !words.is_empty() {
            parts.push(words);
        }
    }
    parts.join(" ")
}

/// Parse one marked stress line ("приве+т" or "приве\u{0301}т").
fn parse_marked_stress(s: &str) -> Option<(String, usize)> {
    let s = s.split('\t').next().unwrap_or(s).trim();
    if s.is_empty() || s.contains('*') || s.contains('|') || s.contains(' ') {
        return None;
    }
    if !s
        .chars()
        .all(|c| is_cyr_letter(c) || c == '+' || c == '\u{0301}')
    {
        return None;
    }
    let mut word = String::with_capacity(s.len());
    let mut vowel_ord = 0usize;
    let mut stress: Option<usize> = None;
    for c in s.chars() {
        if c == '+' || c == '\u{0301}' {
            if vowel_ord == 0 {
                return None;
            }
            stress = Some(vowel_ord - 1);
        } else {
            word.push(c.to_lowercase().next().unwrap_or(c));
            if is_vowel_char(c) {
                vowel_ord += 1;
            }
        }
    }
    if word.is_empty() {
        return None;
    }
    stress.map(|st| (word, st))
}

fn load_user_stress_file(path: &Path, out: &mut HashMap<String, usize>) -> Result<(), String> {
    let txt = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    for line in txt.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        let first = cols[0].trim();
        if let Some((w, s)) = parse_marked_stress(first) {
            out.insert(w, s);
        } else if let Some(sec) = cols.get(1) {
            if let Ok(pos) = sec.trim().parse::<usize>() {
                if pos > 0 {
                    let word = first.to_lowercase();
                    if !word.is_empty() && word.chars().all(is_cyr_letter) {
                        out.insert(word, pos - 1);
                    }
                }
            }
        }
    }
    Ok(())
}

/// Load a user stress dictionary file (or a directory of `.tsv`/`.txt`
/// dictionaries). Lines are `word with + or U+0301 stress` or
/// `word<TAB>vowel_position_1_based`. Comments start with `#`.
pub fn load_user_stress(path: &Path) -> Result<HashMap<String, usize>, String> {
    let mut out = HashMap::new();
    if path.is_dir() {
        let mut files: Vec<PathBuf> = fs::read_dir(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e == "tsv" || e == "txt" || e == "dict")
                        .unwrap_or(false)
            })
            .collect();
        files.sort();
        for f in files {
            load_user_stress_file(&f, &mut out)?;
        }
    } else {
        load_user_stress_file(path, &mut out)?;
    }
    Ok(out)
}

fn load_stress_text(txt: &str, out: &mut HashMap<String, usize>) {
    load_stress_text_opts(txt, out, true);
}

/// Dict lexicon has multiple homograph stresses; prefer the first (lowest
/// vowel ordinal) variant, matching common citation forms, while curated
/// overrides later use `overwrite = true`.
fn load_stress_text_first(txt: &str, out: &mut HashMap<String, usize>) {
    load_stress_text_opts(txt, out, false);
}

#[inline]
fn lower_cyr_pair(b1: u8, b2: u8) -> Option<(u8, u8)> {
    if b1 == 0xd0 {
        if (0x90..=0x9f).contains(&b2) {
            return Some((0xd0, b2 + 0x20));
        }
        if b2 == 0x81 {
            return Some((0xd1, 0x91));
        }
        if (0xa0..=0xaf).contains(&b2) {
            return Some((0xd1, b2 - 0x20));
        }
        if (0xb0..=0xbf).contains(&b2) {
            return Some((0xd0, b2));
        }
        return None;
    }
    if b1 == 0xd1 {
        if (0x80..=0x8f).contains(&b2) || b2 == 0x91 {
            return Some((0xd1, b2));
        }
        return None;
    }
    None
}

#[inline]
fn is_vowel_pair(b1: u8, b2: u8) -> bool {
    match (b1, b2) {
        (0xd0, 0xb0) | (0xd0, 0xb5) | (0xd0, 0xb8) | (0xd0, 0xbe) => true,
        (0xd1, 0x91) | (0xd1, 0x83) | (0xd1, 0x8b) | (0xd1, 0x8d) | (0xd1, 0x8e) | (0xd1, 0x8f) => {
            true
        }
        _ => false,
    }
}

/// Fast byte-level parser for the marked stress TSV format
/// (`сло+во` / `сло\u{0301}во`, one entry per line, optional `#` comments).
fn load_stress_text_opts(txt: &str, out: &mut HashMap<String, usize>, overwrite: bool) {
    let bytes = txt.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    let mut word: Vec<u8> = Vec::with_capacity(32);
    let mut vowel_ord = 0usize;
    let mut stress: Option<usize> = None;
    let mut ok = true;
    let mut started = false;
    let flush = |word: &mut Vec<u8>,
                 ok: &mut bool,
                 stress: &mut Option<usize>,
                 out: &mut HashMap<String, usize>| {
        if *ok && !word.is_empty() {
            if let Some(st) = *stress {
                // Bytes were only appended after validating a Cyrillic pair.
                let w = unsafe { String::from_utf8_unchecked(word.clone()) };
                if overwrite {
                    out.insert(w, st);
                } else {
                    out.entry(w).or_insert(st);
                }
            }
        }
        word.clear();
        *ok = true;
        *stress = None;
    };
    while i < n {
        let b = bytes[i];
        if b == b'\n' || b == b'\r' {
            flush(&mut word, &mut ok, &mut stress, out);
            vowel_ord = 0;
            started = false;
            i += 1;
            continue;
        }
        if !started {
            if b == b'#' {
                while i < n && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if b == b' ' || b == b'\t' {
                i += 1;
                continue;
            }
            started = true;
        }
        if b == b'\t' {
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'+' {
            if vowel_ord == 0 {
                ok = false;
            } else {
                stress = Some(vowel_ord - 1);
            }
            i += 1;
            continue;
        }
        if b == 0xcc && i + 1 < n && bytes[i + 1] == 0x81 {
            if vowel_ord == 0 {
                ok = false;
            } else {
                stress = Some(vowel_ord - 1);
            }
            i += 2;
            continue;
        }
        if b >= 0xc0 {
            if i + 1 >= n {
                ok = false;
                i += 1;
                continue;
            }
            let b2 = bytes[i + 1];
            match lower_cyr_pair(b, b2) {
                Some((l1, l2)) => {
                    word.push(l1);
                    word.push(l2);
                    if is_vowel_pair(l1, l2) {
                        vowel_ord += 1;
                    }
                }
                None => {
                    ok = false;
                }
            }
            i += 2;
            continue;
        }
        // Any other ASCII character makes the line invalid (matching the
        // strict marked-stress format).
        ok = false;
        i += 1;
    }
    flush(&mut word, &mut ok, &mut stress, out);
}

pub fn write_wav(path: &Path, sr: u32, samples: &[i16]) -> Result<(), String> {
    use std::io::Write;
    let mut f = fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let data_len = (samples.len() * 2) as u32;
    let mut h = Vec::with_capacity(44);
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
    f.write_all(&h).map_err(|e| e.to_string())?;
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for &s in samples {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    f.write_all(&bytes).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn pack() -> Option<Pack> {
        let dir = std::env::var("TREMOLA_TEST_PACK").ok()?;
        if dir.is_empty() {
            return None;
        }
        Some(Pack::load(&PathBuf::from(dir)).expect("load test pack"))
    }

    macro_rules! test_pack {
        () => {
            match pack() {
                Some(p) => p,
                None => {
                    eprintln!("skipping: TREMOLA_TEST_PACK is not set");
                    return;
                }
            }
        };
    }

    #[test]
    fn pack_loads_engine_tables() {
        let p = test_pack!();
        assert_eq!(p.manifest.sample_rate, 22050);
        assert_eq!(p.unit_count, 642);
        assert_eq!(p.voices().len(), 10);
        let e = p.engine.as_ref().expect("engine.json");
        assert_eq!(e.allophon.pitch_table.len(), 29);
        assert_eq!(e.allophon.fill_table.len(), 104);
        assert_eq!(e.presets.len(), 10);
    }

    #[test]
    fn privet_mir_records_match_model() {
        let p = test_pack!();
        let cl = p.text_to_clauses("Привет, мир!");
        assert_eq!(cl.len(), 2);
        let ids1: Vec<&str> = cl[0].iter().map(|r| r.unit.as_str()).collect();
        assert_eq!(
            ids1,
            vec![
                "100000", "110001", "620204", "620707", "931616", "560404", "851610", "100000",
                "120003"
            ]
        );
        let ids2: Vec<&str> = cl[1].iter().map(|r| r.unit.as_str()).collect();
        assert_eq!(ids2, vec!["430001", "831915", "610403"]);
    }

    #[test]
    fn command_and_preset_parse() {
        let p = test_pack!();
        let (par, speech) = p.parse_commands("{ Тембр 0 Скорость 9 } Привет");
        assert_eq!(par.timbre, 0);
        assert_eq!(par.speed, 9);
        assert_eq!(speech.trim(), "Привет");
        let (par, _) = p.parse_commands("{ Петрович } Привет");
        assert_eq!(par.timbre, 2);
        assert_eq!(par.speed, 5);
        let (par, _) = p.parse_commands("{ Диктор } Привет");
        assert_eq!(par.timbre, 1);
    }

    #[test]
    fn internal_privet_mir_matches_reference_prefix() {
        let p = test_pack!();
        let opts = SynthOptions::default();
        let internal = p.synthesize_internal("Привет, мир!", &opts).unwrap();
        assert_eq!(internal.len(), 19693);
        assert_eq!(internal[0], 0x80);
        assert_eq!(internal[8494], 0x7f);
        assert_eq!(internal[8495], 0x80);
        assert_eq!(internal[14743], 0x80);
        assert!(internal[14744..].starts_with(&[0x64, 0x55, 0x48, 0x3b]));
    }

    #[test]
    fn stress_lexicon_and_morphology() {
        let p = test_pack!();
        assert!(
            p.stress.len() > 150_000,
            "stress entries: {}",
            p.stress.len()
        );
        assert_eq!(p.stress.get("стоит"), Some(&1));
        assert_eq!(p.stress.get("дела"), Some(&0));
        assert_eq!(p.stress.get("человек"), Some(&2));
        assert_eq!(p.rule_stress("окнам"), Some(0));
        assert_eq!(p.rule_stress("окнами"), Some(0));
        assert_eq!(p.rule_stress("волокнам"), Some(1));
        assert_eq!(p.rule_stress("граждане"), Some(0));
        assert_eq!(p.rule_stress("граждан"), Some(0));
        assert_eq!(p.rule_stress("дрожжей"), Some(1));
        assert_eq!(p.rule_stress("машины"), Some(1));
        assert_eq!(p.rule_stress("делаю"), Some(0));
        let g = p
            .engine
            .as_ref()
            .unwrap()
            .builtin
            .as_ref()
            .unwrap()
            .g2p
            .as_ref()
            .unwrap();
        let rule_fn = |w: &str| p.rule_stress(w);
        let ph_chel = builtin_front::text_to_phone_clauses(
            "человека",
            &p.stress,
            None,
            &p.own_stress_exact,
            &p.own_stress_prefix,
            &rule_fn,
            g,
        );
        assert!(!ph_chel.is_empty() && !ph_chel[0].is_empty());
        let ph_myag = builtin_front::text_to_phone_clauses(
            "мягких",
            &p.stress,
            None,
            &p.own_stress_exact,
            &p.own_stress_prefix,
            &rule_fn,
            g,
        );
        assert!(!ph_myag.is_empty() && !ph_myag[0].is_empty());
        let ph_gosp = builtin_front::text_to_phone_clauses(
            "господа",
            &p.stress,
            None,
            &p.own_stress_exact,
            &p.own_stress_prefix,
            &rule_fn,
            g,
        );
        assert!(!ph_gosp.is_empty() && !ph_gosp[0].is_empty());
    }

    #[test]
    fn builtin_latin_owndict_and_default_terminal() {
        let p = test_pack!();
        let g = p
            .engine
            .as_ref()
            .unwrap()
            .builtin
            .as_ref()
            .unwrap()
            .g2p
            .as_ref()
            .unwrap();
        let rule_fn = |w: &str| p.rule_stress(w);
        let to_hex = |v: Vec<u8>| v.iter().map(|b| format!("{:02x}", b)).collect::<String>();
        let one = |txt: &str| {
            let c = builtin_front::text_to_phone_clauses(
                txt,
                &p.stress,
                None,
                &p.own_stress_exact,
                &p.own_stress_prefix,
                &rule_fn,
                g,
            );
            assert_eq!(c.len(), 1, "{txt}");
            to_hex(c[0].clone())
        };
        assert_eq!(one("Hello"), "2803340e02002b");
        assert_eq!(one("world"), "060134080e1b2b");
        assert_eq!(one("Test"), "1b0334231b2b");
        assert_eq!(one("123"), "231b01342a1506023420021e2a1b0d05342b");
        assert_eq!(one("Привет"), "1a0d050b03341b2b");
        assert_eq!(one("Да."), "1502342d");
        assert!(p.owndict.len() > 2000);
        assert_eq!(p.apply_owndict("желтый"), "жёлтый");
        assert_eq!(p.own_stress_exact.get("саможаление"), Some(&7));
        assert_eq!(p.own_stress_exact.get("сужденное"), Some(&1));
        assert!(p
            .own_stress_prefix
            .iter()
            .any(|(k, pos)| k == "одержа" && *pos == 5));
        assert!(p
            .own_stress_prefix
            .iter()
            .any(|(k, pos)| k == "жизнедатель" && *pos == 6));
        assert_eq!(one("желтый"), "0903340e1b040a2b");
        assert_eq!(one("1-й"), "0a2b");
        assert_eq!(one("21-й"), "0a2b");
        assert_eq!(one("1"), "02180534102b");
        assert_eq!(one("й"), "051c0802341b1c020a032b");
        let lead = builtin_front::text_to_phone_clauses(
            "-й",
            &p.stress,
            None,
            &p.own_stress_exact,
            &p.own_stress_prefix,
            &rule_fn,
            g,
        );
        assert_eq!(lead.len(), 2);
        assert_eq!(to_hex(lead[0].clone()), "2b");
        assert_eq!(to_hex(lead[1].clone()), "051c0802341b1c020a032b");
    }

    #[test]
    fn builtin_frontend_p02_p03_phones() {
        let p = test_pack!();
        let g = p
            .engine
            .as_ref()
            .unwrap()
            .builtin
            .as_ref()
            .unwrap()
            .g2p
            .as_ref()
            .unwrap();
        let rule_fn = |w: &str| p.rule_stress(w);
        let to_hex = |v: Vec<u8>| v.iter().map(|b| format!("{:02x}", b)).collect::<String>();
        let p2 = builtin_front::text_to_phone_clauses(
            "Как дела?",
            &p.stress,
            None,
            &p.own_stress_exact,
            &p.own_stress_prefix,
            &rule_fn,
            g,
        );
        assert_eq!(p2.len(), 1);
        assert_eq!(to_hex(p2[0].clone()), "1c02341c2a1803340e022c");
        let p3 = builtin_front::text_to_phone_clauses(
            "Сколько стоит этот дом?",
            &p.stress,
            None,
            &p.own_stress_exact,
            &p.own_stress_prefix,
            &rule_fn,
            g,
        );
        assert_eq!(p3.len(), 1);
        assert_eq!(
            to_hex(p3[0].clone()),
            "231c0134111c022a231b020a05341b2a03341b021b2a1501340f2c"
        );
    }

    #[test]
    fn builtin_preset_renders_and_stream_cancel() {
        let p = test_pack!();
        let opts = SynthOptions::default();
        let raw = p
            .synthesize_raw("{ Петрович } Привет, мир!", &opts)
            .unwrap();
        assert!(raw.len() > 40000);
        assert_eq!(raw[0], 0x80);
        let samples = p.synthesize("{ Петрович } Привет, мир!", &opts).unwrap();
        assert_eq!(samples.len(), raw.len());
        assert_eq!(samples[0], 0);
        let cancel = AtomicBool::new(false);
        let mut got: Vec<i16> = Vec::new();
        let mut chunks = 0usize;
        let res = p
            .stream(
                "{ Петрович } Привет, мир!",
                &opts,
                &cancel,
                |c| {
                    got.extend_from_slice(c);
                    chunks += 1;
                    if chunks >= 2 {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    true
                },
            )
            .unwrap();
        assert!(res.cancelled);
        assert!(got.len() < samples.len());
        assert_eq!(chunks, 2);
        assert_eq!(&got[..], &samples[..got.len()]);
    }

    #[test]
    fn volume_scales_and_stream_cancel() {
        let p = test_pack!();
        let opts = SynthOptions {
            volume: 0.8,
            ..Default::default()
        };
        let s = p.synthesize("Привет", &opts).unwrap();
        let opts2 = SynthOptions {
            volume: 0.4,
            ..Default::default()
        };
        let s2 = p.synthesize("Привет", &opts2).unwrap();
        let m1 = s.iter().map(|v| (*v as i32).abs()).max().unwrap();
        let m2 = s2.iter().map(|v| (*v as i32).abs()).max().unwrap();
        assert!(m1 > m2 && m2 > 0);
        let cancel = AtomicBool::new(false);
        let mut chunks = 0usize;
        let r = p
            .stream(
                "Привет, мир!",
                &SynthOptions {
                    chunk_samples: 441,
                    ..Default::default()
                },
                &cancel,
                |_| {
                    chunks += 1;
                    if chunks == 2 {
                        cancel.store(true, Ordering::Relaxed);
                    }
                    true
                },
            )
            .unwrap();
        assert!(r.cancelled);
        assert_eq!(chunks, 2);
    }

    #[test]
    fn stem_alternating_noun_paradigms_resolve() {
        let p = test_pack!();
        let cases: &[(&str, usize)] = &[
            ("аристотель", 2),
            ("аристотеля", 2),
            ("аристотелями", 2),
            ("грек", 0),
            ("грека", 0),
            ("греками", 0),
            ("демокрит", 2),
            ("демокрита", 2),
            ("демокритами", 2),
            ("дите", 1),
            ("египтянин", 2),
            ("египтянина", 2),
            ("египтяне", 2),
            ("египтянами", 2),
            ("пифагориец", 3),
            ("пифагорийца", 3),
            ("пифагорийцами", 3),
            ("платон", 1),
            ("платона", 1),
            ("платонами", 1),
            ("тактик", 0),
            ("тактика", 0),
            ("тактиками", 0),
            ("штраус", 0),
            ("штрауса", 0),
            ("штраусами", 0),
        ];
        for &(w, st) in cases {
            assert_eq!(p.stress.get(w), Some(&st), "{w}");
        }
    }

    #[test]
    fn frontend_fixture_p01_p08_exact() {
        let p = test_pack!();
        let fixture = match std::env::var("TREMOLA_REF_RECORDS") {
            Ok(f) if !f.is_empty() => f,
            _ => {
                eprintln!("skipping: TREMOLA_REF_RECORDS is not set");
                return;
            }
        };
        let front = p.front.as_ref().expect("front tables");
        let seg8t = p.seg8_tables.as_ref().expect("seg8 tables");
        let txt = std::fs::read_to_string(&fixture).unwrap();
        let j: serde_json::Value = serde_json::from_str(&txt).unwrap();
        let obj = j.as_object().unwrap();
        let mut phones_ok = 0usize;
        let mut recs_ok = 0usize;
        for (name, item) in obj {
            let text = item["text"].as_str().unwrap_or("");
            let exp_phones: Vec<String> = item["phones"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_str().unwrap().to_string())
                .collect();
            let got = front.text_to_phones(text);
            let got_s: Vec<String> = got.iter().map(|x| front_tables::from_cp1251(x)).collect();
            assert_eq!(got_s, exp_phones, "phones {name}");
            phones_ok += 1;
            let exp_clauses = item["clauses"].as_array().unwrap();
            assert_eq!(got.len(), exp_clauses.len(), "clauses {name}");
            for (ci, exp) in exp_clauses.iter().enumerate() {
                let recs = seg8::generate_records_phone(seg8t, &got[ci], None, 1, 5);
                let exp = exp.as_array().unwrap();
                assert_eq!(recs.len(), exp.len(), "rec count {name} c{ci}");
                for (ri, e) in exp.iter().enumerate() {
                    let r = &recs[ri];
                    assert_eq!(
                        r.unit,
                        e["unit"].as_str().unwrap(),
                        "unit {name} c{ci} r{ri}"
                    );
                    assert_eq!(r.a, e["a"].as_i64().unwrap() as i32, "a {name} c{ci} r{ri}");
                    assert_eq!(
                        r.p1.filter(|&x| x > 0),
                        e["p1"].as_i64().map(|x| x as i32),
                        "p1 {name} c{ci} r{ri}"
                    );
                    assert_eq!(
                        r.p2.filter(|&x| x > 0),
                        e["p2"].as_i64().map(|x| x as i32),
                        "p2 {name} c{ci} r{ri}"
                    );
                }
                recs_ok += 1;
            }
        }
        assert_eq!(phones_ok, 8);
        assert_eq!(recs_ok, 15);
    }

    #[test]
    fn frontend_question_type2_records_exact() {
        let p = test_pack!();
        let front = p.front.as_ref().unwrap();
        let seg8t = p.seg8_tables.as_ref().unwrap();
        let ph = &front.text_to_phones("Как дела?")[0];
        let cd = seg8::classify(ph);
        assert_eq!((cd.b7d6, &cd.classes[..3]), (0, &[3, 4, 2][..]));
        let recs = seg8::generate_records_phone(seg8t, ph, None, 1, 5);
        let got: Vec<(String, i32, Option<i32>, Option<i32>)> = recs
            .iter()
            .map(|r| {
                (
                    r.unit.clone(),
                    r.a,
                    r.p1.filter(|&x| x > 0),
                    r.p2.filter(|&x| x > 0),
                )
            })
            .collect();
        let exp: Vec<(String, i32, Option<i32>, Option<i32>)> = vec![
            ("100000".into(), 80, None, None),
            ("130001".into(), 80, None, None),
            ("811010".into(), 100, Some(95), Some(80)),
            ("000100".into(), 80, Some(80), Some(67)),
            ("030001".into(), 80, None, None),
            ("000100".into(), 80, Some(67), Some(60)),
            ("050004".into(), 80, None, None),
            ("851611".into(), 119, Some(60), Some(60)),
            ("520401".into(), 100, Some(60), Some(60)),
            ("911118".into(), 155, Some(60), Some(60)),
        ];
        assert_eq!(got, exp);
        let ph2 = &front.text_to_phones("Кто же это?")[0];
        let recs2 = seg8::generate_records_phone(seg8t, ph2, None, 1, 5);
        assert_eq!(recs2.len(), 11);
        assert_eq!(
            (recs2[7].unit.as_str(), recs2[7].p1, recs2[7].p2),
            ("851610", Some(67), Some(60))
        );
    }

    #[test]
    fn frontend_prestress_yo_and_morphology() {
        let p = test_pack!();
        let s = p.prestress_text("объём лёгких человека около четырёх литров");
        for w in [
            "объё+м",
            "лё+гких",
            "челове+ка",
            "о+коло",
            "четырё+х",
            "ли+тров",
        ] {
            assert!(s.contains(w), "missing {w} in {s}");
        }
        let a = p
            .synthesize_internal("Как дела?", &SynthOptions::default())
            .unwrap();
        let b = p
            .synthesize_internal("как дела?", &SynthOptions::default())
            .unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn allophon_source_tail_pads_with_silence() {
        let p = test_pack!();
        let eng = p.engine.as_ref().unwrap();
        let params = engine::Params::default();
        let rec = Record {
            unit: "911016".into(),
            a: 90,
            p1: Some(4),
            p2: Some(4),
        };
        let out = engine::render_clause(&eng.allophon, &[rec], &p.payloads, &params);
        assert_eq!(out.len(), 1036 + eng.allophon.tail_0x7f_bytes);
        assert_eq!(&out[1001..1004], &[0x80, 0x80, 0x80]);
    }

    #[test]
    fn frontend_abbrev_hyphen_suffix_frontend_exact() {
        let p = test_pack!();
        let front = p.front.as_ref().expect("front tables");
        let cases: &[(&str, &[&str])] = &[
            (
                "т.е+. э+то т.д., у+л. ле+нина, д. 5.",
                &[
                    "# тава+р'ьщ' э+та та+г да>л'ь('э #,",
                    "# у<л #.\\",
                    "# л'э-н'ьна #,\\",
                    "# дру2г'и+('э п'а<т' #.",
                ],
            ),
            (
                "см. ри+с. 2, г. москва+.",
                &[
                    "# э<см #.\\",
                    "# р'и<с #.\\",
                    "# два- #,\\",
                    "# го+рът масква< #.",
                ],
            ),
            (
                "кто+-то+, како+е-ли+бо, что+-нибу+дь, всё+-та+ки.",
                &[
                    "# кто>та #,",
                    "# како>('ьл'ьба #,",
                    "# што н'и>бу1т' #,",
                    "# фс'о<тък'и #.",
                ],
            ),
            ("см и+ лд и+ бг.", &["# э+см ы э+л'т ы бэ<к #."]),
            (
                "де+-юре+, де+-фа+кто, па+-де+-де+.",
                &["# д'э й'у>р'э #,", "# д'э фа>кта #,", "# па+ д'э<д'э #."],
            ),
        ];
        for (pre, exp) in cases {
            let got = front.text_to_phones(pre);
            let got_s: Vec<String> = got.iter().map(|x| front_tables::from_cp1251(x)).collect();
            assert_eq!(
                got_s,
                exp.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                "phones for {pre}"
            );
        }
        assert!(front.text_to_phones("приве+т").is_empty());
        assert_eq!(front.text_to_phones("пр+ивет.").len(), 1);
        assert_eq!(front.text_to_phones("приве+т.").len(), 1);
        let _ = p.prestress_text("Т.е. это т.д., ул. Ленина, д. 5.");
    }

    #[test]
    fn frontend_public_preprocessing_and_latin_audio_parity() {
        let p = test_pack!();
        let opts = SynthOptions::default();
        let i = |t: &str| p.synthesize_internal(t, &opts).unwrap();

        // Character mapping, stress preprocessing and Latin rules.
        assert_eq!(normalize_front_chars("А=Б."), "а,б.");
        assert_eq!(normalize_front_chars("Привет — мир."), "привет мир.");
        assert_eq!(drop_number_before_comma("2, привет."), ", привет.");
        assert_eq!(p.prestress_for_frontend("пр+ивет."), "пр+ивет.");
        assert_eq!(p.prestress_for_frontend("привет+мир."), "приве+т+мир.");
        assert_eq!(p.prestress_for_frontend("=привет."), "=привет.");
        assert_eq!(p.prestress_for_frontend("привет…"), "привет…");
        assert_eq!(latin_single_letter('a'), "а");
        assert_eq!(latin_single_letter('b'), "би+");
        assert_eq!(latin_single_letter('u'), "ю+у");
        assert_eq!(transliterate_latin("a"), "а");
        assert_eq!(transliterate_latin("u"), "ю+у");
        assert_eq!(transliterate_latin("a+b"), "э+й би+");
        assert_eq!(transliterate_latin("HELLO"), "хэ+лоу");
        assert_eq!(transliterate_latin("Linux"), "ли+накс");
        assert_eq!(transliterate_latin("music"), "мю+узик");
        assert_eq!(transliterate_latin("fun"), "фа+н");
        assert_eq!(transliterate_latin("sun"), "са+н");

        // Empty clauses between repeated punctuation are preserved for the
        // public frontend path and collapsed by direct record lookup.
        let front = p.front.as_ref().expect("front tables");
        assert_eq!(front.text_to_phones_preserve_empty("а,,б.").len(), 3);
        assert_eq!(front.text_to_phones("а,,б.").len(), 2);

        // Public-layer audio equivalences from reference probes.
        assert_eq!(i("а=б."), i("а, б."));
        assert_eq!(i("А=Б."), i("а, б."));
        assert_eq!(i("а==б."), i("а,,б."));
        assert_eq!(i("а= =б."), i("а,,б."));
        assert_eq!(i("2=2."), i("2, 2."));
        assert_eq!(i("2, привет."), i(",привет."));
        assert_eq!(i("Привет"), i("Привет,"));
        assert_eq!(i("Привет..."), i("Привет."));
        assert_eq!(i("Как дела.").len(), 10025);
        assert!(i("2").is_empty());
        assert_eq!(i("2.").len(), 6340);
        assert_eq!(i("Linux."), i("ли+накс."));
        assert_eq!(i("linux."), i("ли+накс."));
        assert_eq!(i("music."), i("мю+узик."));
        assert_eq!(i("u."), i("ю+у."));
        assert_eq!(i("a."), i("а."));
        assert_eq!(i("b."), i("би+."));
        assert_eq!(i("fun."), i("фа+н."));
        assert_eq!(i("sun."), i("са+н."));
        assert_eq!(i("Hello."), i("хэ+лоу."));
        assert_eq!(i("world."), i("во+рлд."));
        assert_eq!(i("test."), i("тэ+ст."));
        assert_eq!(i("Speech."), i("спи+ч."));
    }

    #[test]
    fn frontend_english_exception_rules_and_audio_parity() {
        let p = test_pack!();
        let Some(en) = p.en_front.as_ref() else {
            eprintln!("skipping: pack has no English frontend table");
            return;
        };
        // Probe words, unknown words, acronyms, punctuation and mixed text.
        assert_eq!(en.transliterate("Linux"), "ли+накс");
        assert_eq!(en.transliterate("music"), "мю+узик");
        assert_eq!(en.transliterate("u"), "ю+у");
        assert_eq!(
            en.transliterate("The quick brown fox"),
            "за куи+к бра+ун фо+кс"
        );
        assert_eq!(en.transliterate("Hello world"), "хэ+лоу во+рлд");
        assert_eq!(en.transliterate("unknownword"), "анно+унворд");
        assert_eq!(en.transliterate("blorptastic"), "бло+рптэстик");
        assert_eq!(en.transliterate("qwerty"), "кво+рти");
        assert_eq!(en.transliterate("xyzzy"), "зи+зи");
        assert_eq!(en.transliterate("IBM"), "а+й би э+м");
        assert_eq!(en.transliterate("x-ray"), "э+кс рэ+й");
        assert_eq!(en.transliterate("don't"), "до+унт");
        assert_eq!(en.transliterate("HELLO, WORLD!"), "хэ+лоу, во+рлд!");
        assert_eq!(en.transliterate("Привет hello мир"), "Привет хэ+лоу мир");
        assert_eq!(en.transliterate("2nd"), "сэ+кэнд");
        // English audio matches pre-stressed Cyrillic input on both paths.
        let opts = SynthOptions::default();
        let i = |t: &str| p.synthesize_internal(t, &opts).unwrap();
        assert_eq!(i("unknownword."), i("анно+унворд."));
        assert_eq!(i("qwerty."), i("кво+рти."));
        assert_eq!(i("The quick brown fox."), i("за куи+к бра+ун фо+кс."));
        assert_eq!(i("don't."), i("до+унт."));
        assert_eq!(i("Linux music."), i("ли+накс мю+узик."));
        let opts_b = SynthOptions {
            voice: Some("petrovich".into()),
            ..Default::default()
        };
        let ib = |t: &str| p.synthesize_internal(t, &opts_b).unwrap();
        assert_eq!(ib("unknownword."), ib("анно+унворд."));
        assert_eq!(ib("Hello world!"), ib("хэ+лоу во+рлд!"));
    }

    #[test]
    fn frontend_edge_bog_upper_equals_digits_exact() {
        let p = test_pack!();
        let front = p.front.as_ref().expect("front tables");
        let seg8t = p.seg8_tables.as_ref().expect("seg8 tables");
        let phones: &[(&str, &[&str])] = &[
            ("Бог.", &["# бо<х #.\\"]),
            ("Бога.", &["# бо<hа #.\\"]),
            ("БОГ.", &["# бэ+ о+ гэ< #."]),
            ("Бог идёт.", &["# бо+х ы<д'ьт #."]),
            ("АБВ.", &["# а+ бэ+ вэ< #."]),
            ("АБв.", &["# а+ бэ+ вэ< #."]),
            ("аБв.", &["# а<пф #.\\"]),
            ("А.", &["# а< #.\\"]),
            ("АБ.", &["# а+ бэ< #."]),
            ("Й.", &["# и кра<ткъ('э #."]),
            ("й.", &["# икра<ткъ('э #.\\"]),
            ("Ъ.", &["# тв'о+рдъй' зна<к #."]),
            ("ъ.", &["# тв'о<рдъй'знък #.\\"]),
            ("Ь.", &["# м'а+х'к'ьй' зна<к #."]),
            ("ь.", &["# м'а<х'к'ьй'знък #.\\"]),
            ("а=б.", &["# а равно<п #."]),
            ("2=2.", &["# два+ равно+ два< #."]),
            ("а+2.", &["# а пл'у+з два< #."]),
            ("а+б.", &["# а<п #.\\"]),
            ("2 + 2.", &["# два+ два< #."]),
            ("Ё1.", &["# й'о+ пл'у+с ад'и<н #."]),
            ("Ё.", &["# й'о< #.\\"]),
            ("ё.", &["# й'о< #.\\"]),
            ("1А.", &["# ад'и<н #.\\"]),
            ("А1Б.", &["# а+ ад'и<н #."]),
            ("1-й.", &["# ад'и-н #-\\", "# икра<ткъ('э #.\\"]),
            ("2-я.", &["# два- #-\\", "# й'а< #.\\"]),
            ("1-го.", &["# ад'и-н #-\\"]),
            ("1-го,", &["# ад'и-н #-\\", "# го- #,\\"]),
            ("1-го. 2.", &["# ад'и-н #-\\", "# го+ръд два< #."]),
        ];
        for (text, exp) in phones {
            let got = front.text_to_phones(text);
            let got_s: Vec<String> = got.iter().map(|x| front_tables::from_cp1251(x)).collect();
            assert_eq!(
                got_s,
                exp.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                "phones for {text}"
            );
        }
        let recs: &[(&str, &[(&str, i32, Option<i32>, Option<i32>)])] = &[
            (
                "Бог.",
                &[
                    ("000300", 80, Some(67), Some(67)),
                    ("010002", 80, None, None),
                    ("861110", 135, Some(67), Some(60)),
                    ("540203", 100, None, None),
                ],
            ),
            (
                "БОГ.",
                &[
                    ("000300", 80, Some(67), Some(80)),
                    ("010001", 80, None, None),
                    ("851111", 108, Some(80), Some(95)),
                    ("861110", 108, Some(95), Some(90)),
                    ("000100", 80, Some(90), Some(64)),
                    ("030001", 80, None, None),
                    ("851018", 204, Some(64), Some(60)),
                ],
            ),
            (
                "АБВ.",
                &[
                    ("811811", 100, Some(67), Some(95)),
                    ("000100", 80, Some(95), Some(90)),
                    ("010001", 80, None, None),
                    ("851111", 90, Some(90), Some(90)),
                    ("510401", 100, Some(90), Some(64)),
                    ("851118", 204, Some(64), Some(60)),
                ],
            ),
            (
                "а=б.",
                &[
                    ("911815", 105, Some(95), Some(95)),
                    ("610707", 100, None, None),
                    ("911511", 105, Some(90), Some(90)),
                    ("510101", 100, Some(90), Some(70)),
                    ("420001", 100, Some(70), Some(60)),
                    ("861311", 119, Some(60), Some(60)),
                    ("100000", 100, None, None),
                    ("110003", 100, None, None),
                ],
            ),
        ];
        for (text, exp) in recs {
            let ph = &front.text_to_phones(text)[0];
            let got = seg8::generate_records_phone(seg8t, ph, None, 1, 5);
            let got_v: Vec<(String, i32, Option<i32>, Option<i32>)> = got
                .iter()
                .map(|r| {
                    (
                        r.unit.clone(),
                        r.a,
                        r.p1.filter(|&x| x > 0),
                        r.p2.filter(|&x| x > 0),
                    )
                })
                .collect();
            let exp_v: Vec<(String, i32, Option<i32>, Option<i32>)> = exp
                .iter()
                .map(|&(u, a, p1, p2)| (u.to_string(), a, p1, p2))
                .collect();
            assert_eq!(got_v, exp_v, "records for {text}");
        }
    }

    #[test]
    fn stress_dict_homograph_priority() {
        let p = test_pack!();
        let exp = [
            ("кремень", "креме+нь"),
            ("пища", "пища+"),
            ("пристав", "приста+в"),
            ("сорок", "со+рок"),
            ("полон", "по+лон"),
            ("четыре", "четы+ре"),
            ("уголь", "у+голь"),
            ("пропасть", "про+пасть"),
            ("босый", "бо+сый"),
            ("съезжая", "съезжа+я"),
            ("приезжая", "приезжа+я"),
            ("умно", "умно+"),
            ("холодно", "хо+лодно"),
            ("волос", "воло+с"),
            ("копи", "копи+"),
            ("чернеть", "черне+ть"),
            ("потупить", "поту+пить"),
        ];
        for (w, want) in exp {
            let got = p.prestress_text(w);
            assert_eq!(got, want, "stress for {w}");
        }
    }
}
