//! 흐름도의 SVG 쓰기. 색·선은 클래스이고 값은 테마가 준다: `cl-box`·`cl-title`(subgraph) `edge`(+`dotted`·`thick`)·`head`(화살표)
//! `el-bg`·`el`(간선 라벨) `node`(+`rim`)·`node-in`·`nl`(노드).

use super::layout::{Laid, ROUND_RX, cyl_ry, shape_poly};
use super::{Graph, Shape, Stroke};
use crate::layered::{Pt, basis, hyp};
use crate::reader::Head;
use crate::svg::BASELINE;
use crate::{FONT_SIZE, LINE_H, Writer, f1};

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
        let thick = e.link.stroke == Stroke::Thick;
        let class = match e.link.stroke {
            Stroke::Dotted => "edge dotted",
            Stroke::Thick => "edge thick",
            _ => "edge",
        };
        let mut pts = ep.pts.clone();
        let last = pts.len() - 1;
        if e.link.arrow {
            heads.push(arrow_head(pts[last], pts[last - 1], thick));
            pts[last] = pull_back(pts[last], pts[last - 1], 6.0);
        }
        if e.link.both {
            heads.push(arrow_head(pts[0], pts[1], thick));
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

    if shown().any(|(_, ep)| !ep.label.is_empty()) {
        s.open("g", &[("class", "elabels")]);
        for (_, ep) in shown().filter(|(_, ep)| !ep.label.is_empty()) {
            s.round_rect("el-bg", [ep.lc.x - ep.lw / 2.0, ep.lc.y - ep.lh / 2.0, ep.lw, ep.lh], 2.0);
            write_lines(&mut s, "el", ep.lc, &ep.label);
        }
        s.close("g");
    }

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
        write_lines(&mut s, "nl", tc, lines);
    }
    s.close("g");
    s.end()
}

/// 가운데 `c` 에 줄들을 쓴다(여러 줄이면 줄마다 tspan).
fn write_lines(s: &mut Writer, class: &str, c: Pt, lines: &[String]) {
    let top = c.y - lines.len() as f64 * LINE_H / 2.0;
    if let [line] = lines {
        s.mid_text(class, c.x, top + LINE_H / 2.0 + BASELINE, FONT_SIZE, line);
        return;
    }
    s.open("text", &[("class", class), ("text-anchor", "middle"), ("font-size", "14")]);
    for (i, line) in lines.iter().enumerate() {
        s.span(c.x, top + LINE_H * (i as f64 + 0.5) + BASELINE, line);
    }
    s.close("text");
}

fn poly_path(ps: &[Pt]) -> String {
    let points: Vec<String> = ps.iter().map(|p| format!("{} {}", f1(p.x), f1(p.y))).collect();
    format!("M{} Z", points.join(" L"))
}

/// tip 에서 from 의 반대쪽을 향하는 화살촉 삼각형.
fn arrow_head(tip: Pt, from: Pt, thick: bool) -> String {
    let (mut dx, mut dy) = (tip.x - from.x, tip.y - from.y);
    let mut d = hyp(dx, dy);
    if d == 0.0 {
        (dx, dy, d) = (0.0, 1.0, 1.0);
    }
    let (ux, uy) = (dx / d, dy / d);
    let (len, hw) = if thick { (11.0, 5.5) } else { (9.0, 4.5) };
    let (bx, by) = (tip.x - ux * len, tip.y - uy * len);
    poly_path(&[tip, Pt::new(bx - uy * hw, by + ux * hw), Pt::new(bx + uy * hw, by - ux * hw)])
}

/// 선 끝을 화살촉 안쪽으로 당긴다. 짧은 선은 그대로.
fn pull_back(tip: Pt, from: Pt, by: f64) -> Pt {
    let (dx, dy) = (tip.x - from.x, tip.y - from.y);
    let d = hyp(dx, dy);
    if d <= by * 2.0 { tip } else { Pt::new(tip.x - dx / d * by, tip.y - dy / d * by) }
}
