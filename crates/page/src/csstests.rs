//! base.css 와 내장 테마 CSS 의 값을 보는 시험(대비·특이도·토큰 표). Go 판 `page/{actionshead,headinglink,liststyle,styletheme,theme,vocab}_test.go`
//! 를 옮긴 것이다. 글자와 토큰 값만 본다 — 규칙이 실제로 그 요소에 걸리는지, 어느 면 위에 놓이는지 같은 계산값·배치는 브라우저가 있어야 해서
//! 보지 않는다(미검증).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use testkit::{assert_has, assert_lacks, at, css_rules, marked, re, read, strip_css_comments};

use crate::builtincheck::{slide_css_rules, slide_selector_pieces};
use crate::*;

static THEMES: LazyLock<Themes> = LazyLock::new(|| builtin_themes().map_err(|e| String::from_utf8(e).unwrap()).unwrap());

fn theme(name: &str) -> &'static Theme {
    THEMES.get(name).unwrap_or_else(|| panic!("{name} 가 없음"))
}

fn all_themes() -> Vec<&'static Theme> {
    THEMES.list().into_iter().map(|i| theme(std::str::from_utf8(&i.name).unwrap())).collect()
}

/// 물려받은 것까지 든 테마 CSS.
fn theme_css(name: &str) -> &'static str {
    std::str::from_utf8(&theme(name).css).unwrap()
}

fn base_raw() -> &'static str {
    std::str::from_utf8(web::BASE_CSS).unwrap()
}

/// 주석을 뺀 base.css.
fn base() -> String {
    strip_css_comments(base_raw())
}

type Vals = BTreeMap<String, String>;

/// base.css 의 기본값 위에 테마의 토큰을 얹은 것.
fn vals(defaults: &[(&str, &str)], th: &Theme) -> Vals {
    let own = th.tokens.iter().cloned();
    defaults.iter().map(|(k, v)| (k.to_string(), v.to_string())).chain(own).collect()
}

/// `#rrggbb` 값. `var(…)` 는 네 번까지 따라간다.
#[track_caller]
fn color(vals: &Vals, name: &str) -> String {
    let get = |n: &str| vals.get(n).map_or("", String::as_str);
    let mut v = get(name);
    for _ in 0..4 {
        let Some(inner) = v.strip_prefix("var(") else { break };
        v = get(inner.strip_suffix(')').unwrap_or(inner));
    }
    assert!(re("^#[0-9a-fA-F]{6}$").is_match(v), "{name} 색 값을 풀지 못함 {:?}", get(name));
    v.to_lowercase()
}

/// WCAG 2.x 대비비(`#rrggbb` 둘).
fn contrast_ratio(a: &str, b: &str) -> f64 {
    let lum = |h: &str| {
        let c = [1, 3, 5].map(|i| {
            let v = f64::from(u8::from_str_radix(&h[i..i + 2], 16).unwrap()) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// 대비가 모자란 쌍을 모은다.
struct Contrast {
    place: String,
    bad: Vec<String>,
}

impl Contrast {
    fn new(place: &str) -> Self {
        Self { place: place.to_owned(), bad: Vec::new() }
    }

    #[track_caller]
    fn check(&mut self, vals: &Vals, fg: &str, bg: &str, min: f64) {
        let r = contrast_ratio(&color(vals, fg), &color(vals, bg));
        if r < min {
            self.bad.push(format!("{fg} on {bg} = {r:.2}:1 — {min:.1}:1 이상이어야 함"));
        }
    }

    #[track_caller]
    fn end(self) {
        assert!(self.bad.is_empty(), "{}: {:#?}", self.place, self.bad);
    }
}

#[test]
fn contrast_formula() {
    assert!((contrast_ratio("#000000", "#ffffff") - 21.0).abs() < 1e-9 && contrast_ratio("#777777", "#777777") == 1.0);
    assert!((contrast_ratio("#ffffff", "#767676") - 4.54).abs() < 0.005);
}

/// base.css 의 형광펜 바탕 기본값(:root 의 --mark-bg). `.page-body mark` 가 그 토큰을 같은 대체값으로 읽어야 한다.
fn base_mark_bg() -> String {
    let css = base_raw();
    let root = re(r"\n  --mark-bg: (#[0-9a-fA-F]{6});").captures(css).expect("base.css :root 의 --mark-bg")[1].to_lowercase();
    let rule = re(r"\.page-body mark \{ background: var\(--mark-bg, (#[0-9a-fA-F]{6})\);").captures(css);
    let rule = rule.expect(".page-body mark 의 바탕")[1].to_lowercase();
    assert_eq!(rule, root, "base.css 의 .page-body mark 바탕의 대체값");
    root
}

// ---- styletheme_test.go ----

#[derive(Default)]
struct Style {
    name: &'static str,
    /// 글자 쌍의 최소 대비
    min: f64,
    /// 글자 / 바탕
    pairs: &'static [(&'static str, &'static str)],
    /// 면 표식(막대·칸·조각·점·범례)을 먹색 테두리로 세우는 차트 계열 — 그 테두리와 면의 3:1 을 본다
    chart_edged: &'static [usize],
    /// 선(.line)이 흰 바탕 3:1 에 못 미쳐도 두는 계열. 테두리는 면 표식에만 그려지고 선에는 없으므로(테마 CSS) 면 표식 예외(`chart_edged`)가
    /// 선까지 덮지 않게 따로 적는다 — 여기 없는 계열은 테두리가 있어도 흰 바탕 3:1 을 본다
    chart_line_short: &'static [usize],
}

/// 조합은 테마마다 실제로 쓰는 것만 적는다(theme.css 와 base.css 의 어휘 규칙). 할 일 표 머리(강조색 면) 안 인라인 요소는 base 가 머리
/// 글자색·투명 바탕으로 맞추므로 code·del·kbd 의 쌍은 --accent-ink / --accent 하나이고, mark 안은 먹색 / 노랑이다.
const STYLES: &[Style] = &[
    // bold(구조 테마)는 차트 여덟 색만 본다(#57). 흰 바탕만이다 — 옅은 강조색 상자(--accent-soft) 안의 차트는 3:1 을 보장하지 않는다.
    // 글자 조합은 bold_foot_contrast.
    Style { name: "bold", min: 4.5, pairs: &[], chart_edged: &[], chart_line_short: &[] },
    Style {
        name: "slate",
        min: 4.5,
        pairs: &[
            ("--ink", "--paper"),
            ("--muted", "--paper"),
            ("--accent", "--paper"),
            ("--highlight", "--paper"),
            ("--link", "--paper"),
            ("--alert-note", "--paper"),
            ("--ink", "--lead-bg"),
            ("--ink", "--accent-soft"),
            ("--accent", "--accent-soft"),
            ("--accent-ink", "--accent"),
            ("--accent-ink", "--highlight"),
        ],
        chart_edged: &[],
        chart_line_short: &[],
    },
    Style {
        name: "swiss",
        min: 4.5,
        pairs: &[
            ("--ink", "--paper"),
            ("--muted", "--paper"),
            ("--accent", "--paper"),
            ("--accent-strong", "--paper"),
            ("--link", "--paper"),
            ("--ink", "--panel"),
            ("--accent-strong", "--panel"),
            ("--accent-strong", "--accent-soft"),
            ("--ink", "--accent-soft"),
            // 빨강 면(표지·제목 장·맨 구역 장·actions 머리) 위 흰 글자
            ("--accent-ink", "--accent"),
        ],
        chart_edged: &[],
        chart_line_short: &[],
    },
    // 무드의 목표가 7:1 이다. 차트 6~8번(주황·하늘·노랑)은 3:1 에 못 미쳐 그 면을 두르는 테두리 색(--ink)을 대신 본다
    Style {
        name: "contrast",
        min: 7.0,
        pairs: &[
            ("--ink", "--paper"),
            ("--muted", "--paper"),
            ("--accent", "--paper"),
            ("--link", "--paper"),
            ("--header-color", "--paper"),
            ("--caption-color", "--paper"),
            ("--quote-ink", "--paper"),
            // 알림 바탕은 투명(--alert-bg-alpha 0%)
            ("--alert-note", "--paper"),
            ("--alert-tip", "--paper"),
            ("--alert-important", "--paper"),
            ("--alert-warning", "--paper"),
            ("--alert-caution", "--paper"),
            ("--alert-todo", "--paper"),
            ("--alert-question", "--paper"),
            // 표 머리, decisions 면과 ✔
            ("--ink", "--table-head-bg"),
            ("--ink", "--accent-soft"),
            ("--accent", "--accent-soft"),
            // 남색 면(actions 머리·steps 번호 원) 위 흰 글자·링크, 머리 안 code·del·kbd(base)
            ("--accent-ink", "--accent"),
            // 머리 안 mark: 노랑 바탕 위 먹 글자·링크
            ("--ink", "--mark-bg"),
            ("--ink", "--code-bg"),
            ("--code-kw", "--code-bg"),
            ("--code-str", "--code-bg"),
            ("--code-com", "--code-bg"),
            ("--code-num", "--code-bg"),
            ("--code-fn", "--code-bg"),
            ("--code-type", "--code-bg"),
            ("--code-op", "--code-bg"),
            ("--code-title-fg", "--paper"),
        ],
        chart_edged: &[6, 7, 8],
        chart_line_short: &[6, 7, 8],
    },
    // 숲색 --accent 면은 표 머리와 맨 구역 장이고, 잎색 --highlight 는 꼬리표 면과 절·목차 번호 글자에 함께 쓴다. 숲색 면 안 code 의 상자처럼
    // 합성 색이 되는 조합은 여기 없다.
    Style {
        name: "verdant",
        min: 4.5,
        pairs: &[
            ("--ink", "--paper"),
            ("--muted", "--paper"),
            ("--accent", "--paper"),
            ("--highlight", "--paper"),
            ("--link", "--paper"),
            ("--link", "--link-hover-bg"),
            ("--alert-note", "--paper"),
            ("--alert-tip", "--paper"),
            ("--alert-important", "--paper"),
            ("--alert-warning", "--paper"),
            ("--alert-caution", "--paper"),
            ("--alert-todo", "--paper"),
            ("--alert-question", "--paper"),
            // decisions 면과 ✔, 표지 정보 표 머리
            ("--ink", "--accent-soft"),
            ("--accent", "--accent-soft"),
            // 요약문·result 면과 「결과」
            ("--ink", "--highlight-soft"),
            ("--accent", "--highlight-soft"),
            ("--ink", "--table-stripe"),
            ("--ink", "--code-bg"),
            ("--ink", "--box-bg"),
            // 숲색 면 위 흰 글자·링크·각주, 잎색 꼬리표 위 흰 글자
            ("--accent-ink", "--accent"),
            ("--accent-ink", "--highlight"),
            // 숲색 면 안 mark
            ("--ink", "--mark-bg"),
            ("--chart-on", "--chart-1"),
            ("--chart-on", "--chart-2"),
            ("--chart-on", "--chart-3"),
            ("--chart-on", "--chart-4"),
            ("--chart-on", "--chart-5"),
            ("--chart-on", "--chart-6"),
            ("--chart-on", "--chart-7"),
            ("--chart-on", "--chart-8"),
        ],
        chart_edged: &[],
        chart_line_short: &[],
    },
    // 바탕은 크림 --paper 다. 빨강 --accent 면은 할 일 표 머리와 steps 번호 원이고, 구역 장 왼쪽 면은 옅은 --accent-soft 라 그 위 바닥글을 본다.
    Style {
        name: "editorial",
        min: 4.5,
        pairs: &[
            ("--ink", "--paper"),
            ("--muted", "--paper"),
            ("--accent", "--paper"),
            ("--link", "--paper"),
            ("--link", "--link-hover-bg"),
            ("--header-color", "--paper"),
            ("--caption-color", "--paper"),
            ("--quote-ink", "--paper"),
            ("--alert-note", "--paper"),
            ("--alert-tip", "--paper"),
            ("--alert-important", "--paper"),
            ("--alert-warning", "--paper"),
            ("--alert-caution", "--paper"),
            ("--alert-todo", "--paper"),
            ("--alert-question", "--paper"),
            // decisions 면과 ✔, 구역 장 면 위 바닥글
            ("--ink", "--accent-soft"),
            ("--accent", "--accent-soft"),
            ("--muted", "--accent-soft"),
            ("--ink", "--table-stripe"),
            ("--ink", "--code-bg"),
            ("--accent-ink", "--accent"),
            ("--ink", "--mark-bg"),
            ("--chart-on", "--chart-1"),
            ("--chart-on", "--chart-2"),
            ("--chart-on", "--chart-3"),
            ("--chart-on", "--chart-4"),
            ("--chart-on", "--chart-5"),
            ("--chart-on", "--chart-6"),
            ("--chart-on", "--chart-7"),
            ("--chart-on", "--chart-8"),
        ],
        chart_edged: &[],
        chart_line_short: &[],
    },
    // 먹·회색과 회색 면만 쓴다. 칸 안 흰 값 글자는 1·2번 면과 직접 견준다 — 3번 이후 면 위 값은 먹색 테두리(theme.css 의 .val.in)에 기댄다.
    // 간트 막대 안 이름은 완료 막대에서 먹 글자, 진행·위험 막대에서 흰 글자다.
    Style {
        name: "graphite",
        min: 4.5,
        pairs: &[
            ("--ink", "--paper"),
            ("--muted", "--paper"),
            ("--accent", "--paper"),
            ("--link", "--paper"),
            // 링크 가리킴 면(base --link-hover-bg = --accent-soft)
            ("--link", "--accent-soft"),
            ("--ink", "--panel"),
            ("--muted", "--panel"),
            ("--ink", "--box-bg"),
            ("--ink", "--quote-bg"),
            ("--ink", "--accent-soft"),
            ("--ink", "--code-bg"),
            ("--code-kw", "--code-bg"),
            ("--code-str", "--code-bg"),
            ("--code-com", "--code-bg"),
            ("--code-num", "--code-bg"),
            ("--code-fn", "--code-bg"),
            ("--code-type", "--code-bg"),
            ("--code-op", "--code-bg"),
            ("--code-title-fg", "--code-bg"),
            ("--ink", "--code-hl-bg"),
            ("--accent-ink", "--accent"),
            // mark: 노랑 대신 회색 면 위 먹 글자
            ("--ink", "--mark-bg"),
            ("--ink", "--code-diff-add"),
            ("--ink", "--code-diff-del"),
            ("--chart-on", "--chart-1"),
            ("--chart-on", "--chart-2"),
            ("--diagram-text", "--diagram-bar-done"),
            ("--chart-on", "--diagram-bar-active"),
            ("--chart-on", "--diagram-bar-crit"),
        ],
        chart_edged: &[],
        chart_line_short: &[],
    },
];

/// 중립 스타일 테마의 글자·면 조합 대비. 작은 글자에 쓰는 색은 그 바탕 4.5:1(contrast 는 7:1), 차트 계열은 흰 바탕 3:1 이다.
#[test]
fn style_theme_contrast() {
    let mark = base_mark_bg();
    let defaults = [("--paper", "#ffffff"), ("--accent-ink", "#ffffff"), ("--chart-on", "#ffffff"), ("--mark-bg", &mark)];
    for st in STYLES {
        let vals = vals(&defaults, theme(st.name));
        let mut c = Contrast::new(st.name);
        for (fg, bg) in st.pairs {
            c.check(&vals, fg, bg, st.min);
        }
        for i in 1..=8 {
            let series = format!("--chart-{i}");
            if st.chart_edged.contains(&i) {
                c.check(&vals, "--ink", &series, 3.0);
            }
            if !st.chart_line_short.contains(&i) {
                c.check(&vals, &series, "--paper", 3.0);
            }
        }
        c.end();
    }
}

/// 형광펜 바탕은 테마 토큰 --mark-bg 하나가 정한다 — 내장 테마의 theme.css 는 mark 의 바탕을 따로 정하지 않는다.
#[test]
fn mark_bg_token() {
    let base = base_mark_bg();
    let bg_rule = re(r"[^{}]*\bmark\b[^{}]*\{[^}]*\bbackground(-color)?\s*:");
    for th in all_themes() {
        let got = th.tokens.iter().find(|(k, _)| k == "--mark-bg").map_or(base.clone(), |(_, v)| v.to_lowercase());
        assert_eq!(got, if th.name == "graphite" { "#e3e3e3" } else { &base }, "{}: 형광펜 바탕", th.name);
        let css = strip_css_comments(theme_css(&th.name));
        let own = bg_rule.find(&css).map(|m| m.as_str().trim());
        assert_eq!(own, None, "{}: theme.css 가 mark 바탕을 따로 정함 — --mark-bg 토큰으로", th.name);
    }
}

/// 어두운 테마 night 의 슬라이드 글자·면 대비. 어두운 값은 theme.json 이 아니라 theme.css 의 첫 블록(슬라이드 요소에서 다시 정하는 토큰)에 있어
/// 그 블록을 읽는다. 둘째 블록은 슬라이드에서 --paper 를 슬라이드 바탕으로 덮는다. 글자는 4.5:1, 차트 계열은 면 3:1 이다.
#[test]
fn night_dark_contrast() {
    let th = theme("night");
    let css = strip_css_comments(theme_css("night"));
    let find = |pattern: &str| re(pattern).captures(&css).map(|m| m[1].to_owned()).expect("night theme.css 의 어두운 토큰 블록");
    let dark = find(r"\.slide-head:not\(:where\(\.page-body \*\)\)[^{]*\{(\s*--ink:[^}]*)\}");
    let paper = find(r"\n\.slide-deco:not\(:where\(\.page-body \*\)\), \.slide-head[^{]*\{( --paper:[^}]*)\}");
    let mut sl = vals(&[], th);
    for m in re(r"(--[a-z0-9-]+):\s*([^;]+);").captures_iter(&(dark + &paper)) {
        sl.insert(m[1].to_owned(), m[2].trim().to_owned());
    }
    // --table-top-rule 같은 border 값은 색만
    let hex = re("#[0-9a-fA-F]{6}");
    sl.retain(|_, v| {
        let c = hex.find(v).map(|m| m.as_str().to_owned());
        c.map(|c| *v = c).is_some()
    });

    let mut c = Contrast::new("night 슬라이드");
    for fg in [
        "--ink",
        "--muted",
        "--accent",
        "--link",
        "--chart-text",
        "--chart-muted",
        "--diagram-text",
        "--diagram-muted",
        "--caption-color",
        "--kpi-up",
        "--kpi-down",
        "--alert-note",
        "--alert-tip",
        "--alert-important",
        "--alert-warning",
        "--alert-caution",
        "--alert-todo",
        "--alert-question",
    ] {
        c.check(&sl, fg, "--paper", 4.5);
    }
    for (fg, bg) in [
        ("--table-head-ink", "--table-head-bg"),
        ("--ink", "--table-stripe"),
        ("--ink", "--quote-bg"),
        ("--ink", "--box-bg"),
        ("--ink", "--lead-bg"),
        ("--ink", "--code-bg"),
        ("--code-kw", "--code-bg"),
        ("--code-str", "--code-bg"),
        ("--code-com", "--code-bg"),
        ("--code-num", "--code-bg"),
        ("--code-fn", "--code-bg"),
        ("--code-type", "--code-bg"),
        ("--code-op", "--code-bg"),
        ("--code-title-fg", "--code-bg"),
        ("--ink", "--code-hl-bg"),
        ("--ink", "--code-diff-add"),
        ("--ink", "--code-diff-del"),
        ("--mark-ink", "--mark-bg"),
        ("--accent-ink", "--accent"),
        ("--link", "--link-hover-bg"),
        ("--diagram-text", "--diagram-node-bg"),
        ("--diagram-text", "--diagram-cluster-bg"),
        ("--chart-on", "--diagram-bar-done"),
        ("--chart-on", "--diagram-bar-active"),
        ("--chart-on", "--diagram-bar-crit"),
    ] {
        c.check(&sl, fg, bg, 4.5);
    }
    for i in 1..=8 {
        // 칸 안 값(어두운 글자)과 면
        c.check(&sl, "--chart-on", &format!("--chart-{i}"), 4.5);
        c.check(&sl, &format!("--chart-{i}"), "--paper", 3.0);
    }
    for fg in ["--ink", "--muted", "--accent", "--accent-2", "--link", "--slide-title-color", "--caption-color"] {
        c.check(&sl, fg, "--slide-bg", 4.5);
    }
    // 슬라이드의 --paper(표·차트 테두리 바탕)는 슬라이드 바탕과 같다
    assert_eq!(color(&sl, "--paper"), color(&sl, "--slide-bg"));
    // 구역 번호(큰 글자)
    c.check(&sl, "--accent-3", "--slide-bg", 3.0);
    c.end();

    // 문서(A4·이어보기)는 밝다 — base.css :root 의 # 값 위에 classic·night 의 토큰을 얹은 값으로, 문서에서 글자에 쓰는 색을 잰다
    let root = &base_raw()[at(base_raw(), ":root {")..];
    let root = &root[..at(root, "\n}")];
    let mut doc: Vals =
        re("(--[a-z0-9-]+): (#[0-9a-fA-F]{6});").captures_iter(root).map(|m| (m[1].to_owned(), m[2].to_owned())).collect();
    doc.extend(theme("classic").tokens.iter().chain(&th.tokens).cloned());
    let mut c = Contrast::new("night 문서");
    for (fg, bg) in [
        ("--ink", "--paper"),
        ("--muted", "--paper"),
        ("--accent", "--paper"),
        ("--accent", "--accent-soft"),
        ("--ink", "--accent-soft"),
        ("--accent-ink", "--accent"),
        ("--ink", "--lead-bg"),
    ] {
        c.check(&doc, fg, bg, 4.5);
    }
    // h2·h3 제목 번호는 classic 이 --accent-2(흰 바탕 3.17:1)로 칠하지만 night 는 자기 규칙으로 덮는다
    let num = re(
        r"\n\.page-body:not\(\.k-title, \.k-section, \.k-content, \.k-single\) :is\(h2, h3\) \.header-section-number \{ color: var\((--[a-z0-9-]+)\); \}",
    );
    let num = num.captures(&css).expect("night theme.css 의 문서 h2·h3 제목 번호 색 규칙");
    c.check(&doc, &num[1], "--paper", 4.5);
    c.end();

    // classic·base 에서 --accent-2·--accent-3 을 글자색으로 쓰는 자리는 아래뿐이어야 한다 — 새 자리가 생기면 night 문서 대비를 다시 본다.
    // 문서에 닿는 것은 h2·h3 번호(위 규칙이 덮는다)뿐이고 나머지는 슬라이드 요소다
    let known: [&[u8]; 4] = [
        b".page-body h2 .header-section-number",
        b".page-body h3 .header-section-number",
        b".slide-title .header-section-number",
        b".page-body .ss-num",
    ];
    let uses = re(r"(^|[;{\s])color:\s*var\(--accent-[23]\)");
    for (name, src) in [("classic", &theme("classic").css[..]), ("base.css", web::BASE_CSS)] {
        for r in slide_css_rules(&themecss::strip_css_comments(src)).unwrap() {
            if uses.is_match(std::str::from_utf8(r.body).unwrap()) {
                for p in slide_selector_pieces(r.prelude) {
                    let p_str = String::from_utf8_lossy(p);
                    assert!(
                        known.contains(&p),
                        "{name}: {p_str:?} 가 --accent-2/3 을 글자색으로 쓴다 — night 문서에 닿는지 보고 이 목록을 고친다"
                    );
                }
            }
        }
    }
}

/// night 의 어두운 블록·슬라이드 규칙은 판 구조 요소에만 닿아야 한다. 문서의 같은 이름 컨테이너는 본문(.page-body) 안에 있고 판 구조 요소는 쪽의 직접
/// 자식이라, 구조 class 로 시작하는 조각은 모두 `:not(:where(.page-body *))` 로 가둔다. 꼴만 본다.
#[test]
fn night_structure_scoped() {
    let guarded = re(
        r"^(\.(slide-deco|slide-head|slide-foot|slide-panel)|\.page-body(\.k-(title|section|content)|:is\(\.k-title, \.k-section, \.k-content, \.k-single\)))(\.k-[a-z]+)?:not\(:where\(\.page-body \*\)\)([ :]|$)",
    );
    const NUMBERS: &str = ".page-body:not(.k-title, .k-section, .k-content, .k-single) :is(h2, h3) .header-section-number";
    let files = builtin();
    // night 자기 규칙만(Theme::css 는 classic 을 물려받은 것까지)
    let own = files.read(b"night/theme.css").unwrap_or_else(|_| panic!("night/theme.css"));
    let mut n = 0;
    for r in slide_css_rules(&themecss::strip_css_comments(own)).unwrap() {
        for p in slide_selector_pieces(r.prelude) {
            let p = std::str::from_utf8(p).unwrap();
            n += 1;
            assert!(guarded.is_match(p) || p == NUMBERS, "night: {p:?} — 판 구조 요소로 가두지 않은 조각");
        }
    }
    assert!(n >= 20, "night: 조각이 {n} 개뿐 — CSS 를 못 읽었을 수 있다");
    for (p, want) in [
        (".slide-panel:not(:where(.page-body *))", true),
        (".slide-panel", false),
        (".slide-head .x", false),
        (".slide-deco.k-section:not(:where(.page-body *))::after", true),
        (".page-body.k-content:not(:where(.page-body *)) :is(h2, h3)", true),
        (".page-body .ss-num", false),
        (".slide-panelx:not(:where(.page-body *))", false),
    ] {
        assert_eq!(guarded.is_match(p), want, "{p}");
    }
}

/// bold 의 머리글·바닥글(--muted)과 쪽 번호(--accent)는 흰 바탕 위, 맨 구역 장 바닥글·쪽 번호는 강조색 면 위 --accent-ink 다.
#[test]
fn bold_foot_contrast() {
    let vals = vals(&[("--accent-ink", "#ffffff"), ("--paper", "#ffffff")], theme("bold"));
    let mut c = Contrast::new("bold");
    for (fg, bg) in [("--muted", "--paper"), ("--accent", "--paper"), ("--accent-ink", "--accent")] {
        c.check(&vals, fg, bg, 4.5);
    }
    c.end();
    assert_has(
        "bold CSS",
        theme_css("bold"),
        &[
            ".page-header { color: var(--muted); }",
            ".page-footer { color: var(--muted); }",
            ".slide-foot { color: var(--muted); }",
            ".slide-deco.k-section.bare ~ .slide-foot, .slide-deco.k-section.bare ~ .slide-foot .sf-num { color: var(--accent-ink); }",
        ],
    );
}

/// 구역 장 바닥글은 바탕 위에 놓이고(강조색 띠는 바닥글 줄 위에서 끊긴다) 작은 글자 4.5:1 이상이다.
#[test]
fn classic_section_foot_contrast() {
    assert_has(
        "classic CSS",
        theme_css("classic"),
        &[
            ".slide-deco.k-section::before { top: 0; bottom: var(--slide-pad-bottom);",
            ".slide-deco.k-section::after { left: 24%; top: 0; bottom: var(--slide-pad-bottom);",
        ],
    );
    let mut c = Contrast::new("classic");
    c.check(&vals(&[("--paper", "#ffffff")], theme("classic")), "--muted", "--paper", 4.5);
    c.end();
}

/// 오른쪽 패널 장의 띠는 장식 상자를 따라 좁아진다 — 본문 left 가 그 몫을 빼지 않으면 3:1 에서 폭이 0 이하가 되어 구역 제목이 사라진다. 테마 CSS 는
/// @scope 안이라 쪽 요소를 고를 수 없어, 쪽 class 로 정하는 변수는 base.css 에 둔다.
#[test]
fn classic_section_panel_width() {
    let left =
        "left: calc(24% - (var(--slide-deco-x, 0%) + var(--slide-deco-right, 0%)) * 0.24 + var(--slide-section-gap, 60pt));";
    assert_has("classic CSS", theme_css("classic"), &[left]);
    assert_has(
        "base.css",
        base_raw(),
        &[
            ".page.slide.panel-right { --slide-deco-right: var(--panel-w); }",
            ".page.slide.split-3-1 { --panel-w: 75%; --slide-section-size: 22pt; --slide-section-gap: 24pt; }",
            ".page.slide.panel-left:is(.split-2-1, .split-3-1) { --slide-section-gap: calc(24pt + var(--slide-pad-x) - var(--panel-gap)); }",
            "word-break: keep-all; overflow-wrap: anywhere;",
        ],
    );
}

/// hyrule 슬라이드는 코드 바탕이 어둡다(theme.css 슬라이드 토큰 블록의 --code-bg) — 구문 색·파일명 띠·줄 강조·diff 바탕도 그 블록에서 어두운 바탕용
/// 값을 받는다. 선·막대(--code-title-line·--code-hl-bar)는 있는지만 본다.
#[test]
fn hyrule_slide_code_contrast() {
    let css = strip_css_comments(theme_css("hyrule"));
    let block = re(r"\n\.slide-head, \.slide-foot, \.page-body:is\(\.k-title[^{]*\{([^}]*)\}")
        .captures(&css)
        .expect("슬라이드 토큰 블록");
    let vals: Vals = re(r"(--[a-z0-9-]+):\s*(#[0-9a-fA-F]{6});")
        .captures_iter(&block[1])
        .map(|m| (m[1].to_owned(), m[2].to_owned()))
        .collect();
    let code = ["--ink", "--code-kw", "--code-str", "--code-com", "--code-num", "--code-fn", "--code-type", "--code-op"];
    let mut c = Contrast::new("hyrule 슬라이드");
    for fg in code {
        c.check(&vals, fg, "--code-bg", 4.5);
        c.check(&vals, fg, "--code-hl-bg", 4.5);
    }
    for (fg, bg) in
        [("--muted", "--code-bg"), ("--code-title-fg", "--code-bg"), ("--ink", "--code-diff-add"), ("--ink", "--code-diff-del")]
    {
        c.check(&vals, fg, bg, 4.5);
    }
    c.end();
    assert!(vals.contains_key("--code-title-line") && vals.contains_key("--code-hl-bar"));
}

// ---- actionshead_test.go ----

/// 할 일 표 머리(강조색 면) 안 인라인. 토큰은 할 일 표 머리에서만 값을 얻고(:root 나 다른 자리에 두면 본문·다른 표 머리로 샌다), 기존 규칙이 값이 없을
/// 때의 옛 값으로 떨어져야 어휘를 쓰지 않는 문서가 그대로다. 결재란 머리는 투명 바탕이라 뺀다.
#[test]
fn actions_head_inline_base_css() {
    let css = base();
    let head = re(r":where\(\.actions th:not\(\.approval th\)\) \{([^}]*)\}").captures(&css).expect("할 일 표 머리 규칙");
    assert_has(
        "할 일 표 머리 규칙",
        &head[1],
        &[
            "--link: currentColor",
            "--link-hover-ink: currentColor",
            "--link-hover-bg: transparent",
            "--link-hover-line: currentColor",
            "--mark-ink: var(--ink)",
            "--del-ink: currentColor",
            "--kbd-line: currentColor",
            "--head-code-bg: transparent",
            "--head-code-line: inset 0 0 0 0.75pt currentColor",
        ],
    );
    assert_has(
        "base.css",
        &css,
        &[
            ".page-body mark { background: var(--mark-bg, #fff1a8); color: var(--mark-ink, inherit);",
            "border: 0.75pt solid var(--kbd-line, var(--rule));",
            ".page-body del { color: var(--del-ink, var(--muted)); }",
            ".page-body th code { color: inherit; background: var(--head-code-bg, transparent); }",
            ".page-body th code { background: var(--head-code-bg, color-mix(in srgb, currentColor 16%, transparent)); }",
            ".page-body th pre code { background: none; }",
            ":where(.actions th:not(.approval th) code:not(pre code)) { box-shadow: var(--head-code-line); }",
            ".footnote-ref { font-size: 0.75em; vertical-align: var(--footnote-align, super);",
            ":where(.page-body th :is(kbd, mark)) { --footnote-align: baseline; }",
            ":where(.page-body th :is(kbd, mark) sup) { vertical-align: 0.3em; line-height: 0; }",
            ":where(.decisions li) { position: relative; padding-left: max(15pt, 1.35em);",
        ],
    );
    for tok in ["--mark-ink", "--del-ink", "--kbd-line", "--head-code-bg", "--head-code-line", "--footnote-align"] {
        assert_eq!(re(&format!(r"{tok}\s*:")).find_iter(&css).count(), 1, "{tok} 를 정하는 자리 — 머리 규칙 한 곳이어야 함");
    }
    // code 의 box-shadow 는 할 일 표 머리 규칙 한 곳만 선언한다 — 다른 자리에 선언이 생기면(none 이어도) 특이도로 회사 테마의 .page-body code
    // 장식을 지운다. 선택자 전체를 견준다 — 접두사만 보면 목록으로 다른 자리까지 넓힌 규칙을 놓친다
    let code = re(r"\bcode\b");
    let shadows: Vec<_> =
        css_rules(&css).into_iter().filter(|r| code.is_match(r.sel) && r.decls.contains("box-shadow")).map(|r| r.sel).collect();
    assert_eq!(shadows, [":where(.actions th:not(.approval th) code:not(pre code))"]);
}

/// base 가 맡은 자리의 임시 규칙이 새 테마에 되살아나지 않고, 진한 일반 표 머리는 바탕 테마가 맡으며, 그것을 물려받되 표 머리가 투명한 swiss 는 되돌린다.
#[test]
fn actions_head_theme_css() {
    // 주석과 허용한 되돌리기 선택자(swiss)만 지운 나머지에서 찾는다 — 그 한 줄이 있다고 파일 전체를 넘기면 옛 규칙이 되살아나도 모른다
    let actions_head = re(r"\.actions\b[^{},]*\bth\b");
    for name in ["swiss", "contrast", "editorial", "verdant"] {
        let css = strip_css_comments(theme_css(name)).replace(":where(.page-body th:not(.actions th))", "");
        assert_eq!(actions_head.find(&css).map(|m| m.as_str()), None, "{name}: base 가 맡은 규칙이 테마에 남음");
    }
    for name in ["contrast", "editorial", "verdant"] {
        assert_lacks(name, theme_css(name), &[".decisions li { padding-left: 1.4em"]);
    }
    assert_has("compact", theme_css("compact"), &["padding-left: max(15pt, 1.35em)"]);
    const HEAD: &str = ":where(.page-body th:not(.approval th)) { --link: currentColor;";
    for name in ["bold", "spine", "verdant"] {
        assert_has(name, theme_css(name), &[HEAD]);
    }
    // 같은 특이도(0)라 뒤에 와야 되돌린다
    let css = theme_css("swiss");
    let back = at(css, ":where(.page-body th:not(.actions th)) { --link: inherit;");
    assert!(css.find(HEAD).is_none_or(|head| head <= back), "swiss: bold 의 진한 표 머리 규칙을 그 뒤에서 되돌리지 않음");
}

/// 전 내장 테마의 할 일 표 머리 글자 / 면 대비. base 가 .actions 안에서 --table-head-* 를 --accent-ink·--accent 로 다시 정해, 이 값이 곧 머리
/// 글자·링크·각주·code·del·kbd 가 면 위에 놓이는 대비다.
#[test]
fn actions_head_contrast_every_builtin_theme() {
    let themes = all_themes();
    assert!(themes.len() >= 10, "내장 테마를 {} 개만 봄", themes.len());
    for th in themes {
        let vals = vals(&[("--accent", "#2b4a7e"), ("--accent-ink", "#ffffff")], th);
        // 값은 var() 가 아니라 색 그대로여야 한다
        assert!(vals["--accent"].starts_with('#') && vals["--accent-ink"].starts_with('#'), "{}", th.name);
        let mut c = Contrast::new(&th.name);
        c.check(&vals, "--accent-ink", "--accent", 4.5 - 0.005);
        c.end();
    }
}

// ---- headinglink_test.go ----

/// 쪽 본문 제목(h1~h6)과 슬라이드 제목 띠(.slide-title) 안 링크의 글자색은 제목 색을 물려받고, 밑줄 색은 글자색을 옅게 섞는다. 특이도는
/// `.page-body a` 와 같은 (0,1,1)이라 그 뒤에 있어야 base 의 --link 를 이긴다.
#[test]
fn heading_link_inherits_color() {
    let css = base();
    let rules = css_rules(&css);
    let find = |sel: &str, decl: &str| {
        let hit = rules.iter().find(|r| r.sel.split(',').any(|s| s.trim() == sel) && r.decls.contains(decl));
        hit.unwrap_or_else(|| panic!("base.css 에 {sel} {{ {decl} }} 가 없음")).at
    };
    // 선택자를 쉼표로 나누면 :where(h1, h2, …) 안도 갈라진다 — 통째로 찾는다
    let find_heading = |tail: &str, decl: &str| {
        let sel = format!(".page-body :where(h1, h2, h3, h4, h5, h6) a{tail}");
        let hit = rules.iter().find(|r| r.sel.contains(&sel) && r.decls.contains(decl));
        hit.unwrap_or_else(|| panic!("base.css 에 {sel} {{ {decl} }} 가 없음")).at
    };
    let link = find(".page-body a", "color: var(--link)");
    let head = find_heading(":where(:not(.footnote-ref))", "color: inherit");
    assert!(head > link, "제목 안 링크 규칙이 .page-body a 보다 앞에 있어 같은 특이도의 --link 에 진다");
    find(".slide-title a:where(:not(.footnote-ref))", "color: inherit");
    // .page-body 밖이라 본문 밑줄 규칙이 닿지 않는다
    find(".slide-title a:where([href]:not(.footnote-ref))", "text-decoration: underline");
    // 없으면 엔진 기본 링크 색이 된다
    find(".slide-title a:where(.footnote-ref)", "color: var(--link)");
    let mix = "color-mix(in srgb, currentColor 40%, transparent)";
    find_heading(":where([href]:not(.footnote-ref))", mix);
    find(".slide-title a:where([href]:not(.footnote-ref))", mix);
}

const LINK_CODE: &str = ".page-body a code { color: var(--ink); }";
const CODE: &str = ".page-body code {";

/// 본문 링크 안 인라인 코드는 본문 글자색이고, 제목 안 링크의 코드는 제목 색이다. 같은 특이도라 제목 규칙이 뒤에 있어야 이긴다.
#[test]
fn link_code_color() {
    let css = base();
    let head = at(&css, ".page-body :where(h1, h2, h3, h4, h5, h6) a code { color: inherit; }");
    assert!(head > at(&css, LINK_CODE), "제목 안 링크 코드 규칙이 본문 규칙보다 앞에 있어 --ink 에 진다");
}

/// 표 머리 안 인라인 코드는 머리 글자색을 따르고 상자는 그 글자색을 옅게 깐다 — 진한 머리에서 옅은 --code-bg 위 흰 글자가 되지 않게. 본문 링크 안 코드
/// 규칙보다 뒤에 있어야 머리 안 링크 코드도 따른다.
#[test]
fn table_head_code_color() {
    let css = base();
    let head = at(&css, ".page-body th code { color: inherit; background: var(--head-code-bg, transparent);");
    let mix = ".page-body th code { background: var(--head-code-bg, color-mix(in srgb, currentColor 16%, transparent)); }";
    assert_has("base.css", &css, &[mix]);
    assert!(head > at(&css, LINK_CODE), "표 머리 코드 규칙이 본문 링크 안 코드 규칙보다 앞에 있음");
    assert!(head > at(&css, CODE), "표 머리 코드 규칙이 인라인 코드 기본 규칙보다 앞에 있음");
}

/// 표지·장 슬라이드 큰 제목 안 인라인 코드도 제목 글자색을 따른다.
#[test]
fn display_title_code_color() {
    let css = base();
    let sel = ".page-body :is(.cover-title, .sc-title, .ss-title) code";
    let rule = at(&css, &format!("{sel} {{ color: inherit; background: transparent; }}"));
    assert_has("base.css", &css, &[&format!("{sel} {{ background: color-mix(in srgb, currentColor 16%, transparent); }}")]);
    assert!(rule > at(&css, CODE), "큰 제목 코드 규칙이 인라인 코드 기본 규칙보다 앞에 있음");
}

// ---- liststyle_test.go ----

/// base.css 의 사다리 토큰이 부르는 기호 꼴(@counter-style itda-…)은 모두 base.css 에 있고, 넘침 대체(fallback)도 있는 꼴이다. 단계 규칙은 개조식
/// 넷·공문 여덟이고 목차·각주의 목록은 빠진다.
#[test]
fn list_ladder_css() {
    let css = base_raw();
    let styles = re(r"@counter-style ((?:itda|hyve)-[a-z-]+) \{[^}]*\}");
    let mut defined: BTreeSet<&str> = styles.captures_iter(css).map(|m| m.get(1).unwrap().as_str()).collect();
    defined.insert("decimal");
    for m in re(r"(?:fallback|extends): *([a-z-]+);").captures_iter(css) {
        assert!(defined.contains(&m[1]), "기호 꼴 {} 가 base.css 에 없음", &m[1]);
    }
    for i in 1..=8 {
        let m = re(&format!("--list-ol-{i}: ([a-z-]+);")).captures(css).unwrap_or_else(|| panic!("--list-ol-{i} 가 없음"));
        assert!(defined.contains(&m[1]) && (&m[1] == "decimal" || m[1].starts_with("itda-")), "--list-ol-{i}: {}", &m[1]);
    }
    let rule = |kind: &str, l: &str, depth: usize| {
        let deeper = format!(" {l}").repeat(depth - 1);
        format!(
            ":where(body.list-{kind} .page-body {l}{deeper}:not(nav {l}, .footnotes {l})) {{ list-style-type: var(--list-{l}-"
        )
    };
    (1..=8).for_each(|i| assert_has("base.css", css, &[&rule("gongmun", "ol", i)]));
    (1..=4).for_each(|i| assert_has("base.css", css, &[&rule("gaejosik", "ul", i)]));
    // 가나다 차례는 행정업무운영 편람대로 가~하, 거~허 — 경고(mdoc)가 알아보는 차례와 같다
    let ganada = re(r"itda-ganada-dot \{ system: fixed; symbols: ([^;]+);").captures(css).expect("itda-ganada-dot");
    assert_eq!(ganada[1].replace(' ', ""), "가나다라마바사아자차카타파하거너더러머버서어저처커터퍼허");
}

/// 옛 이름 별칭: 사용자 테마가 토큰 값으로 쓰는 hyve-… 기호 꼴은 모두 같은 이름의 itda-… 를 그대로 잇는다(system: extends 하나뿐). 새 이름마다 옛 이름이
/// 있고, 거꾸로도 그렇다. 차트 움직임의 @keyframes 도 옛 이름이 새 이름과 같은 본문으로 남는다.
#[test]
fn legacy_name_aliases() {
    let css = base_raw();
    let new: BTreeSet<String> = re(r"@counter-style itda-([a-z-]+) \{").captures_iter(css).map(|m| m[1].to_owned()).collect();
    assert_eq!(new.len(), 7);
    let old: BTreeMap<String, String> = re(r"@counter-style hyve-([a-z-]+) \{([^}]*)\}")
        .captures_iter(css)
        .map(|m| (m[1].to_owned(), m[2].trim().to_owned()))
        .collect();
    let want: BTreeMap<_, _> = new.into_iter().map(|n| (n.clone(), format!("system: extends itda-{n};"))).collect();
    assert_eq!(old, want);
    // list-style: hyve-ganada-dot 를 쓰는 사용자 테마
    assert!(old.contains_key("ganada-dot"));

    let keyframes = |prefix: &str| -> BTreeMap<String, String> {
        let found = re(&format!(r"@keyframes {prefix}-([a-z-]+) (\{{.*\}})\n"));
        found.captures_iter(css).map(|m| (m[1].to_owned(), m[2].to_owned())).collect()
    };
    let new = keyframes("itda");
    assert!(!new.is_empty());
    assert_eq!(keyframes("hyve"), new);
    // 문서 층 자신은 새 이름만 쓴다(옛 이름은 별칭 정의에만)
    let used = re(r"(?:animation(?:-name)?|--list-ol-\d|fallback|extends)\s*:\s*[^;]*\bhyve-");
    assert_eq!(used.find(css).map(|m| m.as_str()), None, "base.css 가 옛 이름을 씀");
}

/// 선택자가 통째로 `:where(…)` 하나인가 — 여는 괄호의 짝이 선택자 끝이다.
fn whole_where(sel: &str) -> bool {
    if !sel.starts_with(":where(") {
        return false;
    }
    let mut depth = 0;
    for (i, c) in sel.bytes().enumerate() {
        depth += i32::from(c == b'(') - i32::from(c == b')');
        if c == b')' && depth == 0 {
            return i == sel.len() - 1;
        }
    }
    false
}

/// 괄호 밖 쉼표로 선택자 목록을 나눈다.
fn split_top_comma(sel: &str) -> Vec<&str> {
    let mut depth = 0;
    sel.split(|c| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        c == ',' && depth == 0
    })
    .collect()
}

#[test]
fn selector_helpers() {
    assert!(whole_where(":where(a, b:not(c))") && !whole_where(":where(a) b") && !whole_where("a:where(b)"));
    assert_eq!(split_top_comma("a:is(b, c), d"), ["a:is(b, c)", " d"]);
}

/// base.css 에서 쪽 본문 목록(ul·ol)의 기호 꼴·들여쓰기를 정하는 규칙은 모두 특이도 0 이다 — 단계 깊이(ol ol ol)가 특이도를 올리면 테마의 목록 규칙을
/// 깊은 단계에서 덮는다.
#[test]
fn list_rules_zero_specificity() {
    let css = re(r"@counter-style[^{]*\{[^}]*\}").replace_all(&base(), "").into_owned();
    let list = re(r"\b(ul|ol)\b");
    let decl = re(r"(^|[;\s])(list-style(-type)?|padding-left)\s*:");
    // 목록 항목(li)·각주·목차의 규칙은 대상이 아니다 — 목록 자신(ul·ol)이 끝인 선택자만
    let not = re(r":not\([^)]*\)");
    let other = re(r"\bli\b|footnotes|nav");
    let mut n = 0;
    for r in css_rules(&css) {
        if r.sel.contains(".page-body")
            && list.is_match(r.sel)
            && decl.is_match(r.decls)
            && !other.is_match(&not.replace_all(r.sel, ""))
        {
            n += 1;
            assert!(whole_where(r.sel), "목록 규칙의 특이도가 0 이 아님(선택자 전체를 :where 로): {}", r.sel);
        }
    }
    assert!(n >= 16, "목록 규칙 {n} 개만 찾음 — 시험의 선택자 판별이 틀렸을 수 있다");
}

// ---- vocab_test.go ----

/// base.css 에 표준 어휘 넷의 기본 모양이 있고, 그 규칙은 특이도 0 이다(::before·::after 만 붙을 수 있다) — 테마 CSS 가 언제나 이긴다. 색은 base.css 가 늘
/// 정의하는 토큰만 쓰고 색 값을 박지 않는다. 번호 목록 들여쓰기(.ol-d*)도 특이도 0 이라 넷의 규칙이 그보다 뒤에 있어야 한다.
#[test]
fn standard_vocab_base_css() {
    let css = base();
    let root = re(r":root\s*\{([^}]*)\}").captures(&css).expect(":root");
    let mut defined: BTreeSet<String> = re(r"(--[\w-]+)\s*:").captures_iter(&root[1]).map(|m| m[1].to_owned()).collect();
    // 할 일 표 머리 규칙이 th 에서 정하고 그 안 code 가 읽는 지역 변수
    defined.insert("--head-code-line".to_owned());
    let vocab = re(r"\.(decisions|actions|steps|result)\b");
    let pseudo = re("::(before|after)$");
    let color_lit = re(r"#[0-9a-fA-F]{3,8}\b|\brgba?\(|\bhsla?\(|\boklch\(");
    let var = re(r"var\((--[\w-]+)");
    let mut seen = BTreeSet::new();
    let mut first = None;
    for r in css_rules(&css).into_iter().filter(|r| vocab.is_match(r.sel)) {
        first.get_or_insert(r.at);
        for piece in split_top_comma(r.sel) {
            let piece = pseudo.replace_all(piece.trim(), "");
            assert!(whole_where(&piece), "어휘 규칙의 특이도가 0 이 아님(선택자 전체를 :where 로): {}", r.sel);
            seen.extend(vocab.captures_iter(&piece).map(|m| m[1].to_owned()));
        }
        assert!(!color_lit.is_match(r.decls), "어휘 규칙에 박힌 색 값: {} {{ {} }}", r.sel, r.decls.trim());
        for v in var.captures_iter(r.decls) {
            assert!(defined.contains(&v[1]), "어휘 규칙이 base.css :root 에 없는 토큰 {} 를 씀: {}", &v[1], r.sel);
        }
    }
    assert_eq!(seen.iter().map(String::as_str).collect::<Vec<_>>(), ["actions", "decisions", "result", "steps"]);
    assert!(css.rfind("ol.ol-d9") < first, "어휘 규칙이 번호 목록 들여쓰기 규칙보다 앞에 있음");
    // 단계 모양은 :::steps 바로 아래 번호 목록에만 건다 — 하위 목록에 걸면 기호 사다리·들여쓰기를 잃는다
    let deep = re(r"\.steps\s+ol|\.steps\s*>\s*ol[^{,]*\bol\b");
    assert_eq!(deep.find(&css).map(|m| m.as_str()), None, "steps 규칙이 직계가 아님");
    // 쪽 나눔 뒷조각은 번호 원을 다시 그리지 않고, 슬라이드에서는 번호 원이 본문 글자를 따르고, 할 일 표는 머리 칸 색을 토큰으로 바꾼다
    assert_has(
        "base.css",
        &css,
        &[
            ":where(.steps > ol > li.cont)::before { content: none; }",
            ":where(.page.slide .steps > ol > li)::before {",
            ":where(.actions) { --table-head-bg: var(--accent);",
        ],
    );
}

// ---- theme_test.go ----

/// CSS `content` 의 문자열 값들을 CSS 처럼 이어 붙인 것("PRO" "POSAL" → PROPOSAL).
fn content_texts(css: &str) -> Vec<String> {
    let part = re(r#""([^"]*)"|'([^']*)'"#);
    let join = |v: &str| part.captures_iter(v).map(|m| m.get(1).or(m.get(2)).unwrap().as_str().to_owned()).collect();
    re(r#"content\s*:\s*((?:(?:"[^"]*"|'[^']*')\s*)+)"#).captures_iter(css).map(|m| join(&m[1])).collect()
}

#[test]
fn content_str_forms() {
    for css in [r#"content: "PROPOSAL""#, "content:'PROPOSAL'", r#"content : "PRO" "POSAL""#] {
        assert_eq!(content_texts(css), ["PROPOSAL"], "{css}");
    }
}

/// 테마는 문서의 종류가 아니라 모양이다. 내장 테마는 문서 종류를 나타내는 장식 글자(자기 이름·제목·별칭, 「회의록」 같은 종류 낱말)를 CSS content 나
/// 머리글·바닥글의 고정 글자로 찍지 않는다. 구조 글자(「제 n 장」·「결과」)와 meta 이름표는 대상이 아니다.
#[test]
fn builtin_themes_no_purpose_text() {
    let placeholder = re(r"\{[^}]*\}");
    for th in all_themes() {
        let kinds = [
            "report",
            "proposal",
            "official",
            "minutes",
            "manual",
            "보고서",
            "제안서",
            "공문",
            "기안",
            "회의록",
            "매뉴얼",
            "절차서",
        ];
        let own = [&th.name, &th.title].into_iter().chain(th.aliases.iter().flatten()).map(String::as_str);
        let words: Vec<_> = own.chain(kinds).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
        let mut texts = content_texts(&strip_css_comments(theme_css(&th.name)));
        texts.extend(th.header.iter().chain(&th.footer).map(|slot| placeholder.replace_all(slot, "").into_owned()));
        for txt in texts {
            let low = txt.to_lowercase();
            let bad = words.iter().find(|w| low.contains(*w));
            assert_eq!(bad, None, "{}: 테마 이름·별칭이 고정 글자 {:?} 에 있음", th.name, txt.trim());
        }
    }
}

/// 문서 CSS 는 OpenType 숫자 기능(tnum 등)을 쓰지 않는다 — WKWebView PDF 에서 그 숫자 글리프가 유니코드 대응 없이 들어가 표의 숫자를 복사·검색할 수 없었다.
#[test]
fn no_numeric_font_features() {
    let bad = ["tabular-nums", "oldstyle-nums", "lining-nums", "font-feature-settings"];
    assert_lacks("base.css", &base(), &bad);
    for th in all_themes() {
        let sheet = String::from_utf8(th.style_sheet(CssMode::default())).unwrap();
        assert_lacks(&th.name, &strip_css_comments(&sheet), &bad);
    }
}

/// base.css 가 `var()` 로 쓰지만 `:root` 에 기본값을 두지 않는 이름.
const LOCAL_TOKENS: &[&str] = &[
    // 규칙 안의 지역 변수(알림 색·차트 항목 차례·분할 그림 패널 폭과 틈)
    "--c",
    "--d",
    "--panel-w",
    "--panel-gap",
    // 화면(쪽 나눔기·슬라이드 나눔기·zoomer)이 재어 거는 값
    "--img-max-h",
    "--slide-head-h",
    "--body-h",
    "--tz-left",
    "--tz-top",
    "--tz-width",
    "--tz-height",
    // slides.js·pager.js 가 그 장·그 코드 블록에만 거는 배율. 읽는 쪽이 대체값을 갖는다 — 기본값을 :root 에 두면 대체값이 쓰이지 않는다
    "--slide-body-scale",
    "--code-scale",
    // 표 머리 규칙 안에서만 값을 얻고 읽는 쪽이 대체값을 갖는 지역 변수
    "--mark-ink",
    "--del-ink",
    "--kbd-line",
    "--head-code-bg",
    "--head-code-line",
    "--footnote-align",
    // mdoc 이 그림마다 정한 변만 거는 그림 여백. 읽는 쪽이 대체값(테마 여백)을 갖는다
    "--fig-mt",
    "--fig-mr",
    "--fig-mb",
    "--fig-ml",
    "--fig-pt",
    "--fig-pr",
    "--fig-pb",
    "--fig-pl",
];

/// 안내서(spec/themes.md)의 토큰 표는 base.css 의 :root 와 같다 — 이름·기본값 모두. base.css 가 var() 로 쓰는 토큰은 모두 :root 에 기본값이 있다.
#[test]
fn token_table_matches_base_css() {
    let css = base();
    let root = re(r"(?s):root\s*\{(.*?)\n\}").captures(&css).expect(":root");
    let code: Vals =
        re(r"(--[a-z0-9-]+)\s*:\s*([^;]+);").captures_iter(&root[1]).map(|m| (m[1].to_owned(), m[2].trim().to_owned())).collect();
    for m in re(r"var\((--[a-z0-9-]+)").captures_iter(&css) {
        assert!(code.contains_key(&m[1]) || LOCAL_TOKENS.contains(&&m[1]), "base.css 가 쓰는 {} 에 기본값이 없음", &m[1]);
    }
    let row = re(r"^\| `(--[a-z0-9-]+)` \| [^|]+ \| `(.*)` \|$");
    let guide = read("spec/themes.md");
    let doc: Vals = marked(&guide, "tokens")
        .split('\n')
        .filter_map(|l| row.captures(l))
        .map(|m| (m[1].to_owned(), m[2].to_owned()))
        .collect();
    assert!(doc.len() >= 60, "표의 토큰이 {} 개뿐", doc.len());
    let diff: Vec<_> = code
        .keys()
        .chain(doc.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|k| code.get(*k) != doc.get(*k))
        .map(|k| format!("{k}: 안내서 {:?} ≠ base.css {:?}", doc.get(k), code.get(k)))
        .collect();
    assert!(diff.is_empty(), "{diff:#?}");
}
