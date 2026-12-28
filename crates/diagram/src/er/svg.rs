//! ER 의 SVG 쓰기. 클래스: `er-rel`(+`er-dash`)·`er-mk`·`er-mko`(관계 선과 끝 기호) `er-rbg`·`er-role`(역할) `er-box`·`er-rim`·
//! `er-row-a`·`er-row-b`·`er-div`(상자와 표) `er-name`·`er-at`·`er-key`·`er-cmt`(글).

use super::layout::{Box, CELL_PAD_X, Column, End, Laid, MARK_HALF, ROW_PAD_Y};
use super::{Card, Chart};
use crate::layered::{Pt, basis};
use crate::reader::Head;
use crate::shape::p2;
use crate::svg::BASELINE;
use crate::{FONT_SIZE, LINE_H, Writer, f1};

/// 막대의 반 길이.
const BAR_HALF: f64 = 7.0;
/// 까마귀발이 모이는 점까지.
const FOOT_LEN: f64 = 14.0;
const CIRCLE_R: f64 = 5.0;

/// 끝 기호의 선 조각들과 동그라미의 가운데.
fn mark(e: &End) -> (Vec<[Pt; 2]>, Option<Pt>) {
    let bar = |d: f64| [e.side(e.at(d), BAR_HALF), e.side(e.at(d), -BAR_HALF)];
    let foot = |s: f64| [e.at(FOOT_LEN), e.side(e.tip, s)];
    match e.card {
        Card::ExactlyOne => (vec![bar(9.0), bar(15.0)], None),
        Card::ZeroOrOne => (vec![bar(9.0)], Some(e.at(19.0))),
        Card::OneOrMore => (vec![foot(MARK_HALF), foot(-MARK_HALF), bar(18.0)], None),
        Card::ZeroOrMore => (vec![foot(MARK_HALF), foot(-MARK_HALF)], Some(e.at(20.0))),
    }
}

/// 선 조각들의 경로.
fn segments(segs: &[[Pt; 2]]) -> String {
    let segs: Vec<String> = segs.iter().map(|[a, b]| format!("M{} L{}", p2(*a), p2(*b))).collect();
    segs.join(" ")
}

pub(super) fn draw(c: &Chart, l: &Laid, head: &Head) -> String {
    let mut s = Writer::begin(l.w, l.h, head, "ER 다이어그램");
    if !c.relations.is_empty() {
        s.open("g", &[("class", "er-rels")]);
        for (r, e) in c.relations.iter().zip(&l.edges) {
            s.path(if r.identifying { "er-rel" } else { "er-rel er-dash" }, &basis(&e.pts));
        }
        s.close("g");
        s.open("g", &[("class", "er-marks")]);
        for e in l.ends.iter().flatten() {
            let (segs, circle) = mark(e);
            s.path("er-mk", &segments(&segs));
            if let Some(p) = circle {
                s.shape("circle", "er-mko", &[("cx", p.x), ("cy", p.y), ("r", CIRCLE_R)]);
            }
        }
        s.close("g");
        s.edge_labels(["er-roles", "er-rbg", "er-role"], l.edges.iter());
    }
    s.open("g", &[("class", "er-ents")]);
    for (b, &at) in l.boxes.iter().zip(&l.at) {
        draw_box(&mut s, b, at);
    }
    s.close("g");
    s.end()
}

fn draw_box(s: &mut Writer, b: &Box, c: Pt) {
    let (x0, y0) = (c.x - b.w / 2.0, c.y - b.h / 2.0);
    let top = y0 + b.head_h;
    s.rect("er-box", x0, y0, b.w, b.h);
    if let [rows @ .., _] = &*b.rows {
        let mut y = top;
        for (i, r) in b.rows.iter().enumerate() {
            s.rect(if i % 2 == 1 { "er-row-b" } else { "er-row-a" }, x0, y, b.w, r.h);
            y += r.h;
        }
        let across = |y: f64| [Pt::new(x0, y), Pt::new(x0 + b.w, y)];
        let mut lines = vec![across(top)];
        let mut x = x0;
        for (_, w) in &b.cols[..b.cols.len() - 1] {
            x += w;
            lines.push([Pt::new(x, top), Pt::new(x, y0 + b.h)]);
        }
        let mut y = top;
        for r in rows {
            y += r.h;
            lines.push(across(y));
        }
        s.path("er-div", &segments(&lines));
    }
    s.rect("er-rim", x0, y0, b.w, b.h);
    s.center_lines("er-name", Pt::new(c.x, y0 + b.head_h / 2.0), &b.name);
    let mut y = top;
    for r in &b.rows {
        let mut x = x0;
        for (&(col, w), cell) in b.cols.iter().zip(&r.cells) {
            let class = match col {
                Column::Main => "er-at",
                Column::Key => "er-key",
                Column::Comment => "er-cmt",
            };
            let tx = x + CELL_PAD_X;
            match &**cell {
                [line] if line.is_empty() => {}
                [line] => s.line_text(class, tx, y + ROW_PAD_Y + LINE_H / 2.0 + BASELINE, FONT_SIZE, line),
                lines => {
                    s.open("text", &[("class", class), ("font-size", &f1(FONT_SIZE))]);
                    for (i, line) in lines.iter().enumerate() {
                        s.span(tx, y + ROW_PAD_Y + LINE_H * (i as f64 + 0.5) + BASELINE, line);
                    }
                    s.close("text");
                }
            }
            x += w;
        }
        y += r.h;
    }
}
