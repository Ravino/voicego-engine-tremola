//! Clean-room Rust port of the frontend frontend (seg12 text/clause split,
//! seg4 word preparation/postprocessing, seg7 Russian number expansion).
//! Works on CP1251 byte strings like the 16-bit converter; rule tables come
//! from the user-local extracted `front` section of frontend_tables.json.
use crate::front_tables::{cp1251, seg5_word_to_phones, Seg5Ctx};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct FrontTables {
    pub vowels_stress: String,
    pub vowel_reduce: Vec<u8>,
    pub voiceless: Vec<u8>,
    pub voiced: Vec<u8>,
    pub particles: Vec<String>,
    pub preps: Vec<String>,
    pub clitics: Vec<String>,
    pub suffix_fragments: Vec<String>,
    pub hyphen_words: Vec<String>,
    pub question_words: Vec<String>,
    pub fixed_vit: String,
    pub fixed_ni: String,
    pub fixed_nu: String,
    #[serde(default)]
    pub abbrev_sources: Vec<String>,
    #[serde(default)]
    pub abbrev_replacements: Vec<String>,
    #[serde(default)]
    pub abbrev_special: Vec<String>,
    #[serde(default)]
    pub hyphen_offsets: Vec<u16>,
    #[serde(default)]
    pub lower_alphabet: String,
    #[serde(default)]
    pub upper_alphabet: String,
    #[serde(default)]
    pub letter_names: Vec<String>,
    #[serde(default)]
    pub letter_names_upper: Vec<String>,
    #[serde(default)]
    pub stress_vowels: String,
}

pub struct FrontCtx {
    pub seg5: Seg5Ctx,
    pub vowels_stress: Vec<u8>,
    pub vowel_reduce: Vec<u8>,
    pub voiceless: Vec<u8>,
    pub voiced: Vec<u8>,
    pub particles: Vec<Vec<u8>>,
    pub preps: Vec<Vec<u8>>,
    pub clitics: Vec<Vec<u8>>,
    pub suffix_fragments: Vec<Vec<u8>>,
    pub hyphen_words: Vec<Vec<u8>>,
    pub question_words: Vec<Vec<u8>>,
    pub fixed_vit: Vec<u8>,
    pub fixed_ni: Vec<u8>,
    pub fixed_nu: Vec<u8>,
    pub abbrev_sources: Vec<Vec<u8>>,
    pub abbrev_replacements: Vec<Vec<u8>>,
    pub abbrev_special: Vec<Vec<u8>>,
    pub hyphen_offsets: Vec<u16>,
    pub lower_alphabet: Vec<u8>,
    pub upper_alphabet: Vec<u8>,
    pub letter_names: Vec<Vec<u8>>,
    pub letter_names_upper: Vec<Vec<u8>>,
    pub stress_vowels: Vec<u8>,
}

fn to_bytes_list(v: &[String]) -> Vec<Vec<u8>> {
    v.iter().map(|s| cp1251(s)).collect()
}
fn wrap_star(s: &[u8]) -> Vec<u8> {
    if s.first() == Some(&b'*') && s.last() == Some(&b'*') {
        s.to_vec()
    } else {
        let mut o = Vec::with_capacity(s.len() + 2);
        o.push(b'*');
        o.extend_from_slice(s);
        o.push(b'*');
        o
    }
}
fn unwrap_phone_word(s: &[u8]) -> &[u8] {
    let mut a = 0usize;
    let mut b = s.len();
    if b > 0 && s[0] == b'*' {
        a = 1;
    }
    if b > a && s[b - 1] == b'\0' {
        b -= 1;
    }
    if b > a && s[b - 1] == b'*' {
        b -= 1;
    }
    &s[a..b]
}

impl FrontTables {
    pub fn into_ctx(self, seg5: Seg5Ctx) -> FrontCtx {
        let vit_raw = cp1251(&self.fixed_vit);
        let ni_raw = cp1251(&self.fixed_ni);
        let nu_raw = cp1251(&self.fixed_nu);
        // The original stores the first clitic as the wrapped "*в'ит'*".
        let fixed_vit = if vit_raw.first() == Some(&b'*') {
            vit_raw
        } else {
            wrap_star(&vit_raw)
        };
        let fixed_ni = if ni_raw.first() == Some(&b'*') {
            ni_raw
        } else {
            wrap_star(&ni_raw)
        };
        let fixed_nu = if nu_raw.first() == Some(&b'*') {
            nu_raw
        } else {
            wrap_star(&nu_raw)
        };
        FrontCtx {
            seg5,
            vowels_stress: cp1251(&self.vowels_stress),
            vowel_reduce: self.vowel_reduce,
            voiceless: self.voiceless,
            voiced: self.voiced,
            particles: to_bytes_list(&self.particles),
            preps: to_bytes_list(&self.preps),
            clitics: to_bytes_list(&self.clitics),
            suffix_fragments: to_bytes_list(&self.suffix_fragments),
            hyphen_words: to_bytes_list(&self.hyphen_words),
            question_words: to_bytes_list(&self.question_words),
            fixed_vit,
            fixed_ni,
            fixed_nu,
            abbrev_sources: to_bytes_list(&self.abbrev_sources),
            abbrev_replacements: to_bytes_list(&self.abbrev_replacements),
            abbrev_special: to_bytes_list(&self.abbrev_special),
            hyphen_offsets: self.hyphen_offsets,
            lower_alphabet: cp1251(&self.lower_alphabet),
            upper_alphabet: {
                let u = cp1251(&self.upper_alphabet);
                if !u.is_empty() {
                    u
                } else {
                    cp1251(&self.lower_alphabet)
                        .iter()
                        .map(|&b| {
                            if (0xe0..=0xff).contains(&b) {
                                b - 0x20
                            } else {
                                b
                            }
                        })
                        .collect()
                }
            },
            letter_names: to_bytes_list(&self.letter_names),
            letter_names_upper: to_bytes_list(&self.letter_names_upper),
            stress_vowels: cp1251(&self.stress_vowels),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RawClause {
    pub body: Vec<u8>,
    pub punct: u8,
    pub has_upper: bool,
}

fn is_punct(c: u8) -> bool {
    matches!(c, b'.' | b',' | b'!' | b'?' | b';' | b':')
}

/// seg12 normalization and clause split.  Maps ё/Ё to '|', splits on
/// punctuation, and appends the '.' sentinel used by seg4.  Case is kept:
/// seg4's own uppercase / letter-name stage lowercases or expands Russian
/// capitals (and sets the clause `has_upper` flag used for question type 2).
fn split_clauses_impl(text: &[u8], keep_empty: bool) -> Vec<RawClause> {
    let mut out = Vec::new();
    let mut body: Vec<u8> = Vec::new();
    for &raw in text {
        let mut b = raw;
        if b == 0xb8 || b == 0xa8 {
            b = b'|';
        }
        // seg12 '-' after a kept ASCII digit ends the clause with punct '-'
        // ("1-2." -> clauses "1" punct '-' and "2" punct '.').
        if b == b'-' && body.last().map(|c| c.is_ascii_digit()).unwrap_or(false) {
            body.push(b'.');
            out.push(RawClause {
                body: std::mem::take(&mut body),
                punct: b'-',
                has_upper: false,
            });
            continue;
        }
        if is_punct(b) {
            if body.iter().any(|&x| x != b' ') {
                body.push(b'.');
                out.push(RawClause {
                    body: std::mem::take(&mut body),
                    punct: b,
                    has_upper: false,
                });
            } else {
                body.clear();
                if keep_empty {
                    out.push(RawClause {
                        body: Vec::new(),
                        punct: b,
                        has_upper: false,
                    });
                }
            }
        } else {
            body.push(b);
        }
    }
    // The original seg12 parser only finalizes clauses at punctuation;
    // trailing text without a terminator is not converted.
    out
}

pub fn split_clauses(text: &[u8]) -> Vec<RawClause> {
    split_clauses_impl(text, false)
}

fn is_word_byte(b: u8) -> bool {
    b >= 0x80 || b == b'+' || b == b'|' || b == b'\'' || b == b'\\' || b == b'2' || b == b'-'
}

/// Convert a digit run to stressed Russian number words (seg7).
pub fn number_words(digits: &[u8]) -> Vec<Vec<u8>> {
    let s = String::from_utf8_lossy(digits);
    if s.len() > 1 && s.starts_with('0') {
        // Leading zeros are expanded digit by digit by the original path.
        let mut out = Vec::new();
        for c in s.chars() {
            let d = (c as u32 - '0' as u32) as u64;
            out.extend_from_slice(&number_words_plain(d, false));
        }
        return out;
    }
    let Ok(n) = s.parse::<u64>() else {
        return Vec::new();
    };
    if n >= 1_000_000_000_000 {
        return vec![cp1251("но+ль")];
    }
    number_words_plain(n, false)
}

fn scale_form(base: &str, gen: &str, pl: &str, triplet: u64) -> Vec<u8> {
    let last2 = triplet % 100;
    let last1 = triplet % 10;
    let s = if (11..=14).contains(&last2) || !(1..=4).contains(&last1) {
        pl
    } else if last1 == 1 {
        base
    } else {
        gen
    };
    cp1251(s)
}

fn triplet_words(mut n: u64, feminine: bool) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let h = (n / 100) as usize;
    if h > 0 {
        const H: [&str; 10] = [
            "",
            "сто+",
            "две+сти",
            "три+ста",
            "четы+реста",
            "пятсо+т",
            "шессо+т",
            "семсо+т",
            "восемсо+т",
            "девятсо+т",
        ];
        out.push(cp1251(H[h]));
        n %= 100;
    }
    if n >= 20 {
        let t = (n / 10) as usize;
        const T: [&str; 10] = [
            "",
            "",
            "два+цать",
            "три+цать",
            "со+рок",
            "пядеся+т",
            "шесдеся+т",
            "се+мьдесят",
            "во+семьдесят",
            "девяно+сто",
        ];
        out.push(cp1251(T[t]));
        n %= 10;
    } else if n >= 10 {
        const TEENS: [&str; 10] = [
            "де+сять",
            "оди+ннацать",
            "двена+цать",
            "трина+цать",
            "четы+рнацать",
            "пятна+цать",
            "шестна+цать",
            "семна+цать",
            "восемна+цать",
            "девятна+цать",
        ];
        out.push(cp1251(TEENS[(n - 10) as usize]));
        return out;
    }
    if n > 0 {
        let one = if feminine { "одна+" } else { "оди+н" };
        let two = if feminine { "две+" } else { "два+" };
        let w = match n {
            1 => one,
            2 => two,
            3 => "три+",
            4 => "четы+ре",
            5 => "пя+ть",
            6 => "ше+сть",
            7 => "се+мь",
            8 => "во+семь",
            9 => "де+вять",
            _ => unreachable!(),
        };
        out.push(cp1251(w));
    }
    out
}

fn number_words_plain(n: u64, _unused: bool) -> Vec<Vec<u8>> {
    if n == 0 {
        return vec![cp1251("но+ль")];
    }
    let mut out = Vec::new();
    let billions = (n / 1_000_000_000) % 1000;
    let millions = (n / 1_000_000) % 1000;
    let thousands = (n / 1000) % 1000;
    let units = n % 1000;
    if billions > 0 {
        if billions != 1 {
            out.extend(triplet_words(billions, false));
        }
        out.push(scale_form(
            "миллиа+рд",
            "миллиа+рда",
            "миллиа+рдов",
            billions,
        ));
    }
    if millions > 0 {
        if millions != 1 {
            out.extend(triplet_words(millions, false));
        }
        out.push(scale_form("миллио+н", "миллио+на", "миллио+нов", millions));
    }
    if thousands > 0 {
        if thousands != 1 {
            out.extend(triplet_words(thousands, true));
        }
        out.push(scale_form("ты+сяча", "ты+сячи", "ты+сяч", thousands));
    }
    if units > 0 {
        out.extend(triplet_words(units, false));
    }
    out
}

fn tokenize_with_numbers(body: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < body.len() {
        let b = body[i];
        if b.is_ascii_digit() {
            let st = i;
            while i < body.len() && body[i].is_ascii_digit() {
                i += 1;
            }
            out.extend(number_words(&body[st..i]));
            continue;
        }
        if b == b' ' || b == b'\t' || is_punct(b) {
            i += 1;
            continue;
        }
        if is_word_byte(b) {
            let st = i;
            while i < body.len() && is_word_byte(body[i]) {
                i += 1;
            }
            let mut w = body[st..i].to_vec();
            // Strip sentence punctuation that may precede/follow a token.
            while w.last().map(|&c| is_punct(c)).unwrap_or(false) {
                w.pop();
            }
            if !w.is_empty() {
                out.push(w);
            }
            continue;
        }
        i += 1;
    }
    out
}

fn insert_default_stress(vowels: &[u8], w: &mut Vec<u8>) {
    if w.contains(&b'+') || w.contains(&b'\\') {
        return;
    }
    for i in 0..w.len() {
        if vowels.contains(&w[i]) {
            w.insert(i + 1, b'+');
            return;
        }
    }
}

fn find_in_list(w: &[u8], list: &[Vec<u8>]) -> Option<usize> {
    list.iter().position(|p| p.as_slice() == w)
}

fn find_subseq(buf: &[u8], pat: &[u8]) -> Option<usize> {
    if pat.is_empty() {
        return Some(0);
    }
    if pat.len() > buf.len() {
        return None;
    }
    (0..=buf.len() - pat.len()).find(|&i| &buf[i..i + pat.len()] == pat)
}

fn phone_last_content(s: &[u8]) -> usize {
    // Original scans from the leading '*' until byte[p+1] == '*'.
    let mut p = 0usize;
    while p + 1 < s.len() && s[p + 1] != b'*' {
        p += 1;
    }
    // If empty "**", p stays at 0.
    if s.get(p + 1) != Some(&b'*') {
        // Fallback: last non-'*' byte before closing star.
        if let Some(q) = s.iter().rposition(|&c| c != b'*' && c != 0) {
            return q;
        }
    }
    p
}

fn next_content_start(s: &[u8]) -> usize {
    if s.first() == Some(&b'*') {
        1
    } else {
        0
    }
}

impl FrontCtx {
    /// seg12 stress-marker filter: '+' (and '\\', '/') is kept only when it
    /// immediately follows a vowel (D0812 set) and it is the first stress
    /// marker in the current space-delimited token.  Other markers are
    /// discarded; seg12 resets the flag on space and at a clause end.
    fn filter_stress_marks(&self, text: &[u8]) -> Vec<u8> {
        let vowels: &[u8] = if self.stress_vowels.is_empty() {
            &self.vowels_stress
        } else {
            &self.stress_vowels
        };
        let mut out = Vec::with_capacity(text.len());
        let mut seen = false;
        for &raw in text {
            let b = if raw == 0xb8 || raw == 0xa8 {
                b'|'
            } else {
                raw
            };
            if b == b'+' || b == b'\\' || b == b'/' {
                let prev = out.last().copied().unwrap_or(0);
                if vowels.contains(&prev) && !seen {
                    out.push(b);
                    seen = true;
                }
                continue;
            }
            out.push(b);
            if b == b' ' || is_punct(b) || b == b'~' {
                seen = false;
            }
        }
        out
    }

    /// seg4 hyphen_words table replacements (before word splitting).
    fn apply_hyphen_words(&self, body: &mut Vec<u8>) {
        let n = self.hyphen_words.len().min(9);
        for di in 0..n {
            let pat = &self.hyphen_words[di];
            if pat.is_empty() {
                continue;
            }
            let Some(pos) = find_subseq(body, pat) else {
                continue;
            };
            let off1 = self.hyphen_offsets.get(2 * di).copied().unwrap_or(0) as usize;
            let off2 = self.hyphen_offsets.get(2 * di + 1).copied().unwrap_or(0) as usize;
            if pos + off1 < body.len() {
                body[pos + off1] = 0xfd;
            }
            if pos + off1 + off2 < body.len() {
                body[pos + off1 + off2] = 0xfd;
            }
            if let Some(k) = body[pos..].iter().position(|&c| c == b'-') {
                let d1 = pos + k;
                body[d1] = b' ';
                if let Some(k2) = body[d1..].iter().position(|&c| c == b'-') {
                    let d2 = d1 + k2;
                    body[d2] = b' ';
                }
            }
        }
    }

    /// seg4 initial Бог pass (0x0a8): for each exact "Бог" the final 'г' is
    /// rewritten to 'х' before a space or the '.' clause sentinel, otherwise
    /// to ASCII 'h' (e.g. "Бог." -> "Бох.", "Бога." -> "Боhа.").
    fn apply_bog(&self, buf: &mut Vec<u8>) {
        let pat = cp1251("Бог");
        let mut search = 0usize;
        while search + pat.len() <= buf.len() {
            let Some(rel) = find_subseq(&buf[search..], &pat) else {
                break;
            };
            let pos = search + rel;
            let after = buf.get(pos + 3).copied().unwrap_or(0);
            buf[pos + 2] = if after == b' ' || after == b'.' {
                0xf5
            } else {
                0x68
            };
            search = pos + 1;
        }
    }

    /// seg4 uppercase / letter-name stage (0x101..0x309): Russian capitals
    /// are lowered, except standalone letters, acronym runs, letters before
    /// digits and capitals before '.' which expand through the upper
    /// letter-name table (entries include trailing separators).  Returns the
    /// "saw an uppercase alphabet byte" flag used for question type 2.
    fn apply_upper(&self, buf: &mut Vec<u8>) -> bool {
        let mut has_upper = false;
        let mut prev_expanded = false;
        let mut i = 0usize;
        while i < buf.len() {
            let c = buf[i];
            let Some(idx) = self.upper_alphabet.iter().position(|&x| x == c) else {
                prev_expanded = false;
                i += 1;
                continue;
            };
            has_upper = true;
            let next = buf.get(i + 1).copied().unwrap_or(0);
            let next_i = next as i8 as i32;
            let mut expand = prev_expanded;
            if !expand {
                if self.upper_alphabet.contains(&next) || (next_i > 0x2f && next_i < 0x3a) {
                    expand = true;
                }
            }
            if expand && next == b'|' {
                expand = false;
            }
            if !expand && next == b'.' {
                expand = true;
                if buf.get(i + 2).copied().unwrap_or(0) != 0 {
                    buf[i + 1] = b' ';
                }
            }
            if expand {
                if let Some(entry) = self.letter_names_upper.get(idx) {
                    if !entry.is_empty() {
                        let elen = entry.len();
                        buf.splice(i..i + 1, entry.iter().copied());
                        prev_expanded = true;
                        i += elen;
                        continue;
                    }
                }
            }
            if let Some(&lc) = self.lower_alphabet.get(idx) {
                buf[i] = lc;
            }
            i += 1;
        }
        has_upper
    }

    /// seg4 '=' / '+' expansion pass (0x318..0x42c).  '=' becomes " равно+ "
    /// and '+' (after space/digit or before a digit) becomes " плю+с "; the
    /// duplicated trailing space is a quirk of the in-place memmove.
    fn apply_equals_plus(&self, buf: &mut Vec<u8>) {
        let mut eq_rep = Vec::with_capacity(8);
        eq_rep.push(b' ');
        eq_rep.extend_from_slice(&cp1251("равно+"));
        eq_rep.push(b' ');
        let mut plus_rep = Vec::with_capacity(7);
        plus_rep.push(b' ');
        plus_rep.extend_from_slice(&cp1251("плю+с"));
        plus_rep.push(b' ');
        let mut i = 0usize;
        while i < buf.len() {
            if buf[i] == b'=' {
                buf.splice(i..i + 1, eq_rep.iter().copied());
            } else if buf[i] == b'+' {
                let prev = if i > 0 { buf[i - 1] as i8 as i32 } else { 0 };
                let next = buf.get(i + 1).copied().unwrap_or(0) as i8 as i32;
                if prev == 0x20 || (prev > 0x2f && prev < 0x3a) || (next > 0x2f && next < 0x3a) {
                    buf.splice(i..i + 1, plus_rep.iter().copied());
                }
            }
            i += 1;
        }
    }

    fn seg4_preprocess(&self, body: &[u8]) -> (Vec<Vec<u8>>, usize, bool) {
        // seg4 preprocessing order: Бог rewrite, uppercase/letter-name stage,
        // '='/'+' expansion, then seg7 digit expansion, hyphen_words and split.
        let mut buf = body.to_vec();
        self.apply_bog(&mut buf);
        let has_upper = self.apply_upper(&mut buf);
        self.apply_equals_plus(&mut buf);
        // Digit runs are expanded by seg7 before hyphen_words and word split.
        let mut expanded = Vec::with_capacity(buf.len() + 16);
        let mut i = 0usize;
        while i < buf.len() {
            if buf[i].is_ascii_digit() {
                let st = i;
                // seg4 blanks the whole token (until space or '.') and
                // replaces it with seg7's expansion of the leading digits.
                let mut te = i;
                while te < buf.len() && buf[te] != b' ' && buf[te] != b'.' {
                    te += 1;
                }
                let mut de = st;
                while de < te && buf[de].is_ascii_digit() {
                    de += 1;
                }
                let ws = number_words(&buf[st..de]);
                expanded.push(b' ');
                for (k, w) in ws.iter().enumerate() {
                    if k > 0 {
                        expanded.push(b' ');
                    }
                    expanded.extend_from_slice(w);
                }
                expanded.push(b' ');
                i = te;
                continue;
            }
            expanded.push(buf[i]);
            i += 1;
        }
        self.apply_hyphen_words(&mut expanded);
        // seg4 word split (0x5f1): stop on space/'.'; hyphens are dropped
        // unless a stress mark was seen, in which case '-' ends the word and
        // the next word keeps a leading '-' if no space follows it.
        let mut words: Vec<Vec<u8>> = Vec::new();
        let b = &expanded;
        let mut i = 0usize;
        while i < b.len() && b[i] == b' ' {
            i += 1;
        }
        loop {
            if i >= b.len() || b[i] == b'.' {
                break;
            }
            let mut w = Vec::new();
            if i > 0 && b[i - 1] == b'-' {
                w.push(b'-');
            }
            let mut seen = false;
            loop {
                if i >= b.len() || b[i] == b' ' || b[i] == b'.' {
                    break;
                }
                let ch = b[i];
                if ch == b'+' || ch == b'\\' {
                    seen = true;
                }
                if ch != b'-' {
                    w.push(ch);
                }
                i += 1;
                if i >= b.len() {
                    break;
                }
                if b[i] == b' ' || b[i] == b'.' {
                    break;
                }
                if seen && b[i] == b'-' {
                    break;
                }
            }
            words.push(w);
            while i < b.len() && (b[i] == b' ' || b[i] == b'-') {
                i += 1;
            }
            if i >= b.len() || b[i] == b'.' {
                break;
            }
        }
        // Clause-final ё marker expands to the stressed letter name "йо+".
        if let Some(last) = words.last_mut() {
            if last.last() == Some(&b'|') {
                last.pop();
                last.extend_from_slice(&cp1251("йо+"));
            }
        }
        let count_after_split = words.len();
        // Per-word preprocessing (0x706): skip words with stress marks;
        // vowel words get '+' after the first vowel; consonant-only words
        // either stay (preps/particles list) or get a letter-name prefix.
        for di in 0..words.len() {
            let is_last = di + 1 == words.len();
            let w = &mut words[di];
            if w.contains(&b'+') || w.contains(&b'\\') {
                continue;
            }
            if let Some(pos) = w.iter().position(|&c| self.vowels_stress.contains(&c)) {
                w.insert(pos + 1, b'+');
                continue;
            }
            if w.is_empty() {
                continue;
            }
            let skip = (!is_last && find_in_list(w, &self.preps).is_some())
                || (di > 0 && find_in_list(w, &self.particles).is_some());
            if skip {
                continue;
            }
            let c0 = w[0];
            if let Some(idx) = self.lower_alphabet.iter().position(|&c| c == c0) {
                if let Some(table) = self.letter_names.get(idx) {
                    if !table.is_empty() {
                        let mut nw = Vec::with_capacity(table.len() + w.len());
                        nw.extend_from_slice(table);
                        if w.len() > 1 {
                            nw.extend_from_slice(&w[1..]);
                        }
                        *w = nw;
                    }
                }
            }
        }
        // Leading hyphen / suffix_fragments merge (0xbab..0xdd6).
        let mut deleted = vec![false; words.len()];
        for di in 0..words.len() {
            if deleted[di] {
                continue;
            }
            let mut s = words[di].clone();
            let mut was_hyphen = false;
            if s.first() == Some(&b'-') {
                s.remove(0);
                was_hyphen = true;
            } else if s.first() == Some(&b' ') {
                s.remove(0);
            }
            if was_hyphen && find_in_list(&s, &self.suffix_fragments).is_some() {
                if let Some(p) = s.iter().position(|&c| c == b'+') {
                    s.remove(p);
                }
                if di > 0 {
                    words[di - 1].extend_from_slice(&s);
                    deleted[di] = true;
                }
            }
            words[di] = s;
        }
        let filtered: Vec<Vec<u8>> = words
            .into_iter()
            .enumerate()
            .filter(|(k, _)| !deleted[*k])
            .map(|(_, w)| w)
            .collect();
        (filtered, count_after_split, has_upper)
    }

    /// seg4: process one clause body (seg12's '.'-terminated buffer) and
    /// punctuation code; returns the seg4 phone string `# ... #`, D4125,
    /// D4124 and the (possibly adjusted) D4123 punctuation.
    pub fn seg4_clause(
        &self,
        body: &[u8],
        punct: u8,
        _has_upper: bool,
    ) -> (Vec<u8>, bool, bool, u8) {
        let (mut words, orig_count, has_upper) = self.seg4_preprocess(body);

        // D4125 is initially just the input backslash flag; the single-word
        // stress rule is applied after the question target pass (seg4 0xb7f).
        let mut d4125 = body.contains(&b'\\');

        // Question edge: first word "а"/"а+" turns '?' into '~' (D4123).
        let mut eff_punct = punct;
        if eff_punct == b'?' {
            if let Some(w0) = words.first() {
                if w0.as_slice() == b"\xe0" || w0.as_slice() == b"\xe0+" {
                    eff_punct = b'~';
                }
            }
        }

        // Question target / D4124 selection (seg4 0x9b5..0xb37).
        let mut d4124 = false;
        let mut target_q: Option<usize> = None;
        let mut li_handled = false;
        if eff_punct == b'?' && !d4125 {
            if let Some(wi) = words
                .iter()
                .position(|w| w.as_slice() == cp1251("ли+").as_slice())
            {
                target_q = Some(wi.saturating_sub(1));
                li_handled = true;
            }
            if !li_handled && has_upper {
                for (wi, w) in words.iter().enumerate() {
                    if find_in_list(w, &self.question_words).is_some() {
                        d4124 = true;
                        target_q = Some(wi);
                        break;
                    }
                }
            }
        }

        if orig_count == 1 && words.first().map(|w| w.contains(&b'+')).unwrap_or(false) {
            d4125 = true;
        }

        // Particle merge into previous word (stripping the particle's '+').
        let mut i = 1usize;
        while i < words.len() {
            if find_in_list(&words[i], &self.particles).is_some() {
                let mut part = words[i].clone();
                if let Some(pos) = part.iter().position(|&c| c == b'+') {
                    part.remove(pos);
                }
                words[i - 1].extend_from_slice(&part);
                words.remove(i);
                if let Some(t) = target_q {
                    if t == i {
                        target_q = Some(i - 1);
                    } else if t > i {
                        target_q = Some(t - 1);
                    }
                }
            } else {
                i += 1;
            }
        }

        // Preposition merge with the following word (first '+' removed),
        // repeated so chains like "из под стола" collapse.
        let mut i = 0usize;
        while i < words.len() {
            if i + 1 < words.len() && find_in_list(&words[i], &self.preps).is_some() {
                if let Some(pos) = words[i].iter().position(|&c| c == b'+') {
                    words[i].remove(pos);
                }
                let next = words.remove(i + 1);
                words[i].extend_from_slice(&next);
                if let Some(t) = target_q {
                    if t == i + 1 {
                        target_q = Some(i);
                    } else if t > i + 1 {
                        target_q = Some(t - 1);
                    }
                }
                // stay at i to allow a chained preposition result
            } else {
                i += 1;
            }
        }

        // Russian и -> ы after a hard consonant at the end of the previous word.
        let hard: Vec<u8> = vec![
            0xef, 0xe1, 0xf2, 0xe4, 0xea, 0xe3, 0xe2, 0xf4, 0xf1, 0xe7, 0xf0, 0xec, 0xed, 0xeb,
            0xf5, 0xf6, 0xe6, 0xf8,
        ];
        for i in 1..words.len() {
            if words[i].first() == Some(&0xe8) {
                if let Some(&last) = words[i - 1].last() {
                    if hard.contains(&last) && words[i - 1].last() != Some(&b'+') {
                        words[i][0] = 0xfb;
                    }
                }
            }
        }

        // Clitic / seg5 conversion.
        let mut phones: Vec<Vec<u8>> = Vec::with_capacity(words.len());
        let mut marks: Vec<u8> = Vec::with_capacity(words.len());
        for (wi, w) in words.iter().enumerate() {
            let mut mark = 0u8;
            if let Some(ci) = find_in_list(w, &self.clitics) {
                mark = 2;
                let is_last = wi + 1 == words.len();
                let is_target = target_q == Some(wi);
                if !is_last && !is_target {
                    if ci == 0 {
                        phones.push(self.fixed_vit.clone());
                    } else if ci == 1 {
                        phones.push(self.fixed_ni.clone());
                    } else if ci == 2 {
                        phones.push(self.fixed_nu.clone());
                    } else {
                        let mut ph = seg5_word_to_phones(&self.seg5, w);
                        if let Some(pos) = ph.iter().position(|&c| c == b'+') {
                            ph.remove(pos);
                        }
                        phones.push(ph);
                    }
                    marks.push(mark);
                    continue;
                }
            }
            phones.push(seg5_word_to_phones(&self.seg5, w));
            marks.push(mark);
        }

        // Postprocess non-last words: voicing assimilation then final-vowel
        // reduction.
        let n = phones.len();
        for di in 0..n.saturating_sub(1) {
            // Voicing assimilation.
            {
                let mut p = phone_last_content(&phones[di]);
                let next = &phones[di + 1];
                let q = next_content_start(next);
                let next_first = next.get(q).copied().unwrap_or(0);
                if phones[di].get(p) == Some(&b'\'') && p > 0 {
                    p -= 1;
                }
                let voiced_ok = self
                    .voiced
                    .iter()
                    .enumerate()
                    .any(|(k, &vc)| k != 5 && vc == next_first);
                if voiced_ok {
                    loop {
                        let c = phones[di].get(p).copied().unwrap_or(0);
                        if let Some(idx) = self.voiceless.iter().position(|&vc| vc == c) {
                            phones[di][p] = self.voiced[idx];
                            if p == 0 {
                                break;
                            }
                            p -= 1;
                            if phones[di].get(p) == Some(&b'\'') && p > 0 {
                                p -= 1;
                            }
                            if idx == 5 {
                                break;
                            }
                            if phones[di].get(p) == Some(&b'*') {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
            }
            // Final vowel reduction.
            {
                let mut p = phone_last_content(&phones[di]);
                if phones[di].get(p) == Some(&b'2') && p > 0 {
                    p -= 1;
                }
                let mut flag = false;
                if marks[di] != 2 {
                    let c = phones[di].get(p).copied().unwrap_or(0);
                    if self.vowel_reduce.iter().take(6).any(|&v| v == c) {
                        flag = true;
                    }
                }
                let off = if p > 0 && phones[di].get(p - 1) == Some(&b'+') {
                    2usize
                } else {
                    1usize
                };
                if p >= off {
                    let c = phones[di].get(p - off).copied().unwrap_or(0);
                    if self.vowel_reduce.iter().take(8).any(|&v| v == c) {
                        flag = false;
                    }
                }
                if flag {
                    let next = &phones[di + 1];
                    let q0 = next_content_start(next);
                    let mut qfound = None;
                    for qi in q0..next.len() {
                        if self.vowel_reduce.iter().take(8).any(|&v| v == next[qi]) {
                            qfound = Some(qi);
                            break;
                        }
                        if next[qi] == 0 {
                            break;
                        }
                    }
                    let next_reduces = qfound
                        .map(|qi| next.get(qi + 1).copied() != Some(b'+'))
                        .unwrap_or(false);
                    if next_reduces {
                        let c = phones[di].get(p).copied().unwrap_or(0);
                        if c == 0xf3 {
                            // 'у'
                            if p + 1 < phones[di].len() {
                                phones[di][p + 1] = b'1';
                            }
                        } else {
                            let is_i = c == 0xe8;
                            let prev = if p > 0 {
                                phones[di].get(p - 1).copied().unwrap_or(0)
                            } else {
                                0
                            };
                            if prev == b'\'' || prev == b'"' {
                                phones[di][p] = 0xfc; // ь
                            } else {
                                phones[di][p] = 0xfa; // ъ
                            }
                            if is_i && prev == b'+' {
                                phones[di][p] = 0xfc;
                            }
                        }
                    }
                }
            }
        }

        // Prosody replacement: from the question/ли target, or the last word
        // with '+', replace the first '+' according to D4123 / D4125.
        let start = target_q
            .unwrap_or_else(|| phones.len().saturating_sub(1))
            .min(phones.len().saturating_sub(1));
        if !phones.is_empty() {
            for ti in (0..=start).rev() {
                if let Some(pos) = phones[ti].iter().position(|&c| c == b'+') {
                    let repl = match eff_punct {
                        b'!' | b'.' | b':' | b';' => b'<',
                        b',' | b'-' => {
                            if d4125 {
                                b'-'
                            } else {
                                b'>'
                            }
                        }
                        b'?' => b'?',
                        b'~' => b'~',
                        _ => b'+',
                    };
                    phones[ti][pos] = repl;
                    break;
                }
            }
        }

        // Output assembly: '# ' + word contents (first '*'..next '*') joined
        // by spaces + ' #'.
        let mut out = Vec::new();
        out.push(b'#');
        out.push(b' ');
        for (wi, w) in phones.iter().enumerate() {
            let st = next_content_start(w);
            let mut j = st;
            while j < w.len() {
                let c = w[j];
                if c == b'*' || c == 0 {
                    break;
                }
                out.push(c);
                j += 1;
            }
            if wi + 1 == phones.len() {
                out.push(b' ');
                out.push(b'#');
            } else {
                out.push(b' ');
            }
        }
        if phones.is_empty() {
            out.push(b' ');
            out.push(b'#');
        }
        (out, d4125, d4124, eff_punct)
    }

    /// Full seg12+seg4 frontend: returns final phone strings ready for seg8,
    /// including the seg12 suffix (punctuation, '?' + '1'/'2', optional '\').
    /// seg12 abbreviation pass (called when '.' follows a non-uppercase
    /// byte): basic prefixes `т./гор./пос./гр./г./др.` and `т.д./т.е./т.к./т.п.`
    /// dotted forms.  Matches the original backward word scan and replacement
    /// buffer updates (including its consumption of following input chars).
    fn expand_abbreviations(&self, text: &[u8]) -> Vec<u8> {
        if self.abbrev_sources.is_empty() || self.abbrev_special.len() < 4 {
            return text.to_vec();
        }
        let mut out: Vec<u8> = Vec::with_capacity(text.len() + 16);
        let mut clause_start = 0usize;
        let mut i = 0usize;
        while i < text.len() {
            let raw = text[i];
            let b = if raw == 0xb8 || raw == 0xa8 {
                b'|'
            } else {
                raw
            };
            if b != b'.' {
                let prev_digit = out.last().map(|c| c.is_ascii_digit()).unwrap_or(false);
                out.push(b);
                if is_punct(b) || b == b'~' {
                    clause_start = out.len();
                }
                // seg12 ends the clause at '-' directly after a kept digit;
                // the abbreviation word scan starts a new clause after it.
                if b == b'-' && prev_digit {
                    clause_start = out.len();
                }
                i += 1;
                continue;
            }
            let prev_upper = out
                .last()
                .map(|&c| (0xc0..=0xdf).contains(&c) || c == b'|')
                .unwrap_or(false);
            if prev_upper || out.len() <= clause_start || out.last() == Some(&b' ') {
                out.push(b'.');
                clause_start = out.len();
                i += 1;
                continue;
            }
            let end = out.len();
            let mut start = end;
            while start > clause_start && out[start - 1] != b' ' {
                start -= 1;
            }
            let word = &out[start..end];
            let mut midx: Option<usize> = None;
            if !word.is_empty() {
                for (k, src) in self.abbrev_sources.iter().enumerate() {
                    if word.len() <= src.len() && &src[..word.len()] == word {
                        midx = Some(k);
                        break;
                    }
                }
            }
            let Some(k) = midx else {
                out.push(b'.');
                clause_start = out.len();
                i += 1;
                continue;
            };
            if k == 0 {
                let next1 = text.get(i + 1).copied().unwrap_or(0);
                let si = match next1 {
                    0xe4 => 0,
                    0xe5 => 2,
                    0xea => 3,
                    0xef => 1,
                    _ => 4,
                };
                if si < 4 {
                    let next2 = text.get(i + 2).copied().unwrap_or(0);
                    if next2 == b'.' {
                        out.truncate(start);
                        out.extend_from_slice(&self.abbrev_special[si]);
                    }
                    i += 3;
                } else {
                    out.truncate(start);
                    out.extend_from_slice(&self.abbrev_replacements[0]);
                    i += 2;
                }
            } else {
                out.truncate(start);
                out.extend_from_slice(&self.abbrev_replacements[k]);
                i += 1;
            }
        }
        out
    }

    fn text_to_phones_impl(&self, text: &str, keep_empty: bool) -> Vec<Vec<u8>> {
        let raw = cp1251(text);
        let filtered = self.filter_stress_marks(&raw);
        let expanded = self.expand_abbreviations(&filtered);
        let clauses = split_clauses_impl(&expanded, keep_empty);
        let mut out = Vec::with_capacity(clauses.len());
        for cl in clauses {
            if cl.body.is_empty() {
                if keep_empty {
                    out.push(Vec::new());
                }
                continue;
            }
            let (mut phone, d4125, d4124, eff_punct) =
                self.seg4_clause(&cl.body, cl.punct, cl.has_upper);
            phone.push(eff_punct);
            if eff_punct == b'?' {
                phone.push(if d4124 { b'2' } else { b'1' });
            }
            if d4125 {
                phone.push(b'\\');
            }
            out.push(phone);
        }
        if keep_empty {
            while out.last().map(|v| v.is_empty()).unwrap_or(false) {
                out.pop();
            }
        }
        out
    }

    pub fn text_to_phones(&self, text: &str) -> Vec<Vec<u8>> {
        self.text_to_phones_impl(text, false)
    }

    /// Public frontend path: preserve empty clauses between repeated clause
    /// punctuation (rendered as additional inter-clause pauses), while direct
    /// record parity keeps the collapsing `text_to_phones`.
    pub fn text_to_phones_preserve_empty(&self, text: &str) -> Vec<Vec<u8>> {
        self.text_to_phones_impl(text, true)
    }
}
