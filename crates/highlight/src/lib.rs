//! 코드 블록을 토큰으로 나누고 색 class 를 준다. Go 판이 쓰는 chroma v2.23.1 의 렉서·상태 기계·HTML 포매터 가운데
//! mdoc 이 부르는 것을 옮겼다. 규칙은 chroma 에서 뽑은 `rules.txt` 다(태그 `go-final` 의 `porting/rsdata` 가 만들었다).
//!
//! ```
//! let lexer = highlight::get("go").unwrap();
//! let tokens = lexer.tokenise(b"package a\n").unwrap();
//! assert_eq!(highlight::to_html(&tokens, "hl-"), "<span class=\"hl-kn\">package</span><span class=\"hl-w\"> </span>\
//!     <span class=\"hl-nx\">a</span><span class=\"hl-w\">\n</span>");
//! ```

mod clock;
mod glob;
mod gomem;
mod html;
mod lexer;
mod raku;
mod re;
mod registry;
mod rules;
mod token;

use std::fmt;
use std::time::Duration;

use clock::Deadline;

pub use html::to_html;
pub use registry::go_lower;
pub use token::{Str, Token, TokenType};

/// 토큰으로 나누지 못한 까닭. Go 판은 같은 자리에서 panic 이 나거나 끝나지 않는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(String);

impl Error {
    pub(crate) fn new(msg: impl Into<String>) -> Error {
        Error(msg.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// 언어 하나의 렉서와, 그것을 꺼낸 등록부.
#[derive(Clone, Copy)]
pub struct Lexer(&'static rules::Def, &'static registry::Registry);

impl Lexer {
    pub fn name(&self) -> &'static str {
        self.0.name
    }

    pub fn aliases(&self) -> &'static [&'static str] {
        &self.0.aliases
    }

    /// 글을 토큰으로 나눈다(`Tokenise(nil, code)` 를 끝까지 돈 것). UTF-8 이 아닌 바이트는 하나마다 U+FFFD 가 된다.
    pub fn tokenise(&self, code: &[u8]) -> Result<Vec<Token>, Error> {
        lexer::tokenise(self.1, self.0, Str::new(&decode(code)), Deadline::NONE)
    }

    /// [`tokenise`](Self::tokenise) 와 같되 `limit` 이 지나면 그만두고 오류를 낸다. 시계는 규칙 몇 개마다 보고 정규식 하나는 도중에 끊지
    /// 못하므로, 그만큼은 넘을 수 있다.
    pub fn tokenise_within(&self, code: &[u8], limit: Duration) -> Result<Vec<Token>, Error> {
        lexer::tokenise(self.1, self.0, Str::new(&decode(code)), Deadline::after(limit))
    }
}

impl fmt::Debug for Lexer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Lexer({:?})", self.0.name)
    }
}

impl PartialEq for Lexer {
    fn eq(&self, other: &Lexer) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for Lexer {}

/// Go `[]rune(s)` 처럼 읽는다.
fn decode(code: &[u8]) -> String {
    let mut out = String::with_capacity(code.len());
    let mut rest = code;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                return out;
            }
            Err(e) => {
                let (ok, bad) = rest.split_at(e.valid_up_to());
                out.push_str(std::str::from_utf8(ok).unwrap_or_default());
                out.push('\u{fffd}');
                rest = &bad[1..];
            }
        }
    }
}

/// 렉서를 찾는 등록부. 한 렉서가 글 안의 다른 언어로 넘어갈 때도 그 렉서를 꺼낸 등록부에서 찾는다.
///
/// 이 모듈의 함수([`get`] 등)는 chroma 의 등록부 그대로를 쓴다.
pub struct Registry(registry::Registry);

impl Registry {
    /// chroma 의 등록부에서 이름이 `off` 에 든 렉서를 뺀 것. HTTP 렉서는 chroma 와 달리 본문을 잃지 않는다.
    pub fn without(off: &[&str]) -> Registry {
        let all = registry::registry().defs.iter().copied();
        Registry(registry::Registry::new(all.filter(|d| !off.contains(&d.name)).collect(), true))
    }

    /// 이름·별칭·확장자·파일 이름으로 찾는다(`Get`).
    pub fn get(&'static self, name: &str) -> Option<Lexer> {
        self.0.get(name).map(|d| Lexer(d, &self.0))
    }

    /// 파일 이름으로 찾는다(`Match`).
    pub fn match_filename(&'static self, name: &str) -> Option<Lexer> {
        self.0.match_filename(name).map(|d| Lexer(d, &self.0))
    }

    /// 내용으로 짐작한다(`Analyse`).
    pub fn analyse(&'static self, text: &str) -> Option<Lexer> {
        self.0.analyse(text).map(|d| Lexer(d, &self.0))
    }

    /// 모든 렉서. 등록부의 차례다.
    pub fn lexers(&'static self) -> impl Iterator<Item = Lexer> {
        self.0.defs.iter().map(|d| Lexer(d, &self.0))
    }
}

/// 이름·별칭·확장자·파일 이름으로 찾는다(`lexers.Get`).
pub fn get(name: &str) -> Option<Lexer> {
    let r = registry::registry();
    r.get(name).map(|d| Lexer(d, r))
}

/// 파일 이름으로 찾는다(`lexers.Match`).
pub fn match_filename(name: &str) -> Option<Lexer> {
    let r = registry::registry();
    r.match_filename(name).map(|d| Lexer(d, r))
}

/// 내용으로 짐작한다(`lexers.Analyse`).
pub fn analyse(text: &str) -> Option<Lexer> {
    let r = registry::registry();
    r.analyse(text).map(|d| Lexer(d, r))
}

/// 모든 렉서. 등록부의 차례다.
pub fn lexers() -> impl Iterator<Item = Lexer> {
    let r = registry::registry();
    r.defs.iter().map(move |d| Lexer(d, r))
}

/// 모든 이름과 별칭(`lexers.Names(true)`). 글자 차례다.
pub fn names() -> Vec<&'static str> {
    let mut out: Vec<_> = lexers().flat_map(|l| std::iter::once(l.name()).chain(l.aliases().iter().copied())).collect();
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests;
