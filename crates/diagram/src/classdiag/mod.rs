//! mermaid 클래스도(classDiagram·classDiagram-v2)의 부분집합을 SVG 로 그린다. 클래스는 이름·속성·메서드 세 칸 상자다.
//! style·classDef·cssClass·`:::`·click·link·callback 은 쓰지 않는다(경고).

mod generic;
mod layout;
mod member;
mod names;
mod parse;
mod svg;
#[cfg(test)]
mod tests;

use crate::layered::Dir;
use crate::reader::Text;
use crate::{Diagram, Error, TextFn};

/// 클래스 수의 상한.
pub const MAX_CLASSES: usize = 200;
/// 관계 수의 상한.
pub const MAX_RELATIONS: usize = 500;
/// 클래스 하나의 멤버 수 상한(속성 + 메서드).
pub const MAX_MEMBERS: usize = 50;
/// 양끝 수량 글 하나의 글자 수 상한.
pub const MAX_CARD: usize = 20;

/// mermaid 원문 하나를 그린다.
pub fn render(src: &[u8]) -> Result<Diagram, Error> {
    let (c, r) = parse::parse(src)?;
    let svg = svg::draw(&c, &layout::layout(&c)?, &r.head);
    Ok(r.head.finish(svg, r.issues))
}

/// 관계 끝의 모양.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    None,
    /// `<|` — 속이 빈 삼각형.
    Extension,
    /// `*` — 채운 마름모.
    Composition,
    /// `o` — 속이 빈 마름모.
    Aggregation,
    /// `<` — 화살촉.
    Dependency,
}

/// 멤버의 분류자.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Classifier {
    Plain,
    /// `$` — 밑줄.
    Static,
    /// `*` — 기울임.
    Abstract,
}

#[derive(Debug)]
struct Member {
    text: String,
    classifier: Classifier,
    line: usize,
}

#[derive(Debug)]
struct Class {
    name: String,
    /// 제네릭 인자(없으면 빈 글).
    generic: String,
    annotation: Option<Text>,
    attrs: Vec<Member>,
    methods: Vec<Member>,
    line: usize,
}

#[derive(Debug)]
struct Relation {
    /// 클래스의 차례.
    from: usize,
    to: usize,
    /// 왼끝·오른끝의 모양.
    ends: [End; 2],
    dotted: bool,
    label: String,
    /// 왼쪽·오른쪽 수량 글(없으면 빈 글).
    cards: [String; 2],
    line: usize,
}

#[derive(Debug, Default)]
struct Chart {
    dir: Dir,
    classes: Vec<Class>,
    relations: Vec<Relation>,
}

impl Chart {
    /// SVG 로 나가는 사용자 글자를 하나씩 넘긴다. 출력 글자 필드 목록은 여기 한곳이다.
    fn each_text(&self, f: &mut TextFn) -> Result<(), Error> {
        for c in &self.classes {
            f("클래스 이름", &c.name, c.line)?;
            f("제네릭 인자", &c.generic, c.line)?;
            if let Some(a) = &c.annotation {
                f("주석 이름", &a.text, a.line)?;
            }
            for m in c.attrs.iter().chain(&c.methods) {
                f("멤버", &m.text, m.line)?;
            }
        }
        for r in &self.relations {
            f("관계 라벨", &r.label, r.line)?;
            f("왼쪽 수량 글", &r.cards[0], r.line)?;
            f("오른쪽 수량 글", &r.cards[1], r.line)?;
        }
        Ok(())
    }
}
