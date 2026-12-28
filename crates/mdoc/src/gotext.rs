//! Go 표준 꾸러미(`strings`·`unicode`·`html`·`strconv`)의 글 다루기 가운데 Rust 와 결과가 다르거나 바이트로 해야 하는 것.
//!
//! 원문에서 온 글은 깨진 UTF-8 일 수 있어 `Vec<u8>`·`&[u8]` 로 다룬다. 글자로 볼 때는 Go 처럼 깨진 바이트 하나를 U+FFFD 하나로 읽는다.

use goldmark::util::{decode_char, look_up_entity};

use crate::tables;

pub use diagram::unicode::{is_letter, is_number, trim_space};

/// 글과 바이트를 이어 `Vec<u8>` 로 만든다. 인자는 `AsRef<[u8]>` 다.
macro_rules! cat {
    ($($s:expr),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut v: Vec<u8> = Vec::new();
        $(v.extend_from_slice(AsRef::<[u8]>::as_ref(&$s));)*
        v
    }};
}
pub(crate) use cat;

fn inside(c: char, table: &[(char, char)]) -> bool {
    let i = table.partition_point(|&(_, hi)| hi < c);
    table.get(i).is_some_and(|&(lo, _)| lo <= c)
}

/// 범주 M.
pub fn is_mark(c: char) -> bool {
    inside(c, tables::MARK)
}

/// 범주 Mn.
pub fn is_nonspacing(c: char) -> bool {
    inside(c, tables::NONSPACING)
}

/// 범주 Zs.
pub fn is_space_separator(c: char) -> bool {
    c == ' ' || inside(c, tables::SPACE_SEPARATOR)
}

/// 범주 Lu(`unicode.IsUpper`).
pub fn is_upper(c: char) -> bool {
    c.is_ascii_uppercase() || inside(c, tables::UPPER)
}

/// 문자 체계 Hangul.
pub fn is_hangul(c: char) -> bool {
    inside(c, tables::HANGUL)
}

/// `unicode.ToLower`.
pub fn lower_char(c: char) -> char {
    match c {
        'İ' => 'i',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

/// 글자마다 (자리, 글자, 바이트 수). Go 의 `for i, r := range s` 와 같다.
pub fn runes(s: &[u8]) -> impl Iterator<Item = (usize, char, usize)> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at >= s.len() {
            return None;
        }
        let (c, n) = decode_char(&s[at..]);
        at += n;
        Some((at - n, c, n))
    })
}

/// `utf8.RuneCount`.
pub fn rune_count(s: &[u8]) -> usize {
    runes(s).count()
}

/// `string([]rune(s))` — 깨진 바이트마다 U+FFFD.
pub fn to_string(s: &[u8]) -> String {
    match std::str::from_utf8(s) {
        Ok(s) => s.to_owned(),
        Err(_) => runes(s).map(|(_, c, _)| c).collect(),
    }
}

/// 앞의 `n` 글자를 `string([]rune(s)[:n])` 으로. 글자가 `n` 개를 넘지 않으면 `None` 이다.
pub fn clip_runes(s: &[u8], n: usize) -> Option<String> {
    runes(s).nth(n)?;
    Some(runes(s).take(n).map(|(_, c, _)| c).collect())
}

/// `utf8.DecodeLastRune`. 빈 글이면 (U+FFFD, 0).
pub fn last_rune(s: &[u8]) -> (char, usize) {
    for n in 1..=s.len().min(4) {
        let (c, size) = decode_char(&s[s.len() - n..]);
        if size == n && !(n == 1 && !c.is_ascii()) {
            return (c, n);
        }
    }
    (char::REPLACEMENT_CHARACTER, s.len().min(1))
}

/// `strings.ToLower`. 깨진 바이트가 ASCII 밖의 글과 함께 있으므로 U+FFFD 로 바뀐다.
pub fn to_lower(s: &[u8]) -> Vec<u8> {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    runes(s).map(|(_, c, _)| lower_char(c)).collect::<String>().into_bytes()
}

/// `strings.EqualFold(s, t)` — `t` 는 ASCII 다.
pub fn equal_fold(s: &[u8], t: &str) -> bool {
    std::str::from_utf8(s).is_ok_and(|s| diagram::unicode::equal_fold(s, t))
}

/// `strings.Fields`.
pub fn fields(s: &[u8]) -> Vec<&[u8]> {
    fields_func(s, char::is_whitespace)
}

/// `strings.FieldsFunc`.
pub fn fields_func(s: &[u8], sep: impl Fn(char) -> bool) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c, _) in runes(s) {
        if sep(c) {
            if let Some(from) = start.take() {
                out.push(&s[from..i]);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(from) = start {
        out.push(&s[from..]);
    }
    out
}

/// `strings.TrimLeftFunc(s, unicode.IsSpace)`.
pub fn trim_left_space(s: &[u8]) -> &[u8] {
    let at = runes(s).find(|(_, c, _)| !c.is_whitespace()).map_or(s.len(), |(i, ..)| i);
    &s[at..]
}

/// `strings.TrimRight(s, set)` — `set` 은 ASCII 다.
pub fn trim_right<'a>(s: &'a [u8], set: &[u8]) -> &'a [u8] {
    let n = s.iter().rposition(|c| !set.contains(c)).map_or(0, |i| i + 1);
    &s[..n]
}

/// `strings.TrimLeft(s, set)` — `set` 은 ASCII 다.
pub fn trim_left<'a>(s: &'a [u8], set: &[u8]) -> &'a [u8] {
    let n = s.iter().position(|c| !set.contains(c)).unwrap_or(s.len());
    &s[n..]
}

/// `strings.Trim(s, set)` — `set` 은 ASCII 다.
pub fn trim<'a>(s: &'a [u8], set: &[u8]) -> &'a [u8] {
    trim_left(trim_right(s, set), set)
}

/// `strings.IndexByte`.
pub fn index_byte(s: &[u8], c: u8) -> Option<usize> {
    memchr::memchr(c, s)
}

/// `strings.Index`.
pub fn index(s: &[u8], sub: impl AsRef<[u8]>) -> Option<usize> {
    memchr::memmem::find(s, sub.as_ref())
}

pub fn contains(s: &[u8], sub: impl AsRef<[u8]>) -> bool {
    index(s, sub).is_some()
}

/// `strings.Count` — `sub` 는 비어 있지 않다.
pub fn count(s: &[u8], sub: impl AsRef<[u8]>) -> usize {
    memchr::memmem::find_iter(s, sub.as_ref()).count()
}

/// `strings.Cut`.
pub fn cut<'a>(s: &'a [u8], sep: &str) -> Option<(&'a [u8], &'a [u8])> {
    index(s, sep).map(|i| (&s[..i], &s[i + sep.len()..]))
}

/// `strings.ReplaceAll` — `from` 은 비어 있지 않다.
pub fn replace_all(s: &[u8], from: &str, to: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut done = 0;
    for i in memchr::memmem::find_iter(s, from.as_bytes()) {
        out.extend_from_slice(&s[done..i]);
        out.extend_from_slice(to.as_bytes());
        done = i + from.len();
    }
    out.extend_from_slice(&s[done..]);
    out
}

/// `%q`(`strconv.Quote`). 깨진 바이트는 `\xNN` 이다.
pub fn quote(s: &[u8]) -> String {
    let mut out = String::from("\"");
    for part in s.utf8_chunks() {
        let q = diagram::unicode::go_quote(part.valid());
        out.push_str(&q[1..q.len() - 1]);
        for b in part.invalid() {
            out.push_str(&format!("\\x{b:02x}"));
        }
    }
    out.push('"');
    out
}

/// `strconv.Atoi`.
pub fn atoi(s: &[u8]) -> Option<i64> {
    let digits = match s {
        [b'+' | b'-', rest @ ..] => rest,
        _ => s,
    };
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(s).ok()?.parse().ok()
}

// ---- html

/// 0x80~0x9F 를 Windows-1252 로 읽은 글자.
const WINDOWS_1252: [char; 32] = [
    '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2C6}', '\u{2030}',
    '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
    '\u{2022}', '\u{2013}', '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}', '\u{178}',
];

/// `html.UnescapeString`. goldmark 의 엔티티 풀기와 달리 끝의 `;` 가 없어도 푸는 이름이 있다.
pub fn unescape_html(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = index_byte(rest, b'&') {
        out.extend_from_slice(&rest[..i]);
        rest = &rest[i..];
        let n = unescape_entity(&mut out, rest);
        rest = &rest[n..];
    }
    out.extend_from_slice(rest);
    out
}

/// `&` 로 시작하는 글의 머리를 풀어 `out` 에 적고, 읽은 바이트 수를 낸다.
fn unescape_entity(out: &mut Vec<u8>, s: &[u8]) -> usize {
    let plain = |out: &mut Vec<u8>, n: usize| {
        out.extend_from_slice(&s[..n]);
        n
    };
    if s.get(1) == Some(&b'#') {
        if s.len() <= 3 {
            return plain(out, 1);
        }
        let hex = matches!(s[2], b'x' | b'X');
        let from = if hex { 3 } else { 2 };
        let radix: u8 = if hex { 16 } else { 10 };
        let mut i = from;
        let mut x: i32 = 0; // Go 의 rune 처럼 넘치면 돈다
        while let Some(d) = s.get(i).and_then(|&c| (c as char).to_digit(u32::from(radix))) {
            x = x.wrapping_mul(i32::from(radix)).wrapping_add(d as i32);
            i += 1;
        }
        if s.get(i) == Some(&b';') {
            i += 1;
        }
        // Go 는 읽은 자리가 4 바이트가 안 되면 숫자가 없는 것으로 본다. `&#x;` 는 넘어가 U+FFFD 가 되고, `&#1` 뒤 글이 있는 한 자리 수는 풀지 않는다
        if i <= 3 {
            return plain(out, 1);
        }
        let c = match x {
            0x80..=0x9F => WINDOWS_1252[(x - 0x80) as usize],
            0 => char::REPLACEMENT_CHARACTER,
            _ => u32::try_from(x).ok().and_then(char::from_u32).unwrap_or(char::REPLACEMENT_CHARACTER),
        };
        out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        return i;
    }
    let n = s[1..].iter().take_while(|c| c.is_ascii_alphanumeric()).count();
    let name = &s[1..1 + n];
    if s.get(1 + n) == Some(&b';')
        && let Some(v) = look_up_entity(name)
    {
        out.extend_from_slice(v.as_bytes());
        return n + 2;
    }
    let bare = |name: &[u8]| tables::BARE_ENTITY.binary_search_by(|e| e.as_bytes().cmp(name)).is_ok();
    // 이름 전체, 그다음 6글자부터 2글자까지의 머리
    let whole = (s.get(1 + n) != Some(&b';') && bare(name)).then_some(n);
    let longest = if s.get(1 + n) == Some(&b';') { n } else { n.saturating_sub(1) };
    if let Some(k) = whole.or_else(|| (2..=longest.min(6)).rev().find(|&k| bare(&name[..k]))) {
        out.extend_from_slice(look_up_entity(&name[..k]).unwrap_or_default().as_bytes());
        return k + 1;
    }
    plain(out, if s.get(1 + n) == Some(&b';') { n + 2 } else { n + 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_that_are_not_utf8() {
        assert_eq!(to_lower("가\u{130}K".as_bytes()), "가ik".as_bytes());
        assert_eq!(to_lower(b"A\xff"), "a\u{fffd}".as_bytes());
        assert_eq!(last_rune("a가".as_bytes()), ('가', 3));
        assert_eq!(last_rune(b"\xb0\x80"), ('\u{fffd}', 1));
        assert_eq!(last_rune("\u{fffd}".as_bytes()), ('\u{fffd}', 3));
        assert_eq!(quote(b"a\xff\"\n"), r#""a\xff\"\n""#);
        assert_eq!(fields("\u{3000}a \u{85}b\x0b".as_bytes()), [b"a", b"b"]);
        assert_eq!(clip_runes("가나다".as_bytes(), 3), None);
        assert_eq!(clip_runes(b"\xff\xffa", 2).as_deref(), Some("\u{fffd}\u{fffd}"));
    }

    /// 기대값은 Go 1.27 의 `html.UnescapeString` 이 낸 것이다.
    #[test]
    fn html_entities() {
        for (s, want) in [
            ("a &amp; b", "a & b"),
            ("&ampx=1", "&x=1"),
            ("&amp", "&"),
            ("&notit;", "¬it;"),
            ("&notin;", "∉"),
            ("&#1;x", "\u{1}x"),
            ("&#1x", "&#1x"),
            ("&#12", "\u{c}"),
            ("&#x;", "\u{fffd}"),
            ("&#x80;", "€"),
            ("&#1114112;", "\u{fffd}"),
            ("&nope;&", "&nope;&"),
            ("&fjlig;", "fj"),
            ("&#", "&#"),
        ] {
            assert_eq!(String::from_utf8(unescape_html(s.as_bytes())).unwrap(), want, "{s}");
        }
    }
}
