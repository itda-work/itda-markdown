//! 그림 안내서(`spec/diagrams.md`). 표의 표기를 하나씩 그려 본다 — 지원은 경고 없이 그려지고, 쓰지 않는 줄은 경고하고 그리고, 미지원은 원문 + 경고다.

use std::sync::LazyLock;

use diagram::{classdiag, er, flowchart, gantt, sequence, state, timeline};
use testkit::{at, cut, marked, re};

use crate::{Out, assert_limits, backticked, cells, render, spec};

static GUIDE: LazyLock<String> = LazyLock::new(|| spec("diagrams.md"));

fn draw(body: &str) -> Out {
    render(&format!("```mermaid\n{body}\n```"))
}

/// 표의 「표기」 열을 줄마다. 칸을 ` · ` 로 나눈 조각에 백틱 코드가 있으면 그 코드들이고, 없으면 조각의 글이다(「같은 id 두 번」 같은 서술).
fn notations(table: &str) -> Vec<Vec<String>> {
    let mut lines = marked(&GUIDE, table).lines().filter(|l| l.starts_with("| "));
    let head = cells(lines.next().expect("머리 줄"));
    let col = head.iter().position(|c| c.trim() == "표기").unwrap_or_else(|| panic!("{table} 표에 「표기」 열이 없음"));
    let part = |p: &str| match &backticked(p)[..] {
        [] => vec![p.trim().to_owned()],
        codes => codes.iter().map(|c| c.replace(r"\|", "|").trim().to_owned()).collect(),
    };
    lines.map(|l| cells(l)[col].split(" · ").flat_map(part).filter(|c| !c.is_empty()).collect()).collect()
}

/// 한 표기를 어떻게 볼지.
enum Case {
    /// 이 원문이 경고 이만큼과 함께 그려진다
    Drawn(String, usize),
    /// 이 원문이 원문 + 경고 하나다
    Raw(String),
    /// 같은 줄의 다른 표기가 함께 본다
    Skip,
}

use Case::{Drawn, Raw, Skip};

fn check(c: &str, case: &Case) -> Option<String> {
    let (src, svg, warnings) = match case {
        Skip => return None,
        Drawn(src, n) => (src, true, *n),
        Raw(src) => (src, false, 1),
    };
    let r = draw(src);
    let ok = r.warnings.len() == warnings && r.has("<svg") == svg && (svg || r.has("language-mermaid"));
    (!ok).then(|| format!("{c:?}: 그림 {}(기대 {svg}), 경고 {:?}(기대 {warnings}개)", r.has("<svg"), r.warnings))
}

/// 표의 표기를 모두 본다. `must` 는 표에 있어야 하는 주요 표기의 앞부분이다 — 줄이 사라지면 보는 것도 사라지므로 따로 적는다.
#[track_caller]
fn table(name: &str, case: impl Fn(&str) -> Case, must: &[&str]) {
    let rows = notations(name);
    let (mut ran, mut bad) = (Vec::new(), Vec::new());
    for c in rows.iter().flatten() {
        let case = case(c);
        bad.extend(check(c, &case));
        if !matches!(case, Skip) {
            ran.push(c);
        }
    }
    assert!(bad.is_empty(), "{name}: {bad:#?}");
    assert!(ran.len() >= rows.len(), "{name}: 본 표기 {} 개 < 표의 줄 {} 개", ran.len(), rows.len());
    let missing: Vec<_> = must.iter().filter(|m| !ran.iter().any(|c| c.starts_with(**m))).collect();
    assert!(missing.is_empty(), "{name}: 표에 없음 {missing:?}");
}

/// `<!-- 이름-example -->` 뒤의 첫 그림이 경고 없이 그려지고 `want` 가 모두 있다.
#[track_caller]
fn example(name: &str, want: &[&str]) {
    let from = &GUIDE[at(&GUIDE, &format!("<!-- {name}-example -->"))..];
    let r = render(cut(from, "```mermaid", "\n````"));
    assert!(r.warnings.is_empty() && r.has("<svg"), "{name} 예제: {:?}\n{}", r.warnings, r.html);
    testkit::assert_has(name, &r.html, want);
}

/// 표기가 이것들 가운데 하나로 시작한다.
fn starts(c: &str, with: &[&str]) -> bool {
    with.iter().any(|w| c.starts_with(w))
}

const CONFIG: &str = "---\nconfig:\n  theme: dark\n---\n";

/// 쓰지 않는 줄 표에서 종류마다 같은 부분. `head` 뒤에 `body` 가 있는 것이 그려지는 가장 작은 그림이다.
fn ignored(c: &str, head: &str, body: &str) -> Option<Case> {
    match c {
        "---" | "title" => Some(Skip), // 같은 칸의 config: 가 본다
        "config:" => Some(Drawn(format!("{CONFIG}{head}{body}"), 1)),
        _ if c.starts_with("%%{") => Some(Drawn(format!("{c}\n{head}{body}"), 1)),
        _ => None,
    }
}

/// 글 하나를 담은 줄 `n` 개.
fn many(head: &str, n: usize, line: impl Fn(usize) -> String) -> String {
    (0..n).fold(head.to_owned(), |s, i| s + &line(i) + "\n")
}

/// 1~7장 흐름도. 표에서 백틱 코드만 본다.
#[test]
fn flowcharts() {
    // 문서 하나의 그림 수는 크레이트 밖에 나오지 않는 상수라, 명세의 수보다 하나 많은 그림을 그려 본다
    let row = "| 문서 하나의 그림 수 | ";
    let per_doc: usize = GUIDE[at(&GUIDE, row) + row.len()..].split(' ').next().unwrap().parse().unwrap();
    let r = render(&"```mermaid\ngraph TD\nA\n```\n\n".repeat(per_doc + 1));
    assert_eq!(r.html.matches("<svg").count(), per_doc, "문서 하나의 그림 수");
    let code = [
        ("그림 하나의 원문(바이트)", diagram::MAX_SOURCE),
        ("노드 수", flowchart::MAX_NODES),
        ("화살표 수", flowchart::MAX_EDGES),
        ("묶음(subgraph) 수", flowchart::MAX_SUBGRAPHS),
        ("라벨 하나의 글자 수", diagram::MAX_LABEL),
        ("화살표 길이", flowchart::MAX_LENGTH),
        ("문서 하나의 그림 수", per_doc),
    ];
    assert_limits(&GUIDE, "diagram-limits", &code);

    let td = |body: &str| format!("graph TD\n{body}");
    let mut ran = 0;
    let mut bad = Vec::new();
    for row in notations("diagram-support") {
        // 여러 칸에 나눠 적은 한 문장
        let row = match row.first().map(String::as_str) {
            Some(c) if c.starts_with("subgraph") => vec![format!("{c}\nX\nend")],
            Some("---") => vec!["---\ntitle: 제목\n---\ngraph TD\nA".to_owned()],
            Some("accDescr { … }") => vec!["accDescr {\n설명\n}".to_owned()],
            _ => row,
        };
        for c in row {
            let src = match &*c {
                _ if starts(&c, &["flowchart", "graph", "---"]) && c.contains('\n') => c.clone(),
                _ if starts(&c, &["flowchart", "graph", "---"]) => format!("{c}\nA --> B"),
                "줄바꿈 또는 ;" | ";" => td("A --> B; B --> C"),
                // 묶음 이름이 노드로 그려지지 않는지도 본다
                _ if c.contains("묶음") => {
                    let groups = "subgraph 묶음id [가]\nX\nend\nsubgraph 묶음1 [나]\nY\nend\nsubgraph 묶음2 [다]\nZ\nend\n";
                    assert!(!draw(&td(&format!("{groups}{c}"))).has(">묶음"), "{c:?}: 묶음 이름을 노드로 그림");
                    td(&format!("{groups}{c}"))
                }
                _ => td(&format!("{c}\nA --> B")),
            };
            bad.extend(check(&c, &Drawn(src, 0)));
            ran += 1;
        }
    }
    assert!(bad.is_empty(), "diagram-support: {bad:#?}");
    assert!(ran >= 30, "지원 문법 표에서 표기 {ran} 개만 읽음");

    let case = |c: &str| {
        ignored(c, "graph TD\n", "A --> B").unwrap_or_else(|| {
            let src = match c {
                _ if c.starts_with("direction") => format!("subgraph s\n{c}\nA\nend"),
                _ if c.starts_with("A:::") => format!("{c} --> B"),
                _ => format!("A --> B\n{c}"),
            };
            Drawn(td(&src), 1)
        })
    };
    table("diagram-ignored", case, &[]);

    let case = |c: &str| match c {
        "…" => Skip,
        "pie" | "mindmap" => Raw(c.to_owned()),
        _ if c.contains("Diagram") => Raw(c.to_owned()),
        _ if c.starts_with("subgraph") => Raw(td("subgraph a\nsubgraph b\nX\nend\nend")),
        "묶음id --> X" => Raw(td("subgraph 묶음id\nX\nend\n묶음id --> X")),
        // 접근성 값 — 그릴 노드를 두어 그 줄만 원문인지 본다
        _ if c.starts_with("acc") => Raw(td(&format!("{c}\nA"))),
        _ => Raw(td(c)),
    };
    #[rustfmt::skip]
    let must = [
        "%%{init: {", "%%{init: {}}%% A --> B", "accTitle: 앞 %%{", "A[글 %%{", "%% 메모 %%{", "%%",
        "A[#copy;]", "A[x#160;y]", "A[두  칸]", "accTitle: a&b",
        r##"A["style x:#35;"];"##, r##"A["classDef x:#35;"];"##, "A --> B; classDef c fill:#f00;",
        "accTitle:", "accDescr:", "accDescr { 설명 } 뒤",
    ];
    table("diagram-unsupported", case, &must);
    assert!(notations("diagram-unsupported").iter().flatten().any(|c| c == "%%"), "글 없는 주석이 표에 없음");
    example("diagram", &["<figcaption>구매 결재 흐름</figcaption>"]);
}

/// title 표기 표: 쓴 것 → 캡션.
#[test]
fn titles() {
    let mut rows = 0;
    for line in marked(&GUIDE, "diagram-title").lines().filter(|l| l.starts_with("| `title")) {
        let cells = cells(line);
        let head = backticked(cells[0]).join("\n").replace(r"\|", "|");
        let r = draw(&format!("---\n{head}\n---\ngraph TD\nA"));
        let want = format!("<figcaption>{}</figcaption>", cells[1].trim());
        assert!(r.warnings.is_empty() && r.has(&want), "{head:?}: {want} 가 아님 {:?}\n{}", r.warnings, r.html);
        rows += 1;
    }
    assert_eq!(rows, 7, "title 표의 줄");
}

/// 그림 자리 표(6장): 쓴 속성이 그대로 `data-diagram-*` 가 되고 쓰지 않은 것은 나오지 않는다. 셋 다 쓰면 ratio 를 버리고 경고한다.
#[test]
fn sizes() {
    let mut rows = 0;
    for line in marked(&GUIDE, "diagram-size").lines().filter(|l| l.starts_with("| ") && !l.starts_with("| 쓴 것")) {
        rows += 1;
        let attrs = backticked(cells(line)[0]).join(" ");
        let r = render(&format!("```mermaid {attrs}\nflowchart LR\n  A[시작] --> B[끝]\n```"));
        let value = |k: &str| attrs.split(' ').find_map(|w| w.strip_prefix(k)?.strip_prefix('='));
        let all = ["ratio", "width", "height"].iter().all(|k| value(k).is_some());
        assert!(r.has("<svg") && r.warnings.len() == usize::from(all), "{attrs:?}: {:?}", r.warnings);
        for k in ["ratio", "width", "height"] {
            match value(k) {
                Some(v) if !(all && k == "ratio") => {
                    assert!(r.has(&format!(" data-diagram-{k}=\"{v}\"")), "{attrs:?}\n{}", r.html)
                }
                _ => assert!(!r.has(&format!("data-diagram-{k}=")), "{attrs:?}: {k} 가 나옴\n{}", r.html),
            }
        }
    }
    assert_eq!(rows, 8, "그림 자리 표의 줄");
    example("diagram-size", &[r#" data-diagram-ratio="16:9" data-diagram-height="60%""#]);
}

/// 「2026-01-05(월) + 5d」 막대의 길이(일). 01-20 마일스톤을 두어 범위가 15일이고 양쪽 여백이 1/40 이라, 축 너비 620 이 15×1.05 일이다.
fn bar_days(src: &str) -> f64 {
    let d = gantt::render(src.as_bytes()).unwrap_or_else(|e| panic!("{e:?}\n{src}"));
    let bar = re(r#"<rect class="gt-bar" x="[\d.]+" y="[\d.]+" width="([\d.]+)""#);
    let width: f64 = bar.captures(&d.svg).expect("막대")[1].parse().unwrap();
    (width / 620.0 * 15.0 * 1.05).round()
}

/// 8장 간트.
#[test]
fn gantts() {
    let code = [
        ("작업 수", gantt::MAX_TASKS),
        ("구역 수", gantt::MAX_SECTIONS),
        ("날짜 범위(년)", gantt::MAX_YEARS as usize),
        ("눈금 수", gantt::MAX_TICKS),
    ];
    assert_limits(&GUIDE, "gantt-limits", &code);

    const HEAD: &str = "gantt\ndateFormat YYYY-MM-DD\n기준1 :a1, 2026-01-05, 3d\n기준2 :a2, 2026-01-05, 1d\n";
    const TASK: &str = "\n작업 :2026-01-01, 1d";
    let end = re(r"^(?:\d{4}-\d{2}-\d{2}|\d+(?:ms|[yMwdhms])|until a1)$");
    let case = |c: &str| {
        let src = match c {
            "gantt" => format!("gantt\ndateFormat YYYY-MM-DD{TASK}"),
            // 날짜 꼴마다 작업 날짜도 그 꼴로
            _ if c.starts_with("dateFormat") => {
                let date = match c.strip_prefix("dateFormat ").unwrap() {
                    "YYYY-MM-DD" => "2026-01-05",
                    "YYYY-MM-DD HH:mm" => "2026-01-05 09:30",
                    "YYYY/MM/DD" => "2026/01/05",
                    "YYYY.MM.DD" => "2026.01.05",
                    "YYYY-MM" => "2026-01",
                    "YYYY" => "2026",
                    _ => panic!("날짜 꼴 {c:?} 에 시험 날짜가 없음"),
                };
                format!("gantt\n{c}\n작업 :{date}, 1d")
            }
            _ if c.starts_with("준비 :a1") => format!("gantt\n먼저 :2026-01-01, 1d\n{c}\n나중 :after a1, 1d"),
            "done" | "active" | "crit" | "milestone" => format!("{HEAD}작업 :{c}, 2026-01-01, 1d"),
            "2026-01-05" | "after a1" | "after a1 a2" => format!("{HEAD}작업 :{c}, 2d"), // 시작 자리
            _ if end.is_match(c) => format!("{HEAD}작업 :2026-01-01, {c}"),              // 끝 자리
            _ if c.len() > 1 && c.starts_with('%') && !c.starts_with("%%") => {
                format!("gantt\naxisFormat {c}\n작업 :2026-01-01, 2d")
            }
            "accDescr { … }" => format!("{HEAD}accDescr {{\n설명\n}}{TASK}"),
            _ if c.starts_with("excludes ") => {
                // 제외일 수만큼 끝이 밀린다: 주말 → 01-10·11, 월·금 → 01-09(01-12 는 밀린 끝 뒤), 01-06·07
                let days = match c {
                    "excludes weekends" | "excludes 2026-01-06, 2026-01-07" => 7.0,
                    "excludes monday, friday" => 6.0,
                    _ => panic!("제외 {c:?} 에 기대 날수가 없음"),
                };
                let src = format!("gantt\ndateFormat YYYY-MM-DD\n{c}\n작업 :2026-01-05, 5d\n표 :milestone, 2026-01-20, 0d");
                assert_eq!(bar_days(&src), days, "{c}: 2026-01-05 + 5d 의 막대");
                assert!(draw(&src).has(r#"class="gt-excl""#), "{c}: 제외 띠가 없음");
                src
            }
            _ => format!("{HEAD}{c}{TASK}"),
        };
        Drawn(src, 0)
    };
    #[rustfmt::skip]
    let must = [
        "gantt", "title", "dateFormat YYYY-MM", "axisFormat", "%m월", "tickInterval", "section", "준비 :", "milestone", "after a1",
        "until a1", "excludes weekends", "excludes monday", "inclusiveEndDates", "accDescr {",
    ];
    table("gantt-support", case, &must);
    assert!(notations("gantt-support").iter().flatten().count() >= 40);

    let case = |c: &str| {
        ignored(c, "gantt", TASK).unwrap_or_else(|| {
            assert!(c == "topAxis" || starts(c, &["todayMarker", "weekday", "click"]), "표기 {c:?} 에 시험 사례가 없음");
            Drawn(format!("{HEAD}{c}{TASK}"), usize::from(c != "todayMarker off"))
        })
    };
    let must = ["todayMarker off", "todayMarker stroke", "topAxis", "weekday", "click", "%%{init", "config:"];
    table("gantt-ignored", case, &must);

    let case = |c: &str| {
        Raw(match c {
            // 같은 줄의 다른 표기(준비 :vert, …, accDescr {, 시각 꼴 dateFormat)가 본다
            "vert" | "%%" | "}" | "excludes 2026-01-06" => return Skip,
            // 설정 지시 경계 — 그 줄 뒤에 그릴 수 있는 작업을 둔다
            _ if c.contains("%%{") => format!("gantt\n{c}{TASK}"),
            // 블록 안의 글 없는 주석. 블록 밖 맨 %% 는 주석이라 그린다
            "accDescr {" => format!("gantt\naccDescr {{\n%%\n}}{TASK}"),
            "준비 #copy; :2026-01-01, 1d" | "두  칸 :2026-01-01, 1d" => format!("{HEAD}{c}"),
            _ if c.starts_with("준비 :vert") => format!("{HEAD}{c}"),
            "includes weekends"
            | "weekend friday"
            | "axisFormat %a"
            | "axisFormat %m#%d"
            | "axisFormat %m;%d"
            | "axisFormat %m#35;%d"
            | "tickInterval 1001day"
            | "accTitle: a&b"
            | "accTitle:"
            | "accDescr:"
            | "accDescr { 설명 } 뒤" => format!("{HEAD}{c}{TASK}"),
            _ if c.starts_with("dateFormat YYYY-MM-DD HH:mm") => {
                format!("gantt\n{c}\nexcludes 2026-01-06\n작업 :2026-01-05 09:00, 1d")
            }
            "excludes 공휴일" | "excludes ," => format!("gantt\n{c}\n작업 :2026-01-05, 5d"),
            "dateFormat YYYY-MM-DD" => format!("gantt\n{c}\n{c}\n작업 :2026-01-05, 1d"), // 같은 설정 줄이 둘
            "2026/01/01" | "2026-+1-01" | "after x9" => format!("{HEAD}작업 :{c}, 1d"),
            "until x9" | "1.5d" | "5124096h" => format!("{HEAD}작업 :2026-01-01, {c}"),
            "같은 id 두 번" => format!("{HEAD}다시 :a1, 2026-01-01, 1d"),
            "끝이 시작보다 앞" => format!("{HEAD}작업 :2026-01-10, 2026-01-01"),
            "준비 :5d" => format!("gantt\n{c}"),
            "날짜 범위 100년 초과" => "gantt\n먼저 :2026-01-01, 1d\n뒤 :2130-06-01, 1d".to_owned(),
            "상한 초과" => many("gantt\n", gantt::MAX_TASKS + 1, |_| "작업 :2026-01-01, 1d".to_owned()),
            "축 라벨이 겹침" => format!("gantt\naxisFormat {} %Y\n작업 :1900-01-01, 100y", "가".repeat(100)),
            "알 수 없는 문장" => format!("{HEAD}이것은 문장"),
            _ => panic!("표기 {c:?} 에 시험 사례가 없음"),
        })
    };
    #[rustfmt::skip]
    let must = [
        "준비 :vert", "includes", "weekend friday", "2026/01/01", "axisFormat %a", "after x9", "until x9", "같은 id 두 번", "1.5d", "준비 :5d",
        "날짜 범위", "상한 초과", "축 라벨이 겹침", "excludes 공휴일", "excludes ,", "dateFormat YYYY-MM-DD",
        "%%{init: {", "%%{init: {}}%% 작업", "accTitle: 앞 %%{", "작업 %%{", "%% 메모 %%{", "accDescr {",
        "준비 #copy;", "두  칸", "accTitle: a&b",
        "axisFormat %m#%d", "axisFormat %m;%d", "axisFormat %m#35;%d", "accTitle:", "accDescr:", "accDescr { 설명 } 뒤",
    ];
    table("gantt-unsupported", case, &must);
    example("gantt", &["<figcaption>신규 서비스 출시 일정</figcaption>"]);
}

/// 9장 타임라인.
#[test]
fn timelines() {
    let code = [
        ("시기 수", timeline::MAX_PERIODS),
        ("사건 합계", timeline::MAX_EVENTS),
        ("시기 하나의 사건 수", timeline::MAX_EVENTS_PER_PERIOD),
        ("구역 수", timeline::MAX_SECTIONS),
    ];
    assert_limits(&GUIDE, "timeline-limits", &code);

    const BODY: &str = "2026 : 사건";
    let case = |c: &str| {
        let src = match c {
            "timeline" | "timeline LR" => format!("{c}\n{BODY}"),
            "%% 메모" | "accTitle: 그림 이름" | "accDescr: 설명" => format!("timeline\n{c}\n{BODY}"),
            _ if starts(c, &["title", "section"]) => format!("timeline\n{c}\n{BODY}"),
            ": 사건" => format!("timeline\n{BODY}\n: 이어 쓰기"),
            "accDescr { … }" => format!("timeline\naccDescr {{\n설명\n}}\n{BODY}"),
            _ if c.contains("<br>") || c.contains('#') => format!("timeline\n2026 : {c}"), // 사건의 글
            _ => format!("timeline\n{BODY}\n{c}"),
        };
        Drawn(src, 0)
    };
    let must = ["timeline LR", "title", "section", "2026 :", ": 사건", "첫째 줄<br>", "단계 #35;1", "accDescr {"];
    table("timeline-support", case, &must);
    assert!(notations("timeline-support").iter().flatten().count() >= 10);

    let case = |c: &str| ignored(c, "timeline\n", BODY).unwrap_or_else(|| Drawn(format!("timeline\n{BODY}\n{c}"), 1));
    table("timeline-ignored", case, &["%%{init", "config:"]);

    let case = |c: &str| {
        Raw(match c {
            "%%" | "}" => return Skip, // 같은 줄의 accDescr { 가 본다
            _ if c.contains("%%{") => format!("timeline\n{c}\n2027 : 사건"),
            "accDescr {" => "timeline\naccDescr {\n%%\n}\n2027 : 사건".to_owned(),
            "timeline TD" | "timeline RL" => format!("{c}\n{BODY}"),
            "2026 :사건" | "2026 :  : 사건" | "2026 :" | ": 사건" | "2026 : #copy;" | "2026 : 두  칸" => {
                format!("timeline\n{c}")
            }
            "section"
            | "section a:b"
            | "title"
            | "accTitle:"
            | "accDescr:"
            | "# 메모"
            | "accTitle: a&b"
            | "accDescr { 설명 } 뒤" => {
                format!("timeline\n{c}\n{BODY}")
            }
            "2026 # 메모" => format!("timeline\n{c}\n2027 : 사건"),
            "ﬂ°" | "¶ß" => format!("timeline\n시기 {c} B : 사건"), // 원문에 이미 있는 내부 표식 문자
            "상한 초과" => many("timeline\n", timeline::MAX_PERIODS + 1, |i| format!("{} : 사건", 2000 + i)),
            _ => panic!("표기 {c:?} 에 시험 사례가 없음"),
        })
    };
    #[rustfmt::skip]
    let must = [
        "timeline TD", "timeline RL", "2026 :사건", "2026 :", ": 사건", "section a:b", "# 메모", "2026 # 메모", "ﬂ°", "¶ß", "상한 초과",
        "%%{init: {", "%%{init: {}}%% 2026", "accTitle: 앞 %%{", "2026 : 사건 %%{", "%% 메모 %%{", "accDescr {",
        "2026 : #copy;", "2026 : 두  칸", "accTitle: a&b", "accDescr:", "accDescr { 설명 } 뒤",
    ];
    table("timeline-unsupported", case, &must);
    example("timeline", &["<figcaption>회사 연혁</figcaption>"]);
}

/// 10장 순서도.
#[test]
fn sequences() {
    let code = [
        ("참여자 수", sequence::MAX_ACTORS),
        ("메시지·메모 합계", sequence::MAX_EVENTS),
        ("묶음 수", sequence::MAX_BLOCKS),
        ("묶음 깊이", sequence::MAX_DEPTH),
        ("box 수", sequence::MAX_BOXES),
        ("autonumber 수·번호 자릿수", sequence::MAX_NUM_DIGITS),
    ];
    assert_limits(&GUIDE, "sequence-limits", &code);

    const TOP: &str = "sequenceDiagram\n";
    const BODY: &str = "U->>S: 기준";
    const HEAD: &str = "sequenceDiagram\nU->>S: 기준\n";
    const IN: &str = "\nU->>S: 안\n";
    let case = |c: &str| {
        let src = match c {
            "sequenceDiagram" => format!("{c}\n{BODY}"),
            _ if starts(c, &["participant", "actor"]) => format!("{HEAD}{c}"),
            "B-->>-A: 글" => format!("{HEAD}A->>+B: 열기\n{c}"), // 보낸이 종료 — 먼저 활성을 연다
            "activate A" => format!("{HEAD}A->>A: 만들기\n{c}"),
            "deactivate A" => format!("{HEAD}A->>A: 만들기\nactivate A\n{c}"),
            _ if starts(c, &["loop ", "opt ", "break ", "alt ", "par ", "critical "]) => format!("{HEAD}{c}{IN}end"),
            "else 둘째" => format!("{HEAD}alt 첫째{IN}{c}\nend"),
            "and 또한" => format!("{HEAD}par 첫째{IN}{c}\nend"),
            "option 대안" => format!("{HEAD}critical 첫째{IN}{c}\nend"),
            _ if c.starts_with("rect") => return Drawn(format!("{HEAD}{c}{IN}end"), 1), // 색 값은 쓰지 않는다
            _ if c.starts_with("box") => format!("{TOP}{c}\nparticipant A\nend\n{BODY}"),
            "title 제목" | "title: 제목" | "%% 메모" | "accTitle: 그림 이름" | "accDescr: 설명" => {
                format!("{TOP}{c}\n{BODY}")
            }
            "accDescr { … }" => format!("{TOP}accDescr {{\n설명\n}}\n{BODY}"),
            _ if c.contains('#') || c.contains("<br>") => format!("{TOP}U->>S: {c}"), // 메시지의 글
            _ => format!("{HEAD}{c}"),
        };
        Drawn(src, 0)
    };
    #[rustfmt::skip]
    let must = [
        "sequenceDiagram", "participant A as", "actor B as", "A->>B: 글", "A-->>B: 글", "A->B: 글", "A-xB: 글", "A-)B: 글", "A<<->>B: 글",
        "A->>A: 글", "A->>+B: 글", "B-->>-A: 글", "Note over A,B: 글", "loop 매번", "else 둘째", "and 또한", "option 대안", "rect rgb",
        "autonumber 10 5", "box 이름", "title: 제목", "비율 #35;",
    ];
    table("sequence-support", case, &must);

    let case = |c: &str| {
        ignored(c, TOP, BODY).unwrap_or_else(|| {
            let src = match c {
                _ if c.starts_with("rect") => format!("{HEAD}{c}{IN}end"),
                _ if c.starts_with("box") => format!("{TOP}{c}\nparticipant A\nend\n{BODY}"),
                "nowrap:" | "wrap:" | ":wrap:" => format!("{TOP}U->>S: {c} 글"),
                _ if c.starts_with("participant") => format!("{TOP}{c}\n{BODY}"),
                _ if c.starts_with("loop") => format!("{TOP}{c}{IN}end"),
                _ if c.starts_with("else") => format!("{TOP}alt 갈림{IN}{c}\nend"),
                "links" | "properties" | "details" => format!("{HEAD}{c} A: {{\"k\": \"v\"}}"),
                _ => format!("{HEAD}{c}"),
            };
            Drawn(src, 1)
        })
    };
    table("sequence-ignored", case, &["%%{init", "config:", "rect rgb", "box grey", "link A"]);

    let case = |c: &str| {
        Raw(match c {
            "%%" | "}" => return Skip, // 같은 줄의 accDescr { 가 본다
            // else·and·option 은 자리 오류이고 나머지는 닫히지 않는다
            "else" | "alt" | "and" | "par" | "option" | "critical" => format!("{TOP}{c} 머리\nU->>S: x"),
            "end" => format!("{TOP}end 뒤에 글"),
            "box b" => format!("{TOP}box b\nU->>S: x\nend"),
            "ﬂ°" | "¶ß" => format!("{TOP}U->>S: x {c} y"),
            "상한 초과" => many(TOP, sequence::MAX_ACTORS + 1, |i| format!("P{i}->>P{i}: x")),
            "단계가 커서 번호가 7 자리가 되는 그림" => {
                format!("{TOP}autonumber 999999 999999\nA->>A: x\nA->>A: y")
            }
            "autonumber 10;" => format!("{TOP}autonumber 10; U->>S: x"),
            "wrap:" | "nowrap:" | ":wrap:" => format!("{TOP}U->>S: {c} 글"),
            "accDescr {" => format!("{TOP}accDescr {{\n%%\n}}\nU->>S: x"),
            "accTitle:" | "accDescr:" => format!("{TOP}{c}\nU->>S: x"),
            _ => format!("{TOP}{c}"),
        })
    };
    #[rustfmt::skip]
    let must = [
        r"A-\B", "A->>()B", "create", "par_over", "participant A@{", "participant A:B", "participant A,B", "A->>B", "Note above", "else",
        "deactivate", "box b", "box rgb(bad)", "#", "title", "autonumber 10x", "autonumber 9999999", "단계가 커서", "ﬂ°", "상한 초과",
        "participant API Server", "A->>B: 첫째;", "participant end", "end가", "accDescr { 설명 }", "5->>B", "A%%->>B", "A->>-xB",
        "rect 무지개", "link A {", "%%{init: {", "autonumber 1.5", "title:제목", "%%{init: {}}%% A->>B", "accTitle: 앞 %%{",
        "A->>B: 글 %%{", "%% 메모 %%{", "accDescr {", "A->>B: #copy;", "A->>B: 두  칸", "accTitle: a&b", "accTitle:", "accDescr:",
    ];
    table("sequence-unsupported", case, &must);
    example("sequence", &["<figcaption>주문 결제 흐름</figcaption>"]);
}

/// 11장 ER 다이어그램.
#[test]
fn ers() {
    let code = [
        ("엔티티 수", er::MAX_ENTITIES),
        ("관계 수", er::MAX_RELATIONS),
        ("엔티티 하나의 속성", er::MAX_ATTRS_PER_ENTITY),
        ("속성 합계", er::MAX_ATTRS),
    ];
    assert_limits(&GUIDE, "er-limits", &code);

    let attr = |c: &str| starts(c, &["string", "int", "decimal", "list~", "*int"]); // 블록 안의 속성 줄
    let case = |c: &str| {
        let src = match c {
            "erDiagram" => format!("{c}\nA"),
            "고객 {" => format!("erDiagram\n{c}\nstring 이름\n}}"),
            "}" => format!("erDiagram\nA {{\n{c}"),
            _ if attr(c) => format!("erDiagram\nA {{\n{c}\n}}"),
            "accDescr { … }" => "erDiagram\naccDescr {\n설명\n}\nA".to_owned(),
            _ if starts(c, &["%%", "acc", "direction"]) => format!("erDiagram\n{c}\nA"),
            _ => format!("erDiagram\n{c}"),
        };
        Drawn(src, 0)
    };
    #[rustfmt::skip]
    let must = [
        "erDiagram", "고객[손님]", r#"고객["보이는 이름"]"#, "고객 {}", "고객 {", "}", "int 번호 PK, FK", r#"string 메일 UK ""#, "int? 나이",
        "A ||--o{ B", "A |o--o| B", "A }|--|{ B", "A }o..o{ B", r#"A ||--o{ B : """#, "A ||--o{ A", "direction LR", r##"A["비율 #35;"]"##,
        "%% 메모", "accTitle:", "accDescr:", "accDescr {",
    ];
    table("er-support", case, &must);

    let case = |c: &str| ignored(c, "erDiagram\n", "A").unwrap_or_else(|| Drawn(format!("erDiagram\nA\n{c}"), 1));
    table("er-ignored", case, &["%%{init", "config:", "style A", "classDef", "class A", "A:::"]);

    let case = |c: &str| {
        Raw(match c {
            _ if attr(c) => format!("erDiagram\nA {{\n{c}\n}}"),
            "accTitle:" | "accDescr:" | "accDescr { 설명 } 뒤" | "%%" => format!("erDiagram\n{c}\nA"),
            "ERDIAGRAM" => format!("{c}\nA"),
            _ if c.starts_with("%%{") => format!("{c}\nerDiagram\nA"),
            "ﬂ°" | "¶ß" => format!("erDiagram\nA[\"x {c} y\"]"),
            _ if c.starts_with("ASCII 밖") => "erDiagram\nA\u{a0}||--o{ B : x".to_owned(),
            "상한 초과" => many("erDiagram\n", er::MAX_ENTITIES + 1, |i| format!("E{i}")),
            _ => format!("erDiagram\n{c}"),
        })
    };
    #[rustfmt::skip]
    let must = [
        "A one or more B", "A 1+ to many B", r#""고객 정보" ||--o{"#, "A { string a }", "A ||.-o{ B", "A ||-.o{ B", "A |O--o{ B", "A u--o{ B",
        "Token", "endpoint", "Classroom", "u-x", "A-", "A--B", "_a", "title", "PK", "A1 ||--o{ B : x;", "A ||--o{ B", "A ||--o{ B : x %%",
        r#"A["a*b"]"#, r#"A["_기울임_"]"#, r#"A["- 목록"]"#, r#"A["1. 첫째"]"#, r#"A["a<b"]"#, r#"A[""]"#, "string a pk", "string pk", "list~int~",
        "*int", r#"int 번호 PK "설명"#, "A ||--o{ B : direction", "title 주문", "subgraph", "ERDIAGRAM", "A {", "}", "%%", "%%{init: {", "ﬂ°", "¶ß",
        "ASCII 밖", "𝔸", "상한 초과", "%%{init: {}}%% A %%{", "accTitle: 앞 %%{", "A %%{", "%% 메모 %%{",
        r##"A["#copy;"]"##, r#"A["두  칸"]"#, "accTitle: a&b", "accTitle:", "accDescr:", "accDescr { 설명 } 뒤",
    ];
    table("er-unsupported", case, &must);
    example("er", &["<figcaption>주문 모델</figcaption>", ">주문 항목<", ">PK,FK<"]);
}

/// 12장 상태도.
#[test]
fn states() {
    let code = [
        ("상태 수(시작·끝 원 포함)", state::MAX_STATES),
        ("전이 수", state::MAX_TRANSITIONS),
        ("복합 상태 수", state::MAX_COMPOSITES),
        ("상태 하나의 설명", state::MAX_DESCRS),
        ("이름 하나의 글자 수(상태·복합 상태)", diagram::MAX_LABEL),
    ];
    assert_limits(&GUIDE, "state-limits", &code);

    const TOP: &str = "stateDiagram-v2\n";
    let case = |c: &str| {
        let src = match c {
            _ if c.starts_with("stateDiagram") => format!("{c}\nA"),
            _ if c.ends_with('{') => format!("{TOP}{c}\n출고\n}}"),
            "}" => format!("{TOP}state 묶음 {{\nA\n{c}"),
            "accDescr { … }" => format!("{TOP}accDescr {{\n설명\n}}\nA"),
            _ if starts(c, &["%%", "acc", "direction"]) => format!("{TOP}{c}\nA"),
            _ => format!("{TOP}{c}"),
        };
        Drawn(src, 0)
    };
    #[rustfmt::skip]
    let must = [
        "stateDiagram", "stateDiagram-v2", "접수", "접수 : 주문을 받음", r#"state "결제 확인" as 결제"#, "접수 --> 결제", "접수 --> 결제 : 확인",
        "[*] --> 접수", "완료 --> [*]", "접수 --> 접수", "state 갈림 <<choice>>", "state 갈래 <<fork>>", "state 합류 <<join>>", "state 배송 {",
        r#"state "배송 중" as 배송 {"#, "}", "direction LR", "direction BT", "접수 : 비율 #35;", "accTitle: 번호 #35;1 #+65;", "%% 메모", "%%",
        "accTitle:", "accDescr:", "accDescr {",
    ];
    table("state-support", case, &must);

    let case = |c: &str| ignored(c, TOP, "A").unwrap_or_else(|| Drawn(format!("{TOP}A\n{c}"), 1));
    #[rustfmt::skip]
    let must = [
        "%%{init", "config:", "style A", "classDef", "class A", "A:::", "A --> B:::", "click A href", r#"click A ""#, "hide empty description",
    ];
    table("state-ignored", case, &must);

    let case = |c: &str| {
        Raw(match c {
            "accTitle:" | "accDescr:" | "accDescr { 설명 } 뒤" => format!("{TOP}{c}\nA"),
            "A --> 배송" => format!("{TOP}state 배송 {{\n출고\n}}\n{c}"),
            "state 안 {" => format!("{TOP}state 바깥 {{\n{c}\nA\n}}\n}}"),
            "--" => format!("{TOP}state 묶음 {{\nA\n--\nB\n}}"),
            "direction LR" => format!("{TOP}state 묶음 {{\n{c}\nA\n}}"),
            "state 갈림 <<choice>>" => format!("{TOP}갈림 --> A\n{c}"),
            "갈림 : 설명" => format!("{TOP}state 갈림 <<choice>>\n{c}"),
            "출고" => format!("{TOP}state 가 {{\n출고\n}}\nstate 나 {{\n출고\n}}"),
            // 상태가 있어야 「그릴 상태가 없음」과 갈린다
            _ if starts(c, &["classDef", "style"]) => format!("{TOP}A\n{c}"),
            _ if starts(c, &["stateDiagram", "STATEDIAGRAM"]) => format!("{c}\nA"),
            _ if c.starts_with("%%{") => format!("{c}\n{TOP}A"),
            "ﬂ°" | "¶ß" => format!("{TOP}A : x {c} y"),
            _ if c.starts_with("ASCII 밖") => format!("{TOP}A\u{a0}--> B"),
            _ if c.starts_with("SVG 가 담지 못하는") => format!("{TOP}A : x\u{fffe}y"),
            _ if c.starts_with(r#"title: ""#) => format!("---\n{c}\n---\n{TOP}A"),
            "상한 초과" => many(TOP, state::MAX_STATES + 1, |i| format!("S{i}")),
            _ => format!("{TOP}{c}"),
        })
    };
    #[rustfmt::skip]
    let must = [
        "note right of A", r#"note ""#, "A --> 배송", "state 안 {", "--", "state 갈래 [[fork]]", "state 갈림 [[choice]]", "direction LR", "scale",
        "state 갈림 <<choice>>", "갈림 : 설명", "출고", "state A", r#""결제 확인" --> A"#, "A --> B --> C", "A --> B; B --> C", "A; B", "A -> B",
        "A --- B", "[*]", "[*] : 설명", "Clicked", "stateful", "Classroom", "Note2", "Hideout", "Default1", "_a", "a_", "as", "root", "x_start",
        "a_end", "1a", "a-b", "A : *강조*", "A : _기울임_", "A : - 목록", "A : 1. 첫째", "A : a<b", "A : [x]", "A : 값 # 메모", "A : 둘::셋", "A : 끝:",
        "A :", "A --> B :", "A --> B : 방향 direction", "classDef 강조", "style 가", "A : #copy;", "A --> B : #euro;", "A : #hellip;", "A : #AMP;",
        "A : #x41;", "A : #12345678;", "A : #1114111;", "A : #nbsp;", "A : x#160;#160;y", "A --> B : x#8195;y", "A : #32;", "A : #8203;",
        "A : 두  칸", "A --> B : 앞  뒤", "accTitle: a<b", "accDescr: 갑 & 을", "classDef default", "classDef DEFAULT", "stateDiagram-V2",
        "STATEDIAGRAM", "state 빈 {", "}", "%%{init: {", "A --> B %% 메모", "%%{init: {}}%% A", "accTitle: 앞 %%{", "ﬂ°", "¶ß", "ASCII 밖",
        "SVG 가 담지 못하는", r#"title: "x\uFFFEy""#, "상한 초과", r#"title: "두  칸""#, r#"title: "x\ty""#, "accTitle:", "accDescr:",
        "accDescr { 설명 } 뒤",
    ];
    table("state-unsupported", case, &must);
    assert_eq!(check("빈 복합 상태", &Raw(format!("{TOP}state 묶음 {{\n}}"))), None);
    example("state", &["<figcaption>주문 처리 상태</figcaption>", ">배송 중<", ">상자에 담기<", r#"class="st-choice""#]);
}

/// 13장 클래스도.
#[test]
fn classes() {
    let code = [
        ("클래스 수", classdiag::MAX_CLASSES),
        ("관계 수", classdiag::MAX_RELATIONS),
        ("클래스 하나의 멤버", classdiag::MAX_MEMBERS),
        ("이름·멤버·라벨 하나의 글자 수", diagram::MAX_LABEL),
        ("양끝 수량 글 하나의 글자 수", classdiag::MAX_CARD),
    ];
    assert_limits(&GUIDE, "class-limits", &code);

    const TOP: &str = "classDiagram\n";
    let case = |c: &str| {
        let src = match c {
            _ if c.starts_with("classDiagram") => format!("{c}\nclass A"),
            "}" => format!("{TOP}class A {{\n+x\n{c}"),
            _ if c.ends_with('{') => format!("{TOP}{c}\n+x\n}}"),
            _ if starts(c, &["+", "-", "#", "~"]) || c == "<<interface>>" => format!("{TOP}class A {{\n{c}\n}}"), // 몸 안의 한 줄
            _ if c.starts_with("<<") => format!("{TOP}class 결제수단\n{c}"),
            "accDescr { … }" => format!("{TOP}accDescr {{\n설명\n}}\nclass A"),
            _ if starts(c, &["%%", "acc", "direction"]) => format!("{TOP}{c}\nclass A"),
            _ => format!("{TOP}{c}"),
        };
        Drawn(src, 0)
    };
    #[rustfmt::skip]
    let must = [
        "classDiagram", "classDiagram-v2", "class 주문", "class 주문 {", "}", "class 주문 {}", "class 주문 { +번호 int }", "주문 : +번호 int",
        "+번호 int", "+합계() decimal", "+새주문()$", "+그리기()*", "#내부값", "~찾기", "class 결제수단 <<interface>>", "<<interface>> 결제수단",
        "<<interface>>", "동물 <|-- 개", "주문 *-- 항목", "주문 o-- 상품", "고객 --> 주문", "가 -- 나", "주문 ..> 결제", "카드 ..|> 결제", "가 .. 나",
        "가 <--> 나", "고객 --> 주문 : 주문한다", r#"고객 "1" --> "*" 주문"#, r#"주문 "1" o-- "0..*" 상품 : 담는다"#, "노드 --> 노드", "direction LR",
        "direction BT", "가 --> 나 : 비율 #35;", "주문 : +번호 #35;1", "accTitle: 번호 #35;1 #+65;", "%% 메모", "%%", "accTitle:", "accDescr:",
        "accDescr {", "class 목록~T~", "class 사전~K, V~ {", "목록~T~ <|-- 배열", "목록 : +항목 List~T~", "+찾기(키 List~K~) Map~K, V~",
        "+행렬 Array~Array~int~~",
    ];
    table("class-support", case, &must);

    let case = |c: &str| ignored(c, TOP, "class A").unwrap_or_else(|| Drawn(format!("{TOP}class 주문\nclass 고객\n{c}"), 1));
    #[rustfmt::skip]
    let must = [
        "%%{init", "config:", "classDef hot", "classDef a,b", "style Order", r#"cssClass "주문,고객""#, "class 주문:::hot", "click 주문 href",
        "click 주문 call", "link 주문", "callback 주문",
    ];
    table("class-ignored", case, &must);

    let case = |c: &str| {
        Raw(match c {
            _ if c.starts_with("namespace") => format!("{TOP}{c}\nclass A\n}}"),
            "}" => format!("{TOP}class A\n{c}"),
            // 클래스가 있어야 「그릴 클래스가 없음」과 갈린다
            _ if starts(c, &["classDef", "style"]) => format!("{TOP}class 주문\n{c}"),
            _ if starts(c, &["CLASSDIAGRAM", "classDiagram"]) => format!("{c}\nclass A"),
            _ if c.starts_with("%%{") => format!("{c}\n{TOP}class A"),
            _ if c.starts_with("accTitle") => format!("{TOP}{c}\nclass A"),
            "ﬂ°" | "¶ß" => format!("{TOP}가 --> 나 : x {c} y"),
            _ if c.starts_with("ASCII 밖") => format!("{TOP}가\u{a0}--> 나"),
            _ if c.starts_with("SVG 가 담지 못하는") => format!("{TOP}가 --> 나 : x\u{fffe}y"),
            _ if c.starts_with(r#"title: ""#) => format!("---\n{c}\n---\n{TOP}class A"),
            "상한 초과" => many(TOP, classdiag::MAX_CLASSES + 1, |i| format!("class C{i}")),
            _ => format!("{TOP}{c}"),
        })
    };
    #[rustfmt::skip]
    let must = [
        "namespace", r#"note ""#, "note for", "class 목록~~", "class 목록~ T~", "class 목록~T-1~", "class 목록~List~int~~", "class 목록~T~B",
        "class 목록~link~", "class 목록~note, T~", "주문 : +쌍 a~T~ b~U~", "주문 : +표 Map~K, V, W~", "주문 : +값 x~T~y", "주문 : +값 a ~T~",
        "주문 : ~T~ x", r#"click 목록~T~ href "주소""#, "style 목록~T~ fill", r#"class 주문[""#, "class `", "가 ()--", "가 --()", "class 주문:::hot {",
        "class 결제수단 <<interface>> {", "주문 : +합계() : decimal", "주문 : +합계()decimal", "주문 : +새주문()$ 주문", "<<interface>> 결제수단",
        r#"가 "1" --> 가"#, r#"가 --> "2" 가"#, "가 -- > 나", "가 <| -- 나", "가 --oB", "가 -> 나", "가 --- 나", "가 --> 나 --> 다", "class 가 나", "가",
        "Class 가", "Direction LR", "CLASSDIAGRAM", "classDiagram-V2", "class note", "class o", "class 주문class", "class 가o", "class accTitle1",
        "class _a", "class a_", "class a-b", "class 가.나", "class 𝔸", "주문 : +a<b", "주문 : +목록[]", "주문 : +값 *강조*", "주문 : 1. 첫째",
        "주문 : =값", "주문 : _비밀", "주문 : +a:b", "주문 : +a  b", "가 --> 나 : 앞  뒤", "가 --> 나 : *강조*", "가 --> 나 : - 목록", "가 --> 나 : a<b",
        "가 --> 나 : 둘::셋", "가 --> 나 :", r#"가 "none" --> 나"#, "가 --> 나 : #copy;", "주문 : +x#nbsp;y", "가 --> 나; 나 --> 다", "가 --> 나 %% 메모",
        "가 --> 나 : 방향 direction", "classDef 강조", "style 주문 fill", "style Order stroke-width", r#"link 주문 """#, r#"callback 주문 """#,
        r#"click 주문 href """#, r#"cssClass "" hot"#, r#"가 "" --> 나"#, r#"link 주문 "주소" """#, r#"callback 주문 "f" """#,
        r#"click 주문 href "주소" """#, r#"click 주문 call f() """#, "class 빈 {", "}", "%%{init: {", "ﬂ°", "¶ß", "ASCII 밖", "SVG 가 담지 못하는",
        r#"title: "두  칸""#, "accTitle: a<b", "상한 초과",
    ];
    table("class-unsupported", case, &must);
    let want = ["<figcaption>주문 클래스 모델</figcaption>", ">+합계() : decimal<", ">«interface»<", ">주문한다<"];
    example("class", &want);
}

/// 13장의 멤버 표 — 입력을 클래스 몸 안의 한 줄로 그린다. 「같다」 면 원본 표시 글(괄호 설명을 뗀 것)이 그대로 나온다.
#[test]
fn class_members() {
    let mut n = 0;
    for line in marked(&GUIDE, "class-members").lines().filter(|l| l.starts_with("| `")) {
        n += 1;
        let cells = cells(line);
        let input = backticked(cells[0])[0];
        let src = format!("classDiagram\nclass A {{\n{input}\n}}");
        match cells[2].trim() {
            "원문" => assert_eq!(check(input, &Raw(src)), None),
            "같다" => {
                let r = draw(&src);
                let shown = backticked(cells[1])[0].replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                let ok = r.warnings.is_empty() && r.has(&format!(">{shown}<"));
                assert!(ok, "{input:?}: 표시 글 {shown:?} 가 그대로 나오지 않음 {:?}\n{}", r.warnings, r.html);
                for (mark, class) in [("(밑줄)", "cls-static"), ("(기울임)", "cls-abstract")] {
                    assert_eq!(cells[1].contains(mark), r.has(class), "{input:?}: {mark} 와 {class}");
                }
            }
            verdict => panic!("{input:?}: 「이 판」 칸 {verdict:?} 는 같다·원문 가운데 하나"),
        }
    }
    assert!(n >= 10, "멤버 표의 줄 {n} 개");
}
