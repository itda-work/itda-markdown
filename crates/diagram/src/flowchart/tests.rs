//! 흐름도 배치의 성질 시험 — Go 판 `flowchart_test.go` 의 `TestLayoutProperties`·`TestSelfLoops` 를 옮긴 것.

use std::f64::consts::PI;

use super::layout::{Laid, ROUND_RX, cyl_ry, layout, shape_poly};
use super::*;
use crate::layered::{Pt, Rect};
use crate::testkit::{Area, Rng, Svg, check_backed, check_gate, check_graph, check_inside, check_order, draws};

fn random_label(rng: &mut Rng) -> String {
    const WORDS: [&str; 11] = [
        "매출",
        "보고",
        "승인 요청",
        "검토",
        "ERP",
        "data",
        "123",
        "아주긴낱말이라줄을바꿔야하는경우의라벨",
        "A/B",
        "x",
        "고객 응대 및 후속 조치",
    ];
    (0..1 + rng.below(4)).map(|_| rng.pick(&WORDS)).collect::<Vec<_>>().join(" ")
}

/// 문법 전체를 섞은 흐름도.
fn random_chart(rng: &mut Rng, nodes: usize, edges: usize, grouped: bool) -> String {
    const SHAPES: [(&str, &str); 12] = [
        ("[", "]"),
        ("(", ")"),
        ("([", "])"),
        ("[[", "]]"),
        ("[(", ")]"),
        ("((", "))"),
        ("{", "}"),
        ("{{", "}}"),
        ("[/", "/]"),
        ("[\\", "\\]"),
        ("[/", "\\]"),
        ("[\\", "/]"),
    ];
    const ARROWS: [&str; 10] = ["-->", "---", "-.->", "-.-", "==>", "===", "--->", "<-->", "~~~", "---->"];
    let mut b = format!("flowchart {}\n", rng.pick(&["TD", "BT", "LR", "RL"]));
    for i in 0..nodes {
        let (open, close) = SHAPES[rng.below(SHAPES.len())];
        b += &format!("n{i}{open}\"{}\"{close}\n", random_label(rng));
    }
    let mut at = 0;
    for s in 0..if grouped { 4 } else { 0 } {
        if at >= nodes {
            break;
        }
        b += &format!("subgraph s{s} [{}]\n", random_label(rng));
        for _ in 0..1 + rng.below(4) {
            if at < nodes {
                b += &format!("  n{at}\n");
                at += 1 + rng.below(2);
            }
        }
        b += "end\n";
    }
    for _ in 0..edges {
        let arrow = rng.pick(&ARROWS);
        let label = if rng.one_in(3) && arrow != "~~~" { format!("|{}|", random_label(rng)) } else { String::new() };
        b += &format!("n{} {arrow}{label} n{}\n", rng.below(nodes), rng.below(nodes));
    }
    b
}

/// 그려지는 테두리를 촘촘한 꺾은선으로 — SVG 의 rx 규칙(반지름은 너비·높이의 반까지)과 타원호를 구현의 자르기와 따로 적는다.
fn outline(n: &Rect, shape: Shape) -> Vec<Pt> {
    let Area(x0, y0, x1, y1) = Area::around(n.c, n.w, n.h);
    let arc = |cx: f64, cy: f64, a: f64, b: f64, from: f64, to: f64| {
        (0..=64).map(move |k| {
            let th = from + (to - from) * f64::from(k) / 64.0;
            Pt::new(cx + a * th.cos(), cy + b * th.sin())
        })
    };
    match shape {
        Shape::Round | Shape::Stadium => {
            let r = if shape == Shape::Stadium { n.h / 2.0 } else { ROUND_RX };
            let (rx, ry) = (r.min(n.w / 2.0), r.min(n.h / 2.0));
            arc(x1 - rx, y0 + ry, rx, ry, -PI / 2.0, 0.0)
                .chain(arc(x1 - rx, y1 - ry, rx, ry, 0.0, PI / 2.0))
                .chain(arc(x0 + rx, y1 - ry, rx, ry, PI / 2.0, PI))
                .chain(arc(x0 + rx, y0 + ry, rx, ry, PI, 1.5 * PI))
                .collect()
        }
        Shape::Cylinder => {
            let ry = cyl_ry(n.w);
            arc(n.c.x, y0 + ry, n.w / 2.0, ry, PI, 2.0 * PI).chain(arc(n.c.x, y1 - ry, n.w / 2.0, ry, 0.0, PI)).collect()
        }
        Shape::Rect | Shape::Subroutine => vec![Pt::new(x0, y0), Pt::new(x1, y0), Pt::new(x1, y1), Pt::new(x0, y1)],
        _ => shape_poly(n, shape),
    }
}

fn outline_dist(n: &Rect, shape: Shape, p: Pt) -> f64 {
    if shape == Shape::Circle {
        return ((p.x - n.c.x).hypot(p.y - n.c.y) - n.w / 2.0).abs();
    }
    let poly = outline(n, shape);
    let sides = poly.iter().zip(poly.iter().cycle().skip(1));
    let dists = sides.map(|(a, b)| {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len = dx * dx + dy * dy;
        let u = if len > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
        (a.x + u * dx - p.x).hypot(a.y + u * dy - p.y)
    });
    dists.fold(f64::INFINITY, f64::min)
}

fn laid(src: &str) -> (Graph, Laid) {
    let (g, _) = parse::parse(src.as_bytes()).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let l = layout(&g).unwrap_or_else(|e| panic!("{e}\n{src}"));
    (g, l)
}

fn check(src: &str) {
    let (g, l) = laid(src);
    let at = &l.at;
    let boxes: Vec<Area> = at.nodes.iter().map(|n| Area::around(n.c, n.w, n.h)).collect();
    check_graph((at.w, at.h), &boxes, &at.edges, &[], 0.5, src);
    for (n, lines) in g.nodes.iter().zip(&l.lines) {
        let bare = |s: &str| s.replace(['\n', ' '], "");
        assert_eq!(bare(&lines.concat()), bare(&n.label), "라벨 글자가 빠짐\n{src}");
    }
    let clusters: Vec<Area> = at.clusters.iter().map(|c| Area(c.x, c.y, c.x + c.w, c.y + c.h)).collect();
    for (c, area) in clusters.iter().enumerate().filter(|&(c, _)| at.clusters[c].show) {
        assert!(Area(0.0, 0.0, at.w, at.h).contains(*area, 0.01), "묶음 {c} 가 그림 밖\n{src}");
        for (d, other) in clusters[..c].iter().enumerate() {
            assert!(!at.clusters[d].show || !area.overlaps(*other, 0.5), "묶음 {c}·{d} 겹침\n{src}");
        }
        for (n, b) in g.nodes.iter().zip(&boxes) {
            let ok = if n.cluster == Some(c) { area.contains(*b, 0.5) } else { !area.overlaps(*b, 0.5) };
            assert!(ok, "묶음 {c} 와 노드 {}\n{src}", n.id);
        }
    }
    for (e, path) in g.edges.iter().zip(&at.edges) {
        // 보이지 않는 자기 간선은 점이 없다
        if let (Some(first), Some(last)) = (path.pts.first(), path.pts.last()) {
            for (p, v) in [(*first, e.from), (*last, e.to)] {
                let d = outline_dist(&at.nodes[v], g.nodes[v].shape, p);
                assert!(d <= 0.1, "간선 끝 {p:?} 가 노드 {} 의 테두리에서 {d} 떨어짐\n{src}", g.nodes[v].id);
            }
        }
    }
    let svg = Svg::read(&draws(render, src));
    check_inside(&svg, src);
    check_order(&svg, &["cl-box", "edge", "head", "el-bg", "node"], src);
    check_backed(&svg, "el-bg", &["el"], src);
}

#[test]
fn layout_properties() {
    let mut rng = Rng(117);
    for i in 0..400 {
        let (nodes, edges) = (2 + rng.below(18), rng.below(30));
        check(&random_chart(&mut rng, nodes, edges, i % 2 == 0));
    }
}

/// policy_test.go TestGateCoversAllText
#[test]
fn gate_covers_text() {
    let src = "flowchart TD\nsubgraph s [값1]\n값2\nA[값3] -->|값4| A\nend";
    let (g, _) = laid(src);
    check_gate(render, src, |f| g.each_text(f));
}

/// 자기 간선마다 따로 고리·라벨 자리를 받는다.
#[test]
fn self_loops() {
    for dir in ["TD", "BT", "LR", "RL"] {
        for body in [
            "A -->|승인| A\nA -->|반려| A",
            "A --> A\nA -.-> A\nA ==>|굵게| A\nA -->|여러<br>줄<br>라벨| A\nA --> B",
            "A --> B\nA -->|가나다라마바사아자차| A\nB -->|타파하가나다라마바사| B",
            "subgraph s [묶음]\nA -->|안| A\nend\nB -->|밖| B\nA --> B",
        ] {
            let src = format!("flowchart {dir}\n{body}");
            check(&src);
            let (g, l) = laid(&src);
            let loops: Vec<_> = g.edges.iter().zip(&l.at.edges).filter(|(_, p)| p.own).collect();
            assert!(!loops.is_empty());
            for (i, (e, p)) in loops.iter().enumerate() {
                assert!(!loops[..i].iter().any(|(f, q)| e.from == f.from && p.pts == q.pts), "고리의 경로가 같음\n{src}");
            }
        }
    }
}
