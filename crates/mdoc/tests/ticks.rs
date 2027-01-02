//! 차트 눈금의 성질 — Go 판 `chartticks_test.go` 가운데 렌더를 거치지 않는 셋(TestChartTicksTiny·Near·SettleTicks).
//! 비정규수의 로그가 기종마다 달라 표본(`porting/samples`)으로 견주지 않고 성질만 본다.

use std::sync::mpsc;
use std::time::Duration;

use mdoc::chart::{Chart, ChartSeries};
use mdoc::chartscatter::{ChartPoint, ChartScatter};
use mdoc::chartsvg::{align_ticks, chart_html, nice_ticks, settle_ticks, tick_walk};
use testkit::{Regex, re};

/// 끝나지 않는 되풀이는 스레드를 멈출 수 없고 메모리를 계속 쓰므로 시험 프로세스를 끝낸다.
fn within(limit: u64, f: impl FnOnce() + Send + 'static) {
    let (tx, rx) = mpsc::channel::<()>();
    let work = std::thread::spawn(move || {
        let _tx = tx; // 끝나거나 panic 하면 닫힌다
        f();
    });
    if rx.recv_timeout(Duration::from_secs(limit)) == Err(mpsc::RecvTimeoutError::Timeout) {
        eprintln!("{limit}초 안에 끝나지 않음");
        std::process::exit(101);
    }
    if let Err(e) = work.join() {
        std::panic::resume_unwind(e);
    }
}

/// 눈금에 폭이 있다(`chartsvg.rs` 의 tick_span 과 같은 뜻).
fn span(lo: f64, hi: f64, step: f64) -> bool {
    step > 0.0 && hi > lo && !(hi - lo).is_infinite()
}

/// 두 항목의 차트. `kind` 는 종류 이름이거나 `axis2`(보조 축이 있는 `base`)이고, `b` 는 둘째 계열(산점도에서는 x)이다.
fn draw(kind: &'static str, base: &'static str, a: [f64; 2], b: [f64; 2], size: [f64; 2]) -> String {
    let series =
        |name: &str, v: [f64; 2]| ChartSeries { name: name.into(), values: v.to_vec(), has: vec![true; 2], ..Default::default() };
    let mut ch = Chart {
        chart_type: if kind == "axis2" { base } else { kind },
        unit: Vec::new(),
        labels: true,
        table_below: false,
        id: String::new(),
        classes: Vec::new(),
        cats: vec![b"x".to_vec(), b"y".to_vec()],
        series: vec![series("b", a)],
        caption: Vec::new(),
        decimals: 0,
        reference: None,
        line: None,
        axis2: None,
        unit2: Vec::new(),
        decimals2: 0,
        scatter: None,
    };
    match kind {
        "axis2" => {
            ch.axis2 = Some(1);
            ch.line = (base == "bar").then_some(1);
            ch.series.push(series("c", b));
        }
        "scatter" | "bubble" => {
            let point = |row: usize| ChartPoint { label: b"p".to_vec(), v: [b[row], a[row], size[row]], row };
            ch.scatter = Some(ChartScatter { points: vec![point(0), point(1)], ..Default::default() });
        }
        _ => {}
    }
    String::from_utf8(chart_html(&ch, b"")).unwrap()
}

/// 간격이 0 이 될 만큼 작은 값에서도 좌표가 유한하다.
#[test]
fn tiny() {
    within(60, || {
        let bad = re(r#" (?:x|y|x1|y1|x2|y2|cx|cy|width|height|r|d|viewBox)="[^"]*(?:NaN|[Ii]nf)"#);
        for v in [5e-324, 1e-323, 5e-323, 1e-310, 2.3e-308, 1e-300] {
            for w in [0.0, v, -v, 2.0 * v] {
                for kind in ["bar", "hbar", "stacked", "line", "area", "pie", "scatter", "bubble", "axis2"] {
                    let html = draw(kind, "bar", [v, w], [w, v], [v, v]);
                    assert!(html.contains("<svg"), "{kind} {v:e} {w:e}: 그림이 없음\n{html}");
                    let found = bad.find(&html).map(|m| m.as_str());
                    assert_eq!(found, None, "{kind} {v:e} {w:e}: 좌표가 유한하지 않음");
                }
            }
        }
    });
}

struct Plot {
    grid: Regex,
    mark: Regex,
}

impl Plot {
    fn new() -> Self {
        let grid = re(r#"<line x1="([^"]*)" y1="([^"]*)" x2="([^"]*)" y2="([^"]*)" class="gl"#);
        let circle = r#"circle cx="([^"]*)" cy="([^"]*)" r="[^"]*""#;
        let rect = r#"rect x="([^"]*)" y="([^"]*)" width="([^"]*)" height="([^"]*)""#;
        Self { grid, mark: re(&format!(r#"<(?:{circle}|{rect}) class="([^"]*)""#)) }
    }

    /// 그림 영역 밖에 놓인 점의 가운데·막대·격자선 하나. 막대는 납작해도 0.5 로 그린다.
    fn outside(&self, svg: &str) -> Option<String> {
        const NONE: (f64, f64) = (f64::INFINITY, f64::NEG_INFINITY);
        let grow = |r: &mut (f64, f64), a: f64, b: f64| *r = (r.0.min(a), r.1.max(b));
        let line = |m: regex::Captures<'_>| [1, 2, 3, 4].map(|i| m[i].parse::<f64>().unwrap());
        let lines: Vec<[f64; 4]> = self.grid.captures_iter(svg).map(line).collect();
        // 가로 격자선은 그림 영역의 너비를, 세로 격자선은 높이를 다 쓴다
        let mut area = [NONE; 2];
        for l in &lines {
            let k = usize::from(l[1] != l[3]);
            grow(&mut area[k], l[k], l[2 + k]);
        }
        if area[0] == NONE {
            lines.iter().for_each(|l| grow(&mut area[0], l[0], l[2])); // 세로 격자선뿐이다
        }
        if area[1] == NONE {
            // 가로 격자선뿐이다. 위 끝은 8, 범례 한 줄이 있으면 38, 아래 끝은 첫 격자선
            area[1].0 = if svg.contains(r#"class="legend""#) { 38.0 } else { 8.0 };
            lines.iter().for_each(|l| area[1].1 = area[1].1.max(l[1]));
        }
        let out = |k: usize, a: f64, b: f64, slack: f64| {
            let (lo, hi) = area[k];
            lo <= hi && (a < lo - slack || b > hi + slack)
        };
        if let Some(l) = lines.iter().find(|l| {
            let k = usize::from(l[1] == l[3]);
            out(k, l[k], l[k], 0.11)
        }) {
            return Some(format!("격자선 {l:?} — 그림 영역 {area:?}"));
        }
        self.mark.captures_iter(svg).find_map(|m| {
            let num = |i: usize| m[i].parse::<f64>().unwrap();
            let bad = if m[7].starts_with("sw") {
                false // 범례
            } else if m.get(1).is_some() {
                (0..2).any(|k| out(k, num(1 + k), num(1 + k), 0.11))
            } else {
                (0..2).any(|k| out(k, num(3 + k), num(3 + k) + num(5 + k), 0.61))
            };
            bad.then(|| format!("{} — 그림 영역 {area:?}", &m[0]))
        })
    }
}

/// 씨를 고정한 난수(splitmix64).
struct Rand(u64);

impl Rand {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// 몇 칸 차이뿐인 두 수. 크기는 1e-16 ~ 1e15 다.
    fn pair(&mut self) -> [f64; 2] {
        let unit = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
        let v = (10f64.powi(self.below(32) as i32 - 16) * (1.0 + unit * 9.0)).min(1e15);
        let v = if self.below(2) == 0 { -v } else { v };
        [v, (0..=self.below(40)).fold(v, |w, _| w.next_up())]
    }
}

/// 몇 칸 차이뿐인 수로 만든 축: 눈금은 값을 담고(간격의 1만분의 1 까지는 보이지 않는다), 그 차트의 점·막대·격자선도 그림 영역 안이다.
#[test]
fn near() {
    within(120, || {
        let (mut r, plot) = (Rand(901), Plot::new());
        let mut fixed = 0;
        for i in 0..300_000 {
            let [v, w] = r.pair();
            let ticks = nice_ticks(v, w);
            let (a, b, c, _) = settle_ticks(v, w, ticks);
            fixed += usize::from((a, b, c) != (ticks.0, ticks.1, ticks.2));
            assert!(a <= v + c * 1e-4 && b >= w - c * 1e-4 && tick_walk(a, b, c), "{v:e} {w:e}: 눈금 {a:e}~{b:e}(간격 {c:e})");
            let n = 2 + r.below(8) as i64;
            let (a, c, _) = align_ticks(n, -1, v, w);
            assert!(a <= v + c * 1e-4 && a + n as f64 * c >= w - c * 1e-4, "보조 축 {n}칸 {v:e} {w:e}: {a:e}(간격 {c:e})");
            if i % 20 != 0 {
                continue;
            }
            let [v2, w2] = r.pair();
            let kind = ["line", "axis2", "scatter", "bubble"][i / 20 % 4];
            let b = if kind == "axis2" { [w2, v2] } else { [v2, w2] };
            let bad = plot.outside(&draw(kind, "line", [v, w], b, [1.0, 9.0]));
            assert_eq!(bad, None, "{kind} {v:e} {w:e} · {v2:e} {w2:e}");
        }
        assert!((10_000..250_000).contains(&fixed), "고친 축의 수가 이상함: {fixed}");
        // 전에는 끝나는 축이라 그대로 두어 점이 그림 밖으로 나갔다
        for kind in ["line", "axis2", "scatter", "bubble"] {
            let v = [98.00000000000003, 97.99999999999999];
            assert_eq!(plot.outside(&draw(kind, "line", v, v, [1.0, 9.0])), None, "{kind}");
        }
    });
}

/// 고른 눈금은 어떤 값에서도 끝나고 폭이 있다. 값을 담는 눈금은 바꾸지 않는다.
#[test]
fn settle() {
    within(60, || {
        const MAX: f64 = f64::MAX;
        let mut pairs = Vec::new();
        let two = |n: i32| 2f64.powi(n);
        for v in [0.0, 1.0, 1e-7, two(49), two(50) - 0.25, 1e15, 8e15, two(53), 1e18, 1e300, MAX / 4.0] {
            for n in [0, 1, 2, 3, 5, 6, 7, 40, 1000] {
                let up = (0..n).fold(v, |w: f64, _| w.next_up());
                pairs.extend([(v, up), (-up, -v)]);
            }
        }
        let (nan, inf) = (f64::NAN, f64::INFINITY);
        pairs.extend([(-MAX, MAX), (0.0, inf), (-inf, inf), (nan, 1.0), (nan, nan), (inf, inf)]);
        for (lo, hi) in pairs {
            let finite = lo.abs() < 1e301 && hi.abs() < 1e301;
            let ticks = nice_ticks(lo, hi);
            let got = settle_ticks(lo, hi, ticks);
            assert!(tick_walk(got.0, got.1, got.2) && got.3 <= 6, "{lo:e} {hi:e}: {got:?}");
            // 값과 마지막 격자선을 담는가
            let covers = |(a, b, c, _): (f64, f64, f64, usize)| {
                let last = a + ((b - a) / c).round() * c;
                a <= lo + c * 1e-4 && b >= hi.max(last) - c * 1e-4
            };
            assert!(!finite || covers(got), "{lo:e} {hi:e}: {got:?} 가 값을 담지 않음");
            // f64 몇 칸 차이뿐이면 간격을 더해 간 격자선이 축 끝을 넘어 고치기도 한다
            let keep = tick_walk(ticks.0, ticks.1, ticks.2) && covers(ticks) && hi - lo > 1e-12 * hi.abs().max(lo.abs());
            assert!(!keep || got == ticks, "{lo:e} {hi:e}: 쓸 수 있는 눈금이 바뀜");
            for n in [1, 4, 6, 9] {
                let (a, c, _) = align_ticks(n, 0, lo, hi);
                assert!(!finite || span(a, a + n as f64 * c, c), "align_ticks({n}) {lo:e} {hi:e}: {a:e} {c:e}");
            }
        }
    });
}
