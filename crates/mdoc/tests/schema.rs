//! 스키마 표·심각도·오타 짐작·목록 기호 — Go 의 `schema_test.go`·`severity_test.go`·`typo_test.go`·`liststyle_test.go` 를 옮긴 것.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{Rendered, fm, front, render, render_fm};
use mdoc::meta::Meta;
use mdoc::metavalues::{meta_values, resolve_frontmatter};
use mdoc::schema::{FRONTMATTER_SCHEMA, MetaKey, schema_names};
use mdoc::severity::{SEVERITY_ERROR, SEVERITY_INFO, SEVERITY_WARNING, severity_of};
use mdoc::shared::{WARN_FRONTMATTER_TYPO, WARN_FRONTMATTER_VALUE, Warning};
use mdoc::typo::osa_distance;

/// `meta.rs` 의 함수 `name` 안 `match key {` 의 갈래에 적힌 글자들. 서식(rustfmt)이 갈래를 `match` 보다 한 단 들여 쓰는 것에 기댄다.
fn arm_keys(name: &str) -> BTreeSet<&'static str> {
    let src = include_str!("../src/meta.rs");
    let body = src.split_once(&format!("fn {name}(")).expect("함수").1;
    let (head, arms) = body.split_once("match key {\n").expect("match key");
    let indent = head.rsplit('\n').next().unwrap().len();
    let (end, arm) = (format!("{}}}", " ".repeat(indent)), format!("{}\"", " ".repeat(indent + 4)));
    let mut out = BTreeSet::new();
    for line in arms.lines().take_while(|l| !l.starts_with(&end)).filter(|l| l.starts_with(&arm)) {
        out.extend(line.split_once(" =>").expect("갈래").0.split('"').skip(1).step_by(2));
    }
    assert!(!out.is_empty(), "{name} 에서 키를 찾지 못함");
    out
}

// 스키마 표와 파서가 어긋나지 않는다. 갈래를 하나 더하거나 별칭을 지우면 실패한다.
#[test]
fn schema_matches_parser() {
    for (group, name) in [("", "fill"), ("slides", "parse_slides"), ("code", "parse_code")] {
        assert_eq!(schema_names(group).into_iter().collect::<BTreeSet<_>>(), arm_keys(name), "스키마 {group:?}");
    }
}

// 최상위 키에는 별칭이 없다. 키·별칭은 서로 겹치지 않는다.
#[test]
fn schema_names_unique() {
    let mut seen = BTreeSet::new();
    for k in &FRONTMATTER_SCHEMA {
        assert!(!k.group.is_empty() || k.aliases.is_empty(), "최상위 키 {} 에 별칭", k.key);
        for n in [&k.key].into_iter().chain(k.aliases) {
            assert!(seen.insert(*n), "키 {n} 가 겹침");
        }
    }
}

#[test]
fn schema_aliases_parse() {
    let r = front("slides:\n  aspect: \"4:3\"\n  slide-level: 2\n  font_scale: 1.1\ncode:\n  line_numbers: false");
    assert_eq!((r.ratio(), r.meta.slides.as_ref().unwrap().level, r.font_scale()), ("4:3", 2, 1.1));
    assert_eq!(r.line_numbers(), Some(false));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

// 화면용 칸(input·values·min·max·per_doc)이 서로 맞는다.
#[test]
fn schema_input_fields() {
    for k in &FRONTMATTER_SCHEMA {
        assert!(k.input.is_empty() || !k.kind.is_empty(), "{}: input 이 있는데 kind 가 비었다", k.key);
        assert!(["", "text", "bool", "int", "number", "enum", "theme", "list-style"].contains(&k.input), "{}", k.key);
        // theme 후보는 화면이 테마 목록으로 채우므로 표에 없다
        assert_eq!(!k.values.is_empty(), matches!(k.input, "enum" | "list-style"), "{}: values", k.key);
        if matches!(k.input, "int" | "number") {
            assert!(k.min > 0.0 && k.max > k.min, "{}: {}~{}", k.key, k.min, k.max);
        } else {
            assert_eq!((k.min, k.max), (0.0, 0.0), "{}", k.key);
        }
    }
    let per_doc: Vec<&str> = FRONTMATTER_SCHEMA.iter().filter(|k| k.per_doc).map(|k| k.key).collect();
    assert_eq!(per_doc, ["title", "subtitle", "date", "doc-no", "version"]);
}

/// 키 경로("slides.font-scale")의 표 항목.
fn schema_by_path(path: &str) -> &'static MetaKey {
    let (group, key) = path.split_once('.').unwrap_or(("", path));
    FRONTMATTER_SCHEMA.iter().find(|k| k.group == group && k.key == key).expect("스키마에 없는 경로")
}

fn front_path(path: &str, v: &str) -> Rendered {
    front(&match path.split_once('.') {
        Some((group, key)) => format!("{group}:\n  {key}: {v}"),
        None => format!("{path}: {v}"),
    })
}

// 후보(values)는 파서가 받는 표기다 — 넣으면 그 값이 Meta 에 들고 경고가 없다. papersize a4 는 기본값이라 meta_values 에서 빠진다.
#[test]
fn schema_values_parse() {
    for path in ["papersize", "list-style", "slides.ratio", "slides.transition"] {
        for &v in schema_by_path(path).values {
            let yaml = match path {
                "slides.ratio" => format!("\"{v}\""),
                "list-style" if v.contains(' ') => format!("[{}]", v.replace(' ', ", ")),
                _ => v.to_owned(),
            };
            let r = front_path(path, &yaml);
            assert!(r.warnings.is_empty(), "{path} = {v}: {:?}", r.warnings);
            let want = if v == "a4" { None } else { Some(v) };
            assert_eq!(meta_values(&r.meta).get(path).map(String::as_str), want, "{path}");
        }
    }
}

// min·max 는 파서가 받는 경계와 같다.
#[test]
fn schema_min_max_match_parser() {
    for path in ["toc-depth", "slides.level", "slides.font-scale"] {
        let k = schema_by_path(path);
        let step = if k.input == "int" { 1.0 } else { 0.1 };
        for (v, ok) in [(k.min, true), (k.max, true), (k.min - step, false), (k.max + step, false)] {
            let r = front_path(path, &v.to_string());
            assert_eq!(r.warnings.is_empty(), ok, "{path} = {v}: {:?}", r.warnings);
        }
    }
}

// ---- 심각도

/// 안내서(`spec/markdown.md`)의 표시 구간에 든 표의 줄들(머리 두 줄 뺌) — 칸마다의 글.
fn guide_table(name: &str) -> Vec<Vec<&'static str>> {
    let doc = include_str!("../../../spec/markdown.md");
    let body = doc.split_once(&format!("<!-- {name}:begin -->\n")).expect("표시").1;
    let body = body.split_once(&format!("<!-- {name}:end -->")).expect("표시").0;
    body.lines().skip(2).map(|l| l.trim_matches('|').split('|').map(str::trim).collect()).collect()
}

fn ticked(s: &'static str) -> impl Iterator<Item = &'static str> {
    s.split('`').skip(1).step_by(2)
}

// 심각도는 안내서의 표와 같고, 거기 없는 코드는 이 크레이트가 모르는 것까지 warning 이다.
#[test]
fn severities_match_guide() {
    let mut doc = BTreeMap::new();
    let mut levels = Vec::new();
    for row in guide_table("severities") {
        let level = ticked(row[0]).next().unwrap();
        levels.push(level);
        assert_eq!(level == SEVERITY_WARNING, ticked(row[2]).next().is_none(), "{level} 의 코드 칸");
        doc.extend(ticked(row[2]).map(|c| (c, level)));
    }
    assert_eq!(levels, [SEVERITY_ERROR, SEVERITY_WARNING, SEVERITY_INFO]);
    let codes: Vec<&str> = guide_table("warn-codes").iter().map(|row| ticked(row[0]).next().unwrap()).collect();
    assert!(codes.len() > 20, "{codes:?}");
    assert!(doc.keys().all(|c| codes.contains(c)));
    for code in codes.into_iter().chain(["unknown-theme", "호스트가-더한-코드", ""]) {
        assert_eq!(severity_of(code), *doc.get(code).unwrap_or(&SEVERITY_WARNING), "{code}");
    }
}

#[test]
fn resolved_warnings_carry_severity() {
    let (_, _, ws) = resolve_frontmatter("---\ntoc-depth: 9\n---\n\n글\n".as_bytes(), &[]);
    assert_eq!(ws.iter().map(|w| w.severity).collect::<Vec<_>>(), [SEVERITY_WARNING]);
}

// ---- 오타

fn typos(r: &Rendered) -> Vec<&Warning> {
    r.warnings.iter().filter(|w| w.code == WARN_FRONTMATTER_TYPO).collect()
}

// 경고 하나를 더할 뿐, 값은 extra 에 남고 나머지는 아는 키와 먼 모르는 키를 쓴 것과 같다.
#[test]
fn typo_top_level_slide() {
    let r = front("title: 발표\nslide: true");
    let want = Warning {
        line: 3,
        code: WARN_FRONTMATTER_TYPO,
        message: "frontmatter slide 는 모르는 키 — slides 의 오타?".to_owned(),
        key: "slide".to_owned(),
        ..Warning::default()
    };
    assert_eq!(r.warnings, [want]);
    assert_eq!(r.field("slide").value, "true");
    let base = front("title: 발표\nqqqqq: true");
    assert!(base.warnings.is_empty(), "{:?}", base.warnings);
    assert_eq!(Meta { extra: Vec::new(), ..r.meta }, Meta { extra: Vec::new(), ..base.meta });
    assert_eq!(r.body, base.body);
}

#[test]
fn typo_top_level_table() {
    for (key, want) in [
        ("slide", "slides"),
        ("toc_depth", "toc-depth"),
        ("Toc_Depth", "toc-depth"),
        ("Number-Sections", "number-sections"),
        ("numbersections", "number-sections"),
        ("papersiz", "papersize"),
        ("subtitel", "subtitle"), // 인접 전치
        ("TOC", "toc"),           // 길이 3 — 정규화 일치만
        ("covers", "cover"),      // 테마 자유 키라도 가까우면 경고(동작은 같다)
        ("data", "date"),
        ("Doc_No", "doc-no"),
        ("수신", ""),
        ("참조", ""),
        ("시행일", ""),
        ("foo", ""),
        ("tic", ""), // 길이 3 — toc 와 거리 1 이어도 경고 없음
        ("tit", ""),
        ("organisation-unit", ""),
        ("background", ""),
        ("custom", ""),
        ("slidez-x", ""),
        ("titl", "title"),
        ("versoin", "version"),
        ("Title", "title"),
        ("title2", "title"),
        ("authors", "author"),
        ("1", ""),
        ("true", ""),
    ] {
        let r = front(&format!("{key}: x"));
        let got: Vec<_> = typos(&r).iter().map(|w| (w.line, &w.key[..], w.message.clone())).collect();
        if want.is_empty() {
            assert!(got.is_empty(), "{key}: {got:?}");
        } else {
            assert_eq!(got, [(2, key, format!("frontmatter {key} 는 모르는 키 — {want} 의 오타?"))]);
        }
    }
}

// 빈 키·스칼라 아닌 키는 견주지 않는다.
#[test]
fn typo_odd_keys() {
    for text in ["\"\": x", "? [a]\n: x", "? {title: a}\n: x"] {
        assert!(typos(&front(text)).is_empty(), "{text}");
    }
}

// 아는 키가 같은 머리말에 함께 있어도 경고한다.
#[test]
fn typo_with_known_key_present() {
    let r = front("slides: true\nslide: true");
    assert_eq!(typos(&r).iter().map(|w| w.line).collect::<Vec<_>>(), [3]);
    assert!(r.meta.slides.is_some());
}

// 묶음 안 모르는 키는 코드·줄·키가 그대로고 문구 끝에 짐작을 덧붙인다.
#[test]
fn typo_group_hint() {
    let slides = "ratio·level·transition·incremental·font-scale·text-size";
    for (text, key, known) in [
        ("slides:\n  ratoi: \"4:3\"", "slides.ratoi", format!("{slides} — ratio 의 오타?")),
        ("slides:\n  fontscal: 1.1", "slides.fontscal", format!("{slides} — font-scale 의 오타?")),
        ("slides:\n  Slide_Level: 2", "slides.Slide_Level", format!("{slides} — level 의 오타?")),
        ("slides:\n  speed: 2", "slides.speed", slides.to_owned()),
        ("code:\n  linenumber: false", "code.linenumber", "line-numbers — line-numbers 의 오타?".to_owned()),
        ("code:\n  wrap: true", "code.wrap", "line-numbers".to_owned()),
    ] {
        let want = Warning {
            line: 3,
            code: WARN_FRONTMATTER_VALUE,
            message: format!("frontmatter {key} 는 모르는 키라 무시함({known})"),
            key: key.to_owned(),
            ..Warning::default()
        };
        assert_eq!(front(text).warnings, [want]);
    }
}

// 폴더의 오타 키는 문서로 물려받고, 경고는 폴더 경고의 꼴이다.
#[test]
fn typo_from_folder() {
    let r = render_fm("---\ntitle: a\n---\n\n# a\n", &[fm("../_metadata.yml", "theme: mono\nslide: true\n")]);
    assert_eq!(r.field("slide").value, "true");
    let got: Vec<_> = typos(&r).iter().map(|w| (w.line, &w.key[..], &w.message[..])).collect();
    assert_eq!(got, [(0, "slide", "../_metadata.yml 2줄: frontmatter slide 는 모르는 키 — slides 의 오타?")]);
    // 묶음 안 오타
    let r = render_fm("---\nslides: true\n---\n\n# a\n", &[fm("_metadata.yml", "slides:\n  ratoi: \"4:3\"\n")]);
    assert!(r.warnings.iter().any(|w| w.line == 0
        && w.code == WARN_FRONTMATTER_VALUE
        && w.message.starts_with("_metadata.yml 2줄: frontmatter slides.ratoi ")
        && w.message.ends_with(" — ratio 의 오타?)")));
    // 문서가 같은 키로 덮으면 문서 줄의 경고 하나다
    let r = render_fm("---\nslide: false\n---\n\n# a\n", &[fm("_metadata.yml", "slide: true\n")]);
    assert_eq!(typos(&r).iter().map(|w| w.line).collect::<Vec<_>>(), [2]);
}

#[test]
fn osa_distances() {
    for (a, b, d) in [
        ("", "", 0),
        ("abc", "", 3),
        ("slide", "slides", 1),
        ("subtitel", "subtitle", 1),
        ("ratoi", "ratio", 1),
        ("kitten", "sitting", 3),
        ("ca", "abc", 3),
    ] {
        assert_eq!(osa_distance(a.as_bytes(), b.as_bytes()), d, "{a:?} {b:?}");
    }
}

// ---- 목록 기호

#[test]
fn list_style_frontmatter() {
    for (text, want, warn) in [
        ("list-style: gaejosik", "gaejosik", false),
        ("list-style: GONGMUN", "gongmun", false),
        ("list-style: plain", "plain", false),
        ("list-style: [gongmun, gaejosik]", "gaejosik gongmun", false),
        ("list-style:\n  - gaejosik\n  - gaejosik", "gaejosik", false),
        ("list-style:", "", false),
        ("list-style: bullets", "", true),
        ("list-style: [plain, gongmun]", "", true),
        ("list-style: []", "", true),
        ("list-style: {a: 1}", "", true),
        ("list-style: [[gaejosik]]", "", true),
    ] {
        let r = render(&format!("---\n{text}\n---\n\n- 항목\n"));
        assert_eq!(r.meta.list_style, want, "{text}");
        assert_eq!(r.codes().contains(&WARN_FRONTMATTER_VALUE), warn, "{text}: {:?}", r.warnings);
        assert!(r.meta.field("list-style").is_none(), "{text}: 아는 키가 extra 에 남음");
    }
}
