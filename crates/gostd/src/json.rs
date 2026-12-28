//! Go 1.27 `encoding/json` 의 읽기와 쓰기.
//!
//! 읽기는 `Decoder.Decode` 처럼 값 하나를 통째로 문법 검사([`scan`])한 뒤 원문을 [`Raw`] 로 훑는다. 받는 쪽이 아는 칸까지만 내려가므로
//! 깊이 겹친 글에서도 재귀하지 않는다. 문법 오류의 문구는 Go 와 같다(`v2_scanner.go` 가 옛 문구로 바꾼 것까지).

use diagram::float::format_f;
use diagram::unicode::go_quote;
use goldmark::util::decode_char;

/// 겹칠 수 있는 깊이(`jsontext` 의 `maxNestingDepth`).
const MAX_NESTING_DEPTH: usize = 10_000;

fn space(b: &[u8], mut at: usize) -> usize {
    while matches!(b.get(at), Some(b' ' | b'\t' | b'\r' | b'\n')) {
        at += 1;
    }
    at
}

/// Go 의 읽기 버퍼는 64 바이트에서 두 배씩 는다. 오류 문구에는 그때 버퍼에 든 만큼만 실리므로 `need` 바이트를 읽은 때의 버퍼 끝을 낸다.
fn buffered(b: &[u8], need: usize) -> usize {
    let mut n = 64;
    while n < need {
        n *= 2;
    }
    n.min(b.len())
}

/// `strconv.QuoteRune`(깨진 바이트는 `'\xNN'`).
fn quote_rune(b: &[u8]) -> String {
    let (c, n) = decode_char(b);
    if c == char::REPLACEMENT_CHARACTER && n == 1 {
        return format!("'\\x{:x}'", b[0]);
    }
    match c {
        '\'' => r"'\''".to_owned(),
        '"' => "'\"'".to_owned(),
        c => {
            let q = go_quote(c.encode_utf8(&mut [0; 4]));
            format!("'{}'", &q[1..q.len() - 1])
        }
    }
}

fn bad_char(b: &[u8], at: usize, place: &str) -> String {
    format!("invalid character {} {place}", quote_rune(&b[at..buffered(b, at + 1)]))
}

fn bad_escape(what: &[u8]) -> String {
    let runes = || {
        let mut at = 0;
        std::iter::from_fn(move || {
            (at < what.len()).then(|| {
                let (c, n) = decode_char(&what[at..]);
                at += n;
                c
            })
        })
    };
    let printable = |c: char| go_quote(c.encode_utf8(&mut [0; 4])).len() == c.len_utf8() + 2 || matches!(c, '"' | '\\');
    let what = if runes().count() == 1 {
        quote_rune(what)
    } else if runes().any(|c| c == '`' || c == char::REPLACEMENT_CHARACTER || c.is_whitespace() || !printable(c)) {
        quote(what)
    } else {
        format!("`{}`", String::from_utf8_lossy(what))
    };
    format!("invalid escape sequence {what} in string")
}

/// `strconv.Quote`. 깨진 바이트는 `\xNN` 이다.
fn quote(s: &[u8]) -> String {
    let mut out = String::from("\"");
    for part in s.utf8_chunks() {
        let q = go_quote(part.valid());
        out.push_str(&q[1..q.len() - 1]);
        part.invalid().iter().for_each(|b| out.push_str(&format!("\\x{b:02x}")));
    }
    out + "\""
}

const UNEXPECTED_EOF: &str = "unexpected EOF";

/// `at` 에서 여는 글자열의 끝(닫는 따옴표 다음).
fn string_end(b: &[u8], at: usize) -> Result<usize, String> {
    let eof = || Err(UNEXPECTED_EOF.to_owned());
    match b.get(at) {
        None => return eof(),
        Some(b'"') => {}
        Some(_) => return Err(bad_char(b, at, "looking for beginning of object key string")),
    }
    let mut n = at + 1;
    loop {
        match b.get(n) {
            None => return eof(),
            Some(b'"') => return Ok(n + 1),
            Some(b'\\') => match b.get(n + 1) {
                None => return eof(),
                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => n += 2,
                Some(b'u') => {
                    let mut end = buffered(b, n + 2);
                    while end < n + 6 {
                        if !b[n + 2..end].iter().all(u8::is_ascii_hexdigit) {
                            return Err(bad_escape(&b[n..end]));
                        }
                        if end == b.len() {
                            return eof();
                        }
                        end = buffered(b, end + 1);
                    }
                    if !b[n + 2..n + 6].iter().all(u8::is_ascii_hexdigit) {
                        return Err(bad_escape(&b[n..n + 6]));
                    }
                    n += 6;
                }
                Some(_) => return Err(bad_escape(&b[n..n + 2])),
            },
            Some(0..0x20) => return Err(bad_char(b, n, "in string")),
            Some(0x20..0x80) => n += 1,
            Some(_) => {
                let (c, size) = decode_char(&b[n..]);
                // 끝에서 잘린 글자는 더 올 수 있는 것으로 본다(`utf8.FullRune`)
                if c == char::REPLACEMENT_CHARACTER
                    && size == 1
                    && b.len() - n < 4
                    && std::str::from_utf8(&b[n..]).is_err_and(|e| e.valid_up_to() == 0 && e.error_len().is_none())
                {
                    return eof();
                }
                n += size;
            }
        }
    }
}

fn number_end(b: &[u8], at: usize) -> Result<usize, String> {
    let digits = |mut n: usize| match b.get(n) {
        None => Err(UNEXPECTED_EOF.to_owned()),
        Some(b'0'..=b'9') => {
            while b.get(n).is_some_and(u8::is_ascii_digit) {
                n += 1;
            }
            Ok(n)
        }
        Some(_) => Err(bad_char(b, n, "in numeric literal")),
    };
    let mut n = at + usize::from(b[at] == b'-');
    n = if b.get(n) == Some(&b'0') { n + 1 } else { digits(n)? };
    if b.get(n) == Some(&b'.') {
        n = digits(n + 1)?;
    }
    if matches!(b.get(n), Some(b'e' | b'E')) {
        n += 1 + usize::from(matches!(b.get(n + 1), Some(b'-' | b'+')));
        n = digits(n)?;
    }
    Ok(n)
}

fn literal_end(b: &[u8], at: usize, lit: &str) -> Result<usize, String> {
    for (i, want) in lit.bytes().enumerate() {
        match b.get(at + i) {
            None => return Err(UNEXPECTED_EOF.to_owned()),
            Some(&c) if c == want => {}
            Some(_) => return Err(bad_char(b, at + i, &format!("in literal {lit} (expecting '{}')", want as char))),
        }
    }
    Ok(at + lit.len())
}

/// 겹치지 않은 값 하나의 끝. 묶음이면 `None`.
fn scalar_end(b: &[u8], at: usize) -> Result<Option<usize>, String> {
    Ok(Some(match b[at] {
        b'"' => string_end(b, at)?,
        b'-' | b'0'..=b'9' => number_end(b, at)?,
        b'n' => literal_end(b, at, "null")?,
        b't' => literal_end(b, at, "true")?,
        b'f' => literal_end(b, at, "false")?,
        b'{' | b'[' => return Ok(None),
        _ => return Err(bad_char(b, at, "looking for beginning of value")),
    }))
}

/// 글의 첫 값 하나를 문법 검사해 돌려준다. 뒤에 남은 글은 보지 않는다(`Decoder.Decode` 와 같다).
pub fn scan(b: &[u8]) -> Result<Raw<'_>, String> {
    let start = space(b, 0);
    if start == b.len() {
        return Err("EOF".to_owned());
    }
    let next = |at: usize| {
        let at = space(b, at);
        if at == b.len() { Err(UNEXPECTED_EOF.to_owned()) } else { Ok(at) }
    };
    // 이름과 `:` 을 지나 값의 자리
    let name = |at: usize| {
        let at = next(string_end(b, next(at)?)?)?;
        if b[at] == b':' { next(at + 1) } else { Err(bad_char(b, at, "after object key")) }
    };
    let mut open: Vec<u8> = Vec::new();
    let mut at = start;
    loop {
        // `at` 은 값의 자리다
        match scalar_end(b, at)? {
            Some(end) => at = end,
            None if open.len() == MAX_NESTING_DEPTH => return Err("exceeded max depth".to_owned()),
            None => {
                let object = b[at] == b'{';
                at = next(at + 1)?;
                if b[at] != if object { b'}' } else { b']' } {
                    open.push(if object { b'{' } else { b'[' });
                    if object {
                        at = name(at)?;
                    }
                    continue;
                }
                at += 1;
            }
        }
        // 값이 끝났다 — 닫거나 다음 값으로
        loop {
            let Some(&o) = open.last() else { return Ok(Raw(&b[start..at])) };
            at = next(at)?;
            match (b[at], o) {
                (b',', b'{') => at = name(at + 1)?,
                (b',', _) => at = next(at + 1)?,
                (b'}', b'{') | (b']', b'[') => {
                    open.pop();
                    at += 1;
                    continue;
                }
                (_, b'{') => return Err(bad_char(b, at, "after object key:value pair")),
                _ => return Err(bad_char(b, at, "after array element")),
            }
            break;
        }
    }
}

/// 문법 검사를 마친 값 하나의 원문이다.
#[derive(Clone, Copy, Debug)]
pub struct Raw<'a>(&'a [u8]);

/// 값의 종류.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Null,
    Bool,
    Number,
    String,
    Array,
    Object,
}

impl Kind {
    /// 오류 문구에 쓰는 이름.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Null => "null",
            Kind::Bool => "bool",
            Kind::Number => "number",
            Kind::String => "string",
            Kind::Array => "array",
            Kind::Object => "object",
        }
    }
}

impl<'a> Raw<'a> {
    /// 적힌 그대로의 바이트.
    pub fn bytes(self) -> &'a [u8] {
        self.0
    }

    pub fn kind(self) -> Kind {
        match self.0[0] {
            b'n' => Kind::Null,
            b't' | b'f' => Kind::Bool,
            b'"' => Kind::String,
            b'[' => Kind::Array,
            b'{' => Kind::Object,
            _ => Kind::Number,
        }
    }

    /// 글자열을 푼 것. 깨진 UTF-8 과 짝 없는 서로게이트는 U+FFFD 다. 글자열이 아니면 `None`.
    pub fn string(self) -> Option<String> {
        let b = self.0.strip_prefix(b"\"")?.strip_suffix(b"\"")?;
        let hex = |at: usize| {
            let h = b.get(at..at + 6)?.strip_prefix(b"\\u")?;
            u32::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()
        };
        let mut out = String::with_capacity(b.len());
        let mut at = 0;
        while at < b.len() {
            if b[at] != b'\\' {
                let (c, n) = decode_char(&b[at..]);
                out.push(c);
                at += n;
                continue;
            }
            at += 2;
            out.push(match b[at - 1] {
                b'b' => '\x08',
                b'f' => '\x0c',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => {
                    let hi = hex(at - 2)?;
                    at += 4;
                    match hex(at) {
                        Some(lo @ 0xDC00..0xE000) if (0xD800..0xDC00).contains(&hi) => {
                            at += 6;
                            char::from_u32(0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00))
                        }
                        _ => char::from_u32(hi),
                    }
                    .unwrap_or(char::REPLACEMENT_CHARACTER)
                }
                c => c as char,
            });
        }
        Some(out)
    }

    /// 목록의 값들. 목록이 아니면 비었다.
    pub fn elements(self) -> Vec<Raw<'a>> {
        self.items(b'[').into_iter().map(|(_, v)| v).collect()
    }

    /// 객체의 (이름, 값) — 적힌 차례대로, 같은 이름도 모두. 객체가 아니면 비었다.
    pub fn members(self) -> Vec<(String, Raw<'a>)> {
        self.items(b'{')
    }

    fn items(self, open: u8) -> Vec<(String, Raw<'a>)> {
        let b = self.0;
        let mut out = Vec::new();
        if b[0] != open {
            return out;
        }
        let mut at = space(b, 1);
        // 문법 검사를 마친 글이라 닫는 글자가 꼭 있다
        while !matches!(b[at], b'}' | b']') {
            let mut key = String::new();
            if open == b'{' {
                let end = string_end(b, at).unwrap_or(b.len());
                key = Raw(&b[at..end]).string().unwrap_or_default();
                at = space(b, space(b, end) + 1);
            }
            let end = value_end(b, at);
            out.push((key, Raw(&b[at..end])));
            at = space(b, end);
            if b[at] == b',' {
                at = space(b, at + 1);
            }
        }
        out
    }
}

/// 문법 검사를 마친 글에서 `at` 의 값이 끝나는 자리.
fn value_end(b: &[u8], mut at: usize) -> usize {
    let mut depth = 0;
    while at < b.len() {
        match scalar_end(b, at) {
            Ok(Some(end)) => at = end,
            Ok(None) => {
                depth += 1;
                at += 1;
            }
            // 닫는 글자·쉼표·쌍점
            Err(_) => {
                depth -= i32::from(matches!(b[at], b'}' | b']'));
                at += 1;
            }
        }
        if depth == 0 {
            break;
        }
        at = space(b, at);
    }
    at
}

// ---- 쓰기

/// 글자열 하나. `<` `>` `&` 와 U+2028·U+2029 를 이스케이프하고, 깨진 바이트는 하나마다 U+FFFD 로 적는다.
pub fn string(out: &mut Vec<u8>, s: &[u8]) {
    out.push(b'"');
    let mut at = 0;
    while at < s.len() {
        let (c, n) = decode_char(&s[at..]);
        at += n;
        match c {
            '"' | '\\' => out.extend([b'\\', c as u8]),
            '\x08' => out.extend(b"\\b"),
            '\x0c' => out.extend(b"\\f"),
            '\n' => out.extend(b"\\n"),
            '\r' => out.extend(b"\\r"),
            '\t' => out.extend(b"\\t"),
            '\0'..' ' | '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => out.extend(format!("\\u{:04x}", c as u32).bytes()),
            c => out.extend(c.encode_utf8(&mut [0; 4]).bytes()),
        }
    }
    out.push(b'"');
}

/// `float64`. NaN·무한대는 Go 가 오류로 내므로 넣지 않는다.
pub fn float(f: f64) -> String {
    let abs = f.abs();
    let plain = format_f(f);
    if abs == 0.0 || (1e-6..1e21).contains(&abs) {
        return plain;
    }
    // 유효 숫자만 뽑아 지수 꼴로 적는다
    let digits: String = plain.bytes().filter(u8::is_ascii_digit).map(char::from).collect();
    let digits = digits.trim_matches('0');
    let int = plain.trim_start_matches('-').split('.').next().unwrap_or_default();
    let exp = if abs >= 1.0 {
        int.len() as i32 - 1
    } else {
        let frac = plain.split('.').nth(1).unwrap_or_default();
        -(frac.bytes().take_while(|&c| c == b'0').count() as i32) - 1
    };
    let sign = if f < 0.0 { "-" } else { "" };
    let dot = if digits.len() > 1 { "." } else { "" };
    format!("{sign}{}{dot}{}e{}{}", &digits[..1], &digits[1..], if exp < 0 { '-' } else { '+' }, exp.abs())
}

/// 객체 하나를 칸 차례대로 적는다.
pub struct Object<'a> {
    out: &'a mut Vec<u8>,
    first: bool,
}

impl<'a> Object<'a> {
    pub fn new(out: &'a mut Vec<u8>) -> Self {
        out.push(b'{');
        Self { out, first: true }
    }

    /// 칸 이름을 적고 값을 적을 자리를 준다.
    pub fn key(&mut self, name: impl AsRef<[u8]>) -> &mut Vec<u8> {
        if !std::mem::replace(&mut self.first, false) {
            self.out.push(b',');
        }
        string(self.out, name.as_ref());
        self.out.push(b':');
        self.out
    }

    pub fn string(&mut self, name: &str, v: impl AsRef<[u8]>) -> &mut Self {
        string(self.key(name), v.as_ref());
        self
    }

    /// `omitempty` 인 글자열.
    pub fn string_if(&mut self, name: &str, v: impl AsRef<[u8]>) -> &mut Self {
        if !v.as_ref().is_empty() {
            self.string(name, v);
        }
        self
    }

    pub fn bool(&mut self, name: &str, v: bool) -> &mut Self {
        self.key(name).extend(if v { &b"true"[..] } else { b"false" });
        self
    }

    pub fn int(&mut self, name: &str, v: impl std::fmt::Display) -> &mut Self {
        self.key(name).extend(v.to_string().bytes());
        self
    }

    /// 목록. `None` 은 nil 이라 `null` 이다.
    pub fn list<T>(&mut self, name: &str, v: Option<&[T]>, each: impl FnMut(&mut Vec<u8>, &T)) -> &mut Self {
        list(self.key(name), v, each);
        self
    }

    pub fn end(self) {
        self.out.push(b'}');
    }
}

/// 목록 하나. `None` 은 nil 이라 `null` 이다.
pub fn list<T>(out: &mut Vec<u8>, v: Option<&[T]>, mut each: impl FnMut(&mut Vec<u8>, &T)) {
    let Some(v) = v else { return out.extend(b"null") };
    out.push(b'[');
    for (i, x) in v.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        each(out, x);
    }
    out.push(b']');
}

/// 붙여 적은 JSON 을 `MarshalIndent(v, "", "  ")` 의 꼴로 편다.
pub fn indent(compact: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(compact.len() * 2);
    let line = |out: &mut Vec<u8>, depth: usize| {
        out.push(b'\n');
        out.resize(out.len() + depth * 2, b' ');
    };
    let (mut depth, mut at) = (0, 0);
    while let Some(&c) = compact.get(at) {
        match c {
            b'{' | b'[' if matches!(compact.get(at + 1), Some(b'}' | b']')) => {
                out.extend_from_slice(&compact[at..at + 2]);
                at += 1;
            }
            b'{' | b'[' => {
                out.push(c);
                depth += 1;
                line(&mut out, depth);
            }
            b'}' | b']' => {
                depth -= 1;
                line(&mut out, depth);
                out.push(c);
            }
            b',' => {
                out.push(c);
                line(&mut out, depth);
            }
            b':' => out.extend(b": "),
            b'"' => {
                let end = string_end(compact, at).unwrap_or(compact.len());
                out.extend_from_slice(&compact[at..end]);
                at = end;
                continue;
            }
            _ => out.push(c),
        }
        at += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(b: &[u8]) -> String {
        scan(b).err().unwrap_or_else(|| "오류 없음".to_owned())
    }

    /// 기대값은 Go 1.27 의 `json.NewDecoder(…).Decode` 가 낸 것이다.
    #[test]
    fn syntax_errors() {
        for (s, want) in [
            ("", "EOF"),
            (" \n", "EOF"),
            ("{", "unexpected EOF"),
            (r#"{"title": "#, "unexpected EOF"),
            (r#"{"a":tru"#, "unexpected EOF"),
            ("x", "invalid character 'x' looking for beginning of value"),
            (",", "invalid character ',' looking for beginning of value"),
            ("}", "invalid character '}' looking for beginning of value"),
            (r#"{"a": }"#, "invalid character '}' looking for beginning of value"),
            (r#"{"a":["b",}"#, "invalid character '}' looking for beginning of value"),
            (r#"{"a":]"#, "invalid character ']' looking for beginning of value"),
            ("{a:1}", "invalid character 'a' looking for beginning of object key string"),
            (r#"{"a" 1}"#, "invalid character '1' after object key"),
            (r#"{"a":1 "b"}"#, "invalid character '\"' after object key:value pair"),
            (r#"{"a":1,}"#, "invalid character '}' looking for beginning of object key string"),
            ("[1 2]", "invalid character '2' after array element"),
            ("[-x]", "invalid character 'x' in numeric literal"),
            ("nul!", "invalid character '!' in literal null (expecting 'l')"),
            ("\"a\nb\"", "invalid character '\\n' in string"),
        ] {
            assert_eq!(error(s.as_bytes()), want, "{s}");
        }
    }

    #[test]
    fn values() {
        let v = scan(br#" {"a":["x","\ud83d\ude00\ud800\u00e9"], "a":{"b":[[],{}]}, "\u0063":null} tail"#).unwrap();
        let m = v.members();
        assert_eq!(
            m.iter().map(|(k, v)| (k.as_str(), v.kind())).collect::<Vec<_>>(),
            [("a", Kind::Array), ("a", Kind::Object), ("c", Kind::Null)]
        );
        let list: Vec<_> = m[0].1.elements().iter().map(|v| v.string().unwrap()).collect();
        assert_eq!(list, ["x", "😀\u{fffd}é"]);
        assert_eq!(m[1].1.bytes(), br#"{"b":[[],{}]}"#);
        assert_eq!(scan(b"\"a\xff\"").unwrap().string().as_deref(), Some("a\u{fffd}"));
    }

    /// 상한까지 겹친 글도 스택을 쓰지 않는다.
    #[test]
    fn deep_nesting() {
        let deep = |n: usize| [vec![b'['; n], vec![b']'; n]].concat();
        assert!(scan(&deep(MAX_NESTING_DEPTH)).is_ok());
        assert_eq!(error(&deep(MAX_NESTING_DEPTH + 1)), "exceeded max depth");
    }

    #[test]
    fn writes_like_go() {
        let mut out = Vec::new();
        string(&mut out, "<a href=\"x\">&\u{2028}\x01\x7f\t".as_bytes());
        string(&mut out, b"\xff\xfe");
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\"\\u003ca href=\\\"x\\\"\\u003e\\u0026\\u2028\\u0001\x7f\\t\"\"\u{fffd}\u{fffd}\""
        );
        for (f, want) in [
            (0.0, "0"),
            (0.9, "0.9"),
            (1e21, "1e+21"),
            (1.5e-7, "1.5e-7"),
            (-2.25e300, "-2.25e+300"),
            (1e20, "100000000000000000000"),
        ] {
            assert_eq!(float(f), want);
        }
        assert_eq!(indent(br#"{"a":{},"b":[1,"x,y"]}"#), b"{\n  \"a\": {},\n  \"b\": [\n    1,\n    \"x,y\"\n  ]\n}");
    }
}
