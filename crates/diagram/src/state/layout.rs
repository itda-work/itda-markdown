//! 상태마다의 크기를 정해 공통 배치에 넘기고, 전이 끝을 모양의 테두리에서 자른다.

use super::{Chart, Kind, State};
use crate::layered::{self, Dir, Layout, Pt, Rect, clip_rect, hyp, rect_t};
use crate::math::{max, min};
use crate::{Error, LINE_H, lines_w, wrap_label};

/// 상태 이름·설명의 줄 너비.
const NAME_WRAP: f64 = 200.0;
const LABEL_WRAP: f64 = 140.0;
const PAD_X: f64 = 14.0;
pub(super) const PAD_Y: f64 = 8.0;
/// 머리와 구분선 사이·구분선과 설명 사이.
pub(super) const DIV_GAP: f64 = 4.0;
const MIN_W: f64 = 56.0;
/// 상태 상자의 모서리 반지름.
pub(super) const ROUND_R: f64 = 10.0;
/// 지름들.
pub(super) const START_D: f64 = 14.0;
pub(super) const END_D: f64 = 16.0;
pub(super) const END_IN_D: f64 = 9.0;
/// 선택 마름모의 대각선.
const CHOICE_D: f64 = 28.0;
const BAR_LONG: f64 = 70.0;
const BAR_SHORT: f64 = 10.0;
const NODE_SEP: f64 = 44.0;
const RANK_SEP: f64 = 48.0;

/// 상태 하나의 상자.
pub(super) struct Shape {
    pub kind: Kind,
    pub w: f64,
    pub h: f64,
    /// 머리 줄 — 설명이 없으면 이름, 있으면 첫 설명.
    pub name: Vec<String>,
    /// 머리 아래 설명의 줄(둘째 설명부터).
    pub descr: Vec<String>,
    /// 머리 칸의 높이.
    pub head_h: f64,
}

pub(super) struct Laid {
    pub at: Layout,
    pub shapes: Vec<Shape>,
}

fn shape(s: &State, vertical: bool) -> Shape {
    let fixed = |w, h| Shape { kind: s.kind, w, h, name: Vec::new(), descr: Vec::new(), head_h: 0.0 };
    match s.kind {
        Kind::Start => return fixed(START_D, START_D),
        Kind::End => return fixed(END_D, END_D),
        Kind::Choice => return fixed(CHOICE_D, CHOICE_D),
        Kind::Bar if vertical => return fixed(BAR_LONG, BAR_SHORT),
        Kind::Bar => return fixed(BAR_SHORT, BAR_LONG),
        Kind::Normal => {}
    }
    let name = wrap_label(s.descr.first().map_or(&s.id, |d| &d.text), NAME_WRAP);
    let descr: Vec<String> = s.descr.iter().skip(1).flat_map(|d| wrap_label(&d.text, NAME_WRAP)).collect();
    let w = max(max(lines_w(&name), lines_w(&descr)) + 2.0 * PAD_X, MIN_W).ceil();
    let name_h = name.len() as f64 * LINE_H;
    let (mut head_h, mut h) = (0.0, (name_h + 2.0 * PAD_Y).ceil());
    if !descr.is_empty() {
        head_h = name_h + PAD_Y + DIV_GAP;
        h = (head_h + descr.len() as f64 * LINE_H + DIV_GAP + PAD_Y).ceil();
    }
    Shape { kind: s.kind, w, h, name, descr, head_h }
}

pub(super) fn layout(c: &Chart) -> Result<Laid, Error> {
    let vertical = matches!(c.dir, Dir::Tb | Dir::Bt);
    let shapes: Vec<Shape> = c.states.iter().map(|s| shape(s, vertical)).collect();
    let nodes = c.states.iter().zip(&shapes).map(|(s, b)| layered::Node { w: b.w, h: b.h, cluster: s.composite });
    let edges = c.transitions.iter().map(|t| layered::Edge {
        from: t.from,
        to: t.to,
        length: 1,
        label: if t.label.is_empty() { Vec::new() } else { wrap_label(&t.label, LABEL_WRAP) },
        hidden: false,
    });
    let clip = |i: usize, b: Rect, to: Pt| clip_shape(c.states[i].kind, b, to);
    let at = layered::layout(&layered::Graph {
        dir: c.dir,
        nodes: nodes.collect(),
        edges: edges.collect(),
        clusters: c.composites.iter().map(|c| c.title.clone()).collect(),
        node_sep: NODE_SEP,
        rank_sep: RANK_SEP,
        loop_out: 0.0,
        clip: Some(&clip),
    })?;
    Ok(Laid { at, shapes })
}

/// 상태 가운데에서 `to` 쪽으로 간 선이 모양의 테두리와 만나는 점.
fn clip_shape(kind: Kind, b: Rect, to: Pt) -> Pt {
    let c = b.c;
    let (dx, dy) = (to.x - c.x, to.y - c.y);
    if dx == 0.0 && dy == 0.0 {
        return c;
    }
    let (hw, hh) = (b.w / 2.0, b.h / 2.0);
    let along = |t: f64| Pt::new(c.x + dx * t, c.y + dy * t);
    match kind {
        Kind::Start | Kind::End => {
            let d = hyp(dx, dy);
            return Pt::new(c.x + dx / d * hw, c.y + dy / d * hw);
        }
        Kind::Choice => return along(1.0 / (dx.abs() / hw + dy.abs() / hh)),
        Kind::Bar => return clip_rect(b, to),
        Kind::Normal => {}
    }
    let mut t = rect_t(hw, hh, dx, dy);
    // 사각형 교점이 둥근 모서리에 들면 그 원호와 다시 교차시킨다
    let r = min(ROUND_R, min(hw, hh));
    let (px, py) = (dx * t, dy * t);
    if px.abs() > hw - r + 1e-9 && py.abs() > hh - r + 1e-9 {
        let (ox, oy) = ((hw - r).copysign(dx), (hh - r).copysign(dy));
        let qa = dx * dx + dy * dy;
        let qb = -2.0 * (ox * dx + oy * dy);
        let qc = ox * ox + oy * oy - r * r;
        let disc = qb * qb - 4.0 * qa * qc;
        if disc >= 0.0 {
            t = (-qb + disc.sqrt()) / (2.0 * qa);
        }
    }
    along(t)
}
