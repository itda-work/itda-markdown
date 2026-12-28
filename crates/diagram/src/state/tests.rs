//! 상태도 배치의 성질 시험 — Go 판 `state_test.go` 의 `TestLayoutProperties` 를 옮긴 것.

use super::layout::{ROUND_R, Shape, layout};
use super::*;
use crate::LINE_H;
use crate::layered::Pt;
use crate::testkit::{Area, Rng, Svg, check_backed, check_gate, check_graph, check_inside, check_order, draws, turned};

fn name(i: usize) -> String {
    const NAMES: [&str; 12] = ["접수", "결제", "배송", "A", "B_1", "Payment", "재고", "완료", "취소", "검토", "보류", "환불"];
    format!("{}{i}", NAMES[i % NAMES.len()])
}

fn declare(rng: &mut Rng, i: usize) -> String {
    let id = name(i);
    let kind = rng.pick(&["", "", "", "", " <<choice>>", " <<fork>>", " <<join>>"]);
    if !kind.is_empty() {
        format!("state {id}{kind}\n")
    } else if rng.one_in(3) {
        format!("{id} : 설명 {}\n", "긴 글 ".repeat(rng.below(10)))
    } else if rng.one_in(4) {
        format!("state \"보이는 {id}\" as {id}\n")
    } else {
        id + "\n"
    }
}

fn transition(rng: &mut Rng, from: &str, to: &str) -> String {
    let label = rng.pick(&["", "", "", "", " : 다음", " : 여러 낱말 라벨", " : 긴 라벨 긴 라벨 긴 라벨 긴 라벨 긴 라벨"]);
    format!("{from} --> {to}{label}\n")
}

/// 상태 `n` 개, 전이 `m` 개 — 자기 전이·같은 쌍의 여러 전이·`[*]`·특수 상태·복합 상태를 섞는다.
fn random_chart(rng: &mut Rng, n: usize, m: usize) -> String {
    let mut b = String::from("stateDiagram-v2\n");
    if rng.one_in(3) {
        b += &format!("direction {}\n", rng.pick(&["TB", "BT", "LR", "RL"]));
    }
    let groups = if n > 3 { rng.below(4) } else { 0 };
    let mut members = vec![Vec::new(); groups];
    for i in 0..n {
        if groups > 0 && rng.one_in(2) {
            members[rng.below(groups)].push(i);
        } else {
            b += &declare(rng, i);
        }
    }
    for (g, members) in members.iter().enumerate() {
        b += &format!("state 묶음{g} {{\n");
        for &i in members {
            b += &declare(rng, i);
        }
        if let (Some(&first), Some(&last)) = (members.first(), members.last()) {
            b += &transition(rng, "[*]", &name(first));
            for k in 1..members.len() {
                let from = members[rng.below(k)];
                b += &transition(rng, &name(from), &name(members[k]));
            }
            b += &transition(rng, &name(last), "[*]");
        } else {
            b += &format!("안{g}\n");
        }
        b += "}\n";
    }
    b += &transition(rng, "[*]", &name(0));
    for _ in 0..m {
        let (from, to) = (rng.below(n), rng.below(n));
        b += &transition(rng, &name(from), &name(to));
    }
    if rng.one_in(2) {
        b += &transition(rng, &name(n - 1), "[*]");
    }
    b
}

/// 점과 모양 테두리의 거리(밖은 +, 안은 −). 구현의 자르기를 쓰지 않고 따로 잰다.
fn border_dist(s: &Shape, c: Pt, (x, y): (f64, f64)) -> f64 {
    let (dx, dy, hw, hh) = ((x - c.x).abs(), (y - c.y).abs(), s.w / 2.0, s.h / 2.0);
    match s.kind {
        Kind::Start | Kind::End => dx.hypot(dy) - hw,
        Kind::Choice => (dx / hw + dy / hh - 1.0) * hw * hh / hw.hypot(hh),
        Kind::Normal | Kind::Bar => {
            let r = if s.kind == Kind::Normal { ROUND_R.min(hw).min(hh) } else { 0.0 };
            let (qx, qy) = (dx - (hw - r), dy - (hh - r));
            qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
        }
    }
}

fn check(src: &str) {
    let (c, _) = parse::parse(src.as_bytes()).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let l = layout(&c).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let at = &l.at;
    let boxes: Vec<Area> = at.nodes.iter().map(|n| Area::around(n.c, n.w, n.h)).collect();
    check_graph((at.w, at.h), &boxes, &at.edges, &[], 0.5, src);
    for s in l.shapes.iter().filter(|s| s.kind == Kind::Bar) {
        assert_eq!(s.w > s.h, matches!(c.dir, Dir::Tb | Dir::Bt), "막대의 방향이 흐름과 맞지 않음\n{src}");
    }
    for (i, b) in at.clusters.iter().enumerate() {
        let area = Area(b.x, b.y, b.x + b.w, b.y + b.h);
        let title = Area(b.x, b.y, b.x + b.w, b.y + b.title.len() as f64 * LINE_H + 4.0);
        assert!(b.show && Area(0.0, 0.0, at.w, at.h).contains(area, 0.01), "묶음 {i} 가 그림 밖\n{src}");
        for (s, state) in c.states.iter().zip(&boxes) {
            let ok = if s.composite == Some(i) { area.contains(*state, 0.01) } else { !area.overlaps(*state, 0.5) };
            assert!(ok && !title.overlaps(*state, 0.5), "묶음 {i} 와 상태 {}\n{src}", s.id);
        }
    }
    let svg = Svg::read(&draws(render, src));
    let heads: Vec<_> = svg.of("st-head").collect();
    assert_eq!(heads.len(), c.transitions.len(), "{src}");
    let dist = |v: usize, p: (f64, f64)| border_dist(&l.shapes[v], at.nodes[v].c, p).abs();
    for ((t, e), head) in c.transitions.iter().zip(&at.edges).zip(heads) {
        let (first, last) = (e.pts[0], e.pts[e.pts.len() - 1]);
        assert!(dist(t.from, (first.x, first.y)) <= 0.15, "전이의 시작이 테두리에서 떨어짐\n{src}");
        assert!(dist(t.to, (last.x, last.y)) <= 0.15, "전이의 끝이 테두리에서 떨어짐\n{src}");
        // 그려진 화살촉의 끝도 테두리에 닿는다
        assert!(dist(t.to, head.points[0]) <= 0.15, "화살촉이 테두리에서 떨어짐\n{src}");
    }
    check_inside(&svg, src);
    check_order(&svg, &["st-cl-t", "st-tr", "st-head", "st-lbg"], src);
    let states = ["st-node", "st-start", "st-end", "st-choice", "st-bar"];
    let first = svg.els.iter().position(|e| states.iter().any(|s| e.is(s)));
    let last = svg.els.iter().rposition(|e| ["st-head", "st-lbl"].iter().any(|s| e.is(s)));
    assert!(last < first, "상태가 전이보다 먼저 그려짐\n{src}");
    check_backed(&svg, "st-lbg", &["st-lbl"], src);
}

/// TestGateCoversAllText
#[test]
fn gate_covers_text() {
    let src = "stateDiagram-v2\n값1\nstate \"값2\" as A\nA : 값3\nstate \"값4\" as M {\nB --> C : 값5\n}\nstate 값6 {\nD\n}";
    let (c, _) = parse::parse(src.as_bytes()).unwrap();
    check_gate(render, src, |f| c.each_text(f));
}

/// TestGateMatchesFieldChecks — 관문이 문장마다의 검사와 같은 줄 번호·문구를 낸다.
#[test]
fn gate_matches_field_checks() {
    const BAD: &str = "x\u{fffe}y";
    for src in [
        "stateDiagram-v2\nB\nA : §",
        "stateDiagram-v2\nB\nstate \"§\" as A",
        "stateDiagram-v2\nB\nA --> B : §",
        "stateDiagram-v2\nB\nstate \"§\" as M {\nA\n}",
        "stateDiagram-v2\nB\naccTitle: §",
        "stateDiagram-v2\nB\naccDescr: §",
        "stateDiagram-v2\nB\naccDescr {\n§\n}",
    ] {
        let want = parse::parse(src.replace('§', BAD).as_bytes()).map(|_| ()).expect_err(src);
        let (c, r) = parse::parse(src.replace('§', "x").as_bytes()).unwrap_or_else(|e| panic!("{e}\n{src}"));
        let got = crate::gate(|f| {
            // 읽은 값 「x」 를 나쁜 글자로 바꿔 관문에 넘긴다
            let mut swap = |what: &str, v: &str, line: usize| f(what, if v == "x" { BAD } else { v }, line);
            r.head.each_text(&mut swap)?;
            c.each_text(&mut swap)
        });
        assert_eq!(got, Err(want), "{src}");
    }
}

/// state_test.go 의 summary 와 같은 글. 갈래와 합류는 Rust 판이 가르지 않아 정답에도 「막대」 로 적혀 있다.
fn read(src: &str) -> Result<(String, crate::reader::Reader), Error> {
    let (c, r) = parse::parse(src.as_bytes())?;
    let mut b = format!("dir={}", c.dir as u8);
    for s in &c.states {
        b += &format!(" {}", s.id);
        b += match s.kind {
            Kind::Normal => "",
            Kind::Start => "(start)",
            Kind::End => "(end)",
            Kind::Choice => "(choice)",
            Kind::Bar => "(막대)",
        };
        if !s.descr.is_empty() {
            b += &format!("[{}]", s.descr.iter().map(|d| &*d.text).collect::<Vec<_>>().join("/"));
        }
        if let Some(i) = s.composite {
            b += &format!("@{}", c.composites[i].id);
        }
    }
    b += " |";
    for t in &c.transitions {
        b += &format!(" {}>{}", c.states[t.from].id, c.states[t.to].id);
        if !t.label.is_empty() {
            b += &format!("\"{}\"", t.label);
        }
    }
    b += " |";
    for m in &c.composites {
        b += &format!(" {}\"{}\"", m.id, m.title);
    }
    let (title, descr) = (&r.head.acc_title.text, &r.head.acc_descr.text);
    if !title.is_empty() || !descr.is_empty() {
        b += &format!(" | acc={title}/{descr}");
    }
    Ok((b, r))
}

/// judge_test.go TestJudgeBoundaryProperties 의 원문
#[test]
fn judge_answers() {
    crate::judge::check("state", read);
}

#[test]
#[ignore = "JUDGE_DIR 가 필요"]
fn judge_answers_in_dir() {
    crate::judge::check_all("state", read);
}

/// state_test.go TestDeterminism
#[test]
fn deterministic() {
    let mut rng = Rng(410);
    let srcs: Vec<_> = (0..60).map(|_| (1 + rng.below(16), rng.below(26))).collect();
    let srcs: Vec<_> = srcs.into_iter().map(|(n, m)| random_chart(&mut rng, n, m)).collect();
    crate::testkit::draws_same(render, &srcs, 1);
}

#[test]
fn layout_properties() {
    let mut rng = Rng(4093);
    for _ in 0..250 {
        let (n, m) = (1 + rng.below(16), rng.below(24));
        check(&random_chart(&mut rng, n, m));
    }
    let all: String = (0..MAX_STATES).map(|i| format!("S{i} --> S{}\n", (i * 7 + 3) % MAX_STATES)).collect();
    let long = format!(
        "state \"{}\" as A\nA : {}\nA : 둘째 설명\nA --> A : 자기\nA --> A : 또\nA --> B : {}",
        "아주 긴 상태 이름 ".repeat(8),
        "긴 설명 글 ".repeat(15),
        "긴 라벨 ".repeat(10)
    );
    let kinds = "[*] --> A\nA --> B : 하나\nA --> B : 둘\nB --> A : 셋\nA --> A : 넷\nstate F <<fork>>\nstate J <<join>>\n\
        state C <<choice>>\nB --> F\nF --> X\nF --> Y\nX --> J\nY --> J\nJ --> C\nC --> [*] : 끝\nC --> A : 다시";
    let composites = "state 첫 {\n[*] --> 가\n가 --> 나\n나 --> [*]\n}\nstate \"둘째 묶음\" as 둘 {\n[*] --> 다\n다 --> 라 : 이음\n}\n\
        나 --> 다\n라 --> 끝\n[*] --> 가\nstate 셋 {\n마\n}";
    for src in turned("stateDiagram-v2", &["A".into(), all, long, kinds.into(), composites.into()]) {
        check(&src);
    }
}
