//! 클래스도 배치의 성질 시험 — Go 판 `classdiag_test.go` 의 `TestLayoutProperties`(`checkLayout`)를 옮긴 것.

use super::layout::layout;
use super::*;
use crate::testkit::{Area, Rng, Svg, check_backed, check_gate, check_graph, check_inside, check_order, draws, turned};

/// 클래스 `n` 개, 관계 `m` 개 — 자기 관계·같은 짝의 여러 관계·양끝 모양·라벨·수량 글을 섞는다.
fn random_chart(rng: &mut Rng, n: usize, m: usize) -> String {
    const NAMES: [&str; 12] =
        ["고객", "주문", "주문항목", "결제수단", "카드결제", "상품", "A", "B", "Pay1", "x_y", "Đơn", "검토"];
    const MEMBERS: [&str; 9] = [
        "+이름 String",
        "-전화$",
        "#보호 int",
        "~패키지",
        "+주문하기(상품) 주문",
        "+합계() decimal",
        "+결제(금액) bool*",
        "생성()$",
        "x",
    ];
    const LABELS: [&str; 7] =
        ["", "", "", " : 주문한다", " : 담는다", " : 1단계 확인", " : 아주 긴 관계 라벨이 여러 줄로 나뉘어 그려진다 정말로 길다"];
    const CARDS: [&str; 8] = ["", "", "", "\"1\"", "\"*\"", "\"0..1\"", "\"1..*\"", "\"많음\""];
    let name = |i: usize| format!("{}{i}", NAMES[i % NAMES.len()]);
    let mut b = format!("classDiagram\n{}", rng.pick(&["", "direction LR\n", "direction BT\n", "direction RL\n"]));
    for i in 0..n {
        b += &format!("class {} {{\n", name(i));
        if rng.one_in(5) {
            b += "<<interface>>\n";
        }
        for _ in 0..rng.below(5) {
            b += &format!("{}\n", rng.pick(&MEMBERS));
        }
        b += "}\n";
    }
    for _ in 0..m {
        let (from, to) = (rng.below(n), rng.below(n));
        let shapes = ["", "", "<|", "|>", "*", "o", "<", ">"];
        let (left, right) = (rng.pick(&shapes), rng.pick(&shapes));
        let (c1, c2) = if from == to { ("", "") } else { (rng.pick(&CARDS), rng.pick(&CARDS)) };
        let line = if rng.one_in(3) { ".." } else { "--" };
        b += &format!("{} {c1} {left}{line}{right} {c2} {}{}\n", name(from), name(to), rng.pick(&LABELS));
    }
    b
}

fn check(src: &str) {
    let (c, _) = parse::parse(src.as_bytes()).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let l = layout(&c).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let boxes: Vec<Area> = l.boxes.iter().zip(&l.at).map(|(b, at)| Area::around(*at, b.w, b.h)).collect();
    let cards: Vec<Area> = l.cards.iter().map(|c| Area::around(c.c, c.w, c.h)).collect();
    check_graph((l.w, l.h), &boxes, &l.edges, &cards, 0.01, src);
    assert_eq!(l.cards.len(), c.relations.iter().flat_map(|r| &r.cards).filter(|t| !t.is_empty()).count(), "{src}");

    let mut tips = Vec::new();
    for (r, e) in c.relations.iter().zip(&l.edges) {
        for (class, end, p) in [(r.from, r.ends[0], e.pts[0]), (r.to, r.ends[1], e.pts[e.pts.len() - 1])] {
            assert!(boxes[class].border_dist((p.x, p.y)) < 0.5, "관계의 끝이 상자 테두리가 아님\n{src}");
            if end != End::None {
                tips.push(p);
            }
        }
    }
    let svg = Svg::read(&draws(render, src));
    // 끝 모양은 관계의 끝에서 시작한다
    let shapes = ["cls-ext", "cls-comp", "cls-agg", "cls-dep"];
    let drawn: Vec<_> = svg.els.iter().filter(|e| shapes.iter().any(|s| e.is(s))).collect();
    assert_eq!(drawn.len(), tips.len(), "{src}");
    for (e, p) in drawn.iter().zip(tips) {
        let (x, y) = e.points[0];
        assert!((x - p.x).abs() <= 0.051 && (y - p.y).abs() <= 0.051, "끝 모양이 관계의 끝에서 시작하지 않음\n{src}");
    }
    check_inside(&svg, src);
    check_order(&svg, &["cls-rel", "cls-lbg", "cls-card", "cls-box"], src);
    check_backed(&svg, "cls-lbg", &["cls-lbl"], src);
}

/// policy_test.go TestGateCoversAllText·TestGateLines(필드 목록만)
#[test]
fn gate_covers_text() {
    let src = "classDiagram\nclass 값1~값2~ {\n<<interface>>\n+값3\n+값4()\n}\nA \"값5\" --> \"값6\" B : 값7";
    let (c, _) = parse::parse(src.as_bytes()).unwrap();
    check_gate(render, src, |f| c.each_text(f));
}

#[test]
fn layout_properties() {
    let mut rng = Rng(20_261_031);
    for _ in 0..150 {
        let (n, m) = (1 + rng.below(14), rng.below(22));
        check(&random_chart(&mut rng, n, m));
    }
    let long = |s: &str, n: usize| s.repeat(n);
    let mut wide = String::from("class 넓은 {\n");
    for i in 0..MAX_MEMBERS {
        wide += &format!("+멤버{i} 아주 긴 형식 이름이 붙은 속성 {}\n", long("나", i % 30));
    }
    wide += "}\n넓은 --> 좁은\n";
    let mut all = String::from("class C0\n");
    for i in 1..MAX_CLASSES {
        all += &format!("C{} \"1\" --> \"*\" C{i}\n", i / 2);
    }
    let bodies = [
        "class A".into(),
        format!("class {0} {{\n+{1}\n}}\n{0} --> B : {0}", long("가", 200), long("가", 100)),
        "A --> A : 자기\nA ..|> A\nA *-- A".into(),
        "A \"1\" --> \"*\" B : 하나\nA \"0..1\" --> \"1..*\" B : 둘\nA <|--|> B\nB o--* A : 셋".into(),
        format!("A \"{}\" -- \"{}\" B\nA \"x\" -- C\nA \"y\" -- D\nA \"z\" -- E", long("가", 20), long("나", 20)),
        wide,
        all,
        "class 빈 {\n}\nclass 몸 {\n<<interface>>\n}\n빈 --> 몸".into(),
        format!(
            "class {0}~T1, T2~ {{\n<<interface>>\n+목록 List~{1}끝~\n+깊이 A~B~C~D~E~F~~~~~$\n+찾기(키 List~K~) Map~K, {2}~*\n}}\n\
             {0}~X~ \"1\" --> \"*\" 사전~{3}값~ : 담는다\n사전 --> 사전",
            long("가", 190),
            long("항목 ", 30),
            long("값", 120),
            long("키, ", 40)
        ),
    ];
    for src in turned("classDiagram", &bodies) {
        check(&src);
    }
}
