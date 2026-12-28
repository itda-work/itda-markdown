//! 차트 좌표의 성질 — 행·계열·값의 크기·긴 이름을 넓게 바꿔도 점·막대·눈금·글자가 그림 안에 있고 겹치지 않는다. Go 의
//! `chartaxis2`·`chartcombo`·`chartref`·`chartscatter` 시험 가운데 그 여섯을 옮겼다. 난수는 쓰지 않는다 — 입력이 Go 시험과 같다.
//!
//! 글자의 너비는 어림(`diagram::text_w`)이다. 그 어림이 맞는지는 여기서 보지 않는다.

use std::sync::LazyLock;

use diagram::text_w;
use mdoc::chartscatter::{CHART_MAX_BUBBLES, CHART_MAX_POINTS};
use mdoc::chartsvg::fmt_num;
use mdoc::{Options, render};
use testkit::{Regex, re};

/// 세로형 차트의 너비.
const WIDTH: f64 = 600.0;
/// 긴 항목 이름.
static LONG: LazyLock<String> = LazyLock::new(|| "아주긴항목이름".repeat(6));

fn num(s: &str) -> f64 {
    s.parse().unwrap_or_else(|_| panic!("수가 아님 {s:?}"))
}

/// 왼쪽·위·오른쪽·아래.
type Area = [f64; 4];

fn overlaps(a: Area, b: Area) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// 글자 하나.
#[derive(Debug)]
struct Text {
    y: f64,
    anchor: String,
    class: String,
    text: String,
    area: Area,
}

/// 점(산점도의 점·버블, 선의 점) 하나.
#[derive(Debug)]
struct Dot {
    x: f64,
    y: f64,
    r: f64,
    class: String,
}

/// 결과 HTML 에서 읽은 차트. 읽으며 모든 차트가 지킬 것을 본다([`Drawn::new`]).
struct Drawn {
    name: String,
    html: String,
    warnings: usize,
    w: f64,
    h: f64,
    texts: Vec<Text>,
    dots: Vec<Dot>,
    /// 격자선의 양 끝(x1, y1, x2, y2)
    grid: Vec<Area>,
}

impl Drawn {
    /// 좌표와 크기는 모두 유한한 수이고 크기는 음수가 아니다.
    fn new(name: String, attrs: &str, table: &str) -> Drawn {
        static ATTR: LazyLock<Regex> = LazyLock::new(|| re(r#" (x|y|x1|y1|x2|y2|cx|cy|width|height|r|rx)="([^"]*)""#));
        static VIEW: LazyLock<Regex> = LazyLock::new(|| re(r#"viewBox="0 0 ([\d.]+) ([\d.]+)""#));
        static TEXT: LazyLock<Regex> = LazyLock::new(|| {
            re(r#"<text x="([-\d.]+)" y="([-\d.]+)" font-size="([\d.]+)" text-anchor="(\w+)" class="([^"]+)">([^<]*)"#)
        });
        static DOT: LazyLock<Regex> =
            LazyLock::new(|| re(r#"<circle cx="([-\d.]+)" cy="([-\d.]+)" r="([-\d.]+)" class="([^"]+)">"#));
        static GRID: LazyLock<Regex> =
            LazyLock::new(|| re(r#"<line x1="([-\d.]+)" y1="([-\d.]+)" x2="([-\d.]+)" y2="([-\d.]+)" class="gl(?: zero)?">"#));

        let r = render(format!(":::chart{{{attrs}}}\n{table}\n:::\n").as_bytes(), &Options::default()).unwrap();
        let html = String::from_utf8(r.html).unwrap();
        let view = VIEW.captures(&html).unwrap_or_else(|| panic!("{name}: 그림 없음 {:?}", r.warnings));
        let (w, h) = (num(&view[1]), num(&view[2]));
        assert!(!html.contains("NaN") && !html.contains("Inf"), "{name}: NaN·Inf");
        for m in ATTR.captures_iter(&html) {
            let v: Option<f64> = m[2].parse().ok().filter(|v: &f64| v.is_finite());
            let size = matches!(&m[1], "width" | "height" | "r" | "rx");
            // 너비가 비율(%)인 것은 그림 밖의 요소다
            assert!(v.is_some_and(|v| !size || v >= 0.0), "{name}: {}={:?}", &m[1], &m[2]);
        }
        let texts = TEXT.captures_iter(&html).map(|m| {
            let (x, y, size) = (num(&m[1]), num(&m[2]), num(&m[3]));
            let tw = text_w(&m[6], size);
            let left = match &m[4] {
                "start" => x,
                "middle" => x - tw / 2.0,
                "end" => x - tw,
                a => panic!("{name}: text-anchor {a:?}"),
            };
            let area = [left, y - size * 0.8, left + tw, y + size * 0.25];
            Text { y, anchor: m[4].into(), class: m[5].into(), text: m[6].into(), area }
        });
        let texts = texts.collect();
        let dots = DOT.captures_iter(&html).map(|m| Dot { x: num(&m[1]), y: num(&m[2]), r: num(&m[3]), class: m[4].into() });
        let dots = dots.collect();
        let grid = GRID.captures_iter(&html).map(|m| [1, 2, 3, 4].map(|i| num(&m[i]))).collect();
        Drawn { warnings: r.warnings.len(), name, w, h, texts, dots, grid, html }
    }

    fn texts<'a>(&'a self, class: &'a str) -> impl Iterator<Item = &'a Text> {
        self.texts.iter().filter(move |t| t.class.split(' ').any(|c| c == class))
    }

    fn dots<'a>(&'a self, class: &'a str) -> impl Iterator<Item = &'a Dot> {
        self.dots.iter().filter(move |d| d.class.split(' ').any(|c| c == class))
    }

    /// 그림 영역 — 격자선의 끝.
    fn plot(&self) -> Area {
        assert!(!self.grid.is_empty(), "{}: 격자선 없음", self.name);
        self.grid.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |a, g| {
            [a[0].min(g[0]).min(g[2]), a[1].min(g[1]).min(g[3]), a[2].max(g[0]).max(g[2]), a[3].max(g[1]).max(g[3])]
        })
    }

    /// 기준선(x1, y1, x2, y2)과 그 글자. 많아야 하나다.
    fn reference(&self) -> Option<(Area, &Text)> {
        static REF: LazyLock<Regex> =
            LazyLock::new(|| re(r#"<line x1="([-\d.]+)" y1="([-\d.]+)" x2="([-\d.]+)" y2="([-\d.]+)" class="ref-line">"#));
        let mut lines = REF.captures_iter(&self.html);
        let line = lines.next().map(|m| [1, 2, 3, 4].map(|i| num(&m[i])));
        assert!(lines.next().is_none(), "{}: 기준선이 여럿", self.name);
        line.map(|l| (l, self.texts("ref-lab").next().unwrap_or_else(|| panic!("{}: 기준선 글자가 없음", self.name))))
    }

    /// `area` 가 가로로 `lo..=hi` 안이다(어림 오차 0.1).
    fn within(&self, what: &str, area: Area, lo: f64, hi: f64) {
        assert!(area[0] >= lo - 0.1 && area[2] <= hi + 0.1, "{}: {what} {area:?} 가 {lo}~{hi} 밖", self.name);
    }
}

/// 이름이 점점 길어지는 계열들의 표. 계열의 이름은 `name(1..)`, 값은 `v(행, 계열)`.
fn wide_table(rows: usize, series: usize, name: fn(usize) -> String, v: impl Fn(usize, usize) -> String) -> String {
    let mut b = String::from("| 항목 |");
    b.extend((1..=series).map(|s| format!(" {} |", name(s))));
    b += &format!("\n|--|{}\n", "--|".repeat(series));
    for i in 0..rows {
        b += &format!("| {}{i} |", *LONG);
        b.extend((0..series).map(|s| format!(" {} |", v(i, s))));
        b += "\n";
    }
    b
}

fn series_name(s: usize) -> String {
    format!("계열 {s} {}", "이름".repeat(s))
}

fn value(i: usize, s: usize) -> i64 {
    ((i * 37 + s * 101) % 1000) as i64 - 300
}

/// Go 의 `TestChartAxis2Geometry`. 두 축의 눈금 수가 같고, 점은 눈금 사이에, 오른쪽 눈금 글자와 값 글자는 그림 안에 있다.
#[test]
fn axis2() {
    for (kind, rows, series) in product(&["bar", "line"], &[1, 2, 12, 30, 60], &[2, 3, 8]) {
        for at in [1, series] {
            for scale in [1.0, 1e12, 0.0001, -1.0] {
                let v = |i, s| {
                    let v = value(i, s) as f64;
                    if s + 1 == at { (v * scale).to_string() } else { v.to_string() }
                };
                let name = format!("{kind} rows={rows} series={series} at={at} scale={scale}");
                let attrs = format!(r#"type={kind} axis2="{}" unit2="%""#, series_name(at));
                let d = Drawn::new(name, &attrs, &wide_table(rows, series, series_name, v));
                let name = &d.name;
                assert_eq!(d.warnings, 0, "{name}");
                let right: Vec<_> = d.texts("ax2").collect();
                let left = d.texts.iter().filter(|t| t.class == "tick" && t.anchor == "end").count();
                let ticks = [d.grid.len(), left, right.len()];
                assert!(ticks == [ticks[0]; 3] && ticks[0] >= 2, "{name}: 격자선·왼쪽 눈금·오른쪽 눈금의 수 {ticks:?}");
                let [_, top, x2, bottom] = d.plot();
                for p in d.dots("dot") {
                    let ok = (0.0..=WIDTH).contains(&p.x) && p.y >= top - 0.1 && p.y <= bottom + 0.1;
                    assert!(ok, "{name}: 점 {p:?} 가 그림({top}~{bottom}) 밖");
                }
                right.iter().for_each(|t| d.within("오른쪽 눈금", t.area, WIDTH / 2.0, WIDTH));
                // 오른쪽 눈금 글자는 격자선 끝의 바로 뒤에서 시작한다
                d.texts("val").for_each(|t| d.within("값", t.area, 0.0, x2));
            }
        }
    }
}

/// Go 의 `TestChartComboGeometry`. 선으로 그린 계열의 점과 나머지 계열의 막대가 빠짐없이 그림 안에 있다.
#[test]
fn combo() {
    let long_ref = format!("ref=999 ref-label=\"{}\"", *LONG);
    for (rows, series, reference) in product(&[1, 2, 12, 30, 60], &[2, 3, 8], &["", "ref=0", &long_ref, "ref=-5000"]) {
        for line in [1, series] {
            let name = format!("rows={rows} series={series} line={line} {reference}");
            let table = wide_table(rows, series, series_name, |i, s| value(i, s).to_string());
            let d = Drawn::new(name, &format!("line=\"{}\" {reference}", series_name(line)), &table);
            let name = &d.name;
            assert_eq!(d.warnings, 0, "{name}");
            assert_eq!(d.dots("dot").count(), rows, "{name}: 점의 수");
            for p in d.dots("dot") {
                assert!((0.0..=WIDTH).contains(&p.x) && (0.0..=300.0).contains(&p.y), "{name}: 점 {p:?} 가 그림 밖");
            }
            assert_eq!(d.html.matches("class=\"col ").count(), rows * (series - 1), "{name}: 막대의 수");
        }
    }
}

/// Go 의 `TestChartGeometryBounds`. 기준선과 그 글자가 그림 안에 있다. 값에서 너무 먼 기준선(1e15)만 긋지 않아도 된다.
#[test]
fn reference_bounds() {
    let long_ref = format!("ref=999 ref-label=\"{}\"", *LONG);
    let refs = ["", "ref=0", &long_ref, "ref=-5000", "ref=1e15", "ref=0.001"];
    for (kind, rows, series) in product(&["bar", "hbar", "stacked", "line", "area"], &[1, 2, 30, 60], &[1, 8]) {
        for reference in refs {
            let name = |s| format!("계열 {s} {}", "이름".repeat(s - 1));
            let table = wide_table(rows, series, name, |i, s| value(i, s).to_string());
            let d = Drawn::new(
                format!("{kind} rows={rows} series={series} {reference}"),
                &format!("type={kind} {reference}"),
                &table,
            );
            let Some((line, label)) = d.reference() else {
                assert!(reference.is_empty() || reference == "ref=1e15", "{}: 기준선 없음", d.name);
                continue;
            };
            let x = if label.anchor == "end" { label.area[2] } else { label.area[0] };
            assert!([line[0], line[2], x].iter().all(|v| (0.0..=d.w).contains(v)), "{}: 기준선 x {line:?} {label:?}", d.name);
            assert!(
                [line[1], line[3], label.y].iter().all(|v| (0.0..=d.h).contains(v)),
                "{}: 기준선 y {line:?} {label:?}",
                d.name
            );
        }
    }
}

/// Go 의 `TestChartRefLabelClearOfValues`. 값 글자가 그림의 오른쪽 끝을 넘어 기준선 글자와 겹치지 않는다.
#[test]
fn reference_label_clear_of_values() {
    type Value = fn(i64, i64) -> i64;
    let tables: [(&str, i64, i64, Value); 6] = [
        ("내려감", 12, 1, |i, _| 1_000_000_000 - (i - 1) * 10_000_000),
        ("오름", 12, 1, |i, _| 100_000_000 + i * 10_000_000),
        ("봉우리", 12, 1, |i, _| 900_000_000 - (i - 11) * (i - 11) * 1_000_000),
        ("두 계열", 8, 2, |i, s| 2_000_000 + i * 1000 - s * 300_000),
        ("60항목", 60, 1, |i, _| 123_456_789 + i * 1000),
        ("한 점", 1, 1, |_, _| 987_654_321),
    ];
    let mut values = 0;
    for (shape, rows, series, v) in tables {
        let n = series as usize;
        let mut table = format!("| 월 |{}\n|--|{}\n", " 계열 |".repeat(n), "--|".repeat(n));
        for i in 1..=rows {
            let cells: String = (0..series).map(|s| format!(" {} |", v(i, s))).collect();
            table += &format!("| {i} |{cells}\n");
        }
        for kind in ["bar", "stacked", "line", "area"] {
            for reference in ["ref=885000000", "ref=890000000 ref-label=\"목표\"", "ref=0", "ref=2001000"] {
                let d = Drawn::new(format!("{shape} {kind} {reference}"), &format!("type={kind} {reference}"), &table);
                let (line, _) = d.reference().unwrap_or_else(|| panic!("{}: 기준선 없음", d.name));
                for t in d.texts("val") {
                    values += 1;
                    assert!(t.area[2] <= line[2] + 0.1, "{}: 값 {t:?} 가 그림 끝 {} 너머", d.name, line[2]);
                }
            }
        }
    }
    assert!(values > 300, "값 글자가 {values}개뿐");
}

/// Go 의 `TestChartScatterGeometry`. 점(버블은 원 전체)이 그림 영역 안에, 점 이름과 축 제목이 그림 안에 있다.
#[test]
fn scatter() {
    let long = "아주긴이름".repeat(8);
    for (kind, limit) in [("scatter", CHART_MAX_POINTS), ("bubble", CHART_MAX_BUBBLES)] {
        let bubble = kind == "bubble";
        for (rows, scale, label) in product(&[1, 2, 13, limit], &[1.0, 1e10, 0.001, -1.0], &["점", &long]) {
            let mut table = format!("| {long} | {long} x | {long} y |");
            table += &if bubble { format!(" {long} s |") } else { String::new() };
            table += "\n|--|--|--|--|\n";
            for i in 0..rows {
                let at = |n: usize, lead: f64| fmt_num((n as f64 - lead) * scale, 4);
                table += &format!("| {label}{i} | {} | {} |", at(i * 37 % 100, 30.0), at(i * 53 % 90, 20.0));
                if bubble {
                    table += &format!(" {} |", fmt_num(f64::abs(scale) * (i % 13 + 1) as f64, 4));
                }
                table += "\n";
            }
            let d =
                Drawn::new(format!("{kind} rows={rows} scale={scale} label={}", label.len()), &format!("type={kind}"), &table);
            let name = &d.name;
            assert_eq!(d.dots("dot").count(), rows, "{name}: 점의 수");
            let [x0, y0, x1, y1] = d.plot();
            for p in d.dots("dot") {
                let r = if bubble { p.r } else { 0.0 } - 0.15;
                let ok = p.x - r >= x0 && p.x + r <= x1 && p.y - r >= y0 && p.y + r <= y1;
                assert!(ok, "{name}: 점 {p:?} 가 그림 영역 {:?} 밖", d.plot());
            }
            for t in d.texts("plab") {
                let [l, top, r, bottom] = t.area;
                assert!(l >= 0.0 && r <= d.w && top >= 0.0 && bottom <= d.h, "{name}: 점 이름 {t:?} 가 그림 밖");
            }
            assert!(d.texts("axt").count() >= 2, "{name}: 축 제목이 없음");
            d.texts("axt").for_each(|t| d.within("축 제목", t.area, 0.0, d.w));
        }
    }
}

/// Go 의 `TestChartScatterTextBounds`. 값이 극단이어도 모든 글자가 그림 안에 있고, 그림 영역 위 머리 줄의 글자와 범례 원이 겹치지 않는다.
#[test]
fn scatter_texts() {
    let values = ["-1000000000000000", "1000000000000000", "0.001", "-0.0001", "1", "123456789.125"];
    let heads = ["세로축이름", "아주긴크기머리글입니다매출액합계아주긴크기머리글입니다매출액합계", "y"];
    let mut pairs = 0;
    for kind in ["scatter", "bubble"] {
        for (x, y, head) in product(&values, &values, &heads) {
            for size in ["1000000000000000.000", "0.5", "250000000000000.125"] {
                let table = if kind == "bubble" {
                    format!("| a | x | {head} | {head} |\n|--|--|--|--|\n| p | {x} | {y} | {size} |\n| q | 2 | 2 | 1 |")
                } else {
                    format!("| a | x | {head} |\n|--|--|--|\n| p | {x} | {y} |\n| q | 2 | 2 |")
                };
                let name = format!("{kind} x={x} y={y} head={} size={size}", head.len());
                let d = Drawn::new(name, &format!("type={kind}"), &table);
                let name = &d.name;
                let top = d.plot()[1];
                let mut head_line = Vec::new();
                for t in &d.texts {
                    d.within(&t.text, t.area, 0.0, d.w);
                    let of_head = matches!(&*t.class, "unit axt" | "lg") || t.class == "tick" && t.anchor == "start";
                    if of_head && t.area[1] < top - 4.0 {
                        assert!(t.area[3] <= top + 0.1, "{name}: 머리 줄 글자 {t:?} 가 그림 영역({top}) 아래로");
                        head_line.push(t.area);
                    }
                }
                for c in d.dots("sw") {
                    let area = [c.x - c.r, c.y - c.r, c.x + c.r, c.y + c.r];
                    d.within("범례 원", area, 0.0, d.w);
                    head_line.push(area);
                }
                for (i, a) in head_line.iter().enumerate() {
                    for b in &head_line[i + 1..] {
                        pairs += 1;
                        assert!(!overlaps(*a, *b), "{name}: 머리 줄의 글자·원이 겹침 {a:?} {b:?}");
                    }
                }
            }
        }
    }
    assert!(pairs > 500, "견준 짝이 {pairs}개뿐");
}

/// 세 목록의 모든 조합.
fn product<A: Copy, B: Copy, C: Copy>(a: &[A], b: &[B], c: &[C]) -> Vec<(A, B, C)> {
    a.iter().flat_map(|&a| b.iter().flat_map(move |&b| c.iter().map(move |&c| (a, b, c)))).collect()
}
