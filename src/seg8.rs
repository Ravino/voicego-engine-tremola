//! Clean-room Rust port of frontend seg8: pitch contour, duration and
//! record emission.  Ported from behavioural analysis of the original
//! converter; tables are extracted from local format data.
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Seg8Tables {
    pub vowels: Vec<u8>,
    pub skip_chars: Vec<u8>,
    pub prosody: Vec<u8>,
    pub set_stop: Vec<u8>,
    pub set_voiced: Vec<u8>,
    pub set_sonorant: Vec<u8>,
    pub alphabet: Vec<u8>,
    pub vowel_dur_a: Vec<i32>,
    pub vowel_dur_b: Vec<i32>,
    pub vowel_dur_table: Vec<i32>,
    pub pitch_table: Vec<i32>,
}

#[derive(Debug, Clone)]
pub struct Record {
    pub unit: String,
    pub a: i32,
    pub p1: Option<i32>,
    pub p2: Option<i32>,
}

const VOWEL_SET: [u8; 8] = [0xe0, 0xf3, 0xe8, 0xfb, 0xfd, 0xee, 0xfa, 0xfc];
const ALPHABET: [u8; 35] = [
    0xe4, 0xf2, 0xf1, 0xe7, 0xf6, 0x7a, 0xf8, 0xe6, 0xe0, 0xfa, 0xfd, 0xe8, 0xfc, 0xfb, 0xe1, 0xef,
    0xe2, 0xf4, 0xeb, 0xf3, 0xee, 0xea, 0xe3, 0xf5, 0x68, 0xed, 0xec, 0xf0, 0x23, 0x6a, 0xe9, 0x28,
    0xf7, 0xf9, 0x79,
];
const PROSODY: [u8; 6] = [0x3c, 0x3e, 0x3f, 0x2d, 0x2b, 0x7e];
const SKIP: [u8; 7] = [0x2b, 0x27, 0x22, 0x5e, 0x20, 0x31, 0x32];

#[inline]
fn in_set(c: u8, s: &[u8]) -> bool {
    s.contains(&c)
}
#[inline]
fn is_alpha(c: u8) -> bool {
    ALPHABET.contains(&c)
}
#[inline]
fn is_vowel_set(c: u8) -> bool {
    VOWEL_SET.contains(&c)
}
#[inline]
fn is_prosody(c: u8) -> bool {
    PROSODY.contains(&c)
}

#[derive(Debug, Clone, Default)]
pub struct ClassData {
    pub classes: Vec<i32>,
    pub bb8: Vec<i32>,
    pub b7d4: i32,
    pub b7d6: i32,
}

pub fn classify(phone: &[u8]) -> ClassData {
    let mut cd = ClassData {
        classes: vec![0; 0x5dc],
        bb8: vec![0; 0x5dc],
        b7d4: 1,
        b7d6: 0,
    };
    let mut si = 0usize;
    let mut di = 0usize;
    // First phone: skip leading '#' and ' '
    while si < phone.len() && (phone[si] == b'#' || phone[si] == b' ') {
        si += 1;
    }
    if si < phone.len() {
        if is_vowel_set(phone[si]) {
            let cls = if si + 1 < phone.len() && is_prosody(phone[si + 1]) {
                3
            } else {
                2
            };
            cd.classes[di] = cls;
            cd.bb8[di] = si as i32;
            if cls == 3 && !(si + 1 < phone.len() && phone[si + 1] == b'+') {
                cd.b7d6 = di as i32;
            }
            di += 1;
        }
        si += 1;
        cd.b7d4 = 1;
    }
    loop {
        if si + 2 >= phone.len() || phone[si + 2] == b'#' {
            break;
        }
        if phone[si] == b' ' {
            cd.b7d4 += 1;
        }
        if is_vowel_set(phone[si]) {
            let prev = if si >= 1 && phone[si - 1] == b' ' {
                2usize
            } else {
                1usize
            };
            let next_is_pros = si + 1 < phone.len() && is_prosody(phone[si + 1]);
            if next_is_pros {
                cd.classes[di] = 3;
                cd.bb8[di] = si as i32;
                if !(si + 1 < phone.len() && phone[si + 1] == b'+') {
                    cd.b7d6 = di as i32;
                }
            } else {
                let idx = if si >= prev { si - prev } else { 0 };
                let cls = if is_vowel_set(phone[idx]) {
                    2
                } else if phone[si] == 0xfc
                    || phone[si] == 0xfa
                    || (phone[si] == 0xf3 && si + 1 < phone.len() && phone[si + 1] == b'1')
                {
                    1
                } else {
                    2
                };
                cd.classes[di] = cls;
                cd.bb8[di] = si as i32;
            }
            di += 1;
        }
        si += 1;
    }
    // final phone
    if si < phone.len() && is_vowel_set(phone[si]) {
        cd.classes[di] = 2;
        cd.bb8[di] = si as i32;
    }
    // mark the last class 3 as class 4
    let mut bp4 = di as i32;
    while bp4 >= 0 && cd.classes[bp4 as usize] != 3 {
        bp4 -= 1;
    }
    if bp4 >= 0 {
        cd.classes[bp4 as usize] = 4;
    }
    cd
}

fn helper_7c7(cd: &ClassData, s: usize, sent: u8) -> bool {
    // true = 'y'
    let last = cd.b7d6 as usize;
    if s > last {
        return false;
    }
    let mut dx = s + 1;
    while dx < cd.classes.len() {
        if cd.classes[dx] >= 3 {
            return !(dx == last && sent == b'<');
        }
        dx += 1;
    }
    false
}
fn helper_815(cd: &ClassData, s: usize) -> bool {
    let mut c = 0;
    for i in 0..s.min(cd.classes.len()) {
        if cd.classes[i] == 3 {
            c += 1;
        }
    }
    c == 1
}
fn helper_857(cd: &ClassData, s: usize) -> bool {
    let mut dx = s + 1;
    while dx < cd.classes.len() && cd.classes[dx] != 0 {
        if cd.classes[dx] >= 3 {
            return true;
        }
        dx += 1;
    }
    false
}
fn helper_8a1(cd: &ClassData, s: usize, sent: u8) -> bool {
    let last = cd.b7d6 as usize;
    let mut dx = s + 1;
    let mut found = false;
    while dx < cd.classes.len() && cd.classes[dx] != 0 {
        if cd.classes[dx] == 3 || cd.classes[dx] == 4 {
            found = true;
            break;
        }
        dx += 1;
    }
    found && dx == last && sent == b'<'
}
fn seg912(total: i32, len: usize, delta: &mut [i32]) {
    for v in delta.iter_mut().take(len) {
        *v = 0;
    }
    if len == 0 {
        return;
    }
    let mut cx = total;
    let si = len as i32;
    while cx >= si && si != 0 {
        for i in 0..len {
            delta[i] += 1;
        }
        cx -= si;
    }
    if cx > 0 {
        for i in 0..(cx as usize).min(len) {
            delta[i] += 1;
        }
    }
}

/// Port of seg8:0x0974 pitch contour generator (declarative paths initial).
pub fn pitch_contour(
    t: &Seg8Tables,
    phone: &[u8],
    cd: &ClassData,
    sent: u8,
    b7de: i32,
) -> (Vec<i32>, Vec<i32>) {
    let n = 0x5dcusize;
    let mut a = vec![0i32; n];
    let mut b = vec![0i32; n];
    let mut delta = vec![0i32; 64];
    let mut si = 0usize;
    let mut s = 0usize;
    let mut cnt16 = 0i32;
    // sentence '1'/'2' skip main phase in original (handled separately later)
    if sent == b'1' || sent == b'2' {
        // placeholder: question contour (implemented below)
        return pitch_question(t, phone, cd, sent, b7de);
    }
    // main loop
    while s < cd.classes.len() && cd.classes[s] != 0 {
        let start = if s == 0 {
            2usize
        } else {
            cd.bb8[s - 1] as usize + 1
        };
        let end = cd.bb8[s] as usize;
        let len = (start..=end.min(phone.len().saturating_sub(1)))
            .filter(|&i| is_alpha(phone[i]))
            .count();
        if len == 0 {
            s += 1;
            continue;
        }
        let prev_cls = if s == 0 { 0 } else { cd.classes[s - 1] };
        let next_cls = if s + 1 < cd.classes.len() {
            cd.classes[s + 1]
        } else {
            0
        };
        let last = cd.b7d6 as usize;
        // left context
        let left = match prev_cls {
            0 => 0,
            1 | 2 => 1,
            3 => {
                if s == last + 1 {
                    match sent {
                        b'>' => 7,
                        b'<' => 8,
                        b'-' => 9,
                        b'~' => 10,
                        _ => 2,
                    }
                } else {
                    2
                }
            }
            4 => {
                if s == last + 1 {
                    match sent {
                        b'>' => 4,
                        b'<' => 5,
                        b'-' => 6,
                        b'~' => 10,
                        _ => 3,
                    }
                } else {
                    3
                }
            }
            _ => 0,
        };
        let right = match next_cls {
            0 => 0,
            1 | 2 => 1,
            3 => {
                if s + 1 == last {
                    match sent {
                        b'>' => 7,
                        b'<' => 8,
                        b'-' => 9,
                        b'~' => 10,
                        _ => 2,
                    }
                } else {
                    2
                }
            }
            4 => {
                if s + 1 == last {
                    match sent {
                        b'>' => 4,
                        b'<' => 5,
                        b'-' => 6,
                        b'~' => 10,
                        _ => 3,
                    }
                } else {
                    3
                }
            }
            _ => 0,
        };
        let base = if si > 0 { b[si - 1] } else { 12 };
        let cls = cd.classes[s];
        let mut cur_start = start;
        let seg_phones: Vec<usize> = (start..=end.min(phone.len().saturating_sub(1)))
            .filter(|&i| is_alpha(phone[i]))
            .collect();
        // utility closures cannot borrow arrays mutably easily; write inline helper funcs
        match cls {
            1 | 2 => {
                let mut handled = false;
                let mut fill_const12 = |a: &mut Vec<i32>, b: &mut Vec<i32>, si: &mut usize| {
                    for _ in &seg_phones {
                        if *si < n {
                            a[*si] = 12;
                            b[*si] = 12;
                        }
                        *si += 1;
                    }
                };
                if left == 0 {
                    if matches!(right, 2 | 4 | 6 | 7 | 9 | 10) {
                        fill_const12(&mut a, &mut b, &mut si);
                        handled = true;
                    } else if matches!(right, 1 | 5 | 8) && !helper_8a1(cd, s, sent) {
                        fill_const12(&mut a, &mut b, &mut si);
                        handled = true;
                    }
                }
                if !handled {
                    if left == 0 && matches!(right, 1 | 5 | 8) && helper_8a1(cd, s, sent) {
                        for &pi in &seg_phones {
                            if is_vowel_set(phone[pi]) {
                                a[si] = 18;
                                b[si] = 18;
                            } else {
                                a[si] = 12;
                                b[si] = 12;
                            }
                            si += 1;
                        }
                        cnt16 = 0;
                    } else if left == 2
                        && (matches!(right, 4 | 6 | 7 | 9 | 10)
                            || (helper_7c7(cd, s, sent) && right <= 2))
                    {
                        let tmp = helper_815(cd, s);
                        let total = if tmp { 6 } else { 3 };
                        seg912(total, len, &mut delta);
                        let mut k = 0usize;
                        for &_pi in &seg_phones {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            a[si] = av;
                            b[si] = av - delta[k];
                            k += 1;
                            si += 1;
                        }
                        cnt16 = 0;
                    } else if left == 1
                        || ((7..=8).contains(&left) && (1..=3).contains(&right))
                        || ((3..=5).contains(&left) && right <= 1)
                        || left == 2
                    {
                        // 0xeb2
                        let mut idx = 0usize;
                        if si > 0 {
                            a[si] = b[si - 1];
                        } else {
                            a[si] = 0;
                        }
                        if a[si] == 9 {
                            cnt16 = 3;
                        }
                        if cnt16 < 3 {
                            b[si] = a[si] - 1;
                            cnt16 += 1;
                        } else {
                            b[si] = a[si];
                        }
                        si += 1;
                        idx += 1;
                        for &_pi in &seg_phones[idx..] {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            a[si] = av;
                            b[si] = av;
                            si += 1;
                        }
                    } else {
                        cnt16 = 0;
                        if left == 6 && right <= 1 {
                            for &pi in &seg_phones {
                                if is_vowel_set(phone[pi]) {
                                    let av = if si > 0 { b[si - 1] } else { 0 };
                                    a[si] = av;
                                    b[si] = 6;
                                } else {
                                    a[si] = base;
                                    b[si] = base;
                                }
                                cnt16 = 0;
                                si += 1;
                            }
                        } else if left == 9 && (1..=3).contains(&right) {
                            for &pi in &seg_phones {
                                if is_vowel_set(phone[pi]) {
                                    let av = if si > 0 { b[si - 1] } else { 0 };
                                    a[si] = av;
                                    b[si] = 12;
                                } else {
                                    a[si] = base;
                                    b[si] = base;
                                }
                                cnt16 = 0;
                                si += 1;
                            }
                        } else if left == 10 && right <= 3 {
                            let total = 15 - if si > 0 { b[si - 1] } else { 12 };
                            seg912(total, len, &mut delta);
                            let mut k = 0;
                            for &_pi in &seg_phones {
                                let av = if si > 0 { b[si - 1] } else { 0 };
                                a[si] = av;
                                b[si] = av + delta[k];
                                k += 1;
                                cnt16 = 0;
                                si += 1;
                            }
                        }
                    }
                }
            }
            3 => {
                if s == last {
                    // 16b6 path (class3 at last index)
                    class3_last(
                        &phone,
                        &seg_phones,
                        &mut a,
                        &mut b,
                        &mut si,
                        left,
                        right,
                        sent,
                        base,
                        &mut cnt16,
                        &mut delta,
                        s,
                        len,
                        s,
                        cd,
                    );
                } else {
                    // 11ce class3 non-last
                    let to_fill_base = (left == 1 && right >= 3 && right != 5 && right != 8)
                        || (left == 1 && (right == 1 || right == 2) && s > last)
                        || left == 2
                        || ((7..=8).contains(&left) && (1..=3).contains(&right));
                    if to_fill_base {
                        let mut idx = 0;
                        if si > 0 {
                            a[si] = b[si - 1];
                        } else {
                            a[si] = 0;
                        }
                        if a[si] == 9 {
                            cnt16 = 3;
                        }
                        if cnt16 < 3 {
                            b[si] = a[si] - 1;
                            cnt16 += 1;
                        } else {
                            b[si] = a[si];
                        }
                        si += 1;
                        idx += 1;
                        for &_ in &seg_phones[idx..] {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            a[si] = av;
                            b[si] = av;
                            si += 1;
                        }
                    } else {
                        cnt16 = 0;
                        if left == 0 && matches!(right, 1 | 2 | 5 | 8) {
                            seg912(6, len, &mut delta);
                            let av = 12;
                            a[si] = av;
                            b[si] = av + delta[0];
                            si += 1;
                            let mut k = 1;
                            for &_ in &seg_phones[1..] {
                                let av = if si > 0 { b[si - 1] } else { 0 };
                                a[si] = av;
                                b[si] = av + delta[k];
                                k += 1;
                                si += 1;
                            }
                        } else if left == 0 && matches!(right, 4 | 6 | 7 | 9 | 10) {
                            for &_ in &seg_phones {
                                a[si] = base;
                                b[si] = base;
                                si += 1;
                            }
                        } else if left == 1
                            && (right == 5 || right == 8 || (right <= 2 && s < last))
                        {
                            let tmp = helper_815(cd, s + 1);
                            let total = if tmp { 6 } else { 3 };
                            seg912(total, len, &mut delta);
                            let mut k = 0;
                            for &_ in &seg_phones {
                                let av = if si > 0 { b[si - 1] } else { 0 };
                                a[si] = av;
                                b[si] = av + delta[k];
                                k += 1;
                                si += 1;
                            }
                        } else if left == 9 && (1..=3).contains(&right) {
                            for &pi in &seg_phones {
                                if is_vowel_set(phone[pi]) {
                                    let av = if si > 0 { b[si - 1] } else { 0 };
                                    a[si] = av;
                                    b[si] = 12;
                                } else {
                                    a[si] = base;
                                    b[si] = base;
                                }
                                si += 1;
                            }
                        } else if left == 10 && right <= 2 {
                            let total = 15 - if si > 0 { b[si - 1] } else { 12 };
                            seg912(total, len, &mut delta);
                            let mut k = 0;
                            for &_ in &seg_phones {
                                let av = if si > 0 { b[si - 1] } else { 0 };
                                a[si] = av;
                                b[si] = av + delta[k];
                                k += 1;
                                cnt16 = 0;
                                si += 1;
                            }
                        }
                    }
                }
            }
            4 => {
                // 1ce4 last stressed vowel class4
                if sent == b'<' {
                    if left == 0 && right <= 1 {
                        for &pi in &seg_phones {
                            if is_vowel_set(phone[pi]) {
                                if pi == cur_start {
                                    a[si] = 12;
                                } else {
                                    a[si] = if si > 0 { b[si - 1] } else { 0 };
                                }
                                b[si] = 6;
                            } else {
                                a[si] = base;
                                b[si] = base;
                            }
                            si += 1;
                        }
                    } else if (1..=2).contains(&left) && right <= 1 {
                        seg912(base - 6, len, &mut delta);
                        let mut k = 0;
                        for &_ in &seg_phones {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            a[si] = av;
                            b[si] = av - delta[k];
                            k += 1;
                            si += 1;
                        }
                    }
                } else if sent == b'>' || sent == b'-' {
                    if left == 0 && right <= 3 {
                        seg912(9, len, &mut delta);
                        a[si] = 12;
                        b[si] = 12 + delta[0];
                        si += 1;
                        let mut k = 1;
                        for &_ in &seg_phones[1..] {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            a[si] = av;
                            b[si] = av + delta[k];
                            k += 1;
                            si += 1;
                        }
                    } else if (1..=3).contains(&left) && right <= 3 {
                        let total = 21 - base;
                        seg912(total, len, &mut delta);
                        let mut k = 0;
                        for &_ in &seg_phones {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            a[si] = av;
                            b[si] = av + delta[k];
                            k += 1;
                            si += 1;
                        }
                    }
                } else if sent == b'~' {
                    // 1ff4 conditions on prev_cls/next_cls
                    let pe = prev_cls;
                    let nx = next_cls;
                    if pe == 0 && nx >= 1 {
                        for &pi in &seg_phones {
                            if is_vowel_set(phone[pi]) {
                                a[si] = 12;
                                b[si] = 6;
                            } else {
                                a[si] = 12;
                                b[si] = 12;
                            }
                            si += 1;
                        }
                    } else if (1..=3).contains(&pe) && nx >= 1 {
                        for &pi in &seg_phones {
                            if is_vowel_set(phone[pi]) {
                                let av = if si > 0 { b[si - 1] } else { 0 };
                                a[si] = av;
                                b[si] = av - 6;
                            } else {
                                a[si] = base;
                                b[si] = base;
                            }
                            si += 1;
                        }
                    } else if (1..=3).contains(&pe) && nx == 0 {
                        for &pi in &seg_phones {
                            if is_vowel_set(phone[pi]) {
                                let av = if si > 0 { b[si - 1] } else { 0 };
                                a[si] = av - 6;
                                b[si] = 15;
                            } else {
                                let av = if si > 0 { b[si - 1] } else { 0 };
                                a[si] = av;
                                b[si] = av;
                            }
                            si += 1;
                        }
                    } else if pe == 0 && nx == 0 {
                        for &pi in &seg_phones {
                            if is_vowel_set(phone[pi]) {
                                a[si] = 6;
                                b[si] = 15;
                            } else {
                                a[si] = 12;
                                b[si] = 12;
                            }
                            si += 1;
                        }
                    }
                }
                let _ = &mut cnt16;
            }
            _ => {}
        }
        s += 1;
    }
    // tail fill after last syllable until space (0x22ef..2355)
    if si > 0 || !cd.classes.is_empty() {
        let base_last = if si > 0 { b[si - 1] } else { 12 };
        let di_start = if s > 0 {
            cd.bb8[s - 1] as usize + 1
        } else {
            2usize
        };
        let mut di = di_start;
        while di < phone.len() && phone[di] != b' ' {
            if is_alpha(phone[di]) {
                if si < n {
                    a[si] = base_last;
                    b[si] = base_last;
                }
                si += 1;
            }
            di += 1;
        }
    }
    // apply timbre offset (0x32c9..3349)
    for i in 0..si {
        a[i] += b7de;
        if a[i] < 0 {
            a[i] = 0;
        }
        b[i] += b7de;
        if b[i] < 0 {
            b[i] = 0;
        }
    }
    (a, b)
}

fn class3_last(
    phone: &[u8],
    seg_phones: &[usize],
    a: &mut Vec<i32>,
    b: &mut Vec<i32>,
    si: &mut usize,
    left: i32,
    right: i32,
    sent: u8,
    base: i32,
    cnt16: &mut i32,
    delta: &mut [i32],
    _s: usize,
    _len: usize,
    s: usize,
    cd: &ClassData,
) {
    if sent == b'<' {
        if left == 0 && (1..=3).contains(&right) {
            // 16dc
            let pi0 = seg_phones[0];
            if is_vowel_set(phone[pi0]) {
                a[*si] = 18;
                b[*si] = 12;
                *si += 1;
                return;
            } else {
                a[*si] = 18;
                b[*si] = 18;
                *si += 1;
            }
            for &pi in &seg_phones[1..] {
                let av = if *si > 0 { b[*si - 1] } else { 0 };
                a[*si] = av;
                if is_vowel_set(phone[pi]) {
                    b[*si] = 12;
                } else {
                    b[*si] = av;
                }
                *si += 1;
            }
            return;
        } else if (1..=2).contains(&left) && (1..=3).contains(&right) {
            for &pi in seg_phones {
                if is_vowel_set(phone[pi]) {
                    let av = if *si > 0 { b[*si - 1] } else { 0 };
                    a[*si] = av;
                    b[*si] = 12;
                } else {
                    a[*si] = base;
                    b[*si] = base;
                }
                *si += 1;
            }
            return;
        }
    } else if sent == b'>' || sent == b'-' {
        if left == 0 && right <= 3 {
            let _ = cnt16;
            for (k, _pi) in seg_phones.iter().enumerate() {
                if k == 0 {
                    let d0 = 9;
                    a[*si] = 12;
                    b[*si] = 12 + d0;
                } else {
                    // uses segment pitch ramp? original 1905 uses 912(9,len) then delta
                    let av = if *si > 0 { b[*si - 1] } else { 0 };
                    a[*si] = av;
                    b[*si] = av + (if k == 0 { 0 } else { 1 });
                }
                *si += 1;
            }
            return;
        } else if (1..=3).contains(&left) && right <= 3 {
            let total = 21 - base;
            seg912(total, seg_phones.len(), delta);
            let mut k = 0;
            for &_ in seg_phones {
                let av = if *si > 0 { b[*si - 1] } else { 0 };
                a[*si] = av;
                b[*si] = av + delta[k];
                k += 1;
                *si += 1;
            }
            return;
        }
    }
    let _ = cd;
    let _ = s;
    // sent '~' etc deferred
}

fn pitch_question(
    _t: &Seg8Tables,
    phone: &[u8],
    cd: &ClassData,
    sent: u8,
    b7de: i32,
) -> (Vec<i32>, Vec<i32>) {
    let n = 0x5dcusize;
    let mut a = vec![0i32; n];
    let mut b = vec![0i32; n];
    if sent == b'2' {
        let mut delta = vec![0i32; 64];
        let mut si = 0usize;
        let mut s = 0usize;
        let mut cnt16 = 0i32;
        let last = cd.b7d6 as usize;
        let mut seg_phones: Vec<usize> = Vec::new();
        while s < cd.classes.len() && cd.classes[s] != 0 {
            let start = if s == 0 {
                2usize
            } else {
                cd.bb8[s - 1] as usize + 1
            };
            let end = cd.bb8[s] as usize;
            seg_phones.clear();
            for i in start..=end.min(phone.len().saturating_sub(1)) {
                if is_alpha(phone[i]) {
                    seg_phones.push(i);
                }
            }
            let len = seg_phones.len();
            let left = if s == 0 {
                0
            } else if s - 1 == last {
                2
            } else {
                1
            };
            let next_cls = cd.classes.get(s + 1).copied().unwrap_or(0);
            let right = if next_cls == 0 {
                0
            } else if s + 1 == last {
                2
            } else {
                1
            };
            let prev = if si > 0 { b[si - 1] } else { 12 };
            if s == last {
                if s == 0 {
                    for &pi in &seg_phones {
                        if si < n {
                            if is_vowel_set(phone[pi]) {
                                a[si] = 18;
                                b[si] = 15;
                            } else {
                                a[si] = 12;
                                b[si] = 12;
                            }
                        }
                        si += 1;
                    }
                } else {
                    for &pi in &seg_phones {
                        let av = if si > 0 { b[si - 1] } else { 0 };
                        if si < n {
                            if is_vowel_set(phone[pi]) {
                                a[si] = 18;
                                b[si] = 15;
                            } else {
                                a[si] = av;
                                b[si] = av;
                            }
                        }
                        si += 1;
                    }
                }
                cnt16 = 0;
                s += 1;
                continue;
            }
            if cd.classes[s] <= 3 {
                // 2d07: neutral fill
                if (left == 0 && right == 1) || (left == 1 && right == 1 && s < last) {
                    for &_ in &seg_phones {
                        if si < n {
                            a[si] = 12;
                            b[si] = 12;
                        }
                        si += 1;
                    }
                }
                // 2d78: left <= 1, right == 2
                if left <= 1 && right == 2 {
                    seg912(6, len, &mut delta);
                    for (k, &_) in seg_phones.iter().enumerate() {
                        if k == 0 {
                            let av = 12;
                            if si < n {
                                a[si] = av;
                                b[si] = av + delta[0];
                            }
                        } else {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            if si < n {
                                a[si] = av;
                                b[si] = av + delta[k];
                            }
                        }
                        si += 1;
                    }
                }
                // 2e5e
                if (left == 1 && right == 0) || (left == 1 && right == 1 && s > last) {
                    for (k, &_) in seg_phones.iter().enumerate() {
                        if k == 0 {
                            if si < n {
                                a[si] = prev;
                                if cnt16 < 3 {
                                    b[si] = prev - 1;
                                    cnt16 += 1;
                                } else {
                                    b[si] = prev;
                                }
                            }
                        } else {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            if si < n {
                                a[si] = av;
                                b[si] = av;
                            }
                        }
                        si += 1;
                    }
                } else {
                    cnt16 = 0;
                }
                // 2f69
                if left == 2 && right == 0 {
                    seg912(9, len, &mut delta);
                    for (k, &_) in seg_phones.iter().enumerate() {
                        let av = if si > 0 { b[si - 1] } else { 0 };
                        if si < n {
                            a[si] = av;
                            b[si] = av - delta[k];
                        }
                        si += 1;
                    }
                } else if left == 2 && right == 1 {
                    if !helper_857(cd, s) {
                        seg912(9, len, &mut delta);
                        for (k, &_) in seg_phones.iter().enumerate() {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            if si < n {
                                a[si] = av;
                                b[si] = av - delta[k];
                            }
                            si += 1;
                        }
                    } else {
                        for (k, &_) in seg_phones.iter().enumerate() {
                            if si < n {
                                if k == 0 {
                                    a[si] = prev;
                                    b[si] = 12;
                                } else {
                                    a[si] = 12;
                                    b[si] = 12;
                                }
                            }
                            si += 1;
                        }
                    }
                }
            } else {
                cnt16 = 0;
                if s != last && cd.classes[s] == 4 {
                    if s >= 1 && s - 1 == last {
                        seg912(9, len, &mut delta);
                        for (k, &_) in seg_phones.iter().enumerate() {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            if si < n {
                                a[si] = av;
                                b[si] = av - delta[k];
                            }
                            si += 1;
                        }
                    } else {
                        let mut di = start;
                        while di <= end && di < phone.len() {
                            if is_alpha(phone[di]) {
                                let av = if si > 0 { b[si - 1] } else { 0 };
                                if si < n {
                                    a[si] = av;
                                    if is_vowel_set(phone[di]) {
                                        b[si] = 6;
                                    } else {
                                        b[si] = av;
                                    }
                                }
                                si += 1;
                            }
                            di += 1;
                        }
                    }
                }
            }
            s += 1;
        }
        let base_last = if si > 0 { b[si - 1] } else { 12 };
        let di_start = if s > 0 {
            cd.bb8[s - 1] as usize + 1
        } else {
            2usize
        };
        let mut di = di_start;
        while di < phone.len() && phone[di] != b' ' {
            if is_alpha(phone[di]) {
                if si < n {
                    a[si] = base_last;
                    b[si] = base_last;
                }
                si += 1;
            }
            di += 1;
        }
        for i in 0..si.min(n) {
            a[i] += b7de;
            if a[i] < 0 {
                a[i] = 0;
            }
            b[i] += b7de;
            if b[i] < 0 {
                b[i] = 0;
            }
        }
        return (a, b);
    }
    if sent == b'1' {
        let mut delta = vec![0i32; 64];
        let mut si = 0usize;
        let mut s = 0usize;
        let mut cnt16 = 0i32;
        let last = cd.b7d6 as usize;
        while s < cd.classes.len() && cd.classes[s] != 0 {
            let start = if s == 0 {
                2usize
            } else {
                cd.bb8[s - 1] as usize + 1
            };
            let end = cd.bb8[s] as usize;
            let seg_phones: Vec<usize> = (start..=end.min(phone.len().saturating_sub(1)))
                .filter(|&i| is_alpha(phone[i]))
                .collect();
            let len = seg_phones.len();
            let prev_cls = if s == 0 { 0 } else { cd.classes[s - 1] };
            let next_cls = if s + 1 < cd.classes.len() {
                cd.classes[s + 1]
            } else {
                0
            };
            let left = match prev_cls {
                0 => 0,
                1 | 2 => 1,
                3 => {
                    if s >= 1 && s - 1 == last {
                        3
                    } else {
                        1
                    }
                }
                4 => {
                    if s >= 1 && s - 1 == last {
                        4
                    } else {
                        2
                    }
                }
                _ => 0,
            };
            let right = match next_cls {
                0 => 0,
                1 | 2 => 1,
                3 => {
                    if s + 1 == last {
                        3
                    } else {
                        1
                    }
                }
                4 => {
                    if s + 1 == last {
                        4
                    } else {
                        2
                    }
                }
                _ => 0,
            };
            let base = if si > 0 { b[si - 1] } else { 12 };
            if s == last {
                if len > 0 {
                    let total = 24 - base;
                    seg912(total, len, &mut delta);
                    if si < n {
                        a[si] = base;
                        b[si] = base + delta[0];
                    }
                    si += 1;
                    let mut k = 1usize;
                    for &_ in &seg_phones[1..] {
                        let av = if si > 0 { b[si - 1] } else { 0 };
                        a[si] = av;
                        b[si] = av + delta[k];
                        k += 1;
                        si += 1;
                    }
                }
                cnt16 = 0;
            } else {
                if cd.classes[s] <= 3 {
                    let do_fill = (left == 0 && !(right == 0 || right == 2))
                        || (left == 1 && (right >= 3 || ((1..=2).contains(&right) && s < last)));
                    if do_fill {
                        for &pi in &seg_phones {
                            if !is_vowel_set(phone[pi]) {
                                a[si] = 12;
                                b[si] = 12;
                            } else {
                                if si == 0 {
                                    a[si] = 12;
                                } else {
                                    a[si] = b[si - 1] + 1;
                                }
                                b[si] = a[si];
                            }
                            si += 1;
                        }
                        cnt16 = 0;
                    }
                    let do_2724 = (left == 2 && right <= 1)
                        || (left == 1 && (right == 0 || (right <= 2 && s > last)));
                    if do_2724 && !seg_phones.is_empty() {
                        a[si] = base;
                        if cnt16 < 3 {
                            b[si] = a[si] - 1;
                            cnt16 += 1;
                        } else {
                            b[si] = a[si];
                        }
                        si += 1;
                        for &_ in &seg_phones[1..] {
                            let av = if si > 0 { b[si - 1] } else { 0 };
                            a[si] = av;
                            b[si] = av;
                            si += 1;
                        }
                    }
                    let mut c = 0i32;
                    if left == 3 && (1..=2).contains(&right) {
                        c = 12;
                    }
                    if left == 4 && right <= 1 {
                        c = 6;
                    }
                    if c == 6 || c == 12 {
                        if !seg_phones.is_empty() {
                            let pi0 = seg_phones[0];
                            if is_vowel_set(phone[pi0]) {
                                let av = if si > 0 { b[si - 1] } else { 0 };
                                a[si] = av;
                                b[si] = c;
                            } else {
                                a[si] = base;
                                b[si] = a[si] - 1;
                            }
                            si += 1;
                            for &pi in &seg_phones[1..] {
                                if is_vowel_set(phone[pi]) {
                                    let av = if si > 0 { b[si - 1] } else { 0 };
                                    a[si] = av;
                                    b[si] = c;
                                } else {
                                    let av = if si > 0 { b[si - 1] } else { 0 };
                                    a[si] = av;
                                    b[si] = av;
                                }
                                si += 1;
                            }
                        }
                        cnt16 = 0;
                    }
                }
                if cd.classes[s] == 4 {
                    for &pi in &seg_phones {
                        let av = if si > 0 { b[si - 1] } else { 0 };
                        if is_vowel_set(phone[pi]) {
                            a[si] = av;
                            b[si] = 6;
                        } else {
                            a[si] = av;
                            b[si] = av;
                        }
                        si += 1;
                    }
                }
            }
            s += 1;
        }
        // tail
        if si > 0 {
            let base_tail = b[si - 1];
            let di_start = if s > 0 { cd.bb8[s - 1] as usize + 1 } else { 2 };
            let mut di = di_start;
            while di < phone.len() && phone[di] != b' ' {
                if is_alpha(phone[di]) {
                    if si < n {
                        a[si] = base_tail;
                        b[si] = base_tail;
                    }
                    si += 1;
                }
                di += 1;
            }
        }
        for i in 0..si {
            a[i] += b7de;
            if a[i] < 0 {
                a[i] = 0;
            }
            b[i] += b7de;
            if b[i] < 0 {
                b[i] = 0;
            }
        }
        return (a, b);
    }
    (a, b)
}

/// 0x3387: map pitch arrays through pitch table to per-unit P1/P2.
pub fn map_pitches(t: &Seg8Tables, phone: &[u8], a: &[i32], b: &[i32]) -> (Vec<i32>, Vec<i32>) {
    let mut p1 = Vec::new();
    let mut p2 = Vec::new();
    let mut si = 2usize;
    let mut k = 0usize;
    while si + 1 < phone.len() && phone[si + 1] != b'#' {
        if !is_alpha(phone[si]) {
            si += 1;
            continue;
        }
        let get = |idx: usize| -> i32 {
            if idx < t.pitch_table.len() {
                t.pitch_table[idx.max(0) as usize]
            } else {
                0
            }
        };
        if phone[si] == 0x28 && phone[si + 1] == 0x27 {
            let ai = a.get(k).copied().unwrap_or(0);
            let bi = b.get(k + 1).copied().unwrap_or(0);
            p1.push(get(ai as usize));
            p2.push(get(bi as usize));
            k += 2;
            si += 3;
        } else if phone[si] == 0xfc && si + 1 < phone.len() && is_vowel_set(phone[si + 1]) {
            let ai = a.get(k).copied().unwrap_or(0);
            let bi = b.get(k + 1).copied().unwrap_or(0);
            p1.push(get(ai as usize));
            p2.push(get(bi as usize));
            k += 2;
            si += 2;
        } else {
            let ai = a.get(k).copied().unwrap_or(0);
            let bi = b.get(k).copied().unwrap_or(0);
            p1.push(get(ai as usize));
            p2.push(get(bi as usize));
            k += 1;
            si += 1;
        }
    }
    (p1, p2)
}

// ---------------------------------------------------------------------------
// Duration routine (seg8:0x0000) and cursor/step routine (seg8:0x04a0)

pub struct EmitCtx<'a> {
    pub t: &'a Seg8Tables,
    pub phone: Vec<u8>,
    pub cd: ClassData,
    pub p1: Vec<i32>,
    pub p2: Vec<i32>,
    pub speed: i32,
    pub b7dc: usize,
    pub b7d0: usize,
    pub b7d2: i32,
    pub b7d4: i32,
    pub b7d6: i32,
    pub c5418: u8,
    pub c5419: u8,
    pub prev: u8,  // 65b1
    pub prev2: u8, // 65b2
    pub nextc: u8, // 65b3
    pub nextm: u8, // 65b4
    pub records: Vec<Record>,
    pub rec_durations: Vec<i32>, // base durations before scaling (for patch)
    pub pending_extra: Vec<i32>, // additive scaled-duration patches per record slot
}

impl<'a> EmitCtx<'a> {
    fn ph(&self, i: usize) -> u8 {
        self.phone.get(i).copied().unwrap_or(0)
    }
    fn rec_patch(&mut self, rec: i32, delta: i32) { /* handled after scaling via pending */
    }

    /// 0x0000: compute duration b7d2 for phone index si.
    fn calc_duration(&mut self, si: usize) {
        let phone = self.phone.clone();
        let get = |i: usize| -> u8 { phone.get(i).copied().unwrap_or(0) };
        self.b7d2 = 0;
        let c = get(si);
        if VOWEL_SET.contains(&c) {
            let idx = match c {
                0xe0 | 0xfa => 0usize,
                0xe8 | 0xf3 | 0xfb | 0xfc => 1,
                0xee | 0xfd => 2,
                _ => 0,
            };
            let a = self.t.vowel_dur_a.get(idx).copied().unwrap_or(0);
            let b = self.t.vowel_dur_b.get(idx).copied().unwrap_or(0);
            let cls = self.cd.classes.get(self.b7d0).copied().unwrap_or(0);
            let val = match cls {
                1 => a,
                2 => a * 3 / 2,
                3 => a * 2,
                4 => {
                    let mut di: i32 = self.b7dc as i32 - 2;
                    let plen = phone.len() as i32;
                    loop {
                        di += 1;
                        if di < 0 || di + 2 >= plen {
                            break;
                        }
                        if phone[(di + 2) as usize] == b'#' {
                            break;
                        }
                    }
                    let mut cnt = 0i32;
                    while di >= 0 && di < plen && phone[di as usize] != b' ' {
                        if is_vowel_set(phone[di as usize]) {
                            cnt += 1;
                        }
                        di -= 1;
                    }
                    if cnt > 6 {
                        cnt = 6;
                    }
                    if self.b7d4 > 4 {
                        self.b7d4 = 4;
                    }
                    let ti = idx * 24 + (cnt as usize) * 4 + (self.b7d4.max(0) as usize);
                    self.t
                        .vowel_dur_table
                        .get(ti.saturating_sub(5))
                        .copied()
                        .unwrap_or(0)
                }
                _ => a,
            };
            self.b7d2 = val;
            // 0x1a2 adjustments
            let n1 = get(si + 1);
            let mut di = if is_prosody(n1) || n1 == b'1' || n1 == b'2' {
                2usize
            } else {
                1usize
            };
            if get(si + di) == b' ' && get(si + di + 1) != b'#' {
                di += 1;
            }
            if get(si + di) == b'(' && get(si + di + 1) == b'\'' {
                di += 2;
            }
            let mut p12 = if si >= 1 && get(si - 1) == b' ' {
                2usize
            } else {
                1usize
            };
            let bx = si.saturating_sub(p12);
            if bx >= 1 && get(bx - 1) == b'(' && get(bx) == b'\'' {
                p12 += 2;
            }
            let bx2 = si.saturating_sub(p12);
            let cprev = get(bx2);
            if is_prosody(cprev) || cprev == b'2' {
                p12 += 1;
            }
            let cnext = get(si + di);
            let cprev2 = get(si.saturating_sub(p12));
            if is_vowel_set(cnext) || is_vowel_set(cprev2) {
                self.b7d2 = self.b7d2 * 12 / 10;
            }
            if get(si + di) == b' ' && get(si + di + 1) == b'#' {
                self.b7d2 += 0x50;
            }
            self.b7d0 += 1;
        } else {
            if c == 0xf0 {
                let mut off = if get(si + 1) == b'\'' || get(si + 1) == b'"' {
                    2usize
                } else {
                    1usize
                };
                if get(si + off) == b' ' {
                    off += 1;
                }
                let cprev = self.prev;
                if is_vowel_set(cprev) && is_vowel_set(get(si + off)) {
                    // add 30 to previous and next-slot record durations
                    self.patch_duration_next(self.records.len(), 30);
                }
            }
            self.b7d2 = 100;
            let bp14 = if self.c5419 == b' ' { 1usize } else { 2usize };
            let mut bp14 = bp14;
            if bp14 == 2 && get(si) == get(si + 2) {
                bp14 = 1;
            }
            if self.t.set_sonorant.contains(&c) {
                self.b7d2 = 100;
            }
            if self.c5419 == b'"' || self.c5419 == b'^' {
                self.b7d2 = 130;
            }
            if self.t.set_stop.contains(&c) {
                let ch = get(si + bp14);
                if ch == b' ' && get(si + bp14 + 1) == b'#' {
                    self.b7d2 = 100;
                } else if self.t.set_stop.contains(&ch) {
                    self.b7d2 = self.b7d2 * 6 / 10;
                } else if self.b7d2 == 100 {
                    self.b7d2 = 80;
                }
            }
            if self.t.set_voiced.contains(&c) {
                let ch = get(si + bp14);
                if ch == b' ' && get(si + bp14 + 1) == b'#' {
                    self.b7d2 = 100;
                } else if self.t.set_voiced.contains(&ch) || self.t.set_sonorant.contains(&ch) {
                    self.b7d2 = self.b7d2 * 6 / 10;
                } else if self.b7d2 == 100 {
                    self.b7d2 = 80;
                }
            }
        }
    }
    fn patch_duration_next(&mut self, n: usize, delta: i32) {
        // original adds delta to previous record (n-1) and future slot (n+1)
        if n >= 1 && n - 1 < self.records.len() {
            self.records[n - 1].a += delta;
        }
        let slot = n + 1;
        if self.pending_extra.len() <= slot {
            self.pending_extra.resize(slot + 1, 0);
        }
        self.pending_extra[slot] += delta;
    }

    /// 0x04a0: advance to next phone and prepare context/duration.
    fn step(&mut self) {
        self.prev = self.c5418;
        self.prev2 = self.c5419;
        self.c5418 = b' ';
        self.c5419 = b' ';
        loop {
            let c = self.ph(self.b7dc);
            if SKIP.contains(&c) {
                self.b7dc += 1;
            } else {
                break;
            }
        }
        let cur = self.ph(self.b7dc);
        self.c5418 = cur;
        self.b7dc += 1;
        let mut di = 0usize;
        if cur == 0xfc && is_vowel_set(self.ph(self.b7dc)) && !is_prosody(self.ph(self.b7dc + 1)) {
            self.calc_duration(self.b7dc - 1);
            let mut keep = self.b7d2;
            let vowel = self.ph(self.b7dc);
            match vowel {
                0xe8 => {
                    // и
                    self.c5418 = 0xe8;
                    self.c5419 = 0x2b;
                    keep += 0x1e;
                }
                0xf3 => {
                    // у
                    if self.ph(self.b7dc + 1) == b'2' {
                        self.c5419 = b'+';
                    } else {
                        self.c5419 = b'2';
                    }
                    self.c5418 = self.ph(self.b7dc);
                    di = 1;
                }
                0xfa => {
                    // ъ
                    self.c5418 = 0xe0;
                    di = 0;
                }
                0xfc => {
                    // ь
                    self.c5418 = 0xe8;
                }
                _ => {
                    self.c5418 = self.ph(self.b7dc);
                    self.c5419 = b'+';
                }
            }
            self.calc_duration(self.b7dc);
            self.b7d2 += keep;
            self.b7dc += 1 + di;
            if self.ph(self.b7dc + di) == b' ' && self.ph(self.b7dc + di + 1) == b'#' {
                self.nextc = b'#';
            }
        } else if cur == b'(' && self.ph(self.b7dc) == b'\'' {
            let mut keep = 0x1e;
            di = 0;
            let ch = self.ph(self.b7dc + 1);
            match ch {
                0xe0 => {
                    if self.ph(self.b7dc + 2) == b' ' && self.ph(self.b7dc + 3) == b'#' {
                        self.c5418 = 0xe0;
                        self.c5419 = b' ';
                    } else {
                        self.c5418 = 0xfd;
                        self.c5419 = b'+';
                    }
                }
                0xf3 => {
                    if self.ph(self.b7dc + 2) == b'2' {
                        self.c5419 = b'+';
                    } else {
                        self.c5419 = b'2';
                    }
                    self.c5418 = ch;
                    di = 1;
                }
                0xfc => {
                    self.c5418 = 0xfd;
                    self.c5419 = b' ';
                }
                _ => {
                    self.c5418 = 0xfd;
                    self.c5419 = b'+';
                }
            }
            self.prev2 = b'\'';
            self.calc_duration(self.b7dc + 1);
            self.b7d2 += keep;
            self.b7dc += 2 + di;
            if self.ph(self.b7dc) == b' ' && self.ph(self.b7dc + 1) == b'#' {
                self.nextc = b'#';
            }
        } else {
            let idx = self.b7dc - 1;
            let nxt = self.ph(self.b7dc);
            if SKIP.contains(&nxt) || is_prosody(nxt) {
                self.c5419 = nxt;
                self.b7dc += 1;
            }
            self.calc_duration(idx);
        }
        if self.ph(self.b7dc) == b' ' {
            self.b7dc += 1;
        }
        let si = self.b7dc;
        self.nextc = self.ph(si);
        let si1 = si + 1;
        self.nextm = b' ';
        if self.nextc != b'#' {
            let ch = self.ph(si1);
            if SKIP.contains(&ch) || is_prosody(ch) {
                self.nextm = ch;
            }
        } else {
            if is_vowel_set(self.prev) && self.c5418 == 0xe8 {
                self.b7d2 += 0x1e;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// seg8:0x3801 unit-ID assembly and record emission

fn alpha_idx(c: u8) -> i32 {
    ALPHABET
        .iter()
        .position(|&x| x == c)
        .map(|i| i as i32)
        .unwrap_or(-1)
}
fn unit_digits(ctx: &EmitCtx, si: usize) -> ([u8; 6], u8, u8) {
    let mut d = [b'0'; 6];
    let cur = ctx.c5418;
    let prev = ctx.prev;
    let prev2 = ctx.prev2;
    let nextc = ctx.nextc;
    if VOWEL_SET.contains(&cur) {
        let v = VOWEL_SET.iter().position(|&x| x == cur).unwrap_or(0) as u8;
        d[0] = if is_prosody(ctx.c5419) { b'8' } else { b'9' };
        d[1] = if ctx.c5419 == b'1' { b'9' } else { b'1' + v };
        let cond_prev = prev == 0xfa || prev == 0xfc || (prev == 0xf3 && prev2 == b'1');
        if cond_prev && nextc != b'#' && !(cur == 0xf3 && ctx.c5419 == b'2') {
            d[0] = b'8';
        }
    } else {
        let soft = ctx.c5419 == b'\'' || ctx.c5419 == b'"';
        let map_soft: &[(u8, u8, u8)] = &[
            (0xe1, b'0', b'4'),
            (0xe2, b'5', b'6'),
            (0xe3, b'0', b'6'),
            (0xe4, b'0', b'5'),
            (0xe6, b'3', b'6'),
            (0xe7, b'3', b'2'),
            (0xe9, b'7', b'1'),
            (0xea, b'1', b'6'),
            (0xeb, b'5', b'7'),
            (0xec, b'4', b'3'),
            (0xed, b'4', b'4'),
            (0xef, b'1', b'4'),
            (0xf0, b'6', b'2'),
            (0xf1, b'3', b'1'),
            (0xf2, b'1', b'5'),
            (0xf4, b'3', b'5'),
            (0xf5, b'5', b'5'),
            (0xf7, b'3', b'4'),
            (0xf9, b'3', b'3'),
            (b'!', b'3', b'7'),
        ];
        let map_hard: &[(u8, u8, u8)] = &[
            (0xe1, b'0', b'1'),
            (0xe2, b'5', b'1'),
            (0xe3, b'0', b'3'),
            (0xe4, b'0', b'2'),
            (0xe6, b'2', b'4'),
            (0xe7, b'2', b'2'),
            (0xea, b'1', b'3'),
            (0xeb, b'5', b'2'),
            (0xec, b'4', b'1'),
            (0xed, b'4', b'2'),
            (0xef, b'1', b'1'),
            (0xf0, b'6', b'1'),
            (0xf1, b'2', b'1'),
            (0xf2, b'1', b'2'),
            (0xf4, b'2', b'6'),
            (0xf5, b'5', b'4'),
            (0xf6, b'2', b'5'),
            (0xf8, b'2', b'3'),
            (b'h', b'5', b'3'),
            (b'z', b'2', b'7'),
        ];
        let map = if soft { map_soft } else { map_hard };
        if let Some(&(_, x, y)) = map.iter().find(|&&(c, _, _)| c == cur) {
            d[0] = x;
            d[1] = y;
        }
    }
    let mut prev_idx = alpha_idx(prev);
    // first dispatch on d0
    match d[0] {
        b'2' | b'3' => d[3] = if prev == b'#' { b'3' } else { b'1' },
        b'5' => {
            d[3] = b'1';
            if prev_idx == 0x13 || prev_idx == 0x14 {
                d[3] = b'2';
            }
            if prev_idx == 0xf && prev2 != b'\'' && cur == 0xf5 {
                d[3] = b'2';
            }
            if prev == b'#' {
                d[3] = b'3';
            }
            if prev == 0xe8 || prev == 0xfb {
                d[3] = b'4';
            } else if prev == 0xfc && !is_prosody(prev2) {
                d[3] = b'4';
            } else if prev == 0xfd && is_prosody(prev2) {
                d[3] = b'4';
            }
        }
        b'6' => {
            d[3] = b'1';
            if prev_idx == 0x13 || prev_idx == 0x14 {
                d[3] = b'2';
            }
            if ((prev_idx >= 0xe && prev_idx <= 0x12) || prev_idx == 0x1a) && prev2 != b'\'' {
                d[3] = b'2';
            }
            if prev_idx == 0x1c {
                d[3] = b'3';
            }
            if (prev_idx >= 0xb && prev_idx <= 0xd) || (prev_idx == 0xa && is_prosody(prev2)) {
                d[3] = b'4';
            }
            if prev2 == b'\'' || prev2 == b'"' {
                d[3] = b'4';
            }
        }
        b'7' => {
            d[3] = b'1';
            if prev_idx == 0x13 || prev_idx == 0x14 {
                d[3] = b'2';
            }
            if prev == b'#' {
                d[3] = b'3';
            }
            if prev2 == b'\'' || prev2 == b'"' || matches!(prev, 0xe8 | 0xfb | 0xfc | 0xfa | 0xfd) {
                d[3] = b'4';
            }
        }
        b'8' | b'9' => {
            d[2] = b'1';
            if prev2 == b'\'' || prev2 == b'"' {
                d[3] = b'6';
                if prev_idx == 0x19 {
                    d[3] = b'7';
                }
                if prev_idx == 0x1a {
                    d[3] = b'9';
                }
                prev_idx = 0;
            } else {
                if prev_idx == 0x1c {
                    d[3] = b'8';
                }
                if prev_idx == 0x19 {
                    d[3] = b'3';
                }
                if prev_idx == 0x1a {
                    d[3] = b'4';
                }
                if prev_idx == 0x1b || prev_idx == 6 || prev_idx == 7 {
                    d[3] = b'5';
                }
                if (prev_idx >= 0 && prev_idx <= 5) || prev_idx == 8 {
                    d[3] = b'0';
                }
                if prev_idx >= 9 && prev_idx <= 13 {
                    d[3] = b'6';
                }
                if prev_idx >= 14 && prev_idx <= 20 {
                    d[3] = b'1';
                }
                if prev_idx >= 21 && prev_idx <= 24 {
                    d[3] = if cur == 0xf3 { b'1' } else { b'0' };
                }
            }
        }
        _ => d[3] = b'0',
    }
    // 3e7e post-adjust
    let cur_idx = alpha_idx(cur);
    if (cur == 0xee || cur == 0xfd) && !is_prosody(ctx.c5419) {
        match d[3] {
            b'2' | b'3' | b'5' | b'8' => d[3] = b'0',
            b'4' => d[3] = b'1',
            b'7' | b'9' => d[3] = b'6',
            _ => {}
        }
    }
    if (cur_idx == 0xb || cur_idx == 0xc) && prev_idx >= 0xb && prev_idx <= 0xd {
        d[3] = b'6';
    }
    if (cur_idx == 0x13 || cur_idx == 0x14) && prev_idx >= 8 && prev_idx <= 0xa {
        d[3] = b'1';
    }
    let next_idx = alpha_idx(nextc);
    let pf = d[0];
    let pg = d[1];
    let mut bp_d = 0u8;
    let mut bp_e = 0u8;
    d[4] = b'0';
    match pf {
        b'0' | b'1' | b'5' => {
            d[5] = b'1';
            if next_idx == 0x13 || next_idx == 0x14 {
                d[5] = b'2';
            }
            if ctx.c5419 == b'\'' || ctx.c5419 == b'"' {
                d[5] = b'4';
            }
            if next_idx == 0x1c {
                d[5] = b'3';
            }
        }
        b'2' => {
            d[5] = b'1';
            if next_idx == 0x13 || next_idx == 0x14 {
                d[5] = b'2';
            }
            if next_idx >= 0x15 && next_idx <= 0x17 {
                let ch = ctx.ph(ctx.b7dc + 1);
                if ch == 0xf3 || ch == 0xee {
                    d[5] = b'2';
                }
            }
            if ctx.c5419 == b'\'' || ctx.c5419 == b'"' {
                d[5] = b'4';
            }
            if next_idx == 0x1c {
                d[5] = b'3';
            }
        }
        b'3' => {
            d[5] = b'1';
            if ctx.c5419 == b'\'' || ctx.c5419 == b'"' {
                d[5] = b'4';
            }
            if next_idx == 0x1c {
                d[5] = b'3';
            }
        }
        b'4' => {
            d[5] = if nextc == b'#' { b'3' } else { b'1' };
        }
        b'6' => {
            d[5] = b'1';
            if next_idx == 0x13 || next_idx == 0x14 {
                d[5] = b'2';
            }
            if ((next_idx >= 0xe && next_idx <= 0x12) || next_idx == 0x1a) && ctx.nextm != b'\'' {
                d[5] = b'2';
            }
            if pg == b'2' {
                d[5] = b'4';
            }
            if next_idx == 0x1c {
                d[5] = b'3';
            }
            bp_d = if VOWEL_SET.contains(&prev) {
                b'n'
            } else {
                b'y'
            };
            if prev == b'#' {
                bp_d = b'y';
            }
            bp_e = if VOWEL_SET.contains(&nextc) {
                b'n'
            } else {
                b'y'
            };
        }
        b'7' => {
            if VOWEL_SET.contains(&nextc) {
                d[5] = b'4';
            } else {
                d[5] = b'1';
            }
            if next_idx == 0x1c {
                d[5] = b'3';
            }
        }
        b'8' | b'9' => {
            d[4] = b'1';
            if ctx.nextm == b'\'' || ctx.nextm == b'"' || next_idx == 0xb || next_idx == 0xc {
                d[5] = b'6';
            } else {
                d[5] = b'0';
                if next_idx == 0x1c {
                    d[5] = b'8';
                }
                if next_idx == 0x1b || next_idx == 6 || next_idx == 7 {
                    d[5] = b'5';
                }
                if (next_idx >= 0 && next_idx <= 5)
                    || (next_idx >= 8 && next_idx <= 10)
                    || next_idx == 13
                    || next_idx == 25
                {
                    d[5] = b'0';
                }
                if (next_idx >= 14 && next_idx <= 20) || next_idx == 26 {
                    d[5] = b'1';
                }
                if next_idx >= 21 && next_idx <= 24 {
                    d[5] = if cur == 0xf3 { b'1' } else { b'0' };
                }
            }
        }
        _ => {
            d[5] = b'1';
        }
    }
    let _ = si;
    (d, bp_d, bp_e)
}

impl<'a> EmitCtx<'a> {
    fn scale(&self, dur: i32) -> i32 {
        (15 - self.speed) * dur / 10
    }
    fn emit_lit(&mut self, unit: &str, dur: i32, p1: i32, p2: i32) {
        let slot = self.records.len();
        let mut scaled = ((15 - self.speed) * dur) / 10;
        if let Some(&add) = self.pending_extra.get(slot) {
            scaled += add;
        }
        self.records.push(Record {
            unit: unit.chars().take(6).collect(),
            a: scaled,
            p1: if p1 > 0 { Some(p1) } else { None },
            p2: if p2 > 0 { Some(p2) } else { None },
        });
    }
    fn emit_buf(&mut self, digits: &[u8; 6], dur: i32, p1: i32, p2: i32) {
        let unit: String = digits.iter().map(|&b| b as char).collect();
        self.emit_lit(&unit, dur, p1, p2);
    }
    fn p1_at(&self, si: usize) -> i32 {
        self.p1.get(si).copied().unwrap_or(0)
    }
    fn p2_at(&self, si: usize) -> i32 {
        self.p2.get(si).copied().unwrap_or(0)
    }
    fn zero_p(&mut self, si: usize) {
        if si < self.p1.len() {
            self.p1[si] = 0;
        }
        if si < self.p2.len() {
            self.p2[si] = 0;
        }
    }
}

trait SpeedBase {
    fn speed_base_for(&self) -> i32;
}
impl SpeedBase for Seg8Tables {
    fn speed_base_for(&self) -> i32 {
        15
    }
}

pub fn generate_records_phone(
    t: &Seg8Tables,
    phone: &[u8],
    sent_override: Option<u8>,
    timbre: i32,
    speed: i32,
) -> Vec<Record> {
    let cd = classify(phone);
    // sentence type from phone suffix if not overridden
    let sent = if let Some(s) = sent_override {
        s
    } else {
        let mut i = 1usize;
        while i < phone.len() && phone[i] != b'#' {
            i += 1;
        }
        i += 1;
        let p = phone.get(i).copied().unwrap_or(0);
        match p {
            b'!' | b'.' | b':' | b';' => b'<',
            b',' | b'-' => {
                if phone.contains(&b'\\') {
                    b'-'
                } else {
                    b'>'
                }
            }
            b'?' => {
                if phone.get(i + 1).copied() == Some(b'1') {
                    b'1'
                } else {
                    b'2'
                }
            }
            b'~' => b'~',
            _ => b'<',
        }
    };
    let b7de = timbre - 11;
    let (av, bv) = pitch_contour(t, phone, &cd, sent, b7de);
    let (p1, p2) = map_pitches(t, phone, &av, &bv);
    let (b7d4_init, b7d6_init) = (cd.b7d4, cd.b7d6);
    let mut ctx = EmitCtx {
        t,
        phone: phone.to_vec(),
        cd,
        p1,
        p2,
        speed,
        b7dc: 0,
        b7d0: 0,
        b7d2: 0,
        b7d4: b7d4_init,
        b7d6: b7d6_init,
        c5418: b' ',
        c5419: b' ',
        prev: b' ',
        prev2: b' ',
        nextc: b' ',
        nextm: b' ',
        records: Vec::new(),
        rec_durations: Vec::new(),
        pending_extra: Vec::new(),
    };
    ctx.step();
    ctx.step();
    let mut si = 0usize;
    while ctx.c5418 != b'#' && si < 0x600 {
        let (d, bp_d, bp_e) = unit_digits(&ctx, si);
        let f = d[0];
        let g = d[1];
        let p1s = ctx.p1_at(si);
        let p2s = ctx.p2_at(si);
        let dur = ctx.b7d2;
        if f == b'0' {
            let unit = if ctx.prev == b'#' { "000300" } else { "000100" };
            ctx.emit_lit(unit, dur, p1s, p2s);
            if ctx.c5418 == 0xe4 && ctx.c5419 == b'\'' && ctx.nextc == 0xed && ctx.nextm == b'\'' {
                ctx.b7d2 = 0x14;
            }
            ctx.zero_p(si);
        }
        if f == b'1' {
            ctx.zero_p(si);
            ctx.emit_lit("100000", dur, 0, 0);
            if ctx.c5418 == 0xf2 && ctx.c5419 == b'\'' && ctx.nextc == 0xed && ctx.nextm == b'\'' {
                ctx.b7d2 = 0x14;
            }
        }
        let zero_cond = (f == b'2' && matches!(g, b'1' | b'3' | b'5' | b'6'))
            || (f == b'3' && g >= b'1' && g <= b'5' && g != b'2')
            || (f == b'5' && (g == b'4' || g == b'5'));
        if zero_cond {
            ctx.zero_p(si);
        }
        if f == b'2' && g == b'5' && ctx.c5419 == b'^' {
            ctx.emit_lit("1000000", 0x50, ctx.p1_at(si), ctx.p2_at(si));
            ctx.b7d2 = 0x50;
        }
        if f == b'3' && g == b'4' && ctx.c5419 == b'"' {
            ctx.emit_lit("1000000", 0x50, ctx.p1_at(si), ctx.p2_at(si));
            ctx.b7d2 = 0x50;
        }
        let mut skip_common = false;
        if f == b'6' {
            if ctx.nextc == b'#' {
                ctx.zero_p(si);
            } else {
                skip_common = true;
                if bp_d == b'y' && bp_e == b'y' {
                    ctx.emit_buf(&d, 100, ctx.p1_at(si), ctx.p1_at(si));
                    ctx.emit_lit(if g == b'1' { "610707" } else { "620707" }, 100, 0, 0);
                    ctx.emit_buf(&d, 100, ctx.p2_at(si), ctx.p2_at(si));
                } else if bp_d == b'y' && bp_e == b'n' {
                    ctx.emit_buf(&d, 100, ctx.p1_at(si), ctx.p2_at(si));
                    ctx.emit_lit(if g == b'1' { "610707" } else { "620707" }, 100, 0, 0);
                } else if bp_d == b'n' && bp_e == b'y' {
                    ctx.emit_lit(if g == b'1' { "610707" } else { "620707" }, 100, 0, 0);
                    ctx.emit_buf(&d, 100, ctx.p1_at(si), ctx.p2_at(si));
                } else {
                    ctx.emit_lit(if g == b'1' { "610707" } else { "620707" }, 100, 0, 0);
                }
            }
        }
        if !skip_common {
            let p1c = ctx.p1_at(si);
            let p2c = ctx.p2_at(si);
            let dc = ctx.b7d2;
            ctx.emit_buf(&d, dc, p1c, p2c);
        }
        si += 1;
        ctx.step();
    }
    ctx.records
}

/// Full seg8 entry: determine sentence type from suffix and generate records.
pub fn generate_records(t: &Seg8Tables, phone: &[u8], timbre: i32, speed: i32) -> Vec<Record> {
    generate_records_phone(t, phone, None, timbre, speed)
}
