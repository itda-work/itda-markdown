//! 차트 안내서(`spec/charts.md`). 표지 안만 계약이다 — 본문 문장과 경고 문구는 묶지 않는다.

use std::collections::BTreeSet;

use mdoc::WARN_CHART;
use mdoc::chart::{CHART_ATTR_LIST, CHART_MAX_CATS, CHART_MAX_HBAR, CHART_MAX_SERIES, CHART_MAX_SLICES, chart_type_names};
use mdoc::chartscatter::{CHART_MAX_BUBBLES, CHART_MAX_POINTS};
use testkit::{marked, re};

use crate::entry::slugs;
use crate::{assert_limits, assert_names, render, spec};

#[test]
fn types() {
    let guide = spec("charts.md");
    let row = re(r"(?m)^\| `([a-z]+)` \|.*$");
    let version = re(r"\| \d+\.\d+\.\d+ \|$"); // 그 종류를 처음 그린 판
    let mut doc = Vec::new();
    for m in row.captures_iter(marked(&guide, "chart-types")) {
        assert!(version.is_match(&m[0]), "종류 표의 줄에 판(0.11.0 꼴)이 없음: {}", &m[0]);
        doc.push(m.get(1).unwrap().as_str());
    }
    assert_names("차트 종류", &doc, chart_type_names().iter().copied());
}

/// 속성 표(`#id`·`.class` 말고)의 대표 표기를 파서가 경고 없이 받고, 그 표기가 결과를 바꾼다.
#[test]
fn attrs() {
    const TABLE: &str = "| 분기 | 2025 | 2026 |\n|:--|--:|--:|\n| 1분기 | 31.0 | 38.2 |\n| 2분기 | 35.4 | 41.5 |\n\
                         | 3분기 | 39.1 | 44.9 |\n\n: 분기별 매출";
    let guide = spec("charts.md");
    let row = re(r"^\| `([a-z][a-z0-9-]*)` \| [^|]+ \| `([^`]+)` \|");
    let mut doc = Vec::new();
    for line in marked(&guide, "chart-attrs").lines() {
        let Some(m) = row.captures(line) else {
            let known = !line.starts_with("| `") || line.starts_with("| `#") || line.starts_with("| `.");
            assert!(known, "속성 표의 줄을 읽지 못함(대표 표기 칸): {line}");
            continue;
        };
        let (key, sample) = (m.get(1).unwrap().as_str(), &m[2]);
        doc.push(key);
        assert!(sample.starts_with(&format!("{key}=")), "{key} 의 대표 표기 {sample:?} 가 그 속성이 아님");
        // 다른 속성이 있어야 효과가 나는 것과, 대표 표기가 가리키는 계열 이름
        let (base, series) = match key {
            "type" => ("", "2026"),
            "ref-label" => ("type=bar ref=40", "2026"),
            "line" => ("type=bar", "계획"),
            "axis2" => ("type=bar", "이익률"),
            "unit2" => (r#"type=bar axis2="이익률""#, "이익률"),
            _ => ("type=bar", "2026"),
        };
        let table = TABLE.replacen("| 2026 |", &format!("| {series} |"), 1);
        let draw = |attrs: &str| render(&format!(":::chart{{{attrs}}}\n{table}\n:::\n"));
        let with = draw(format!("{base} {sample}").trim());
        assert!(with.warnings.is_empty(), "{key}: 대표 표기 {sample:?} 에 경고 {:?}", with.warnings);
        assert!(draw(base).html != with.html, "{key}: 대표 표기 {sample:?} 가 결과를 바꾸지 않음");
    }
    // 경고 문구가 드는 속성 목록과도 같다
    assert_names("차트 속성", &doc, CHART_ATTR_LIST.split('·'));
}

#[test]
fn limits() {
    let code = [
        ("계열(둘째 열부터)", CHART_MAX_SERIES),
        ("항목(행)", CHART_MAX_CATS),
        ("항목(행), `hbar`", CHART_MAX_HBAR),
        ("원 조각", CHART_MAX_SLICES),
        ("점, `scatter`", CHART_MAX_POINTS),
        ("점, `bubble`", CHART_MAX_BUBBLES),
    ];
    assert_limits(&spec("charts.md"), "chart-limits", &code);
}

/// `<!-- chart-example -->` 바로 뒤의 예제는 경고 없이 차트 하나를 그리고 견본(`spec/samples/charts-guide.md`)에 그대로 있다. 표지에 `warn="대상|대상"`
/// 이 있으면 그 칸·항목을 짚는 경고가 대상마다 하나씩이고 다른 경고는 없다. 모든 종류와 기준선·막대 + 선·보조 축이 예제에 나온다.
#[test]
fn examples() {
    let (guide, sample) = (spec("charts.md"), spec("samples/charts-guide.md"));
    let mark = re("(?s)<!-- chart-example(?: warn=\"([^\"]+)\")? -->\n```markdown\n(.*?\n)```\n");
    let figure = re(r#"<figure class="chart chart-([a-z]+)"#);
    let (mut n, mut seen) = (0, BTreeSet::new());
    for m in mark.captures_iter(&guide) {
        n += 1;
        let (src, r) = (&m[2], render(&m[2]));
        if let Some(targets) = m.get(1) {
            let targets: Vec<_> = targets.as_str().split('|').collect();
            assert_eq!(r.warnings.len(), targets.len(), "예제 {n}: 적은 원인 {targets:?}, 경고 {:?}", r.warnings);
            for t in targets {
                let points = |w: &&(usize, &str, String)| w.1 == WARN_CHART && w.2.contains(&format!("\"{t}\""));
                assert_eq!(r.warnings.iter().filter(points).count(), 1, "예제 {n}: {t:?} 를 짚는 경고 {:?}", r.warnings);
            }
            continue;
        }
        assert!(r.warnings.is_empty(), "예제 {n}: {:?}\n{src}", r.warnings);
        let types: Vec<_> = figure.captures_iter(&r.html).map(|m| m[1].to_owned()).collect();
        assert_eq!(types.len(), 1, "예제 {n} 의 차트 {types:?}\n{src}");
        seen.extend(types);
        for part in ["ref-line", "line halo", "tick ax2"] {
            if r.has(&format!("class=\"{part}\"")) {
                seen.insert(part.to_owned());
            }
        }
        assert!(sample.contains(src), "예제 {n} 가 견본에 그대로 없음:\n{src}");
    }
    assert_eq!(n, guide.matches("<!-- chart-example").count(), "바로 뒤에 ```markdown 블록이 없는 표지가 있음");
    let want = chart_type_names().iter().copied().chain(["ref-line", "line halo", "tick ax2"]);
    let missing: Vec<_> = want.filter(|k| !seen.contains(*k)).collect();
    assert!(missing.is_empty(), "예제에 없음: {missing:?}");
    let r = render(&sample);
    assert!(r.warnings.is_empty(), "견본의 경고 {:?}", r.warnings);
}

/// 상대 링크·그림은 파일이 있고 제목 조각이 그 문서의 제목과 맞는다. 그림은 대체 글이 있고, 이슈 링크는 이슈 주소다.
#[test]
fn links() {
    let guide = spec("charts.md");
    // 코드 안의 글자는 링크가 아니다
    let prose = re("(?s)```.*?```").replace_all(&guide, "").into_owned();
    let prose = re("`[^`\n]*`").replace_all(&prose, "").into_owned();
    let issue = re(r"^https://github\.com/itda-work/itda-(hyve|doc)/issues/\d+$");
    let mut images = 0;
    for m in re(r"(!?)\[([^\]]*)\]\(([^)\s]+)\)").captures_iter(&prose) {
        let target = &m[3];
        if target.starts_with("http") {
            let ours = target.contains("/issues") && target.contains("github.com/itda-work/");
            assert!(!ours || issue.is_match(target), "이슈 링크 꼴이 틀림: {target}");
            continue;
        }
        let (path, frag) = target.split_once('#').unwrap_or((target, ""));
        let file = testkit::repo("spec").join(path);
        let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("링크 {target}: {e}"));
        assert!(frag.is_empty() || slugs(&String::from_utf8_lossy(&bytes)).contains(frag), "링크 {target}: 그 제목이 없음");
        if !m[1].is_empty() {
            images += 1;
            assert!(!m[2].trim().is_empty(), "그림 {target} 에 대체 글이 없음");
        }
    }
    assert!(images >= 9, "그림이 {images} 개뿐(한눈에·일곱 종류·숫자·다른 뷰어)");
    for from in ["README.md", "spec/themes.md"] {
        assert!(testkit::read(from).contains("charts.md)"), "{from} 에 차트 안내서 링크가 없음");
    }
}
