//! 크기 상한 — 종류마다의 Go 시험 `TestLimits`(흐름도는 `TestBounded` 의 원문까지)를 옮긴 것. 상한까지는 그리고 하나 넘으면 받지 않는다.

mod common;

use common::{Render, draws, rejects};
use diagram::layered::{Edge, Graph, Node, layout};
use diagram::{MAX_LABEL, MAX_SOURCE, classdiag, er, flowchart, gantt, parse_frontmatter, sequence, state, timeline};

/// `item(0)`…`item(n-1)` 을 이은 글.
fn many(n: usize, item: impl Fn(usize) -> String) -> String {
    (0..n).map(item).collect()
}

/// `max` 개는 그리고, 하나 더 넣으면 그 줄에서 받지 않는다. 한 항목은 `lines` 줄이고 머리는 `head` 의 줄 수다.
fn limit(render: Render, head: &str, max: usize, lines: usize, msg: &str, item: impl Fn(usize) -> String) {
    draws(render, &format!("{head}{}", many(max, &item)));
    let line = head.matches('\n').count() + max * lines + 1;
    rejects(render, &format!("{head}{}", many(max + 1, &item)), line, msg);
}

/// 라벨 글자 수 — `§` 자리에 200자는 그리고 201자는 받지 않는다.
fn label_limit(render: Render, src: &str, line: usize) {
    draws(render, &src.replace('§', &"가".repeat(MAX_LABEL)));
    rejects(render, &src.replace('§', &"가".repeat(MAX_LABEL + 1)), line, "자를 넘음");
}

/// 깊은 입력에서 스택이 넘치지 않는다 — 256KB 스택(시험의 기본은 2MB)에서 원문 상한까지 깊게 겹친다.
#[test]
fn deep_inputs() {
    let run = || {
        let fill = |head: &str, item: &str| format!("{head}{}", item.repeat((MAX_SOURCE - head.len() - 8) / item.len()));
        for open in ["[", "{a: ", "- ", "? ", "[{a: ", "!!seq [", "&a ["] {
            // 원문으로 오는 frontmatter 와, 상한 없이 바로 부르는 경우(YAML 의 깊이 상한 10000 을 넘긴다)
            let _ = flowchart::render(format!("{}\n---\ngraph", fill("---\nx: ", open)).as_bytes());
            assert!(parse_frontmatter(&format!("---\nx: {}\n---\n", open.repeat(20_000))).is_err());
        }
        let nested = format!("---\nx: {}{}\ntitle: 제목\n---\n", "[".repeat(9_000), "]".repeat(9_000));
        assert!(parse_frontmatter(&nested).is_ok());
        for (render, head, item) in [
            (flowchart::render as Render, "graph TD\nA", "[("),
            (flowchart::render, "graph TD\n", "subgraph a\n"),
            (flowchart::render, "graph TD\nA", " --> A"),
            (sequence::render, "sequenceDiagram\n", "loop\n"),
            (state::render, "stateDiagram-v2\n", "state A {\n"),
            (classdiag::render, "classDiagram\nclass A {\n+", "A~"),
            (classdiag::render, "classDiagram\nclass A", "~T"),
            (er::render, "erDiagram\n", "A {\n"),
            (timeline::render, "timeline\n2026", " : a"),
            (gantt::render, "gantt\na :", "after a "),
        ] {
            let _ = render(fill(head, item).as_bytes());
        }
        // 계층이 가장 깊은 배치 — 노드 상한의 사슬
        draws(flowchart::render, &format!("graph TD\n{}", many(149, |i| format!("n{i} ----> n{}\n", i + 1))));
        let nodes = vec![Node { w: 10.0, h: 10.0, cluster: None }; 5_000];
        let edges = (1..5_000).map(|i| Edge { from: i - 1, to: i, length: 1, ..Edge::default() }).collect();
        assert!(layout(&Graph { nodes, edges, node_sep: 10.0, rank_sep: 10.0, ..Graph::default() }).is_ok());
    };
    std::thread::Builder::new().stack_size(256 << 10).spawn(run).unwrap().join().unwrap();
}

#[test]
fn source_size() {
    for (render, head) in [
        (flowchart::render as Render, "graph LR\nA-->B\n"),
        (timeline::render, "timeline\n2026 : 사건\n"),
        (sequence::render, "sequenceDiagram\nA->>B: x\n"),
        (er::render, "erDiagram\nA\n"),
        (state::render, "stateDiagram-v2\nA\n"),
        (classdiag::render, "classDiagram\nclass A\n"),
        (gantt::render, "gantt\na :2026-01-01, 1d\n"),
    ] {
        let fill = |n: usize| format!("{head}%%{}", "x".repeat(n - head.len() - 2));
        draws(render, &fill(MAX_SOURCE));
        rejects(render, &fill(MAX_SOURCE + 1), 0, "KB 를 넘음");
    }
}

#[test]
fn flowcharts() {
    use flowchart::*;
    let head = "graph LR\n";
    limit(render, head, MAX_NODES, 1, "노드가", |i| format!("n{i}\n"));
    limit(render, head, MAX_EDGES, 1, "화살표가", |i| format!("n{} --> n{}\n", i % 20, (i * 7 + 1) % 20));
    let subgraphs = |n| format!("{head}{}", many(n, |i| format!("subgraph s{i}\nn{i}\nend\n")));
    draws(render, &subgraphs(MAX_SUBGRAPHS));
    rejects(render, &subgraphs(MAX_SUBGRAPHS + 1), 2 + 3 * MAX_SUBGRAPHS, "subgraph");
    label_limit(render, "graph LR\nA[§]", 2);
    label_limit(render, "graph LR\nA -->|§| B", 2);
    // & 의 곱도 화살표 상한에 걸린다
    let names = |c: char| many(20, |i| format!("{c}{i} & ")) + &c.to_string();
    rejects(render, &format!("{head}{} --> {}", names('a'), names('b')), 2, "화살표가");
}

/// TestBounded — 상한 가까운 큰 입력과 원문을 꽉 채운 입력. 끝나는지와 결과만 본다(시간은 재지 않는다).
#[test]
fn flowcharts_bounded() {
    let mut rng = common::Rng(1);
    let mut dense = String::new();
    for i in 0..300 {
        dense += &format!("n{}[노드 {i}] -->|간선 {i}| n{}\n", rng.below(150), rng.below(150));
    }
    let groups = many(30, |c| {
        let inner = many(5, |k| format!("c{c}_{k} --> c{c}_{}\n", (k + 1) % 5));
        format!("subgraph s{c} [묶음 {c}]\n{inner}end\n")
    });
    let mut links = String::new();
    for _ in 0..150 {
        links += &format!("c{}_{} -->|x| c{}_{}\n", rng.below(30), rng.below(5), rng.below(30), rng.below(5));
    }
    let chain = many(149, |i| format!("n{i} --> n{}\n", i + 1));
    // 노드 150 + 사슬 더미 149 + 긴 간선 46개의 더미 = 점 상한 바로 아래
    let below = many(46, |i| format!("n0 -->|라벨 {i}| n{}\n", 149 - i));
    for body in [dense, groups + &links, chain + &below] {
        assert!(draws(flowchart::render, &format!("flowchart TD\n{body}")).len() <= 1 << 20);
    }
    let long = many(149, |i| format!("n{i} ----> n{}\n", i + 1)) + &many(151, |i| format!("n0 -->|라벨| n{}\n", 149 - i % 150));
    assert!(flowchart::render(format!("flowchart TD\n{long}").as_bytes()).is_err());

    let n = MAX_SOURCE;
    for src in [
        format!("graph TD\nA[{}", "[(".repeat(n / 2 - 20)),
        format!("graph TD\nA[\"{}", "a".repeat(n - 20)),
        format!("graph TD\nA -- {}", "- ".repeat(n / 2 - 20)),
        format!("graph TD\n{}", ";".repeat(n - 20)),
        format!("graph TD\nA[{}]", "<br".repeat(n / 3 - 20)),
        format!("graph TD\nA[{}]", "#123".repeat(n / 4 - 20)),
        format!("graph TD\n{}A", "%%\n".repeat(n / 3 - 20)),
        format!("graph TD\n{}", "subgraph\nend\n".repeat(n / 13 - 2)),
    ] {
        let _ = flowchart::render(src.as_bytes());
    }
}

#[test]
fn timelines() {
    use timeline::*;
    let head = "timeline\n";
    limit(render, head, MAX_PERIODS, 1, "시기가 60", |i| format!("{} : 사건\n", 2000 + i));
    let full = |i: usize| format!("{}{}\n", 2000 + i, " : 사건".repeat(MAX_EVENTS_PER_PERIOD));
    limit(render, head, MAX_EVENTS / MAX_EVENTS_PER_PERIOD, 1, "사건 합계가 300", full);
    rejects(render, &format!("{head}2026{}", " : 사건".repeat(MAX_EVENTS_PER_PERIOD + 1)), 2, "시기 하나의 사건이 20");
    let section = |i: usize| format!("section 구역{i}\n{} : 사건\n", 2000 + i);
    limit(render, head, MAX_SECTIONS, 2, "section 이 20", section);
    label_limit(render, "timeline\n§ : 사건", 2);
    label_limit(render, "timeline\n2026 : §", 2);
}

#[test]
fn sequences() {
    use sequence::*;
    limit(render, "sequenceDiagram\n", MAX_ACTORS, 1, "참여자가 50", |i| format!("P{i}->>P{i}: x\n"));
    let head = "sequenceDiagram\nA->>B: x\n";
    limit(render, head, MAX_EVENTS - 1, 1, "메시지·메모 합계가 500", |i| format!("A->>A: {i}\n"));
    limit(render, head, MAX_BLOCKS, 2, "묶음이 100", |_| "loop\nend\n".into());
    let nested = |n: usize| format!("{head}{}{}", "loop\n".repeat(n), "end\n".repeat(n));
    draws(render, &nested(MAX_DEPTH));
    rejects(render, &nested(MAX_DEPTH + 1), 3 + MAX_DEPTH, "깊이가 10");
    limit(render, "sequenceDiagram\n", MAX_BOXES, 3, "box 가 20", |i| format!("box b{i}\nparticipant P{i}\nend\n"));
    label_limit(render, "sequenceDiagram\nA->>B: §", 2);
    label_limit(render, "sequenceDiagram\nparticipant A as §", 2);
}

#[test]
fn ers() {
    use er::*;
    limit(render, "erDiagram\n", MAX_ENTITIES, 1, "엔티티가", |i| format!("E{i}\n"));
    limit(render, "erDiagram\n", MAX_RELATIONS, 1, "관계가", |i| format!("A ||--o{{ B : r{i}\n"));
    let attrs = |n: usize| format!("erDiagram\nA {{\n{}}}\n", many(n, |i| format!("  int a{i}\n")));
    draws(render, &attrs(MAX_ATTRS_PER_ENTITY));
    rejects(render, &attrs(MAX_ATTRS_PER_ENTITY + 1), 3 + MAX_ATTRS_PER_ENTITY, "속성이");
    // 엔티티마다 꽉 채워 속성 합계를 넘긴다
    let full = |e: usize| format!("E{e} {{\n{}}}\n", "  t a\n".repeat(MAX_ATTRS_PER_ENTITY));
    let entities = MAX_ATTRS / MAX_ATTRS_PER_ENTITY;
    draws(render, &format!("erDiagram\n{}", many(entities, full)));
    let e = render(format!("erDiagram\n{}", many(entities + 1, full)).as_bytes()).map(|_| ()).unwrap_err();
    assert!(e.msg.contains("속성 합계"), "{e}");
    label_limit(render, "erDiagram\nA[\"§\"]", 2);
}

#[test]
fn states() {
    use state::*;
    let head = "stateDiagram-v2\n";
    limit(render, head, MAX_STATES, 1, "상태가", |i| format!("S{i}\n"));
    limit(render, head, MAX_TRANSITIONS, 1, "전이가", |i| format!("S{} --> S{}\n", i % 40, (i * 7 + 1) % 40));
    limit(render, head, MAX_COMPOSITES, 3, "복합 상태가", |i| format!("state C{i} {{\nX{i}\n}}\n"));
    limit(render, head, MAX_DESCRS, 1, "설명이", |i| format!("A : 설명{i}\n"));
    for src in ["A --> B : §", "A : §", "state \"§\" as A", "§", "X --> §", "state § {\nX\n}"] {
        label_limit(render, &format!("{head}{src}"), 2);
    }
}

#[test]
fn classes() {
    use classdiag::*;
    let head = "classDiagram\n";
    limit(render, head, MAX_CLASSES, 1, "클래스가", |i| format!("class C{i}\n"));
    limit(render, head, MAX_RELATIONS, 1, "관계가", |i| format!("A{} --> B{}\n", i % 10, i % 7));
    let members = |n: usize| format!("{head}class A {{\n{}}}", many(n, |i| format!("+m{i}\n")));
    draws(render, &members(MAX_MEMBERS));
    rejects(render, &members(MAX_MEMBERS + 1), MAX_MEMBERS + 3, "멤버가");
    for src in ["class §", "A : §", "A --> B : §"] {
        label_limit(render, &format!("{head}{src}"), 2);
    }
    // 제네릭 이름은 상자 제목 「이름<인자>」 로 센다
    let generic = |n: usize| format!("{head}class {}~T, U~", "가".repeat(n));
    draws(render, &generic(MAX_LABEL - 6));
    rejects(render, &generic(MAX_LABEL - 5), 2, "넘음");
    let card = |n: usize| format!("{head}A \"{}\" --> B", "가".repeat(n));
    draws(render, &card(MAX_CARD));
    rejects(render, &card(MAX_CARD + 1), 2, "넘음");
}

#[test]
fn gantts() {
    use gantt::*;
    limit(render, "gantt\n", MAX_TASKS, 1, "작업이 150", |i| format!("작업{i} :2026-01-01, 1d\n"));
    limit(render, "gantt\n", MAX_SECTIONS, 2, "section 이 30", |i| format!("section 구역{i}\n작업 :2026-01-01, 1d\n"));
    label_limit(render, "gantt\n§ :2026-01-01, 1d", 2);
    // 기간 상한은 단위마다 100년이다(1년 = 365.25일)
    for (max, unit) in [
        (100, "y"),
        (1200, "M"),
        (5217, "w"),
        (36_525, "d"),
        (876_600, "h"),
        (52_596_000, "m"),
        (3_155_760_000, "s"),
        (3_155_760_000_000u64, "ms"),
    ] {
        let src = |n: u64| format!("gantt\na :2026-01-01, {n}{unit}");
        draws(render, &src(max));
        rejects(render, &src(max + 1), 2, "100년을 넘음");
    }
    rejects(render, "gantt\na :2026-01-01, 99999999999999999d", 2, "100년을 넘음");
    rejects(render, "gantt\na :2026-01-01, 99y\nb :2100-01-01, 99y", 3, "날짜 범위가 100년");
    for (tick, msg) in [
        ("1001day", "1000 을 넘음"),
        ("12345week", "1000 을 넘음"),
        // 64비트에서 넘쳐 음수가 되는 수는 꼴 오류로 읽힌다(Go 와 같다)
        ("9223372036854775808day", "숫자+단위가 아님"),
        ("0day", "숫자+단위가 아님"),
        ("1hour", "단위 hour"),
    ] {
        rejects(render, &format!("gantt\ntickInterval {tick}\na :2026-01-01, 1d"), 2, msg);
    }
}
