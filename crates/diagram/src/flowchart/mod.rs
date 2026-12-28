//! mermaid 흐름도(flowchart·graph)의 부분집합을 SVG 로 그린다. 문법의 정본은 `spec/diagrams.md` 다.
//!
//! 모르는 문법은 그리지 않고 줄 번호가 있는 오류를 돌려준다. 모양을 적는 줄(style·classDef·class·linkStyle·`:::`·설정)과 click 은
//! 쓰지 않고 그림은 그린다(경고).

mod layout;
mod parse;
mod svg;

use crate::layered::Dir;
use crate::{Diagram, Error, MAX_SOURCE, TextFn};

/// 노드 수의 상한.
pub const MAX_NODES: usize = 150;
/// 화살표 수의 상한(`A & B --> C` 는 둘).
pub const MAX_EDGES: usize = 300;
pub const MAX_SUBGRAPHS: usize = 30;
/// 화살표 길이의 상한. 더 긴 화살표는 이 길이로 그린다.
pub const MAX_LENGTH: usize = 4;

/// mermaid 원문 하나를 그린다.
pub fn render(src: &[u8]) -> Result<Diagram, Error> {
    if src.len() > MAX_SOURCE {
        return Err(Error::new(0, format!("그림 원문이 {}KB 를 넘음", MAX_SOURCE >> 10)));
    }
    let (g, issues) = parse::parse(src)?;
    let l = layout::layout(&g)?;
    Ok(Diagram { svg: svg::draw(&g, &l), caption: g.title, descr: g.acc_descr, issues })
}

/// 노드 모양.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    /// `A[글]`
    Rect,
    /// `A(글)`
    Round,
    /// `A([글])`
    Stadium,
    /// `A[[글]]`
    Subroutine,
    /// `A[(글)]`
    Cylinder,
    /// `A((글))`
    Circle,
    /// `A{글}`
    Diamond,
    /// `A{{글}}`
    Hexagon,
    /// `A[/글/]`
    Lean,
    /// `A[\글\]`
    LeanAlt,
    /// `A[/글\]`
    Trap,
    /// `A[\글/]`
    TrapAlt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stroke {
    Normal,
    Dotted,
    Thick,
    /// 배치에만 쓰고 그리지 않는다(`~~~`).
    Invisible,
}

#[derive(Debug)]
struct Node {
    id: String,
    label: String,
    shape: Shape,
    /// 들어 있는 subgraph 의 차례.
    cluster: Option<usize>,
    line: usize,
    /// 라벨을 정한 줄(나중 정의가 이긴다).
    label_line: usize,
    /// 모양·글을 적은 적이 있다.
    shaped: bool,
}

#[derive(Debug)]
struct Edge {
    /// 노드의 차례. 끝이 subgraph 면 그 묶음의 대표 노드다.
    from: usize,
    to: usize,
    from_cluster: Option<usize>,
    to_cluster: Option<usize>,
    link: Link,
    line: usize,
}

/// 화살표의 꼴과 글.
#[derive(Clone, Debug)]
struct Link {
    label: String,
    stroke: Stroke,
    /// 끝에 화살촉.
    arrow: bool,
    /// 양쪽 화살촉.
    both: bool,
    length: usize,
}

#[derive(Debug)]
struct Cluster {
    id: String,
    title: String,
    line: usize,
}

/// 읽은 그림. `*_line` 은 그 글이 나온 줄이다.
#[derive(Debug, Default)]
struct Graph {
    dir: Dir,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    clusters: Vec<Cluster>,
    title: String,
    title_line: usize,
    acc_title: String,
    acc_title_line: usize,
    acc_descr: String,
    acc_descr_line: usize,
}

impl Graph {
    /// SVG·결과로 나가는 사용자 글자를 하나씩 넘긴다. 출력 글자 필드 목록은 여기 한곳이다.
    fn each_text(&self, f: &mut TextFn) -> Result<(), Error> {
        f("Graph.Title", "frontmatter title", &self.title, self.title_line)?;
        f("Graph.AccTitle", "accTitle", &self.acc_title, self.acc_title_line)?;
        f("Graph.AccDescr", "accDescr", &self.acc_descr, self.acc_descr_line)?;
        for n in &self.nodes {
            f("Node.ID", "노드 이름", &n.id, n.line)?;
            f("Node.Label", "라벨", &n.label, n.label_line)?;
        }
        for e in &self.edges {
            f("Edge.Label", "라벨", &e.link.label, e.line)?;
        }
        for c in &self.clusters {
            f("Cluster.ID", "subgraph 이름", &c.id, c.line)?;
            f("Cluster.Title", "라벨", &c.title, c.line)?;
        }
        Ok(())
    }
}
