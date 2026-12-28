//! Go 표준 꾸러미 `flag` 가운데 이 도구가 쓰는 것 — 글과 참거짓 옵션, `ContinueOnError` 의 오류 문구, 쓰는 법의 꼴. 옵션의 기본값은 모두 0 값이라
//! 쓰는 법에 `(default …)` 를 붙이는 길은 없다.

use mdoc::gotext::quote;

use crate::{Stop, stdio};

pub enum Value {
    Text(Vec<u8>),
    Bool(bool),
}

struct Flag {
    name: &'static str,
    usage: &'static str,
    value: Value,
}

/// 하위 명령 하나의 옵션들.
pub struct FlagSet {
    name: &'static str,
    line: &'static str,
    /// 이름 순 — 쓰는 법에 이 차례로 보인다.
    flags: Vec<Flag>,
}

impl FlagSet {
    /// `flags` 는 이름 순으로 준다.
    pub fn new(name: &'static str, line: &'static str, flags: Vec<(&'static str, Value, &'static str)>) -> Self {
        debug_assert!(flags.is_sorted_by_key(|f| f.0));
        Self { name, line, flags: flags.into_iter().map(|(name, value, usage)| Flag { name, usage, value }).collect() }
    }

    /// 옵션을 읽고 남은 인자를 돌려준다. 옵션이 아닌 첫 인자나 `--` 에서 멈춘다.
    pub fn parse<'a>(&mut self, mut args: &'a [Vec<u8>]) -> Result<&'a [Vec<u8>], Stop> {
        while let Some((s, rest)) = args.split_first() {
            if s.len() < 2 || s[0] != b'-' {
                break;
            }
            args = rest;
            if s == b"--" {
                break;
            }
            let body = &s[if s[1] == b'-' { 2 } else { 1 }..];
            if matches!(body[0], b'-' | b'=') {
                return Err(self.fail(&[b"bad flag syntax: ", s]));
            }
            let (name, value) = match body.iter().position(|&c| c == b'=') {
                Some(i) => (&body[..i], Some(&body[i + 1..])),
                None => (body, None),
            };
            let Some(i) = self.flags.iter().position(|f| f.name.as_bytes() == name) else {
                if matches!(name, b"help" | b"h") {
                    self.usage();
                    return Err(Stop::Help);
                }
                return Err(self.fail(&[b"flag provided but not defined: -", name]));
            };
            match (&mut self.flags[i].value, value) {
                (Value::Bool(b), None) => *b = true,
                (Value::Bool(b), Some(v)) => match parse_bool(v) {
                    Some(v) => *b = v,
                    None => {
                        let why = [b"invalid boolean value ", quote(v).as_bytes(), b" for -", name, b": parse error"].concat();
                        return Err(self.fail(&[&why]));
                    }
                },
                (Value::Text(t), Some(v)) => *t = v.to_vec(),
                (Value::Text(t), None) => match args.split_first() {
                    Some((v, rest)) => (*t, args) = (v.clone(), rest),
                    None => return Err(self.fail(&[b"flag needs an argument: -", name])),
                },
            }
        }
        Ok(args)
    }

    pub fn text(&self, name: &str) -> &[u8] {
        self.flags
            .iter()
            .find_map(|f| if let (true, Value::Text(t)) = (f.name == name, &f.value) { Some(&t[..]) } else { None })
            .unwrap_or_default()
    }

    pub fn is_set(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f.name == name && matches!(f.value, Value::Bool(true)))
    }

    /// 쓰는 법을 stderr 에 낸다.
    pub fn usage(&self) {
        stdio::stderr(format!("itda-markdown {} — {}\n", self.name, self.line).as_bytes());
        for f in &self.flags {
            let kind = if matches!(f.value, Value::Text(_)) { " string" } else { "" };
            stdio::stderr(format!("  -{}{kind}\n    \t{}\n", f.name, f.usage).as_bytes());
        }
    }

    /// 오류를 쓰는 법 앞에 한 번 보인다. 부르는 쪽이 끝낼 때 한 번 더 보인다.
    fn fail(&self, why: &[&[u8]]) -> Stop {
        let why = why.concat();
        stdio::stderr(&[&why[..], b"\n"].concat());
        self.usage();
        Stop::Fail(why)
    }
}

/// `strconv.ParseBool`.
fn parse_bool(s: &[u8]) -> Option<bool> {
    match s {
        b"1" | b"t" | b"T" | b"true" | b"TRUE" | b"True" => Some(true),
        b"0" | b"f" | b"F" | b"false" | b"FALSE" | b"False" => Some(false),
        _ => None,
    }
}
