//! mermaid 그림을 SVG 로 그린다. Go 판 `diagram/` 을 같은 출력으로 옮긴 것이다(대응은 `PORTING.md`).
//!
//! 이 모듈은 그림 종류가 함께 쓰는 부분이다 — 공개 꼴(결과·경고·오류), 공통 상한, 종류 판별. 종류마다의 읽기·그리기는 아래 모듈이 맡는다.
//! 같은 입력은 같은 출력이다(오늘 날짜·난수·로캘·환경변수를 읽지 않는다).

pub mod classdiag;
mod entity;
pub mod er;
pub mod float;
pub mod flowchart;
mod frontmatter;
pub mod gantt;
pub mod layered;
mod lex;
mod math;
mod policy;
mod re;
mod reader;
pub mod sequence;
mod shape;
pub mod state;
mod strict;
mod svg;
mod text;
pub mod timeline;
pub mod unicode;

#[cfg(test)]
mod judge;
// 통합 시험의 도우미를 모듈 안 시험도 함께 쓴다
#[cfg(test)]
extern crate self as diagram;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod testkit;

use std::fmt;

pub use entity::*;
pub use frontmatter::*;
pub use lex::*;
pub use policy::*;
pub use svg::*;
pub use text::*;

/// 그림 하나의 원문(바이트).
pub const MAX_SOURCE: usize = 16 << 10;
/// 라벨 하나의 글자 수.
pub const MAX_LABEL: usize = 200;

/// 그리지 못한 까닭. `line` 은 원문 안의 줄(1부터, 모르면 0)이다.
#[derive(Clone, Debug, PartialEq)]
pub struct Error {
    pub line: usize,
    pub msg: String,
}

impl Error {
    pub fn new(line: usize, msg: impl Into<String>) -> Error {
        Error { line, msg: msg.into() }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line > 0 {
            write!(f, "{}번째 줄: ", self.line)?;
        }
        f.write_str(&self.msg)
    }
}

impl std::error::Error for Error {}

/// 그림은 그렸지만 쓰지 않은 줄 하나(경고).
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub line: usize,
    pub msg: String,
}

/// 그린 그림.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diagram {
    pub svg: String,
    /// frontmatter 의 title — 그림 캡션.
    pub caption: String,
    /// accDescr — 그림 설명(SVG `<title>` 에 쓴 글, 없으면 빈 글).
    pub descr: String,
    pub issues: Vec<Issue>,
}

/// 그림 원문의 종류(머리 낱말) — frontmatter·주석(`%%`)·빈 줄을 건너뛴 첫 낱말. 없으면 빈 글이다.
pub fn kind(src: &[u8]) -> &[u8] {
    let mut lines = src.split(|&b| b == b'\n').map(unicode::trim_space).peekable();
    if lines.next_if_eq(&&b"---"[..]).is_some() && !lines.any(|l| l == b"---") {
        return b""; // 닫히지 않은 frontmatter — 종류를 알 수 없다
    }
    let head = lines.find(|t| !t.is_empty() && !t.starts_with(b"%%")).unwrap_or_default();
    head.split(|b| matches!(b, b' ' | b'\t')).next().unwrap_or_default()
}

/// 경고에 넣을 원문 조각(40자까지).
pub fn clip(s: &str) -> String {
    match s.char_indices().nth(40) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_owned(),
    }
}

/// 경고에 넣을 이름 묶음.
pub fn quote(s: &str) -> String {
    format!("“{s}”")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        for (src, want) in [
            ("", ""),
            ("flowchart LR\nA-->B", "flowchart"),
            ("\n  %% 메모\n\u{A0}gantt\u{3000}x\ty", "gantt\u{3000}x"),
            ("---\ntitle: a\n --- \r\n%% x\nerDiagram\n", "erDiagram"),
            ("---\ntitle: a\nerDiagram\n", ""),
            ("%% a\n---\ngantt", "---"),
        ] {
            assert_eq!(kind(src.as_bytes()), want.as_bytes(), "{src:?}");
        }
        assert_eq!(kind(b"\xff\xfe pie"), b"\xff\xfe");
    }

    #[test]
    fn clips() {
        assert_eq!(clip(&"가".repeat(40)), "가".repeat(40));
        assert_eq!(clip(&"가".repeat(41)), "가".repeat(40) + "…");
        assert_eq!(quote("a"), "“a”");
        assert_eq!(Error::new(3, "x").to_string(), "3번째 줄: x");
        assert_eq!(Error::new(0, "x").to_string(), "x");
    }
}
