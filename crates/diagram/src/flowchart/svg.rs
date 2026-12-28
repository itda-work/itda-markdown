//! 흐름도의 SVG 쓰기. 색·선은 클래스이고 값은 테마가 준다: `cl-box`·`cl-title`(subgraph) `edge`(+`dotted`·`thick`)·`head`(화살표)
//! `el-bg`·`el`(간선 라벨) `node`(+`rim`)·`node-in`·`nl`(노드).

use super::layout::{Laid, ROUND_RX, cyl_ry, shape_poly};
use super::{Graph, Shape, Stroke};
use crate::layered::basis;
use crate::reader::Head;
use crate::shape::{arrow_head, poly_path, pull_back};
use crate::svg::BASELINE;
use crate::{LINE_H, Writer, f1};

pub(super) fn draw(g: &Graph, l: &Laid, head: &Head) -> String {
    let at = &l.at;
    let mut s = Writer::begin(at.w, at.h, head, "흐름도");
    if !at.clusters.is_empty() {
        s.open("g", &[("class", "clusters")]);
        for c in at.clusters.iter().filter(|c| c.show) {
            s.round_rect("cl-box", [c.x, c.y, c.w, c.h], 4.0);
            for (i, t) in c.title.iter().enumerate() {
                s.line_text("cl-title", c.x + 8.0, c.y + 2.0 + LINE_H * (i as f64 + 0.5) + BASELINE, 13.0, t);
            }
        }
        s.close("g");
    }

    let shown = || g.edges.iter().zip(&at.edges).filter(|(e, _)| e.link.stroke != Stroke::Invisible);
    let mut heads = Vec::new();
    s.open("g", &[("class", "edges")]);
    for (e, ep) in shown() {
        let class = match e.link.stroke {
            Stroke::Dotted => "edge dotted",
            Stroke::Thick => "edge thick",
            _ => "edge",
        };
        let (len, half) = if e.link.stroke == Stroke::Thick { (11.0, 5.5) } else { (9.0, 4.5) };
        let mut pts = ep.pts.clone();
        let last = pts.len() - 1;
        if e.link.arrow {
            heads.push(arrow_head(pts[last], pts[last - 1], len, half));
            pts[last] = pull_back(pts[last], pts[last - 1], 6.0);
        }
        if e.link.both {
            heads.push(arrow_head(pts[0], pts[1], len, half));
            pts[0] = pull_back(pts[0], pts[1], 6.0);
        }
        s.path(class, &basis(&pts));
    }
    s.close("g");
    if !heads.is_empty() {
        s.open("g", &[("class", "heads")]);
        for h in &heads {
            s.path("head", h);
        }
        s.close("g");
    }
    s.edge_labels(["elabels", "el-bg", "el"], shown().map(|(_, ep)| ep));

    s.open("g", &[("class", "nodes")]);
    for ((n, b), lines) in g.nodes.iter().zip(&at.nodes).zip(&l.lines) {
        let (x, y) = (b.c.x - b.w / 2.0, b.c.y - b.h / 2.0);
        let mut tc = b.c;
        match n.shape {
            Shape::Rect => s.rect("node", x, y, b.w, b.h),
            Shape::Round => s.round_rect("node", [x, y, b.w, b.h], ROUND_RX),
            Shape::Stadium => s.round_rect("node", [x, y, b.w, b.h], b.h / 2.0),
            Shape::Subroutine => {
                s.rect("node", x, y, b.w, b.h);
                for x in [x + 7.0, x + b.w - 7.0] {
                    s.line("node-in", x, y, x, y + b.h);
                }
            }
            Shape::Circle => s.shape("circle", "node", &[("cx", b.c.x), ("cy", b.c.y), ("r", b.w / 2.0)]),
            Shape::Cylinder => {
                let ry = cyl_ry(b.w);
                let (x0, x1) = (f1(x), f1(x + b.w));
                let (top, bottom) = (f1(y + ry), f1(y + b.h - ry));
                let arc = format!(" A{} {} 0 0 ", f1(b.w / 2.0), f1(ry));
                s.path("node", &format!("M{x0} {top}{arc}1 {x1} {top} L{x1} {bottom}{arc}1 {x0} {bottom} Z"));
                s.path("node rim", &format!("M{x0} {top}{arc}0 {x1} {top}"));
                tc.y += ry / 2.0;
            }
            _ => s.path("node", &poly_path(&shape_poly(b, n.shape))),
        }
        s.center_lines("nl", tc, lines);
    }
    s.close("g");
    s.end()
}
