//! ER 배치의 성질 시험 — Go 판 `er_test.go` 의 `TestLayoutProperties` 를 옮긴 것.

use super::layout::layout;
use super::*;
use crate::testkit::{Area, Rng, Svg, check_backed, check_gate, check_graph, check_inside, check_order, draws, turned};

/// 엔티티 `n` 개, 관계 `m` 개 — 자기 관계·같은 쌍의 여러 관계를 섞는다.
fn random_chart(rng: &mut Rng, n: usize, m: usize) -> String {
    const NAMES: [&str; 12] =
        ["고객", "주문", "상품", "A", "B_1", "LINE-ITEM", "배송지", "Payment", "재고", "카테고리", "쿠폰", "리뷰"];
    let name = |i: usize| format!("{}{i}", NAMES[i % NAMES.len()]);
    let mut b = String::from("erDiagram\n");
    if rng.one_in(3) {
        b += &format!("direction {}\n", rng.pick(&["TB", "BT", "LR", "RL"]));
    }
    for i in 0..n {
        b += &name(i);
        if rng.one_in(3) {
            b += &format!("[\"보이는 이름 {}\"]", "가나".repeat(rng.below(8)));
        }
        let attrs = rng.below(6);
        if attrs > 0 {
            b += " {\n";
            for a in 0..attrs {
                let ty = rng.pick(&["string", "int", "decimal(10,2)", "날짜"]);
                let key = rng.pick(&[" PK", " PK, FK", "", ""]);
                b += &format!("  {ty} col{a}{key}");
                if rng.one_in(3) {
                    b += &format!(" \"설명 {}\"", "긴 글 ".repeat(rng.below(12)));
                }
                b += "\n";
            }
            b += "}";
        }
        b += "\n";
    }
    for _ in 0..m {
        let (left, right) = (rng.pick(&["|o", "||", "}o", "}|"]), rng.pick(&["o|", "||", "o{", "|{"]));
        let role = rng.pick(&["가진다", "\"\"", "\"여러 낱말 역할\"", "r"]);
        b += &format!("{} {left}{}{right} {} : {role}\n", name(rng.below(n)), rng.pick(&["--", ".."]), name(rng.below(n)));
    }
    b
}

fn check(src: &str) {
    let (c, _) = parse::parse(src.as_bytes()).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let l = layout(&c).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let boxes: Vec<Area> = l.boxes.iter().zip(&l.at).map(|(b, at)| Area::around(*at, b.w, b.h)).collect();
    check_graph((l.w, l.h), &boxes, &l.edges, &[], 0.5, src);
    for (r, ends) in c.relations.iter().zip(&l.ends) {
        for (end, entity, card) in [(&ends[0], r.a, r.left), (&ends[1], r.b, r.right)] {
            let b = boxes[entity];
            assert!(b.border_dist((end.tip.x, end.tip.y)) <= 0.1, "끝 기호가 엔티티 {entity} 의 테두리에서 떨어짐\n{src}");
            let out = end.at(1.0);
            let inside = Area(out.x, out.y, out.x, out.y);
            assert!(!b.contains(inside, -0.01), "끝 기호가 상자 안을 향함\n{src}");
            assert_eq!(end.card, card, "{src}");
        }
    }
    let svg = Svg::read(&draws(render, src));
    check_inside(&svg, src);
    check_order(&svg, &["er-rel", "er-mk", "er-rbg", "er-box"], src);
    check_backed(&svg, "er-rbg", &["er-role"], src);
}

/// policy_test.go TestGateCoversAllText
#[test]
fn gate_covers_text() {
    let src = "erDiagram\n값1\nA[\"값2\"] {\n  값3 값4 PK \"값5\"\n}\nA ||--o{ A : 값6";
    let (c, _) = parse::parse(src.as_bytes()).unwrap();
    check_gate(render, src, |f| c.each_text(f));
}

/// er_test.go 의 summary 와 같은 글.
fn read(src: &str) -> Result<(String, crate::reader::Reader), Error> {
    let (c, r) = parse::parse(src.as_bytes())?;
    let mut b = format!("dir={}", c.dir as u8);
    for e in &c.entities {
        b += &format!(" {}", e.id);
        if !e.alias.text.is_empty() {
            b += &format!("[{}]", e.alias.text);
        }
        let attr = |a: &Attribute| {
            let mut s = format!("{} {}", a.ty, a.name);
            if !a.keys.is_empty() {
                s += &format!(" {}", a.keys);
            }
            if !a.comment.is_empty() {
                s += &format!(" \"{}\"", a.comment);
            }
            s
        };
        if !e.attrs.is_empty() {
            b += &format!("{{{}}}", e.attrs.iter().map(attr).collect::<Vec<_>>().join("; "));
        }
    }
    let card = |c| match c {
        Card::ZeroOrOne => "ZERO_OR_ONE",
        Card::ExactlyOne => "ONLY_ONE",
        Card::ZeroOrMore => "ZERO_OR_MORE",
        Card::OneOrMore => "ONE_OR_MORE",
    };
    let quote = crate::unicode::go_quote;
    for r in &c.relations {
        let line = if r.identifying { "--" } else { ".." };
        let (from, to) = (&c.entities[r.a].id, &c.entities[r.b].id);
        b += &format!(" | {from} {}{line}{} {to} {}", card(r.left), card(r.right), quote(&r.role));
    }
    let (title, descr) = (&r.head.acc_title.text, &r.head.acc_descr.text);
    if !title.is_empty() || !descr.is_empty() {
        b += &format!(" acc={}/{}", quote(title), quote(descr));
    }
    Ok((b, r))
}

/// judge_test.go TestJudgeBoundaryProperties 의 원문
#[test]
fn judge_answers() {
    crate::judge::check("er", read);
}

#[test]
#[ignore = "JUDGE_DIR 가 필요"]
fn judge_answers_in_dir() {
    crate::judge::check_all("er", read);
}

/// er_test.go TestDeterminism
#[test]
fn deterministic() {
    let mut rng = Rng(409);
    let srcs: Vec<_> = (0..60).map(|_| (1 + rng.below(12), rng.below(16))).collect();
    let srcs: Vec<_> = srcs.into_iter().map(|(n, m)| random_chart(&mut rng, n, m)).collect();
    crate::testkit::draws_same(render, &srcs, 1);
}

#[test]
fn layout_properties() {
    let mut rng = Rng(4091);
    for _ in 0..250 {
        let (n, m) = (1 + rng.below(14), rng.below(22));
        check(&random_chart(&mut rng, n, m));
    }
    let all: String = (0..MAX_ENTITIES).map(|i| format!("E{i} ||--o{{ E{} : r\n", (i * 7 + 3) % MAX_ENTITIES)).collect();
    let mut wide = format!("A[\"{}\"] {{\n", "아주 긴 엔티티 이름 ".repeat(8));
    for i in 0..MAX_ATTRS_PER_ENTITY {
        wide += &format!("  varchar(255) column_name_{i} PK, FK, UK \"{}\"\n", "긴 설명 글 ".repeat(i % 15));
    }
    wide += &format!("}}\nA ||--o{{ A : 자기\nA ||--o{{ A : 또\nA }}|..|{{ B : \"{}\"\n", "긴 역할 ".repeat(10));
    let many = "A ||--o{ B : 하나\nA |o..o| B : 둘\nB }|--|{ A : 셋\nA ||--|| A : 넷\nA ||--|| A : 다섯";
    for src in turned("erDiagram", &["A".into(), all, wide, many.into()]) {
        check(&src);
    }
}
