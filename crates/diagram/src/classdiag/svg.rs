//! 클래스도의 SVG 쓰기. 클래스: `cls-rel`(+`cls-dot`)·`cls-ext`·`cls-comp`·`cls-agg`·`cls-dep`(관계 선과 끝 모양)
//! `cls-lbg`·`cls-lbl`·`cls-card`(라벨·수량) `cls-box`·`cls-div`(상자) `cls-ann`·`cls-name`·`cls-mem`(+`cls-static`·`cls-abstract`).

use super::layout::{ClassBox, Laid, PAD_X, PAD_Y, SECTION_PAD, Section};
use super::{Chart, Classifier, End};
use crate::layered::{Pt, basis, hyp};
use crate::reader::Head;
use crate::shape::{poly_path, pull_back};
use crate::{LINE_H, Writer};

/// 관계 끝의 모양 — 클래스, 꼭짓점(끝에서 뒤로, 옆으로), 선을 당기는 거리.
type EndShape = (&'static str, &'static [(f64, f64)], f64);

fn end_shape(e: End) -> Option<EndShape> {
    const LEN: f64 = 17.0;
    const HALF: f64 = 6.0;
    const DIAMOND: &[(f64, f64)] = &[(LEN / 2.0, HALF), (LEN, 0.0), (LEN / 2.0, -HALF)];
    match e {
        End::None => None,
        End::Extension => Some(("cls-ext", &[(LEN, HALF), (LEN, -HALF)], LEN)),
        End::Composition => Some(("cls-comp", DIAMOND, LEN)),
        End::Aggregation => Some(("cls-agg", DIAMOND, LEN)),
        End::Dependency => Some(("cls-dep", &[(9.0, HALF), (4.0, 0.0), (9.0, -HALF)], 5.0)),
    }
}

/// `from` 쪽에서 온 선의 끝 `tip` 에 놓는 모양의 경로.
fn end_path(corners: &[(f64, f64)], tip: Pt, from: Pt) -> String {
    let (dx, dy) = (tip.x - from.x, tip.y - from.y);
    let d = hyp(dx, dy);
    let (ux, uy) = if d == 0.0 { (0.0, 1.0) } else { (dx / d, dy / d) };
    let at = |&(back, side): &(f64, f64)| Pt::new(tip.x - ux * back - uy * side, tip.y - uy * back + ux * side);
    let points: Vec<Pt> = [tip].into_iter().chain(corners.iter().map(at)).collect();
    poly_path(&points)
}

pub(super) fn draw(c: &Chart, l: &Laid, head: &Head) -> String {
    let mut s = Writer::begin(l.w, l.h, head, "클래스도");
    if !c.relations.is_empty() {
        let mut shapes = Vec::new();
        s.open("g", &[("class", "cls-rels")]);
        for (r, e) in c.relations.iter().zip(&l.edges) {
            let mut pts = e.pts.clone();
            let last = pts.len() - 1;
            for (end, tip, from) in [(r.ends[0], 0, 1), (r.ends[1], last, last - 1)] {
                if let Some((class, corners, by)) = end_shape(end) {
                    shapes.push((class, end_path(corners, e.pts[tip], e.pts[from])));
                    pts[tip] = pull_back(e.pts[tip], e.pts[from], by);
                }
            }
            s.path(if r.dotted { "cls-rel cls-dot" } else { "cls-rel" }, &basis(&pts));
        }
        s.close("g");
        if !shapes.is_empty() {
            s.open("g", &[("class", "cls-ends")]);
            for (class, d) in &shapes {
                s.path(class, d);
            }
            s.close("g");
        }
        s.edge_labels(["cls-lbls", "cls-lbg", "cls-lbl"], l.edges.iter());
        if !l.cards.is_empty() {
            s.open("g", &[("class", "cls-cards")]);
            for c in &l.cards {
                s.center_lines("cls-card", c.c, std::slice::from_ref(&c.text));
            }
            s.close("g");
        }
    }
    s.open("g", &[("class", "cls-nodes")]);
    for (b, &at) in l.boxes.iter().zip(&l.at) {
        class(&mut s, b, at);
    }
    s.close("g");
    s.end()
}

fn class(s: &mut Writer, b: &ClassBox, c: Pt) {
    let (x0, y0) = (c.x - b.w / 2.0, c.y - b.h / 2.0);
    s.rect("cls-box", x0, y0, b.w, b.h);
    let attrs = y0 + b.name_h;
    let methods = attrs + b.attrs_h;
    for y in [attrs, methods] {
        s.line("cls-div", x0, y, x0 + b.w, y);
    }
    let mut top = y0 + PAD_Y;
    if !b.annotation.is_empty() {
        s.top_lines("cls-ann", c.x, top, &b.annotation, "middle");
        top += b.annotation.len() as f64 * LINE_H;
    }
    s.top_lines("cls-name", c.x, top, &b.name, "middle");
    members(s, x0 + PAD_X, attrs, &b.attrs);
    members(s, x0 + PAD_X, methods, &b.methods);
}

fn members(s: &mut Writer, x: f64, y: f64, section: &Section) {
    let mut top = y + SECTION_PAD;
    for (lines, classifier) in section {
        let class = match classifier {
            Classifier::Plain => "cls-mem",
            Classifier::Static => "cls-mem cls-static",
            Classifier::Abstract => "cls-mem cls-abstract",
        };
        s.top_lines(class, x, top, lines, "start");
        top += lines.len() as f64 * LINE_H;
    }
}
