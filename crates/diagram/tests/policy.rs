//! 엔티티·공백 정책과 접근성 값의 시험 — Go 판 `diagram/policytest` 와 종류마다의 `policy_test.go`(state 는 `judge_test.go`)를 옮긴 것.
//! 기대는 손으로 적은 표이고, 결과는 마지막 SVG 를 XML 로 읽어 본다.

mod common;

use common::{Render, Svg, draws, wrapped};
use diagram::{classdiag, er, flowchart, gantt, sequence, state, timeline};
use regex::Regex;

/// 모든 문맥에서 기대가 같은 엔티티 조각(없음 = 그 줄에서 받지 않는다).
const ENTITIES: &[(&str, Option<&str>)] = &[
    ("#35;", Some("#")),
    ("#59;", Some(";")),
    ("#quot;", Some("\"")),
    ("#amp;", Some("&")),
    ("#lt;", Some("<")),
    ("#gt;", Some(">")),
    ("#apos;", Some("'")),
    ("#num;", Some("#")),
    ("#semi;", Some(";")),
    ("#lt;br#gt;", Some("<br>")),
    ("#169;", Some("©")),
    ("#8364;", Some("€")),
    ("#0000065;", Some("A")),
    // 받지 않는 이름·대소문자 변형·8자리
    ("#copy;", None),
    ("#euro;", None),
    ("#hellip;", None),
    ("#zzz;", None),
    ("#nbsp;", None),
    ("#AMP;", None),
    ("#Quot;", None),
    ("#LT;", None),
    ("#x41;", None),
    ("#00000065;", None),
    // 공백·제어·서식
    ("#160;", None),
    ("#160;#160;", None),
    ("#8195;", None),
    ("#32;", None),
    ("#0032;", None),
    ("#9;", None),
    ("#10;", None),
    ("#8203;", None),
    ("#65279;", None),
    // 숫자 경계
    ("#31;", None),
    ("#33;", Some("!")),
    ("#126;", Some("~")),
    ("#127;", None),
    ("#133;", None),
    ("#159;", None),
    ("#161;", Some("¡")),
    ("#55295;", Some("\u{D7FF}")),
    ("#55296;", None),
    ("#57343;", None),
    ("#57344;", Some("\u{E000}")),
    ("#1114109;", Some("\u{10FFFD}")),
    ("#1114110;", None),
    ("#1114111;", None),
    ("#1114112;", None),
    ("#64975;", Some("\u{FDCF}")),
    ("#64976;", None),
    ("#65007;", None),
    ("#65008;", Some("\u{FDF0}")),
    ("#65533;", Some("\u{FFFD}")),
    ("#65534;", None),
    ("#65535;", None),
    ("#65536;", Some("\u{10000}")),
    ("#131069;", Some("\u{1FFFD}")),
    ("#131070;", None),
    // 서식·공백 구간의 양끝과 이웃
    ("#172;", Some("\u{AC}")),
    ("#173;", None),
    ("#174;", Some("\u{AE}")),
    ("#1535;", Some("\u{5FF}")),
    ("#1536;", None),
    ("#1541;", None),
    ("#1542;", Some("\u{606}")),
    ("#5759;", Some("\u{167F}")),
    ("#5760;", None),
    ("#5761;", Some("\u{1681}")),
    ("#6157;", Some("\u{180D}")),
    ("#6158;", None),
    ("#6159;", Some("\u{180F}")),
    ("#8191;", Some("\u{1FFF}")),
    ("#8192;", None),
    ("#8202;", None),
    ("#8207;", None),
    ("#8208;", Some("\u{2010}")),
    ("#8231;", Some("\u{2027}")),
    ("#8232;", None),
    ("#8239;", None),
    ("#8240;", Some("\u{2030}")),
    ("#8286;", Some("\u{205E}")),
    ("#8287;", None),
    ("#8292;", None),
    ("#8293;", Some("\u{2065}")),
    ("#8294;", None),
    ("#8303;", None),
    ("#8304;", Some("\u{2070}")),
    ("#12287;", Some("\u{2FFF}")),
    ("#12288;", None),
    ("#12289;", Some("\u{3001}")),
    ("#65278;", Some("\u{FEFE}")),
    ("#65280;", Some("\u{FF00}")),
    ("#65528;", Some("\u{FFF8}")),
    ("#65529;", None),
    ("#65531;", None),
    ("#65532;", Some("\u{FFFC}")),
    ("#69820;", Some("\u{110BC}")),
    ("#69821;", None),
    ("#69822;", Some("\u{110BE}")),
    ("#917504;", Some("\u{E0000}")),
    ("#917505;", None),
    ("#917535;", Some("\u{E001F}")),
    ("#917536;", None),
    ("#917631;", None),
    ("#917632;", Some("\u{E0080}")),
];

/// 값 하나를 넣을 문맥. 원문의 `§` 자리에 값이 들어간다.
#[derive(Clone, Copy)]
struct Ctx {
    src: &'static str,
    /// 값을 받지 않는 줄.
    line: usize,
    /// `accDescr { … }` 블록이면 값이 놓인 줄 — 줄마다의 공백 검사는 여기서 걸린다.
    odd_line: usize,
    /// 받은 값이 보이는 꼴(`§` 자리).
    show: &'static str,
}

const fn ctx(src: &'static str, line: usize) -> Ctx {
    Ctx { src, line, odd_line: 0, show: "§" }
}

const fn block(src: &'static str, line: usize, odd_line: usize) -> Ctx {
    Ctx { src, line, odd_line, show: "§" }
}

/// 라벨 문맥의 갈래 — 원문 조각 표가 다르다.
#[derive(Clone, Copy, PartialEq)]
enum Br {
    /// `<br>` 은 줄바꿈.
    Line,
    /// `<br>` 은 빈칸 하나.
    Space,
    /// 맨 `<` 를 받지 않는다.
    No,
}

/// 라벨 문맥 하나의 원문 조각 기대.
#[derive(Clone, Copy)]
struct Label {
    ctx: Ctx,
    br: Br,
    /// 맨 `#`(엔티티가 아닌 것)를 글자로 읽는지.
    hash: bool,
    /// 맨 `;` 를 글자로 읽는지(`#35;35;`).
    semi: bool,
    /// 맨 `&`.
    amp: bool,
    /// 글자·숫자가 아닌 글자(U+FFFD·U+FDD0·C1).
    any: bool,
}

const fn label(ctx: Ctx, br: Br) -> Label {
    Label { ctx, br, hash: true, semi: true, amp: true, any: true }
}

/// 원본이 라벨을 마크다운·HTML 로 그리는 종류(ER·상태도·클래스도) — 맨 기호를 받지 않는다.
const fn strict(ctx: Ctx) -> Label {
    Label { ctx, br: Br::No, hash: false, semi: false, amp: false, any: true }
}

/// 클래스도의 멤버 — 글자·숫자와 정한 기호만 받는다.
const fn member(ctx: Ctx) -> Label {
    Label { any: false, ..strict(ctx) }
}

struct Kind {
    name: &'static str,
    render: Render,
    /// 캡션 시험에 쓰는 가장 짧은 그림.
    body: &'static str,
    labels: &'static [Label],
    accs: [Ctx; 3],
    /// 특수 공백을 라벨 밖에 둔 줄.
    odd: &'static [Ctx],
    /// 줄이 바뀌는 문맥과, 적어도 둘로 나뉘어야 하는 값의 수.
    wraps: &'static [(&'static str, usize)],
}

const GANTT: &str = "gantt\ndateFormat YYYY-MM-DD\n작업 : 2026-01-01, 1d";

const KINDS: [Kind; 7] = [
    Kind {
        name: "flowchart",
        render: flowchart::render,
        body: "flowchart TD\nA",
        labels: &[
            label(ctx("flowchart TD\nA[§]", 2), Br::Line),
            label(ctx("flowchart TD\nA[\"§\"]", 2), Br::Line),
            label(ctx("flowchart TD\nA(§)", 2), Br::Line),
            label(ctx("flowchart TD\nA -->|§| B", 2), Br::Line),
            label(ctx("flowchart TD\nA -->|\"§\"| B", 2), Br::Line),
            label(ctx("flowchart TD\nsubgraph S [§]\nA\nend", 2), Br::Space),
        ],
        accs: [
            ctx("flowchart TD\naccTitle: §\nA", 2),
            ctx("flowchart TD\naccDescr: §\nA", 2),
            block("flowchart TD\naccDescr {\n  §  \n}\nA", 4, 3),
        ],
        odd: &[ctx("flowchart TD\n§A[x]", 2), ctx("flowchart TD\nA[x]§", 2), ctx("flowchart TD\nA -->§B", 2)],
        wraps: &[
            ("flowchart TD\nA[§]", 1),
            ("flowchart TD\nA(§)", 1),
            ("flowchart TD\nA -->|§| B", 1),
            ("flowchart TD\nsubgraph S [§]\nA\nend", 1),
        ],
    },
    Kind {
        name: "timeline",
        render: timeline::render,
        body: "timeline\n2026 : 사건",
        labels: &[
            Label { hash: false, ..label(ctx("timeline\n§ : 사건", 2), Br::Line) },
            label(ctx("timeline\n2026 : §", 2), Br::Line),
            label(ctx("timeline\nsection §\n2026 : 사건", 2), Br::Line),
            label(ctx("timeline\ntitle §\n2026 : 사건", 2), Br::Space),
        ],
        accs: [
            ctx("timeline\naccTitle: §\n2026 : 사건", 2),
            ctx("timeline\naccDescr: §\n2026 : 사건", 2),
            block("timeline\naccDescr {\n  §  \n}\n2026 : 사건", 4, 3),
        ],
        odd: &[
            ctx("timeline\n§2026 : 사건", 2),
            ctx("timeline\n2026 : 사건§", 2),
            ctx("timeline\n§section 묶음\n2026 : 사건", 2),
        ],
        wraps: &[("timeline\n§ : 사건", 3), ("timeline\n2026 : §", 3), ("timeline\nsection §\n2026 : 사건", 3)],
    },
    Kind {
        name: "sequence",
        render: sequence::render,
        body: "sequenceDiagram\nA->>B: m",
        labels: &[
            sequence_label(ctx("sequenceDiagram\nA->>B: §", 2), Br::Line),
            sequence_label(ctx("sequenceDiagram\nNote over A: §", 2), Br::Line),
            sequence_label(ctx("sequenceDiagram\nparticipant A as §", 2), Br::Line),
            sequence_label(ctx("sequenceDiagram\nbox transparent §\nparticipant A\nend", 2), Br::Line),
            sequence_label(Ctx { show: "[§]", ..ctx("sequenceDiagram\nloop §\nA->>B: m\nend", 2) }, Br::Line),
            sequence_label(ctx("sequenceDiagram\ntitle §\nA->>B: m", 2), Br::Space),
        ],
        accs: [
            ctx("sequenceDiagram\naccTitle: §\nA->>B: m", 2),
            ctx("sequenceDiagram\naccDescr: §\nA->>B: m", 2),
            block("sequenceDiagram\naccDescr {\n  §  \n}\nA->>B: m", 4, 3),
        ],
        odd: &[ctx("sequenceDiagram\n§A->>B: m", 2), ctx("sequenceDiagram\nA->>B: m§", 2)],
        wraps: &[
            ("sequenceDiagram\nA->>B: §", 1),
            ("sequenceDiagram\nNote over A: §", 1),
            ("sequenceDiagram\nparticipant A as §", 1),
            ("sequenceDiagram\nbox transparent §\nparticipant A\nend", 1),
        ],
    },
    Kind {
        name: "er",
        render: er::render,
        body: "erDiagram\nA",
        labels: &[
            strict(ctx("erDiagram\nA[\"§\"]", 2)),
            strict(ctx("erDiagram\nA {\n  string a \"§\"\n}", 3)),
            strict(ctx("erDiagram\nA ||--o{ B : \"§\"", 2)),
        ],
        accs: [
            ctx("erDiagram\naccTitle: §\nA", 2),
            ctx("erDiagram\naccDescr: §\nA", 2),
            block("erDiagram\naccDescr {\n  §  \n}\nA", 4, 3),
        ],
        odd: &[ctx("erDiagram\n§A", 2), ctx("erDiagram\nA§", 2)],
        wraps: &[("erDiagram\nA[\"§\"]", 3), ("erDiagram\nA {\n  string a \"§\"\n}", 3), ("erDiagram\nA ||--o{ B : \"§\"", 3)],
    },
    Kind {
        name: "state",
        render: state::render,
        body: "stateDiagram-v2\nA",
        labels: &[
            strict(ctx("stateDiagram-v2\nA : §", 2)),
            strict(ctx("stateDiagram-v2\nA --> B : §", 2)),
            strict(ctx("stateDiagram-v2\nstate \"§\" as A", 2)),
            strict(ctx("stateDiagram-v2\nstate \"§\" as M {\nA\n}", 2)),
        ],
        accs: [
            ctx("stateDiagram-v2\naccTitle: §\nA", 2),
            ctx("stateDiagram-v2\naccDescr: §\nA", 2),
            block("stateDiagram-v2\naccDescr {\n  §  \n}\nA", 4, 3),
        ],
        odd: &[ctx("stateDiagram-v2\n§A", 2), ctx("stateDiagram-v2\nA§", 2)],
        wraps: &[
            ("stateDiagram-v2\nA : §", 4),
            ("stateDiagram-v2\nA : 머리\nA : §", 4),
            // 제목 칸은 더 넓어 26자 낱말 하나는 한 줄에 든다
            ("stateDiagram-v2\nstate \"§\" as M {\nA\n}", 3),
            ("stateDiagram-v2\nA --> B : §", 4),
        ],
    },
    Kind {
        name: "classdiag",
        render: classdiag::render,
        body: "classDiagram\nclass A",
        labels: &[
            strict(ctx("classDiagram\nA --> B : §", 2)),
            strict(ctx("classDiagram\nA \"§\" --> B", 2)),
            member(ctx("classDiagram\nclass A {\n  §\n}", 3)),
            member(ctx("classDiagram\nA : §", 2)),
            // 제네릭 안쪽 글은 <…> 로 보인다
            member(Ctx { show: "+목록 List<§>", ..ctx("classDiagram\nclass A {\n  +목록 List~§~\n}", 3) }),
            member(Ctx { show: "+f() : Map<§>", ..ctx("classDiagram\nA : +f() Map~§~", 2) }),
        ],
        accs: [
            ctx("classDiagram\naccTitle: §\nclass A", 2),
            ctx("classDiagram\naccDescr: §\nclass A", 2),
            block("classDiagram\naccDescr {\n  §  \n}\nclass A", 4, 3),
        ],
        odd: &[
            ctx("classDiagram\n§class A", 2),
            ctx("classDiagram\nclass A§", 2),
            ctx("classDiagram\nA§--> B", 2),
            ctx("classDiagram\nclass A {\n§+x\n}", 3),
        ],
        wraps: &[
            // 멤버 칸은 320 이라 낱말 여덟과 26자 영문은 한 줄에 든다
            ("classDiagram\nclass A {\n  §\n}", 2),
            ("classDiagram\nA : §", 2),
            ("classDiagram\nA --> B : §", 3),
        ],
    },
    Kind {
        name: "gantt",
        render: gantt::render,
        body: GANTT,
        labels: &[
            label(ctx("gantt\ndateFormat YYYY-MM-DD\n§ : 2026-01-01, 1d", 3), Br::Space),
            label(ctx("gantt\ndateFormat YYYY-MM-DD\nsection §\n작업 : 2026-01-01, 1d", 3), Br::Space),
            label(ctx("gantt\ndateFormat YYYY-MM-DD\ntitle §\n작업 : 2026-01-01, 1d", 3), Br::Space),
        ],
        accs: [
            ctx("gantt\ndateFormat YYYY-MM-DD\naccTitle: §\n작업 : 2026-01-01, 1d", 3),
            ctx("gantt\ndateFormat YYYY-MM-DD\naccDescr: §\n작업 : 2026-01-01, 1d", 3),
            block("gantt\ndateFormat YYYY-MM-DD\naccDescr {\n  §  \n}\n작업 : 2026-01-01, 1d", 5, 4),
        ],
        odd: &[
            ctx("gantt\ndateFormat YYYY-MM-DD\n§작업 : 2026-01-01, 1d", 3),
            ctx("gantt\ndateFormat YYYY-MM-DD\n작업 : 2026-01-01, 1d§", 3),
            ctx("gantt\ndateFormat YYYY-MM-DD\n작업 : 2026-01-01,§1d", 3),
        ],
        wraps: &[
            ("gantt\ndateFormat YYYY-MM-DD\n§ : 2026-01-01, 1d", 1),
            ("gantt\ndateFormat YYYY-MM-DD\nsection §\n작업 : 2026-01-01, 1d", 1),
        ],
    },
];

/// 순서도의 라벨 — 맨 `#` 는 주석, 맨 `;` 는 문장 끝이다.
const fn sequence_label(ctx: Ctx, br: Br) -> Label {
    Label { hash: false, semi: false, ..label(ctx, br) }
}

/// 원문을 그려 기대와 견준다. 받으면 값이 SVG 나 캡션에 글자 그대로 보여야 한다.
fn expect(k: &Kind, src: &str, line: usize, want: Option<&str>) {
    match (k.render)(src.as_bytes()) {
        Err(e) => assert!(want.is_none() && e.line == line, "{}: {want:?}({line} 줄)를 기대, {e}\n{src:?}", k.name),
        Ok(d) => {
            let want = want.unwrap_or_else(|| panic!("{}: {line} 줄에서 받지 않아야 함\n{src:?}", k.name));
            assert!(d.caption == want || Svg::read(&d.svg).shows(want), "{}: {want:?} 가 없음\n{src:?}\n{}", k.name, d.svg);
        }
    }
}

/// 문맥에 `x값y` 를 넣어 본다.
fn check(k: &Kind, c: Ctx, frag: &str, want: Option<&str>) {
    let want = want.map(|w| c.show.replace('§', &format!("x{w}y")));
    expect(k, &c.src.replace('§', &format!("x{frag}y")), c.line, want.as_deref());
}

/// TestEntityPolicyTable — 엔티티 표를 모든 문맥에 교차한다.
#[test]
fn entities() {
    for k in &KINDS {
        for c in k.labels.iter().map(|l| l.ctx).chain(k.accs) {
            for &(frag, want) in ENTITIES {
                check(k, c, frag, want);
            }
        }
    }
}

/// TestEntityPolicyTable 의 원문 조각 — 라벨과 접근성 값에서 기대가 갈린다.
#[test]
fn raw_fragments() {
    for k in &KINDS {
        for l in k.labels {
            let on = |ok: bool, v: &'static str| ok.then_some(v);
            let br = match l.br {
                Br::Line => Some("\n"),
                Br::Space => Some(" "),
                Br::No => None,
            };
            for (frag, want) in [
                ("#+65;", on(l.hash, "#+65;")),
                ("#65", on(l.hash, "#65")),
                ("#35;35;", on(l.semi, "#35;")), // 한 번만 푼다
                ("  ", None),
                ("\t", None),
                (" \t ", None),
                (" ", Some(" ")),
                ("&", on(l.amp, "&")),
                ("#65;", Some("A")),
                ("<br>", br),
                (" <br> ", br),
                ("\u{FFFE}", None),
                ("\u{FFFF}", None),
                ("a\u{FFFF}b\u{FFFE}", None),
                ("\u{FFFD}", on(l.any, "\u{FFFD}")),
                ("\u{FDD0}", on(l.any, "\u{FDD0}")),
            ] {
                check(k, l.ctx, frag, want);
            }
        }
        for c in k.accs {
            for (frag, want) in [
                ("#+65;", Some("#+65;")),
                ("#65", Some("#65")),
                ("# 65;", Some("# 65;")),
                ("#35;35;", Some("#35;")),
                ("  ", Some("  ")),
                ("\t", Some("\t")),
                (" \t ", Some(" \t ")),
                (" ", Some(" ")),
                ("&", None),
                ("#65;", Some("A")),
                ("<br>", None),
                ("\u{FFFE}", None),
                ("\u{FFFF}", None),
                ("\u{FFFD}", Some("\u{FFFD}")),
                ("\u{FDD0}", Some("\u{FDD0}")),
                ("\u{1FFFE}", Some("\u{1FFFE}")),
                ("\u{10FFFF}", Some("\u{10FFFF}")),
                ("\u{AD}", Some("\u{AD}")),
            ] {
                check(k, c, frag, want);
            }
        }
    }
}

/// YAML 큰따옴표 글.
fn yaml_quote(v: &str) -> String {
    let mut out = String::from("\"");
    for c in v.chars() {
        match c {
            '\\' | '"' => out.extend(['\\', c]),
            '\t' => out.push_str("\\t"),
            '\0'..' ' | '\x7F' | '\u{FFFE}' | '\u{FFFF}' => out.push_str(&format!("\\u{:04X}", c as u32)),
            _ => out.push(c),
        }
    }
    out + "\""
}

/// CaptionLiteral·TestCaptionOutput — frontmatter title 의 엔티티는 글자 그대로이고, 공백 정책은 같다.
#[test]
fn captions() {
    for k in &KINDS {
        let src = |v: &str| format!("---\ntitle: {}\n---\n{}", yaml_quote(v), k.body);
        for &(frag, _) in ENTITIES {
            let v = format!("x{frag}y");
            expect(k, &src(&v), 2, Some(&v));
        }
        for (v, want) in [
            ("x#35;35;y", Some("x#35;35;y")),
            ("  x y  ", Some("x y")),
            ("x  y", None),
            ("x\ty", None),
            ("x\u{1}y", None),
            ("x<br>y", Some("x y")),
            ("x <br> y", Some("x y")),
            ("x&<>y", Some("x&<>y")),
            ("x\u{FFFE}y", None),
            ("x\u{FFFF}y", None),
            ("\u{FFFE}", None),
            ("x\u{FFFD}y", Some("x\u{FFFD}y")),
            ("x\u{FDD0}y", Some("x\u{FDD0}y")),
            ("x\u{A0}y", None),
            ("x\u{2003}y", None),
            ("x\u{200B}y", None),
            ("따옴표 \"제목\"", Some("따옴표 \"제목\"")),
        ] {
            expect(k, &src(v), 2, want);
        }
        // 접근성 제목이 있으면 이름은 그것이고 캡션은 그대로다
        let (head, rest) = k.body.split_once('\n').expect("머리 줄");
        let d = (k.render)(format!("---\ntitle: 주문 상태\n---\n{head}\naccTitle: 접근 제목\n{rest}").as_bytes()).expect("그림");
        assert_eq!((&*d.caption, &*Svg::read(&d.svg).aria), ("주문 상태", "접근 제목"));
    }
    // 본문 오류가 출력 관문보다 먼저이고, 캡션의 빈칸은 그보다 먼저다
    for (title, line) in [("x\\uFFFEy", 6), ("x  y", 2)] {
        let src = format!("---\ntitle: \"{title}\"\n---\nstateDiagram-v2\nA\nnote right of A : 메모");
        assert_eq!(state::render(src.as_bytes()).map(|_| ()).unwrap_err().line, line);
    }
}

/// TestAriaLabelTab — 접근성 제목의 탭은 `&#9;` 로 써야 XML 속성값 정규화를 지난다.
#[test]
fn aria_tabs() {
    for k in &KINDS {
        for v in ["a\tb", "\t", "가\t\t나  다", "x \t y"] {
            let v = format!("앞{v}뒤");
            let svg = draws(k.render, &k.accs[0].src.replace('§', &v));
            assert_eq!(Svg::read(&svg).aria, v, "{}", k.name);
            assert!(svg.contains("&#9;"), "{}", k.name);
        }
    }
}

const ODD: [&str; 3] = ["\u{A0}", "\u{2003}", "\u{200B}"];

/// TestWrapOutput — 긴 값은 보이는 글자 그대로 줄이 나뉜다.
#[test]
fn wraps() {
    let alpha = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let hangul = "가나다라마바사아자차카타파하".repeat(3);
    let values = [
        "alpha beta gamma delta epsilon zeta eta theta".to_owned(),
        alpha.to_owned(),
        hangul.clone(),
        format!("짧음 {alpha} 끝 {hangul} z"),
    ];
    for k in &KINDS {
        for &(src, min) in k.wraps {
            let mut split = 0;
            for v in &values {
                let svg = Svg::read(&draws(k.render, &src.replace('§', v)));
                let lines = svg.lines_of(v).unwrap_or_else(|| panic!("{}: {v:?} 가 규칙대로 나뉘지 않음\n{src}", k.name));
                split += usize::from(lines.len() > 1);
            }
            assert!(split >= min, "{}: 나뉜 값 {split} 개, 기대 {min}\n{src}", k.name);
        }
    }
    // 긴 이름·제네릭 글
    let long = |s: &str, n: usize| s.repeat(n);
    for (render, src, show) in [
        (state::render as Render, format!("stateDiagram-v2\n{alpha}{}", long("Z", 20)), format!("{alpha}{}", long("Z", 20))),
        (
            classdiag::render,
            format!("classDiagram\nclass A {{\n+목록 List~{}끝~\n}}", long("항목 ", 30)),
            format!("+목록 List<{}끝>", long("항목 ", 30)),
        ),
        (
            classdiag::render,
            format!("classDiagram\nclass {}~K, V~", long("가나다라", 15)),
            format!("{}<K, V>", long("가나다라", 15)),
        ),
        (classdiag::render, format!("classDiagram\nclass 사전~{}값~", long("키, ", 40)), format!("사전<{}값>", long("키, ", 40))),
        (classdiag::render, format!("classDiagram\nclass {hangul}"), hangul.clone()),
    ] {
        assert!(Svg::read(&draws(render, &src)).lines_of(&show).is_some_and(|l| l.len() > 1), "{src}");
    }
    // 규칙 자체의 대조
    for (v, lines, ok) in [
        ("ab cd", &["ab", "cd"][..], true),
        ("abcd", &["ab", "cd"], true),
        ("ab cd", &["ab ", "cd"], false),
        ("ab cd", &["ab", " cd"], false),
        ("abcd", &["a", "cd"], false),
        ("ab cd", &["abcd"], false),
        ("ab  cd", &["ab", "cd"], false),
        ("ab", &["ab", ""], false),
    ] {
        assert_eq!(wrapped(v, lines), ok, "{v:?} {lines:?}");
    }
}

/// TestOddSpacePolicy — ASCII 밖 공백·서식 문자는 어디에 두어도 그 줄에서 받지 않는다.
#[test]
fn odd_spaces() {
    let long = "abc ".repeat(30) + "z";
    for k in &KINDS {
        for sp in ODD {
            for c in k.labels.iter().map(|l| l.ctx).chain(k.accs) {
                let line = if c.odd_line > 0 { c.odd_line } else { c.line };
                for v in [format!("x{sp}y"), long.replace(' ', sp), format!("x{sp} y"), format!("{sp}x"), format!("x{sp}")] {
                    expect(k, &c.src.replace('§', &v), line, None);
                }
                if c.odd_line > 0 {
                    expect(k, &c.src.replace('§', &format!("a\n{sp}b")), line + 1, None);
                }
            }
            for c in k.odd {
                expect(k, &c.src.replace('§', sp), c.line, None);
            }
        }
    }
}

/// TestC1Policy — C1 제어 문자의 지금 동작. 지원 약속이 아닌 회귀 감지다.
#[test]
fn c1_controls() {
    for k in &KINDS {
        for c in '\u{80}'..='\u{9F}' {
            let v = format!("x{c}y");
            let nel = c == '\u{85}'; // C1 이면서 공백이다
            for l in k.labels {
                let want = l.ctx.show.replace('§', &v);
                expect(k, &l.ctx.src.replace('§', &v), l.ctx.line, (!nel && l.any).then_some(&*want));
            }
            for a in k.accs {
                let line = if nel && a.odd_line > 0 { a.odd_line } else { a.line };
                expect(k, &a.src.replace('§', &v), line, None);
            }
            let caption = |title: &str| format!("---\ntitle: \"{title}\"\n---\n{}", k.body);
            expect(k, &caption(&format!("x\\x{:02x}y", c as u32)), 2, (!nel).then_some(&*v));
            // 날 글자는 YAML 오류(1번 줄)이고, 날 NEL 은 YAML 이 줄바꿈으로 접는다
            expect(k, &caption(&v), 1, nel.then_some("x y"));
        }
    }
}

/// TestC1ObserveTable — `spec/diagrams-design.md` 의 관찰 표에 행을 더하거나 빼면 [`c1_controls`] 의 갈래도 같이 바꿔야 한다.
#[test]
fn c1_table() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../spec/diagrams-design.md");
    let spec = std::fs::read_to_string(path).unwrap();
    let table = spec.split_once("<!-- c1-observe:begin -->").unwrap().1.split_once("<!-- c1-observe:end -->").unwrap().0;
    let ids: Vec<_> = table.lines().filter_map(|l| l.strip_prefix("| `C1-")?.split_once("` |")).map(|(id, _)| id).collect();
    let want =
        ["라벨", "라벨-NEL", "캡션-이스케이프", "캡션-이스케이프-NEL", "캡션-날글자", "캡션-날글자-NEL", "접근성", "접근성-NEL"];
    assert_eq!(ids, want);
}

/// TestPreprocessBoundary(흐름도·간트) —원본의 줄 전체 전처리와 라벨 글만의 전처리가 갈리는 줄.
#[test]
fn preprocess_boundary() {
    let [flow, .., gantt] = &KINDS;
    for src in [
        "flowchart TD\nA[\"style x:#35;\"];",
        "flowchart TD\nA[style] -->|x:#35;| B",
        "flowchart TD\nA[\"classDef x:#35;\"];",
        "flowchart TD\nA[classDef] -->|x:#35;| B",
        "flowchart TD\nA --> B; classDef c fill:#f00;",
        "flowchart TD\nsubgraph s#35;\nA\nend",
        "flowchart TD\nsubgraph x#35; y\nA\nend",
    ] {
        expect(flow, src, 2, None);
    }
    for (src, want) in [
        ("flowchart TD\nA[\"x:#35;\"];", "x:#"),
        ("flowchart TD\nA[style] --> B", "style"),
        ("flowchart TD\nstyle A fill:#f00;\nA[\"a#35;\"]", "a#"),
        ("flowchart TD\nclassDef c fill:#f00;\nA[\"a#35;\"]", "a#"),
    ] {
        expect(flow, src, 0, Some(want));
    }
    let head = "gantt\ndateFormat YYYY-MM-DD\n";
    for line in [
        "style x : 2026-01-01, 1d #35;",
        "classDef x : 2026-01-01, 1d #35;",
        "작업 : 2026-01-01, 1d #35;",
        "작업 : t#35;, 2026-01-01, 1d",
        "style :a#;, 2026-01-01, 1d",
    ] {
        expect(gantt, &format!("{head}{line}"), 3, None);
    }
    for (line, want) in [("title style a:#35;\n작업 : 2026-01-01, 1d", "style a:#35"), ("style #35; : 2026-01-01, 1d", "style #")]
    {
        expect(gantt, &format!("{head}{line}"), 0, Some(want));
    }
    // TestAxisFormatHashSemicolon
    for f in ["%m#35;%d", "%m#%d", "%m;%d", "#", ";", "%m월#lt;"] {
        expect(gantt, &format!("{head}axisFormat {f}\n작업 : 2026-01-01, 1d"), 3, None);
    }
    for f in ["%m-%d", "%m월 %d일", "%Y.%m"] {
        draws(gantt.render, &format!("{head}axisFormat {f}\n작업 : 2026-01-01, 1d"));
    }
}

/// TestHashBoundary(순서도)·TestHashBoundaryProperties(타임라인) — 맨 `#` 를 원본이 주석으로 버리는 글을, 따로 쓴 판정과 견준다.
#[test]
fn hash_boundary() {
    let token = Regex::new("#[A-Za-z0-9_]+;").unwrap();
    let cuts = [r"style.*:[^\t\n\x0C\r ]*#.*;", r"classDef.*:[^\t\n\x0C\r ]*#.*;"].map(|r| Regex::new(r).unwrap());
    let commented = |text: &str| {
        let mut s = text.to_owned();
        for cut in &cuts {
            s = cut.replace_all(&s, |m: &regex::Captures| m[0][..m[0].len() - 1].to_owned()).into_owned();
        }
        token.replace_all(&s, "").contains('#')
    };
    let letters: Vec<char> = "#;abzAZ09_가다 사건&<>".chars().collect();
    let mut rng = common::Rng(2030);
    for (render, prefix, suffix, msg) in [
        (sequence::render as Render, "sequenceDiagram\nA->>B: ", "", "# 부터는"),
        (timeline::render, "timeline\n", " : 사건", "시기의 #"),
    ] {
        let (mut rejected, mut drawn) = (0, 0);
        for _ in 0..1000 {
            let mut text = String::new();
            for _ in 0..1 + rng.below(12) {
                if rng.one_in(6) {
                    text.push_str(rng.pick(&["#35;", "#amp;", "#lt;", "#58;", "style :"][..4]));
                } else {
                    text.push(letters[rng.below(letters.len())]);
                }
            }
            let r = render(format!("{prefix}{text}{suffix}").as_bytes());
            let got = r.as_ref().is_err_and(|e| e.msg.contains(msg));
            assert_eq!(got, commented(&text), "{text:?} {:?}", r.as_ref().err());
            match r {
                Ok(d) => {
                    Svg::read(&d.svg);
                    drawn += 1;
                }
                Err(_) => rejected += 1,
            }
        }
        assert!(rejected > 100 && drawn > 200, "표본이 모자람 {rejected}·{drawn}");
    }
}

/// TestSVGEscapeAndElements·TestSVGAllowlist — 사용자 글자는 이스케이프되고 요소·속성은 허용 목록 안이다([`Svg::read`]).
#[test]
fn escapes() {
    for k in &KINDS {
        let evil = "#lt;/text#gt;#lt;script#gt;#quot; #amp;";
        for c in k.labels.iter().map(|l| l.ctx).chain(k.accs) {
            // 수량 글은 20자까지다
            let v = if c.src.contains("A \"§\"") { "#lt;b#gt;" } else { evil };
            let svg = draws(k.render, &c.src.replace('§', &format!("x{v}")));
            Svg::read(&svg);
            assert!(!svg.contains("<script") && !svg.contains("<b>"), "{svg}");
        }
        let svg = draws(k.render, &k.accs[0].src.replace('§', "a\" onload=\"x"));
        assert_eq!(Svg::read(&svg).aria, "a\" onload=\"x");
    }
}
