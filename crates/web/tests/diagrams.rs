//! 그림 SVG 의 클래스와 `web/*.css` 의 짝(Go 판 `diagram/*/…_test.go` 의 TestClassCollisions 여섯).

use std::collections::BTreeSet;

use diagram::{Diagram, Error, classdiag, er, flowchart, gantt, sequence, state, timeline};
use testkit::{re, repo};

/// SVG 에 쓴 클래스. 여러 종류가 함께 쓰는 `diagram-svg` 는 뺀다.
fn classes(render: fn(&[u8]) -> Result<Diagram, Error>, src: &str) -> BTreeSet<String> {
    let d = render(src.as_bytes()).unwrap_or_else(|e| panic!("{e:?}\n{src}"));
    let attr = re(r#"class="([^"]*)""#);
    let words = attr.captures_iter(&d.svg).flat_map(|m| m.get(1).unwrap().as_str().split_ascii_whitespace());
    let out: BTreeSet<_> = words.filter(|w| *w != "diagram-svg").map(str::to_owned).collect();
    assert!(!out.is_empty(), "클래스가 없음\n{}", d.svg);
    out
}

/// `web/*.css` 의 줄 — (파일:줄, 글).
fn css_lines() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for f in std::fs::read_dir(repo("web")).unwrap() {
        let path = f.unwrap().path();
        if path.extension().is_none_or(|e| e != "css") {
            continue;
        }
        let name = path.file_name().unwrap().to_str().unwrap();
        let css = std::fs::read_to_string(&path).unwrap();
        out.extend(css.lines().enumerate().map(|(i, l)| (format!("{name}:{}", i + 1), l.to_owned())));
    }
    assert!(out.iter().any(|(at, _)| at.starts_with("base.css:")), "web/*.css 를 못 찾음");
    out
}

/// 모든 클래스에 그 종류의 접두사가 있고, CSS 의 그 접두사 선택자는 `.diagram-svg` 안에만 있다.
/// CSS 에 나온 그 접두사의 클래스를 돌려준다.
fn scoped(prefix: &str, used: &BTreeSet<String>) -> BTreeSet<String> {
    let bad: Vec<_> = used.iter().filter(|w| !w.starts_with(prefix)).collect();
    assert!(bad.is_empty(), "{prefix} 접두사가 없음: {bad:?}");
    let sel = re(&format!(r"\.({prefix}[a-z-]+)"));
    let mut styled = BTreeSet::new();
    for (at, line) in css_lines() {
        for m in sel.captures_iter(&line) {
            assert!(line.contains(".diagram-svg"), "{at} — .{prefix} 선택자가 .diagram-svg 문맥 밖");
            styled.insert(m[1].to_owned());
        }
    }
    styled
}

/// 묶음(`<g>`)의 클래스 말고는 모두 CSS 규칙이 있다 — 색은 테마 토큰에서 온다.
fn all_styled(prefix: &str, used: &BTreeSet<String>, groups: &[&str]) {
    let styled = scoped(prefix, used);
    let bare = |w: &&String| !styled.contains(*w) && !groups.iter().any(|g| w.strip_prefix(prefix) == Some(g));
    let missing: Vec<_> = used.iter().filter(bare).collect();
    assert!(missing.is_empty(), "CSS 규칙이 없음: {missing:?}");
}

/// 견본 그림에 이 클래스들이 모두 나온다.
fn drawn(prefix: &str, used: &BTreeSet<String>, want: &str) {
    let missing: Vec<_> = want.split(' ').filter(|w| !used.contains(&format!("{prefix}{w}"))).collect();
    assert!(missing.is_empty(), "견본 그림에 없음: {missing:?}");
}

#[test]
fn state_classes() {
    let src = "stateDiagram-v2\naccDescr: 설명\nstate F <<fork>>\nstate J <<join>>\nstate C <<choice>>\n[*] --> A\nA : 머리\nA : 아래\n\
               A --> F : r\nF --> J\nJ --> C\nC --> [*]\nstate 묶음 {\n[*] --> B\n}\nB --> B : 자기";
    let used = classes(state::render, src);
    all_styled("st-", &used, &["cls", "trs", "heads", "lbls", "nodes"]);
    drawn("st-", &used, "cl cl-h cl-t tr head lbg lbl node div name desc start end end-in choice bar");
}

#[test]
fn class_classes() {
    let src = "classDiagram\naccDescr: 설명\nclass A {\n<<interface>>\n+x$\n+f()*\n}\nA <|-- B : 라벨\nA \"1\" *-- \"*\" C\nA o.. D\n\
               A ..> E\nB -- B";
    let used = classes(classdiag::render, src);
    all_styled("cls-", &used, &["rels", "ends", "lbls", "cards", "nodes"]);
    drawn("cls-", &used, "rel dot ext comp agg dep lbg lbl card box div ann name mem static abstract");
}

#[test]
fn er_classes() {
    let src = "erDiagram\naccDescr: 설명\nA[\"에이\"] {\n string id PK \"번호\"\n int b\n int c\n}\nA ||--o{ B : r\nA |o..|{ C : \"\"\n\
               B }|--|| B : 자기";
    all_styled("er-", &classes(er::render, src), &["rels", "marks", "roles", "ents"]);
}

#[test]
fn sequence_classes() {
    let src = "sequenceDiagram\nactor A\nbox 무리\nparticipant B\nend\nautonumber\nA->>+B: x\nalt 매번\nNote over A,B: 메모\n\
               B-->>-A: y\nelse 가끔\nend";
    scoped("sq-", &classes(sequence::render, src));
}

#[test]
fn timeline_classes() {
    let src = "timeline\ntitle 제목\nsection 구역\n2016 : 설립 : 이전\n2018 : 투자\n2020 : 매출";
    scoped("tl-", &classes(timeline::render, src));
}

#[test]
fn gantt_classes() {
    let src = "gantt\ndateFormat YYYY-MM-DD\ntitle 제목\nsection 구역\na :done, 2026-01-05, 4d\nb :active, 2026-01-12, 5d\n\
               c :crit, 2026-01-19, 1w\nd :milestone, 2026-01-26, 0d";
    scoped("gt-", &classes(gantt::render, src));
}

/// 흐름도의 클래스에는 접두사가 없다 — 공유 화면의 선택자와 겹치지 않는다.
#[test]
fn flowchart_classes() {
    let src = "flowchart LR\n  A[시작] --> B{갈림}\n  B -->|예| C((고리))\n  B -->|아니오| A\n  subgraph S[묶음]\n    C\n  end";
    let used = classes(flowchart::render, src);
    let sel = re(r"\.([\w-]+)");
    for (at, line) in css_lines().iter().filter(|(at, _)| at.starts_with("share.css:")) {
        for m in sel.captures_iter(line) {
            assert!(!used.contains(&m[1]), "흐름도 클래스 .{} 가 {at} 의 선택자와 겹침: {}", &m[1], line.trim());
        }
    }
}
