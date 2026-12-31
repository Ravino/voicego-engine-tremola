//! Clean-room implementation of the built-in engine built-in score pipeline and G2P
//! (ord165 -> ord170/173/175/180/181) using only format facts and tables
//! extracted from the local voice data.

use crate::builtin::BuiltinScore;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
pub struct ScoreTables {
    pub t16e4: Vec<u8>,
    pub t1708: Vec<u8>,
    pub t172c: Vec<u8>,
    pub t1732: Vec<u8>,
    pub t1738: Vec<u8>,
    pub feat_bases: Vec<usize>,
    pub feat_b: Vec<Vec<u8>>,
    pub feat_weights: Vec<u8>,
    pub t17a2: Vec<u8>,
    pub t1860_ext: Vec<u8>,
    pub classes: Vec<ClassTables>,
    pub rows_sel_table: Vec<u8>,
    pub patterns: HashMap<String, Vec<Vec<u8>>>,
    pub feature_strings: FeatureStrings,
    pub sep_replace: u8,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClassTables {
    pub classbyte: u16,
    pub table_a: Vec<u8>,
    pub table_b: Vec<u16>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FeatureStrings {
    pub s1776: Vec<u8>,
    pub s176a: Vec<u8>,
    pub s178e: Vec<u8>,
    pub s177c: Vec<u8>,
    pub s1794: Vec<u8>,
    pub s179a: Vec<u8>,
    pub c1: Vec<u8>,
    pub c2: Vec<u8>,
    pub c3: Vec<u8>,
    pub c4: Vec<u8>,
    pub c5: Vec<u8>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct G2pTables {
    pub far_tables: G2pFarTables,
    pub strings: G2pStrings,
    pub const_cs1925: Vec<u8>,
    pub const_cs1930: Vec<u8>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct G2pFarTables {
    #[serde(rename = "f16")]
    pub f16: Vec<Vec<u8>>,
    #[serde(rename = "105e")]
    pub t105e: Vec<Vec<u8>>,
    #[serde(rename = "10b0")]
    pub t10b0: Vec<Vec<u8>>,
    #[serde(rename = "1176")]
    pub t1176: Vec<Vec<u8>>,
    #[serde(rename = "1214")]
    pub t1214: Vec<Vec<u8>>,
    #[serde(rename = "128a")]
    pub t128a: Vec<Vec<u8>>,
    #[serde(rename = "12ba")]
    pub t12ba: Vec<Vec<u8>>,
    #[serde(rename = "12e6")]
    pub t12e6: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct G2pStrings {
    pub dc6: Vec<u8>,
    pub df0: Vec<u8>,
    pub e06: Vec<u8>,
    pub e12: Vec<u8>,
    pub e18: Vec<u8>,
    pub e1e: Vec<u8>,
    pub e34: Vec<u8>,
    pub e3c: Vec<u8>,
    pub e4a: Vec<u8>,
    pub e52: Vec<u8>,
    pub e5a: Vec<u8>,
    pub e62: Vec<u8>,
    pub e6a: Vec<u8>,
    pub e72: Vec<u8>,
    pub e78: Vec<u8>,
    pub e82: Vec<u8>,
    #[serde(rename = "1042")]
    pub s1042: Vec<u8>,
    #[serde(rename = "106e")]
    pub s106e: Vec<u8>,
}

#[inline]
fn find1(s: &[u8], c: u8) -> usize {
    match s.iter().position(|&b| b == c) {
        Some(i) => i + 1,
        None => 0,
    }
}

#[inline]
fn find_bytes1(hay: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() {
        return 1;
    }
    if needle.is_empty() || needle.len() > hay.len() {
        return 0;
    }
    for i in 0..=hay.len() - needle.len() {
        if &hay[i..i + needle.len()] == needle {
            return i + 1;
        }
    }
    0
}

struct G2pState {
    idx: usize,
    stress_flag: u8,
}

pub struct G2p<'a> {
    t: &'a G2pTables,
    phone: Vec<u8>,
    stress_pos: isize,
}

impl<'a> G2p<'a> {
    pub fn new(t: &'a G2pTables) -> Self {
        Self {
            t,
            phone: Vec::new(),
            stress_pos: -1,
        }
    }

    fn append(&mut self, b: u8) -> bool {
        if self.phone.len() < 0x18f {
            self.phone.push(b);
            true
        } else {
            false
        }
    }

    fn app_table(&mut self, tbl: &[Vec<u8>], idx: usize) -> bool {
        if idx < tbl.len() {
            for &b in &tbl[idx] {
                self.append(b);
            }
            true
        } else {
            false
        }
    }

    fn app_select(&mut self, s: &[u8], idx1: usize) -> bool {
        if idx1 >= 1 && idx1 <= s.len() {
            self.append(s[idx1 - 1])
        } else {
            false
        }
    }

    #[inline]
    fn read(word: &[u8], idx: usize) -> u8 {
        if idx >= 1 && idx <= word.len() {
            word[idx - 1]
        } else {
            0x20
        }
    }

    fn ord164(&mut self, word: &[u8], st: &mut G2pState, arg: u8) -> u8 {
        match arg {
            0x32 => {
                st.idx = 0;
                0x20
            }
            0 => Self::read(word, st.idx),
            1 => {
                let mut i = st.idx + 1;
                while i <= word.len() && matches!(word[i - 1], 0x2b | 0x5c) {
                    st.stress_flag = 1;
                    i += 1;
                }
                Self::read(word, i)
            }
            2 => {
                let mut i = st.idx + 1;
                while i <= word.len() && matches!(word[i - 1], 0x2b | 0x5c) {
                    i += 1;
                }
                i += 1;
                while i <= word.len() && matches!(word[i - 1], 0x2b | 0x5c) {
                    i += 1;
                }
                Self::read(word, i)
            }
            0x0a => {
                st.idx += 1;
                while st.idx <= word.len() && matches!(word[st.idx - 1], 0x2b | 0x5c) {
                    if self.stress_pos == -1 {
                        self.append(0x34);
                    }
                    st.stress_flag = 0;
                    st.idx += 1;
                }
                Self::read(word, st.idx)
            }
            _ => 0x20,
        }
    }

    fn ord163(&mut self, flag: u8, a: u8, b: u8, c: u8) -> bool {
        let mut st: u8 = 0x30;
        let mut ret = true;
        if (b'1'..=b'9').contains(&a) {
            let t = self.t;
            ret = self.app_table(&t.far_tables.t128a, (a - b'1') as usize);
            self.append(0x2a);
        }
        if (b > b'1' && b <= b'9') || (b == b'0' && a == b'/') {
            let t = self.t;
            ret = self.app_table(&t.far_tables.t1214, (b - b'0') as usize);
            self.append(0x2a);
        } else if b == b'1' {
            st = 0x3a;
        }
        if (c == b'1' || c == b'2') && flag == 0 && st == 0x30 {
            let t = self.t;
            return self.app_table(&t.far_tables.t12ba, (c - b'1') as usize);
        }
        let use_units = (b'1'..=b'9').contains(&c)
            || (c == b'0' && a == b'/' && (b == b'/' || b == b'0'))
            || st == 0x3a;
        if use_units {
            let idx = st as usize + c as usize - 0x60;
            let t = self.t;
            if idx < t.far_tables.t1176.len() {
                ret = self.app_table(&t.far_tables.t1176, idx);
            }
        }
        ret
    }

    fn translate_number(&mut self, word: &[u8]) {
        let n = word.len();
        let mut g = ((n - 1) / 3) as isize;
        loop {
            let start = n as isize - 3 * g - 2;
            let read_slot = |slot: isize| -> u8 {
                if slot >= 1 && slot <= n as isize {
                    word[(slot - 1) as usize]
                } else {
                    b'/'
                }
            };
            let c0 = read_slot(start);
            let c1 = read_slot(start + 1);
            let c2 = read_slot(start + 2);
            if !(c0 == b'0' && c1 == b'0' && c2 == b'0') {
                self.ord163(if g == 1 { 0 } else { 1 }, c0, c1, c2);
                if g > 0 {
                    self.append(0x2a);
                    let t = self.t;
                    if (g - 1) >= 0 {
                        self.app_table(&t.far_tables.t12e6, (g - 1) as usize);
                    }
                    if c1 == b'1' || c2 > b'4' {
                        if g > 1 {
                            self.append(0x02);
                            self.append(0x06);
                        }
                    } else {
                        if c2 == b'1' && g == 1 {
                            self.append(0x02);
                        }
                        if c2 > b'1' && g == 1 {
                            self.append(0x05);
                        }
                        if c2 > b'1' && g > 1 {
                            self.append(0x02);
                        }
                    }
                    self.append(0x2b);
                }
            }
            if g == 0 {
                break;
            }
            g -= 1;
        }
        if !self.phone.is_empty() && *self.phone.last().unwrap() == 0x2b && self.phone.len() < 0x18e
        {
            self.phone.pop();
        }
    }

    pub fn run(&mut self, word: &[u8]) -> Vec<u8> {
        self.phone.clear();
        self.stress_pos = -1;
        if word.is_empty() {
            return Vec::new();
        }
        if word[0].is_ascii_digit() && word[word.len() - 1].is_ascii_digit() {
            if word.len() == 7 {
                let w = word.to_vec();
                self.ord163(1, w[0], w[1], w[2]);
                self.append(0x2b);
                self.ord163(1, b'/', w[3], w[4]);
                self.append(0x2b);
                self.ord163(1, b'/', w[5], w[6]);
                self.append(0x2b);
            } else {
                self.translate_number(word);
            }
        }
        let mut st = G2pState {
            idx: 0,
            stress_flag: 0,
        };
        self.ord164(word, &mut st, 0x32);
        let mut prev = 0x20u8;
        st.stress_flag = 0;
        loop {
            let cur = self.ord164(word, &mut st, 0x0a);
            if cur == 0x20 {
                break;
            }
            let cur2 = self.ord164(word, &mut st, 0);
            let nxt = self.ord164(word, &mut st, 1);
            let nxt2 = self.ord164(word, &mut st, 2);
            self.process_char(word, &mut st, prev, cur2, nxt, nxt2);
            prev = cur2;
        }
        self.phone.clone()
    }

    fn process_char(
        &mut self,
        word: &[u8],
        st: &mut G2pState,
        prev: u8,
        cur: u8,
        nxt: u8,
        nxt2: u8,
    ) {
        let t = self.t;
        let s = &t.strings;
        let ft = &t.far_tables;
        let lidx = find1(&s.dc6, cur);
        if lidx != 0 && prev == 0x20 && nxt == 0x20 {
            self.stress_pos = self.phone.len() as isize;
            self.app_table(&ft.f16, lidx - 1);
            return;
        }
        let idx = st.idx;
        let n = word.len();
        if idx + 2 == n && idx != 1 {
            let sub = &word[idx - 1..idx + 2];
            let mut p = find_bytes1(&s.s1042, sub);
            if p == 1 && idx == 3 && word[0..2] == [0xac, 0xad] {
                p = 0;
            }
            if p == 1 && idx == 5 && word[2..4] == [0xac, 0xad] {
                p = 0;
            }
            if p != 0 && (p - 1) % 3 == 0 {
                let k = p / 3;
                if k < ft.t105e.len() {
                    self.app_table(&ft.t105e, k);
                    st.idx = n;
                    return;
                }
            }
        }
        if idx + 3 == n {
            let sub = &word[idx - 1..idx + 3];
            let mut p = find_bytes1(&s.s106e, sub);
            if p == 5 && idx == 3 && word[0..2] == [0xac, 0xad] {
                p = 0;
            }
            if p == 5 && idx == 5 && word[2..4] == [0xac, 0xad] {
                p = 0;
            }
            if idx == 1 {
                if p != 0x0d {
                    p = 0;
                } else {
                    self.append(0x0a);
                }
            }
            if p != 0 && (p - 1) % 4 == 0 {
                let mut k = p / 4;
                if k > 3 && find1(&s.df0, prev) != 0 {
                    k += 1;
                }
                if k < ft.t10b0.len() {
                    self.app_table(&ft.t10b0, k);
                    st.idx = n;
                    return;
                }
            }
        }
        if find1(&s.e06, cur) != 0 {
            if prev == 0xec {
                self.append(0x0a);
            } else if find1(&s.e12, cur) != 0 {
                if find1(&s.e06, prev) != 0 || prev == 0x20 || prev == 0xea {
                    self.append(0x0a);
                }
            }
            let mut vi = find1(&s.e18, cur) + find1(&s.e12, cur);
            if cur == 0xae && st.stress_flag == 0 {
                vi += 1;
            }
            if cur == 0xa8 {
                vi = 6;
            }
            if cur == 0xef && st.stress_flag == 0 && prev != 0x20 && nxt != 0x20 {
                vi = 2;
            }
            if cur == 0xef && st.stress_flag == 0 && prev == 0x20 {
                vi = 2;
            }
            if cur == 0xef && nxt == 0xe2 {
                vi = 5;
            }
            self.app_select(&s.e6a, vi);
            return;
        }
        if find1(&s.e1e, cur) != 0 && (find1(&s.e12, nxt) != 0 || nxt == 0xec) {
            let p = find1(&s.e1e, prev);
            if p != 0 {
                self.app_select(&s.e72, p);
            }
        }
        let idx = find1(&s.df0, cur);
        if idx == 0 {
            return;
        }
        if idx < 0xa {
            if nxt == 0xec || find1(&s.e12, nxt) != 0 {
                self.app_select(&s.e78, idx);
            } else {
                self.app_select(&s.e82, idx);
            }
            return;
        }
        let in_voiceless = nxt == 0x20 || find1(&t.const_cs1925, nxt) != 0;
        let idx_obstruent = |s: &G2pStrings| -> usize {
            let v = find1(&s.e3c, cur);
            if v != 0 {
                v
            } else {
                find1(&s.e34, cur)
            }
        };
        if in_voiceless {
            let ii = idx_obstruent(s);
            if nxt == 0xe8 && ii == 2 {
                self.append(0x27);
            } else {
                self.app_select(&s.e4a, ii);
            }
            return;
        }
        if nxt == 0xec {
            if nxt2 == 0x20 || find1(&t.const_cs1925, nxt2) != 0 {
                let ii = idx_obstruent(s);
                self.app_select(&s.e52, ii);
            } else {
                let a = find1(&s.e3c, cur);
                if a != 0 {
                    self.app_select(&s.e52, a);
                } else {
                    self.app_select(&s.e5a, find1(&s.e34, cur));
                }
            }
            return;
        }
        if find1(&s.e12, nxt) != 0 {
            let a = find1(&s.e3c, cur);
            if a != 0 {
                self.app_select(&s.e52, a);
            } else {
                self.app_select(&s.e5a, find1(&s.e34, cur));
            }
            return;
        }
        if find1(&t.const_cs1930, nxt) != 0 {
            let ii = idx_obstruent(s);
            if nxt == 0xa6 && ii == 2 {
                self.append(0x09);
            } else {
                self.app_select(&s.e62, ii);
            }
            return;
        }
        let a = find1(&s.e3c, cur);
        if a != 0 {
            self.app_select(&s.e4a, a);
        } else {
            let v = find1(&s.e34, cur);
            if nxt == 0xa6 && v == 2 {
                self.append(0x09);
            } else {
                self.app_select(&s.e62, v);
            }
        }
    }
}

const PHONE_BASE: usize = 0x3cd6;
const WORK_BASE: usize = 0x6657;

pub struct ScorePipeline<'a> {
    t: &'a ScoreTables,
    d: Vec<u8>,
    // per-ScoreState tables derived from t
    events: Vec<u16>,
    durs: Vec<u16>,
    durb: Vec<u8>,
    w5cea: Vec<u16>,
    count_664c: usize,
    e_664e: u8,
    p_6652: usize,
    rows_sel: u8,
    w6654: u16,
    w431c: u16,
    w431e: u16,
    // ord181
    base_a: Vec<u8>,
    base_b: Vec<u16>,
    classbyte: u16,
    w6df8: Vec<u16>,
    w6e38: Vec<u16>,
    w6e16: Vec<u16>,
}

impl<'a> ScorePipeline<'a> {
    pub fn new(t: &'a ScoreTables) -> Self {
        Self {
            t,
            d: vec![0u8; 0x10000],
            events: Vec::new(),
            durs: Vec::new(),
            durb: Vec::new(),
            w5cea: Vec::new(),
            count_664c: 0,
            e_664e: 0,
            p_6652: 0,
            rows_sel: 0,
            w6654: 0,
            w431c: 0,
            w431e: 0,
            base_a: Vec::new(),
            base_b: Vec::new(),
            classbyte: 0,
            w6df8: Vec::new(),
            w6e38: Vec::new(),
            w6e16: Vec::new(),
        }
    }

    #[inline]
    fn b(&self, a: usize) -> u8 {
        self.d.get(a).copied().unwrap_or(0)
    }
    #[inline]
    fn setb(&mut self, a: usize, v: u8) {
        if a < self.d.len() {
            self.d[a] = v;
        }
    }
    #[inline]
    fn u16d(&self, a: usize) -> u16 {
        u16::from_le_bytes([self.b(a), self.b(a + 1)])
    }
    #[inline]
    fn w16d(&mut self, a: usize, v: u16) {
        self.setb(a, (v & 0xff) as u8);
        self.setb(a + 1, (v >> 8) as u8);
    }
    #[inline]
    fn phone(&self, i: isize) -> u8 {
        if i < 0 || i >= 0x200 {
            0x2a
        } else {
            self.b(PHONE_BASE + i as usize)
        }
    }

    fn ord176(&self, code: u8) -> u8 {
        let fs = &self.t.feature_strings;
        if fs.c1.contains(&code) {
            1
        } else if fs.c2.contains(&code) {
            2
        } else if fs.c3.contains(&code) {
            3
        } else if fs.c4.contains(&code) {
            4
        } else if fs.c5.contains(&code) {
            5
        } else {
            0
        }
    }

    fn ord0e4(&mut self) {
        let v = self.b(0x6dce).wrapping_add(1);
        self.setb(0x6dce, v);
        if self.b(0x6dc8) == 0 && self.b(0x6dca) > 1 {
            self.setb(0x6dc8, self.b(0x6dc8).wrapping_add(1));
            self.setb(0x6dcd, self.b(0x6dcd).wrapping_add(1));
        }
        let idx1 = WORK_BASE + 0xc8 + self.b(0x6dce) as usize;
        let v = self.b(0x6dc8);
        self.setb(idx1, v);
        self.setb(0x6dc8, 0);
        if self.b(0x6dd1) == 1 {
            let off = WORK_BASE + 0x64 + self.b(0x6dcd) as usize;
            let nv = self.b(off).wrapping_add(self.b(0x6dca));
            self.setb(off, nv);
        }
        self.setb(0x6dca, 0);
        self.setb(0x6dc9, self.b(0x6dc9).wrapping_add(1));
    }

    fn ord163(&mut self) {
        for i in 0..0x12c {
            self.setb(WORK_BASE + i, 0);
        }
        for a in [
            0x6dc8usize,
            0x6dc9,
            0x6dca,
            0x6dcb,
            0x6dcc,
            0x6dcd,
            0x6dce,
            0x6dcf,
        ] {
            self.setb(a, 0);
        }
        self.setb(0x6dd0, 1);
        self.setb(0x6dd1, 0);
        self.w16d(0x6dc6, 0);
        self.setb(0x6dd4, 0x2a);
        loop {
            let idx = self.u16d(0x6dc6) as isize;
            let d2 = self.phone(idx);
            let d3 = self.phone(idx + 1);
            self.setb(0x6dd2, d2);
            self.setb(0x6dd3, d3);
            if (0x2b..=0x33).contains(&d2) {
                let pos = match d2 {
                    0x2d => 1u8,
                    0x2c => 2,
                    0x2e => 3,
                    _ => 0,
                };
                self.setb(0x6cfd, pos + 1);
                self.ord0e4();
                let n = self.b(0x6dcf).wrapping_add(1);
                self.setb(0x6dcf, n);
                let v = self.b(0x6dc9);
                let off = WORK_BASE + 0xfa + self.b(0x6dcf) as usize;
                self.setb(off, v);
                return;
            }
            if d2 <= 0x05 {
                self.setb(0x6dca, self.b(0x6dca).wrapping_add(1));
                self.setb(0x6dd1, 0);
                self.setb(0x6dcd, self.b(0x6dcd).wrapping_add(1));
                let off = WORK_BASE + 0x64 + self.b(0x6dcd) as usize;
                let v = self.b(0x6dca);
                self.setb(off, v);
                if d3 == 0x34 {
                    let off2 = WORK_BASE + self.b(0x6dcd) as usize;
                    self.setb(off2, 1);
                    if self.b(0x6dd0) == 0 {
                        let n = self.b(0x6dcf).wrapping_add(1);
                        self.setb(0x6dcf, n);
                        let v2 = self.b(0x6dc9);
                        let off3 = WORK_BASE + 0xfa + self.b(0x6dcf) as usize;
                        self.setb(off3, v2);
                        self.setb(0x6dc9, 0);
                    } else {
                        self.setb(0x6dd0, 0);
                    }
                    self.w16d(0x6dc6, (idx + 1) as u16);
                    let idx2 = idx + 1;
                    self.setb(0x6dd3, self.phone(idx2 + 1));
                } else if d3 == 0x35 {
                    let off2 = WORK_BASE + self.b(0x6dcd) as usize;
                    self.setb(off2, 0xff);
                    self.w16d(0x6dc6, (idx + 1) as u16);
                } else {
                    let off2 = WORK_BASE + self.b(0x6dcd) as usize;
                    self.setb(off2, 0);
                }
                self.setb(0x6dca, 0);
                self.setb(0x6dc8, self.b(0x6dc8).wrapping_add(1));
                self.setb(0x6dcb, 1);
                self.setb(0x6dcc, 0);
            } else if d2 == 0x2a {
                self.ord0e4();
                self.setb(0x6dcb, 1);
                self.setb(0x6dcc, 0);
            } else {
                self.setb(0x6dd1, 1);
                if self.b(0x6dcc) == 1 && self.b(0x6dd4) != 0x2a {
                    self.setb(0x6dcc, 0);
                    let ca = self.ord176(self.b(0x6dd4));
                    let cb = self.ord176(d2);
                    if ca == 0 && cb == 0 {
                        self.setb(0x6dd5, 0);
                        self.setb(0x6dd6, 0);
                    }
                    if ca == 0 && cb == 0 && !(self.b(0x6dd5) < self.b(0x6dd6)) {
                        let off = WORK_BASE + 0x64 + self.b(0x6dcd) as usize;
                        let nv = self.b(off).wrapping_add(1);
                        self.setb(off, nv);
                        self.setb(0x6dca, self.b(0x6dca).wrapping_sub(1));
                        self.setb(0x6dca, self.b(0x6dca).wrapping_add(1));
                    } else {
                        if self.b(0x6dcb) == 1 {
                            self.setb(0x6dcc, 1);
                            self.setb(0x6dcb, 0);
                        }
                        self.setb(0x6dca, self.b(0x6dca).wrapping_add(1));
                    }
                } else {
                    if self.b(0x6dcb) == 1 {
                        self.setb(0x6dcc, 1);
                        self.setb(0x6dcb, 0);
                    }
                    self.setb(0x6dca, self.b(0x6dca).wrapping_add(1));
                }
            }
            let idx2 = self.u16d(0x6dc6) as isize;
            self.w16d(0x6dc6, (idx2 + 1) as u16);
            self.setb(0x6dd4, self.b(0x6dd2));
            self.setb(0x6dd2, self.b(0x6dd3));
            self.setb(0x6dd3, self.phone(idx2 + 2));
        }
    }

    fn ord382(&mut self) {
        self.setb(0x6dd8, 1);
        self.setb(0x6dcd, 0);
        self.setb(0x6dce, 0);
        loop {
            if self.b(0x6dd8) > self.b(0x6dcf) {
                return;
            }
            self.setb(0x6dda, self.b(0x6dce));
            self.setb(0x6ddb, 1);
            while self.b(WORK_BASE + 0xfa + self.b(0x6dd8) as usize) >= self.b(0x6ddb) {
                self.setb(0x6dd9, 1);
                self.setb(0x6dce, self.b(0x6dce).wrapping_add(1));
                while self.b(WORK_BASE + 0xc8 + self.b(0x6dce) as usize) >= self.b(0x6dd9) {
                    self.setb(0x6dcd, self.b(0x6dcd).wrapping_add(1));
                    let st = self.b(WORK_BASE + self.b(0x6dcd) as usize);
                    if st == 1 {
                        let off = WORK_BASE + 0x32 + self.b(0x6dce) as usize;
                        self.setb(off, 1);
                        let ddc0 = (self.b(0x6dcd) as i32 + 1) - self.b(0x6dd9) as i32;
                        self.setb(0x6ddc, (ddc0 & 0xff) as u8);
                        let mut ddc = ddc0;
                        let d = self.b(0x6dcd) as i32 - 2;
                        while ddc <= d {
                            self.setb(WORK_BASE + (ddc as usize & 0xff), 3);
                            ddc += 1;
                        }
                        self.setb(0x6ddc, (ddc & 0xff) as u8);
                        if self.b(0x6dd9) != 1 {
                            let pos = (self.b(0x6dcd) as usize).wrapping_sub(1) & 0xff;
                            self.setb(WORK_BASE + pos, 2);
                        }
                        let ddc2 = (self.b(WORK_BASE + 0xc8 + self.b(0x6dce) as usize) as i32
                            + self.b(0x6dcd) as i32)
                            - self.b(0x6dd9) as i32;
                        self.setb(0x6ddc, (ddc2 & 0xff) as u8);
                        let mut ddd = self.b(0x6dcd) as i32 + 2;
                        self.setb(0x6ddd, (ddd & 0xff) as u8);
                        while ddd <= ddc2 {
                            self.setb(WORK_BASE + (ddd as usize & 0xff), 5);
                            ddd += 1;
                        }
                        if self.b(WORK_BASE + 0xc8 + self.b(0x6dce) as usize) != self.b(0x6dd9) {
                            let pos = (self.b(0x6dcd) as usize).wrapping_add(1) & 0xff;
                            self.setb(WORK_BASE + pos, 4);
                        }
                        self.setb(WORK_BASE + self.b(0x6dcd) as usize, 1);
                    }
                    self.setb(0x6dd9, self.b(0x6dd9).wrapping_add(1));
                }
                self.setb(0x6ddb, self.b(0x6ddb).wrapping_add(1));
            }
            self.setb(0x6ddb, 1);
            self.setb(0x6dce, self.b(0x6dda));
            self.setb(0x6ddc, self.b(WORK_BASE + 0xfa + self.b(0x6dd8) as usize));
            while self.b(0x6ddb) <= self.b(0x6ddc) {
                self.setb(0x6dce, self.b(0x6dce).wrapping_add(1));
                if self.b(WORK_BASE + 0x32 + self.b(0x6dce) as usize) == 1 {
                    let mut ddd = self.b(0x6dce) as i32 + 2 - self.b(0x6ddb) as i32;
                    let ddd0 = ddd;
                    self.setb(0x6ddd, (ddd & 0xff) as u8);
                    while ddd <= self.b(0x6dce) as i32 {
                        let off = WORK_BASE + 0x31 + (ddd as usize & 0xff);
                        self.setb(off, 2);
                        ddd += 1;
                    }
                    let _ = ddd0;
                    ddd = self.b(0x6dce) as i32 + 1;
                    self.setb(0x6ddd, (ddd & 0xff) as u8);
                    let dx = self.b(WORK_BASE + 0xfa + self.b(0x6dd8) as usize) as i32
                        + self.b(0x6dce) as i32
                        - self.b(0x6ddb) as i32;
                    while ddd <= dx {
                        let off = WORK_BASE + 0x32 + (ddd as usize & 0xff);
                        self.setb(off, 3);
                        ddd += 1;
                    }
                    let off = WORK_BASE + 0x32 + self.b(0x6dce) as usize;
                    self.setb(off, 1);
                }
                self.setb(0x6ddb, self.b(0x6ddb).wrapping_add(1));
            }
            self.setb(0x6dd8, self.b(0x6dd8).wrapping_add(1));
        }
    }
}

impl<'a> ScorePipeline<'a> {
    fn emit_feature(&mut self, bp: &mut [i32; 0x18]) {
        bp[9] = (bp[9] + 1) & 0xff;
        let p = bp[9] as usize;
        self.setb(0x6784 + p, bp[6] as u8);
        self.setb(0x67e8 + p, bp[0xb] as u8);
        self.setb(
            0x6d60 + p,
            if (0x14..=0x1f).contains(&bp[6]) { 1 } else { 0 },
        );
        self.setb(0x684c + p, if bp[0xa] != 0 { bp[0xa] as u8 } else { 4 });
        self.setb(0x68b0 + p, bp[0xc] as u8);
        let prev = bp[6] as u8;
        let cur = bp[5] as u8;
        let fs = &self.t.feature_strings;
        let pair = (fs.s1776.contains(&prev) && fs.s176a.contains(&cur))
            || (fs.s178e.contains(&prev) && fs.s177c.contains(&cur))
            || (fs.s1794.contains(&prev) && fs.s179a.contains(&cur));
        if pair {
            self.setb(0x68b0 + p, 5);
        }
        if cur < 5 && cur == prev {
            self.setb(0x68b0 + p, 6);
        }
        self.setb(0x6914 + p, bp[0x15] as u8);
        self.setb(0x6978 + p, bp[0x14] as u8);
        self.setb(0x69dc + p, bp[0x13] as u8);
        self.setb(0x6a40 + p, bp[0x12] as u8);
        let mut v = self.b(WORK_BASE + self.b(0x6dcd) as usize);
        if v == 0 {
            v = 1;
        }
        self.setb(0x6aa4 + p, v);
        let mut v = self.b(WORK_BASE + 0x32 + self.b(0x6dce) as usize);
        if v == 0 {
            v = 1;
        }
        self.setb(0x6b08 + p, v);
        self.setb(0x6b6c + p, bp[0x10] as u8);
        self.setb(0x6bd0 + p, bp[0x16] as u8);
        self.setb(0x6c34 + p, bp[0x17] as u8);
        self.setb(0x6c98 + p, bp[0x11] as u8);
        let v = self.b(0x6cfd);
        self.setb(0x6cfc + p, v);
    }

    fn ord180(&mut self) {
        self.ord163();
        self.ord382();
        let mut bp = [0i32; 0x18];
        bp[0xe] = 1;
        bp[0xf] = 1;
        self.setb(0x6dcd, 0);
        self.setb(0x6dce, 0);
        self.setb(0x6dd8, 1);
        self.w16d(0x6dc6, 0xffff);
        bp[0x11] = if self.b(0x6dcf) > 3 {
            4
        } else {
            self.b(0x6dcf) as i32
        };
        bp[0x17] = self.b(WORK_BASE + 0xfa + self.b(0x6dd8) as usize) as i32;
        if bp[0x17] > 2 {
            bp[0x17] = 3;
        }
        loop {
            if self.b(0x6dd8) > self.b(0x6dcf) {
                return;
            }
            if self.b(0x6dd8) == 1 {
                bp[0x12] = 2;
            } else if self.b(0x6dd8) == self.b(0x6dcf) {
                bp[0x12] = 1;
            } else {
                bp[0x12] = 3;
            }
            bp[4] = 1;
            bp[0x17] = self.b(WORK_BASE + 0xfa + self.b(0x6dd8) as usize) as i32;
            if bp[0x17] > 2 {
                bp[0x17] = 3;
            }
            loop {
                if (self.b(WORK_BASE + 0xfa + self.b(0x6dd8) as usize) as i32) < bp[4] {
                    break;
                }
                self.setb(0x6dce, self.b(0x6dce).wrapping_add(1));
                bp[3] = 1;
                let wl = self.b(WORK_BASE + 0xfa + self.b(0x6dd8) as usize) as i32;
                if wl == bp[4] {
                    bp[0x13] = 1;
                } else if bp[4] == 1 {
                    bp[0x13] = 2;
                } else {
                    bp[0x13] = 3;
                }
                bp[0x16] = self.b(WORK_BASE + 0xc8 + bp[0xf] as usize) as i32;
                if bp[0x16] > 3 {
                    bp[0x16] = 4;
                }
                loop {
                    if (self.b(WORK_BASE + 0xc8 + bp[0xf] as usize) as i32) < bp[3] {
                        break;
                    }
                    self.setb(0x6dcd, self.b(0x6dcd).wrapping_add(1));
                    self.setb(0x6dda, 1);
                    let sv = self.b(WORK_BASE + 0xc8 + bp[0xf] as usize) as i32;
                    if sv == bp[3] {
                        bp[0x14] = 1;
                    } else if bp[3] == 1 {
                        bp[0x14] = 2;
                    } else {
                        bp[0x14] = 3;
                    }
                    bp[0x10] = self.b(WORK_BASE + 0x64 + bp[0xe] as usize) as i32;
                    if bp[0x10] > 3 {
                        bp[0x10] = 4;
                    }
                    'phone: loop {
                        if (self.b(WORK_BASE + 0x64 + bp[0xe] as usize) as i32)
                            < self.b(0x6dda) as i32
                        {
                            break;
                        }
                        if self.b(WORK_BASE + 0x64 + bp[0xe] as usize) == self.b(0x6dda) {
                            bp[0x15] = 1;
                        } else if self.b(0x6dda) == 1 {
                            bp[0x15] = 2;
                        } else {
                            bp[0x15] = 3;
                        }
                        self.w16d(0x6dc6, self.u16d(0x6dc6).wrapping_add(1));
                        let pidx = self.u16d(0x6dc6) as isize;
                        bp[5] = self.phone(pidx) as i32;
                        if (0x2b..=0x33).contains(&bp[5]) {
                            self.w16d(0x6dc6, 0);
                            bp[8] = 1;
                            bp[0xa] = bp[0xb];
                            bp[0xb] = bp[0xc];
                            bp[0xc] = 1;
                            self.emit_feature(&mut bp);
                            bp[6] = bp[5];
                            self.setb(0x6dda, self.b(0x6dda).wrapping_add(1));
                            continue 'phone;
                        } else if bp[5] > 0x33 {
                            continue 'phone;
                        } else {
                            let mut cls = self.ord176(bp[5] as u8) as i32;
                            if cls != 0 {
                                if cls == 5 {
                                    cls -= 1;
                                } else if cls == 1 || cls == 2 {
                                    cls += 1;
                                }
                                bp[0xd] = cls;
                            } else if bp[5] < 6 {
                                bp[0xd] = 1;
                            } else if bp[5] == 0x2a {
                                continue 'phone;
                            } else {
                                bp[0xd] = 0;
                            }
                            if bp[7] == 1 {
                                bp[0xa] = 4;
                                bp[7] = 0;
                            } else {
                                bp[0xa] = bp[0xb];
                            }
                            if bp[8] == 1 {
                                bp[0xb] = 0;
                                bp[8] = 0;
                            } else {
                                bp[0xb] = bp[0xc];
                            }
                            bp[0xc] = bp[0xd];
                            if bp[0xb] == 0 {
                                bp[6] = bp[5];
                                continue 'phone;
                            }
                            self.emit_feature(&mut bp);
                            bp[6] = bp[5];
                            self.setb(0x6dda, self.b(0x6dda).wrapping_add(1));
                            continue 'phone;
                        }
                    }
                    bp[3] = (bp[3] + 1) & 0xff;
                    bp[0xe] = (bp[0xe] + 1) & 0xff;
                }
                bp[4] = (bp[4] + 1) & 0xff;
                bp[0xf] = (bp[0xf] + 1) & 0xff;
            }
            self.setb(0x6dd8, self.b(0x6dd8).wrapping_add(1));
        }
    }
}

impl<'a> ScorePipeline<'a> {
    #[inline]
    fn feature_phone(&self, i: isize) -> u8 {
        if i < 0 || i >= 0x200 {
            0x2a
        } else {
            self.b(PHONE_BASE + i as usize)
        }
    }
    #[inline]
    fn score_phone(&self, i: isize) -> u8 {
        let idx = PHONE_BASE as isize + i;
        if idx < 0 || idx >= self.d.len() as isize {
            0x2a
        } else {
            self.b(idx as usize)
        }
    }

    fn append_event(&mut self, val: u16) {
        self.events.push(val);
        self.durb.push(0);
        self.w5cea.push(0);
        self.count_664c += 1;
    }

    fn ord173(&mut self) {
        self.e_664e = 0;
        self.p_6652 = 0;
        self.count_664c = 0;
        self.events.clear();
        self.durb.clear();
        self.w5cea.clear();
        let mut bp8: u8 = 0x2a;
        let mut bp_c = 0usize;
        loop {
            let cur = self.score_phone(self.p_6652 as isize);
            if cur >= 0x2b {
                let idx = cur.wrapping_sub(0x2b);
                self.rows_sel = idx;
                self.setb(0x664f, idx);
                self.w6654 = (self.count_664c & 0xffff) as u16;
                self.w16d(0x6654, self.w6654);
                self.append_event(0x2be + idx as u16);
                let last = self.durb.len() - 1;
                self.durb[last] = 0xff;
                let last = self.w5cea.len() - 1;
                self.w5cea[last] = 0xffff;
                return;
            }
            let mut p = self.p_6652;
            while self.score_phone(p as isize + 1) == 0x34 {
                p += 1;
                self.e_664e = self.e_664e.wrapping_add(1);
            }
            p += 1;
            self.p_6652 = p;
            let nxt = self.score_phone(p as isize);
            if cur == 0x2a {
                self.append_event(0x2bd);
            } else if cur <= 5 {
                let mut f6: u16 = 0x5a;
                if bp8 > 5 {
                    if bp8 < 0x2a {
                        f6 = self.t.t1708[(bp8 - 6) as usize] as u16;
                    }
                    if cur == 5 {
                        f6 = f6.wrapping_sub(1);
                    }
                    self.append_event(0x100u16.wrapping_add(f6).wrapping_add(cur as u16));
                    if bp8 < 0x2a {
                        f6 = self.t.t16e4[(bp8 - 6) as usize] as u16;
                    } else {
                        f6 = 0;
                    }
                    if cur == 5 {
                        f6 = f6.wrapping_sub(1);
                    }
                    self.append_event(0x200u16.wrapping_add(f6).wrapping_add(cur as u16));
                } else {
                    f6 = 0;
                    if cur == 5 {
                        f6 = f6.wrapping_sub(1);
                    }
                    self.append_event(0x200u16.wrapping_add(f6).wrapping_add(cur as u16));
                }
                if (6..=0x29).contains(&nxt) {
                    f6 = self.t.t16e4[(nxt - 6) as usize] as u16;
                    if cur == 5 {
                        f6 = f6.wrapping_sub(1);
                    }
                    self.append_event(0x35fu16.wrapping_add(f6).wrapping_add(cur as u16));
                } else {
                    f6 = 0;
                    if cur == 5 {
                        f6 = 4;
                    }
                    self.append_event(0x35fu16.wrapping_add(f6).wrapping_add(cur as u16));
                }
                if nxt > 5 {
                    f6 = f6.wrapping_add(0x5f);
                    if nxt < 0x2a {
                        f6 = self.t.t1708[(nxt - 6) as usize] as u16 + 5;
                        if cur == 5 {
                            f6 = f6.wrapping_sub(1);
                        }
                    }
                    self.append_event(0x400u16.wrapping_add(f6).wrapping_add(cur as u16));
                }
                if self.w431c < self.w431e {
                    // prosody arrays are zero in the base state; kept for completeness
                    self.durb[bp_c] = 0;
                    self.w5cea[bp_c] = 0;
                    self.w431c += 1;
                } else {
                    self.durb[bp_c] = 0xff;
                    self.w5cea[bp_c] = 0xffff;
                }
                bp_c = self.count_664c;
            } else if (6..=0xd).contains(&cur) {
                bp_c = self.count_664c;
                let mut f6: u16 = 0x63;
                if cur < 0xa && bp8 < 6 {
                    f6 = self.t.t172c[bp8 as usize] as u16;
                }
                if cur == 0xa && self.score_phone(self.p_6652 as isize + 1) != 0x34 {
                    self.append_event(0x27a);
                } else {
                    self.append_event(0x100u16.wrapping_add(f6).wrapping_add(cur as u16));
                    self.append_event(0x275u16.wrapping_add(cur as u16));
                    f6 = 0x63;
                    if cur < 0xa && nxt < 6 {
                        f6 = self.t.t172c[nxt as usize] as u16;
                    }
                    self.append_event(0x300u16.wrapping_add(cur as u16).wrapping_add(f6));
                }
            } else if (0xe..=0x13).contains(&cur) {
                bp_c = self.count_664c;
                self.append_event(0x277u16.wrapping_add(cur as u16));
            } else if (0x14..=0x1f).contains(&cur) {
                bp_c = self.count_664c;
                self.append_event(0x28fu16.wrapping_add(cur as u16));
                let mut f6: u16 = 0x77;
                if !(0x17..0x1a).contains(&cur) && cur < 0x1d {
                    if nxt < 6 {
                        f6 = self.t.t1732[nxt as usize] as u16;
                    }
                }
                self.append_event(0x300u16.wrapping_add(f6).wrapping_add(cur as u16));
            } else if (0x20..=0x21).contains(&cur) {
                bp_c = self.count_664c;
                self.append_event(0x28fu16.wrapping_add(cur as u16));
                self.append_event(0x391u16.wrapping_add(cur as u16));
            } else {
                bp_c = self.count_664c;
                let mut f6: u16 = 0x91;
                if cur == 0x28 && nxt < 6 {
                    f6 = self.t.t1738[nxt as usize] as u16;
                }
                self.append_event(0x200u16.wrapping_add(f6).wrapping_add(cur as u16));
            }
            bp8 = cur;
        }
    }

    fn ord175_durations(&mut self) {
        self.ord180();
        let speed = self.b(0x4328);
        let n = self.events.len();
        let mut durs = vec![0u16; n];
        let mut j6dc6: usize = 1;
        let mut bp8: isize = 1;
        for i in 0..n {
            let ev = self.events[i];
            let low = (ev & 0xff) as u8;
            if low < 0xbd {
                let mut acc: u16 = 0;
                for c in 0..14 {
                    let base = self.t.feat_bases[c];
                    let v = self.b(base + j6dc6);
                    let s = v as i32 - 1;
                    let val = if s >= 0 && (s as usize) < self.t.feat_b[c].len() {
                        self.t.feat_b[c][s as usize] as u16
                    } else {
                        0
                    };
                    let w = self.t.feat_weights[c] as u16;
                    acc = acc.wrapping_add(((val as u32 * w as u32 + 50) / 100) as u16);
                }
                let lowi = low as usize;
                let base_c = (self.t.t1860_ext[lowi] as i32 - self.t.t17a2[lowi] as i32) & 0xffff;
                let x = ((base_c as i64 * acc as i64 + 50) / 100) as u32;
                let x = ((x.wrapping_mul((10u32.wrapping_sub(speed as u32)) & 0xffff) & 0xffff)
                    >> 3) as u32;
                let x = ((self.t.t17a2[lowi] as u32 + x).wrapping_mul(9)) & 0xffff;
                let mut dur = x as u16;
                if dur == 0 {
                    dur = 1;
                }
                durs[i] = dur;
                let next_high = if i + 1 < n {
                    self.events[i + 1] >> 8
                } else {
                    0
                };
                let cur_high = ev >> 8;
                if !(next_high > cur_high) {
                    j6dc6 = (j6dc6 + 1) & 0xffff;
                    bp8 += 1;
                    while self.feature_phone(bp8) >= 0x2a {
                        bp8 += 1;
                    }
                }
            } else {
                let val = if self.b(0x6651) == 2 || low == 0xbd {
                    self.t.t1860_ext[low as usize]
                } else {
                    self.t.t1860_ext[0xbd]
                };
                let v = ((val as u32)
                    .wrapping_mul(25)
                    .wrapping_mul((10u32.wrapping_sub(speed as u32)) & 0xffff)
                    & 0xffff)
                    / 5
                    * 4;
                durs[i] = (v & 0xffff) as u16;
            }
        }
        self.durs = durs;
        self.durb = vec![0; n];
    }

    #[inline]
    fn event_byte(&self, off: usize) -> u8 {
        let i = off / 2;
        if i < self.events.len() {
            if off % 2 == 0 {
                (self.events[i] & 0xff) as u8
            } else {
                (self.events[i] >> 8) as u8
            }
        } else {
            0
        }
    }
    #[inline]
    fn set_event_byte(&mut self, off: usize, val: u8) {
        let i = off / 2;
        if i < self.events.len() {
            if off % 2 == 0 {
                self.events[i] = (self.events[i] & 0xff00) | val as u16;
            } else {
                self.events[i] = (self.events[i] & 0x00ff) | ((val as u16) << 8);
            }
        }
    }

    fn ord182(&mut self, arg: u8, st: &mut PhaseAState) {
        let eb = st.e_6e58;
        let mut old = self.event_byte(eb + 1);
        self.set_event_byte(eb + 1, arg);
        let mut eb = eb + 2;
        loop {
            let nxt = self.event_byte(eb + 1);
            if nxt > old {
                old = nxt;
                self.set_event_byte(eb + 1, arg);
                eb += 2;
            } else {
                break;
            }
        }
        st.e_6e58 = eb;
    }
}

struct PhaseAState {
    e_6e56: isize,
    e_6e58: usize,
    e_6e5a: isize,
    e_6e5c: u8,
}

impl<'a> ScorePipeline<'a> {
    fn ord181_phase_a(&mut self) {
        let female = self.b(0x4322) as usize;
        let cls = self.t.classes.get(female).unwrap_or(&self.t.classes[0]);
        self.base_a = cls.table_a.clone();
        self.base_b = cls.table_b.clone();
        self.classbyte = cls.classbyte;
        self.w6df8 = vec![0x65; 15];
        self.w6e38 = vec![0x400; 15];
        let mut st = PhaseAState {
            e_6e56: 1,
            e_6e58: 0,
            e_6e5a: 1,
            e_6e5c: 1,
        };
        let mut lp3: u8 = 0;
        let mut lp4: u8;
        let mut g = 0u32;
        loop {
            g += 1;
            if g > 0x10000 {
                break;
            }
            let c = self.score_phone(st.e_6e5a);
            if (0x2b..0x34).contains(&c) {
                break;
            }
            st.e_6e5a += 1;
            if self.score_phone(st.e_6e5a) == 0x2a {
                st.e_6e5c = st.e_6e5c.wrapping_add(1);
            }
        }
        loop {
            if st.e_6e5c == 0 {
                break;
            }
            if st.e_6e5c >= 3 {
                if lp3 == 0 {
                    lp3 = 1;
                    lp4 = if self.b(0x6650) == 0 { 0 } else { 4 };
                } else {
                    if st.e_6e5c == 1 && self.b(0x6651) == 2 {
                        lp4 = 8;
                    } else {
                        lp4 = if lp3 == 0 && self.b(0x6650) == 0 {
                            0
                        } else {
                            4
                        };
                    }
                    lp3 = 1;
                }
            } else {
                if st.e_6e5c == 1 && self.b(0x6651) == 2 {
                    lp4 = 8;
                } else {
                    lp4 = if lp3 == 0 && self.b(0x6650) == 0 {
                        0
                    } else {
                        4
                    };
                }
                lp3 = 1;
            }
            st.e_6e5a = st.e_6e56;
            while self.score_phone(st.e_6e5a) < 0x2a {
                st.e_6e5a += 1;
            }
            if self.score_phone(st.e_6e5a) >= 0x34 {
                st.e_6e5a = 1;
            } else {
                st.e_6e5a = 0;
            }
            while self.score_phone(st.e_6e56) < 0x2a {
                if st.e_6e5a == 1 || self.score_phone(st.e_6e56 - 1) > 5 {
                    self.ord182(lp4, &mut st);
                    st.e_6e56 += 1;
                } else {
                    break;
                }
            }
            loop {
                let eb = st.e_6e58;
                let old = self.event_byte(eb + 1);
                let nv = if old == 4 {
                    lp4.wrapping_add(3)
                } else {
                    lp4.wrapping_add(old)
                };
                self.set_event_byte(eb + 1, nv);
                st.e_6e58 = eb + 2;
                let nxt = self.event_byte(st.e_6e58 + 1);
                if nxt > old {
                    continue;
                }
                break;
            }
            if st.e_6e5a == 1 {
                st.e_6e56 += 1;
            }
            while self.score_phone(st.e_6e56) < 0x2a {
                self.ord182(lp4.wrapping_add(3), &mut st);
                st.e_6e56 += 1;
            }
            if self.score_phone(st.e_6e56) == 0x34 {
                st.e_6e56 -= 1;
            }
            st.e_6e56 += 1;
            st.e_6e5c = st.e_6e5c.wrapping_sub(1);
            if self.score_phone(st.e_6e56 - 1) > 0x2a || st.e_6e5c == 0 {
                break;
            }
        }
        if self.score_phone(st.e_6e56 - 1) <= 0x2a {
            while self.score_phone(st.e_6e56) <= 0x2a {
                self.ord182(0, &mut st);
                st.e_6e56 += 1;
            }
        }
    }

    fn ord181_phase_b(&mut self) {
        let n = self.events.len();
        let thr = self.classbyte.wrapping_add(7) & 0xffff;
        let row_sel = self.b(0x664f) as usize;
        let row = self.t.rows_sel_table.get(row_sel).copied().unwrap_or(0) as usize;
        let ta_row = |h: u8| -> (u8, u8) {
            let off = 2 * (row * 12 + h as usize);
            (
                self.base_a.get(off).copied().unwrap_or(0),
                self.base_a.get(off + 1).copied().unwrap_or(0),
            )
        };
        let tb = |off: u8| -> u16 { self.base_b.get(off as usize).copied().unwrap_or(0) };
        let mut w16 = vec![0u16; 15];
        let mut acc: u64 = 0;
        for i in 0..n {
            let h = ((self.events[i] >> 8) & 0xff) as usize;
            let low = (self.events[i] & 0xff) as u8;
            if tb(low) < thr {
                acc += (self.durs[i] / 10) as u64;
            }
            if i + 1 < n && ((self.events[i + 1] >> 8) & 0xff) as usize == h {
                continue;
            }
            if h < 15 {
                if acc > 0xffff {
                    w16[h] = 0xffff;
                } else {
                    let v = acc as u16;
                    if v > w16[h] {
                        w16[h] = v;
                    }
                }
            }
            acc = 0;
        }
        self.w6e16 = w16.clone();
        let mut w38 = vec![0x400u16; 15];
        let mut wdf = vec![0x65u16; 15];
        let mut i = 0usize;
        while i < n {
            let low = (self.events[i] & 0xff) as u8;
            if tb(low) >= thr {
                i += 1;
                continue;
            }
            let h = ((self.events[i] >> 8) & 0xff) as u8;
            let hu = h as usize;
            let (ba, bb) = ta_row(h);
            if hu < 15 {
                w38[hu] = 1;
                let (val, b8): (u16, u8) = if bb == ba {
                    (0x190, 0)
                } else if bb > ba {
                    let q = ((w16[hu] as u32) * 10 / (bb - ba) as u32) as u16;
                    (q, 1)
                } else {
                    let q = ((w16[hu] as u32) * 10 / (ba - bb) as u32) as u16;
                    (q, 0xff)
                };
                w38[hu] = val;
                wdf[hu] = (ba as u16).wrapping_add((b8 as u16) << 8);
            }
            loop {
                if i + 1 < n && ((self.events[i + 1] >> 8) & 0xff) as u8 == h {
                    i += 1;
                } else {
                    break;
                }
            }
            i += 1;
        }
        self.w6e38 = w38;
        self.w6df8 = wdf;
    }
}

impl<'a> ScorePipeline<'a> {
    fn ord172(&self, arg: u8, i: isize) -> bool {
        let mut buf = Vec::new();
        for k in 0..10 {
            let c = self.score_phone(i + k);
            if (0x2a..=0x33).contains(&c) {
                break;
            }
            buf.push(c);
        }
        let key = arg.to_string();
        self.t
            .patterns
            .get(&key)
            .map(|tabs| tabs.iter().any(|p| p.as_slice() == buf.as_slice()))
            .unwrap_or(false)
    }

    fn memmove_phone(&mut self, dst: isize, src: isize, n: isize) {
        if n <= 0 {
            return;
        }
        let sb = PHONE_BASE as isize + src;
        let db = PHONE_BASE as isize + dst;
        let mut tmp = Vec::with_capacity(n as usize);
        for k in 0..n {
            let a = sb + k;
            if a >= 0 && (a as usize) < self.d.len() {
                tmp.push(self.d[a as usize]);
            } else {
                tmp.push(0);
            }
        }
        for (k, &v) in tmp.iter().enumerate() {
            let a = db + k as isize;
            if a >= 0 && (a as usize) < self.d.len() {
                self.d[a as usize] = v;
            }
        }
    }

    fn capture_score(&mut self, _pos: isize) -> BuiltinScore {
        self.events.clear();
        self.durs.clear();
        self.durb.clear();
        self.w5cea.clear();
        self.count_664c = 0;
        self.e_664e = 0;
        self.p_6652 = 0;
        self.rows_sel = 0;
        self.w6654 = 0;
        self.w431c = 0;
        self.w431e = 0;
        self.ord173();
        self.ord175_durations();
        self.ord181_phase_a();
        self.ord181_phase_b();
        BuiltinScore {
            events: self.events.clone(),
            durs: self.durs.clone(),
            durb: self.durb.clone(),
            w6df8: self.w6df8.clone(),
            w6e38: self.w6e38.clone(),
            rows_sel: self.rows_sel,
        }
    }

    fn ord170_run(&mut self) -> Vec<BuiltinScore> {
        self.setb(0x6650, 0);
        self.setb(0x6651, 1);
        let mut bp5: u8 = 1;
        let mut bp6: u8 = 0;
        let mut i: isize = 0;
        let mut calls = Vec::new();
        let mut guard = 0u32;
        loop {
            guard += 1;
            if guard > 20000 {
                break;
            }
            let c = self.score_phone(i);
            if (0x2b..=0x33).contains(&c) {
                self.setb(0x6651, 2);
                calls.push(self.capture_score(i));
                self.memmove_phone(0, i + 1, 0x190 - i);
                if self.score_phone(0) == 0x2a && self.score_phone(1) == 0x2a {
                    return calls;
                }
                self.setb(0x6650, 0);
                self.setb(0x6651, 1);
                bp5 = 1;
                bp6 = 0;
                i = 0;
                continue;
            }
            if self.score_phone(i - 1) != 0x2a {
                i += 1;
                continue;
            }
            if self.score_phone(i) == 0x2a && self.score_phone(i + 1) == 0x2a {
                let a = PHONE_BASE as isize + i + 1;
                if a >= 0 && (a as usize) < self.d.len() {
                    self.d[a as usize] = 0x2b;
                }
            }
            if bp6 == 1 {
                self.memmove_phone(i - 1, i, 0x190 - i);
                bp6 = 0;
                bp5 = bp5.wrapping_add(1);
                i += 1;
                continue;
            }
            if bp5 > 1 {
                if self.ord172(1, i) {
                    let a = PHONE_BASE as isize + i - 1;
                    if a >= 0 && (a as usize) < self.d.len() {
                        self.d[a as usize] = self.d[a as usize].wrapping_add(1);
                    }
                    self.setb(0x6651, 2);
                    calls.push(self.capture_score(i));
                    self.setb(0x6650, 0);
                    self.setb(0x6651, 1);
                    self.memmove_phone(0, i, 0x190 - i);
                    i = 0;
                    bp5 = 0;
                    bp6 = 1;
                } else {
                    if self.ord172(3, i) {
                        self.memmove_phone(i - 1, i, 0x190 - i);
                    }
                }
            } else {
                if self.ord172(1, i) {
                    bp6 = 1;
                }
            }
            // at3038
            if self.ord172(2, i) {
                bp6 = 1;
            }
            let chunk_lim = ((5i32 - (i as i32 / 0x1e)) & 0xffff) as u32;
            if (bp5 as u32) > chunk_lim || (i + 1) > 0x3c {
                let isave = i;
                let mut j = i + 1;
                let mut g = 0u32;
                while !(self.score_phone(j - 1) >= 0x2a && self.score_phone(j - 1) <= 0x33) {
                    j += 1;
                    g += 1;
                    if g > 0x500 {
                        break;
                    }
                }
                if self.score_phone(j - 1) == 0x2a {
                    if self.ord172(1, j) {
                        i = isave;
                    } else {
                        let a = PHONE_BASE as isize + isave - 1;
                        if a >= 0 && (a as usize) < self.d.len() {
                            self.d[a as usize] = self.t.sep_replace;
                        }
                        calls.push(self.capture_score(isave));
                        let v = self.b(0x6651);
                        self.setb(0x6650, v);
                        self.memmove_phone(0, isave, 0x190 - isave);
                        i = -1;
                        bp5 = 0;
                        bp6 = 0;
                    }
                } else {
                    i = isave;
                }
            }
            bp5 = bp5.wrapping_add(1);
            i += 1;
        }
        calls
    }
}

/// Run the complete built-in score pipeline for a phone buffer. `female`
/// selects the male/female class tables (voice class table), `speed` is 0..9.
pub fn score_clauses(t: &ScoreTables, phone: &[u8], female: u8, speed: u8) -> Vec<BuiltinScore> {
    let mut p = ScorePipeline::new(t);
    for k in 0..0x192 {
        p.setb(0x3cd4 + k, 0x2a);
    }
    for (k, &b) in phone.iter().enumerate() {
        if k < 0x190 {
            p.setb(PHONE_BASE + k, b);
        }
    }
    p.w16d(0x4340, phone.len() as u16);
    p.setb(0x4322, female);
    p.setb(0x4328, speed);
    p.setb(0x4334, t.sep_replace);
    p.ord170_run()
}

/// Convenience: convert one cp866 word (with optional `+` stress marks) to
/// phones using the extracted G2P tables.
pub fn g2p_word(g: &G2pTables, word: &[u8]) -> Vec<u8> {
    let mut c = G2p::new(g);
    c.run(word)
}

#[inline]
fn is_ru_vowel(c: char) -> bool {
    matches!(c, 'а' | 'е' | 'ё' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я')
}

fn char_cp866(c: char) -> Option<u8> {
    if ('а'..='п').contains(&c) {
        Some(0xa0 + (c as u32 - 'а' as u32) as u8)
    } else if ('р'..='я').contains(&c) {
        Some(0xe0 + (c as u32 - 'р' as u32) as u8)
    } else if c == 'ё' {
        Some(0xf1)
    } else if c.is_ascii() && c != '+' {
        Some(c.to_ascii_lowercase() as u8)
    } else {
        None
    }
}

/// Dictionary-based stress transfer for inflected words absent from .DIC.
/// Tries to rebuild a base present in the extracted stress lexicon by joining
/// a prefix of the target with common Russian endings; preserves the base's
/// stem stress, or stresses the target's first ending vowel if the base stress
/// falls on the removed ending (e.g. господин -> господа).
pub(crate) fn morph_stress(
    chars: &[char],
    stress: &HashMap<String, usize>,
    overlay: Option<&HashMap<String, usize>>,
) -> Option<usize> {
    const ENDINGS: &[&str] = &[
        "",
        "а",
        "я",
        "о",
        "е",
        "ё",
        "ы",
        "и",
        "у",
        "ю",
        "ь",
        "й",
        "ый",
        "ий",
        "ой",
        "ей",
        "ая",
        "яя",
        "ое",
        "ее",
        "ые",
        "ие",
        "ую",
        "юю",
        "ого",
        "его",
        "ому",
        "ему",
        "ым",
        "им",
        "ых",
        "их",
        "ыми",
        "ими",
        "ом",
        "ем",
        "ам",
        "ям",
        "ах",
        "ях",
        "ов",
        "ев",
        "ью",
        "ию",
        "ия",
        "ть",
        "ти",
        "ит",
        "ет",
        "ут",
        "ют",
        "ат",
        "ят",
        "ил",
        "ел",
        "ал",
        "ял",
        "ить",
        "еть",
        "ать",
        "ять",
        "ыть",
        "уть",
        "оть",
        "овать",
        "евать",
        "ировать",
        "ться",
        "тся",
        "л",
        "ла",
        "ло",
        "ли",
        "н",
        "на",
        "но",
        "ны",
        "ин",
        "ина",
        "ину",
    ];
    let n = chars.len();
    let max_strip = n.saturating_sub(2).min(6);
    let target_vowels = chars.iter().filter(|&&c| is_ru_vowel(c)).count();
    if target_vowels == 0 {
        return None;
    }
    for strip in 0..=max_strip {
        let stem = &chars[..n - strip];
        let stem_str: String = stem.iter().collect();
        let stem_vowels = stem.iter().filter(|&&c| is_ru_vowel(c)).count();
        if stem_vowels == 0 {
            continue;
        }
        for e in ENDINGS {
            let mut cand = String::with_capacity(stem_str.len() + e.len());
            cand.push_str(&stem_str);
            cand.push_str(e);
            let s = overlay
                .and_then(|m| m.get(&cand).copied())
                .or_else(|| stress.get(&cand).copied())
                .or_else(|| {
                    if cand.contains('ё') {
                        overlay
                            .and_then(|m| m.get(&cand.replace('ё', "е")).copied())
                            .or_else(|| stress.get(&cand.replace('ё', "е")).copied())
                    } else {
                        None
                    }
                });
            if let Some(st) = s {
                if st < stem_vowels {
                    if st < target_vowels {
                        return Some(st);
                    }
                } else if target_vowels > stem_vowels {
                    return Some(stem_vowels);
                }
            }
        }
    }
    None
}

/// Common English word transliterations (Cyrillic with stress markers).
/// Shared by the ALLOPHON preprocessing path and the waveform-bank frontend.
pub(crate) fn latin_word_stressed(w: &str) -> Option<&'static str> {
    if w == concat!("win", "dows") {
        return Some("уи+ндоуз");
    }
    Some(match w {
        "hello" => "хэ+лоу",
        "world" => "во+рлд",
        "test" => "тэ+ст",
        "speech" => "спи+ч",
        "linux" => "ли+накс",
        "system" => "си+стэм",
        "voice" => "во+йс",
        "music" => "мю+узик",
        "fun" => "фа+н",
        "sun" => "са+н",
        "cat" => "кэ+т",
        "city" => "си+ти",
        "box" => "бо+кс",
        "dog" => "до+г",
        "gem" => "джэ+м",
        "yes" => "йэс",
        "computer" => "кэмпю+утор",
        "internet" => "и+нторнэт",
        "mouse" => "ма+ус",
        "speaker" => "спи+кор",
        "speak" => "спи+к",
        "program" => "про+угрэм",
        "house" => "ха+ус",
        "about" => "аба+ут",
        "word" => "во+рд",
        "the" => "за",
        "quick" => "куи+к",
        "brown" => "бра+ун",
        "fox" => "фо+кс",
        "jumps" => "джа+мпс",
        "over" => "о+увор",
        "lazy" => "лэ+йзи",
        "phone" => "фо+ун",
        "photo" => "фо+утоу",
        "graph" => "грэ+ф",
        "light" => "ла+йт",
        "night" => "на+йт",
        "right" => "ра+йт",
        "time" => "та+йм",
        "name" => "нэ+йм",
        "game" => "гэ+йм",
        "make" => "мэ+йк",
        "take" => "тэ+йк",
        "like" => "лайк",
        "love" => "ла+в",
        "one" => "уа+н",
        "two" => "ту+",
        "three" => "сри+",
        "four" => "фо+р",
        "five" => "фа+йв",
        "six" => "си+кс",
        "seven" => "сэ+вин",
        "eight" => "э+йт",
        "nine" => "на+йн",
        "zero" => "зироу",
        _ => return None,
    })
}

/// Clean-room English/Latin letter-to-Cyrillic phonetic transliteration.
/// Derived from reference probes: Hello -> хэлоу, world -> ворлд, Test -> тэст.
pub(crate) fn latin_to_cyrillic(word: &str) -> Option<String> {
    let chars: Vec<char> = word.chars().collect();
    if chars.is_empty() || !chars.iter().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    if let Some(stressed) = latin_word_stressed(&word.to_lowercase()) {
        return Some(stressed.chars().filter(|&c| c != '+').collect());
    }
    let lower: Vec<char> = chars.iter().map(|c| c.to_ascii_lowercase()).collect();
    let n = lower.len();
    let mut out = String::new();
    let mut i = 0usize;
    while i < n {
        let c = lower[i];
        if i + 1 < n {
            let (a, b) = (c, lower[i + 1]);
            let dig: Option<&str> = match (a, b) {
                ('s', 'h') => Some("ш"),
                ('c', 'h') => Some("ч"),
                ('p', 'h') => Some("ф"),
                ('t', 'h') => Some("т"),
                ('w', 'h') => Some("в"),
                ('c', 'k') => Some("к"),
                ('q', 'u') => Some("кв"),
                ('n', 'g') => Some("нг"),
                ('k', 'n') => Some("н"),
                ('w', 'r') => Some("р"),
                ('g', 'h') => Some(""),
                _ => None,
            };
            if let Some(d) = dig {
                out.push_str(d);
                i += 2;
                continue;
            }
            if a == b {
                let dbl = match a {
                    'e' => "и",
                    'o' => "у",
                    'a' => "а",
                    'i' => "и",
                    'u' => "у",
                    _ => "",
                };
                if !dbl.is_empty() {
                    out.push_str(dbl);
                    i += 2;
                    continue;
                }
                if a.is_ascii_alphabetic() {
                    // doubled consonant is pronounced once; fall through to
                    // normal mapping for the first copy, skip the second below
                }
            }
        }
        let cyr = match c {
            'a' => {
                if i + 1 == n {
                    "а"
                } else {
                    "э"
                }
            }
            'b' => "б",
            'c' => {
                if i + 1 < n && matches!(lower[i + 1], 'e' | 'i' | 'y') {
                    "с"
                } else {
                    "к"
                }
            }
            'd' => "д",
            'e' => "э",
            'f' => "ф",
            'g' => {
                if i + 1 < n && matches!(lower[i + 1], 'e' | 'i' | 'y') {
                    "дж"
                } else {
                    "г"
                }
            }
            'h' => "х",
            'i' => "и",
            'j' => "дж",
            'k' => "к",
            'l' => "л",
            'm' => "м",
            'n' => "н",
            'o' => {
                if i + 1 == n {
                    "оу"
                } else {
                    "о"
                }
            }
            'p' => "п",
            'q' => "к",
            'r' => "р",
            's' => "с",
            't' => "т",
            'u' => "у",
            'v' => "в",
            'w' => "в",
            'x' => "кс",
            'y' => {
                if i == 0 {
                    "й"
                } else {
                    "и"
                }
            }
            'z' => "з",
            _ => "",
        };
        out.push_str(cyr);
        if i + 1 < n && lower[i + 1] == c && !matches!(c, 'a' | 'e' | 'i' | 'o' | 'u') {
            i += 2;
        } else {
            i += 1;
        }
    }
    Some(out)
}

pub(crate) fn own_stress_vowel(
    lower: &str,
    chars: &[char],
    vowels: &[usize],
    own_exact: &HashMap<String, usize>,
    own_prefix: &[(String, usize)],
) -> Option<usize> {
    let mut pos: Option<usize> = own_exact.get(lower).copied();
    if pos.is_none() {
        for (k, p) in own_prefix {
            if lower.starts_with(k.as_str()) {
                pos = Some(*p);
                break;
            }
        }
    }
    let p = pos?;
    if p >= chars.len() || !is_ru_vowel(chars[p]) {
        return None;
    }
    let vi = vowels.iter().position(|&x| x == p)?;
    Some(vi)
}

fn builtin_word_phones(
    word: &str,
    explicit: Option<usize>,
    stress: &HashMap<String, usize>,
    overlay: Option<&HashMap<String, usize>>,
    own_exact: &HashMap<String, usize>,
    own_prefix: &[(String, usize)],
    rule_stress: &dyn Fn(&str) -> Option<usize>,
    g: &G2pTables,
) -> Vec<u8> {
    let raw_lower: String = word.chars().flat_map(|c| c.to_lowercase()).collect();
    let latin = latin_to_cyrillic(&raw_lower);
    let lower: String = latin.clone().unwrap_or(raw_lower);
    let chars: Vec<char> = lower.chars().collect();
    let vowels: Vec<usize> = chars
        .iter()
        .enumerate()
        .filter(|(_, &c)| is_ru_vowel(c))
        .map(|(i, _)| i)
        .collect();
    let mut st_idx: Option<usize> = None;
    let explicit = if latin.is_some() && explicit.is_none() && !vowels.is_empty() {
        Some(0)
    } else {
        explicit
    };
    if !vowels.is_empty() {
        if let Some(e) = explicit {
            if e < vowels.len() {
                st_idx = Some(e);
            }
        }
        if st_idx.is_none() {
            st_idx = own_stress_vowel(&lower, &chars, &vowels, own_exact, own_prefix);
        }
        if st_idx.is_none() {
            if let Some(s) = overlay
                .and_then(|m| m.get(&lower).copied())
                .or_else(|| stress.get(&lower).copied())
            {
                if s < vowels.len() {
                    st_idx = Some(s);
                }
            }
        }
        if st_idx.is_none() {
            let no_yo = lower.replace('ё', "е");
            if let Some(s) = overlay
                .and_then(|m| m.get(&no_yo).copied())
                .or_else(|| stress.get(&no_yo).copied())
            {
                if s < vowels.len() {
                    st_idx = Some(s);
                }
            }
        }
        if st_idx.is_none() {
            st_idx = rule_stress(&lower).filter(|&s| s < vowels.len());
        }
        if st_idx.is_none() {
            if let Some(ord) = chars
                .iter()
                .enumerate()
                .filter(|(_, &c)| c == 'ё')
                .map(|(i, _)| vowels.iter().position(|&vi| vi == i).unwrap_or(0))
                .next()
            {
                st_idx = Some(ord);
            }
        }
        if st_idx.is_none() {
            st_idx = morph_stress(&chars, stress, overlay);
        }
        if st_idx.is_none() && vowels.len() >= 2 {
            st_idx = Some(vowels.len() - 1);
        }
    }
    let mut bytes = Vec::new();
    let insert_after = st_idx.and_then(|s| vowels.get(s).copied());
    for (i, &ch) in chars.iter().enumerate() {
        if let Some(b) = char_cp866(ch) {
            bytes.push(b);
        }
        if insert_after == Some(i) {
            bytes.push(0x2b);
        }
    }
    g2p_word(g, &bytes)
}

fn flush_builtin_word(
    word: &mut String,
    explicit: &mut Option<usize>,
    cur: &mut Vec<u8>,
    pending_space: &mut bool,
    stress: &HashMap<String, usize>,
    overlay: Option<&HashMap<String, usize>>,
    own_exact: &HashMap<String, usize>,
    own_prefix: &[(String, usize)],
    rule_stress: &dyn Fn(&str) -> Option<usize>,
    g: &G2pTables,
) {
    if word.is_empty() {
        return;
    }
    if *pending_space && !cur.is_empty() {
        cur.push(0x2a);
    }
    *pending_space = false;
    let ph = builtin_word_phones(
        word,
        *explicit,
        stress,
        overlay,
        own_exact,
        own_prefix,
        rule_stress,
        g,
    );
    cur.extend_from_slice(&ph);
    word.clear();
    *explicit = None;
}

/// Build per-clause phone buffers from text using the extracted G2P tables and
/// the local stress dictionary. Punctuation terminates a clause, as in built-in engine.
pub fn text_to_phone_clauses(
    text: &str,
    stress: &HashMap<String, usize>,
    overlay: Option<&HashMap<String, usize>>,
    own_exact: &HashMap<String, usize>,
    own_prefix: &[(String, usize)],
    rule_stress: &dyn Fn(&str) -> Option<usize>,
    g: &G2pTables,
) -> Vec<Vec<u8>> {
    let mut clauses = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut word = String::new();
    let mut explicit: Option<usize> = None;
    let mut pending_space = false;
    let mut word_vowels = 0usize;
    let tchars: Vec<char> = text.chars().collect();
    let mut ci = 0usize;
    while ci < tchars.len() {
        let c = tchars[ci];
        let lc = c.to_lowercase().next().unwrap_or(c);
        if ('а'..='я').contains(&lc) || lc == 'ё' || c.is_ascii_alphanumeric() {
            if word.is_empty() {
                explicit = None;
                word_vowels = 0;
            }
            word.push(lc);
            if is_ru_vowel(lc) {
                word_vowels += 1;
            }
            ci += 1;
            continue;
        }
        // Hyphen inside a word stays part of the G2P token (e.g. "1-й"),
        // matching built-in engine: raw G2P then emits its single short marker phone.
        if c == '-' && !word.is_empty() && ci + 1 < tchars.len() {
            let nc = tchars[ci + 1];
            let nlc = nc.to_lowercase().next().unwrap_or(nc);
            if ('а'..='я').contains(&nlc) || nlc == 'ё' || nc.is_ascii_alphanumeric() {
                word.push('-');
                ci += 1;
                continue;
            }
        }
        if c == '+' || c == '\u{0301}' {
            if !word.is_empty() && word_vowels > 0 {
                explicit = Some(word_vowels - 1);
            }
            ci += 1;
            continue;
        }
        if c.is_whitespace() {
            flush_builtin_word(
                &mut word,
                &mut explicit,
                &mut cur,
                &mut pending_space,
                stress,
                overlay,
                own_exact,
                own_prefix,
                rule_stress,
                g,
            );
            if !cur.is_empty() {
                pending_space = true;
            }
            ci += 1;
            continue;
        }
        let code: Option<u8> = match c {
            ',' | '-' | '(' | ')' | '"' | '\'' | '«' | '»' => Some(0x2b),
            '?' => Some(0x2c),
            '.' | '…' => Some(0x2d),
            '!' => Some(0x2e),
            ';' => Some(0x2f),
            ':' => Some(0x30),
            '\u{2014}' => None,
            _ => Some(0x2b),
        };
        if let Some(code) = code {
            flush_builtin_word(
                &mut word,
                &mut explicit,
                &mut cur,
                &mut pending_space,
                stress,
                overlay,
                own_exact,
                own_prefix,
                rule_stress,
                g,
            );
            cur.push(code);
            clauses.push(std::mem::take(&mut cur));
            pending_space = false;
        } else {
            flush_builtin_word(
                &mut word,
                &mut explicit,
                &mut cur,
                &mut pending_space,
                stress,
                overlay,
                own_exact,
                own_prefix,
                rule_stress,
                g,
            );
            if !cur.is_empty() {
                pending_space = true;
            }
        }
        ci += 1;
    }
    flush_builtin_word(
        &mut word,
        &mut explicit,
        &mut cur,
        &mut pending_space,
        stress,
        overlay,
        own_exact,
        own_prefix,
        rule_stress,
        g,
    );
    if !cur.is_empty() {
        // built-in engine terminates an unpunctuated buffer with 0x2b (the neutral
        // separator phone), not a period; verified against reference "Привет"
        // and "123" captures.
        if !(0x2b..=0x33).contains(cur.last().unwrap()) {
            cur.push(0x2b);
        }
        clauses.push(cur);
    }
    clauses
}
