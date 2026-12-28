//! 흐름도의 읽은 구조와 배치의 성질 시험 — Go 판 `flowchart_test.go` 에서 옮긴 것.

use std::f64::consts::PI;

use super::layout::{Laid, ROUND_RX, cyl_ry, layout, shape_poly};
use super::*;
use crate::layered::{Pt, Rect};
use crate::reader::Reader;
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

/// flowchart_test.go TestDeterministic
#[test]
fn deterministic() {
    let mut rng = Rng(8);
    let srcs: Vec<_> = (0..30).map(|i| (5 + rng.below(30), 10 + rng.below(40), i % 2 == 0)).collect();
    let srcs: Vec<_> = srcs.into_iter().map(|(n, m, grouped)| random_chart(&mut rng, n, m, grouped)).collect();
    crate::testkit::draws_same(render, &srcs, 3);
}

#[test]
fn layout_properties() {
    let mut rng = Rng(117);
    for i in 0..400 {
        let (nodes, edges) = (2 + rng.below(18), rng.below(30));
        check(&random_chart(&mut rng, nodes, edges, i % 2 == 0));
    }
}

fn read(src: &str) -> (Graph, Reader) {
    parse::parse(src.as_bytes()).unwrap_or_else(|e| panic!("{e}\n{src}"))
}

/// 간선을 견주기 쉬운 글로 적는다 — 끝 노드와 선·화살촉, `/길이`, `|글`.
fn edges(g: &Graph) -> String {
    let one = |e: &Edge| {
        let l = &e.link;
        let mut s = g.nodes[e.from].id.clone();
        s += if l.both { "<" } else { "" };
        s += match l.stroke {
            Stroke::Normal => "-",
            Stroke::Dotted => ".",
            Stroke::Thick => "=",
            Stroke::Invisible => "~",
        };
        s += if l.arrow { ">" } else { "" };
        s += &g.nodes[e.to].id;
        if l.length != 1 {
            s += &format!("/{}", l.length);
        }
        if !l.label.is_empty() {
            s += &format!("|{}", l.label);
        }
        s
    };
    g.edges.iter().map(one).collect::<Vec<_>>().join(" ")
}

/// flowchart_test.go TestSyntaxEdges
#[test]
fn syntax_edges() {
    for (src, want) in [
        ("A-->B", "A->B"),
        ("A --- B", "A-B"),
        ("A-.->B", "A.>B"),
        ("A -.- B", "A.B"),
        ("A==>B", "A=>B"),
        ("A === B", "A=B"),
        ("A ~~~ B", "A~B"),
        ("A--->B", "A->B/2"),
        ("A---->B", "A->B/3"),
        ("A----->B", "A->B/4"),
        ("A------>B", "A->B/4"),
        ("A----B", "A-B/2"),
        ("A-..->B", "A.>B/2"),
        ("A===>B", "A=>B/2"),
        ("A<-->B", "A<->B"),
        ("A<-.->B", "A<.>B"),
        ("A<==>B", "A<=>B"),
        ("A-->|예|B", "A->B|예"),
        ("A -->|\"따옴표 글\"| B", "A->B|따옴표 글"),
        ("A -- 글자 화살표 --> B", "A->B|글자 화살표"),
        ("A -- 열린 글 --- B", "A-B|열린 글"),
        ("A -. 점선 글 .-> B", "A.>B|점선 글"),
        ("A == 굵은 글 ==> B", "A=>B|굵은 글"),
        ("A-->B-->C", "A->B B->C"),
        ("A & B --> C & D", "A->C A->D B->C B->D"),
        ("A --> B & C --> D", "A->B A->C B->D C->D"),
        ("가[시작] --> 나", "가->나"),
        ("my-node --> a.b", "my-node->a.b"),
        ("A-->A", "A->A"),
        ("A-->B;B-->C", "A->B B->C"),
        ("A[\"a; b\"] --> B", "A->B"),
    ] {
        assert_eq!(edges(&read(&format!("flowchart TD\n{src}")).0), want, "{src}");
    }
}

/// flowchart_test.go TestSyntaxShapes
#[test]
fn syntax_shapes() {
    for (src, shape, label) in [
        ("A", Shape::Rect, "A"),
        ("A[사각]", Shape::Rect, "사각"),
        ("A(둥근)", Shape::Round, "둥근"),
        ("A([경기장])", Shape::Stadium, "경기장"),
        ("A[[서브루틴]]", Shape::Subroutine, "서브루틴"),
        ("A[(DB)]", Shape::Cylinder, "DB"),
        ("A((원))", Shape::Circle, "원"),
        ("A{판단}", Shape::Diamond, "판단"),
        ("A{{육각}}", Shape::Hexagon, "육각"),
        ("A[/입력/]", Shape::Lean, "입력"),
        ("A[\\역\\]", Shape::LeanAlt, "역"),
        ("A[/위가 좁은\\]", Shape::Trap, "위가 좁은"),
        ("A[\\아래가 좁은/]", Shape::TrapAlt, "아래가 좁은"),
        ("A[\"괄호 [a] (b) {c} 글\"]", Shape::Rect, "괄호 [a] (b) {c} 글"),
        ("A[가<br>나<br/>다<BR />라]", Shape::Rect, "가\n나\n다\n라"),
        ("A[\"#quot;인용#quot; #35; #lt;b#gt; #9829;\"]", Shape::Rect, "\"인용\" # <b> ♥"),
        ("A[<b>굵게</b>]", Shape::Rect, "<b>굵게</b>"),
        ("A[  여러 칸  ]", Shape::Rect, "여러 칸"),
        ("A[]", Shape::Rect, ""),
        ("A:::cls", Shape::Rect, "A"),
        ("A[x]:::cls", Shape::Rect, "x"),
    ] {
        let (g, _) = read(&format!("flowchart TD\n{src}"));
        assert_eq!((g.nodes[0].shape, &*g.nodes[0].label), (shape, label), "{src}");
    }
}

/// flowchart_test.go TestSyntaxStructure
#[test]
fn syntax_structure() {
    for (src, dir) in [
        ("graph", Dir::Tb),
        ("graph TD", Dir::Tb),
        ("flowchart TB", Dir::Tb),
        ("flowchart BT", Dir::Bt),
        ("graph LR", Dir::Lr),
        ("flowchart RL", Dir::Rl),
    ] {
        assert_eq!(read(&format!("{src}\nA")).0.dir, dir, "{src}");
    }
    let (g, _) = read("graph LR;A-->B\n\n%% 주석 A-->C\n  B-->C\n");
    assert_eq!((&*edges(&g), g.dir), ("A->B B->C", Dir::Lr));

    // 나중 정의가 이기고, 노드의 줄은 처음 나온 줄이다
    let (g, _) = read("graph TD\nA[하나] --> B\nA[둘]\nB(셋)");
    assert_eq!((&*g.nodes[0].label, g.nodes[0].line, g.nodes[1].shape), ("둘", 2, Shape::Round));

    let (g, _) = read(
        "graph TD\nX --> A\nsubgraph s1 [첫 묶음]\n  A --> B\nend\nsubgraph 둘째 묶음\n  C\n  B\nend\n\
         subgraph \"따옴표 제목\"\n  D\nend\nsubgraph s4[\"따옴표 괄호\"]\n  E\nend\nsubgraph\n  F\nend",
    );
    let clusters: Vec<_> = g.clusters.iter().map(|c| (&*c.id, &*c.title)).collect();
    assert_eq!(
        clusters,
        [
            ("s1", "첫 묶음"),
            ("둘째 묶음", "둘째 묶음"),
            ("따옴표 제목", "따옴표 제목"),
            ("s4", "따옴표 괄호"),
            ("subgraph-5", "")
        ]
    );
    // B 는 처음 들어간 s1 에 남는다
    let members: Vec<_> = g.nodes.iter().map(|n| (&*n.id, n.cluster)).collect();
    assert_eq!(
        members,
        [("X", None), ("A", Some(0)), ("B", Some(0)), ("C", Some(1)), ("D", Some(2)), ("E", Some(3)), ("F", Some(4))]
    );

    let (_, r) =
        read("---\ntitle: \"분기 흐름<br>요약\"\n---\nflowchart LR\naccTitle: 접근성 이름\naccDescr {\n  여러 줄\n  설명\n}\nA");
    let h = &r.head;
    assert_eq!((&*h.caption.text, &*h.acc_title.text), ("분기 흐름 요약", "접근성 이름"));
    assert_eq!(h.acc_descr.text, "여러 줄\n설명");
    assert!(r.issues.is_empty());

    // 접근성 글은 줄 끝까지다 — `;` 로 나누지 않는다
    let (g, r) = read("graph TD\naccTitle: 매출; 비용 #35;1\naccDescr: 가; 나\nA");
    assert_eq!((&*r.head.acc_title.text, &*r.head.acc_descr.text), ("매출; 비용 #1", "가; 나"));
    assert_eq!(g.nodes.len(), 1);
    let (_, r) = read("graph TD\naccDescr: 한 줄 설명\naccDescr { 한 줄 } \nA");
    assert_eq!(r.head.acc_descr.text, "한 줄");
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
