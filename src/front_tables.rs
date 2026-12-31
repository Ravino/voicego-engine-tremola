//! Clean-room Rust port of the frontend converter (seg5/seg6 first slice).
//! Operates on CP1251 phone/word byte strings exactly like the 16-bit
//! converter, including its in-place string quirks.  Tables are user-local
//! extracted rule data (packs/<id>/frontend_tables.json).
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
pub struct FrontendTables {
    pub seg5_lists: HashMap<String, Vec<String>>,
    pub seg5_helper: Seg5HelperTables,
    pub seg6: Seg6Tables,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Seg5HelperTables {
    pub counts: Vec<u16>,
    pub list_a: Vec<String>,
    pub list_b: Vec<String>,
    pub list_c: Vec<String>,
    pub vowel_set: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Seg6Tables {
    pub special: Vec<String>,
    pub a: Vec<String>,
    pub a_off: Vec<u16>,
    pub b: Vec<String>,
    pub b_off: Vec<u16>,
    pub c: Vec<String>,
    pub c_off: Vec<u16>,
    pub d: Vec<String>,
    pub d_off: Vec<u16>,
    pub letters: HashMap<String, String>,
}

/// Encode UTF-8 Russian/ASCII text to CP1251 bytes used by frontend.
pub fn cp1251(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for c in s.chars() {
        let b = match c {
            'А'..='Я' => 0xC0 + (c as u32 - 'А' as u32) as u8,
            'а'..='я' => 0xE0 + (c as u32 - 'а' as u32) as u8,
            'Ё' => 0xA8,
            'ё' => 0xB8,
            _ if (c as u32) < 0x80 => c as u8,
            _ => b'?',
        };
        out.push(b);
    }
    out
}

/// Decode CP1251 bytes back to UTF-8 for diagnostics/units.
pub fn from_cp1251(b: &[u8]) -> String {
    let mut s = String::new();
    for &x in b {
        let c = if x == 0xA8 {
            'Ё'
        } else if x == 0xB8 {
            'ё'
        } else if (0xC0..=0xFF).contains(&x) {
            char::from_u32(0x0410 + (x as u32 - 0xC0)).unwrap()
        } else {
            x as char
        };
        s.push(c);
    }
    s
}

fn find_from(buf: &[u8], pat: &[u8], from: usize) -> Option<usize> {
    if pat.is_empty() {
        return Some(from.min(buf.len()));
    }
    if from >= buf.len() || pat.len() > buf.len() {
        return None;
    }
    (from..=buf.len() - pat.len()).find(|&i| &buf[i..i + pat.len()] == pat)
}
fn find(buf: &[u8], pat: &[u8]) -> Option<usize> {
    find_from(buf, pat, 0)
}
fn memmove_within(buf: &mut [u8], dest: usize, src: usize, count: usize) {
    if count == 0 {
        return;
    }
    buf.copy_within(src..src + count, dest);
}
/// C `insert`: strlen(suffix), strcat("*") at global end, memmove suffix right,
/// store ch.  Length grows by one.  Returns nothing (caller tracks index).
fn insert_at(buf: &mut Vec<u8>, idx: usize, ch: u8) {
    let old_len = buf.len();
    let count = old_len - idx;
    buf.push(b'*');
    memmove_within(buf, idx + 1, idx, count);
    buf[idx] = ch;
}
/// C deletion using memmove(dest=del, src=del+1, count=strlen(src)); because
/// the count excludes the NUL, the string length stays unchanged and the last
/// byte is duplicated (faithful to frontend).
fn delete_shift(buf: &mut Vec<u8>, del: usize) {
    if del + 1 >= buf.len() {
        return;
    }
    let count = buf.len() - (del + 1);
    memmove_within(buf, del, del + 1, count);
}
fn matches_any(w: &[u8], list: &[Vec<u8>]) -> bool {
    list.iter().any(|p| find(w, p).is_some())
}
fn lc(s: &str) -> Vec<u8> {
    cp1251(s)
}

pub struct Seg5Ctx {
    pub seg5_lists: HashMap<String, Vec<Vec<u8>>>,
    pub h_list_a: Vec<Vec<u8>>,
    pub h_list_b: Vec<Vec<u8>>,
    pub h_list_c: Vec<Vec<u8>>,
    pub vowel8: Vec<u8>,
    pub seg6: Seg6Data,
}

pub struct Seg6Data {
    pub special: Vec<Vec<u8>>,
    pub a: Vec<(Vec<u8>, u16)>,
    pub b: Vec<(Vec<u8>, u16, u16)>,
    pub c: Vec<(Vec<u8>, u16, u16)>,
    pub d: Vec<(Vec<u8>, u16)>,
}

impl FrontendTables {
    pub fn into_ctx(self) -> Seg5Ctx {
        let mut sl = HashMap::new();
        for (k, v) in self.seg5_lists {
            sl.insert(k, v.into_iter().map(|s| cp1251(&s)).collect());
        }
        let h = self.seg5_helper;
        let seg6 = Seg6Data {
            special: self.seg6.special.iter().map(|s| cp1251(s)).collect(),
            a: self
                .seg6
                .a
                .iter()
                .zip(self.seg6.a_off.iter())
                .map(|(s, &o)| (cp1251(s), o))
                .collect(),
            b: self
                .seg6
                .b
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let offs = &self.seg6.b_off;
                    (
                        cp1251(s),
                        offs.get(2 * i).copied().unwrap_or(0),
                        offs.get(2 * i + 1).copied().unwrap_or(0),
                    )
                })
                .collect(),
            c: self
                .seg6
                .c
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let offs = &self.seg6.c_off;
                    (
                        cp1251(s),
                        offs.get(2 * i).copied().unwrap_or(0),
                        offs.get(2 * i + 1).copied().unwrap_or(0),
                    )
                })
                .collect(),
            d: self
                .seg6
                .d
                .iter()
                .zip(self.seg6.d_off.iter())
                .map(|(s, &o)| (cp1251(s), o))
                .collect(),
        };
        Seg5Ctx {
            seg5_lists: sl,
            h_list_a: h.list_a.into_iter().map(|s| cp1251(&s)).collect(),
            h_list_b: h.list_b.into_iter().map(|s| cp1251(&s)).collect(),
            h_list_c: h.list_c.into_iter().map(|s| cp1251(&s)).collect(),
            vowel8: cp1251(&h.vowel_set),
            seg6,
        }
    }
}

fn seg6_transform(ctx: &Seg5Ctx, word: &mut [u8]) -> bool {
    let s6 = &ctx.seg6;
    // special[0] = самоде+ль: skip all rules
    if find(word, &s6.special[0]).is_some() {
        return false;
    }
    // тетра special (d[149] = тетра, special[1] = тетра+д)
    if let Some(m) = find(word, &s6.d[149].0) {
        if find(word, &s6.special[1]).is_none() {
            if m + 1 < word.len() {
                word[m + 1] = 0xfd;
                return true;
            }
        }
    }
    // интер/ынтер (d[147]/d[148]) except before special[2] = инте.
    let mut mopt = find(word, &s6.d[147].0);
    if mopt.is_none() {
        mopt = find(word, &s6.d[148].0);
    }
    if let Some(m) = mopt {
        if find(word, &s6.special[2]).is_none() && m + 3 < word.len() {
            word[m + 3] = 0xfd;
            return true;
        }
    }
    if let Some(m) = find(word, &s6.special[3]) {
        for off in [1usize, 3, 6] {
            if m + off < word.len() {
                word[m + off] = 0xfd;
            }
        }
        return true;
    }
    for (pat, o1, o2) in &s6.b {
        if let Some(m) = find(word, pat) {
            let p1 = m + *o1 as usize;
            let p2 = p1 + *o2 as usize;
            if p1 < word.len() {
                word[p1] = 0xfd;
            }
            if p2 < word.len() {
                word[p2] = 0xfd;
            }
            return true;
        }
    }
    for (pat, o1, o2) in &s6.c {
        if let Some(m) = find(word, pat) {
            let p1 = m + *o1 as usize;
            let p2 = p1 + *o2 as usize;
            if p1 < word.len() {
                word[p1] = 0xfd;
            }
            if p2 < word.len() {
                word[p2] = 0xfd;
            }
            return true;
        }
    }
    // A table: only when pattern is followed by '*'
    for (pat, off) in &s6.a {
        if let Some(m) = find(word, pat) {
            let after = m + pat.len();
            if after < word.len() && word[after] == b'*' {
                let p = m + *off as usize;
                if p < word.len() {
                    word[p] = 0xfd;
                    return true;
                }
            } else {
                break;
            }
        }
    }
    for (pat, off) in s6.d.iter().take(147) {
        if let Some(m) = find(word, pat) {
            let p = m + *off as usize;
            if p < word.len() {
                word[p] = 0xfd;
                return true;
            }
        }
    }
    false
}

fn helper_1c06(word: &[u8], list: &[Vec<u8>]) -> bool {
    list.iter().any(|p| find(word, p).is_some())
}

/// Clean-room seg5:0000 word grapheme-to-phone converter.  `input` is the
/// word in CP1251 (without the leading/trailing '*' sentinels; the wrapper is
/// added here as in the original).  Returns the wrapped phone string.
pub fn seg5_word_to_phones(ctx: &Seg5Ctx, input: &[u8]) -> Vec<u8> {
    let mut buf = Vec::<u8>::with_capacity(input.len() + 128);
    buf.extend_from_slice(input);
    // wrap: strcat("**"), memmove(word+1, word, len), word[0]='*'
    let n = buf.len();
    buf.extend_from_slice(b"**");
    memmove_within(&mut buf, 1, 0, n);
    buf[0] = b'*';
    // note: resulting string length n+2 = '*' + input + '*'
    // local 5-byte buffer (bp-0x40)
    let mut l40: Vec<u8> = b"*****".to_vec();
    if find(&buf, b"\xf1\xff*").is_some() {
        l40[0] = 0xf1;
        l40[1] = 0xff;
    } // ся*
    if find(&buf, b"\xf1\xfc*").is_some() {
        l40[0] = 0xf1;
        l40[1] = 0xfc;
    } // сь*
      // The seg4 sentinel is initialized to "*" (bp-0xc = 1).
    let sentinel: &[u8] = b"*";
    // uppercase vowel lowering at word[1] (table cs:18f7)
    if buf.len() > 2 {
        buf[1] = match buf[1] {
            0xC0 => 0xE0,
            0xC8 => 0xE8,
            0xCE => 0xEE,
            0xD3 => 0xF3,
            0xDB => 0xFB,
            0xDD => 0xFD,
            x => x,
        };
    }
    if let Some(m) = find(&buf, &lc("лу+чш")) {
        buf[m + 3] = 0xf2;
    }
    // seg6 on word+1; loop is equivalent to one call (returns y on any change)
    let mut w1: Vec<u8> = buf[1..].to_vec();
    seg6_transform(ctx, &mut w1);
    buf.truncate(1);
    buf.extend_from_slice(&w1);

    // --- ого / его rules ---
    let mut ogo: Option<(usize, usize, bool)> = None; // (match, suffix idx, di)
    if let Some(m) = find(&buf, &lc("ого+")) {
        ogo = Some((m, m + 4, false));
    } else if let Some(m) = find(&buf, &lc("ого*")) {
        ogo = Some((m, m + 3, false));
    } else if let Some(m) = find(&buf, &lc("о+го*")) {
        ogo = Some((m, m + 4, true));
    }
    if let Some((m, suf, di)) = ogo {
        let bound = buf[suf..].starts_with(sentinel) || buf[suf..].starts_with(&l40[..2]);
        if bound && !helper_1c06(&buf, &ctx.seg5_lists["ogo"]) {
            let mut p = m + 1;
            if di {
                p += 1;
            }
            if p < buf.len() {
                buf[p] = 0xe2;
            }
        }
    }
    let mut ego: Option<(usize, usize, bool)> = None;
    if let Some(m) = find(&buf, &lc("его+*")) {
        ego = Some((m, m + 4, false));
    } else if let Some(m) = find(&buf, &lc("его*")) {
        ego = Some((m, m + 3, false));
    } else if let Some(m) = find(&buf, &lc("е+го*")) {
        ego = Some((m, m + 4, true));
    }
    if let Some((m, suf, di)) = ego {
        let bound = buf[suf..].starts_with(sentinel) || buf[suf..].starts_with(&l40[..2]);
        if bound {
            let mut p = m + 1;
            if di {
                p += 1;
            }
            if p < buf.len() {
                buf[p] = 0xe2;
            }
        } else {
            // word+1 passed to exception list
            if helper_1c06(&buf[1..], &ctx.seg5_lists["ego"]) {
                if let Some(mm) = find(&buf, &lc("его")) {
                    let p = mm + 1;
                    if p < buf.len() {
                        buf[p] = 0xe2;
                    }
                }
            }
        }
    }

    // --- consonant cluster simplifications (fixed order) ---
    if let Some(m) = find(&buf, b"\xf1\xf2\xed") {
        // стн -> delete т
        let del = m + 1;
        delete_shift(&mut buf, del);
    }
    if let Some(m) = find(&buf, b"\xe7\xe4\xed") {
        // здн -> delete д
        let del = m + 1;
        delete_shift(&mut buf, del);
    }
    if let Some(m) = find(&buf, b"\xf1\xf2\xeb") {
        // стл
        if !helper_1c06(&buf[1..], &ctx.seg5_lists["stl"]) {
            delete_shift(&mut buf, m + 1);
        }
    }
    if let Some(m) = find(&buf, b"\xf0\xe4\xf6") {
        delete_shift(&mut buf, m + 1);
    } // рдц
    if let Some(m) = find(&buf, b"\xf0\xe4\xf7") {
        delete_shift(&mut buf, m + 1);
    } // рдч
    if let Some(m) = find(&buf, b"\xeb\xed\xf6") {
        // лнц delete л
        delete_shift(&mut buf, m);
    }
    if let Some(m) = find(&buf, b"\xe2\xf1\xf2\xe2") {
        // вств (delete when list matches)
        if helper_1c06(&buf[1..], &ctx.seg5_lists["vstv"]) {
            delete_shift(&mut buf, m);
        }
    }
    if let Some(m) = find(&buf, b"\xe3\xea") {
        buf[m] = 0xf5;
    } // гк -> хк
    if let Some(m) = find(&buf, b"\xe3\xf7") {
        buf[m] = 0xf5;
    } // гч -> хч
    if let Some(m) = find(&buf, b"\xf7\xf2") {
        // чт -> шт if exception list matches word (whole)
        if helper_1c06(&buf, &ctx.seg5_lists["chto"]) {
            buf[m] = 0xf8;
        }
    }
    if let Some(m) = find(&buf, b"\xf7\xed") {
        // чн -> шн if list matches word+1
        if helper_1c06(&buf[1..], &ctx.seg5_lists["chn"]) {
            buf[m] = 0xf8;
        }
    }
    // тц/дц -> ц (дц wins if present)
    {
        let mut m = find(&buf, b"\xf2\xf6");
        if let Some(md) = find(&buf, b"\xe4\xf6") {
            m = Some(md);
        }
        if let Some(m) = m {
            buf[m] = 0xf6;
        }
    }
    // тч/дч -> ч (дч wins)
    {
        let mut m = find(&buf, b"\xf2\xf7");
        if let Some(md) = find(&buf, b"\xe4\xf7") {
            m = Some(md);
        }
        if let Some(m) = m {
            buf[m] = 0xf7;
        }
    }
    // тс/дс
    {
        let mut m = find(&buf, b"\xf2\xf1");
        if let Some(md) = find(&buf, b"\xe4\xf1") {
            m = Some(md);
        }
        if let Some(m) = m {
            let a15 = cp1251("пбтдкгвфсзрмнлх");
            if m + 2 < buf.len() && a15.contains(&buf[m + 2]) {
                buf[m] = 0xf6;
                delete_shift(&mut buf, m + 1);
            }
        }
    }
    // тся -> ца* at word boundary
    if let Some(m) = find(&buf, b"\xf2\xf1\xff") {
        let suf = m + 3;
        if buf[suf..].starts_with(sentinel) {
            let src = lc("ца*");
            buf[m..m + 3].copy_from_slice(&src);
        }
    }
    // ться -> ца** at word boundary, except list
    if let Some(m) = find(&buf, b"\xf2\xfc\xf1\xff") {
        let suf = m + 4;
        if buf[suf..].starts_with(sentinel) && !helper_1c06(&buf[1..], &ctx.seg5_lists["tsya"]) {
            let src = lc("ца**");
            buf[m..m + 4].copy_from_slice(&src);
        }
    }
    // сч/зч/жч -> щ (delete first char with duplicate-tail quirk)
    {
        let mut m = find(&buf, b"\xf1\xf7");
        if m.is_none() {
            m = find(&buf, b"\xe7\xf7");
        }
        if m.is_none() {
            m = find(&buf, b"\xe6\xf7");
        }
        if let Some(mm) = m {
            buf[mm + 1] = 0xf9;
            delete_shift(&mut buf, mm);
        }
    }
    // стч -> щ
    if let Some(m) = find(&buf, b"\xf1\xf2\xf7") {
        let ptr = m + 2;
        buf[ptr] = 0xf9;
        let count = buf.len() - ptr;
        memmove_within(&mut buf, m, ptr, count);
    }
    // сш/зш -> шш
    {
        let mut m = find(&buf, b"\xf1\xf8");
        if let Some(mz) = find(&buf, b"\xe7\xf8") {
            m = Some(mz);
        }
        if let Some(mm) = m {
            buf[mm] = 0xf8;
        }
    }
    // зж/сж -> жж
    {
        let mut m = find(&buf, b"\xe7\xe6");
        if m.is_none() {
            m = find(&buf, b"\xf1\xe6");
        }
        if let Some(mm) = m {
            buf[mm] = 0xe6;
        }
    }
    // сщ/зщ -> щ
    {
        let mut m = find(&buf, b"\xf1\xf9");
        if m.is_none() {
            m = find(&buf, b"\xe7\xf9");
        }
        if let Some(mm) = m {
            buf[mm] = 0xf9;
        }
    }

    // --- ь handling (first pass) ---
    // The original jumps straight into the final voicing loop (label 0x1304)
    // on several exceptional conditions; those jumps skip the remaining
    // passes.  We model them explicitly.
    let a15 = cp1251("пбтдкгвфсзрмнлх");
    let b2 = cp1251("чщ");
    let b3 = cp1251("цжш");
    let a21 = cp1251("пбтдкгвфсзрмнлхцжшщчй");
    let mut jump1304: Option<(usize, bool, bool)> = None;
    let mut stale_p16 = false;
    let mut idx = 0usize;
    while idx < buf.len() {
        if buf[idx] != 0xfc {
            idx += 1;
            continue;
        } // ь
        let prev = if idx > 0 { buf[idx - 1] } else { b'*' };
        if prev == 0xe9 {
            // йь -> jump 0x1304
            jump1304 = Some((idx, false, false));
            break;
        }
        let mut p16 = a15.contains(&prev) || b2.contains(&prev);
        if !p16 {
            p16 = b3.contains(&prev);
        }
        if p16 && (a15.contains(&prev) || b2.contains(&prev)) {
            // prev in A15 or B2
            let next = if idx + 1 < buf.len() { buf[idx + 1] } else { 0 };
            if next == b'*' {
                buf[idx] = b'\'';
            } else if a21.contains(&next) {
                buf[idx] = b'\'';
            }
        } else if p16 {
            // prev in B3 (цжш)
            let next = if idx + 1 < buf.len() { buf[idx + 1] } else { 0 };
            if next == b'*' {
                buf[idx] = b'*';
            } else if a21.contains(&next) {
                delete_shift(&mut buf, idx);
                // pointer stays, next char shifted here
            }
        }
        idx += 1;
    }

    // --- я/ю/е/и pass (0xd5d): insert soft marker and normalise vowels ---
    let table_yuei = cp1251("я|юеи"); // 5 bytes
    let table_aeiou = cp1251("аоуэы");
    let table10 = cp1251("я|юеиаоуэы");
    if jump1304.is_none() {
        idx = 0;
        while idx < buf.len() {
            let ch = buf[idx];
            if let Some(si) = table_yuei.iter().position(|&x| x == ch) {
                let prev0 = if idx > 0 { buf[idx - 1] } else { b'*' };
                let prev_soft = a15.contains(&prev0);
                let prev_b3 = b3.contains(&prev0);
                stale_p16 = prev_soft;
                if prev_soft {
                    insert_at(&mut buf, idx, b'\'');
                    idx += 1; // now at original char
                }
                if !prev_soft && !prev_b3 && si != 4 {
                    let mut di = 1usize;
                    if idx >= 1 && buf[idx - 1] == b'+' {
                        di = 2;
                    }
                    let mut p = false;
                    if idx >= di {
                        let c = buf[idx - di];
                        p = table10.contains(&c) || c == b'*' || c == 0xe8;
                    }
                    if p {
                        insert_at(&mut buf, idx, 0xe9); // й before current
                        idx += 1;
                    }
                }
                // 0xed1 replacement
                let ch_now = buf[idx];
                let prev_now = if idx > 0 { buf[idx - 1] } else { b'*' };
                let skip = if ch_now == 0xe8 { !prev_b3 } else { false };
                let skip2 = prev_now == 0xfc || prev_now == 0xfa;
                if !skip && !skip2 {
                    if let Some(k) = table_yuei.iter().position(|&x| x == ch_now) {
                        if k < table_aeiou.len() {
                            buf[idx] = table_aeiou[k];
                        }
                    }
                }
            }
            idx += 1;
        }
    }

    // --- second pass over ь: ь before vowel -> й + vowel reduction ---
    if jump1304.is_none() {
        idx = 0;
        while idx < buf.len() {
            if buf[idx] != 0xfc {
                idx += 1;
                continue;
            }
            let prev0 = if idx > 0 { buf[idx - 1] } else { b'*' };
            let prev_a15 = a15.contains(&prev0);
            let prev_b3 = b3.contains(&prev0);
            stale_p16 = prev_a15;
            if !prev_a15 && !prev_b3 {
                jump1304 = Some((idx, false, false));
                break;
            }
            if prev_a15 {
                insert_at(&mut buf, idx, b'\'');
                idx += 1;
            }
            let next = if idx + 1 < buf.len() { buf[idx + 1] } else { 0 };
            let mut found = false;
            let limit = if prev_a15 { 10usize } else { 5usize };
            if let Some(si) = table10.iter().take(limit).position(|&x| x == next) {
                found = true;
                if si < 4 {
                    buf[idx + 1] = table_aeiou[si];
                }
            }
            if !found {
                jump1304 = Some((idx, prev_a15, prev_b3));
                break;
            }
            buf[idx] = 0xe9;
            idx += 1;
        }
    }

    // --- ъ handling ---
    if jump1304.is_none() {
        idx = 0;
        while idx < buf.len() {
            if buf[idx] != 0xfa {
                idx += 1;
                continue;
            }
            let next = if idx + 1 < buf.len() { buf[idx + 1] } else { 0 };
            let mut found_next = false;
            if let Some(si) = table_yuei.iter().position(|&x| x == next) {
                found_next = true;
                if si < 4 {
                    buf[idx + 1] = table_aeiou[si];
                }
            }
            let prev = if idx > 0 { buf[idx - 1] } else { b'*' };
            let prev_ok = a15.contains(&prev) || prev == 0xe6; // or ж
            if prev_ok && found_next {
                stale_p16 = cp1251("тдсзн").contains(&prev) || prev == 0xe6;
                buf[idx] = 0xe9;
            } else {
                jump1304 = Some((idx, stale_p16, prev_ok));
                break;
            }
            idx += 1;
        }
    }

    // --- insert apostrophe after ч/щ/й (skipped when an early jump occurs) ---
    if jump1304.is_none() {
        idx = 0;
        while idx < buf.len() {
            let ch = buf[idx];
            if (ch == 0xf7 || ch == 0xf9 || ch == 0xe9)
                && idx + 1 < buf.len()
                && buf[idx + 1] != b'\''
            {
                insert_at(&mut buf, idx + 1, b'\'');
            }
            idx += 1;
        }
    }

    // --- final devoicing / voicing pass ---
    final_voicing_pass(&mut buf, jump1304);

    // --- double consonant / apostrophe block (0x1363) ---
    if buf.len() > 2 {
        let mut p = 2usize;
        while p < buf.len() && buf[p] != b'*' {
            if p >= 2 && buf[p - 2] == buf[p - 1] && buf[p] == b'\'' {
                buf[p] = b'"';
                delete_shift(&mut buf, p - 1);
                continue;
            }
            p += 1;
        }
    }
    // --- apostrophe propagation block (0x13cc): table тдсзн ---
    let tdszn = cp1251("тдсзн");
    {
        let mut p = 0usize;
        while p + 1 < buf.len() && buf[p + 1] != b'*' {
            p += 1;
        }
        loop {
            if buf[p] == b'*' {
                break;
            }
            if buf[p] != b'\'' {
                if p == 0 {
                    break;
                }
                p -= 1;
                continue;
            }
            if p == 0 {
                break;
            }
            p -= 1;
            let mut p16 = buf[p] == 0xf7 || buf[p] == 0xf9;
            if p16 {
                if p > 0 && buf[p - 1] == 0xed { /* keep y */
                } else {
                    p16 = false;
                }
            }
            if !p16 {
                p16 = tdszn.contains(&buf[p]);
            }
            if p16 {
                let mut p17 = false;
                let mut si = 0;
                for (k, &t) in tdszn.iter().enumerate() {
                    if p > 0 && buf[p - 1] == t {
                        p17 = true;
                        si = k;
                        break;
                    }
                }
                let _ = si;
                if p17 {
                    insert_at(&mut buf, p, b'\'');
                    if p > 0 {
                        p -= 1;
                    }
                    // loop re-checks p16 at same p
                    continue;
                }
            }
        }
    }
    // --- apostrophe propagation block (0x14c9): table кгх ---
    let kgx = cp1251("кгх");
    {
        let mut p = 0usize;
        while p + 1 < buf.len() && buf[p + 1] != b'*' {
            p += 1;
        }
        loop {
            if buf[p] == b'*' {
                break;
            }
            if buf[p] != b'\'' {
                if p == 0 {
                    break;
                }
                p -= 1;
                continue;
            }
            if p == 0 {
                break;
            }
            p -= 1;
            let p16 = kgx.contains(&buf[p]);
            if p16 {
                let mut p17 = false;
                for &t in &kgx {
                    if p > 0 && buf[p - 1] == t {
                        p17 = true;
                        break;
                    }
                }
                if p17 {
                    insert_at(&mut buf, p, b'\'');
                    if p > 0 {
                        p -= 1;
                    }
                    continue;
                }
            }
        }
    }
    // --- doubled consonant marker ^ and C'C' -> C" (0x159c) ---
    let v6 = cp1251("оаэыиу");
    {
        let mut p = 0usize;
        while p + 1 < buf.len() && buf[p + 1] != b'*' {
            if !v6.contains(&buf[p]) {
                if buf[p + 1] == buf[p] && buf[p] != 0xf0 {
                    buf[p + 1] = b'^';
                }
                if p + 3 < buf.len()
                    && buf[p + 2] == buf[p]
                    && buf[p + 1] == b'\''
                    && buf[p + 3] == b'\''
                {
                    buf[p + 3] = b'"';
                    let count = buf.len() - (p + 3);
                    memmove_within(&mut buf, p + 1, p + 3, count);
                }
            }
            p += 1;
        }
    }

    // --- unstressed vowel reduction around stress (0x165f..0x1810) ---
    let stress = find(&buf, b"+");
    if let Some(plus) = stress {
        // forward loop from plus+1 to closing '*' (calls 0x190f)
        let mut p = plus + 1;
        while p < buf.len() && buf[p] != b'*' {
            let c = buf[p];
            if v6.contains(&c) {
                let mut di = 1usize;
                if p >= 1 && buf[p - 1] == b'+' {
                    di = 2;
                }
                let prev_vowel = p >= di && ctx.vowel8.contains(&buf[p - di]);
                let mode = if (p + 1 < buf.len() && buf[p + 1] != b'*') && !prev_vowel {
                    1
                } else {
                    2
                };
                helper_190f(ctx, &mut buf, p, mode);
            }
            p += 1;
        }
        // backward loop and forward? original has two loops: from plus-2 down
        // to leading star (the code at 0x1735 with mode switching 2->1).
        let mut mode = 2usize;
        if plus >= 2 {
            let mut p = plus - 2;
            loop {
                if buf[p] == b'*' {
                    break;
                }
                let c = buf[p];
                if v6.contains(&c) {
                    let mut di = 1usize;
                    if p >= 1 && buf[p - 1] == b'+' {
                        di = 2;
                    }
                    let prev_vowel = p >= di && ctx.vowel8.contains(&buf[p - di]);
                    if p >= 1 && buf[p - 1] == b'*' {
                        helper_190f(ctx, &mut buf, p, 2);
                        if mode == 2 {
                            mode = 1;
                        }
                    } else if !prev_vowel {
                        helper_190f(ctx, &mut buf, p, mode);
                        if mode == 2 {
                            mode = 1;
                        }
                    } else {
                        helper_190f(ctx, &mut buf, p, 2);
                        if mode == 2 {
                            mode = 1;
                        }
                    }
                }
                if p == 0 {
                    break;
                }
                p -= 1;
            }
        }
        // 0x1810: й between vowels -> '(' (search '+' then scan)
        let mut p = plus;
        while p + 1 < buf.len() && buf[p + 1] != b'*' {
            if buf[p] == 0xe9 {
                let mut a = p.wrapping_sub(1);
                if a < buf.len() && (buf[a] == b'+' || buf[a] == b'1' || buf[a] == b'2') {
                    if a == 0 {
                        continue;
                    }
                    a -= 1;
                }
                let mut b = p + 1;
                if b < buf.len() && buf[b] == b'\'' {
                    b += 1;
                }
                let left_v = a < buf.len() && ctx.vowel8.contains(&buf[a]);
                let right_v = b < buf.len() && ctx.vowel8.contains(&buf[b]);
                if left_v && right_v {
                    buf[p] = b'(';
                }
            }
            p += 1;
        }
    }
    buf
}

fn helper_190f(ctx: &Seg5Ctx, buf: &mut Vec<u8>, m: usize, mode: usize) {
    // default: no non-'+' preceding vowel? compute p11/p12 as in disassembly
    let mut step = 1usize;
    if m >= 1 && buf[m - 1] == b'+' {
        step = 2;
    }
    let p11 = m >= step && ctx.vowel8.contains(&buf[m - step]);
    let p12 = !p11 && m >= 1 && buf[m - 1] != b'*';
    let mut p13 = false;
    if mode == 1 {
        if buf[m] == 0xf3 {
            // у -> у1
            insert_at(buf, m + 1, b'1');
            return;
        }
        if buf[m] == 0xe8 {
            p13 = true;
        }
        if buf[m] == 0xee {
            // о
            if !helper_1c06(&buf[1..], &ctx.h_list_c) {
                if m >= 1 && (buf[m - 1] == b'\'' || buf[m - 1] == b'"') {
                    buf[m] = 0xfc;
                } else {
                    buf[m] = 0xfa;
                }
            }
        } else {
            if m >= 1 && (buf[m - 1] == b'\'' || buf[m - 1] == b'"') {
                buf[m] = 0xfc;
            } else {
                buf[m] = 0xfa;
            }
        }
        if p13 && m >= 1 && buf[m - 1] == b'+' {
            buf[m] = 0xfc;
        }
        return;
    }
    match buf[m] {
        0xe0 => {
            // а
            if m + 1 < buf.len() && buf[m + 1] == b'*' {
                return;
            }
            if m >= 1 && (buf[m - 1] == b'\'' || buf[m - 1] == b'"') {
                buf[m] = 0xe8;
                return;
            }
            if p12 && helper_1c06(&buf, &ctx.h_list_b) {
                buf[m] = 0xfb;
            }
        }
        0xe8 => { /* и */ }
        0xee => {
            // о
            if m + 1 < buf.len() && buf[m + 1] == b'*' && p11 {
                return;
            }
            if m >= 1 && (buf[m - 1] == b'\'' || buf[m - 1] == b'"') {
                buf[m] = 0xe8;
                return;
            }
            if !helper_1c06(&buf, &ctx.h_list_a) {
                buf[m] = 0xe0;
            }
        }
        0xf3 => {
            // у -> у2
            insert_at(buf, m + 1, b'2');
        }
        0xfb => { /* ы */ }
        0xfd => {
            // э
            if m + 1 < buf.len() && buf[m + 1] == b'*' {
                return;
            }
            if m >= 1 && (buf[m - 1] == b'\'' || buf[m - 1] == b'"') {
                buf[m] = 0xe8;
                return;
            }
            if p12 {
                buf[m] = 0xfb;
            }
        }
        _ => {}
    }
}

fn final_voicing_pass(buf: &mut Vec<u8>, entry: Option<(usize, bool, bool)>) {
    let d10 = cp1251("дзбгжвжhzj");
    let c10 = cp1251("тспкщфщхцч");
    // use exact C10 extracted table (тспкшфщхцч)
    let c10 = cp1251("тспкшфщхцч");
    if buf.len() < 3 {
        return;
    }
    let mut p;
    let mut p16;
    let mut p17;
    let mut off16 = 0usize;
    let mut off17 = 0usize;
    if let Some((ep, e16, e17)) = entry {
        // jump directly to label 0x1304 with persisted flags and pointer
        p = ep.min(buf.len() - 1);
        p16 = e16;
        p17 = e17;
        // label 0x1304 inner loop
        loop {
            if p17 {
                if p == 0 {
                    break;
                }
                p -= 1;
                if buf[p] == b'\'' {
                    if p == 0 {
                        break;
                    }
                    p -= 1;
                }
                let mut hit = None;
                for si in 0..6usize {
                    if buf[p] == d10[si] {
                        hit = Some(si);
                        break;
                    }
                }
                if let Some(si) = hit {
                    buf[p] = c10[si];
                    continue;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        if !p16 && !p17 {
            if p == 0 {
                return;
            }
            p -= 1;
        }
        if p >= buf.len() || buf[p] == b'*' {
            return;
        }
    } else {
        // normal entry 0x11ce: locate last letter and devoice it
        p = 0usize;
        while p + 1 < buf.len() && buf[p + 1] != b'*' {
            p += 1;
        }
        p16 = false;
        p17 = false;
        for si in 0..6usize {
            if buf[p] == d10[si] {
                p16 = true;
                off16 = si;
                break;
            }
        }
        if !p16 && buf[p] == b'\'' && p > 0 {
            for si in 0..6usize {
                if buf[p - 1] == d10[si] {
                    p17 = true;
                    off17 = si;
                    break;
                }
            }
        }
        if p16 {
            buf[p] = c10[off16];
        }
        if p17 && p > 0 {
            buf[p - 1] = c10[off17];
        }
        if buf[p] == b'*' {
            return;
        }
    }
    // main loop from 0x126b / condition 0x1358
    loop {
        if p >= buf.len() || buf[p] == b'*' {
            break;
        }
        // 0x126b
        if buf[p] == b'\'' {
            if p == 0 {
                break;
            }
            p -= 1;
        }
        p16 = false;
        off16 = 0;
        for si in 0..5usize {
            if buf[p] == d10[si] {
                p16 = true;
                off16 = si;
                break;
            }
        }
        if !p16 {
            p17 = false;
            off17 = 0;
            for si in 0..10usize {
                if buf[p] == c10[si] {
                    p17 = true;
                    off17 = si;
                    break;
                }
            }
        }
        // 0x12c1
        if p16 {
            if p == 0 {
                break;
            }
            p -= 1;
            if buf[p] == b'\'' {
                if p == 0 {
                    break;
                }
                p -= 1;
            }
            let mut p15 = false;
            let mut si2 = 0usize;
            for si in 0..10usize {
                if buf[p] == c10[si] {
                    p15 = true;
                    si2 = si;
                    break;
                }
            }
            if p15 {
                if si2 < d10.len() {
                    buf[p] = d10[si2];
                }
            }
        }
        // label 0x1304 inner loop (p17 may persist from above)
        loop {
            if !p17 {
                break;
            }
            if p == 0 {
                break;
            }
            p -= 1;
            if buf[p] == b'\'' {
                if p == 0 {
                    break;
                }
                p -= 1;
            }
            let mut hit = None;
            for si in 0..6usize {
                if buf[p] == d10[si] {
                    hit = Some(si);
                    break;
                }
            }
            if let Some(si) = hit {
                buf[p] = c10[si];
            } else {
                break;
            }
        }
        // 0x1349
        if !p16 && !p17 {
            if p == 0 {
                break;
            }
            p -= 1;
        }
        // 0x1358
        if p >= buf.len() || buf[p] == b'*' {
            break;
        }
    }
}
