//! mermaid 상태도(stateDiagram·stateDiagram-v2)의 부분집합을 SVG 로 그린다. 복합 상태는 한 단계까지 그린다.
//! style·classDef·class·`:::`·click 은 쓰지 않는다(경고).

mod layout;
mod parse;
mod svg;
#[cfg(test)]
mod tests;

use crate::layered::Dir;
use crate::reader::Text;
use crate::{Diagram, Error, TextFn};

/// 상태 수의 상한.
pub const MAX_STATES: usize = 200;
/// 전이 수의 상한.
pub const MAX_TRANSITIONS: usize = 500;
/// 복합 상태 수의 상한.
pub const MAX_COMPOSITES: usize = 50;
/// 상태 하나의 설명 줄 수 상한.
pub const MAX_DESCRS: usize = 20;

/// mermaid 원문 하나를 그린다.
pub fn render(src: &[u8]) -> Result<Diagram, Error> {
    let (c, r) = parse::parse(src)?;
    let svg = svg::draw(&layout::layout(&c)?, &r.head);
    Ok(r.head.finish(svg, r.issues))
}

/// 상태의 모양.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Normal,
    /// 전이 왼끝의 `[*]`.
    Start,
    /// 전이 오른끝의 `[*]`.
    End,
    Choice,
    /// 갈래·합류 막대.
    Bar,
}

#[derive(Debug)]
struct State {
    id: String,
    kind: Kind,
    descr: Vec<Text>,
    /// 들어 있는 복합 상태의 차례.
    composite: Option<usize>,
    line: usize,
}

#[derive(Debug)]
struct Transition {
    /// 상태의 차례.
    from: usize,
    to: usize,
    label: String,
    line: usize,
}

#[derive(Debug)]
struct Composite {
    id: String,
    title: String,
    line: usize,
    /// 구성원 수.
    members: usize,
}

#[derive(Debug, Default)]
struct Chart {
    dir: Dir,
    states: Vec<State>,
    transitions: Vec<Transition>,
    composites: Vec<Composite>,
}

impl Chart {
    /// SVG 로 나가는 사용자 글자를 하나씩 넘긴다. 출력 글자 필드 목록은 여기 한곳이다.
    fn each_text(&self, f: &mut TextFn) -> Result<(), Error> {
        for s in &self.states {
            f("상태 이름", &s.id, s.line)?;
            for d in &s.descr {
                f("상태 설명", &d.text, d.line)?;
            }
        }
        for t in &self.transitions {
            f("전이 라벨", &t.label, t.line)?;
        }
        for c in &self.composites {
            f("복합 상태 이름", &c.id, c.line)?;
            f("복합 상태 설명", &c.title, c.line)?;
        }
        Ok(())
    }
}
