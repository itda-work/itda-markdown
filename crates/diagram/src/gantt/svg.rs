//! 간트의 배치와 SVG 쓰기. 클래스: `gt-band`·`gt-excl`(구역 띠·제외 날짜 띠) `gt-grid`·`gt-axis`·`gt-alab`(눈금) `gt-bar`
//! (+`gt-done`·`gt-active`·`gt-crit`)·`gt-ms`(막대·마일스톤) `gt-tname`(+`gt-in` 이면 막대 안)·`gt-sname`·`gt-title`(글).
//!
//! 시간축 너비는 고정이고 전체 너비는 구역 이름 열과 오른쪽 이름에 따라 정해진다.

use super::date::{AxisFormat, Token, ladder, nearest};
use super::time::{DAY, Span, Time};
use super::{Chart, MAX_TICKS, Task};
use crate::layered::Pt;
use crate::math::max;
use crate::reader::Head;
use crate::shape::poly_path;
use crate::{Error, Issue, Writer, f1, text_w, wrap_label};

const AXIS_W: f64 = 620.0;
/// 작업 하나의 행 높이.
const ROW_H: f64 = 26.0;
const BAR_H: f64 = 13.0;
/// 마일스톤 마름모의 반 너비·반 높이.
const MILESTONE_HALF: f64 = 8.0;
/// 제목 밖 글자의 크기.
const SMALL: f64 = 12.0;
/// 그 글자의 줄 가운데에서 기준선까지(12 × 0.35).
const SMALL_BASE: f64 = 4.2;
const TITLE_SIZE: f64 = 15.0;
const PAD_LEFT: f64 = 8.0;
const PAD_TOP: f64 = 8.0;
/// 아래 축의 높이.
const AXIS_H: f64 = 30.0;
const NAME_WRAP: f64 = 220.0;
const SECTION_WRAP: f64 = 150.0;
/// 여러 줄 이름의 줄 간격.
const LINE: f64 = 16.0;
/// 여러 줄 이름 행의 위아래 여백 합.
const ROW_PAD: f64 = 10.0;
/// 눈금 라벨 사이의 목표 여백.
const LABEL_GAP: f64 = 16.0;

/// 시간 축 — 그릴 시각 범위와 축의 왼쪽 끝.
struct Axis<'a> {
    lo: Time,
    span: Span,
    x0: f64,
    format: &'a AxisFormat,
}

impl Axis<'_> {
    fn x(&self, t: Time) -> f64 {
        self.x0 + t.since(self.lo) as f64 / self.span as f64 * AXIS_W
    }

    /// 눈금 라벨의 글, 그릴 x, 반 너비. 왼쪽 끝 라벨은 그림 안으로 당긴다.
    fn label(&self, t: Time) -> (String, f64, f64) {
        let text = self.format.format(t);
        let half = text_w(&text, SMALL) / 2.0;
        (text, max(self.x(t), half + 2.0), half)
    }

    /// 이웃한 라벨이 겹치지 않는지.
    fn fits(&self, ticks: &[Time]) -> bool {
        let mut end = None;
        ticks.iter().all(|&t| {
            let (_, x, half) = self.label(t);
            let ok = end.is_none_or(|end| x - half >= end + 2.0);
            end = Some(x + half);
            ok
        })
    }
}

/// 구역 띠 하나(구역 없는 앞 작업들도 한 묶음이다).
struct Group {
    /// 구역 이름의 줄. 구역 없는 묶음이면 비어 있다.
    name: Vec<String>,
    tasks: std::ops::Range<usize>,
    top: f64,
    h: f64,
}

/// 작업 하나의 막대(마름모)와 이름의 자리.
struct Row {
    x0: f64,
    x1: f64,
    /// 막대 오른쪽에 쓰는 이름의 줄. 비어 있으면 막대 안에 쓴다.
    name: Vec<String>,
    /// 행의 가운데 높이.
    mid: f64,
}

fn groups(c: &Chart) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    let mut last = None;
    for (i, t) in c.tasks.iter().enumerate() {
        match out.last_mut() {
            Some(g) if last == Some(t.section) => g.tasks.end = i + 1,
            _ => {
                let name = t.section.map_or_else(Vec::new, |s| wrap_label(&c.sections[s].name, SECTION_WRAP));
                out.push(Group { name, tasks: i..i + 1, top: 0.0, h: 0.0 });
            }
        }
        last = Some(t.section);
    }
    out
}

fn row(t: &Task, axis: &Axis) -> Row {
    let (x0, mut x1) = if t.milestone {
        // 마름모는 작업 시작·끝의 가운데에 놓는다
        let mid = axis.x(t.start.add(t.end.since(t.start) / 2));
        (mid - MILESTONE_HALF, mid + MILESTONE_HALF)
    } else {
        (axis.x(t.start), axis.x(t.end))
    };
    if !t.milestone && x1 - x0 < 1.2 {
        x1 = x0 + 1.2; // 순간 작업도 보인다
    }
    let inside = !t.milestone && x1 - x0 >= text_w(&t.name, SMALL) + 8.0;
    Row { x0, x1, name: if inside { Vec::new() } else { wrap_label(&t.name, NAME_WRAP) }, mid: 0.0 }
}

/// 줄 여럿이 차지하는 높이.
fn lines_h(lines: &[String]) -> f64 {
    lines.len() as f64 * LINE + ROW_PAD
}

/// 작업의 태그까지 붙인 클래스.
fn class(t: &Task, base: &str) -> String {
    let mut out = base.to_owned();
    for (on, tag) in [(t.done, " gt-done"), (t.active, " gt-active"), (t.crit, " gt-crit")] {
        if on {
            out.push_str(tag);
        }
    }
    out
}

/// 그림과, 그리면서 알린 경고.
pub(super) fn draw(c: &Chart, head: &Head) -> Result<(String, Vec<Issue>), Error> {
    // 작업 범위의 양쪽에 1/40 씩 여백(범위가 한 점이면 하루의 1/40)
    let (first, last) = c.range();
    let span = Some(last.since(first)).filter(|&s| s > 0).unwrap_or(DAY);
    let (lo, hi) = (first.add(-span / 40), last.add(span / 40));

    let mut groups = groups(c);
    let left = groups.iter().flat_map(|g| &g.name).fold(0.0, |w, l| max(w, text_w(l, SMALL) + 18.0));
    let left = if left == 0.0 { 12.0 } else { left };
    let axis = Axis { lo, span: hi.since(lo), x0: PAD_LEFT + left, format: &c.axis_format };
    let (ticks, mut issues) = choose_ticks(c, first, last, &axis)?;

    let mut rows: Vec<Row> = c.tasks.iter().map(|t| row(t, &axis)).collect();
    let right = rows.iter().flat_map(|r| &r.name).fold(0.0, |w, l| max(w, text_w(l, SMALL) + 10.0));
    let right = if right == 0.0 { 8.0 } else { right };

    let title = &*head.title.text;
    let top = if title.is_empty() { PAD_TOP } else { PAD_TOP + TITLE_SIZE + 10.0 };
    let mut y = top;
    for g in &mut groups {
        let mut sum = 0.0;
        for r in &mut rows[g.tasks.clone()] {
            let h = if r.name.len() > 1 { max(ROW_H, lines_h(&r.name)) } else { ROW_H };
            r.mid = y + sum + h / 2.0;
            sum += h;
        }
        if !g.name.is_empty() {
            sum = max(sum, lines_h(&g.name));
        }
        (g.top, g.h) = (y, sum);
        y += sum;
    }
    let chart_h = y - top;
    let bottom = top + chart_h;
    let labels: Vec<(String, f64, f64)> = ticks.iter().map(|&t| axis.label(t)).collect();
    let mut w = axis.x0 + AXIS_W + right;
    for (_, x, half) in &labels {
        w = max(w, x + half + 2.0);
    }
    if !title.is_empty() {
        w = max(w, text_w(title, TITLE_SIZE) + PAD_LEFT + 8.0);
    }

    let mut s = Writer::begin(w, bottom + AXIS_H, head, "간트 차트");
    for g in groups.iter().skip(1).step_by(2) {
        s.rect("gt-band", axis.x0, g.top, AXIS_W, g.h);
    }
    draw_excludes(&mut s, c, &axis, hi, [top, chart_h], &mut issues);
    for &t in &ticks {
        let x = axis.x(t);
        s.line("gt-grid", x, top, x, bottom);
    }
    s.line("gt-axis", axis.x0 - 6.0, bottom, axis.x0 + AXIS_W + 6.0, bottom);
    for (text, x, _) in &labels {
        s.mid_text("gt-alab", *x, bottom + 18.0, SMALL, text);
    }
    for (t, r) in c.tasks.iter().zip(&rows) {
        if t.milestone {
            let (mid, half) = (axis.x(t.start.add(t.end.since(t.start) / 2)), MILESTONE_HALF);
            let corners = [(mid, r.mid - half), (mid + half, r.mid), (mid, r.mid + half), (mid - half, r.mid)];
            s.path(&class(t, "gt-ms"), &poly_path(&corners.map(|(x, y)| Pt::new(x, y))));
        } else {
            s.round_rect(&class(t, "gt-bar"), [r.x0, r.mid - BAR_H / 2.0, r.x1 - r.x0, BAR_H], 3.0);
        }
    }
    for (t, r) in c.tasks.iter().zip(&rows) {
        if r.name.is_empty() {
            s.mid_text(&class(t, "gt-tname gt-in"), (r.x0 + r.x1) / 2.0, r.mid + SMALL_BASE, SMALL, &t.name);
        } else {
            lines(&mut s, &[("class", "gt-tname")], r.x1 + 5.0, r.mid, &r.name);
        }
    }
    for g in groups.iter().filter(|g| !g.name.is_empty()) {
        lines(&mut s, &[("class", "gt-sname"), ("text-anchor", "end")], axis.x0 - 8.0, g.top + g.h / 2.0, &g.name);
    }
    if !title.is_empty() {
        s.line_text("gt-title", PAD_LEFT, 20.75, TITLE_SIZE, title); // 8 + 15 × 0.85
    }
    Ok((s.end(), issues))
}

/// 가운데 높이 `mid` 에 줄들을 쓴다.
fn lines(s: &mut Writer, attrs: &[(&str, &str)], x: f64, mid: f64, lines: &[String]) {
    let size = f1(SMALL);
    s.open("text", &[attrs, &[("font-size", &*size)]].concat());
    let top = mid - lines.len() as f64 * LINE / 2.0;
    for (i, line) in lines.iter().enumerate() {
        s.span(x, top + LINE * (i as f64 + 0.5) + SMALL_BASE, line);
    }
    s.close("text");
}

/// 제외 날짜의 세로 띠 — 하루 너비가 눈에 보일 때만, [`MAX_TICKS`] 개까지.
fn draw_excludes(s: &mut Writer, c: &Chart, axis: &Axis, hi: Time, [top, h]: [f64; 2], issues: &mut Vec<Issue>) {
    let lo = axis.lo;
    if !c.excludes.any || axis.x(lo.add(DAY)) - axis.x(lo) < 0.5 {
        return;
    }
    let mut n = 0;
    let mut day = lo.midnight();
    while day < hi {
        let next = day.add_date(0, 0, 1);
        if c.excludes.has(day, &c.date_format) {
            if n >= MAX_TICKS {
                issues.push(Issue { line: 0, msg: "제외 날짜 띠가 많아 모두 그리지 않음".into() });
                return;
            }
            n += 1;
            let (a, b) = (axis.x(day.max(lo)), axis.x(next.min(hi)));
            s.rect("gt-excl", a, top, b - a, h);
        }
        day = next;
    }
}

/// 눈금(격자선 = 라벨)을 고른다. tickInterval 은 그대로 쓰되 눈금이 너무 많거나 라벨이 겹치면 경고하고 자동으로 고른다. 자동은
/// 사다리에서 목표 눈금 수에 가장 가까운 칸부터, 라벨이 겹치지 않는 첫 칸이다.
fn choose_ticks(c: &Chart, lo: Time, hi: Time, axis: &Axis) -> Result<(Vec<Time>, Vec<Issue>), Error> {
    let mut issues = Vec::new();
    if let Some((step, line)) = c.tick {
        let ticks = step.ticks(lo, hi).map_err(|m| Error::new(line, m))?;
        let msg = if ticks.len() > MAX_TICKS {
            format!("tickInterval {step} 의 눈금이 {MAX_TICKS} 개를 넘어 자동 눈금으로 그림")
        } else if !axis.fits(&ticks) {
            format!("tickInterval {step} 의 눈금 라벨이 겹쳐 자동 눈금으로 그림")
        } else {
            return Ok((ticks, issues));
        };
        issues.push(Issue { line, msg });
    }
    let minutes = c.date_format.has(Token::Minute) || c.axis_format.has('M');
    let hours = minutes || c.date_format.has(Token::Hour) || c.axis_format.has('H');
    let ladder = ladder(minutes, hours);
    let span = Some(hi.since(lo)).filter(|&s| s > 0).unwrap_or(DAY);
    let want = ((AXIS_W / (text_w(&c.axis_format.format(lo), SMALL) + LABEL_GAP)) as Span).max(2);
    for step in &ladder[nearest(&ladder, span / want)..] {
        let ticks = step.ticks(lo, hi).map_err(|m| Error::new(0, m))?;
        if ticks.len() <= MAX_TICKS && axis.fits(&ticks) {
            return Ok((ticks, issues));
        }
    }
    Err(Error::new(c.axis_line, "축 라벨이 겹쳐 그리지 않음 — axisFormat 을 줄인다"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// gantt_test.go TestReviewR2 — axisFormat 줄이 없는 그림에서 사다리 끝까지 라벨이 겹치면 머리 줄의 오류다. 겹침은 축의 라벨만 길게
    /// 바꿔서 낸다.
    #[test]
    fn overlapping_labels_name_the_head_line() {
        let (c, _) = super::super::parse::parse("%% 메모\ngantt\na :1900-01-01, 100y".as_bytes()).unwrap();
        let (lo, hi) = c.range();
        let format = AxisFormat::new(&format!("{} %Y", "가".repeat(190))).unwrap();
        let axis = Axis { lo, span: hi.since(lo), x0: 0.0, format: &format };
        let e = choose_ticks(&c, lo, hi, &axis).err().unwrap();
        assert!(e.line == 2 && e.msg.contains("축 라벨이 겹쳐"), "{e}");
    }
}
