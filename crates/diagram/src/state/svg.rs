//! 상태도의 SVG 쓰기. 클래스: `st-cl`·`st-cl-h`·`st-cl-d`·`st-cl-t`(복합 상태) `st-tr`·`st-head`(전이) `st-lbg`·`st-lbl`(전이 라벨)
//! `st-node`·`st-div`·`st-name`·`st-desc`(상태) `st-start`·`st-end`·`st-end-in`·`st-choice`·`st-bar`(특수 상태).

use super::Kind;
use super::layout::{DIV_GAP, END_D, END_IN_D, Laid, PAD_Y, ROUND_R, START_D, Shape};
use crate::layered::{ClusterBox, Pt, basis};
use crate::reader::Head;
use crate::shape::{arrow_head, poly_path, pull_back};
use crate::{LINE_H, Writer, f1};

pub(super) fn draw(l: &Laid, head: &Head) -> String {
    let at = &l.at;
    let mut s = Writer::begin(at.w, at.h, head, "상태도");
    if !at.clusters.is_empty() {
        s.open("g", &[("class", "st-cls")]);
        for c in at.clusters.iter().filter(|c| c.show) {
            composite(&mut s, c);
        }
        s.close("g");
    }
    if !at.edges.is_empty() {
        let mut heads = Vec::with_capacity(at.edges.len());
        s.open("g", &[("class", "st-trs")]);
        for e in &at.edges {
            let mut pts = e.pts.clone();
            let last = pts.len() - 1;
            heads.push(arrow_head(pts[last], pts[last - 1], 9.0, 4.5));
            pts[last] = pull_back(pts[last], pts[last - 1], 6.0);
            s.path("st-tr", &basis(&pts));
        }
        s.close("g");
        s.open("g", &[("class", "st-heads")]);
        for h in &heads {
            s.path("st-head", h);
        }
        s.close("g");
        s.edge_labels(["st-lbls", "st-lbg", "st-lbl"], at.edges.iter());
    }
    s.open("g", &[("class", "st-nodes")]);
    for (b, n) in l.shapes.iter().zip(&at.nodes) {
        state(&mut s, b, n.c);
    }
    s.close("g");
    s.end()
}

fn composite(s: &mut Writer, c: &ClusterBox) {
    let (x0, y0, x1) = (c.x, c.y, c.x + c.w);
    s.round_rect("st-cl", [x0, y0, c.w, c.h], 6.0);
    let head_h = c.title.len() as f64 * LINE_H + 4.0;
    let bottom = y0 + head_h;
    let (left, right, top, base) = (f1(x0), f1(x1), f1(y0), f1(bottom));
    let round = f1(y0 + 6.0);
    s.path(
        "st-cl-h",
        &format!(
            "M{left} {base} L{left} {round} A6 6 0 0 1 {} {top} L{} {top} A6 6 0 0 1 {right} {round} L{right} {base} Z",
            f1(x0 + 6.0),
            f1(x1 - 6.0)
        ),
    );
    s.line("st-cl-d", x0, bottom, x1, bottom);
    s.center_lines("st-cl-t", Pt::new((x0 + x1) / 2.0, y0 + head_h / 2.0), &c.title);
}

fn state(s: &mut Writer, b: &Shape, c: Pt) {
    let (x0, y0) = (c.x - b.w / 2.0, c.y - b.h / 2.0);
    let mut circle = |class: &str, d: f64| s.shape("circle", class, &[("cx", c.x), ("cy", c.y), ("r", d / 2.0)]);
    match b.kind {
        Kind::Start => return circle("st-start", START_D),
        Kind::End => {
            circle("st-end", END_D);
            return circle("st-end-in", END_IN_D);
        }
        Kind::Choice => {
            let corners = [(c.x, y0), (x0 + b.w, c.y), (c.x, y0 + b.h), (x0, c.y)];
            return s.path("st-choice", &poly_path(&corners.map(|(x, y)| Pt::new(x, y))));
        }
        Kind::Bar => return s.round_rect("st-bar", [x0, y0, b.w, b.h], 2.0),
        Kind::Normal => {}
    }
    s.round_rect("st-node", [x0, y0, b.w, b.h], ROUND_R);
    if b.descr.is_empty() {
        s.center_lines("st-name", c, &b.name);
        return;
    }
    let div = y0 + b.head_h;
    s.line("st-div", x0, div, x0 + b.w, div);
    s.center_lines("st-name", Pt::new(c.x, y0 + PAD_Y + b.name.len() as f64 * LINE_H / 2.0), &b.name);
    s.center_lines("st-desc", Pt::new(c.x, div + DIV_GAP + b.descr.len() as f64 * LINE_H / 2.0), &b.descr);
}
