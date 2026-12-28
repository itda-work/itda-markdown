//! 타임라인 그리기. 클래스: `tl-sec`·`tl-sec-t`(구역) `tl-per`·`tl-per-t`(시기) `tl-evn-bg`·`tl-evn`·`tl-evn-t`(사건) `tl-axis`·`tl-drop`·
//! `tl-head`(축·점선·화살촉) `tl-title` `tl-c1`–`tl-c8`(색 차례).

use super::{Chart, Period};
use crate::reader::Head;
use crate::{LINE_H, Writer, f1, text_w, wrap_label};

/// 시기·사건 상자의 폭. 긴 글은 줄을 바꾼다.
const BOX_W: f64 = 160.0;
/// 시기 열 사이.
const COL_GAP: f64 = 20.0;
/// 왼쪽 여백.
const PAD_X: f64 = 8.0;
const PAD_T: f64 = 10.0;
/// 상자 안 글자의 좌우 여백 합.
const TEXT_PAD: f64 = 12.0;
/// 상자 안 글자의 위아래 여백 합.
const BOX_PAD: f64 = 9.0;
/// 사건 상자 사이.
const EVENT_GAP: f64 = 8.0;
/// 구역 머리 행과 시기 행 사이.
const SECTION_GAP: f64 = 10.0;
/// 구역 머리 안 글자의 위아래 여백 합.
const SECTION_PAD: f64 = 8.0;
/// 시기 행 아래에서 시간축까지.
const AXIS_GAP: f64 = 18.0;
/// 시간축의 오른쪽 연장(화살촉 자리 포함).
const TAIL: f64 = 30.0;
/// 시간축에서 첫 사건 상자까지.
const EVENT_TOP: f64 = 20.0;
/// 마지막 사건 상자에서 점선 끝까지.
const DROP_END: f64 = 6.0;
const TITLE_SIZE: f64 = 15.0;

/// 잇따른 같은 구역의 시기들.
struct Group {
    first: usize,
    count: usize,
    section: Option<usize>,
    /// 색 차례.
    color: usize,
}

fn groups(periods: &[Period]) -> Vec<Group> {
    let mut first = 0;
    let runs = periods.chunk_by(|a, b| a.section == b.section).enumerate();
    runs.map(|(color, run)| {
        first += run.len();
        Group { first: first - run.len(), count: run.len(), section: run[0].section, color }
    })
    .collect()
}

fn col_x(i: usize) -> f64 {
    PAD_X + i as f64 * (BOX_W + COL_GAP)
}

fn class(base: &str, color: usize) -> String {
    format!("{base} tl-c{}", color % 8 + 1)
}

pub(super) fn draw(c: &Chart, head: &Head) -> String {
    let groups = groups(&c.periods);
    // 구역이 전혀 없는 그림은 시기마다 색이 돌고, 구역이 있으면 묶음마다 돈다
    let colors: Vec<usize> = if c.periods.iter().all(|p| p.section.is_none()) {
        (0..c.periods.len()).collect()
    } else {
        groups.iter().flat_map(|g| std::iter::repeat_n(g.color, g.count)).collect()
    };

    // 글 줄과 상자 높이
    let wrap = |s: &str| wrap_label(s, BOX_W - TEXT_PAD);
    let height = |lines: &[String]| lines.len() as f64 * LINE_H + BOX_PAD;
    let names: Vec<Vec<String>> = c.periods.iter().map(|p| wrap(&p.name)).collect();
    let events: Vec<Vec<Vec<String>>> = c.periods.iter().map(|p| p.events.iter().map(|(e, _)| wrap(e)).collect()).collect();
    let stacks: Vec<f64> = events.iter().map(|e| e.iter().map(|l| height(l) + EVENT_GAP).sum::<f64>() - EVENT_GAP).collect();
    let stack_h = stacks.iter().copied().fold(0.0, f64::max);
    let sections: Vec<(&Group, f64, Vec<String>)> = groups
        .iter()
        .filter_map(|g| {
            let w = g.count as f64 * BOX_W + (g.count - 1) as f64 * COL_GAP;
            Some((g, w, wrap_label(&c.sections[g.section?].name, w - TEXT_PAD)))
        })
        .collect();

    // 세로 자리
    let title = &head.title.text;
    let section_y = if title.is_empty() { PAD_T } else { PAD_T + (TITLE_SIZE + 8.0) };
    let mut period_y = section_y;
    let mut section_h = 0.0;
    if let Some(n) = sections.iter().map(|(.., l)| l.len()).max() {
        section_h = n.max(1) as f64 * LINE_H + SECTION_PAD;
        period_y += section_h + SECTION_GAP;
    }
    let period_h = names.iter().map(|l| height(l)).fold(LINE_H + BOX_PAD, f64::max);
    let axis_y = period_y + period_h + AXIS_GAP;
    let events_y = axis_y + EVENT_TOP;
    let total_h = if stack_h == 0.0 { axis_y + 14.0 } else { events_y + stack_h + DROP_END + 9.0 };

    let axis_x1 = PAD_X - 6.0;
    let axis_x2 = col_x(c.periods.len() - 1) + BOX_W + TAIL;
    let mut total_w = axis_x2 + 4.0;
    if !title.is_empty() {
        total_w = total_w.max(text_w(title, TITLE_SIZE) + PAD_X + 8.0);
    }

    let mut s = Writer::begin(total_w, total_h, head, "타임라인");
    let triangle = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        format!("M{} {} L{} {} L{} {} Z", f1(a.0), f1(a.1), f1(b.0), f1(b.1), f1(c.0), f1(c.1))
    };

    // 점선(시기 → 사건)과 시간축. 사건 상자가 덮는다
    for (i, h) in stacks.iter().enumerate().filter(|(i, _)| !events[*i].is_empty()) {
        let cx = col_x(i) + BOX_W / 2.0;
        let end = events_y + h + DROP_END;
        s.line("tl-drop", cx, period_y + period_h + 1.0, cx, end);
        s.path("tl-head", &triangle((cx, end + 5.0), (cx - 3.0, end), (cx + 3.0, end)));
    }
    s.line("tl-axis", axis_x1, axis_y, axis_x2 - 7.0, axis_y);
    s.path("tl-head", &triangle((axis_x2, axis_y), (axis_x2 - 7.0, axis_y - 4.0), (axis_x2 - 7.0, axis_y + 4.0)));

    for (i, events) in events.iter().enumerate() {
        let mut y = events_y;
        for lines in events {
            let at = [col_x(i), y, BOX_W, height(lines)];
            s.round_rect("tl-evn-bg", at, 5.0);
            s.round_rect(&class("tl-evn", colors[i]), at, 5.0);
            s.box_text("tl-evn-t", at, lines);
            y += height(lines) + EVENT_GAP;
        }
    }
    for (i, lines) in names.iter().enumerate() {
        let at = [col_x(i), period_y, BOX_W, period_h];
        s.round_rect(&class("tl-per", colors[i]), at, 5.0);
        s.box_text("tl-per-t", at, lines);
    }
    for (g, w, lines) in &sections {
        let at = [col_x(g.first), section_y, *w, section_h];
        s.round_rect(&class("tl-sec", g.color), at, 3.0);
        s.box_text("tl-sec-t", at, lines);
    }
    if !title.is_empty() {
        s.line_text("tl-title", PAD_X, PAD_T + 12.75, TITLE_SIZE, title); // 12.75 = 15*0.85
    }
    s.end()
}
