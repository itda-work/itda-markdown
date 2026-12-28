//! mermaid ER 다이어그램(erDiagram)의 부분집합을 SVG 로 그린다. 엔티티는 속성 표가 든 상자, 관계는 양끝에 까마귀발 기호가 놓인 선이다.
//! style·classDef·class·`:::` 는 쓰지 않는다(경고).

mod layout;
mod parse;
mod svg;
#[cfg(test)]
mod tests;

use crate::layered::Dir;
use crate::reader::Text;
use crate::{Diagram, Error, TextFn};

/// 엔티티 수의 상한.
pub const MAX_ENTITIES: usize = 100;
/// 관계 수의 상한.
pub const MAX_RELATIONS: usize = 300;
/// 엔티티 하나의 속성 수 상한.
pub const MAX_ATTRS_PER_ENTITY: usize = 50;
/// 속성 합계의 상한.
pub const MAX_ATTRS: usize = 1000;

/// mermaid 원문 하나를 그린다.
pub fn render(src: &[u8]) -> Result<Diagram, Error> {
    let (c, r) = parse::parse(src)?;
    let svg = svg::draw(&c, &layout::layout(&c)?, &r.head);
    Ok(r.head.finish(svg, r.issues))
}

/// 관계 한끝의 수량.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Card {
    /// `|o`·`o|`
    ZeroOrOne,
    /// `||`
    ExactlyOne,
    /// `}o`·`o{`
    ZeroOrMore,
    /// `}|`·`|{`
    OneOrMore,
}

#[derive(Debug)]
struct Attribute {
    /// 타입(`?` 까지).
    ty: String,
    name: String,
    /// 쉼표로 이은 키(`PK,FK`).
    keys: String,
    comment: String,
    line: usize,
}

#[derive(Debug)]
struct Entity {
    /// 원문 이름(참조에 쓴다).
    id: String,
    name: String,
    /// 있으면 이름 대신 머리에 적는다.
    alias: Text,
    attrs: Vec<Attribute>,
    line: usize,
}

#[derive(Debug)]
struct Relation {
    /// 엔티티의 차례.
    a: usize,
    b: usize,
    left: Card,
    right: Card,
    /// `--`(식별 — 실선)인지. `..` 는 점선이다.
    identifying: bool,
    role: String,
    line: usize,
}

#[derive(Debug, Default)]
struct Chart {
    dir: Dir,
    entities: Vec<Entity>,
    relations: Vec<Relation>,
}

impl Chart {
    /// SVG 로 나가는 사용자 글자를 하나씩 넘긴다. 출력 글자 필드 목록은 여기 한곳이다(키는 PK·FK·UK 뿐이라 뺀다).
    fn each_text(&self, f: &mut TextFn) -> Result<(), Error> {
        for e in &self.entities {
            for (v, line) in [(&e.id, e.line), (&e.name, e.line), (&e.alias.text, e.alias.line)] {
                f("엔티티 이름", v, line)?;
            }
            for a in &e.attrs {
                for v in [&a.ty, &a.name, &a.comment] {
                    f("속성", v, a.line)?;
                }
            }
        }
        for r in &self.relations {
            f("역할", &r.role, r.line)?;
        }
        Ok(())
    }
}
