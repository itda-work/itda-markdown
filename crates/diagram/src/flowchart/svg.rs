//! 흐름도의 SVG 쓰기. 색·선은 클래스이고 값은 테마가 준다: `cl-box`·`cl-title`(subgraph) `edge`(+`dotted`·`thick`)·`head`(화살표)
//! `el-bg`·`el`(간선 라벨) `node`(+`rim`)·`node-in`·`nl`(노드).

use super::layout::{Laid, ROUND_RX, cyl_ry, shape_poly};
use super::{Graph, Shape, Stroke};
use crate::layered::{Pt, basis, hyp};
use crate::{LINE_H, SCALE, Writer, aria_refs, f1};

/// 글자 크기의 0.35 — 가운데에서 기준선까지.
const BASELINE: f64 = 4.9;

pub(super) fn draw(g: &Graph, l: &Laid) -> String {
    let mut s = Writer::default();
    let at = &l.at;
    let label = [&g.acc_title, &g.title].into_iter().find(|t| !t.is_empty()).map_or("흐름도", |t| t);
    let view = format!("0 0 {} {}", f1(at.w), f1(at.h));
    s.open(
        "svg",
        &[
            ("class", "diagram-svg"),
            ("viewBox", &view),
            ("width", &f1(at.w * SCALE)),
            ("height", &f1(at.h * SCALE)),
            ("role", "img"),
            ("aria-label", label),
        ],
    );
    if !g.acc_descr.is_empty() {
        s.open("title", &[]);
        s.text(&g.acc_descr);
        s.close("title");
    }

    if !at.clusters.is_empty() {
        s.open("g", &[("class", "clusters")]);
        for c in at.clusters.iter().filter(|c| c.show) {
            let (x, y, w, h) = (f1(c.x), f1(c.y), f1(c.w), f1(c.h));
            s.leaf("rect", &[("class", "cl-box"), ("x", &x), ("y", &y), ("width", &w), ("height", &h), ("rx", "4")]);
            for (i, t) in c.title.iter().enumerate() {
                let y = c.y + 2.0 + LINE_H * (i as f64 + 0.5) + BASELINE;
                s.open("text", &[("class", "cl-title"), ("x", &f1(c.x + 8.0)), ("y", &f1(y)), ("font-size", "13")]);
                s.text(t);
                s.close("text");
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
        s.leaf("path", &[("class", class), ("d", &basis(&pts))]);
    }
    s.close("g");
    if !heads.is_empty() {
        s.open("g", &[("class", "heads")]);
        for h in &heads {
            s.leaf("path", &[("class", "head"), ("d", h)]);
        }
        s.close("g");
    }

    if shown().any(|(_, ep)| !ep.label.is_empty()) {
        s.open("g", &[("class", "elabels")]);
        for (_, ep) in shown().filter(|(_, ep)| !ep.label.is_empty()) {
            let (x, y) = (f1(ep.lc.x - ep.lw / 2.0), f1(ep.lc.y - ep.lh / 2.0));
            let (w, h) = (f1(ep.lw), f1(ep.lh));
            s.leaf("rect", &[("class", "el-bg"), ("x", &x), ("y", &y), ("width", &w), ("height", &h), ("rx", "2")]);
            write_lines(&mut s, "el", ep.lc, &ep.label);
        }
        s.close("g");
    }

    s.open("g", &[("class", "nodes")]);
    for ((n, b), lines) in g.nodes.iter().zip(&at.nodes).zip(&l.lines) {
        let (x0, y0) = (b.c.x - b.w / 2.0, b.c.y - b.h / 2.0);
        let mut tc = b.c;
        let (x, y, w, h) = (f1(x0), f1(y0), f1(b.w), f1(b.h));
        let rect = [("class", "node"), ("x", &*x), ("y", &y), ("width", &w), ("height", &h)];
        match n.shape {
            Shape::Rect => s.leaf("rect", &rect),
            Shape::Round => s.leaf("rect", &[&rect[..], &[("rx", &f1(ROUND_RX))]].concat()),
            Shape::Stadium => s.leaf("rect", &[&rect[..], &[("rx", &f1(b.h / 2.0))]].concat()),
            Shape::Subroutine => {
                s.leaf("rect", &rect);
                for x in [x0 + 7.0, x0 + b.w - 7.0].map(f1) {
                    s.leaf("line", &[("class", "node-in"), ("x1", &x), ("y1", &y), ("x2", &x), ("y2", &f1(y0 + b.h))]);
                }
            }
            Shape::Circle => {
                s.leaf("circle", &[("class", "node"), ("cx", &f1(b.c.x)), ("cy", &f1(b.c.y)), ("r", &f1(b.w / 2.0))]);
            }
            Shape::Cylinder => {
                let ry = cyl_ry(b.w);
                let x1 = f1(x0 + b.w);
                let (top, bottom) = (f1(y0 + ry), f1(y0 + b.h - ry));
                let arc = format!(" A{} {} 0 0 ", f1(b.w / 2.0), f1(ry));
                let body = format!("M{x} {top}{arc}1 {x1} {top} L{x1} {bottom}{arc}1 {x} {bottom} Z");
                s.leaf("path", &[("class", "node"), ("d", &body)]);
                s.leaf("path", &[("class", "node rim"), ("d", &format!("M{x} {top}{arc}0 {x1} {top}"))]);
                tc.y += ry / 2.0;
            }
            _ => s.leaf("path", &[("class", "node"), ("d", &poly_path(&shape_poly(b, n.shape)))]),
        }
        write_lines(&mut s, "nl", tc, lines);
    }
    s.close("g");
    s.close("svg");
    aria_refs(s.finish())
}

/// 가운데 `c` 에 줄들을 쓴다(줄마다 tspan).
fn write_lines(s: &mut Writer, class: &str, c: Pt, lines: &[String]) {
    let top = c.y - lines.len() as f64 * LINE_H / 2.0;
    let x = f1(c.x);
    if let [line] = lines {
        let y = f1(top + LINE_H / 2.0 + BASELINE);
        s.open("text", &[("class", class), ("x", &x), ("y", &y), ("text-anchor", "middle"), ("font-size", "14")]);
        s.text(line);
        s.close("text");
        return;
    }
    s.open("text", &[("class", class), ("text-anchor", "middle"), ("font-size", "14")]);
    for (i, line) in lines.iter().enumerate() {
        s.open("tspan", &[("x", &x), ("y", &f1(top + LINE_H * (i as f64 + 0.5) + BASELINE))]);
        s.text(line);
        s.close("tspan");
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
