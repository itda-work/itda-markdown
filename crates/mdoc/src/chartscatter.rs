//! 산점도·버블(1.11). 표 꼴은 라벨 | x | y [| 크기] 이다: 첫 열은 점 라벨, 둘째·셋째 열이 x·y, 버블의 넷째 열이 크기다.
//! 축 제목은 그 열의 머리 칸이다. 항목이 같은 간격으로 놓이는 `draw_xy` 와 달리 x 도 연속 축이라 데이터 모델과 그리기를 따로 둔다.
//! 점 집합 하나(색 s1)이고, 선으로 잇지 않는다.

use crate::chart::{Cell, Chart, Parsed, Units, Warns, cell_text, clip, max_of, parse_chart_number, quote_clip};
use crate::chartsvg::{
    CV_W, FS_AXIS, FS_LEGEND, FS_VAL, Svgw, ValLab, delay, f1, fit_text, fmt_num, fmt_val, nice_ticks, nice_up, overlaps,
    settle_ticks, step_dec, svg_open, text_w, tick_cover, tick_span, tick_walk,
};
use crate::gomath::{max, min};

// 상한(실측). 넘으면 앞의 것만 그리고 경고한다. 산점도 200점(반지름 2.5)은 분포가 읽히고 SVG 가 약 28KB 다.
// 버블은 고르게 흩어진 40개에서 라벨 36개가 자리를 얻었지만, 몰린 60개는 한 덩어리가 되어 라벨이 22개뿐이었다.
pub const CHART_MAX_POINTS: usize = 200;
pub const CHART_MAX_BUBBLES: usize = 40;

// 버블 반지름: 가장 큰 크기가 BUBBLE_R_MAX, 넓이가 크기에 비례한다(r = BUBBLE_R_MAX·√(v/최대)). BUBBLE_R_MIN 보다 작으면 그만큼으로
// 그린다 — 최대의 약 0.5% 보다 작은 값만 해당하고, 보이지 않게 되는 것을 막는다(그 값들의 넓이 비례는 깨진다).
const BUBBLE_R_MAX: f64 = 22.0;
const BUBBLE_R_MIN: f64 = 1.5;

/// 산점도·버블의 데이터.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartScatter {
    /// x · y · 크기(버블만)
    pub cols: [ChartCol; 3],
    pub points: Vec<ChartPoint>,
}

/// 산점도의 한 열(축).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartCol {
    /// 머리 칸 — 축 제목
    pub name: Vec<u8>,
    /// 값이 모두 % 다
    pub percent: bool,
    /// 값 글자의 소수 자리(3 까지)
    pub decimals: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartPoint {
    pub label: Vec<u8>,
    /// x · y · 크기
    pub v: [f64; 3],
    /// 표의 행 차례(0 부터) — 움직임 차례
    pub row: usize,
}

const COL_NAMES: [&str; 3] = ["x", "y", "크기"];

impl ChartScatter {
    /// 열 k 의 값 글자(단위가 % 면 붙인다).
    fn col_text(&self, k: usize, v: f64) -> String {
        fmt_val(v, self.cols[k].decimals) + self.percent(k)
    }

    fn percent(&self, k: usize) -> &'static str {
        if self.cols[k].percent { "%" } else { "" }
    }

    /// 점의 `<title>`("본점 · 매출: 120 · 이익: 14 · 직원 수: 35").
    fn tip_point(&self, p: &ChartPoint, bubble: bool) -> Vec<u8> {
        let mut t = p.label.clone();
        for (k, col) in self.cols.iter().enumerate().take(if bubble { 3 } else { 2 }) {
            if !t.is_empty() {
                t.extend_from_slice(" · ".as_bytes());
            }
            t.extend_from_slice(if col.name.is_empty() { COL_NAMES[k].as_bytes() } else { &col.name });
            t.extend_from_slice(b": ");
            t.extend_from_slice(self.col_text(k, p.v[k]).as_bytes());
        }
        t
    }
}

/// 산점도·버블의 표를 읽는다. 열이 모자라거나 그릴 점이 없으면 경고하고 `None` — 표 그대로다.
/// x·y(버블은 크기도) 중 하나라도 빈 행은 뺀다(경고 없음 — 빈 칸은 빈 값이다). 읽지 못한 칸은 경고하고 빈 값으로 둔다.
/// 버블의 크기가 음수면 경고하고 빼고, 0 이면 넓이가 없으므로 경고 없이 뺀다(원 조각의 0 과 같다).
pub(crate) fn read_scatter(ch: &mut Chart, w: &mut Warns, header: &[Vec<u8>], mut rows: &[Vec<Cell>]) -> Option<()> {
    let typ = ch.chart_type;
    let bubble = typ == "bubble";
    let (need, limit, cols) = if bubble {
        (4, CHART_MAX_BUBBLES, "라벨·x·y·크기 네 열")
    } else {
        (3, CHART_MAX_POINTS, "라벨·x·y 세 열")
    };
    if header.len() < need {
        w.add(format!("{typ} 은 {cols}이 있어야 해 차트를 그리지 않고 표로 둠"));
        return None;
    }
    if header.len() > need {
        w.add(format!("{typ} 은 {cols}만 써 {} 번째 열부터는 그리지 않음", need + 1));
    }
    if !ch.unit.is_empty() {
        // 축이 둘(버블은 셋)이라 단위 하나로 정해지지 않는다 — 단위는 열 머리글(축 제목)에 적는다
        w.add(format!("{typ} 에는 unit 을 쓰지 않아 무시함(단위는 열 머리글에 — 예: 매출(억 원))"));
        ch.unit.clear();
    }
    if rows.len() > limit {
        w.add(format!("점이 {} 개라 앞의 {limit} 개만 그림", rows.len()));
        rows = &rows[..limit];
    }
    let mut sc = ChartScatter::default();
    let nc = need - 1;
    for k in 0..nc {
        sc.cols[k].name = header[k + 1].clone();
    }
    let mut units: [Units; 3] = Default::default();
    for (row_at, row) in rows.iter().enumerate() {
        let label = row.first().map(|c| cell_text(&c.text)).unwrap_or_default();
        let mut p = ChartPoint { label, v: [0.0; 3], row: row_at };
        let mut ok = true;
        for (k, unit) in units.iter_mut().enumerate().take(nc) {
            let cell = row.get(k + 1);
            let raw = cell.map(|c| cell_text(&c.text)).unwrap_or_default();
            match parse_chart_number(&raw, b"") {
                Parsed::Number(n) => {
                    sc.cols[k].decimals = sc.cols[k].decimals.max(n.decimals.min(3));
                    unit.count(n.percent, &raw);
                    p.v[k] = n.value;
                }
                Parsed::Empty => ok = false,
                Parsed::Bad => {
                    if let Some(cell) = cell {
                        w.bad_value(cell, &raw);
                    }
                    ok = false;
                }
            }
        }
        if !ok {
            continue; // 한 좌표라도 비면 그 점은 없다
        }
        if bubble && p.v[2] < 0.0 {
            w.add(format!("버블 크기는 음수를 그리지 못해 {} 를 뺌", quote_clip(&p.label)));
            continue;
        }
        if bubble && p.v[2] == 0.0 {
            continue; // 넓이 0 — 그릴 것이 없다
        }
        sc.points.push(p);
    }
    // 열마다 % 추론과 단위 혼합 경고
    for (k, u) in units.iter().enumerate().take(nc) {
        if u.pct > 0 && u.plain == 0 {
            sc.cols[k].percent = true;
        } else if u.pct > 0 {
            // 열 이름은 따옴표 없이 그대로 적는다 — UTF-8 이 아닌 바이트도 그대로 나간다
            let mut m = format!("{} 열(", COL_NAMES[k]).into_bytes();
            m.extend_from_slice(&clip(&sc.cols[k].name));
            let (a, b) = (quote_clip(&u.pct_ex), quote_clip(&u.plain_ex));
            m.extend_from_slice(
                format!(")의 값에 % 를 붙인 칸({a})과 붙이지 않은 칸({b})이 섞여 단위 없이 그림(% 를 모두 붙인다)").as_bytes(),
            );
            w.add(m);
        }
    }
    if sc.points.is_empty() {
        w.add(format!(
            ":::chart 의 표에 {} 를 모두 읽을 수 있는 행이 없어 차트를 그리지 않음",
            if bubble { "x·y·크기" } else { "x·y" }
        ));
        return None;
    }
    ch.scatter = Some(sc);
    Some(())
}

/// 크기 v 의 반지름 — 넓이가 크기에 비례(최대 vmax 가 `BUBBLE_R_MAX`).
fn bubble_r(v: f64, vmax: f64) -> f64 {
    if vmax > 0.0 && v > 0.0 { max(BUBBLE_R_MIN, BUBBLE_R_MAX * (v / vmax).sqrt()) } else { BUBBLE_R_MIN }
}

/// 축 하나의 눈금.
#[derive(Clone, Copy)]
struct Axis {
    lo: f64,
    hi: f64,
    step: f64,
    dec: usize,
}

impl Axis {
    /// 값의 자리(축 길이에 대한 비).
    fn at(&self, v: f64) -> f64 {
        (v - self.lo) / (self.hi - self.lo)
    }
}

/// 산점도·버블이다. x·y 모두 연속 축(보기 좋은 눈금)이고, 0 포함은 꺾은선의 규칙(0 에 가까우면 0 부터)이다.
/// 버블은 원이 그림 영역 밖으로 나가지 않도록 그쪽 눈금을 한 칸씩 넓힌다. 점 라벨은 겹치지 않는 자리(오른쪽·왼쪽·위·아래)에만 적는다.
pub(crate) fn draw_scatter(ch: &Chart, sc: &ChartScatter) -> Svgw {
    let bubble = ch.chart_type == "bubble";
    let pts = &sc.points;
    let n = pts.len();
    let vmax = if bubble { max_of(pts.iter().map(|p| p.v[2])) } else { 0.0 };
    let r_of = |p: &ChartPoint| match bubble {
        true => bubble_r(p.v[2], vmax),
        false if n > 60 => 2.5,
        false => 3.5,
    };

    // 머리 줄: 왼쪽에 y 축 제목, 버블은 오른쪽에 크기 범례
    let mut head_h = 20.0;
    let (legend, leg_w) = if bubble {
        head_h = 52.0; // 2·BUBBLE_R_MAX + 8
        size_legend(sc, vmax, head_h)
    } else {
        (Svgw::default(), 0.0)
    };
    // y 축 제목은 범례 왼쪽에 들면 그 줄에, 들지 않으면 범례 아래 줄에 따로 둔다
    let y_title = &sc.cols[1].name;
    if leg_w > 0.0 && text_w(y_title, FS_AXIS) + 16.0 > CV_W - leg_w {
        head_h += 18.0;
    }
    let y_title = fit_text(y_title, FS_AXIS, CV_W);

    let y0 = head_h + 10.0;
    let y1 = y0 + 230.0;
    let range = [0, 1].map(|k| {
        let mut lo = pts.iter().fold(f64::INFINITY, |a, p| min(a, p.v[k]));
        let mut hi = pts.iter().fold(f64::NEG_INFINITY, |a, p| max(a, p.v[k]));
        if lo > 0.0 && lo <= hi * 0.5 || hi < 0.0 && hi >= lo * 0.5 {
            (lo, hi) = (min(lo, 0.0), max(hi, 0.0));
        }
        (lo, hi)
    });
    let mut t = range.map(|(lo, hi)| {
        let (lo, hi, step, dec) = nice_ticks(lo, hi);
        Axis { lo, hi, step, dec }
    });
    // x 눈금은 칸 수를 세어 돌므로 폭만 있으면 끝난다. y 눈금은 간격을 더해 가며 돈다.
    // 한 축이라도 고치는 차트는 다른 축도 점을 담게 한다
    let mut fixed = false;
    let mut settle = |t: &mut [Axis; 2]| {
        let ok = [tick_span(t[0].lo, t[0].hi, t[0].step), tick_walk(t[1].lo, t[1].hi, t[1].step)];
        fixed |= !ok[0] || !ok[1];
        for ((a, (lo, hi)), ok) in t.iter_mut().zip(range).zip(ok) {
            let keep = ok && (!fixed || tick_walk(a.lo, a.hi, a.step) && tick_cover(lo, hi, a.lo, a.hi, a.step));
            (a.lo, a.hi, a.step, a.dec) = settle_ticks(keep, lo, hi, (a.lo, a.hi, a.step, a.dec));
        }
    };
    settle(&mut t);
    let tick_text = |t: &[Axis; 2], k: usize, v: f64| fmt_num(v, t[k].dec) + sc.percent(k);
    let layout = |t: &[Axis; 2]| {
        let mut tick_w = 0.0;
        let mut v = t[1].lo;
        while v <= t[1].hi + t[1].step / 2.0 {
            tick_w = max(tick_w, text_w(tick_text(t, 1, v).as_bytes(), FS_AXIS));
            v += t[1].step;
        }
        let half = |v: f64| text_w(tick_text(t, 0, v).as_bytes(), FS_AXIS) / 2.0 + 2.0;
        // 왼쪽: y 눈금 글자, 그리고 가운데 맞춤인 첫 x 눈금 글자의 반
        (max(tick_w + 10.0, half(t[0].lo)), CV_W - max(6.0, half(t[0].hi)))
    };
    let xv = |t: &[Axis; 2], (x0, x1): (f64, f64), v: f64| x0 + t[0].at(v) * (x1 - x0);
    let yv = |t: &[Axis; 2], v: f64| y1 - t[1].at(v) * (y1 - y0);
    let mut span = layout(&t);
    if bubble {
        // 원이 그림 영역 밖으로 나가면 그쪽 눈금을 한 칸 넓힌다(넓히면 비율이 줄어 몇 번이면 든다)
        for _ in 0..6 {
            let (mut left, mut right, mut bottom, mut top) = (false, false, false, false);
            for p in pts {
                let r = r_of(p);
                let (cx, cy) = (xv(&t, span, p.v[0]), yv(&t, p.v[1]));
                left |= cx - r < span.0 - 0.01;
                right |= cx + r > span.1 + 0.01;
                bottom |= cy + r > y1 + 0.01;
                top |= cy - r < y0 - 0.01;
            }
            if !(left || right || bottom || top) {
                break;
            }
            for (a, lo, hi) in [(0, left, right), (1, bottom, top)] {
                if lo {
                    t[a].lo -= t[a].step;
                }
                if hi {
                    t[a].hi += t[a].step;
                }
            }
            settle(&mut t);
            span = layout(&t);
        }
    }
    let (t, (x0, x1)) = (t, span);
    let xv = |v: f64| xv(&t, span, v);
    let yv = |v: f64| yv(&t, v);
    let tick_text = |k: usize, v: f64| tick_text(&t, k, v);
    let gl = |v: f64, step: f64| if v.abs() < step / 1e6 { "gl zero" } else { "gl" };

    let mut s = Svgw::default();
    svg_open(&mut s, ch, CV_W, y1 + 44.0);
    s.append(&legend);
    s.label(0.0, head_h - 4.0, FS_AXIS, "start", "unit axt", &y_title);
    // 눈금·격자: 가로선(y 눈금)·세로선(x 눈금)
    s.open("g", &[("class", &"grid")]);
    let mut v = t[1].lo;
    while v <= t[1].hi + t[1].step / 2.0 {
        let y = yv(v);
        s.leaf("line", b"", &[("x1", &f1(x0)), ("y1", &f1(y)), ("x2", &f1(x1)), ("y2", &f1(y)), ("class", &gl(v, t[1].step))]);
        s.label(x0 - 6.0, y + 4.0, FS_AXIS, "end", "tick", tick_text(1, v));
        v += t[1].step;
    }
    let nx = ((t[0].hi - t[0].lo) / t[0].step).round() as i64 + 1;
    let x_at = |k: i64| t[0].lo + k as f64 * t[0].step;
    let mut every = 1;
    if nx > 1 {
        let gap = (x1 - x0) / (nx - 1) as f64;
        let max_w = max_of((0..nx).map(|k| text_w(tick_text(0, x_at(k)).as_bytes(), FS_AXIS)));
        every = (((max_w + 8.0) / gap).ceil() as i64).max(1);
    }
    for k in 0..nx {
        let v = x_at(k);
        let x = xv(v);
        s.leaf("line", b"", &[("x1", &f1(x)), ("y1", &f1(y0)), ("x2", &f1(x)), ("y2", &f1(y1)), ("class", &gl(v, t[0].step))]);
        if k % every == 0 {
            s.label(x, y1 + 16.0, FS_AXIS, "middle", "tick", tick_text(0, v));
        }
    }
    s.close("g");

    // 점: 버블은 큰 것부터(작은 원이 큰 원에 가리지 않게)
    let mut order: Vec<usize> = (0..n).collect();
    if bubble {
        order.sort_by(|&a, &b| pts[b].v[2].total_cmp(&pts[a].v[2]));
    }
    let cls = if bubble { "dot bub s1 " } else { "dot sc s1 " };
    s.open("g", &[("class", &"marks")]);
    for p in order.iter().map(|&i| &pts[i]) {
        let (cx, cy) = (xv(p.v[0]), yv(p.v[1]));
        let attrs: [(&str, &dyn AsRef<[u8]>); 4] =
            [("cx", &f1(cx)), ("cy", &f1(cy)), ("r", &f1(r_of(p))), ("class", &format!("{cls}{}", delay(p.row)))];
        s.leaf("circle", &sc.tip_point(p, bubble), &attrs);
    }
    s.close("g");

    if ch.labels {
        let at: Vec<[f64; 3]> = pts.iter().map(|p| [xv(p.v[0]), yv(p.v[1]), r_of(p)]).collect();
        point_labels(&mut s, pts, &at, &order, [x0, y0, y1]);
    }

    // x 축 제목(가운데, 눈금 아래)
    let title = fit_text(&sc.cols[0].name, FS_AXIS, x1 - x0);
    s.label((x0 + x1) / 2.0, y1 + 36.0, FS_AXIS, "middle", "unit axt", title);
    s.close("svg");
    s
}

/// 버블의 크기 범례(가장 큰 값과 그 4분의 1 쯤의 보기 좋은 값)와 그 너비.
fn size_legend(sc: &ChartScatter, vmax: f64, head_h: f64) -> (Svgw, f64) {
    let base = head_h - 2.0;
    // 작은 원은 최대의 4분의 1 이상 2분의 1 이하인 보기 좋은 값(1·2·2.5·5 × 10ⁿ) — 그 값의 자리로 적는다(2.5 를 "3" 으로 반올림하지 않게)
    let mut q = nice_up(vmax / 4.0);
    if (q / vmax).is_infinite() {
        q = vmax; // vmax/4 가 0 이 될 만큼 작다(1e-323) — 반지름이 무한이 되지 않게
    }
    let qt = fmt_val(q, sc.cols[2].decimals.max(step_dec(q))) + sc.percent(2);
    let items = [(BUBBLE_R_MAX, sc.col_text(2, vmax)), (bubble_r(q, vmax), qt)];
    let mut leg_w = 0.0;
    for (r, t) in &items {
        leg_w += 2.0 * r + 4.0 + text_w(t.as_bytes(), FS_AXIS) + 12.0;
    }
    // 이름은 원·값 글자가 남긴 자리 안으로(긴 값 둘이면 이름이 줄어든다 — 범례가 그림 너비를 넘지 않게)
    let name = ["넓이: ".as_bytes(), &sc.cols[2].name].concat();
    let name = fit_text(&name, FS_LEGEND, max(30.0, min(170.0, CV_W - leg_w - 10.0)));
    let name_w = text_w(&name, FS_LEGEND) + 10.0;
    leg_w += name_w;
    let mut x = CV_W - leg_w;
    let mut s = Svgw::default();
    s.open("g", &[("class", &"legend")]);
    s.label(x, base - 4.0, FS_LEGEND, "start", "lg", &name);
    x += name_w;
    for (r, t) in &items {
        s.leaf("circle", b"", &[("cx", &f1(x + r)), ("cy", &f1(base - r)), ("r", &f1(*r)), ("class", &"sw bub s1")]);
        x += 2.0 * r + 4.0;
        s.label(x, base - 4.0, FS_AXIS, "start", "tick", t);
        x += text_w(t.as_bytes(), FS_AXIS) + 12.0;
    }
    s.close("g");
    (s, leg_w)
}

/// 점 라벨: 그림 영역 안에서 다른 라벨·점 가운데와 겹치지 않는 첫 자리(오른쪽 → 왼쪽 → 위 → 아래), 없으면 적지 않는다(`<title>` 에는 있다).
/// `at` 은 점마다의 가운데와 반지름이다.
fn point_labels(s: &mut Svgw, pts: &[ChartPoint], at: &[[f64; 3]], order: &[usize], [x0, y0, y1]: [f64; 3]) {
    let obst: Vec<[f64; 4]> = at
        .iter()
        .map(|&[cx, cy, r]| {
            let ro = min(r, 5.0) + 1.0;
            [cx - ro, cy - ro, cx + ro, cy + ro]
        })
        .collect();
    let mut placed: Vec<(ValLab, &[u8])> = Vec::new();
    for &i in order {
        let p = &pts[i];
        if p.label.is_empty() {
            continue;
        }
        let text = fit_text(&p.label, FS_VAL, 110.0);
        let [cx, cy, r] = at[i];
        let spots = [
            (cx + r + 3.0, cy + 3.96, "start"),
            (cx - r - 3.0, cy + 3.96, "end"),
            (cx, cy - r - 4.0, "middle"),
            (cx, cy + r + FS_VAL + 2.0, "middle"),
        ];
        for (x, y, anchor) in spots {
            let lab = ValLab { x, y, anchor, class: format!("val plab {}", delay(p.row)), text: text.clone() };
            let b = lab.bounds();
            if b[0] < x0 + 1.0 || b[2] > CV_W || b[1] < y0 - 6.0 || b[3] > y1 - 1.0 {
                continue;
            }
            let hit = obst.iter().enumerate().any(|(j, o)| j != i && overlaps(&b, o, 0.0))
                || placed.iter().any(|(q, _)| overlaps(&b, &q.bounds(), 2.0));
            if !hit {
                placed.push((lab, &p.label));
                break;
            }
        }
    }
    if placed.is_empty() {
        return;
    }
    s.open("g", &[("class", &"vals")]);
    for (l, full) in &placed {
        s.open_text(l.x, l.y, FS_VAL, l.anchor, &l.class);
        s.text(&l.text);
        if l.text != *full {
            s.title(full);
        }
        s.close("text");
    }
    s.close("g");
}
