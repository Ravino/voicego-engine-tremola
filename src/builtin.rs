//! Clean-room implementation of the built-in engine built-in waveform-bank/formant
//! synthesizer (presets other than Диктор/Кабан, and the fallback path).
//! The oscillator/mixer, resonator, morph tables and parameter formulas are
//! reimplemented from black-box analysis; only format facts and user-local
//! voice-bank data extracted from the local Tremola 5.0 installation are used.

use crate::builtin_front::{G2pTables, ScoreTables};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct BuiltinFile {
    pub banks_file: String,
    pub male: BankTables,
    pub female: BankTables,
    pub coeff: Vec<u16>,
    pub rows: Vec<u8>,
    #[serde(default)]
    pub init_globals: InitGlobals,
    #[serde(default)]
    pub score: Option<ScoreTables>,
    #[serde(default)]
    pub g2p: Option<G2pTables>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct InitGlobals {
    #[serde(default = "d_phase2")]
    pub phase2_init: u16,
    #[serde(default = "d_limit")]
    pub limit_init: u16,
    #[serde(default = "d_high")]
    pub initial_high: u8,
    #[serde(default = "d_tuning")]
    pub tuning: u16,
}
fn d_phase2() -> u16 {
    0x2b11
}
fn d_limit() -> u16 {
    0x65
}
fn d_high() -> u8 {
    0x14
}
fn d_tuning() -> u16 {
    1000
}

#[derive(Debug, Clone, Deserialize)]
pub struct BankTables {
    pub bank_offset: usize,
    pub bank_len: usize,
    pub t6de6: u8,
    pub t6df4: Vec<u8>,
    pub t6de8: Vec<u16>,
    pub t6dec: Vec<u16>,
}

/// Fully prepared event score for one clause (the output of the frontend).
#[derive(Debug, Clone)]
pub struct BuiltinScore {
    pub events: Vec<u16>,
    pub durs: Vec<u16>,
    pub durb: Vec<u8>,
    pub w6df8: Vec<u16>,
    pub w6e38: Vec<u16>,
    pub rows_sel: u8, // not used by synthesis itself
}

#[derive(Debug, Clone, Copy)]
pub struct BuiltinParams {
    pub female: u8,
    pub boy: u8,
    pub giant: u8,
    pub timbre: u8,
    pub tuning: u16,
    pub det_a: u16,
    pub det_b: u16,
    pub reverb: u16,
    pub filt_mode: u16,
    pub smooth: u8,
}

impl Default for BuiltinParams {
    fn default() -> Self {
        Self {
            female: 0,
            boy: 0,
            giant: 0,
            timbre: 0,
            tuning: 1000,
            det_a: 300,
            det_b: 299,
            reverb: 0,
            filt_mode: 0,
            smooth: 0,
        }
    }
}

#[inline(always)]
fn s16(v: u16) -> i32 {
    (v as i16) as i32
}
#[inline(always)]
fn s8(v: u8) -> i32 {
    (v as i8) as i32
}
#[inline(always)]
fn idiv(a: i64, b: i64) -> i64 {
    if b == 0 {
        0
    } else {
        a / b
    }
} // trunc toward zero

struct St<'a> {
    bt: &'a BuiltinFile,
    bank: &'a [u8],
    female: i32,
    boy: i32,
    giant: i32,
    timbre: i32,
    det_a: u16,
    det_b: u16,
    filt_mode: u16,
    smooth: u8,
    t_e6: u8,
    t6de8: &'a [u16],
    t6dec: &'a [u16],
    coeff: &'a [u16],
    // persistent synthesis state
    w6f36: u16,
    w7756: u16,
    w7758: u16,
    w775a: u16,
    w775c: u16,
    w7740: u16,
    w7742: u16,
    w7744: u16,
    w7746: u16,
    w7748: u16,
    w774a: u16,
    w774c: u16,
    w7750: u16,
    w7754: u16,
    w773e: u16,
    w775e: u16,
    w7760: u16,
    w7762: u16,
    w6f4e: u16,
    w1b34: u16,
    bp3: u8,
    bp8: u16,
    out: Vec<u8>,
}

impl<'a> St<'a> {
    fn new(bt: &'a BuiltinFile, banks: &'a [u8], p: &BuiltinParams) -> Self {
        let (bk, bank_off) = if p.female != 0 {
            (&bt.female, bt.female.bank_offset)
        } else {
            (&bt.male, bt.male.bank_offset)
        };
        let _ = bk;
        let ig = &bt.init_globals;
        Self {
            bt,
            bank: &banks[bank_off
                ..bank_off
                    + if p.female != 0 {
                        bt.female.bank_len
                    } else {
                        bt.male.bank_len
                    }],
            female: p.female as i32,
            boy: p.boy as i32,
            giant: p.giant as i32,
            timbre: p.timbre as i32,
            det_a: p.det_a,
            det_b: p.det_b,
            filt_mode: p.filt_mode,
            smooth: p.smooth,
            t_e6: if p.female != 0 {
                bt.female.t6de6
            } else {
                bt.male.t6de6
            },
            t6de8: if p.female != 0 {
                &bt.female.t6de8
            } else {
                &bt.male.t6de8
            },
            t6dec: if p.female != 0 {
                &bt.female.t6dec
            } else {
                &bt.male.t6dec
            },
            coeff: &bt.coeff,
            w6f36: 0,
            w7756: 0,
            w7758: 0,
            w775a: 0,
            w775c: 0,
            w7740: 0,
            w7742: 0,
            w7744: 0,
            w7746: 0,
            w7748: ig.phase2_init,
            w774a: 0,
            w774c: 0,
            w7750: 0,
            w7754: 0,
            w773e: ig.limit_init as u16,
            w775e: 0,
            w7760: 0,
            w7762: 0,
            w6f4e: 0xff,
            w1b34: 0,
            bp3: ig.initial_high,
            bp8: 0,
            out: Vec::new(),
        }
    }

    #[inline(always)]
    fn dec_table(&self, i: usize) -> u16 {
        *self.t6dec.get(i).unwrap_or(&0)
    }
    #[inline(always)]
    fn len_table(&self, i: usize) -> u16 {
        *self.t6de8.get(i).unwrap_or(&0)
    }
    #[inline(always)]
    fn wave(&self, off: usize) -> i32 {
        if let Some(&b) = self.bank.get(off) {
            s8(b) + 3
        } else {
            0
        }
    }

    #[inline(always)]
    fn ord192(&mut self) {
        let al = self.timbre & 0xff;
        let mut ax = self.boy * 9 + al - 4;
        ax = ((ax << 1) & 0xffff) as i32;
        let cx = ax & 0xffff;
        let gx = (self.giant * 0x14) & 0xffff;
        let a = (0xa9i32.wrapping_sub(gx).wrapping_add(cx as i32)) & 0xffff;
        let a_s = (a as i16) as i32;
        let neg = (0x100i32.wrapping_sub(a_s)) & 0xffff;
        let v = s8((neg & 0xff) as u8) as i64;
        let q = if v == 0 { 0i64 } else { 1_000_000i64 / v };
        let res = (q as u32)
            .wrapping_add(self.bt.init_globals.tuning as u32)
            .wrapping_sub(1000);
        self.w7740 = res as u16;
        let prod = s16(self.w7740) as i64 * (self.det_a as i16 as i64);
        let q2 = idiv(prod, self.det_b as i16 as i64);
        self.w7746 = q2 as u16;
    }

    #[inline(always)]
    fn ord191(&mut self) {
        let sample = s16(self.w6f36); // ord202_result is 0 in the normal synthesis state
        let w = sample as u16;
        let byte = ((w >> 8) as u8).wrapping_add(0x80);
        self.out.push(byte);
    }

    #[inline(always)]
    fn ord193(&mut self) {
        if self.filt_mode == 0 {
            if self.w775e != 0 {
                self.w775e = 0;
                self.w7760 = 0;
            }
            self.w7760 = self.w7762;
            self.w6f36 = idiv(s16(self.w6f36) as i64, 2) as u16;
            self.w7762 = self.w6f36;
            self.w6f36 = self.w6f36.wrapping_add(self.w7760);
        } else if self.filt_mode == 2 {
            if self.w775e != 0 {
                self.w775e = 0;
                self.w7760 = 0;
            }
            let bx = idiv(s16(self.w7760) as i64, 2) as i32;
            let ax = (idiv(s16(self.w6f36) as i64, 2) as i32 + bx) as u16;
            self.w6f36 = ax;
            self.w7760 = ax;
        }
        self.ord191();
    }

    #[inline(always)]
    fn wave_reset_pos(&self, pos: u16, ln: u16, limit: u16) -> u16 {
        let te = self.t_e6 as u16;
        if limit < pos {
            if te > ln {
                0
            } else if pos > ln && te < ln {
                0
            } else {
                pos
            }
        } else if pos > ln && te < ln {
            0
        } else {
            pos
        }
    }

    #[inline(always)]
    fn ord197(&mut self) {
        if self.w775e == 0 {
            self.w775e = 1;
            self.w775a = 0;
            self.w775c = 0;
        }
        self.w6f36 = self.w775a;
        let pos1 = self.w7744;
        let ln = self.w7754;
        let w1 = self.w7750;
        let w2 = self.w774c;
        if pos1 < ln {
            let val = self.wave(w1 as usize + pos1 as usize);
            self.w775a = (s16(self.w7756) * val) as u16;
            if s16(self.w7758) > 0 {
                let val2 = self.wave(w2 as usize + pos1 as usize);
                self.w775a = self.w775a.wrapping_add((s16(self.w7758) * val2) as u16);
            }
        } else {
            self.w775a = 0;
        }
        if self.smooth == 0 {
            let ax = idiv((s16(self.w775a) + s16(self.w6f36)) as i64, 2) as i32;
            self.w6f36 = (ax + s16(self.w775c)) as u16;
        } else {
            self.w6f36 = self.w775a;
        }
        let pos2 = self.w774a;
        if pos2 < ln {
            let val = self.wave(w1 as usize + pos2 as usize);
            self.w775c = (s16(self.w7756) * val) as u16;
            if s16(self.w7758) > 0 {
                let val2 = self.wave(w2 as usize + pos2 as usize);
                self.w775c = self.w775c.wrapping_add((s16(self.w7758) * val2) as u16);
            }
        } else {
            self.w775c = 0;
        }
        if self.smooth == 0 {
            self.w775c = idiv(s16(self.w775c) as i64, 2) as u16;
        }
        self.w6f36 = self.w6f36.wrapping_add(self.w775c);
        // advance oscillator 1
        self.w7742 = self.w7742.wrapping_add(self.w7740);
        if self.w7742 >= 0x5622 {
            self.w7742 = self.w7742.wrapping_sub(0x5622);
            self.w7744 = self.w7744.wrapping_add(1);
            self.w7744 = self.wave_reset_pos(self.w7744, ln, self.w773e);
        }
        // advance oscillator 2
        self.w7748 = self.w7748.wrapping_add(self.w7746);
        if self.w7748 >= 0x5622 {
            self.w7748 = self.w7748.wrapping_sub(0x5622);
            self.w774a = self.w774a.wrapping_add(1);
            self.w774a = self.wave_reset_pos(self.w774a, ln, self.w773e);
        }
        self.ord191();
    }

    fn synth(&mut self, sc: &BuiltinScore) {
        let n = sc.events.len();
        for idx in 0..n {
            let ev = sc.events[idx];
            let code = (ev & 0xff) as u8;
            let high = (ev >> 8) as u8;
            if code < 0x7b {
                let ptr = self.dec_table(code as usize);
                let mut reset = false;
                if self.w7756 == 128 && ptr != self.w7750 {
                    reset = true;
                }
                if self.w7758 == 128 && ptr != self.w774c {
                    reset = true;
                }
                if self.w7756 == 0 && self.w7758 == 0 {
                    reset = true;
                }
                if reset {
                    self.w7744 = 0;
                    self.w774a = 0;
                }
                self.w7750 = ptr;
                let nxt = if idx + 1 < n {
                    (sc.events[idx + 1] & 0xff) as u8
                } else {
                    0
                };
                self.w774c = self.dec_table(nxt as usize);
                let ln = self.len_table(code as usize).wrapping_sub(7);
                self.w7754 = ln;
                if self.bp3 != high {
                    self.bp3 = high;
                    self.w773e =
                        (sc.w6df8.get(high as usize).copied().unwrap_or(0x65) & 0xff) as u16;
                    self.bp8 = sc.w6e38.get(high as usize).copied().unwrap_or(0x400);
                }
                let durb = sc.durb.get(idx).copied().unwrap_or(0);
                if durb != 0 {
                    self.w773e = (durb as u16) / (self.female as u16 + 1);
                }
                self.ord192();
                let total = sc.durs[idx];
                let mut bp6 = total;
                loop {
                    let w1 = if total != 0 {
                        idiv(s16(bp6) as i64 * 128, total as i64) as i32
                    } else {
                        0
                    };
                    self.w7756 = (w1 & 0xffff) as u16;
                    self.w7758 = 128u16.wrapping_sub(self.w7756);
                    self.ord197();
                    self.ord197();
                    self.bp8 = self.bp8.wrapping_sub(1);
                    if self.bp8 == 0 {
                        self.bp8 = sc.w6e38.get(high as usize).copied().unwrap_or(0x400);
                        let inc = ((sc.w6df8.get(high as usize).copied().unwrap_or(0x65) >> 8)
                            & 0xff) as u16;
                        self.w773e = (self.w773e + inc) & 0xff;
                        if durb != 0 {
                            self.w773e = (durb as u16) / (self.female as u16 + 1);
                        }
                        self.ord192();
                    }
                    bp6 = bp6.wrapping_sub(1);
                    if bp6 == 0 {
                        break;
                    }
                }
                self.w7756 = 0;
                self.w7758 = 128;
            } else if code < 0xa9 {
                let ptr = self.dec_table(code as usize);
                let mut reset = false;
                if self.w7756 == 128 {
                    reset = true;
                } else if self.w7758 == 128 {
                    if ptr != self.w774c {
                        reset = true;
                    }
                }
                if !reset && self.w7756 == 0 && self.w7758 == 0 {
                    reset = true;
                }
                if reset {
                    self.w7744 = 0;
                    self.w774a = 0;
                }
                self.w7750 = ptr;
                let ln = self.len_table(code as usize).wrapping_sub(7);
                self.w7754 = ln;
                if self.bp3 != high {
                    self.bp3 = high;
                    self.w773e =
                        (sc.w6df8.get(high as usize).copied().unwrap_or(0x65) & 0xff) as u16;
                    self.bp8 = sc.w6e38.get(high as usize).copied().unwrap_or(0x400);
                }
                let durb = sc.durb.get(idx).copied().unwrap_or(0);
                if durb != 0 {
                    self.w773e = (durb as u16) / (self.female as u16 + 1);
                }
                self.ord192();
                let mut bp6 = sc.durs[idx];
                self.w7756 = 128;
                self.w7758 = 0;
                loop {
                    self.ord197();
                    self.ord197();
                    self.bp8 = self.bp8.wrapping_sub(1);
                    if self.bp8 == 0 {
                        self.bp8 = sc.w6e38.get(high as usize).copied().unwrap_or(0x400);
                        let inc = ((sc.w6df8.get(high as usize).copied().unwrap_or(0x65) >> 8)
                            & 0xff) as u16;
                        self.w773e = (self.w773e + inc) & 0xff;
                        if durb != 0 {
                            self.w773e = (durb as u16) / (self.female as u16 + 1);
                        }
                        self.ord192();
                    }
                    if bp6 != 0 {
                        bp6 = bp6.wrapping_sub(1);
                    }
                    let mut exit_now = false;
                    if bp6 == 0 {
                        if (self.t_e6 as u16) > ln && self.w7744.wrapping_add(1) >= self.w773e {
                            exit_now = true;
                        }
                    }
                    if !exit_now {
                        if self.w7744.wrapping_add(1) >= ln && (self.t_e6 as u16) <= ln {
                            exit_now = true;
                        }
                    }
                    if exit_now {
                        break;
                    }
                }
                if bp6 == 0 {
                    self.w6f36 = idiv(s16(self.w6f36) as i64, 2) as u16;
                    self.ord197();
                    self.ord197();
                    self.w6f36 = idiv(s16(self.w6f36) as i64, 2) as u16;
                    self.ord197();
                    self.w6f36 = idiv(s16(self.w6f36) as i64, 2) as u16;
                    self.ord197();
                    self.w6f36 = idiv(s16(self.w6f36) as i64, 2) as u16;
                    self.ord197();
                }
                self.w7756 = 0;
                self.w7758 = 0;
            } else {
                self.w7756 = 0;
                self.w7758 = 0;
                self.w7760 = 0;
                let c = ((code - 0xa9) as usize * 2) & 0xff;
                let bval = s16(*self.coeff.get(c + 1).unwrap_or(&0xffff)) as i32;
                let aval = s16(*self.coeff.get(c).unwrap_or(&0)) as i32;
                let dur = sc.durs[idx];
                self.w6f4e = 0xff;
                if bval == -1 {
                    if dur != 0 {
                        for _ in 0..dur {
                            self.w6f36 = 0;
                            self.ord191();
                            self.ord191();
                            self.w1b34 = if dur == 3 && c >= 0x1e { 1 } else { 2 };
                        }
                        self.w1b34 = 0;
                    } else {
                        self.w1b34 = 0;
                    }
                } else {
                    let mut s0: u16 = 0;
                    let mut s1: u16 = 0;
                    let mut s2: u16 = 0;
                    let mut ax: u32 = 0xff;
                    let mut bx = dur;
                    loop {
                        let v = ax & 0x2d;
                        if v.count_ones() & 1 == 1 {
                            ax |= 0x8000;
                        }
                        ax = (ax >> 1) & 0xffff;
                        let noise = ((ax >> 2) & 0xffff) as u16;
                        let mut tmp = s16(s2) >> 1;
                        let mut si = tmp >> 2;
                        tmp += si;
                        if bval >= 0 {
                            let si2 = tmp >> 2;
                            tmp += si2;
                        }
                        si = tmp;
                        let vv = ((s16(s1) * 2 - s16(s0)) & 0xffff) as u16;
                        let prod = s16(vv) as i32 * aval;
                        let mut dx = ((prod >> 16) & 0xffff) as u16;
                        dx = dx.wrapping_shl(1);
                        dx = dx.wrapping_sub(si as u16);
                        s0 = noise;
                        let new = noise.wrapping_add(dx);
                        s2 = s1;
                        s1 = new;
                        let cl = (bval & 0xff) as u32;
                        let smp = if cl >= 16 {
                            if cl & 0x1f != 0 {
                                let shift = (cl & 0x1f).min(15) as u32;
                                (s16(new) >> shift) as u16
                            } else {
                                new
                            }
                        } else {
                            (s16(new) >> cl) as u16
                        };
                        self.w6f36 = smp;
                        self.ord193();
                        self.ord193();
                        bx = bx.wrapping_sub(1);
                        if bx == 0 {
                            break;
                        }
                    }
                }
            }
        }
    }
}

/// Render one clause into the internal 8-bit stream (bytes are 8-bit unsigned
/// output samples centered at 0x80). The caller may optionally apply reverb
/// or device processing; named presets use reverb=0.
pub fn render_clause(
    bt: &BuiltinFile,
    banks: &[u8],
    score: &BuiltinScore,
    params: &BuiltinParams,
) -> Vec<u8> {
    let mut st = St::new(bt, banks, params);
    let est =
        score.durs.iter().map(|&d| d as usize).sum::<usize>() * 3 + score.events.len() * 8 + 64;
    st.out.reserve(est);
    st.synth(score);
    st.out
}

/// Render several clauses with one persistent synthesis state, mirroring
/// repeated ord183 calls in the original engine.
pub fn render_clauses(
    bt: &BuiltinFile,
    banks: &[u8],
    scores: &[BuiltinScore],
    params: &BuiltinParams,
) -> Vec<u8> {
    let mut st = St::new(bt, banks, params);
    for score in scores {
        st.synth(score);
        // preserve concatenated output in a separate buffer is needed; synth appends to out,
        // so move out after each? Keep out across calls and don't clear.
    }
    st.out
}
