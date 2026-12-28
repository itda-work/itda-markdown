//! ER 의 상자 크기(머리 + 타입·이름·키·설명 열의 표)를 정해 공통 배치에 넘기고, 관계 끝 기호의 자리를 잡는다.

use super::{Card, Chart, Entity};
use crate::layered::{self, EdgePath, Pt};
use crate::math::{max, min};
use crate::{Error, LINE_H, lines_w, wrap_label};

/// 머리 이름의 줄 너비.
const NAME_WRAP: f64 = 220.0;
/// 타입·이름 칸의 줄 너비.
const CELL_WRAP: f64 = 180.0;
const COMMENT_WRAP: f64 = 200.0;
const ROLE_WRAP: f64 = 140.0;
/// 칸 안 글자의 좌우 여백(한쪽).
pub(super) const CELL_PAD_X: f64 = 8.0;
/// 속성 줄의 위아래 여백(한쪽).
pub(super) const ROW_PAD_Y: f64 = 3.0;
const HEAD_PAD_Y: f64 = 6.0;
const NAME_PAD_X: f64 = 12.0;
/// 속성 없는 상자의 최소 너비.
const BARE_MIN_W: f64 = 100.0;
const BARE_PAD_Y: f64 = 14.0;
const NODE_SEP: f64 = 56.0;
/// 양끝 기호가 들어가는 계층 사이.
const RANK_SEP: f64 = 72.0;
/// 끝 기호가 상자 테두리에서 선을 따라 차지하는 길이.
const MARK_LEN: f64 = 25.0;
/// 끝 기호의 반 너비.
pub(super) const MARK_HALF: f64 = 8.0;
/// 자기 관계 고리가 상자 끝보다 더 나가는 거리.
const LOOP_OUT: f64 = 22.0;
const MARGIN: f64 = 8.0;

/// 표의 열.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Column {
    /// 타입·이름.
    Main,
    Key,
    Comment,
}

/// 엔티티 상자.
#[derive(Default)]
pub(super) struct Box {
    pub w: f64,
    pub h: f64,
    /// 머리 이름 줄.
    pub name: Vec<String>,
    pub head_h: f64,
    /// 열과 그 너비.
    pub cols: Vec<(Column, f64)>,
    pub rows: Vec<Row>,
}

/// 속성 하나 — 열마다의 줄.
pub(super) struct Row {
    pub h: f64,
    pub cells: Vec<Vec<String>>,
}

/// 관계 한끝의 기호 자리 — 상자 테두리의 점과 바깥으로 가는 단위 벡터.
#[derive(Clone, Copy)]
pub(super) struct End {
    pub tip: Pt,
    pub ux: f64,
    pub uy: f64,
    pub card: Card,
}

impl End {
    /// 테두리에서 선을 따라 `d` 만큼 나간 점.
    pub fn at(&self, d: f64) -> Pt {
        Pt::new(self.tip.x + self.ux * d, self.tip.y + self.uy * d)
    }

    /// `p` 에서 선의 옆으로 `s` 만큼 간 점.
    pub fn side(&self, p: Pt, s: f64) -> Pt {
        Pt::new(p.x - self.uy * s, p.y + self.ux * s)
    }
}

pub(super) struct Laid {
    pub w: f64,
    pub h: f64,
    pub boxes: Vec<Box>,
    /// 상자의 가운데.
    pub at: Vec<Pt>,
    pub edges: Vec<EdgePath>,
    /// 관계마다 A 쪽·B 쪽 끝.
    pub ends: Vec<[End; 2]>,
}

fn entity_box(e: &Entity) -> Box {
    let name = wrap_label(if e.alias.text.is_empty() { &e.name } else { &e.alias.text }, NAME_WRAP);
    let name_w = lines_w(&name) + 2.0 * NAME_PAD_X;
    let name_h = name.len() as f64 * LINE_H;
    if e.attrs.is_empty() {
        let h = (name_h + 2.0 * BARE_PAD_Y).ceil();
        return Box { w: max(name_w, BARE_MIN_W).ceil(), h, name, head_h: h, ..Box::default() };
    }
    let head_h = name_h + 2.0 * HEAD_PAD_Y;
    let mut cols = vec![(Column::Main, 0.0); 2];
    if e.attrs.iter().any(|a| !a.keys.is_empty()) {
        cols.push((Column::Key, 0.0));
    }
    if e.attrs.iter().any(|a| !a.comment.is_empty()) {
        cols.push((Column::Comment, 0.0));
    }
    let mut rows = Vec::with_capacity(e.attrs.len());
    for a in &e.attrs {
        let mut cells = vec![wrap_label(&a.ty, CELL_WRAP), wrap_label(&a.name, CELL_WRAP)];
        cells.extend(cols[2..].iter().map(|(c, _)| match c {
            Column::Key => vec![a.keys.clone()],
            _ => wrap_label(&a.comment, COMMENT_WRAP),
        }));
        for ((_, w), cell) in cols.iter_mut().zip(&cells) {
            *w = max(*w, lines_w(cell) + 2.0 * CELL_PAD_X);
        }
        let n = cells.iter().map(Vec::len).max().unwrap_or(1);
        rows.push(Row { h: n as f64 * LINE_H + 2.0 * ROW_PAD_Y, cells });
    }
    // 머리 이름이 더 넓으면 차이를 열에 고루 나눈다
    let wider = name_w - cols.iter().fold(0.0, |sum, (_, w)| sum + w);
    let n = cols.len() as f64;
    for (_, w) in &mut cols {
        if wider > 0.0 {
            *w += wider / n;
        }
        *w = w.ceil();
    }
    let w = cols.iter().fold(0.0, |sum, (_, w)| sum + w);
    let h = rows.iter().fold(head_h, |sum, r| sum + r.h).ceil();
    Box { w, h, name, head_h, cols, rows }
}

pub(super) fn layout(c: &Chart) -> Result<Laid, Error> {
    let boxes: Vec<Box> = c.entities.iter().map(entity_box).collect();
    let edges = c.relations.iter().map(|r| layered::Edge {
        from: r.a,
        to: r.b,
        length: 1,
        label: if r.role.is_empty() { Vec::new() } else { wrap_label(&r.role, ROLE_WRAP) },
        hidden: false,
    });
    let at = layered::layout(&layered::Graph {
        dir: c.dir,
        nodes: boxes.iter().map(|b| layered::Node { w: b.w, h: b.h, cluster: None }).collect(),
        edges: edges.collect(),
        clusters: Vec::new(),
        node_sep: NODE_SEP,
        rank_sep: RANK_SEP,
        loop_out: LOOP_OUT,
        clip: None,
    })?;
    let ends = c.relations.iter().zip(&at.edges).map(|(r, e)| {
        let (first, last) = (e.pts[0], e.pts[e.pts.len() - 1]);
        [end_at(first, e.pts[1..].iter(), r.left), end_at(last, e.pts.iter().rev().skip(1), r.right)]
    });
    let mut l = Laid { w: 0.0, h: 0.0, ends: ends.collect(), boxes, at: at.nodes.iter().map(|n| n.c).collect(), edges: at.edges };
    fit(&mut l, at.w, at.h);
    Ok(l)
}

/// 선 끝 `tip` 의 기호 자리 — 방향은 끝에서 0.5 넘게 떨어진 첫 점 쪽이다.
fn end_at<'a>(tip: Pt, rest: impl Iterator<Item = &'a Pt>, card: Card) -> End {
    let mut dirs = rest.map(|q| (q.x - tip.x, q.y - tip.y)).map(|(x, y)| (x, y, layered::hyp(x, y)));
    let (dx, dy, d) = dirs.find(|v| v.2 > 0.5).unwrap_or((0.0, 1.0, 1.0));
    End { tip, ux: dx / d, uy: dy / d, card }
}

/// 끝 기호가 그림 밖으로 나가면 그만큼 넓히고 모두 옮긴다.
fn fit(l: &mut Laid, w: f64, h: f64) {
    let (mut x0, mut y0, mut x1, mut y1) = (0.0, 0.0, w, h);
    for e in l.ends.iter().flatten() {
        for along in [e.tip, e.at(MARK_LEN)] {
            for p in [e.side(along, MARK_HALF), e.side(along, -MARK_HALF)] {
                (x0, y0) = (min(x0, p.x - MARGIN), min(y0, p.y - MARGIN));
                (x1, y1) = (max(x1, p.x + MARGIN), max(y1, p.y + MARGIN));
            }
        }
    }
    let (dx, dy) = (-x0, -y0);
    let points = l.at.iter_mut().chain(l.edges.iter_mut().flat_map(|e| e.pts.iter_mut().chain([&mut e.lc])));
    for p in points.chain(l.ends.iter_mut().flatten().map(|e| &mut e.tip)) {
        p.x += dx;
        p.y += dy;
    }
    (l.w, l.h) = ((x1 - x0).ceil(), (y1 - y0).ceil());
}
