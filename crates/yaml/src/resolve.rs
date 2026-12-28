//! 스칼라의 태그 풀이(resolve.go)와 참·거짓·정수·소수로 바꾸기(decode.go 의 `scalar`). 수를 읽는 규칙은 Go `strconv`,
//! 날짜를 읽는 규칙은 Go `time.Parse` 의 것이다.

use std::borrow::Cow;

use crate::{Kind, Node, style};

const NULL: &[u8] = b"!!null";
const BOOL: &[u8] = b"!!bool";
pub(crate) const STR: &[u8] = b"!!str";
const INT: &[u8] = b"!!int";
const FLOAT: &[u8] = b"!!float";
const TIMESTAMP: &[u8] = b"!!timestamp";
const BINARY: &[u8] = b"!!binary";
pub(crate) const MERGE: &[u8] = b"!!merge";
const LONG: &[u8] = b"tag:yaml.org,2002:";

/// 태그가 가리키는 값.
#[derive(Clone, Debug, PartialEq)]
pub enum Value<'a> {
    Null,
    Bool(bool),
    Int(i64),
    /// `i64` 를 넘는 정수.
    Uint(u64),
    Float(f64),
    /// 날짜·시각. 읽히는지만 본다.
    Time,
    Str(Cow<'a, [u8]>),
}

pub(crate) fn short_tag(tag: &[u8]) -> Cow<'_, [u8]> {
    match tag.strip_prefix(LONG) {
        Some(rest) => [b"!!", rest].concat().into(),
        None => tag.into(),
    }
}

pub(crate) fn long_tag(tag: &[u8]) -> Cow<'_, [u8]> {
    match tag.strip_prefix(b"!!") {
        Some(rest) => [LONG, rest].concat().into(),
        None => tag.into(),
    }
}

/// 태그를 적지 않은 맨글의 태그.
pub(crate) fn implicit_tag(value: &str) -> &'static [u8] {
    guess(value, true).0
}

/// 태그 `tag`(비었으면 짐작한다)로 본 글의 태그와 값. 글이 태그와 맞지 않으면 오류다.
pub fn resolve<'a>(tag: &'a [u8], value: &'a str) -> Result<(Cow<'a, [u8]>, Value<'a>), String> {
    let tag = short_tag(tag);
    let text = Value::Str(value.as_bytes().into());
    if !matches!(&tag[..], b"" | STR | BOOL | INT | FLOAT | NULL | TIMESTAMP) {
        return Ok((tag, text));
    }
    if tag[..] == *STR {
        return Ok((STR.into(), text));
    }
    match guess(value, tag.is_empty() || tag[..] == *TIMESTAMP) {
        (r, v) if tag.is_empty() || tag[..] == *r => Ok((r.into(), v)),
        (_, Value::Int(n)) if tag[..] == *FLOAT => Ok((FLOAT.into(), Value::Float(n as f64))),
        (r, _) => Err(format!("cannot decode {} `{value}` as a {}", String::from_utf8_lossy(r), String::from_utf8_lossy(&tag))),
    }
}

/// 글의 꼴로 짐작한 태그와 값. `time` 이 거짓이면 날짜로 보지 않는다.
fn guess(value: &str, time: bool) -> (&'static [u8], Value<'_>) {
    let text = (STR, Value::Str(value.as_bytes().into()));
    let first = value.bytes().next();
    if !matches!(first, None | Some(b'+' | b'-' | b'.' | b'~' | b'0'..=b'9'))
        && !first.is_some_and(|b| b"yYnNtTfFoO".contains(&b))
    {
        return text;
    }
    match value {
        "true" | "True" | "TRUE" => return (BOOL, Value::Bool(true)),
        "false" | "False" | "FALSE" => return (BOOL, Value::Bool(false)),
        "" | "~" | "null" | "Null" | "NULL" => return (NULL, Value::Null),
        ".nan" | ".NaN" | ".NAN" => return (FLOAT, Value::Float(f64::NAN)),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => return (FLOAT, Value::Float(f64::INFINITY)),
        "-.inf" | "-.Inf" | "-.INF" => return (FLOAT, Value::Float(f64::NEG_INFINITY)),
        _ => {}
    }
    match first {
        Some(b'.') => parse_float(value.as_bytes()).map_or(text, |f| (FLOAT, Value::Float(f))),
        Some(b'+' | b'-' | b'0'..=b'9') => {
            if time && is_timestamp(value.as_bytes()) {
                return (TIMESTAMP, Value::Time);
            }
            number(&value.replace('_', "")).unwrap_or(text)
        }
        _ => text,
    }
}

fn number(plain: &str) -> Option<(&'static [u8], Value<'static>)> {
    let s = plain.as_bytes();
    let int =
        |s: &[u8], base| parse_int(s, base).map(Value::Int).or_else(|| parse_uint(s, base).map(Value::Uint)).map(|v| (INT, v));
    let negative = |s: &[u8], base| parse_int(&[b"-", s].concat(), base).map(|n| (INT, Value::Int(n)));
    if let Some(v) = int(s, 0) {
        return Some(v);
    }
    if is_style_float(s)
        && let Some(f) = parse_float(s)
    {
        return Some((FLOAT, Value::Float(f)));
    }
    // 앞머리 뒤에 부호가 있는 꼴(`0b-1`)도 Go 처럼 받는다
    if let Some(r) = s.strip_prefix(b"0b") {
        int(r, 2)
    } else if let Some(r) = s.strip_prefix(b"-0b") {
        negative(r, 2)
    } else if let Some(r) = s.strip_prefix(b"0o") {
        int(r, 8)
    } else if let Some(r) = s.strip_prefix(b"-0o") {
        negative(r, 8)
    } else {
        None
    }
}

/// `^[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?$`
fn is_style_float(s: &[u8]) -> bool {
    let sign = |s: &mut &[u8]| {
        if let [b'+' | b'-', r @ ..] = *s {
            *s = r;
        }
    };
    let digits = |s: &mut &[u8]| {
        let n = s.iter().take_while(|b| b.is_ascii_digit()).count();
        *s = &s[n..];
        n
    };
    let mut s = s;
    sign(&mut s);
    let whole = digits(&mut s);
    if let [b'.', r @ ..] = s {
        s = r;
        if digits(&mut s) == 0 && whole == 0 {
            return false;
        }
    } else if whole == 0 {
        return false;
    }
    if let [b'e' | b'E', r @ ..] = s {
        s = r;
        sign(&mut s);
        if digits(&mut s) == 0 {
            return false;
        }
    }
    s.is_empty()
}

// ---- strconv

/// `strconv.ParseUint(s, base, 64)`. `base` 가 0 이면 앞머리(`0x`·`0o`·`0b`·`0`)로 정한다. `_` 는 받지 않는다.
fn parse_uint(s: &[u8], base: u32) -> Option<u64> {
    let (s, base) = match s {
        [b'0', p, r @ ..] if base == 0 && !r.is_empty() && matches!(p, b'b' | b'B' | b'o' | b'O' | b'x' | b'X') => (
            r,
            if matches!(p, b'b' | b'B') {
                2
            } else if matches!(p, b'o' | b'O') {
                8
            } else {
                16
            },
        ),
        [b'0', ..] if base == 0 => (s, 8), // 0 하나를 남겨 둬도 값은 같다
        _ if base == 0 => (s, 10),
        _ => (s, base),
    };
    if s.is_empty() {
        return None;
    }
    s.iter().try_fold(0u64, |n, &b| n.checked_mul(u64::from(base))?.checked_add(u64::from((b as char).to_digit(base)?)))
}

/// `strconv.ParseInt(s, base, 64)`.
fn parse_int(s: &[u8], base: u32) -> Option<i64> {
    let (neg, s) = match s {
        [b'-', r @ ..] => (true, r),
        [b'+', r @ ..] => (false, r),
        _ => (false, s),
    };
    let n = i128::from(parse_uint(s, base)?);
    i64::try_from(if neg { -n } else { n }).ok()
}

/// `strconv.ParseFloat(s, 64)`. 꼴이 틀리거나 범위를 넘으면 `None` 이다.
pub fn parse_float(s: &[u8]) -> Option<f64> {
    let (neg, t) = match s {
        [b'-', r @ ..] => (true, r),
        [b'+', r @ ..] => (false, r),
        _ => (false, s),
    };
    if t.eq_ignore_ascii_case(b"inf") || t.eq_ignore_ascii_case(b"infinity") {
        return Some(if neg { f64::NEG_INFINITY } else { f64::INFINITY });
    }
    if s.eq_ignore_ascii_case(b"nan") {
        return Some(f64::NAN);
    }
    if s.contains(&b'_') && !underscore_ok(s) {
        return None;
    }
    let t: Vec<u8> = t.iter().copied().filter(|&b| b != b'_').collect();
    let f = if let [b'0', b'x' | b'X', r @ ..] = &t[..]
        && !r.is_empty()
    {
        parse_hex_float(r)?
    } else {
        // Rust 의 문법에서 inf·nan 을 뺀 것이 Go 의 십진 꼴과 같다. 둘 다 가장 가까운 짝수로 반올림한다
        if !t.iter().all(|b| b.is_ascii_digit() || b"+-.eE".contains(b)) || t.starts_with(b"+") || t.starts_with(b"-") {
            return None;
        }
        std::str::from_utf8(&t).ok()?.parse().ok()?
    };
    f.is_finite().then_some(if neg { -f } else { f })
}

/// `0x` 뒤의 16진 소수. `p` 지수가 꼭 있어야 한다.
fn parse_hex_float(s: &[u8]) -> Option<f64> {
    let (mut mantissa, mut exp, mut digits, mut dot, mut trunc) = (0u64, 0i64, false, false, false);
    let mut i = 0;
    while let Some(&b) = s.get(i) {
        if b == b'.' && !dot {
            dot = true;
        } else if let Some(d) = (b as char).to_digit(16) {
            digits = true;
            if mantissa >> 60 == 0 {
                mantissa = mantissa << 4 | u64::from(d);
                exp -= if dot { 4 } else { 0 };
            } else {
                trunc |= d != 0;
                exp += if dot { 0 } else { 4 };
            }
        } else {
            break;
        }
        i += 1;
    }
    let [b'p' | b'P', rest @ ..] = &s[i..] else { return None };
    let (esign, rest) = match rest {
        [b'-', r @ ..] => (-1, r),
        [b'+', r @ ..] => (1, r),
        _ => (1, rest),
    };
    if !digits || rest.is_empty() || !rest.iter().all(u8::is_ascii_digit) {
        return None;
    }
    exp += esign * rest.iter().fold(0, |e, b| if e < 10000 { e * 10 + i64::from(b - b'0') } else { e });
    if mantissa == 0 {
        return Some(0.0);
    }
    // mantissa × 2^exp 를 가장 가까운 짝수로 반올림한다. 맨 아래 비트가 버린 자리를 대신한다
    let top = 63 - i64::from(mantissa.leading_zeros()) + exp; // 가장 높은 비트의 자리
    let unit = (top - 52).max(-1074); // 결과의 맨 아래 비트의 자리
    let wide = u128::from(mantissa) << 2 | u128::from(trunc);
    let shift = unit - (exp - 2);
    let q = if shift <= 0 {
        wide << (-shift).min(64)
    } else if shift > 100 {
        0
    } else {
        let (q, rest, half) = (wide >> shift, wide & ((1 << shift) - 1), 1u128 << (shift - 1));
        q + u128::from(rest > half || rest == half && q & 1 == 1)
    } as u64;
    if unit > 1023 {
        return None;
    }
    // q 는 2^53 이하라 정확하고, 두 번에 나눠 곱해도 2^unit 은 정확하다
    let pow = |e: i64| f64::from_bits(((e + 1023) as u64) << 52);
    let f = q as f64;
    Some(if unit < -1022 { f * pow(-1022) * pow(unit + 1022) } else { f * pow(unit) })
}

/// Go 의 `underscoreOK` — `_` 는 숫자 사이나 앞머리 바로 뒤에만 온다.
fn underscore_ok(s: &[u8]) -> bool {
    let mut saw = b'^';
    let mut s = s;
    if let [b'+' | b'-', r @ ..] = s {
        s = r;
    }
    let mut hex = false;
    if let [b'0', p, r @ ..] = s
        && matches!(p, b'b' | b'B' | b'o' | b'O' | b'x' | b'X')
    {
        saw = b'0';
        hex = matches!(p, b'x' | b'X');
        s = r;
    }
    for &b in s {
        if b.is_ascii_digit() || hex && b.is_ascii_hexdigit() {
            saw = b'0';
        } else if b == b'_' {
            if saw != b'0' {
                return false;
            }
            saw = b'_';
        } else {
            if saw == b'_' {
                return false;
            }
            saw = b'!';
        }
    }
    saw != b'_'
}

// ---- 날짜(parseTimestamp)

/// yaml.v3 이 받는 네 꼴 — `2006-1-2T15:4:5.9Z07:00`, 소문자 `t`, 빈칸으로 가르고 시간대가 없는 것, 날짜만.
fn is_timestamp(s: &[u8]) -> bool {
    let digits = s.iter().take_while(|b| b.is_ascii_digit()).count();
    if digits != 4 || s.get(4) != Some(&b'-') {
        return false;
    }
    let year = s[..4].iter().fold(0, |n, b| n * 10 + u32::from(b - b'0'));
    let Some((month, day, rest)) = date(&s[5..]) else { return false };
    let days = match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    if day < 1 || day > days {
        return false;
    }
    match rest {
        [] => true,
        [b'T' | b't', r @ ..] => clock(r).is_some_and(zone),
        // 빈칸은 여럿이어도 된다(탭은 안 된다)
        [b' ', r @ ..] => clock(&r[r.iter().take_while(|&&b| b == b' ').count()..]).is_some_and(<[u8]>::is_empty),
        _ => false,
    }
}

/// 한두 자리 수와 나머지.
fn two(s: &[u8]) -> Option<(u32, &[u8])> {
    let d = |b: u8| u32::from(b - b'0');
    match s {
        [a, b, r @ ..] if a.is_ascii_digit() && b.is_ascii_digit() => Some((d(*a) * 10 + d(*b), r)),
        [a, r @ ..] if a.is_ascii_digit() => Some((d(*a), r)),
        _ => None,
    }
}

fn date(s: &[u8]) -> Option<(u32, u32, &[u8])> {
    let (month, s) = two(s)?;
    let (day, s) = two(s.strip_prefix(b"-")?)?;
    Some((month, day, s))
}

/// 시·분·초와 소수 초. 나머지를 돌려준다.
fn clock(s: &[u8]) -> Option<&[u8]> {
    let (hour, s) = two(s)?;
    let (min, s) = two(s.strip_prefix(b":")?)?;
    let (sec, s) = two(s.strip_prefix(b":")?)?;
    if hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    Some(match s {
        [b'.' | b',', d, r @ ..] if d.is_ascii_digit() => &r[r.iter().take_while(|b| b.is_ascii_digit()).count()..],
        _ => s,
    })
}

/// `Z` 나 `+09:00`. 24시·60분까지 받는다.
fn zone(s: &[u8]) -> bool {
    match s {
        [b'Z'] => true,
        [b'+' | b'-', a, b, b':', c, d] if [a, b, c, d].iter().all(|b| b.is_ascii_digit()) => {
            (a - b'0') * 10 + (b - b'0') <= 24 && (c - b'0') * 10 + (d - b'0') <= 60
        }
        _ => false,
    }
}

// ---- 형 바꾸기

// `decode_*` 는 스칼라 노드를 Go 의 `bool`·`int`·`float64` 로 바꾼다(`Node.Decode`). null 이면 `None` 이고 오류가 아니다.
// 오류 글은 yaml.v3 의 것에서 머리의 `yaml: ` 를 뗀 것이다(긴 값을 7바이트에서 잘라 UTF-8 이 아닐 수 있다).
// 별칭은 따라가지 않는다(yaml.v3 은 따라간다) — 스칼라가 아닌 노드는 모두 오류다.
impl Node {
    fn scalar(&self) -> Result<(Cow<'_, [u8]>, Value<'_>), Vec<u8>> {
        if self.kind != Kind::Scalar {
            return Ok((self.tag[..].into(), Value::Time)); // 어느 형에도 맞지 않는 값
        }
        if self.tag == STR {
            return Ok((STR.into(), Value::Str(self.value.as_bytes().into())));
        }
        let (tag, value) = resolve(&self.tag, &self.value)?;
        if tag[..] == *BINARY {
            let data = base64(self.value.as_bytes()).ok_or("!!binary value contains invalid base64 data")?;
            return Ok((tag, Value::Str(data.into())));
        }
        Ok((tag, value))
    }

    fn mismatch(&self, into: &str) -> Vec<u8> {
        let mut out = format!("unmarshal errors:\n  line {}: cannot unmarshal ", self.line).into_bytes();
        out.extend(&self.tag);
        if self.tag == b"!!seq" || self.tag == b"!!map" {
            out.extend(self.value.as_bytes());
        } else {
            out.extend(b" `");
            match self.value.as_bytes() {
                v if v.len() > 10 => out.extend([&v[..7], b"..."].concat()),
                v => out.extend(v),
            }
            out.push(b'`');
        }
        out.extend(b" into ");
        out.extend(into.as_bytes());
        out
    }

    pub fn decode_bool(&self) -> Result<Option<bool>, Vec<u8>> {
        match self.scalar()?.1 {
            Value::Null => Ok(None),
            Value::Bool(b) => Ok(Some(b)),
            Value::Str(s) => match &s[..] {
                b"y" | b"Y" | b"yes" | b"Yes" | b"YES" | b"on" | b"On" | b"ON" => Ok(Some(true)),
                b"n" | b"N" | b"no" | b"No" | b"NO" | b"off" | b"Off" | b"OFF" => Ok(Some(false)),
                _ => Err(self.mismatch("bool")),
            },
            _ => Err(self.mismatch("bool")),
        }
    }

    /// 소수는 0 쪽으로 자른다. 2^63 은 가장 큰 수가 된다(Go 는 CPU 마다 다르다).
    pub fn decode_int(&self) -> Result<Option<i64>, Vec<u8>> {
        match self.scalar()?.1 {
            Value::Null => Ok(None),
            Value::Int(n) => Ok(Some(n)),
            Value::Float(f) if f <= i64::MAX as f64 => Ok(Some(f as i64)),
            _ => Err(self.mismatch("int")),
        }
    }

    pub fn decode_float(&self) -> Result<Option<f64>, Vec<u8>> {
        match self.scalar()?.1 {
            Value::Null => Ok(None),
            Value::Int(n) => Ok(Some(n as f64)),
            Value::Uint(n) => Ok(Some(n as f64)),
            Value::Float(f) => Ok(Some(f)),
            _ => Err(self.mismatch("float64")),
        }
    }

    /// 꾸밈 가운데 따옴표·블록 스칼라가 있다.
    pub(crate) fn quoted(&self) -> bool {
        self.style & (style::SINGLE_QUOTED | style::DOUBLE_QUOTED | style::LITERAL | style::FOLDED) != 0
    }
}

/// Go `base64.StdEncoding.DecodeString` — 줄바꿈은 건너뛰고, `=` 채움이 꼭 있어야 한다. 남는 비트는 보지 않는다.
fn base64(s: &[u8]) -> Option<Vec<u8>> {
    let s: Vec<u8> = s.iter().copied().filter(|b| !matches!(b, b'\r' | b'\n')).collect();
    let (quads, []) = s.as_chunks::<4>() else { return None };
    let mut out = Vec::with_capacity(quads.len() * 3);
    for (i, q) in quads.iter().enumerate() {
        let pad = match q {
            [_, _, b'=', b'='] => 2,
            [_, _, _, b'='] => 1,
            _ => 0,
        };
        if pad > 0 && i + 1 < quads.len() {
            return None;
        }
        let mut n = 0u32;
        for &b in &q[..4 - pad] {
            let v = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return None,
            };
            n = n << 6 | u32::from(v);
        }
        n <<= 6 * pad;
        out.extend(&n.to_be_bytes()[1..4 - pad]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats() {
        for (s, want) in [
            ("0x1p4", Some(16.0)),
            ("0x1.8p1", Some(3.0)),
            ("-0x.8P+1", Some(-1.0)),
            ("0x1_0p0", Some(16.0)),
            ("0x_1p0", Some(1.0)),
            ("0x10", None),
            ("0xp1", None),
            ("0x1p-1074", Some(f64::from_bits(1))),
            ("0x1p-1075", Some(0.0)),
            ("0x1.8p-1075", Some(f64::from_bits(1))),
            ("0x1.fffffffffffffp1023", Some(f64::MAX)),
            ("0x1.fffffffffffff8p1023", None),
            ("0x1p1024", None),
            ("0x1.00000000000008p0", Some(1.0)),
            ("0x1.00000000000008000000001p0", Some(1.0 + f64::EPSILON)),
            ("0x0p99999", Some(0.0)),
            ("1_0", Some(10.0)),
            ("1__0", None),
            ("1_.5", None),
            ("1e400", None),
            (".5e1", Some(5.0)),
            ("1.", Some(1.0)),
            (".", None),
            ("1e", None),
            ("+-1", None),
            ("Infinity", Some(f64::INFINITY)),
            ("-INF", Some(f64::NEG_INFINITY)),
            ("+nan", None),
            ("infi", None),
            ("", None),
        ] {
            assert_eq!(parse_float(s.as_bytes()).map(f64::to_bits), want.map(f64::to_bits), "{s}");
        }
    }

    #[test]
    fn base64_like_go() {
        assert_eq!(base64(b"eWVz").as_deref(), Some(&b"yes"[..]));
        assert_eq!(base64(b"e\nQ=\r=").as_deref(), Some(&b"y"[..]));
        assert_eq!(base64(b"eW8=").as_deref(), Some(&b"yo"[..]));
        for bad in ["e", "eQ", "eQ=", "eQ==eQ==", "=Q==", "e=Q=", "e Q==", "===="] {
            assert_eq!(base64(bad.as_bytes()), None, "{bad}");
        }
    }
}
