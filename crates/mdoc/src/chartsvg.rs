//! 차트를 인라인 SVG 로 그린다(1.11). 쓰는 요소·속성은 아래 [`Svgw`] 가 내는 것뿐이다:
//!   요소 svg·g·rect·path·line·circle·text·tspan·title
//!   속성 viewBox·class·role·aria-label·x·y·width·height·rx·d·x1·y1·x2·y2·cx·cy·r·text-anchor·font-size·font-weight·pathLength
//! style·이벤트 속성·url()·외부 참조(href)를 쓰지 않는다. 글자는 모두 이스케이프한다. 색은 클래스(s1…s8)로 테마 토큰을 따른다.
//!
//! 좌표는 너비 600 의 viewBox 다. SVG 는 너비 100% 로 늘어나므로 A4(본문 약 166mm)에서 글자 12 ≈ 9.4pt, 슬라이드에서는
//! 비례해 커진다. 글자 너비는 잴 수 없어 어림한다(한글 1em, 숫자·영문 약 0.58em).
//!
//! 움직임을 위한 표지(클래스): 막대 col(음수는 neg — 호스트 앱 창 틀 CSS 의 .bar 같은 이름과 겹치지 않게)·쌓은 묶음 stack·선 line(pathLength=1 —
//! 혼합 차트의 선 테두리 line halo 도 선과 함께 그려진다)·점 dot·면 area·원 조각 slice·값 val, 혼합 차트의 선 계열(선·점·범례 표식) cl,
//! 항목 차례 d0…d15, 보조 축의 오른쪽 눈금 tick ax2(움직이지 않는다), 기준선 ref(점선 ref-line·라벨 ref-lab — 움직이지 않는다, 점선은
//! base.css 의 .ref-line 이 정하고 움직임의 .line 과 겹치지 않는다). 화면(base.css 의 차트 움직임 — 호스트 앱이 chart-wait·chart-play 를
//! 붙인다)이 이 클래스로 움직이고, 인쇄·PDF·움직임 줄이기에서는 아무것도 하지 않는다(다 그려진 모습).
//!
//! 소수 계산은 Go 판이 적은 차례를 그대로 따른다 — 묶는 차례가 바뀌면 반올림한 좌표가 갈린다. Go 가 상수끼리 미리 셈한 값
//! (`fsVal*0.36` = 3.96 등)은 셈한 값을 적는다.

use std::f64::consts::{FRAC_PI_2, PI};

use goldmark::ast::{NodeId, WalkStatus};
use goldmark::renderer::RenderContext;
use goldmark::util::escape_html;

use crate::chart::{Chart, ChartRef, ChartSeries, max_of};
use crate::chartscatter::draw_scatter;
use crate::gomath::{cos, log10, max, min, pow10, sin};
use crate::gotext::to_string;
use crate::render::{HtmlRenderer, data_attrs};

pub(crate) const CV_W: f64 = 600.0;
/// 눈금·항목 글자
pub(crate) const FS_AXIS: f64 = 12.0;
/// 값 글자
pub(crate) const FS_VAL: f64 = 11.0;
pub(crate) const FS_LEGEND: f64 = 12.0;

/// 차트의 `<figure>`. `data_attrs` 는 노드에 붙은 속성(data-line)을 적은 글(` data-line="3"`, 없으면 빈 글)이다.
/// 자식(table=below 의 표, 설명 문단)은 그림 뒤에 그대로 낸다.
pub fn chart_html(ch: &Chart, data_attrs: &[u8]) -> Vec<u8> {
    let mut w = Svgw::default();
    let class = [&["chart", &format!("chart-{}", ch.chart_type)], &ch.classes.iter().map(|c| &**c).collect::<Vec<_>>()[..]]
        .concat()
        .join(" ");
    w.raw(b"<figure class=\"");
    w.text(class);
    w.raw(b"\"");
    if !ch.id.is_empty() {
        w.raw(b" id=\"");
        w.text(&ch.id);
        w.raw(b"\"");
    }
    w.raw(data_attrs);
    w.raw(b">\n");
    w.append(&draw_chart(ch));
    if !ch.caption.is_empty() {
        w.raw(b"\n<figcaption>");
        w.text(&ch.caption);
        w.raw(b"</figcaption>");
    }
    w.raw(b"\n</figure>\n");
    w.0
}

impl HtmlRenderer {
    pub(crate) fn chart(&self, n: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if entering {
            let at = cx.out.len();
            data_attrs(cx, n);
            let attrs = cx.out.split_off(at);
            if let Some(ch) = cx.tree.ext::<Chart>(n) {
                cx.out.extend(chart_html(ch, &attrs));
            }
        }
        WalkStatus::Continue
    }
}

// ---- SVG 쓰개

/// 속성 하나. 값은 글이나 바이트다.
type Attr<'a> = (&'a str, &'a dyn AsRef<[u8]>);

#[derive(Default)]
pub(crate) struct Svgw(Vec<u8>);

impl Svgw {
    fn raw(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }

    pub(crate) fn append(&mut self, other: &Svgw) {
        self.raw(&other.0);
    }

    /// 빈 값의 속성은 적지 않는다(aria-label 말고).
    pub(crate) fn open(&mut self, tag: &str, attrs: &[Attr]) {
        self.raw(b"<");
        self.raw(tag.as_bytes());
        for (k, v) in attrs {
            let v = v.as_ref();
            if v.is_empty() && *k != "aria-label" {
                continue;
            }
            self.raw(b" ");
            self.raw(k.as_bytes());
            self.raw(b"=\"");
            self.text(v);
            self.raw(b"\"");
        }
        self.raw(b">");
    }

    pub(crate) fn close(&mut self, tag: &str) {
        self.raw(b"</");
        self.raw(tag.as_bytes());
        self.raw(b">");
    }

    pub(crate) fn text(&mut self, t: impl AsRef<[u8]>) {
        self.raw(&escape_html(t.as_ref()));
    }

    pub(crate) fn title(&mut self, t: &[u8]) {
        self.raw(b"<title>");
        self.text(t);
        self.raw(b"</title>");
    }

    /// 자식 없는 요소다. tip 이 있으면 `<title>`(마우스를 올리면 보이는 값)을 단다.
    pub(crate) fn leaf(&mut self, tag: &str, tip: &[u8], attrs: &[Attr]) {
        self.open(tag, attrs);
        if !tip.is_empty() {
            self.title(tip);
        }
        self.close(tag);
    }

    pub(crate) fn open_text(&mut self, x: f64, y: f64, size: f64, anchor: &str, class: &str) {
        let (x, y, size) = (f1(x), f1(y), f1(size));
        self.open("text", &[("x", &x), ("y", &y), ("font-size", &size), ("text-anchor", &anchor), ("class", &class)]);
    }

    #[allow(clippy::too_many_arguments)] // Go 의 label 과 같은 차례
    pub(crate) fn label(&mut self, x: f64, y: f64, size: f64, anchor: &str, class: &str, t: impl AsRef<[u8]>) {
        self.open_text(x, y, size, anchor, class);
        self.text(t);
        self.close("text");
    }

    fn val(&mut self, l: &ValLab) {
        self.label(l.x, l.y, FS_VAL, l.anchor, &l.class, &l.text);
    }
}

pub(crate) use diagram::f1;

// ---- 글자

/// 글자 너비 어림이다(px, 글자 크기 size).
pub(crate) fn text_w(s: &[u8], size: f64) -> f64 {
    diagram::text_w(&to_string(s), size)
}

/// 값 글자(`FS_VAL`)의 오른쪽 끝 어림이다(text-anchor 에 따라).
fn text_right(x: f64, anchor: &str, t: &[u8]) -> f64 {
    let w = text_w(t, FS_VAL);
    match anchor {
        "start" => x + w,
        "middle" => x + w / 2.0,
        _ => x,
    }
}

/// 너비 width 에 들도록 뒤를 …로 줄인다.
pub fn fit_text(s: &[u8], size: f64, width: f64) -> Vec<u8> {
    if text_w(s, size) <= width {
        return s.to_vec();
    }
    let r = to_string(s);
    for (i, _) in r.char_indices().skip(1).collect::<Vec<_>>().into_iter().rev() {
        let t = format!("{}…", r[..i].trim());
        if diagram::text_w(&t, size) <= width {
            return t.into_bytes();
        }
    }
    "…".into()
}

/// 두 줄로 나눈다(공백이 있으면 가운데에 가까운 공백에서, 없으면 글자 수 절반에서). 줄마다 너비에 맞게 줄인다.
pub fn wrap2(s: &[u8], size: f64, width: f64) -> Vec<Vec<u8>> {
    let whole = text_w(s, size);
    if whole <= width {
        return vec![s.to_vec()];
    }
    let r = to_string(s);
    let w = |t: &str| diagram::text_w(t, size);
    let (mut cut, mut best) = (0, f64::MAX);
    for (i, _) in r.match_indices(' ') {
        let d = (w(&r[..i]) - w(&r[i + 1..])).abs();
        if d < best {
            (cut, best) = (i, d);
        }
    }
    let (a, b) = if cut > 0 {
        (&r[..cut], &r[cut + 1..])
    } else {
        let half = r.chars().count() / 2;
        let ends = r.char_indices().map(|(i, _)| i).skip(half);
        r.split_at(ends.into_iter().find(|&i| w(&r[..i]) >= whole / 2.0).unwrap_or(r.len()))
    };
    vec![fit_text(a.as_bytes(), size, width), fit_text(b.as_bytes(), size, width)]
}

// ---- 숫자

fn zero_text(s: &str) -> bool {
    s.bytes().all(|b| matches!(b, b'-' | b'0' | b'.' | b','))
}

pub fn fmt_num(v: f64, dec: usize) -> String {
    // Go 의 FormatFloat 는 무한대를 +Inf 로 적고, 그 글자도 아래의 쉼표·부호를 거친다
    let s = if v.is_infinite() { "+Inf".to_owned() } else { format!("{:.dec$}", v.abs()) };
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::new();
    for (i, c) in int.char_indices() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push('.');
        out.push_str(frac);
    }
    if v < 0.0 && !zero_text(&out) {
        out.insert(0, '-');
    }
    out
}

/// 값 글자다: 소수 자리 dec 로 적되, 0 이 아닌 값이 0 으로 보이면(0.0004 를 3자리로 "0.000") 첫 유효 숫자가 보일 때까지
/// 그 값만 자리를 늘린다(6 까지) — 다른 값의 자리는 그대로다.
pub fn fmt_val(v: f64, dec: usize) -> String {
    let mut s = fmt_num(v, dec);
    for d in dec + 1..=6 {
        if v == 0.0 || !zero_text(&s) {
            break;
        }
        s = fmt_num(v, d);
    }
    s
}

/// `<title>` 뒤에 붙는 단위: % 는 붙이고 나머지는 띄운다.
fn push_unit(t: &mut Vec<u8>, unit: &[u8]) {
    if !unit.is_empty() && unit != b"%" {
        t.push(b' ');
    }
    t.extend_from_slice(unit);
}

impl Chart {
    fn val_text(&self, v: f64) -> String {
        self.val_text_ax(0, v)
    }

    /// 축 ax(0 왼쪽·1 오른쪽)의 단위·소수 자리로 적은 값 글자다.
    fn val_text_ax(&self, ax: usize, v: f64) -> String {
        let (unit, dec) = self.unit_of(ax);
        fmt_val(v, dec) + percent(unit)
    }

    fn tip(&self, cat: &[u8], series: &[u8], v: f64) -> Vec<u8> {
        self.tip_ax(cat, series, 0, v)
    }

    /// 축 ax 의 단위로 적은 `<title>` 이다("1분기 · 이익률: 8.2%").
    fn tip_ax(&self, cat: &[u8], series: &[u8], ax: usize, v: f64) -> Vec<u8> {
        let (unit, dec) = self.unit_of(ax);
        let mut t = cat.to_vec();
        if !series.is_empty() && (self.series.len() > 1 || self.is_pie()) && series != cat {
            t.extend_from_slice(" · ".as_bytes());
            t.extend_from_slice(series);
        }
        t.extend_from_slice(b": ");
        t.extend_from_slice(fmt_val(v, dec).as_bytes());
        push_unit(&mut t, unit);
        t
    }

    /// 기준선의 값 글자. 소수 자리는 값 글자와 ref 에 적힌 것 중 긴 쪽.
    fn ref_val(&self, r: &ChartRef) -> String {
        fmt_val(r.value, self.decimals.max(r.decimals))
    }

    /// 기준선 라벨이다("목표 40" — 라벨이 없으면 값만).
    fn ref_text(&self, r: &ChartRef) -> Vec<u8> {
        let mut t = r.label.clone();
        if !t.is_empty() {
            t.push(b' ');
        }
        t.extend_from_slice((self.ref_val(r) + percent(&self.unit)).as_bytes());
        t
    }

    /// 기준선의 `<title>` 이다("목표: 40 억 원").
    fn ref_tip(&self, r: &ChartRef) -> Vec<u8> {
        let mut t = if r.label.is_empty() { "기준선".into() } else { r.label.clone() };
        t.extend_from_slice(b": ");
        t.extend_from_slice(self.ref_val(r).as_bytes());
        push_unit(&mut t, &self.unit);
        t
    }

    /// 값 글자를 따로 모아 기준선·선 뒤에 내는지. 점선·선이 글자를 가로지르지 않게 한다(글자에는 종이색 테두리를 base.css 의
    /// .vals 가 준다). 기준선도 선 계열도 없으면 그림 그대로(막대 곁) 낸다.
    fn late_vals(&self) -> bool {
        self.reference.is_some() || self.line.is_some()
    }
}

/// 눈금·값 글자에 붙는 단위. % 만 붙는다.
fn percent(unit: &[u8]) -> &'static str {
    if unit == b"%" { "%" } else { "" }
}

fn flush_vals(s: &mut Svgw, late: &Svgw) {
    if late.0.is_empty() {
        return;
    }
    s.open("g", &[("class", &"vals")]);
    s.append(late);
    s.close("g");
}

/// 기준선이다: 종이색 테두리 선(ref-halo — 같은 색 막대 위에서도 점선이 보이게) 위에 점선, 그리고 라벨.
fn ref_group(s: &mut Svgw, tip: &[u8], [x1, y1, x2, y2]: [f64; 4], (lx, ly): (f64, f64), anchor: &str, lab: &[u8]) {
    let (x1, y1, x2, y2) = (f1(x1), f1(y1), f1(x2), f1(y2));
    s.open("g", &[("class", &"ref")]);
    s.leaf("line", b"", &[("x1", &x1), ("y1", &y1), ("x2", &x2), ("y2", &y2), ("class", &"ref-halo")]);
    s.leaf("line", tip, &[("x1", &x1), ("y1", &y1), ("x2", &x2), ("y2", &y2), ("class", &"ref-line")]);
    s.label(lx, ly, FS_VAL, anchor, "ref-lab", lab);
    s.close("g");
}

/// `[lo, hi]` 를 덮는 보기 좋은 눈금(1·2·2.5·5 × 10^k 간격, 4~6칸)의 처음·끝·간격·소수 자리다.
pub fn nice_ticks(mut lo: f64, mut hi: f64) -> (f64, f64, f64, usize) {
    if hi == lo {
        widen(&mut lo, &mut hi);
    }
    let raw = (hi - lo) / 5.0;
    let mag = pow10(log10(raw).floor());
    let mut step = 0.0;
    for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
        step = m * mag;
        if (hi - lo) / step <= 6.0 {
            break;
        }
    }
    let tlo = (lo / step + 1e-9).floor() * step;
    let mut thi = (hi / step - 1e-9).ceil() * step;
    if thi == tlo {
        thi = tlo + step;
    }
    (tlo, thi, step, step_dec(step))
}

/// 값이 하나뿐인 범위를 0 까지(0 이면 1 까지) 넓힌다.
fn widen(lo: &mut f64, hi: &mut f64) {
    if *hi == 0.0 {
        *hi = 1.0;
    } else if *hi > 0.0 {
        *lo = 0.0;
    } else {
        *hi = 0.0;
    }
}

/// 한 축의 눈금 수의 상한이다. 보통 축은 스무 칸을 넘지 않는다 — 셈이 어긋나도 그리기가 끝나게 하는 울타리다.
const TICK_MAX: usize = 1000;

/// 축에 폭이 있는지다. 없으면(0·NaN·무한) 좌표를 나눌 수 없다.
pub(crate) fn tick_span(tlo: f64, thi: f64, step: f64) -> bool {
    step > 0.0 && thi > tlo && !(thi - tlo).is_infinite()
}

/// 축에 폭이 있고 tlo 부터 step 씩 더해 가는 되풀이가 끝나는지다. 값이 크고 간격이 f64 의 한 칸보다 작으면 더해도 값이 그대로라
/// 끝나지 않는다.
pub fn tick_walk(tlo: f64, thi: f64, step: f64) -> bool {
    if !tick_span(tlo, thi, step) {
        return false;
    }
    let (mut n, mut v) = (0, tlo);
    while v <= thi + step / 2.0 {
        n += 1;
        if v + step == v || n > TICK_MAX {
            return false;
        }
        v += step;
    }
    true
}

/// 마지막 격자선의 값이다. 그리는 자리에 따라 간격을 더해 가거나 곱하고, 칸 수를 세거나 나눗셈으로 구하므로(반올림이 다르다)
/// 그 가운데 가장 큰 것이다.
fn tick_last(tlo: f64, thi: f64, step: f64) -> f64 {
    let (mut n, mut last, mut v) = (-1.0, tlo, tlo);
    while v <= thi + step / 2.0 {
        n += 1.0;
        last = v;
        v += step;
    }
    let k = max(n, ((thi - tlo) / step).round());
    max(last, tlo + k * step)
}

/// `tick_walk` 인 축이 값의 범위 `[lo, hi]` 와 격자선을 담는지다. 보통 축의 끝도 반올림으로 값보다 조금 안쪽일 수 있다
/// (3*0.1 > 0.3) — 간격의 10억분의 1 까지는 좌표에 보이지 않으므로 담은 것으로 본다.
pub(crate) fn tick_cover(lo: f64, hi: f64, tlo: f64, thi: f64, step: f64) -> bool {
    let slack = step * 1e-9;
    tlo <= lo + slack && thi >= max(hi, tick_last(tlo, thi, step)) - slack
}

/// keep 이 거짓인(`tick_span`·`tick_walk` 가 아닌) 눈금을 고친다 — 간격을 그 크기의 값이 나타낼 수 있는 만큼(f64 두 칸 이상)으로
/// 넓힌다. 고친 축은 받은 눈금과 값의 범위 `[lo, hi]` 를 모두 담고(받은 눈금의 끝이 이미 값보다 안쪽일 수 있다) 두 칸 이상이다
/// (`align_ticks` 가 한 칸으로는 0 을 사이에 둔 값을 담지 못한다). keep 인 눈금은 그대로다. 눈금을 옮긴 뒤에도 다시 부른다
/// (값이 커지면 한 칸도 커진다).
pub fn settle_ticks(keep: bool, lo: f64, hi: f64, ticks: (f64, f64, f64, usize)) -> (f64, f64, f64, usize) {
    if keep {
        return ticks;
    }
    let (tlo, thi, mut step, _) = ticks;
    let (a, b) = (min(lo, tlo), max(hi, thi));
    let top = max(a.abs(), b.abs());
    let ulp = top.next_up() - top;
    for _ in 0..40 {
        step = nice_up(max(step * 1.0001, 2.0 * ulp));
        let mut tlo = (a / step + 1e-9).floor() * step;
        let mut thi = (b / step - 1e-9).ceil() * step;
        if tlo > a {
            tlo -= step; // 나눗셈·곱셈의 반올림으로 안쪽에 놓였다
        }
        for _ in 0..3 {
            if !(thi < b || ((thi - tlo) / step).round() < 2.0) {
                break;
            }
            thi += step;
        }
        if !(tlo <= a && thi >= b && tick_walk(tlo, thi, step)) {
            continue;
        }
        // 반올림이 쌓여 마지막 격자선이 축 끝을 넘으면 끝을 그 격자선으로 한다. 많이 어긋나면 간격을 더 넓힌다
        let last = tick_last(tlo, thi, step);
        if (thi - last).abs() > step / 4.0 {
            continue;
        }
        thi = max(thi, last);
        if tick_cover(a, b, tlo, thi, step) {
            return (tlo, thi, step, step_dec(step));
        }
    }
    // 간격이 0 이 될 만큼 작은 값(1e-323) — 값이 모두 0 인 축과 같게, 음수가 있으면 그쪽으로도
    if lo < 0.0 && hi <= 0.0 {
        nice_ticks(-1.0, 0.0)
    } else if lo < 0.0 {
        nice_ticks(-1.0, 1.0)
    } else {
        nice_ticks(0.0, 1.0)
    }
}

/// 눈금 간격의 소수 자리다(2.5 → 1, 0.25 → 2).
pub fn step_dec(step: f64) -> usize {
    (0..6)
        .find(|&d| {
            let v = step * pow10(d as f64);
            (v - v.round()).abs() < 1e-6
        })
        .unwrap_or(6)
}

/// x 이상인 가장 작은 보기 좋은 간격(1·2·2.5·5 × 10^k)이다.
pub fn nice_up(x: f64) -> f64 {
    if x.is_nan() || x <= 0.0 {
        return 1.0;
    }
    let mag = pow10(log10(x).floor());
    for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if m * mag >= x * 0.999999999 {
            return m * mag;
        }
    }
    10.0 * mag
}

/// 오른쪽 축(보조 축)의 눈금(처음·간격·소수 자리)이다. 격자선은 왼쪽 축과 함께 쓰므로 칸 수 n 이 같다 — 오른쪽 눈금 글자는 왼쪽
/// 격자선 높이에 놓인다. 두 축이 모두 0 을 지나면 0 을 같은 격자선(왼쪽 0 의 칸 k0, 없으면 -1)에 맞춘다 — 막대와 선의 0 이 같은 높이다.
/// 다만 그러려고 간격이 따로 고를 때의 두 배를 넘으면(선이 그림의 절반도 못 쓰면) 맞추지 않는다. `[lo, hi]` 는 0 포함 규칙을 적용한 범위다.
///
/// cover 는 축이 `[lo, hi]` 를 담을 때까지 간격을 넓히는 것이다. 왼쪽 축을 고친 차트가 쓴다. 거짓이면 값이 반올림만큼 밖에 있어도
/// 그대로 두고, 폭이나 간격이 0 이던 축만 담게 한다.
pub fn align_ticks(n: i64, k0: i64, mut lo: f64, mut hi: f64, mut cover: bool) -> (f64, f64, usize) {
    if hi == lo {
        widen(&mut lo, &mut hi);
    }
    let free = nice_up((hi - lo) / n as f64);
    if k0 >= 0 && lo <= 0.0 && hi >= 0.0 && (k0 > 0 || lo == 0.0) && (k0 < n || hi == 0.0) {
        let mut need = 0.0;
        if k0 > 0 {
            need = -lo / k0 as f64;
        }
        if k0 < n {
            need = max(need, hi / (n - k0) as f64);
        }
        let step = nice_up(need);
        if step > 0.0 && step <= 2.0 * free {
            return (-(k0 as f64) * step, step, step_dec(step));
        }
        cover |= step.is_nan() || step <= 0.0;
    }
    let mut step = free;
    let mut tlo = 0.0;
    for _ in 0..40 {
        tlo = (lo / step + 1e-9).floor() * step;
        if cover && tlo > lo {
            tlo -= step;
        }
        let thi = tlo + n as f64 * step;
        if thi >= hi - step * 1e-9 {
            if thi > tlo && (!cover || tlo <= lo && thi >= hi) {
                break;
            }
            cover = true; // 폭이 0 이다(값에 견주어 간격이 너무 작다) — 값을 담을 때까지 넓힌다
        }
        step = nice_up(step * 1.0001); // 다음 간격
    }
    (tlo, step, step_dec(step))
}

pub(crate) fn delay(i: usize) -> String {
    format!("d{}", i.min(15))
}

// ---- 그리기

pub(crate) fn draw_chart(ch: &Chart) -> Svgw {
    match (&ch.scatter, ch.chart_type) {
        (Some(sc), _) => draw_scatter(ch, sc),
        (_, "pie" | "donut") => draw_pie(ch),
        (_, "hbar") => draw_hbar(ch),
        _ => draw_xy(ch),
    }
}

pub(crate) fn svg_open(s: &mut Svgw, ch: &Chart, w: f64, h: f64) {
    let label = if ch.caption.is_empty() { "차트".as_bytes() } else { &ch.caption };
    s.open(
        "svg",
        &[
            ("class", &format!("chart-svg t-{}", ch.chart_type)),
            ("viewBox", &format!("0 0 {} {}", f1(w), f1(h))),
            ("role", &"img"),
            ("aria-label", &label),
        ],
    );
}

/// 위쪽 줄: 왼쪽에 단위, 오른쪽에 범례(계열이 둘 이상일 때). 높이를 돌려준다.
fn header(s: &mut Svgw, ch: &Chart) -> f64 {
    let shown = |u: &[u8]| !u.is_empty() && u != b"%";
    let mut unit = Vec::new();
    if shown(&ch.unit) {
        unit = ["단위: ".as_bytes(), &ch.unit].concat();
    }
    if ch.axis2.is_some() && shown(&ch.unit2) {
        // 오른쪽 축의 단위(% 는 눈금 글자에 붙는다)
        if !unit.is_empty() {
            unit.extend_from_slice(" · ".as_bytes());
        }
        unit.extend_from_slice("오른쪽 축 단위: ".as_bytes());
        unit.extend_from_slice(&ch.unit2);
    }
    let named = if ch.series.len() > 1 { &ch.series[..] } else { &[] };
    if unit.is_empty() && named.is_empty() {
        return 0.0;
    }
    let mut unit_w = 0.0;
    if !unit.is_empty() {
        unit = fit_text(&unit, FS_AXIS, CV_W); // 두 축의 단위가 모두 길면 한 줄을 넘는다
        unit_w = text_w(&unit, FS_AXIS) + 18.0;
    }
    // 범례 줄 나누기: 오른쪽 끝에서부터, 한 줄에 들지 않으면 다음 줄
    struct Item {
        name: Vec<u8>,
        w: f64,
        line: bool, // 혼합 차트의 선 계열 — 표식이 사각형이 아니라 선과 점
    }
    let mut rows: Vec<Vec<Item>> = Vec::new();
    let mut avail = CV_W - unit_w;
    let (mut cur, mut cur_w) = (Vec::new(), 0.0);
    for (k, se) in named.iter().enumerate() {
        let mut name = fit_text(&se.name, FS_LEGEND, 160.0);
        if ch.axis2 == Some(k) {
            name.extend_from_slice(" (오른쪽 축)".as_bytes()); // 색만으로 어느 축인지 가리지 않게 글자로도 적는다
        }
        let line = ch.line == Some(k);
        let mut w = 14.0 + text_w(&name, FS_LEGEND);
        if line {
            w += 6.0;
        }
        if !cur.is_empty() && cur_w + 16.0 + w > avail || rows.is_empty() && cur.is_empty() && w > avail && unit_w > 0.0 {
            // 첫 항목도 단위 줄 곁에 들지 않으면 첫 줄은 단위만 두고 범례는 다음 줄부터
            rows.push(std::mem::take(&mut cur));
            (cur_w, avail) = (0.0, CV_W);
        }
        if !cur.is_empty() {
            cur_w += 16.0;
        }
        cur.push(Item { name, w, line });
        cur_w += w;
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    if !unit.is_empty() {
        s.label(0.0, 12.0, FS_AXIS, "start", "unit", &unit);
    }
    let mut si = 0;
    s.open("g", &[("class", &"legend")]);
    for (ri, row) in rows.iter().enumerate() {
        let mut w = 0.0;
        for (i, it) in row.iter().enumerate() {
            if i > 0 {
                w += 16.0;
            }
            w += it.w;
        }
        let mut x = CV_W - w;
        let y = ri as f64 * 20.0;
        for it in row {
            si += 1;
            if it.line {
                let attrs: [Attr; 6] = [
                    ("x", &f1(x)),
                    ("y", &f1(y + 6.8)),
                    ("width", &"16"),
                    ("height", &"2.4"),
                    ("rx", &"1.2"),
                    ("class", &format!("sw cl s{si}")),
                ];
                s.leaf("rect", b"", &attrs);
                let class = format!("sw pt cl s{si}");
                s.leaf("circle", b"", &[("cx", &f1(x + 8.0)), ("cy", &f1(y + 8.0)), ("r", &"3.2"), ("class", &class)]);
                s.label(x + 20.0, y + 12.0, FS_LEGEND, "start", "lg", &it.name);
            } else {
                let attrs: [Attr; 6] = [
                    ("x", &f1(x)),
                    ("y", &f1(y + 3.0)),
                    ("width", &"10"),
                    ("height", &"10"),
                    ("rx", &"2"),
                    ("class", &format!("sw s{si}")),
                ];
                s.leaf("rect", b"", &attrs);
                s.label(x + 14.0, y + 12.0, FS_LEGEND, "start", "lg", &it.name);
            }
            x += it.w + 16.0;
        }
    }
    s.close("g");
    max(1.0, rows.len() as f64) * 20.0
}

/// 0 에 가까운 범위인지 — 그러면 선도 0 부터 그린다.
fn near0(lo: f64, hi: f64) -> bool {
    lo > 0.0 && lo <= hi * 0.5 || hi < 0.0 && hi >= lo * 0.5
}

fn gl(v: f64, step: f64) -> &'static str {
    if v.abs() < step / 1e6 { "gl zero" } else { "gl" }
}

/// 항목이 가로축인 차트의 자리: 항목 칸과 두 값 축.
struct Plot {
    n: usize,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    slot: f64,
    /// 축마다 눈금의 처음과 끝(0 왼쪽·1 오른쪽)
    axes: [(f64, f64); 2],
}

impl Plot {
    fn cx(&self, i: usize) -> f64 {
        self.x0 + self.slot * (i as f64 + 0.5)
    }

    fn y(&self, ax: usize, v: f64) -> f64 {
        let (lo, hi) = self.axes[ax];
        self.y1 - (v - lo) / (hi - lo) * (self.y1 - self.y0)
    }
}

/// 항목이 가로축인 차트(bar·stacked·line·area)다.
fn draw_xy(ch: &Chart) -> Svgw {
    let n = ch.cats.len();
    const H: f64 = 300.0;

    // 값의 범위(0 왼쪽 축, 1 오른쪽 축)
    let mut range = [(f64::INFINITY, f64::NEG_INFINITY); 2];
    let mut cover = |ax: usize, a: f64, b: f64| range[ax] = (min(range[ax].0, a), max(range[ax].1, b));
    if ch.chart_type == "stacked" {
        for i in 0..n {
            let (mut pos, mut neg) = (0.0, 0.0);
            for se in ch.series.iter().filter(|se| se.has[i]) {
                if se.values[i] >= 0.0 {
                    pos += se.values[i];
                } else {
                    neg += se.values[i];
                }
            }
            cover(0, neg, pos);
        }
    } else {
        for (si, se) in ch.series.iter().enumerate() {
            for (_, v) in points(se) {
                cover(ch.axis(si), v, v);
            }
        }
    }
    if let Some(r) = &ch.reference {
        cover(0, r.value, r.value); // 기준선은 축 범위에 든다
    }
    let [(mut lo, mut hi), (mut lo2, mut hi2)] = range;
    if lo > hi {
        (lo, hi) = (0.0, 0.0); // 왼쪽 축에 값이 없다(보조 축 계열에만 숫자가 있을 때)
    }
    if ch.chart_type != "line" || near0(lo, hi) {
        (lo, hi) = (min(lo, 0.0), max(hi, 0.0)); // 막대·면은 0 에서 자란다. 선도 0 에 가까우면 0 부터
    }
    let ticks = nice_ticks(lo, hi);
    let mut keep = tick_walk(ticks.0, ticks.1, ticks.2);
    let (mut tlo, mut thi, mut step, mut tdec) = settle_ticks(keep, lo, hi, ticks);
    let mut head = Svgw::default();
    let hh = header(&mut head, ch);
    // 막대 계열(혼합 차트면 선 계열 말고). 색은 열 차례(s1…) 그대로다
    let bars: Vec<usize> = (0..ch.series.len()).filter(|&si| ch.line != Some(si)).collect();
    if ch.chart_type == "bar" && ch.labels {
        // 음수 막대의 값 글자는 막대 아래에 놓인다. 막대가 축 끝까지 자라면 글자가 항목 이름 줄로 내려가 겹치므로("-2.5%3월", 실측)
        // 글자 자리(FS_VAL+4)가 날 때까지 눈금을 한 칸씩 내린다. 그림 높이는 항목 글자 두 줄일 때로 어림한다(실제는 그보다 높다).
        let mut vmin = bars.iter().flat_map(|&si| points(&ch.series[si])).fold(0.0, |a, (_, v)| min(a, v));
        if n * bars.len() > 36 {
            vmin = 0.0; // 막대가 많아 값 글자를 어차피 뺀다(아래)
        }
        let mut ph = H - 40.0 - 8.0;
        if hh > 0.0 {
            ph -= hh + 10.0;
        }
        for _ in 0..3 {
            if !(vmin < 0.0 && (vmin - tlo) / (thi - tlo) * ph < FS_VAL + 4.0) {
                break;
            }
            tlo -= step;
        }
        let ok = tick_walk(tlo, thi, step) && (keep || tick_cover(lo, hi, tlo, thi, step));
        (tlo, thi, step, tdec) = settle_ticks(ok, lo, hi, (tlo, thi, step, tdec));
        keep &= ok;
    }
    let mut ticks = Vec::new();
    let mut v = tlo;
    while v <= thi + step / 2.0 {
        ticks.push(fmt_num(v, tdec) + percent(&ch.unit));
        v += step;
    }
    let widest = |ticks: &[String]| max_of(ticks.iter().map(|t| text_w(t.as_bytes(), FS_AXIS)));
    // 오른쪽 축(보조 축): 선의 0 포함 규칙(오른쪽 축 계열은 늘 선이다), 격자선은 왼쪽 축과 같은 칸 수
    let mut ticks2 = Vec::new();
    let mut axis2 = (0.0, 1.0);
    if ch.axis2.is_some() {
        if near0(lo2, hi2) {
            (lo2, hi2) = (min(lo2, 0.0), max(hi2, 0.0));
        }
        let nt = ((thi - tlo) / step).round() as i64;
        let k0 = if tlo <= 0.0 && thi >= 0.0 { (-tlo / step).round() as i64 } else { -1 };
        let (tlo2, step2, tdec2) = align_ticks(nt, k0, lo2, hi2, !keep);
        axis2 = (tlo2, tlo2 + nt as f64 * step2);
        ticks2 = (0..=nt).map(|k| fmt_num(tlo2 + k as f64 * step2, tdec2) + percent(&ch.unit2)).collect();
    }

    // 가로: 항목 칸
    let x0 = widest(&ticks) + 10.0;
    let mut x1 = if matches!(ch.chart_type, "line" | "area") { CV_W - 14.0 } else { CV_W - 4.0 };
    let mut ref_lab = Vec::new();
    if let Some(r) = &ch.reference {
        // 기준선 라벨은 그림 영역 오른쪽 밖에 둔다 — 막대·점·값 글자와 겹치지 않게
        ref_lab = fit_text(&ch.ref_text(r), FS_VAL, 120.0);
        x1 = CV_W - 4.0 - text_w(&ref_lab, FS_VAL) - 8.0;
    }
    if ch.axis2.is_some() {
        x1 = CV_W - 4.0 - widest(&ticks2) - 6.0; // 오른쪽 축 눈금 글자(x1+6 부터 왼쪽 맞춤). 보조 축과 기준선은 함께 오지 않는다
    }
    let slot = (x1 - x0) / n as f64;
    let max_lab = max_of(ch.cats.iter().map(|c| text_w(c, FS_AXIS)));
    let (mut lines, mut every) = (1, 1);
    if max_lab <= slot - 4.0 {
    } else if slot >= 44.0 {
        lines = 2;
    } else {
        every = ((min(max_lab, 90.0) + 8.0) / slot).ceil() as i64;
    }

    let top = if hh > 0.0 { hh + 10.0 } else { 0.0 };
    let y1 = H - (10.0 + f64::from(lines) * 15.0);
    let p = Plot { n, x0, x1, y0: top + 8.0, y1, slot, axes: [(tlo, thi), axis2] };

    let mut s = Svgw::default();
    svg_open(&mut s, ch, CV_W, H);
    s.append(&head);
    // 눈금·격자
    s.open("g", &[("class", &"grid")]);
    for (k, t) in ticks.iter().enumerate() {
        let v = tlo + k as f64 * step;
        let y = p.y(0, v);
        s.leaf("line", b"", &[("x1", &f1(x0)), ("y1", &f1(y)), ("x2", &f1(x1)), ("y2", &f1(y)), ("class", &gl(v, step))]);
        s.label(x0 - 6.0, y + 4.0, FS_AXIS, "end", "tick", t);
    }
    for (k, t) in ticks2.iter().enumerate() {
        // 오른쪽 축 눈금은 왼쪽 격자선 높이에(칸 수가 같다)
        let y = y1 - k as f64 / (ticks2.len() - 1) as f64 * (y1 - p.y0) + 4.0;
        s.label(x1 + 6.0, y, FS_AXIS, "start", "tick ax2", t);
    }
    s.close("g");

    let zero = p.y(0, max(tlo, min(0.0, thi)));
    let mut late = Svgw::default();
    s.open("g", &[("class", &"marks")]);
    match ch.chart_type {
        "bar" => draw_bars(&mut s, &mut late, ch, &p, &bars, zero),
        "stacked" => draw_stacks(&mut s, &mut late, ch, &p),
        _ => draw_lines(&mut s, &mut late, ch, &p, zero),
    }
    s.close("g");
    if let Some(r) = &ch.reference {
        let y = p.y(0, r.value);
        ref_group(&mut s, &ch.ref_tip(r), [x0, y, x1, y], (x1 + 6.0, y + 3.96), "start", &ref_lab);
    }
    flush_vals(&mut s, &late); // 기준선·선 계열 뒤(없으면 아무것도 하지 않는다)

    // 항목 글자
    s.open("g", &[("class", &"cats")]);
    for (i, c) in ch.cats.iter().enumerate() {
        if i as i64 % every != 0 {
            continue;
        }
        let width = slot * every as f64 - 4.0;
        s.open_text(p.cx(i), y1 + 16.0, FS_AXIS, "middle", "cat");
        if lines == 2 {
            wrapped(&mut s, c, p.cx(i), &wrap2(c, FS_AXIS, width), |k| y1 + 16.0 + k as f64 * 15.0);
        } else {
            fitted(&mut s, c, width);
        }
        s.close("text");
    }
    s.close("g");
    s.close("svg");
    s
}

/// 두 줄까지 나눈 항목 이름. 나누거나 줄였으면 온 이름을 `<title>` 로 단다.
fn wrapped(s: &mut Svgw, name: &[u8], x: f64, lines: &[Vec<u8>], y: impl Fn(usize) -> f64) {
    for (k, l) in lines.iter().enumerate() {
        s.open("tspan", &[("x", &f1(x)), ("y", &f1(y(k)))]);
        s.text(l);
        s.close("tspan");
    }
    if lines.len() > 1 || lines[0] != name {
        s.title(name);
    }
}

/// 한 줄로 줄인 항목 이름.
fn fitted(s: &mut Svgw, name: &[u8], width: f64) {
    let t = fit_text(name, FS_AXIS, width);
    s.text(&t);
    if t != name {
        s.title(name);
    }
}

/// 계열의 값이 있는 점(항목 차례와 값).
fn points(se: &ChartSeries) -> impl DoubleEndedIterator<Item = (usize, f64)> {
    se.values.iter().copied().enumerate().filter(|&(i, _)| se.has[i])
}

/// 묶은 막대, 그리고 혼합 차트면 선 계열.
fn draw_bars(s: &mut Svgw, late: &mut Svgw, ch: &Chart, p: &Plot, bars: &[usize], zero: f64) {
    let nb = bars.len() as f64;
    let one = bars.len() == 1;
    let group = if one { p.slot * 0.58 } else { p.slot * 0.7 };
    let gap = min(3.0, group / nb * 0.12);
    let bw = (group - gap * (nb - 1.0)) / nb;
    // 값 글자가 막대 위에 들어가는가(하나라도 안 들어가면 모두 뺀다 — 들쭉날쭉하지 않게)
    let room = if one { p.slot - 4.0 } else { bw + gap };
    let labels = ch.labels
        && p.n * bars.len() <= 36
        && !bars
            .iter()
            .flat_map(|&si| points(&ch.series[si]))
            .any(|(_, v)| text_w(ch.val_text(v).as_bytes(), FS_VAL) > room + 2.0);
    let mut bar_labs = Vec::new(); // 혼합 차트의 막대 값 글자 — 선의 값 글자와 맞춰 본 뒤 낸다
    for i in 0..p.n {
        let gx = p.cx(i) - group / 2.0;
        for (bi, &si) in bars.iter().enumerate() {
            let se = &ch.series[si];
            if !se.has[i] {
                continue;
            }
            let v = se.values[i];
            let x = gx + bi as f64 * (bw + gap);
            let vy = p.y(0, v);
            let (y, h, neg) = if v < 0.0 { (zero, vy - zero, " neg") } else { (vy, zero - vy, "") };
            let attrs: [Attr; 6] = [
                ("x", &f1(x)),
                ("y", &f1(y)),
                ("width", &f1(bw)),
                ("height", &f1(max(h, 0.5))),
                ("rx", &f1(min(2.5, bw / 4.0))),
                ("class", &format!("col s{} {}{neg}", si + 1, delay(i))),
            ];
            s.leaf("rect", &ch.tip(&ch.cats[i], &se.name, v), &attrs);
            if labels {
                let ly = if v < 0.0 { y + h + FS_VAL } else { y - 4.0 };
                let class = format!("val {}", delay(i));
                let lab = ValLab { x: x + bw / 2.0, y: ly, anchor: "middle", class, text: ch.val_text(v).into() };
                if ch.line.is_some() {
                    bar_labs.push(lab);
                } else if ch.late_vals() {
                    late.val(&lab);
                } else {
                    s.val(&lab);
                }
            }
        }
    }
    if let Some(si) = ch.line {
        combo_line(s, late, ch, si, &bar_labs, p, zero);
    }
}

fn draw_stacks(s: &mut Svgw, late: &mut Svgw, ch: &Chart, p: &Plot) {
    let group = p.slot * 0.58;
    let labels = ch.labels && p.n <= 24;
    let fits = |v: f64, width: f64| text_w(ch.val_text(v).as_bytes(), FS_VAL) <= width;
    for i in 0..p.n {
        let x = p.cx(i) - group / 2.0;
        let (mut pos, mut neg) = (0.0, 0.0);
        s.open("g", &[("class", &format!("stack {}", delay(i)))]);
        for (si, se) in ch.series.iter().enumerate() {
            let v = se.values[i];
            if !se.has[i] || v == 0.0 {
                continue;
            }
            let (a, b);
            if v >= 0.0 {
                (a, b) = (pos, pos + v);
                pos = b;
            } else {
                (a, b) = (neg + v, neg);
                neg = a;
            }
            let (ya, yb) = (p.y(0, a), p.y(0, b));
            let attrs: [Attr; 5] = [
                ("x", &f1(x)),
                ("y", &f1(yb)),
                ("width", &f1(group)),
                ("height", &f1(max(ya - yb, 0.5))),
                ("class", &format!("seg s{}", si + 1)),
            ];
            s.leaf("rect", &ch.tip(&ch.cats[i], &se.name, v), &attrs);
            if labels && ya - yb >= 16.0 && fits(v, group - 4.0) {
                let vs = if ch.late_vals() { &mut *late } else { &mut *s };
                vs.label(x + group / 2.0, (ya + yb) / 2.0 + 3.96, FS_VAL, "middle", "val in", ch.val_text(v));
            }
        }
        s.close("g");
        if labels && fits(pos, p.slot - 2.0) && pos > 0.0 {
            let vs = if ch.late_vals() { &mut *late } else { &mut *s };
            let class = format!("val tot {}", delay(i));
            vs.label(p.cx(i), p.y(0, pos) - 4.0, FS_VAL, "middle", &class, ch.val_text(pos));
        }
    }
}

/// 꺾은선·면.
fn draw_lines(s: &mut Svgw, late: &mut Svgw, ch: &Chart, p: &Plot, zero: f64) {
    for (si, se) in ch.series.iter().enumerate() {
        let (d, area) = line_path(se, p, ch.axis(si), zero);
        if ch.chart_type == "area" && !area.is_empty() {
            s.leaf("path", b"", &[("d", &area), ("class", &format!("area s{}", si + 1))]);
        }
        if !d.is_empty() {
            s.leaf("path", b"", &[("d", &d), ("class", &format!("line s{}", si + 1)), ("pathLength", &"1")]);
        }
    }
    // 점과 값(선마다 마지막 값, 계열이 하나이고 항목이 12개 이하면 모든 값)
    let many = ch.series.len() > 1;
    let all = !many && p.n <= 12;
    for (si, se) in ch.series.iter().enumerate() {
        let last = last_index(se);
        for (i, _) in points(se) {
            dot(s, ch, p, si, i, &format!("dot s{}", si + 1));
            if ch.labels && (all || Some(i) == last) {
                let l = line_label(ch, p, si, i, all, many && si % 2 == 1);
                if ch.late_vals() { late.val(&l) } else { s.val(&l) }
            }
        }
    }
}

/// 선 위의 점 하나.
fn dot(s: &mut Svgw, ch: &Chart, p: &Plot, si: usize, i: usize, class: &str) {
    let (se, ax) = (&ch.series[si], ch.axis(si));
    let v = se.values[i];
    let attrs: [Attr; 4] = [
        ("cx", &f1(p.cx(i))),
        ("cy", &f1(p.y(ax, v))),
        ("r", &if p.n > 24 { "2" } else { "3.2" }),
        ("class", &format!("{class} {}", delay(i))),
    ];
    s.leaf("circle", &ch.tip_ax(&ch.cats[i], &se.name, ax, v), &attrs);
}

/// 가로 막대다(항목 이름이 길 때 알맞다).
fn draw_hbar(ch: &Chart) -> Svgw {
    let (n, ns) = (ch.cats.len() as f64, ch.series.len() as f64);
    let bar_h = if ch.series.len() == 1 { 16.0 } else { 13.0 };
    let row_h = ns * bar_h + (ns - 1.0) * 2.0 + 11.0;
    let val_w = |v: f64| text_w(ch.val_text(v).as_bytes(), FS_VAL);
    let (mut lo, mut hi, mut max_val) = (0.0, 0.0, 0.0);
    for (_, v) in ch.series.iter().flat_map(points) {
        (lo, hi) = (min(lo, v), max(hi, v));
        max_val = max(max_val, val_w(v));
    }
    if let Some(r) = &ch.reference {
        (lo, hi) = (min(lo, r.value), max(hi, r.value));
    }
    let ticks = nice_ticks(lo, hi);
    let (tlo, thi, step, tdec) = settle_ticks(tick_walk(ticks.0, ticks.1, ticks.2), lo, hi, ticks);
    let mut head = Svgw::default();
    let hh = header(&mut head, ch);
    let mut top = if hh > 0.0 { hh + 8.0 } else { 0.0 };
    if ch.reference.is_some() {
        top += 16.0; // 세로 기준선의 라벨은 막대 영역 위에 한 줄을 비워 둔다
    }
    let max_lab = max_of(ch.cats.iter().map(|c| text_w(c, FS_AXIS)));
    let lab_w = min(max_lab, 192.0); // CV_W 의 0.32
    let two_lines = max_lab > lab_w && row_h >= 30.0;
    let mut x0 = lab_w + 10.0;
    let mut x1 = CV_W - 4.0;
    if ch.labels {
        x1 -= max_val + 6.0;
        // 음수 값 글자는 막대 왼쪽 끝(xv(v)-4)에 오른쪽 맞춤으로 붙는다 — 항목 이름(lab_w 에 오른쪽 맞춤)과 6 띄우도록
        // 그림 시작 x0 를 필요한 만큼만 민다: x0 + f·(x1-x0) - 4 - w ≥ lab_w + 6, f = (v-tlo)/(thi-tlo) < 1(축은 0 을 포함)
        for (_, v) in ch.series.iter().flat_map(points).filter(|&(_, v)| v < 0.0) {
            let f = (v - tlo) / (thi - tlo);
            x0 = max(x0, (lab_w + 10.0 + val_w(v) - f * x1) / (1.0 - f));
        }
        x0 = min(x0, x1 - 60.0); // 그림 너비는 남긴다(값 글자가 터무니없이 길 때)
    }
    let y0 = top + 4.0;
    let h = y0 + n * row_h + 22.0;
    let bottom = y0 + n * row_h;
    let xv = |v: f64| x0 + (v - tlo) / (thi - tlo) * (x1 - x0);
    let zero = xv(0.0);

    let mut s = Svgw::default();
    svg_open(&mut s, ch, CV_W, h);
    s.append(&head);
    s.open("g", &[("class", &"grid")]);
    let mut v = tlo;
    while v <= thi + step / 2.0 {
        let x = f1(xv(v));
        s.leaf("line", b"", &[("x1", &x), ("y1", &f1(y0)), ("x2", &x), ("y2", &f1(bottom)), ("class", &gl(v, step))]);
        s.label(xv(v), h - 6.0, FS_AXIS, "middle", "tick", fmt_num(v, tdec) + percent(&ch.unit));
        v += step;
    }
    s.close("g");
    let mut late = Svgw::default();
    s.open("g", &[("class", &"marks")]);
    for (i, c) in ch.cats.iter().enumerate() {
        let ry = y0 + i as f64 * row_h + 5.5;
        let mid = ry + (row_h - 11.0) / 2.0;
        if two_lines {
            let ls = wrap2(c, FS_AXIS, lab_w);
            s.open_text(lab_w, mid - 2.0, FS_AXIS, "end", "cat");
            wrapped(&mut s, c, lab_w, &ls, |k| if ls.len() == 2 { mid - 3.0 + k as f64 * 14.0 } else { mid + 4.32 });
        } else {
            s.open_text(lab_w, mid + 4.32, FS_AXIS, "end", "cat");
            fitted(&mut s, c, lab_w);
        }
        s.close("text");
        for (si, se) in ch.series.iter().enumerate() {
            if !se.has[i] {
                continue;
            }
            let v = se.values[i];
            let y = ry + si as f64 * (bar_h + 2.0);
            let (x, w, neg) = if v < 0.0 { (xv(v), zero - xv(v), " neg") } else { (zero, xv(v) - zero, "") };
            let attrs: [Attr; 6] = [
                ("x", &f1(x)),
                ("y", &f1(y)),
                ("width", &f1(max(w, 0.5))),
                ("height", &f1(bar_h)),
                ("rx", &"2"),
                ("class", &format!("col s{} {}{neg}", si + 1, delay(i))),
            ];
            s.leaf("rect", &ch.tip(c, &se.name, v), &attrs);
            if ch.labels {
                let (lx, anchor) = if v < 0.0 { (x - 4.0, "end") } else { (x + w + 4.0, "start") };
                let vs = if ch.late_vals() { &mut late } else { &mut s };
                vs.label(lx, y + bar_h / 2.0 + 3.96, FS_VAL, anchor, &format!("val {}", delay(i)), ch.val_text(v));
            }
        }
    }
    s.close("g");
    if let Some(r) = &ch.reference {
        let x = xv(r.value);
        let lab = fit_text(&ch.ref_text(r), FS_VAL, 200.0);
        let w = text_w(&lab, FS_VAL);
        let lx = max(w / 2.0 + 2.0, min(x, CV_W - w / 2.0 - 2.0));
        ref_group(&mut s, &ch.ref_tip(r), [x, y0 - 2.0, x, bottom], (lx, y0 - 6.0), "middle", &lab);
        flush_vals(&mut s, &late);
    }
    s.close("svg");
    s
}

/// 원·도넛이다. 첫 계열만 쓴다. 원 아래에 항목·값·비율 목록을 둔다 — 좁은 viewBox(360)라 다단의 한 단에
/// 넣어도 글자가 읽힌다(넓은 자리에서는 CSS 가 너비를 줄여 크게 늘지 않게 한다).
fn draw_pie(ch: &Chart) -> Svgw {
    const PW: f64 = 360.0;
    const R: f64 = 92.0;
    const CX: f64 = 180.0;
    const CY: f64 = 98.0;
    const ROW_H: f64 = 21.0;
    let slices: Vec<(usize, f64)> = points(&ch.series[0]).filter(|&(_, v)| v > 0.0).collect();
    let total = slices.iter().fold(0.0, |sum, (_, v)| sum + v);
    let inner = if ch.chart_type == "donut" { R * 0.6 } else { 0.0 };
    let mut s = Svgw::default();
    svg_open(&mut s, ch, PW, CY + R + 18.0 + slices.len() as f64 * ROW_H);
    s.open("g", &[("class", &"pie")]);
    let pt = |r: f64, ang: f64| format!("{} {}", f1(CX + r * cos(ang)), f1(CY + r * sin(ang)));
    // 반지름 r 의 호: 큰 호인지, 시계 방향인지, 끝 각도
    let arc = |r: f64, large: bool, sweep: u8, to: f64| format!("A{0} {0} 0 {1} {sweep} {2}", f1(r), u8::from(large), pt(r, to));
    let mut inside = Vec::new();
    let mut a = -FRAC_PI_2;
    for (k, &(i, v)) in slices.iter().enumerate() {
        let sweep = v / total * 2.0 * PI;
        let b = a + sweep;
        let large = sweep > PI;
        let d = if slices.len() == 1 {
            // 한 조각이 원 전체 — 반원 둘로
            let ring = |r: f64, dir: u8| {
                format!("M{}{}{}Z", pt(r, -FRAC_PI_2), arc(r, true, dir, FRAC_PI_2), arc(r, true, dir, -FRAC_PI_2))
            };
            ring(R, 1) + &if inner > 0.0 { ring(inner, 0) } else { String::new() }
        } else if inner > 0.0 {
            format!("M{}{}L{}{}Z", pt(R, a), arc(R, large, 1, b), pt(inner, b), arc(inner, large, 0, a))
        } else {
            format!("M{} {}L{}{}Z", f1(CX), f1(CY), pt(R, a), arc(R, large, 1, b))
        };
        let pct = pct_text(v / total);
        let tip = [&ch.tip(&ch.cats[i], b"", v)[..], b" (", pct.as_bytes(), b")"].concat();
        s.leaf("path", &tip, &[("d", &d), ("class", &format!("slice s{} {}", k + 1, delay(k)))]);
        if ch.labels && sweep >= 0.42 {
            let mid = (a + b) / 2.0;
            let r = if inner > 0.0 { (R + inner) / 2.0 } else { R * 0.63 };
            inside.push((CX + r * cos(mid), CY + r * sin(mid) + 3.96, pct));
        }
        a = b;
    }
    s.close("g");
    for (x, y, t) in &inside {
        s.label(*x, *y, FS_VAL, "middle", "val in", t);
    }
    let unit = if ch.unit == b"%" { &b""[..] } else { &ch.unit };
    if inner > 0.0 {
        s.label(CX, CY + 4.0, 21.0, "middle", "total", fmt_val(total, ch.decimals));
        let mut u = "합계".as_bytes().to_vec();
        if !unit.is_empty() {
            u.extend_from_slice(" · ".as_bytes());
            u.extend_from_slice(unit);
        }
        s.label(CX, CY + 21.0, FS_AXIS, "middle", "unit", u);
    }
    // 아래 목록: 색 · 이름 · 값 · 비율
    s.open("g", &[("class", &"legend")]);
    for (k, &(i, v)) in slices.iter().enumerate() {
        let y = CY + R + 14.0 + k as f64 * ROW_H;
        let attrs: [Attr; 6] = [
            ("x", &"6"),
            ("y", &f1(y + 4.0)),
            ("width", &"11"),
            ("height", &"11"),
            ("rx", &"2"),
            ("class", &format!("sw s{}", k + 1)),
        ];
        s.leaf("rect", b"", &attrs);
        let mut val = ch.val_text(v).into_bytes();
        push_unit(&mut val, unit);
        s.label(PW - 4.0, y + 14.0, FS_LEGEND, "end", "lg pct", pct_text(v / total));
        let vx = PW - 52.0;
        s.label(vx, y + 14.0, FS_LEGEND, "end", "lg vnum", &val);
        let name_w = vx - text_w(&val, FS_LEGEND) - 12.0 - 24.0;
        s.label(24.0, y + 14.0, FS_LEGEND, "start", "lg", fit_text(&ch.cats[i], FS_LEGEND, name_w));
    }
    s.close("g");
    s.close("svg");
    s
}

/// 미뤄 내는 값 글자다.
pub(crate) struct ValLab {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) anchor: &'static str,
    pub(crate) class: String,
    pub(crate) text: Vec<u8>,
}

impl ValLab {
    /// 값 글자(`FS_VAL`)가 차지하는 칸의 어림이다(왼쪽·위·오른쪽·아래). Go 의 `valLab.box`.
    pub(crate) fn bounds(&self) -> [f64; 4] {
        let w = text_w(&self.text, FS_VAL);
        let left = match self.anchor {
            "middle" => self.x - w / 2.0,
            "end" => self.x - w,
            _ => self.x,
        };
        [left, self.y - 8.8, left + w, self.y + 2.75]
    }
}

/// 혼합 차트에서 선의 값 글자와 막대의 값 글자 사이에 둘 틈이다 — 붙어 있으면 "31.0 36.0" 처럼 한 쌍으로 읽힌다(실측).
const COMBO_GAP: f64 = 8.0;

/// 두 칸이 틈 gap 안으로 다가오는지다.
pub(crate) fn overlaps(a: &[f64; 4], b: &[f64; 4], gap: f64) -> bool {
    a[0] < b[2] + gap && b[0] < a[2] + gap && a[1] < b[3] + gap && b[1] < a[3] + gap
}

/// 계열 se 의 선(빈 값에서 끊긴다)과 면(base 까지)의 path d 다. 점이 없으면 빈 글자.
fn line_path(se: &ChartSeries, p: &Plot, ax: usize, base: f64) -> (String, String) {
    let (mut d, mut area) = (String::new(), String::new());
    let all: Vec<usize> = (0..p.n).collect();
    for run in all.split(|&i| !se.has[i]) {
        let (Some(&first), Some(&last)) = (run.first(), run.last()) else { continue };
        let line = run.iter().map(|&i| format!("{} {}", f1(p.cx(i)), f1(p.y(ax, se.values[i])))).collect::<Vec<_>>().join("L");
        d += &format!("M{line}");
        if run.len() > 1 {
            let base = f1(base);
            area += &format!("M{} {base}L{line}L{} {base}Z", f1(p.cx(first)), f1(p.cx(last)));
        }
    }
    (d, area)
}

fn last_index(se: &ChartSeries) -> Option<usize> {
    points(se).next_back().map(|(i, _)| i)
}

/// 계열 si 의 선 위 점 i 의 값 글자 자리다. all 은 모든 점에 값을 적는지, alt 는(계열 여럿의 짝수 번째) 점 아래에 두는지다.
fn line_label(ch: &Chart, p: &Plot, si: usize, i: usize, all: bool, alt: bool) -> ValLab {
    let (se, ax) = (&ch.series[si], ch.axis(si));
    let v = se.values[i];
    let text: Vec<u8> = ch.val_text_ax(ax, v).into();
    // 값은 선을 피해 둔다: 이웃보다 낮은 점(골)은 아래, 높은 점(봉우리)·오르는 점은 위. 아래 자리가 그림 아래 끝(y1)을 넘으면
    // 항목 이름 줄과 겹치므로 위에 둔다(축 최솟값의 점)
    let vy = p.y(ax, v);
    let mut y = vy - 8.0;
    if (below(se, i) || alt) && vy + FS_VAL + 6.0 + 2.75 <= p.y1 {
        y = vy + FS_VAL + 6.0;
    }
    let (mut x, mut anchor) = (p.cx(i), "middle");
    let slope = if all { slope_through(se, i) } else { 0 };
    if !all && Some(i) == last_index(se) && p.n > 1 {
        (x, anchor) = (x + 4.0, "end");
    } else if slope < 0 {
        // 내려가는 길의 점: 선은 왼쪽 위에서 와서 오른쪽 아래로 간다 — 오른쪽 위가 비었다
        (x, y, anchor) = (x + 5.0, vy - 6.0, "start");
    } else if slope > 0 {
        (x, y, anchor) = (x - 5.0, vy - 6.0, "end");
    }
    if ch.reference.is_some() || ch.axis2.is_some() {
        // 기준선 라벨·오른쪽 축 눈금은 그림 영역 오른쪽 밖(x1+6 부터)이다 — 값 글자의 오른쪽 끝을 x1 안으로 당긴다
        x -= max(0.0, text_right(x, anchor, &text) - p.x1);
    }
    ValLab { x, y, anchor, class: format!("val {}", delay(i)), text }
}

/// 혼합 차트(bar + line="계열")의 선 계열을 막대 위에 그린다: 종이색 테두리 선(같은 색 막대 위에서도 보이게) 위에
/// 선과 점. 선·점·범례 표식에는 표지 cl 을 단다 — 옅은 계열 색(공문의 회색조)이 종이 위에서 묻히는 테마가 혼합 차트의 선만
/// 진하게 칠할 수 있게(공문 theme.css). 값 글자는 막대가 먼저다 — 선의 값 글자는 모든 점(항목 12개 이하) → 마지막 점 → 없음 차례로,
/// 막대 값 글자와 겹치지도 붙지도(`COMBO_GAP`) 않고, 선 값 글자끼리 겹치지 않으며, 그림 안에 드는 첫 단계를 쓴다. 모든 값 글자는
/// 선 뒤(.vals, 종이색 테두리)에 낸다 — 선이 글자를 가로지르지 않게.
fn combo_line(s: &mut Svgw, late: &mut Svgw, ch: &Chart, si: usize, bar_labs: &[ValLab], p: &Plot, base: f64) {
    let se = &ch.series[si];
    let (d, _) = line_path(se, p, ch.axis(si), base);
    if !d.is_empty() {
        s.leaf("path", b"", &[("d", &d), ("class", &"line halo"), ("pathLength", &"1")]);
        s.leaf("path", b"", &[("d", &d), ("class", &format!("line cl s{}", si + 1)), ("pathLength", &"1")]);
    }
    let last = last_index(se);
    let labs = |all: bool| -> Vec<ValLab> {
        points(se).filter(|&(i, _)| all || Some(i) == last).map(|(i, _)| line_label(ch, p, si, i, all, false)).collect()
    };
    let bar_boxes: Vec<[f64; 4]> = bar_labs.iter().map(ValLab::bounds).collect();
    // 그 단계의 선 값 글자가 모두 그림 안(왼쪽 0·오른쪽 viewBox 끝·아래 y1 — 항목 이름 줄 위)이고, 서로 겹치지 않으며,
    // 막대 값 글자와 겹치지도 붙지도 않는지
    let clear = |ls: &Vec<ValLab>| {
        let boxes: Vec<[f64; 4]> = ls.iter().map(ValLab::bounds).collect();
        boxes.iter().enumerate().all(|(k, b)| {
            !(b[0] < 0.0 || b[2] > CV_W || b[3] > p.y1)
                && !boxes[k + 1..].iter().any(|c| overlaps(b, c, 2.0))
                && !bar_boxes.iter().any(|c| overlaps(b, c, COMBO_GAP))
        })
    };
    let line_labs = if ch.labels { [p.n <= 12, false].into_iter().map(labs).find(clear) } else { None };
    for (i, _) in points(se) {
        dot(s, ch, p, si, i, &format!("dot cl s{}", si + 1));
    }
    for l in bar_labs.iter().chain(line_labs.iter().flatten()) {
        late.val(l);
    }
}

/// 선 위의 점 i 가 이웃 점들보다 낮은지다(값 글자를 점 아래에 둘지).
fn below(se: &ChartSeries, i: usize) -> bool {
    let (mut sum, mut k) = (0.0, 0.0);
    for j in [i.wrapping_sub(1), i + 1] {
        if se.has.get(j) == Some(&true) {
            sum += se.values[j];
            k += 1.0;
        }
    }
    k > 0.0 && se.values[i] < sum / k
}

/// 점 i 를 지나는 선이 한 방향으로 오르면 1, 내리면 -1, 봉우리·골·끝점이면 0 이다.
fn slope_through(se: &ChartSeries, i: usize) -> i32 {
    if i == 0 || i + 1 >= se.has.len() || !se.has[i - 1] || !se.has[i + 1] {
        return 0;
    }
    let (a, b, c) = (se.values[i - 1], se.values[i], se.values[i + 1]);
    if a > b && b > c {
        -1
    } else if a < b && b < c {
        1
    } else {
        0
    }
}

pub fn pct_text(f: f64) -> String {
    let p = f * 100.0;
    let tenth = (p * 10.0).round() / 10.0;
    if p < 10.0 && tenth != p.round() { format!("{tenth:.1}%") } else { format!("{}%", p.round() as i64) }
}
