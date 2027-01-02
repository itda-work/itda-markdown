//! 입구 안내서(`spec/markdown.md`)·발표 안내서(`spec/slides.md`)·프로파일(`spec/profile.md`).
//! 경고 코드 표는 `src/mdoc.rs`(warn_codes_match_guide), 심각도 표는 `tests/schema.rs` 가 본다.

use std::collections::BTreeSet;

use mdoc::schema::schema_names;
use mdoc::{CONTAINER_NAMES, EXPOSED_NOTICE, Options, WARN_SPEAKER_EXPOSED, WARN_UNKNOWN_CONTAINER};
use testkit::{cut, marked, re};

use crate::{assert_names, backticked, render, render_with, spec};

const GUIDES: [&str; 2] = ["markdown.md", "slides.md"];

/// 표의 첫 칸 `` `이름` `` 들.
fn names<'a>(guide: &'a str, mark: &str) -> Vec<&'a str> {
    let row = re(r"(?m)^\| `([^`]+)` \|");
    row.captures_iter(marked(guide, mark)).map(|m| m.get(1).unwrap().as_str()).collect()
}

/// 스키마 표가 파서와 같은 것은 `tests/schema.rs` 가 본다.
#[test]
fn frontmatter_keys() {
    assert_names("frontmatter 키", &names(&spec("markdown.md"), "fm-keys"), schema_names(""));
}

/// slides 키 표: 첫 칸 키, 둘째 칸 별칭.
#[test]
fn slides_keys() {
    let guide = spec("slides.md");
    let row = re(r"(?m)^\| `([^`]+)` \| ([^|]+) \|");
    let mut doc = Vec::new();
    for m in row.captures_iter(marked(&guide, "slides-keys")) {
        doc.push(m.get(1).unwrap().as_str());
        doc.extend(backticked(m.get(2).unwrap().as_str()));
    }
    assert_names("slides 키·별칭", &doc, schema_names("slides"));
}

/// 알림 표의 제목 두 가지가 그린 제목과 같다. 편집기의 자동 완성 후보가 이 표에서 나온다.
#[test]
fn alerts() {
    let guide = spec("markdown.md");
    let row = re(r"(?m)^\| `([A-Z]+)` \| ([^|]+) \| ([^|]+) \|");
    let mut doc = Vec::new();
    for m in row.captures_iter(marked(&guide, "alerts")) {
        let name = m.get(1).unwrap().as_str();
        doc.push(name);
        for (lang, title) in [("ko", m[2].trim()), ("en", m[3].trim())] {
            let html = render(&format!("---\nlang: {lang}\n---\n\n> [!{name}]\n> 글\n")).html;
            let text = re("<[^>]*>").replace_all(&html, "\n").into_owned();
            assert_eq!(text.lines().find(|l| !l.is_empty()), Some(title), "{name} {lang}\n{html}");
            assert!(!text.contains("[!"), "{name} 를 알림 표시로 읽지 않음\n{html}");
        }
    }
    // 제목 표는 크레이트 밖에 나오지 않아 소스에서 이름만 읽는다
    let src = testkit::read("crates/mdoc/src/render.rs");
    let titles = cut(&src, "const ALERT_TITLES", "\n];");
    let code: Vec<_> = re(r#"\("([a-z]+)","#).captures_iter(titles).map(|m| m[1].to_uppercase()).collect();
    assert_names("알림", &doc, code.iter().map(String::as_str));
}

/// ```` ```markdown ```` 예제는 모두 경고 없이 그려진다. 바로 앞 줄에 `<!-- md-example warn="a|b" -->` 가 있으면 그 경고 코드들만 난다.
#[test]
fn examples() {
    let warn = re(r#"^<!-- md-example warn="([^"]+)" -->$"#);
    let entry = spec("markdown.md");
    let known = names(&entry, "warn-codes");
    let mut total = 0;
    for name in GUIDES {
        let guide = spec(name);
        let lines: Vec<_> = guide.split('\n').collect();
        let (mut i, mut marks) = (0, 0);
        while i < lines.len() {
            let start = i;
            i += 1;
            let Some(fence @ ("```" | "````")) = lines[start].strip_suffix("markdown") else { continue };
            let len = lines[i..].iter().position(|l| *l == fence).unwrap_or_else(|| panic!("{name}:{i} 예제가 닫히지 않음"));
            let src = lines[i..i + len].join("\n") + "\n";
            i += len + 1;
            total += 1;
            let mark = start.checked_sub(1).and_then(|k| warn.captures(lines[k]));
            marks += usize::from(mark.is_some());
            let want: BTreeSet<_> = mark.iter().flat_map(|m| m.get(1).unwrap().as_str().split('|')).collect();
            assert!(want.iter().all(|c| known.contains(c)), "{name}:{} 경고 코드가 아닌 것이 있음 {want:?}", start + 1);
            let r = render(&src);
            assert_eq!(r.codes(), want, "{name}:{} {:?}\n{src}", start + 1, r.warnings);
        }
        assert_eq!(marks, guide.matches("<!-- md-example").count(), "{name}: 바로 뒤에 예제가 없는 표지가 있음");
    }
    assert!(total >= 15, "예제가 {total} 개뿐");
}

/// 줄 머리 펜스로 연 코드 블록을 뺀 글.
fn without_fences(md: &str) -> String {
    let mut out = String::new();
    let mut fence = "";
    for line in md.split('\n') {
        let t = line.trim_matches(' ');
        if !fence.is_empty() {
            if t.len() >= fence.len() && t.trim_start_matches(&fence[..1]).trim().is_empty() {
                fence = "";
            }
        } else if t.starts_with("```") || t.starts_with("~~~") {
            fence = &t[..t.len() - t.trim_start_matches(&t[..1]).len()];
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// GitHub 이 제목에 붙이는 조각 이름들(소문자, 글자·숫자·`_`·`-` 만 남기고 빈칸은 `-`).
pub fn slugs(md: &str) -> BTreeSet<String> {
    let body = without_fences(md);
    let heading = |l: &str| Some(l.strip_prefix('#')?.trim_start_matches('#').strip_prefix(' ')?.trim().to_lowercase());
    let slug = |h: String| h.chars().filter(|c| c.is_alphanumeric() || " _-".contains(*c)).collect::<String>().replace(' ', "-");
    body.lines().filter_map(heading).map(slug).collect()
}

/// 상대 링크는 파일이 있고 제목 조각이 맞다. 입구에서 주제별 안내서 모두로 가는 길이 있다.
#[test]
fn links() {
    let link = re(r"\[[^\]]*\]\(([^)\s]+)\)");
    for name in GUIDES {
        let guide = spec(name);
        let mut prose = guide.clone();
        for code in ["(?s)````.*?````", "(?s)```.*?```", "`[^`\n]*`"] {
            prose = re(code).replace_all(&prose, "").into_owned();
        }
        for m in link.captures_iter(&prose) {
            let target = &m[1];
            if target.contains("://") || target.starts_with("mailto:") {
                continue;
            }
            let (path, frag) = target.split_once('#').unwrap_or((target, ""));
            let bytes = if path.is_empty() {
                guide.clone().into_bytes()
            } else {
                let file = testkit::repo("spec").join(path);
                std::fs::read(file).unwrap_or_else(|e| panic!("{name} 의 링크 {target}: {e}"))
            };
            let found = frag.is_empty() || slugs(&String::from_utf8_lossy(&bytes)).contains(frag);
            assert!(found, "{name} 의 링크 {target}: 그 제목이 없음");
        }
    }
    for m in re(r"\]\((?:spec/)?((?:markdown|slides)\.md)#([^)\s]+)\)").captures_iter(&testkit::read("README.md")) {
        assert!(slugs(&spec(&m[1])).contains(&m[2]), "README.md 의 링크 {}#{}: 그 제목이 없음", &m[1], &m[2]);
    }
    let entry = spec("markdown.md");
    for f in ["charts.md", "math.md", "diagrams.md", "slides.md", "themes.md"] {
        assert!(entry.contains(&format!("({f})")), "입구 안내서에 {f} 링크가 없음");
    }
}

/// 발표 안내서가 발표자 노트의 오타로 드는 이름은 본문을 닫고, 닫지 않는다고 드는 이름은 unknown-container 만 난다. 닫는 쪽에는 한 글자가 ASCII 가
/// 아닌 이름이 있다.
#[test]
fn speaker_typos() {
    let guide = spec("slides.md");
    let foreign = |n: &str| {
        let (a, b) = (n.strip_suffix("peaker"), n.strip_prefix("speak").and_then(|r| r.strip_suffix('r')));
        let one = |s: Option<&str>| s.is_some_and(|s| s.chars().count() == 1 && !s.is_ascii());
        one(a) || one(b)
    };
    let opts = Options { container_names: Some(CONTAINER_NAMES.map(str::to_owned).to_vec()), ..Options::default() };
    for (head, held) in [("- **이름을 잘못 적은 노트도 ", true), ("  - 그보다 더 다르게 적은 이름", false)] {
        let line = guide.lines().find(|l| l.starts_with(head)).unwrap_or_else(|| panic!("{head:?} 로 시작하는 줄이 없음"));
        let names: Vec<_> = backticked(line).into_iter().filter_map(|c| c.strip_prefix(":::")).collect();
        assert!(names.len() >= 2, "예가 모자람: {line}");
        for n in &names {
            let r = render_with(&format!(":::{n}\n글\n:::\n"), &opts);
            assert_eq!(r.html == format!("<p class=\"raw-withheld\">{EXPOSED_NOTICE}</p>\n"), held, "{n}: 본문\n{}", r.html);
            let codes: Vec<_> = r.warnings.iter().map(|w| w.1).collect();
            assert_eq!(codes, [if held { WARN_SPEAKER_EXPOSED } else { WARN_UNKNOWN_CONTAINER }], "{n}");
        }
        assert!(!held || names.iter().any(|n| foreign(n)), "ASCII 아닌 글자 하나만 다른 이름이 없음: {line}");
    }
}

/// 이미지 설명 안에 든 이미지의 설명도 `alt` 에 든다(예제 574 — `figure` 차이가 남아 아래 시험은 이것을 보지 못한다). 안쪽이 있으면 Deckset 지시
/// 낱말도 그냥 글이다.
#[test]
fn nested_image_alt() {
    for (src, want) in [
        ("![foo ![bar](/url)](/url2)", "foo bar"),
        ("![left ![x](b.png)](a.png)", "left x"),
        ("![![left](b.png)](a.png)", "left"),
        ("![left](a.png)", ""),
    ] {
        let html = render(src).html;
        assert!(html.contains(&format!("alt=\"{want}\"")), "{src}: {html}");
    }
}

/// 언어 이름의 엔티티를 풀되 class 를 둘로 가르지 않고, 기호를 떼면 아는 언어인 이름은 그 언어다.
#[test]
fn fence_language() {
    for (info, class, color) in [
        ("f&ouml;&ouml;", "language-föö", false),
        ("a&#32;b&#10;c", "language-abc", false),
        ("{python}", "language-python", true),
        ("{diff},", "language-diff", false),
        ("{patch}", "language-patch", false),
        ("파이썬", "language-파이썬", false),
        ("a&quot;&lt;", "language-a&quot;&lt;", false),
    ] {
        let html = render(&format!("```{info}\nx = 1\n```\n")).html;
        assert!(html.contains(&format!("<code class=\"{class}\">")) && html.contains("class=\"hl-") == color, "{info}: {html}");
    }
}

/// 영문 이름이 없는 언어 자리는 파일명으로 짐작하고, 짐작하지 못하면 적은 이름을 쓴다.
#[test]
fn fence_language_from_title() {
    for (info, class) in [
        ("파이썬:main.py", "python"),
        ("코드 title=\"main.py\"", "python"),
        ("코드 title=\"메모\"", "코드"),
        ("go:main.py", "go"),
    ] {
        let html = render(&format!("```{info}\nx = 1\n```\n")).html;
        assert!(html.contains(&format!("<code class=\"language-{class}\">")), "{info}: {html}");
    }
}

/// CommonMark 예제와 다른 곳을 적은 표(3.3)와 본문의 수가 렌더 결과와 같다. 견주기 전에 빼는 것도 그 절에 적혀 있다.
#[test]
fn commonmark_differences() {
    let guide = spec("profile.md");
    let mut want = BTreeSet::new();
    for line in marked(&guide, "profile-commonmark").trim().lines().skip(2) {
        let cells: Vec<_> = line.trim_matches('|').split('|').collect();
        assert_eq!(cells.len(), 3, "칸이 셋이 아님: {line}");
        for part in cells[2].split(',').map(str::trim) {
            let (lo, hi) = part.split_once('–').unwrap_or((part, part));
            for n in lo.parse::<u64>().unwrap()..=hi.parse().unwrap() {
                assert!(want.insert(n), "예제 {n} 가 표에 두 번 있음");
            }
        }
    }
    let drop = [
        (r#" data-(line|table-line|words)="[^"]*""#, ""),
        (r#"(<h[1-6]) id="[^"]*""#, "$1"),
        (" />", ">"),
        (r#"<span class="hl-[^"]*">|</span>"#, ""),
        (r">\s+<", "><"),
    ]
    .map(|(from, to)| (re(from), to));
    let norm = |h: &str| drop.iter().fold(h.to_owned(), |h, (from, to)| from.replace_all(&h, *to).into_owned()).trim().to_owned();
    let raw = testkit::read("crates/goldmark/testdata/spec.json");
    let examples: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap();
    let differs =
        |e: &&serde_json::Value| norm(&render(e["markdown"].as_str().unwrap()).html) != norm(e["html"].as_str().unwrap());
    let got: BTreeSet<_> = examples.iter().filter(differs).map(|e| e["example"].as_u64().unwrap()).collect();
    assert_eq!(want, got, "왼쪽이 명세, 오른쪽이 결과가 다른 예제");
    let (all, bad) = (examples.len(), got.len());
    for s in [format!("예제 {all}개"), format!("{}개는 결과가 같고", all - bad), format!("다른 {bad}개")] {
        assert!(guide.contains(&s), "profile.md 3.3 에 {s:?} 가 없음");
    }
}
