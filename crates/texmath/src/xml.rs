//! Go `encoding/xml` 디코더 가운데 `sanitize` 가 쓰는 만큼(Strict, `Entity = HTMLEntity`).
//! 오류는 까닭을 가리지 않는다 — 부르는 쪽이 한 문장으로만 알린다.

use std::collections::HashMap;

use crate::tables::{HTML_ENTITY, NAME_FIRST, NAME_REST};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Name {
    /// 이름공간. 선언이 있으면 그 주소, 없으면 적힌 머리말 그대로다.
    pub space: String,
    pub local: String,
}

pub(crate) enum Token {
    Start(Name, Vec<(Name, String)>),
    End,
    Text(String),
    /// 주석·처리 명령·선언
    Other,
}

/// XML 로 읽을 수 없음.
#[derive(Debug)]
pub(crate) struct Bad;

type Res<T> = Result<T, Bad>;

struct Open {
    name: Name,
    /// 이 요소가 바꾼 이름공간의 옛 값
    ns: Vec<(String, Option<String>)>,
}

pub(crate) struct Decoder<'a> {
    b: &'a [u8],
    i: usize,
    ns: HashMap<String, String>,
    stack: Vec<Open>,
    /// `<a/>` 의 닫는 토큰을 아직 내지 않았다
    pending: Option<Name>,
}

impl<'a> Decoder<'a> {
    pub(crate) fn new(s: &'a str) -> Self {
        Decoder { b: s.as_bytes(), i: 0, ns: HashMap::new(), stack: Vec::new(), pending: None }
    }

    /// 다음 토큰. 끝이면 `None`, 닫히지 않은 요소를 두고 끝나면 오류다.
    pub(crate) fn token(&mut self) -> Res<Option<Token>> {
        if let Some(name) = self.pending.take() {
            return self.end(&name).map(Some);
        }
        let Some(&c) = self.b.get(self.i) else {
            return if self.stack.is_empty() { Ok(None) } else { Err(Bad) };
        };
        if c != b'<' {
            return Ok(Some(Token::Text(self.text(None, false)?)));
        }
        self.i += 1;
        match self.must()? {
            b'/' => {
                let name = self.nsname()?;
                self.space();
                if self.must()? != b'>' {
                    return Err(Bad);
                }
                self.end(&name).map(Some)
            }
            b'?' => {
                let target = self.name()?;
                self.space();
                let from = self.i;
                let len = self.b[from..].windows(2).position(|w| w == b"?>").ok_or(Bad)?;
                self.i += len + 2;
                if target == "xml" {
                    self.xml_decl(from, len)?;
                }
                Ok(Some(Token::Other))
            }
            b'!' => self.bang().map(Some),
            _ => {
                self.i -= 1;
                self.start().map(Some)
            }
        }
    }

    /// `<?xml …?>` 의 판과 인코딩. Go 는 1.0 과 utf-8 만 받는다.
    fn xml_decl(&self, from: usize, len: usize) -> Res<()> {
        let s = std::str::from_utf8(&self.b[from..from + len]).map_err(|_| Bad)?;
        let (ver, enc) = (proc_inst("version", s), proc_inst("encoding", s));
        let ok = (ver.is_empty() || ver == "1.0") && (enc.is_empty() || enc.eq_ignore_ascii_case("utf-8"));
        if ok { Ok(()) } else { Err(Bad) }
    }

    fn bang(&mut self) -> Res<Token> {
        match self.must()? {
            b'-' => {
                if self.must()? != b'-' {
                    return Err(Bad);
                }
                let (mut b0, mut b1) = (0, 0);
                loop {
                    let c = self.must()?;
                    if b0 == b'-' && b1 == b'-' {
                        return if c == b'>' { Ok(Token::Other) } else { Err(Bad) };
                    }
                    (b0, b1) = (b1, c);
                }
            }
            b'[' => {
                for want in b"CDATA[" {
                    if self.must()? != *want {
                        return Err(Bad);
                    }
                }
                Ok(Token::Text(self.text(None, true)?))
            }
            _ => {
                // <!DOCTYPE …>. 어떤 내용이든 부르는 쪽은 거부하므로 끝만 찾는다: 따옴표 밖에서 < > 의 짝을 센다
                let (mut quote, mut depth) = (0, 0);
                loop {
                    let c = self.must()?;
                    match c {
                        _ if quote != 0 => {
                            if c == quote {
                                quote = 0;
                            }
                        }
                        b'>' if depth == 0 => return Ok(Token::Other),
                        b'>' => depth -= 1,
                        b'\'' | b'"' => quote = c,
                        b'<' if self.b[self.i..].starts_with(b"!--") => {
                            let from = self.i + 3;
                            let n = self.b[from..].windows(3).position(|w| w == b"-->").ok_or(Bad)?;
                            self.i = from + n + 3;
                        }
                        b'<' => depth += 1,
                        _ => {}
                    }
                }
            }
        }
    }

    fn start(&mut self) -> Res<Token> {
        let raw = self.nsname()?;
        let mut attrs: Vec<(Name, String)> = Vec::new();
        loop {
            self.space();
            match self.must()? {
                b'/' => {
                    if self.must()? != b'>' {
                        return Err(Bad);
                    }
                    self.pending = Some(raw.clone());
                    break;
                }
                b'>' => break,
                _ => self.i -= 1,
            }
            let name = self.nsname()?;
            self.space();
            if self.must()? != b'=' {
                return Err(Bad);
            }
            self.space();
            let q = self.must()?;
            if q != b'"' && q != b'\'' {
                return Err(Bad);
            }
            attrs.push((name, self.text(Some(q), false)?));
        }
        // 이름공간 선언은 같은 요소의 이름에도 든다
        let mut old = Vec::new();
        for (n, v) in &attrs {
            let key = match (n.space.as_str(), n.local.as_str()) {
                ("xmlns", local) => local,
                ("", "xmlns") => "",
                _ => continue,
            };
            old.push((key.to_owned(), self.ns.insert(key.to_owned(), v.clone())));
        }
        let mut name = raw.clone();
        self.translate(&mut name, true);
        for (n, _) in &mut attrs {
            self.translate(n, false);
        }
        self.stack.push(Open { name: raw, ns: old });
        Ok(Token::Start(name, attrs))
    }

    fn end(&mut self, name: &Name) -> Res<Token> {
        let open = self.stack.pop().ok_or(Bad)?;
        if open.name != *name {
            return Err(Bad);
        }
        for (k, v) in open.ns.into_iter().rev() {
            match v {
                Some(v) => self.ns.insert(k, v),
                None => self.ns.remove(&k),
            };
        }
        Ok(Token::End)
    }

    fn translate(&self, n: &mut Name, element: bool) {
        if n.space == "xmlns" || (n.space.is_empty() && (!element || n.local == "xmlns")) {
            return;
        }
        if n.space == "xml" {
            n.space = "http://www.w3.org/XML/1998/namespace".to_owned();
        }
        if let Some(v) = self.ns.get(&n.space) {
            n.space.clone_from(v);
        }
    }

    fn must(&mut self) -> Res<u8> {
        let c = *self.b.get(self.i).ok_or(Bad)?;
        self.i += 1;
        Ok(c)
    }

    fn space(&mut self) {
        while matches!(self.b.get(self.i), Some(b' ' | b'\r' | b'\n' | b'\t')) {
            self.i += 1;
        }
    }

    /// 글을 읽는다. `quote` 면 그 따옴표까지(속성값), `cdata` 면 `]]>` 까지, 아니면 다음 `<` 나 끝까지.
    fn text(&mut self, quote: Option<u8>, cdata: bool) -> Res<String> {
        let mut out = Vec::new();
        let (mut b0, mut b1) = (0u8, 0u8);
        loop {
            // 끝은 따옴표 안이어도 여기서는 오류가 아니다(Go 와 같다) — 뒤이어 읽는 쪽이 끝에 걸린다
            let Some(&c) = self.b.get(self.i) else {
                if cdata {
                    return Err(Bad);
                }
                break;
            };
            self.i += 1;
            if quote.is_none() && b0 == b']' && b1 == b']' && c == b'>' {
                if !cdata {
                    return Err(Bad);
                }
                out.truncate(out.len() - 2);
                break;
            }
            if c == b'<' && !cdata {
                if quote.is_some() {
                    return Err(Bad);
                }
                self.i -= 1;
                break;
            }
            if Some(c) == quote {
                break;
            }
            if c == b'&' && !cdata {
                let ch = self.entity()?;
                out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                (b0, b1) = (0, 0);
                continue;
            }
            match c {
                b'\r' => out.push(b'\n'),
                b'\n' if b1 == b'\r' => {} // \r\n 은 이미 \n 으로 적었다
                _ => out.push(c),
            }
            (b0, b1) = (b1, c);
        }
        let s = String::from_utf8(out).map_err(|_| Bad)?;
        if s.chars().all(in_range) { Ok(s) } else { Err(Bad) }
    }

    /// `&` 뒤를 읽는다. 모르는 엔티티·`;` 없는 것은 오류다.
    fn entity(&mut self) -> Res<char> {
        if self.b.get(self.i) == Some(&b'#') {
            self.i += 1;
            let hex = self.b.get(self.i) == Some(&b'x');
            self.i += usize::from(hex);
            let from = self.i;
            let digit = |c: &u8| if hex { c.is_ascii_hexdigit() } else { c.is_ascii_digit() };
            self.i += self.b[from..].iter().take_while(|c| digit(c)).count();
            let s = std::str::from_utf8(&self.b[from..self.i]).map_err(|_| Bad)?;
            if self.must()? != b';' {
                return Err(Bad);
            }
            let n = u64::from_str_radix(s, if hex { 16 } else { 10 }).map_err(|_| Bad)?;
            let n = u32::try_from(n).ok().filter(|n| *n <= 0x10FFFF).ok_or(Bad)?;
            return Ok(char::from_u32(n).unwrap_or(char::REPLACEMENT_CHARACTER)); // 서로게이트는 Go 의 string(rune) 처럼
        }
        let name = self.name()?;
        if self.must()? != b';' {
            return Err(Bad);
        }
        match name.as_str() {
            "apos" => Ok('\''),
            n => HTML_ENTITY.binary_search_by(|(k, _)| (*k).cmp(n)).map(|i| HTML_ENTITY[i].1).map_err(|_| Bad),
        }
    }

    fn nsname(&mut self) -> Res<Name> {
        let s = self.name()?;
        if s.matches(':').count() > 1 {
            return Err(Bad);
        }
        Ok(match s.split_once(':') {
            Some((space, local)) if !space.is_empty() && !local.is_empty() => {
                Name { space: space.to_owned(), local: local.to_owned() }
            }
            _ => Name { space: String::new(), local: s },
        })
    }

    fn name(&mut self) -> Res<String> {
        let from = self.i;
        let ok = |c: u8| c >= 0x80 || c.is_ascii_alphanumeric() || matches!(c, b'_' | b':' | b'.' | b'-');
        while ok(*self.b.get(self.i).ok_or(Bad)?) {
            self.i += 1;
        }
        let s = std::str::from_utf8(&self.b[from..self.i]).map_err(|_| Bad)?;
        if is_name(s) { Ok(s.to_owned()) } else { Err(Bad) }
    }
}

fn is_name(s: &str) -> bool {
    let first = |c: char| match c {
        'A'..='Z' | 'a'..='z' | '_' | ':' => true,
        _ => within(NAME_FIRST, c),
    };
    let rest = |c: char| match c {
        'A'..='Z' | 'a'..='z' | '0'..='9' | '_' | ':' | '.' | '-' => true,
        _ => within(NAME_REST, c),
    };
    let mut it = s.chars();
    it.next().is_some_and(first) && it.all(rest)
}

fn within(table: &[(char, char)], c: char) -> bool {
    let i = table.partition_point(|&(_, hi)| hi < c);
    table.get(i).is_some_and(|&(lo, _)| lo <= c)
}

fn in_range(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// Go 의 `procInst`: `param="…"` 의 값. 없으면 빈 글.
fn proc_inst<'s>(param: &str, s: &'s str) -> &'s str {
    let key = format!("{param}=");
    let mut rest = s;
    while let Some(at) = rest.find(&key) {
        let mut after = rest[at + key.len()..].chars();
        match after.next() {
            Some(q @ ('"' | '\'')) => return after.as_str().split_once(q).map_or("", |(v, _)| v),
            Some(_) => rest = after.as_str(),
            None => break,
        }
    }
    ""
}
