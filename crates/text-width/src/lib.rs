//! 글자 너비(터미널 칸 수). Go 판이 쓰는 `go-runewidth` v0.0.19 의 `Condition{EastAsianWidth: false}` 와 같은 값을 낸다.
//! 글자 묶음(grapheme)은 그 모듈이 쓰는 `uax29` v2.6.0 의 규칙과 표다(Unicode 17.0.0).

mod tables;

use std::cmp::Ordering;

use tables::*;

fn inside(r: u32, t: &[(u32, u32)]) -> bool {
    t.binary_search_by(|&(a, b)| range_cmp(r, a, b)).is_ok()
}

fn range_cmp(r: u32, a: u32, b: u32) -> Ordering {
    if b < r {
        Ordering::Less
    } else if a > r {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// 보이지 않는 글자(go-runewidth 의 `nonprint` 가운데 U+0300 부터).
const NONPRINT: [(u32, u32); 8] = [
    (0x070F, 0x070F),
    (0x180B, 0x180E),
    (0x200B, 0x200F),
    (0x2028, 0x202E),
    (0x206A, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0xFFFE, 0xFFFF),
];

/// 글자 하나의 칸 수(0·1·2).
pub fn char_width(c: char) -> usize {
    let r = c as u32;
    match r {
        0..0x20 | 0x7F..=0x9F | 0xAD => 0,
        0x20..0x300 => 1,
        _ if inside(r, &NARROW) => 1,
        _ if inside(r, &NONPRINT) || inside(r, &COMBINING) => 0,
        _ if inside(r, &DOUBLEWIDTH) => 2,
        _ => 1,
    }
}

/// 글의 칸 수 — 글자 묶음마다 너비가 0 이 아닌 첫 글자의 너비를 더한다.
pub fn str_width(s: &str) -> usize {
    graphemes(s).map(|g| g.chars().map(char_width).find(|&w| w > 0).unwrap_or(0)).sum()
}

/// 글자 묶음(UAX #29)으로 나눈다.
pub fn graphemes(s: &str) -> impl Iterator<Item = &str> {
    let mut rest = s;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let (g, r) = rest.split_at(cluster(rest));
        rest = r;
        Some(g)
    })
}

fn property(c: char) -> u32 {
    let r = c as u32;
    GRAPHEME.binary_search_by(|&(a, b, _)| range_cmp(r, a, b)).map_or(0, |i| GRAPHEME[i].2)
}

/// 인도 문자 자음 묶음(GB9c)의 상태.
#[derive(Clone, Copy, PartialEq)]
enum Incb {
    None,
    Consonant,
    Linker,
}

/// 비지 않은 `s` 의 첫 글자 묶음의 바이트 수.
fn cluster(s: &str) -> usize {
    let mut it = s.char_indices();
    let Some((_, first)) = it.next() else { return 0 };
    let mut current = property(first);
    let (mut last_base, mut last_last_base) = (0, 0); // Extend 를 뺀 앞 글자·그 앞 글자
    let mut flags = 0;
    let mut incb = Incb::None;
    for (pos, c) in it {
        let last = current;
        let is = |p: u32, m: u32| p & m != 0;
        if !is(last, EXTEND) {
            (last_last_base, last_base) = (last_base, last);
        }
        incb = if is(last, INCB_CONSONANT) {
            if incb == Incb::Linker { incb } else { Incb::Consonant }
        } else if is(last, INCB_LINKER) {
            if incb == Incb::None { incb } else { Incb::Linker }
        } else if is(last, INCB_EXTEND) {
            incb
        } else {
            Incb::None
        };
        current = property(c);
        if is(current, LF) && is(last, CR) {
            continue; // GB3
        }
        if is(current | last, CONTROL | CR | LF) {
            return pos; // GB4·GB5
        }
        if is(current, L | V | LV | LVT) && is(last, L) // GB6
            || is(current, V | T) && is(last, LV | V) // GB7
            || is(current, T) && is(last, LVT | T) // GB8
            || is(current, EXTEND | ZWJ | SPACING_MARK) // GB9·GB9a
            || is(last, PREPEND)
        // GB9b
        {
            continue;
        }
        if incb == Incb::Linker && is(current, INCB_CONSONANT) {
            incb = Incb::Consonant;
            continue; // GB9c
        }
        if is(current, EXTENDED_PICTOGRAPHIC) && is(last, ZWJ) && is(last_last_base, EXTENDED_PICTOGRAPHIC) {
            continue; // GB11
        }
        if is(current & last, REGIONAL_INDICATOR) {
            flags += 1;
            if flags % 2 == 1 {
                continue; // GB12·GB13
            }
        }
        return pos;
    }
    s.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// go-runewidth 의 `runewidth_test.go`(EastAsianWidth 거짓) 가운데 mdoc 이 쓰는 두 함수의 예.
    #[test]
    fn known_widths() {
        for (s, w) in [
            ("", 0),
            ("■㈱の世界①", 10),
            ("スター☆", 7),
            ("つのだ☆HIRO", 11),
            ("한글 abc", 8),
            ("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", 2),
            ("\u{1F1F0}\u{1F1F7}", 1),
            ("e\u{301}", 1),
            ("\r\n", 0),
            ("a\tb", 2),
        ] {
            assert_eq!(str_width(s), w, "{s:?}");
        }
    }

    /// 모든 글자의 너비를 차례로 이은 바이트의 FNV-1a — 값은 go-runewidth v0.0.19 의 `RuneWidth` 로 잰 것이다.
    #[test]
    fn every_char() {
        let h =
            ('\0'..=char::MAX).fold(0xcbf2_9ce4_8422_2325u64, |h, c| (h ^ char_width(c) as u64).wrapping_mul(0x0100_0000_01b3));
        assert_eq!(h, 0x4aa8_e472_566e_95ea);
    }

    #[test]
    fn clusters() {
        let split = |s| graphemes(s).map(|g: &str| g.chars().count()).collect::<Vec<_>>();
        assert_eq!(split("\u{1F1F0}\u{1F1F7}\u{1F1F0}\u{1F1F7}\u{1F1F0}"), [2, 2, 1]);
        assert_eq!(split("\r\n\n가\u{1112}\u{1161}\u{11AB}"), [2, 1, 1, 3]);
        assert_eq!(split("\u{915}\u{94D}\u{937}a"), [3, 1]);
    }

    /// 표는 자리 차례이고 겹치지 않는다(이분 탐색의 조건).
    #[test]
    fn tables_sorted() {
        for t in [&COMBINING[..], &DOUBLEWIDTH, &NARROW, &NONPRINT] {
            assert!(t.iter().all(|x| x.0 <= x.1) && t.windows(2).all(|w| w[0].1 < w[1].0));
        }
        assert!(GRAPHEME.windows(2).all(|w| w[0].1 < w[1].0));
    }
}
