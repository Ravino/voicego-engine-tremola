//! Clean-room English text frontend loaded from the voice pack binary table.
//!
//! The pack table carries the exception dictionary buckets, contextual rule
//! buckets, phoneme-to-Cyrillic conversion table, default stress pairs and
//! character flag tables. This module parses them once at pack load time and
//! reproduces the public-layer pronunciation/stress pipeline for ASCII
//! English spans while preserving Cyrillic text and clause punctuation.

const MAGIC: &[u8; 8] = b"TREMENF1";
const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone)]
struct Entry {
    key: Vec<u8>,
    left: Vec<u8>,
    right: Vec<u8>,
    repl: Vec<u8>,
    score_inc: bool,
}

#[derive(Debug, Clone)]
pub struct EnFront {
    dict_buckets: Vec<Vec<Entry>>,
    special_buckets: Vec<Vec<Entry>>,
    conv: Vec<(Vec<u8>, Vec<char>)>,
    stress_pairs: Vec<u8>,
    word_flags: [u16; 256],
    byte_flags: [u8; 256],
}

fn is_special_cond(c: u8) -> bool {
    matches!(c, b'\\' | b'=' | b'`')
}

fn is_special_repl_term(c: u8) -> bool {
    matches!(c, b'\\' | b'`')
}

fn is_dict_cond(c: u8) -> bool {
    matches!(c, b'\\' | b'=')
}

fn parse_entries(b: &[u8], special: bool) -> Vec<Entry> {
    let mut entries = Vec::new();
    let n = b.len();
    let mut pos = 0usize;
    while let Some(rel) = b[pos..].iter().position(|&c| c == b'[') {
        let lb = pos + rel;
        let mut left_start = 0usize;
        let mut i = lb;
        while i > 0 {
            i -= 1;
            let term = if special {
                is_special_cond(b[i])
            } else {
                is_dict_cond(b[i])
            };
            if term {
                left_start = i + 1;
                break;
            }
        }
        let left = b[left_start..lb].to_vec();
        let rb = match b[lb + 1..].iter().position(|&c| c == b']') {
            Some(rel) => lb + 1 + rel,
            None => {
                pos = lb + 1;
                continue;
            }
        };
        let key = b[lb + 1..rb].to_vec();
        if !special && key.first() == Some(&b'*') {
            break;
        }
        let j = match b[rb + 1..].iter().position(|&c| {
            if special {
                is_special_cond(c)
            } else {
                is_dict_cond(c)
            }
        }) {
            Some(rel) => rb + 1 + rel,
            None => {
                pos = lb + 1;
                continue;
            }
        };
        let right = b[rb + 1..j].to_vec();
        let k = match b[j + 1..].iter().position(|&c| {
            if special {
                is_special_repl_term(c)
            } else {
                c == b'\\'
            }
        }) {
            Some(rel) => j + 1 + rel,
            None => n,
        };
        let repl = b[j + 1..k].to_vec();
        let score_inc = special && k < n && b[k] == b'`';
        entries.push(Entry {
            key,
            left,
            right,
            repl,
            score_inc,
        });
        pos = lb + 1;
    }
    entries
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| "en_front: size overflow".to_string())?;
        if end > self.data.len() {
            return Err("en_front: truncated table".into());
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16, String> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        let s = self.take(4)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn blob(&mut self, max: usize) -> Result<Vec<u8>, String> {
        let n = self.u32()? as usize;
        if n > max {
            return Err("en_front: table entry too large".into());
        }
        Ok(self.take(n)?.to_vec())
    }
}

impl EnFront {
    pub fn from_bytes(data: &[u8]) -> Result<Self, String> {
        let mut r = Reader::new(data);
        if r.take(8)? != MAGIC {
            return Err("en_front: bad magic".into());
        }
        let version = r.u32()?;
        if version != FORMAT_VERSION {
            return Err(format!("en_front: unsupported format version {version}"));
        }
        let nd = r.u16()? as usize;
        if nd != 26 {
            return Err("en_front: expected 26 exception buckets".into());
        }
        let mut dict_raw = Vec::with_capacity(nd);
        for _ in 0..nd {
            dict_raw.push(r.blob(1 << 20)?);
        }
        let ns = r.u16()? as usize;
        if ns != 27 {
            return Err("en_front: expected 27 rule buckets".into());
        }
        let mut spec_raw = Vec::with_capacity(ns);
        for _ in 0..ns {
            spec_raw.push(r.blob(1 << 20)?);
        }
        let nc = r.u16()? as usize;
        if nc == 0 || nc > 1024 {
            return Err("en_front: invalid conversion table size".into());
        }
        let mut conv = Vec::with_capacity(nc);
        for _ in 0..nc {
            let klen = r.u16()? as usize;
            if klen == 0 || klen > 64 {
                return Err("en_front: invalid conversion key length".into());
            }
            let key = r.take(klen)?.to_vec();
            let rlen = r.u16()? as usize;
            if rlen == 0 || rlen > 256 {
                return Err("en_front: invalid conversion replacement length".into());
            }
            let raw = r.take(rlen)?;
            let s = std::str::from_utf8(raw).map_err(|_| "en_front: replacement is not UTF-8")?;
            conv.push((key, s.chars().collect()));
        }
        let stress = r.blob(4096)?;
        if stress.len() < 32 {
            return Err("en_front: default stress table too short".into());
        }
        let wf_n = r.u16()? as usize;
        if wf_n != 256 {
            return Err("en_front: expected 256 word flags".into());
        }
        let mut word_flags = [0u16; 256];
        for slot in &mut word_flags {
            *slot = r.u16()?;
        }
        let bf_n = r.u16()? as usize;
        if bf_n != 256 {
            return Err("en_front: expected 256 byte flags".into());
        }
        let bf = r.take(256)?;
        let mut byte_flags = [0u8; 256];
        byte_flags.copy_from_slice(bf);
        if r.pos != data.len() {
            return Err("en_front: trailing bytes after table".into());
        }
        let mut dict_buckets = Vec::with_capacity(26);
        for raw in &dict_raw {
            dict_buckets.push(parse_entries(raw, false));
        }
        let mut special_buckets = Vec::with_capacity(27);
        for raw in &spec_raw {
            special_buckets.push(parse_entries(raw, true));
        }
        Ok(Self {
            dict_buckets,
            special_buckets,
            conv,
            stress_pairs: stress,
            word_flags,
            byte_flags,
        })
    }

    #[inline]
    fn wf(&self, b: u8) -> u16 {
        self.word_flags[b as usize]
    }

    #[inline]
    fn bf(&self, b: u8) -> u8 {
        self.byte_flags[b as usize]
    }

    #[inline]
    fn at(buf: &[u8], cur: isize) -> u8 {
        if cur >= 0 && (cur as usize) < buf.len() {
            buf[cur as usize]
        } else {
            0
        }
    }

    fn check_conds(
        &self,
        conds: &[u8],
        reverse: bool,
        mut cur: isize,
        input: &[u8],
        special: bool,
    ) -> bool {
        let delta: isize = if reverse { -1 } else { 1 };
        let n = conds.len();
        for idx in 0..n {
            let ch = if reverse {
                conds[n - 1 - idx]
            } else {
                conds[idx]
            };
            let w = self.wf(ch);
            if w & 0x400 == 0 {
                if ch != Self::at(input, cur) {
                    return false;
                }
                cur += delta;
                continue;
            }
            match ch {
                b' ' => {
                    let ic = Self::at(input, cur);
                    if self.wf(ic) & 0x80 != 0 {
                        return false;
                    }
                    if special {
                        cur += delta;
                        while self.bf(Self::at(input, cur)) & 1 != 0 {
                            cur += delta;
                        }
                    } else {
                        cur += delta;
                    }
                }
                b'#' => {
                    let ic = Self::at(input, cur);
                    if self.wf(ic) & 0x40 == 0 {
                        return false;
                    }
                    cur += delta;
                }
                b'+' => {
                    let ic = Self::at(input, cur);
                    let need = if special { 0x100 } else { 0x40 };
                    if self.wf(ic) & need == 0 {
                        return false;
                    }
                    cur += delta;
                }
                b'.' => {
                    let ic = Self::at(input, cur);
                    if self.wf(ic) & 0x28 != 0x28 {
                        return false;
                    }
                    cur += delta;
                }
                b'^' => {
                    let ic = Self::at(input, cur);
                    if self.wf(ic) & 0x20 == 0 {
                        return false;
                    }
                    cur += delta;
                }
                b':' => {
                    while self.wf(Self::at(input, cur)) & 0x20 != 0 {
                        cur += delta;
                    }
                }
                b'b' => {
                    if !special {
                        return false;
                    }
                    if self.bf(Self::at(input, cur)) & 1 == 0 {
                        return false;
                    }
                    cur += delta;
                    while self.bf(Self::at(input, cur)) & 1 != 0 {
                        cur += delta;
                    }
                }
                b'>' => {
                    let ic = Self::at(input, cur);
                    if self.wf(ic) & 1 != 0 {
                        return false;
                    }
                    cur += delta;
                }
                b'<' => {
                    if !special {
                        return false;
                    }
                    let ic = Self::at(input, cur);
                    if self.bf(ic) & 1 != 0 || self.wf(ic) & 3 == 0 {
                        return false;
                    }
                    cur += delta;
                }
                b'%' => {
                    let ic = Self::at(input, cur);
                    let skip: isize = if ic == b'E' {
                        let n1 = Self::at(input, cur + 1);
                        let n2 = Self::at(input, cur + 2);
                        if n1 == b'R' {
                            if n2 == b'S' {
                                3
                            } else {
                                2
                            }
                        } else if n1 == b'L' && n2 == b'Y' {
                            3
                        } else if n1 == b'S' || n1 == b'D' {
                            2
                        } else {
                            1
                        }
                    } else if ic == b'I' {
                        if Self::at(input, cur + 1) == b'N' && Self::at(input, cur + 2) == b'G' {
                            if Self::at(input, cur + 3) == b'S' {
                                4
                            } else {
                                3
                            }
                        } else {
                            return false;
                        }
                    } else {
                        return false;
                    };
                    let look = Self::at(input, cur + skip);
                    if self.wf(look) & 0x80 != 0 {
                        return false;
                    }
                    if special {
                        cur += skip;
                    } else {
                        cur += delta;
                    }
                }
                b'@' => {
                    let ic = Self::at(input, cur);
                    if ic == b'H' {
                        let prev = Self::at(input, cur - 1);
                        if !matches!(prev, b'T' | b'C' | b'S') {
                            return false;
                        }
                        cur += 2 * delta;
                    } else {
                        if self.wf(ic) & 0x04 == 0 {
                            return false;
                        }
                        cur += delta;
                    }
                }
                b'&' => {
                    let ic = Self::at(input, cur);
                    if ic == b'H' {
                        let prev = Self::at(input, cur - 1);
                        if !matches!(prev, b'C' | b'S') {
                            return false;
                        }
                        cur += 2 * delta;
                    } else {
                        if self.wf(ic) & 0x10 == 0 {
                            return false;
                        }
                        cur += delta;
                    }
                }
                b'?' => {
                    let ic = Self::at(input, cur);
                    if self.wf(ic) & 2 == 0 {
                        return false;
                    }
                    cur += delta;
                }
                _ => return false,
            }
        }
        true
    }

    fn normalize(&self, text: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len() + 1);
        out.push(b' ');
        for &b in text {
            if b == 0 {
                break;
            }
            if b == b']' {
                out.push(b' ');
            } else if self.bf(b) & 0xde != 0 {
                let up = if b.is_ascii_lowercase() { b - 0x20 } else { b };
                out.push(up);
            } else {
                out.push(b' ');
            }
        }
        out
    }

    fn run_dict(
        &self,
        input: &[u8],
        mut pos: usize,
        out: &mut Vec<u8>,
        mut remaining: usize,
        mut score: u32,
    ) -> (usize, usize, u32, bool) {
        loop {
            if pos >= input.len() {
                break;
            }
            let c = input[pos];
            if self.wf(c) & 0x80 == 0 {
                break;
            }
            let bi = match c {
                b'A'..=b'Z' => (c - b'A') as usize,
                _ => break,
            };
            let entries = &self.dict_buckets[bi];
            let in1 = Self::at(input, pos as isize + 1);
            let mut found: Option<&Entry> = None;
            for ent in entries {
                let k1 = ent.key.get(1).copied().unwrap_or(b']');
                if (in1 as i8) < (k1 as i8) {
                    break;
                }
                if ent.key.first() == Some(&b'*') {
                    break;
                }
                if !input[pos..].starts_with(&ent.key) {
                    continue;
                }
                if !self.check_conds(&ent.left, true, pos as isize - 1, input, false) {
                    continue;
                }
                if !self.check_conds(
                    &ent.right,
                    false,
                    pos as isize + ent.key.len() as isize,
                    input,
                    false,
                ) {
                    continue;
                }
                found = Some(ent);
                break;
            }
            let ent = match found {
                Some(e) => e,
                None => break,
            };
            score = 1;
            if remaining < ent.repl.len() {
                return (pos, remaining, score, true);
            }
            out.extend_from_slice(&ent.repl);
            remaining -= ent.repl.len();
            pos += ent.key.len();
        }
        (pos, remaining, score, false)
    }

    fn run_rules(
        &self,
        input: &[u8],
        mut pos: usize,
        out: &mut Vec<u8>,
        mut remaining: usize,
        mut score: u32,
    ) -> (usize, usize, u32, bool) {
        let mut si = false;
        loop {
            if pos >= input.len() {
                break;
            }
            let c = input[pos];
            if c == b' ' || c == 0 || si {
                break;
            }
            let bi = match c {
                b'A'..=b'Z' => (c - b'A') as usize,
                _ => {
                    si = true;
                    26
                }
            };
            let entries = &self.special_buckets[bi];
            let mut matched = false;
            for ent in entries {
                if !input[pos..].starts_with(&ent.key) {
                    continue;
                }
                if !self.check_conds(&ent.left, true, pos as isize - 1, input, true) {
                    continue;
                }
                if !self.check_conds(
                    &ent.right,
                    false,
                    pos as isize + ent.key.len() as isize,
                    input,
                    true,
                ) {
                    continue;
                }
                if remaining < ent.repl.len() {
                    return (pos, remaining, score, true);
                }
                out.extend_from_slice(&ent.repl);
                remaining -= ent.repl.len();
                if ent.score_inc {
                    score = score.wrapping_add(1);
                }
                pos += ent.key.len();
                matched = true;
                break;
            }
            if !matched {
                break;
            }
        }
        (pos, remaining, score, false)
    }

    fn add_default_stress(&self, out: &mut Vec<u8>, start: usize, flag: u32) -> bool {
        for &c in &out[start..] {
            if self.wf(c) & 2 != 0 && c != b'1' && c != b'2' {
                return false;
            }
        }
        let limit = if flag & 1 != 0 { 18usize } else { 16usize };
        let plen = (limit * 2).min(self.stress_pairs.len());
        let mut i = start;
        while i < out.len() {
            let mut j = 0usize;
            while j + 1 < plen {
                if i + 2 <= out.len()
                    && out[i] == self.stress_pairs[j]
                    && out[i + 1] == self.stress_pairs[j + 1]
                {
                    if i + 2 < out.len() && self.wf(out[i + 2]) & 2 != 0 {
                        return false;
                    }
                    out.insert(i + 2, b'5');
                    return true;
                }
                j += 2;
            }
            i += 1;
        }
        false
    }

    fn translate_phonemes(&self, text: &[u8], flag: u32) -> (Vec<u8>, bool) {
        let norm = self.normalize(text);
        let inbuf = &norm[..];
        let maxlen = text.len().saturating_mul(10).max(256);
        let mut remaining = maxlen.saturating_sub(2);
        let mut out: Vec<u8> = Vec::new();
        let mut pos = 0usize;
        let mut word_start_out = 0usize;
        while pos < inbuf.len() {
            if inbuf[pos] == b' ' {
                word_start_out = out.len();
                while pos < inbuf.len() && inbuf[pos] == b' ' {
                    pos += 1;
                }
                continue;
            }
            if remaining <= 2 {
                break;
            }
            out.push(b' ');
            remaining -= 1;
            let mut score = 0u32;
            loop {
                let (p, rem, sc, st) = self.run_dict(inbuf, pos, &mut out, remaining, score);
                pos = p;
                remaining = rem;
                score = sc;
                if st {
                    return (Vec::new(), true);
                }
                let before_rules = remaining;
                let (p, rem, sc, st) = self.run_rules(inbuf, pos, &mut out, remaining, score);
                pos = p;
                remaining = rem;
                score = sc;
                if st {
                    return (Vec::new(), true);
                }
                if remaining < before_rules {
                    continue;
                }
                break;
            }
            let apply_stress = (flag & 1) != 0 || score == 0;
            if apply_stress
                && remaining >= 2
                && self.add_default_stress(&mut out, word_start_out, flag)
            {
                remaining -= 1;
            }
        }
        (out, false)
    }

    fn convert(&self, phonemes: &[u8]) -> String {
        let mut out: Vec<char> = Vec::with_capacity(phonemes.len() + 8);
        let mut last_len = 0usize;
        let mut i = 0usize;
        while i < phonemes.len() {
            let c = phonemes[i];
            if (b'3'..=b'9').contains(&c) {
                let raw = out.len() as isize - last_len as isize + 1;
                let pos = raw.clamp(0, out.len() as isize) as usize;
                out.insert(pos, '+');
            }
            let mut matched = false;
            for (key, repl) in &self.conv {
                if phonemes[i..].starts_with(key) {
                    out.extend(repl.iter().copied());
                    i += key.len();
                    last_len = repl.len();
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
            i += 1;
        }
        out.into_iter().collect()
    }

    fn translate_segment(&self, seg: &str) -> String {
        let bytes: Vec<u8> = seg.bytes().collect();
        let (phones, st) = self.translate_phonemes(&bytes, 0);
        if st {
            return String::new();
        }
        let cyr = self.convert(&phones);
        let mut out = String::with_capacity(cyr.len());
        let mut prev_space = false;
        for ch in cyr.chars() {
            if ch == ' ' {
                if !out.is_empty() && !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
            } else {
                out.push(ch);
                prev_space = false;
            }
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out
    }

    fn is_span_char(c: char) -> bool {
        c.is_ascii_alphanumeric() || matches!(c, '\'' | '-' | '/' | '&' | '+' | ' ' | '\t')
    }

    fn is_edge_punct(c: char) -> bool {
        matches!(c, '+' | '-' | '/' | '&')
    }

    /// Translate ASCII English spans to pre-stressed Cyrillic while preserving
    /// Cyrillic text, clause punctuation and the surrounding whitespace.
    pub fn transliterate(&self, text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len();
        let mut out = String::with_capacity(text.len() + 16);
        let mut i = 0usize;
        while i < n {
            if !Self::is_span_char(chars[i]) {
                out.push(chars[i]);
                i += 1;
                continue;
            }
            let start = i;
            while i < n && Self::is_span_char(chars[i]) {
                i += 1;
            }
            let mut a = start;
            let mut b = i;
            while a < b && chars[a].is_ascii_whitespace() {
                a += 1;
            }
            while b > a && chars[b - 1].is_ascii_whitespace() {
                b -= 1;
            }
            for &c in &chars[start..a] {
                out.push(c);
            }
            if a >= b {
                for &c in &chars[a..i] {
                    out.push(c);
                }
                continue;
            }
            let mut ca = a;
            let mut cb = b;
            while ca < cb && Self::is_edge_punct(chars[ca]) {
                ca += 1;
            }
            while cb > ca && Self::is_edge_punct(chars[cb - 1]) {
                cb -= 1;
            }
            let has_latin = chars[ca..cb].iter().any(|c| c.is_ascii_alphabetic());
            if !has_latin {
                for &c in &chars[a..b] {
                    out.push(c);
                }
            } else {
                for &c in &chars[a..ca] {
                    out.push(c);
                }
                let seg: String = chars[ca..cb].iter().collect();
                let tr = self.translate_segment(&seg);
                if tr.is_empty() {
                    out.push_str(&seg);
                } else {
                    out.push_str(&tr);
                }
                for &c in &chars[cb..b] {
                    out.push(c);
                }
            }
            for &c in &chars[b..i] {
                out.push(c);
            }
        }
        out
    }
}
