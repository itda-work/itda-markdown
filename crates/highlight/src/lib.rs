//! 코드 블록을 토큰으로 나누고 색 class 를 준다. Go 판이 쓰는 chroma v2.23.1 의 렉서·상태 기계·HTML 포매터 가운데
//! mdoc 이 부르는 것을 옮겼다. 규칙은 chroma 에서 뽑은 `rules.txt` 다(`just rs-data`).
//!
//! ```
//! let lexer = highlight::get("go").unwrap();
//! let tokens = lexer.tokenise(b"package a\n").unwrap();
//! assert_eq!(highlight::to_html(&tokens, "hl-"), "<span class=\"hl-kn\">package</span><span class=\"hl-w\"> </span>\
//!     <span class=\"hl-nx\">a</span><span class=\"hl-w\">\n</span>");
//! ```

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

pub use html::to_html;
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

/// 언어 하나의 렉서.
#[derive(Clone, Copy)]
pub struct Lexer(&'static rules::Def);

impl Lexer {
    pub fn name(&self) -> &'static str {
        self.0.name
    }

    pub fn aliases(&self) -> &'static [&'static str] {
        &self.0.aliases
    }

    /// 글을 토큰으로 나눈다(`Tokenise(nil, code)` 를 끝까지 돈 것). UTF-8 이 아닌 바이트는 하나마다 U+FFFD 가 된다.
    pub fn tokenise(&self, code: &[u8]) -> Result<Vec<Token>, Error> {
        lexer::tokenise(self.0, Str::new(&decode(code)))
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

/// 이름·별칭·확장자·파일 이름으로 찾는다(`lexers.Get`).
pub fn get(name: &str) -> Option<Lexer> {
    registry::registry().get(name).map(Lexer)
}

/// 파일 이름으로 찾는다(`lexers.Match`).
pub fn match_filename(name: &str) -> Option<Lexer> {
    registry::registry().match_filename(name).map(Lexer)
}

/// 내용으로 짐작한다(`lexers.Analyse`).
pub fn analyse(text: &str) -> Option<Lexer> {
    registry::registry().analyse(text).map(Lexer)
}

/// 모든 렉서. 등록부의 차례다.
pub fn lexers() -> impl Iterator<Item = Lexer> {
    registry::registry().defs.iter().map(Lexer)
}

/// 모든 이름과 별칭(`lexers.Names(true)`). 글자 차례다.
pub fn names() -> Vec<&'static str> {
    let mut out: Vec<_> = lexers().flat_map(|l| std::iter::once(l.name()).chain(l.aliases().iter().copied())).collect();
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests;
