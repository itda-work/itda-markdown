//! 바이트·글자 도우미. goldmark `util/util.go` 를 옮겼다. 글은 UTF-8 이 아닐 수 있어 모두 `&[u8]` 다.

mod tables;

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::bytes::Regex;

pub(crate) fn index_byte(b: &[u8], c: u8) -> Option<usize> {
    memchr::memchr(c, b)
}

pub(crate) fn find(b: &[u8], needle: &[u8]) -> Option<usize> {
    memchr::memmem::find(b, needle)
}

// ---- 글자 종류

/// ASCII 문장부호.
pub fn is_punct(c: u8) -> bool {
    c.is_ascii_punctuation()
}

/// 공백 바이트: 스페이스·탭·줄바꿈·CR. 세로 탭과 폼 피드는 아니다.
pub fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

pub fn is_numeric(c: u8) -> bool {
    c.is_ascii_digit()
}

pub fn is_hex_decimal(c: u8) -> bool {
    c.is_ascii_hexdigit()
}

pub fn is_alpha_numeric(c: u8) -> bool {
    c.is_ascii_alphanumeric()
}

fn in_ranges(table: &[(u32, u32)], c: char) -> bool {
    let c = c as u32;
    let i = table.partition_point(|r| r.1 < c);
    table.get(i).is_some_and(|r| r.0 <= c)
}

/// 유니코드 문장부호나 기호. 표는 Go 의 유니코드 판을 따른다.
pub fn is_punct_char(c: char) -> bool {
    if c.is_ascii() { is_punct(c as u8) } else { in_ranges(&tables::PUNCT_OR_SYMBOL, c) }
}

/// 유니코드 공백.
pub fn is_space_char(c: char) -> bool {
    in_ranges(&tables::SPACE, c)
}

pub fn is_blank(b: &[u8]) -> bool {
    b[leading_spaces(b)..].iter().all(|&c| is_space(c))
}

/// 앞의 ` ` 수. 깊이 들여쓴 줄은 열린 블록마다 다시 보므로 여러 바이트씩 견준다.
fn leading_spaces(b: &[u8]) -> usize {
    const STEP: usize = 16;
    let n = b.as_chunks::<STEP>().0.iter().take_while(|c| **c == [b' '; STEP]).count() * STEP;
    n + b[n..].iter().take_while(|&&c| c == b' ').count()
}

/// 첫 바이트로 본 UTF-8 길이. 첫 바이트가 될 수 없으면 99.
pub fn utf8_len(c: u8) -> usize {
    tables::UTF8_LEN[c as usize] as usize
}

pub(crate) fn is_char_start(c: u8) -> bool {
    c & 0xc0 != 0x80
}

/// 앞 글자 하나. Go 의 `utf8.DecodeRune` 처럼 잘못된 바이트는 (U+FFFD, 1), 빈 글은 (U+FFFD, 0)이다.
pub fn decode_char(b: &[u8]) -> (char, usize) {
    const BAD: char = char::REPLACEMENT_CHARACTER;
    let Some(&first) = b.first() else { return (BAD, 0) };
    if first.is_ascii() {
        return (first as char, 1);
    }
    let n = utf8_len(first);
    if n > 4 || n > b.len() {
        return (BAD, 1);
    }
    match std::str::from_utf8(&b[..n]) {
        Ok(s) => (s.chars().next().unwrap_or(BAD), n),
        Err(_) => (BAD, 1),
    }
}

/// `pos` 의 바이트가 든 글자(`ToRune`).
pub fn char_at(b: &[u8], pos: usize) -> char {
    match b[..=pos].iter().rposition(|&c| is_char_start(c)) {
        Some(i) => decode_char(&b[i..]).0,
        None => char::REPLACEMENT_CHARACTER,
    }
}

/// 숫자 참조의 값. 0 과 글자가 아닌 수는 U+FFFD 다.
fn valid_char(v: u32) -> char {
    char::from_u32(v).filter(|&c| c != '\0').unwrap_or(char::REPLACEMENT_CHARACTER)
}

// ---- 너비와 들여쓰기

pub fn tab_width(current: isize) -> isize {
    4 - current % 4
}

/// 앞 공백의 (너비, 바이트 수).
pub fn indent_width(b: &[u8], current: isize) -> (isize, usize) {
    let spaces = leading_spaces(b);
    let mut width = spaces as isize;
    for (i, c) in b.iter().enumerate().skip(spaces) {
        match c {
            b' ' => width += 1,
            b'\t' => width += tab_width(current + width),
            _ => return (width, i),
        }
    }
    (width, b.len())
}

/// 너비 `width` 만큼 들어간 자리의 (바이트 자리, 남는 너비). 그만큼 들어가 있지 않으면 `None`.
pub fn indent_position(b: &[u8], current: isize, width: isize) -> Option<(isize, isize)> {
    indent_position_padding(b, current, 0, width)
}

/// [`indent_position`] 과 같되 `b` 의 앞 `padding` 바이트는 쪼갠 탭이다.
pub fn indent_position_padding(b: &[u8], current: isize, padding: isize, width: isize) -> Option<(isize, isize)> {
    if width == 0 {
        return Some((0, padding));
    }
    let mut w = 0;
    let mut i = 0;
    let mut p = padding;
    if p == 0 && width > 0 {
        w = leading_spaces(&b[..b.len().min(width as usize)]) as isize;
        i = w;
    }
    for &c in &b[i as usize..] {
        if p > 0 {
            p -= 1;
            w += 1;
        } else if c == b'\t' && w < width {
            w += tab_width(current + w);
        } else if c == b' ' && w < width {
            w += 1;
        } else {
            break;
        }
        i += 1;
    }
    (w >= width).then_some((i - padding, w - width))
}

/// 공백이 아닌 첫 자리. 줄이 비었으면 `None`.
pub fn first_non_space_position(b: &[u8]) -> Option<usize> {
    let i = b.iter().position(|c| !matches!(c, b' ' | b'\t'))?;
    (b[i] != b'\n').then_some(i)
}

pub fn trim_left_space_length(b: &[u8]) -> usize {
    b.iter().take_while(|&&c| is_space(c)).count()
}

pub fn trim_right_space_length(b: &[u8]) -> usize {
    b.iter().rev().take_while(|&&c| is_space(c)).count()
}

/// 양끝 공백을 뺀다. 여기서만 세로 탭과 폼 피드도 공백이다(원본과 같다).
pub fn trim_space(b: &[u8]) -> &[u8] {
    let sp = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
    let Some(from) = b.iter().position(|c| !sp(c)) else { return &[] };
    let to = b.iter().rposition(|c| !sp(c)).unwrap_or(from);
    &b[from..=to]
}

/// 여는 글자 바로 뒤의 글에서 닫는 글자의 자리. `\` 로 푼 문장부호는 건너뛰고, 여는 글자가 또 나오면 `None`.
/// goldmark 의 `FindClosure(…, codeSpan=false, allowNesting=false)` 다.
pub fn find_closure(b: &[u8], opener: u8, closer: u8) -> Option<usize> {
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'\\' && i + 1 < b.len() && is_punct(b[i + 1]) {
            i += 2;
            continue;
        }
        if c == closer {
            return Some(i);
        }
        if c == opener {
            return None;
        }
        i += 1;
    }
    None
}

// ---- 글 바꾸기

/// 바뀐 데가 있을 때만 새 글을 만든다(`CopyOnWriteBuffer`).
struct Rewriter<'a> {
    src: &'a [u8],
    out: Vec<u8>,
    /// 여기까지는 `out` 에 옮겼다.
    done: usize,
}

impl<'a> Rewriter<'a> {
    fn new(src: &'a [u8]) -> Self {
        Self { src, out: Vec::new(), done: 0 }
    }

    /// `from..to` 를 `with` 로 바꾼다. 앞에서부터 차례로 부른다. 빈 범위는 바꾼 것으로 보지 않는다.
    fn replace(&mut self, from: usize, to: usize, with: &[u8]) {
        if self.done == 0 {
            self.out.reserve(self.src.len() + 20);
        }
        self.out.extend_from_slice(&self.src[self.done..from]);
        self.out.extend_from_slice(with);
        self.done = to;
    }

    fn finish(mut self) -> Cow<'a, [u8]> {
        if self.done == 0 {
            return Cow::Borrowed(self.src);
        }
        self.out.extend_from_slice(&self.src[self.done..]);
        Cow::Owned(self.out)
    }
}

/// 앞의 변환이 바꾸지 않았으면 빌린 채로 잇는다.
fn chain<'a>(v: Cow<'a, [u8]>, f: impl Fn(&[u8]) -> Cow<'_, [u8]>) -> Cow<'a, [u8]> {
    match v {
        Cow::Borrowed(b) => f(b),
        Cow::Owned(o) => match f(&o) {
            Cow::Owned(n) => Cow::Owned(n),
            Cow::Borrowed(_) => Cow::Owned(o),
        },
    }
}

/// 유니코드 완전 대소문자 접기.
pub fn case_fold(b: &[u8]) -> Cow<'_, [u8]> {
    let mut w = Rewriter::new(b);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_uppercase() {
            w.replace(i, i + 1, &[c + 32]);
        } else if c >= 0xb5 && is_char_start(c) {
            let (ch, n) = decode_char(&b[i..]);
            if let Ok(k) = tables::FOLDS.binary_search_by_key(&ch, |f| f.0) {
                w.replace(i, i + n, tables::FOLDS[k].1.as_bytes());
                i += n;
                continue;
            }
        }
        i += 1;
    }
    w.finish()
}

/// 이어진 공백을 `repl` 하나로 바꾼다.
///
/// 원본의 버그를 그대로 둔다: 글 끝의 공백은 앞에서 이미 바꾼 데가 있을 때만 바꾸고, 바꾼 데가 없으면 그대로 둔다.
/// 앞서 바꾼 데가 없으면 공백 하나짜리도 `repl` 로 바꾸므로 탭·줄바꿈은 바뀐다.
pub fn replace_spaces(b: &[u8], repl: u8) -> Cow<'_, [u8]> {
    let mut ret: Option<Vec<u8>> = None;
    let mut start = None;
    for (i, &c) in b.iter().enumerate() {
        match (start, is_space(c)) {
            (None, true) => {
                start = Some(i);
                continue;
            }
            (Some(_), true) => continue,
            (Some(s), false) => {
                ret.get_or_insert_with(|| {
                    let mut v = Vec::with_capacity(b.len());
                    v.extend_from_slice(&b[..s]);
                    v
                })
                .push(repl);
                start = None;
            }
            (None, false) => {}
        }
        if let Some(r) = &mut ret {
            r.push(c);
        }
    }
    match ret {
        None => Cow::Borrowed(b),
        Some(mut r) => {
            if start.is_some() {
                r.push(repl);
            }
            Cow::Owned(r)
        }
    }
}

/// 링크 참조의 열쇠: 양끝 공백을 빼고, 대소문자를 접고, 이어진 공백을 하나로 줄인다.
pub fn to_link_reference(b: &[u8]) -> Vec<u8> {
    chain(case_fold(trim_space(b)), |v| replace_spaces(v, b' ')).into_owned()
}

/// HTML 에서 바꿔 쓸 바이트의 글.
pub fn escape_html_byte(c: u8) -> Option<&'static [u8]> {
    match c {
        b'"' => Some(b"&quot;"),
        b'&' => Some(b"&amp;"),
        b'<' => Some(b"&lt;"),
        b'>' => Some(b"&gt;"),
        0 => Some("\u{fffd}".as_bytes()),
        _ => None,
    }
}

/// `<`·`>`·`&`·`"` 를 엔티티로, NUL 을 U+FFFD 로 바꾼다.
pub fn escape_html(b: &[u8]) -> Cow<'_, [u8]> {
    let mut w = Rewriter::new(b);
    for (i, &c) in b.iter().enumerate() {
        if let Some(e) = escape_html_byte(c) {
            w.replace(i, i + 1, e);
        }
    }
    w.finish()
}

/// `\` 로 푼 ASCII 문장부호를 되돌린다.
pub fn unescape_punctuations(b: &[u8]) -> Cow<'_, [u8]> {
    let mut w = Rewriter::new(b);
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() && is_punct(b[i + 1]) {
            w.replace(i, i + 2, &b[i + 1..i + 2]);
            i += 2;
        } else {
            i += 1;
        }
    }
    w.finish()
}

fn run_length(b: &[u8], pred: impl Fn(u8) -> bool) -> usize {
    b.iter().take_while(|&&c| pred(c)).count()
}

/// `b` 가 `&#…;` 로 시작하면 (숫자, 진법, `;` 까지의 길이).
fn numeric_reference(b: &[u8]) -> Option<(&[u8], u32, usize)> {
    let (digits, base, from) = match b.get(2)? {
        b'x' | b'X' => (run_length(&b[3..], is_hex_decimal), 16, 3),
        c if is_numeric(*c) => (run_length(&b[2..], is_numeric), 10, 2),
        _ => return None,
    };
    let end = from + digits;
    (b[1] == b'#' && digits > 0 && b.get(end) == Some(&b';')).then(|| (&b[from..end], base, end + 1))
}

/// Go 의 `strconv.ParseUint(글, 진법, 32)` 가 오류를 버렸을 때의 값: 넘치면 최댓값, 못 읽으면 0.
fn parse_uint(digits: &[u8], base: u32) -> u32 {
    let mut v: u64 = 0;
    for &d in digits {
        let Some(d) = (d as char).to_digit(base) else { return 0 };
        v = v * u64::from(base) + u64::from(d);
        if v > u64::from(u32::MAX) {
            return u32::MAX;
        }
    }
    v as u32
}

/// 글(본문)의 숫자 참조. 16진은 6자리, 10진은 7자리까지만 참조다.
pub(crate) fn text_numeric_reference(b: &[u8]) -> Option<(char, usize)> {
    let (digits, base, len) = numeric_reference(b)?;
    let most = if base == 16 { 6 } else { 7 };
    (digits.len() <= most).then(|| (valid_char(parse_uint(digits, base)), len))
}

/// `b` 가 `&이름;` 으로 시작하고 아는 엔티티면 (글, `;` 까지의 길이).
pub(crate) fn entity_reference(b: &[u8]) -> Option<(&'static str, usize)> {
    let n = run_length(&b[1..], is_alpha_numeric);
    if n == 0 || b.get(1 + n) != Some(&b';') {
        return None;
    }
    Some((look_up_entity(&b[1..1 + n])?, n + 2))
}

/// HTML5 엔티티 이름의 글.
pub fn look_up_entity(name: &[u8]) -> Option<&'static str> {
    let i = tables::ENTITIES.binary_search_by(|e| e.0.as_bytes().cmp(name)).ok()?;
    Some(tables::ENTITIES[i].1)
}

/// 숫자 참조를 글자로 바꾼다.
///
/// 원본의 버그를 그대로 둔다: 10진 참조를 진법 0 으로 읽어, 0 으로 시작하면 8진수다(`&#0035;` 는 U+001D).
pub fn resolve_numeric_references(b: &[u8]) -> Cow<'_, [u8]> {
    let mut w = Rewriter::new(b);
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&'
            && let Some((digits, base, len)) = numeric_reference(&b[i..])
            && (base == 16 || digits.len() < 8)
        {
            let base = if base == 10 && digits[0] == b'0' { 8 } else { base };
            let c = valid_char(parse_uint(digits, base));
            w.replace(i, i + len, c.encode_utf8(&mut [0; 4]).as_bytes());
            i += len;
        } else {
            i += 1;
        }
    }
    w.finish()
}

/// 이름 엔티티를 글자로 바꾼다.
pub fn resolve_entity_names(b: &[u8]) -> Cow<'_, [u8]> {
    let mut w = Rewriter::new(b);
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&'
            && let Some((chars, len)) = entity_reference(&b[i..])
        {
            w.replace(i, i + len, chars.as_bytes());
            i += len;
        } else {
            i += 1;
        }
    }
    w.finish()
}

/// URL 에 쓸 수 없는 글자를 퍼센트로 적는다. `resolve_reference` 면 `\` 풀기와 엔티티를 먼저 푼다.
/// UTF-8 이 아닌 바이트는 그대로 둔다.
pub fn url_escape(b: &[u8], resolve_reference: bool) -> Cow<'_, [u8]> {
    let v = if resolve_reference {
        chain(chain(unescape_punctuations(b), resolve_numeric_references), resolve_entity_names)
    } else {
        Cow::Borrowed(b)
    };
    chain(v, escape_url)
}

fn escape_url(b: &[u8]) -> Cow<'_, [u8]> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut w = Rewriter::new(b);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if tables::URL_ESCAPE[c as usize] == 1 {
            i += 1;
            continue;
        }
        if c == b'%' && i + 2 < b.len() && is_hex_decimal(b[i + 1]) && is_hex_decimal(b[i + 2]) {
            i += 3;
            continue;
        }
        let (ch, n) = decode_char(&b[i..]);
        if ch == char::REPLACEMENT_CHARACTER && n == 1 {
            i += 1;
            continue;
        }
        let mut e = [0; 12];
        for (k, &x) in b[i..i + n].iter().enumerate() {
            e[k * 3] = b'%';
            e[k * 3 + 1] = HEX[usize::from(x >> 4)];
            e[k * 3 + 2] = HEX[usize::from(x & 15)];
        }
        w.replace(i, i + n, &e[..n * 3]);
        i += n;
    }
    w.finish()
}

// ---- 자동 링크

/// 앞이 `스킴:…` 꼴의 URL 이면 그 길이.
pub fn find_url_index(b: &[u8]) -> Option<usize> {
    let is = |c: u8, bits: u8| tables::URL[c as usize] & bits == bits;
    if !is(*b.first()?, 7) {
        return None;
    }
    let i = 1 + run_length(&b[1..], |c| is(c, 4));
    if i == 1 || i > 33 || b.get(i) != Some(&b':') {
        return None;
    }
    Some(i + 1 + run_length(&b[i + 1..], |c| is(c, 1)))
}

static EMAIL_DOMAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*")
        .expect("정규식")
});

/// 앞이 전자우편 주소면 그 길이.
pub fn find_email_index(b: &[u8]) -> Option<usize> {
    let i = run_length(b, |c| tables::EMAIL[c as usize] & 1 == 1);
    if i == 0 || b.get(i) != Some(&b'@') {
        return None;
    }
    Some(i + 1 + EMAIL_DOMAIN.find(&b[i + 1..])?.end())
}

#[cfg(test)]
mod tests {
    use super::*;

    // goldmark util/util_test.go TestURLEscape
    #[test]
    fn url_escape_cases() {
        for (src, want) in
            [("a/b/c?d=e#f", "a/b/c?d=e#f"), ("한글 %zz%20", "%ED%95%9C%EA%B8%80%20%25zz%20"), ("a\"b\\", "a%22b%5C")]
        {
            assert_eq!(String::from_utf8_lossy(&url_escape(src.as_bytes(), false)), want);
        }
        assert_eq!(&*url_escape(b"a\xffb c", false), b"a\xffb%20c");
        assert_eq!(&*url_escape(b"\\*&amp;&#0035;&#35;", true), "*&%1D#".as_bytes());
    }

    #[test]
    fn link_reference_keys() {
        assert_eq!(to_link_reference(" \u{1e9e}A\t\n B ".as_bytes()), b"ssa b");
        assert_eq!(to_link_reference(b"\x0ba\x0b"), b"a");
    }

    #[test]
    fn numeric_references() {
        let r = |s: &str| String::from_utf8(resolve_numeric_references(s.as_bytes()).into_owned()).unwrap();
        assert_eq!(r("&#x1F600;&#0;&#xffffffffff;&#12345678;&#;&#x;"), "😀\u{fffd}\u{fffd}&#12345678;&#;&#x;");
        assert_eq!(r("&#08;"), "\u{fffd}");
        assert_eq!(text_numeric_reference(b"&#0035;"), Some(('#', 7)));
        assert_eq!(text_numeric_reference(b"&#x1234567;"), None);
    }

    #[test]
    fn decoding() {
        assert_eq!(decode_char(b""), ('\u{fffd}', 0));
        assert_eq!(decode_char(b"\xed\xa0\x80"), ('\u{fffd}', 1));
        assert_eq!(char_at("a한".as_bytes(), 3), '한');
    }
}
