//! 차트·KPI 를 Go 판의 정답과 견준다. 정답은 `porting/charts/cases.jsonl` 이고(꼴은 그 폴더의 `README.md`), `porting/chartgen` 이 만든다.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mdoc::chart::*;
use mdoc::chartsvg::*;
use mdoc::kpi::*;
use mdoc::{WARN_CHART, WARN_KPI_AMBIGUOUS, Warning};
use port_samples::{Map, Value, Wrong, bytes, diff, float, from_bytes, from_float, json, load, settle};

/// 0 값인 칸을 뺀 객체(표본의 구조체 꼴).
fn object(fields: Vec<(&str, Value)>) -> Value {
    let zero = |v: &Value| match v {
        Value::Null | Value::Bool(false) => true,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        _ => false,
    };
    Value::Object(fields.into_iter().filter(|(_, v)| !zero(v)).map(|(k, v)| (k.to_owned(), v)).collect::<Map<_, _>>())
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn text(v: &Value) -> String {
    String::from_utf8(bytes(v)).expect("UTF-8")
}

fn uint(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}

fn cells(v: &Value) -> Vec<Cell> {
    items(v).iter().map(|c| Cell { text: bytes(&c["Text"]), line: uint(&c["Line"]) }).collect()
}

fn block(v: &Value) -> Block {
    let table = v["Table"].is_object().then(|| Table {
        caption: bytes(&v["Table"]["Caption"]),
        header: cells(&v["Table"]["Header"]),
        rows: items(&v["Table"]["Rows"]).iter().map(cells).collect(),
    });
    Block {
        line: uint(&v["Line"]),
        id: text(&v["ID"]),
        classes: items(&v["Classes"]).iter().map(text).collect(),
        data: items(&v["Data"]).iter().map(|kv| (text(&kv[0]), bytes(&kv[1]))).collect(),
        table,
    }
}

fn warnings(l: &[Warning]) -> Value {
    let one = |w: &Warning| object(vec![("Line", json!(w.line)), ("Code", json!(w.code)), ("Message", from_bytes(&w.message))]);
    l.iter().map(one).collect()
}

fn chart_out(args: &[Value]) -> Value {
    let (ch, warns) = chart(&block(&args[0]), args[1] == true);
    let ch = ch.map(|ch| {
        let series = |s: &ChartSeries| object(vec![("Col", json!(s.col)), ("Values", json!(s.values)), ("Has", json!(s.has))]);
        let series = if ch.series.is_empty() { Value::Null } else { ch.series.iter().map(series).collect() };
        object(vec![
            ("HTML", from_bytes(&chart_html(&ch, b""))),
            ("TableBelow", json!(ch.table_below)),
            ("Scatter", json!(ch.scatter.is_some())),
            ("Series", series),
        ])
    });
    json!([ch, warnings(&warns)])
}

fn kpi_out(args: &[Value]) -> Value {
    let v = &args[0];
    let (source, warn) = kpi(uint(&v["Line"]), v["List"].is_array(), v["Rows"].is_array());
    let part = |p: &Part, text: Value| object(vec![("Term", json!(p.term)), ("Class", json!(p.class)), ("Text", text)]);
    let got = source.map(|source| -> Value {
        match source {
            Source::List => {
                let texts: Vec<Vec<u8>> = items(&v["List"]).iter().map(|c| bytes(&c["Text"])).collect();
                let kids: Vec<ListChild> = items(&v["List"])
                    .iter()
                    .zip(&texts)
                    .map(|(c, t)| if c["Term"] == true { ListChild::Term } else { ListChild::Description(t) })
                    .collect();
                let list = kpi_from_list(&kids);
                list.iter().map(|it| it.iter().map(|p| part(p, from_bytes(&texts[p.from]))).collect::<Value>()).collect()
            }
            Source::Table => items(&v["Rows"])
                .iter()
                .map(|row| {
                    let texts: Vec<Vec<u8>> = items(row).iter().map(bytes).collect();
                    let parts = kpi_from_row(&texts.iter().map(Vec::as_slice).collect::<Vec<_>>());
                    parts.iter().map(|p| part(p, from_bytes(texts.get(p.from).map_or(b"", |t| t)))).collect::<Value>()
                })
                .collect(),
        }
    });
    json!([source.is_some(), got, warnings(warn.as_slice())])
}

fn number_out(args: &[Value]) -> Value {
    let got = parse_chart_number(&bytes(&args[0]), &bytes(&args[1]));
    // Go 의 `ChartNumber` 는 표본이 없다. 같은 함수의 값과 ok 이므로 여기서 함께 본다
    let number = if let Parsed::Number(n) = got { Some(n.value.to_bits()) } else { None };
    assert_eq!(mdoc::chart_number(&bytes(&args[0]), &bytes(&args[1])).map(f64::to_bits), number, "{args:?}");
    match got {
        Parsed::Number(n) => json!([n.value, n.decimals, n.percent, true, false]),
        Parsed::Empty => json!([0, 0, false, false, true]),
        Parsed::Bad => json!([0, 0, false, false, false]),
    }
}

fn call(name: &str, a: &[Value]) -> Value {
    let num = |i: usize| float(&a[i]);
    let int = |i: usize| a[i].as_i64().expect("정수");
    match name {
        "chart" => chart_out(a),
        "kpi" => kpi_out(a),
        "kpiTags" => json!([[kpi_list(true), kpi_item(true), kpi_list(false), kpi_item(false)]]),
        "ChartRowLimit" => json!([chart_row_limit(&bytes(&a[0]))]),
        "parseChartNumber" => number_out(a),
        "clip" => json!([from_bytes(&clip(&bytes(&a[0])))]),
        "quote" => json!([quote(&bytes(&a[0]))]),
        "cellText" => json!([from_bytes(&cell_text(&bytes(&a[0])))]),
        "fitText" => json!([from_bytes(&fit_text(&bytes(&a[0]), num(1), num(2)))]),
        "wrap2" => json!([wrap2(&bytes(&a[0]), num(1), num(2)).iter().map(|l| from_bytes(l)).collect::<Value>()]),
        "fmtNum" => json!([fmt_num(num(0), uint(&a[1]))]),
        "fmtVal" => json!([fmt_val(num(0), uint(&a[1]))]),
        "pctText" => json!([pct_text(num(0))]),
        "niceUp" => json!([from_float(nice_up(num(0)))]),
        "niceTicks" => {
            let (lo, hi, step, dec) = nice_ticks(num(0), num(1));
            json!([from_float(lo), from_float(hi), from_float(step), dec])
        }
        "settleTicks" => {
            let (lo, hi, step, dec) = settle_ticks(num(0), num(1), nice_ticks(num(0), num(1)));
            json!([from_float(lo), from_float(hi), from_float(step), dec])
        }
        "alignTicks" | "alignTicksIn" => {
            let (lo, step, dec) = align_ticks(int(0), int(1), num(2), num(3));
            json!([from_float(lo), from_float(step), dec])
        }
        _ => panic!("모르는 함수 {name}"),
    }
}

/// 정답 파일의 줄들(줄 번호는 0부터).
struct Cases {
    path: Arc<Path>,
    list: Vec<(usize, Value)>,
}

fn read(path: &Path) -> Cases {
    let s = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    // 온 HTML(`html`)은 트리가 있어야 해서 크레이트 안의 시험(src/charthtml_test.rs)이 견준다
    let list = s.lines().map(|l| l.parse().expect("JSON")).enumerate().filter(|(_, c): &(usize, Value)| c["fn"] != "html");
    Cases { path: path.into(), list: list.collect() }
}

fn repo_cases() -> Cases {
    read(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../porting/charts/cases.jsonl"))
}

fn check(cases: &Cases) {
    let wrong = |(i, c): &(usize, Value)| {
        let name = c["fn"].as_str().expect("fn");
        let got = call(name, items(&c["args"]));
        let d = diff(&c["out"], &got)?;
        let text = format!("{name} {}\n  {d}", c["args"].to_string().chars().take(600).collect::<String>());
        Some(Wrong { at: (cases.path.clone(), *i), got: Some(got), text })
    };
    settle("차트·KPI", cases.list.len(), cases.list.iter().filter_map(wrong).collect());
}

#[test]
fn cases() {
    let list = repo_cases();
    let (charts, kpis) = (count(&list, "chart"), count(&list, "kpi"));
    assert!(charts > 400 && kpis >= 20, "차트 {charts}개, KPI {kpis}개뿐");
    check(&list);
}

fn count(cases: &Cases, name: &str) -> usize {
    cases.list.iter().filter(|(_, c)| c["fn"] == name).count()
}

/// `s` 에서 `open` 으로 시작해 `close` 로 끝나는 조각들.
fn pieces<'a>(s: &'a str, open: &str, close: &str) -> Vec<&'a str> {
    s.match_indices(open).filter_map(|(i, _)| s[i..].find(close).map(|n| &s[i..i + n + close.len()])).collect()
}

/// `mdoc.Render` 표본의 차트와 차트 경고가 하나도 빠지지 않고 위의 경계 입력에서 나온다.
#[test]
fn covers_render_samples() {
    // 최상위 차트에는 data-line 이 붙는다. 그 줄은 컨테이너의 여는 줄이다
    let (mut figures, mut messages) = (HashSet::new(), HashSet::new());
    for (_, c) in repo_cases().list.iter().filter(|(_, c)| c["fn"] == "chart" || c["fn"] == "kpi") {
        let args = items(&c["args"]);
        if c["fn"] == "chart"
            && let (Some(ch), _) = chart(&block(&args[0]), false)
        {
            for attrs in [String::new(), format!(" data-line=\"{}\"", args[0]["Line"])] {
                figures.insert(String::from_utf8_lossy(&chart_html(&ch, attrs.as_bytes())).into_owned());
            }
        }
        let out = call(c["fn"].as_str().unwrap(), args);
        for w in out.as_array().and_then(|o| o.last()).map_or(&[][..], items) {
            messages.insert((w["Code"].to_string(), w["Message"].to_string()));
        }
    }
    let (mut drawn, mut warned) = (0, 0);
    // 나중에 더한 표본(`rust:`)의 차트는 경계 입력에 없다(porting/README.md)
    for s in load("mdoc.Render").into_iter().filter(|s| !s.from.iter().any(|f| f.starts_with("rust:"))) {
        let html = String::from_utf8_lossy(&bytes(&s.out[0]["HTML"])).into_owned();
        assert_eq!(
            pieces(&html, "<svg class=\"chart-svg", "</svg>").len(),
            pieces(&html, "<figure class=\"chart ", "</figure>\n").len(),
            "{}",
            s.id
        );
        for figure in pieces(&html, "<figure class=\"chart ", "</figure>\n") {
            assert!(figures.contains(figure), "{} {:?}: 경계 입력에 없는 차트\n{figure}", s.id, s.from.first());
            drawn += 1;
        }
        for w in items(&s.out[0]["Warnings"]).iter().filter(|w| w["Code"] == WARN_CHART || w["Code"] == WARN_KPI_AMBIGUOUS) {
            let key = (w["Code"].to_string(), w["Message"].to_string());
            assert!(messages.contains(&key), "{} {:?}: 경계 입력에 없는 경고 {w}", s.id, s.from.first());
            warned += 1;
        }
    }
    println!("mdoc.Render 표본의 차트 {drawn}개, 경고 {warned}개");
    assert!(drawn > 250 && warned > 80, "차트 {drawn}개, 경고 {warned}개뿐");
}

/// 공개 상수 함수의 표본.
#[test]
fn constants() {
    port_samples::check("mdoc.ChartTypeNames", |_| json!([chart_type_names()]));
    port_samples::check("mdoc.ChartRowLimit", |s| json!([chart_row_limit(&bytes(&s.args[0]))]));
    port_samples::check("mdoc.ChartMaxSeries", |_| json!([CHART_MAX_SERIES]));
    port_samples::check("mdoc.ChartMaxSlices", |_| json!([CHART_MAX_SLICES]));
}

/// 선·면 차트의 선마다 같은 길의 테두리 선이 바로 아래에 있다(테마가 칠한다).
#[test]
fn line_edges() {
    let path = testkit::re(r#"<path d="([^"]+)" class="line ([a-z0-9]+)" pathLength="1">"#);
    for kind in ["line", "area"] {
        let src = format!(":::chart{{type={kind}}}\n| 월 | 가 | 나 |\n|--|--|--|\n| 1 | 3 | 5 |\n| 2 | 4 | 1 |\n:::\n");
        let html = String::from_utf8(mdoc::render(src.as_bytes(), &mdoc::Options::default()).unwrap().html).unwrap();
        let got: Vec<_> = path.captures_iter(&html).map(|m| (m[1].to_owned(), m[2].to_owned())).collect();
        assert_eq!(got.iter().map(|g| &g.1[..]).collect::<Vec<_>>(), ["edge", "s1", "edge", "s2"], "{html}");
        assert!(got[0].0 == got[1].0 && got[2].0 == got[3].0 && got[0].0 != got[2].0, "{html}");
    }
}
