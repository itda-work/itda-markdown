//! 순서도 그리기. 클래스: `sq-par`·`sq-par-t`(참여자) `sq-fig`·`sq-fig-h`(사람 모양) `sq-box`·`sq-box-t`(무리) `sq-life`(생명선)
//! `sq-rect`(rect 띠) `sq-frame`·`sq-lab`·`sq-lab-t`(묶음) `sq-div`·`sq-sec-t`(구획·조건 글) `sq-msg`(+`sq-dt`)·`sq-head`·`sq-cross`(메시지)
//! `sq-tbg`·`sq-msg-t`(글 바탕·글) `sq-num`·`sq-num-t`(번호) `sq-note`·`sq-note-t`(메모) `sq-act`(활성) `sq-title`.

use super::layout::{
    ACTIVE_W, ACTOR_W, Frame, GLYPH_GAP, GLYPH_H, GROUP_PAD, LABEL_H, LABEL_PAD, LABEL_W, LOOP_PAD, Layout, Message, NUM_R,
    PAD_T, SELF_DROP, TITLE_SIZE, strip_h,
};
use super::{Arrow, Block, Chart, Tip};
use crate::math::{max, min};
use crate::reader::Head;
use crate::{LINE_H, Writer, f1, lines_w, text_w};

/// 그림 좌우 여백.
const PAD_X: f64 = 10.0;
/// 채운 화살촉의 길이와 반 너비.
const HEAD_L: f64 = 11.0;
const HEAD_W: f64 = 5.0;
/// 가위표의 반 크기.
const CROSS: f64 = 4.0;

fn path_d(points: &[(f64, f64)], close: bool) -> String {
    let points: Vec<String> = points.iter().map(|(x, y)| format!("{} {}", f1(*x), f1(*y))).collect();
    format!("M{}{}", points.join("L"), if close { "Z" } else { "" })
}

pub(super) fn draw(c: &Chart, l: &Layout, head: &Head) -> String {
    let (first, last) = (l.center[0], l.center[l.center.len() - 1]);
    let mut min_x = min(l.min_x - PAD_X, first - ACTOR_W / 2.0 - PAD_X);
    let mut max_x = max(l.max_x + PAD_X, last + ACTOR_W / 2.0 + PAD_X);
    for b in &l.bands {
        min_x = min(min_x, b.left - GROUP_PAD - PAD_X);
        max_x = max(max_x, b.right + GROUP_PAD + PAD_X);
    }
    let dx = -min_x + PAD_X;
    let at = |x: f64| x + dx;
    let mut total_w = max_x - min_x + PAD_X;
    let title = &head.title.text;
    if !title.is_empty() {
        total_w = total_w.max(text_w(title, TITLE_SIZE) + 2.0 * PAD_X);
    }
    let mut s = Writer::begin(total_w, l.mirror_top + l.actor_h + PAD_T, head, "순서도");

    let framed = || l.frames.iter().filter(|f| f.block != Block::Rect);
    for f in l.frames.iter().filter(|f| f.block == Block::Rect) {
        s.rect("sq-rect", at(f.x1), f.top, f.x2 - f.x1, f.bottom - f.top);
    }
    for b in &l.bands {
        let mut top = l.actor_top - if b.lines.is_empty() { GROUP_PAD } else { b.strip() };
        let bottom = l.mirror_top + l.actor_h + GROUP_PAD;
        s.rect("sq-box", at(b.left - GROUP_PAD), top, b.right - b.left + 2.0 * GROUP_PAD, bottom - top);
        if b.lines.is_empty() {
            continue;
        }
        let (x, y) = (f1(at(b.left)), f1(top + GROUP_PAD));
        s.open("text", &[("class", "sq-box-t"), ("x", &x), ("y", &y), ("font-size", "14")]);
        for line in &b.lines {
            s.span(at(b.left), top + GROUP_PAD + 11.9, line); // 11.9 = 14*0.85
            top += LINE_H;
        }
        s.close("text");
    }
    // 생명선 — 글 바탕이 덮게 먼저 그린다
    for &c in &l.center {
        s.line("sq-life", at(c), l.actor_top + l.actor_h, at(c), l.mirror_top);
    }
    for f in framed() {
        frame(&mut s, f, &at);
    }
    for a in &l.actives {
        s.rect("sq-act", at(a.x), a.y, ACTIVE_W, a.h);
    }
    for m in &l.messages {
        message(&mut s, m, &at);
    }
    // 조건 글·구획 글 — 막대·생명선·메시지가 가리지 않게 뒤에 그린다
    for f in framed() {
        let mut text = |x: f64, y: f64, inner: f64, h: f64, lines: &[String]| {
            let w = lines_w(lines);
            if w <= 0.0 {
                return;
            }
            let w = if w > inner { inner } else { w };
            let x = at(x + (inner - w) / 2.0);
            s.rect("sq-tbg", x - 2.0, y, w + 4.0, max(h, lines.len() as f64 * LINE_H) + 2.0);
            s.box_text("sq-sec-t", [x, y, w, h], lines);
        };
        let x = f.x1 + LABEL_W + LABEL_PAD;
        text(x, f.top, f.x2 - LOOP_PAD - x, f.head_h, &f.lines);
        for (y, lines) in &f.sections {
            text(f.x1 + LOOP_PAD, *y, f.x2 - f.x1 - 2.0 * LOOP_PAD, strip_h(lines.len()) - 4.0, lines);
        }
    }
    for n in &l.notes {
        let [x, y, w, h] = n.at;
        s.rect("sq-note", at(x), y, w, h);
        s.box_text("sq-note-t", [at(x), y, w, h], &n.lines);
    }
    // 참여자는 위와 아래에 두 번 그린다
    for top in [l.actor_top, l.mirror_top] {
        for ((a, center), lines) in c.actors.iter().zip(&l.center).zip(&l.names) {
            let x = at(center - ACTOR_W / 2.0);
            let mut y = top;
            if a.person {
                person(&mut s, x, top);
                y += GLYPH_H + GLYPH_GAP;
            } else {
                s.round_rect("sq-par", [x, top, ACTOR_W, l.actor_h], 3.0);
            }
            s.box_text("sq-par-t", [x, y, ACTOR_W, l.actor_h - (y - top)], lines);
        }
    }
    if !title.is_empty() {
        s.line_text("sq-title", PAD_X, PAD_T + 12.75, TITLE_SIZE, title); // 12.75 = 15*0.85
    }
    s.end()
}

/// 묶음 테두리·머리 칸·구획 점선.
fn frame(s: &mut Writer, f: &Frame, at: &impl Fn(f64) -> f64) {
    s.rect("sq-frame", at(f.x1), f.top, f.x2 - f.x1, f.bottom - f.top);
    let cut = 7.0; // 잘린 모서리
    let corners = [
        (at(f.x1), f.top),
        (at(f.x1 + LABEL_W), f.top),
        (at(f.x1 + LABEL_W), f.top + LABEL_H - cut),
        (at(f.x1 + LABEL_W - cut * 1.2), f.top + LABEL_H),
        (at(f.x1), f.top + LABEL_H),
    ];
    s.path("sq-lab", &path_d(&corners, true));
    s.box_text("sq-lab-t", [at(f.x1), f.top, LABEL_W, LABEL_H], &[f.block.name().to_owned()]);
    for (y, _) in &f.sections {
        s.line("sq-div", at(f.x1), *y, at(f.x2), *y);
    }
}

/// 메시지 — 글 바탕·글·선·화살촉·번호.
fn message(s: &mut Writer, m: &Message, at: &impl Fn(f64) -> f64) {
    let cx = if m.is_self { m.start } else { (m.start + m.over) / 2.0 };
    if m.text_w > 0.0 {
        let x = at(cx - m.text_w / 2.0);
        s.rect("sq-tbg", x - 2.0, m.y0 - 1.0, m.text_w + 4.0, m.y1 - m.y0 + 2.0);
        s.box_text("sq-msg-t", [x, m.y0, m.text_w, m.y1 - m.y0], &m.lines);
    }
    let class = if m.arrow.dotted { "sq-msg sq-dt" } else { "sq-msg" };
    if m.is_self {
        let (y0, y1) = (m.arrow_y, m.arrow_y + SELF_DROP);
        let turn = [(at(m.start), y0), (at(m.over), y0), (at(m.over), y1), (at(m.start + HEAD_L + 1.0), y1)];
        s.path(class, &path_d(&turn, false));
        arrow_tip(s, at(m.start + 1.0), y1, -1.0, m.arrow);
        if m.arrow.both {
            arrow_tip(s, at(m.start + 1.0), y0, 1.0, m.arrow);
        }
        if let Some(n) = &m.num {
            number(s, at(m.start - NUM_R - 2.0), y0, n);
        }
        return;
    }
    let dir = if m.over < m.start { -1.0 } else { 1.0 };
    let (mut x1, mut x2) = (m.start, m.over);
    let short = if m.num.is_some() { 2.0 * NUM_R + 2.0 } else { 0.0 }; // 번호 자리
    if m.arrow.tip != Tip::None {
        x2 -= dir * 2.0;
    }
    if m.arrow.both {
        x1 += dir * 2.0;
    }
    s.line(class, at(x1 + short * dir), m.arrow_y, at(x2), m.arrow_y);
    arrow_tip(s, at(m.over), m.arrow_y, dir, m.arrow);
    if m.arrow.both {
        arrow_tip(s, at(m.start), m.arrow_y, -dir, m.arrow);
    }
    if let Some(n) = &m.num {
        number(s, at(m.start + dir * (NUM_R + 1.0)), m.arrow_y, n);
    }
}

/// 사람 모양 — 머리 원과 몸.
fn person(s: &mut Writer, x: f64, top: f64) {
    let cx = x + ACTOR_W / 2.0;
    let head = top + 4.0;
    let body = head + 14.0;
    let end = top + 4.0 + GLYPH_H;
    s.shape("circle", "sq-fig-h", &[("cx", cx), ("cy", head + 7.0), ("r", 7.0)]);
    s.line("sq-fig", cx, body, cx, end - 8.0);
    s.line("sq-fig", cx - 8.0, body + 5.0, cx + 8.0, body + 5.0);
    s.path("sq-fig", &path_d(&[(cx - 7.0, end), (cx, end - 8.0), (cx, end - 8.0), (cx + 7.0, end)], false));
}

fn number(s: &mut Writer, x: f64, y: f64, (text, size): &(String, f64)) {
    s.shape("circle", "sq-num", &[("cx", x), ("cy", y), ("r", NUM_R)]);
    s.mid_text("sq-num-t", x, y + size * 0.35, *size, text);
}

/// 화살촉. `dir` 은 화살표의 방향(1 이면 오른쪽)이다.
fn arrow_tip(s: &mut Writer, x: f64, y: f64, dir: f64, arrow: Arrow) {
    match arrow.tip {
        Tip::None => {}
        Tip::Filled => {
            let back = x - dir * HEAD_L;
            s.path("sq-head", &path_d(&[(x, y), (back, y - HEAD_W), (back, y + HEAD_W)], true));
        }
        Tip::Open => {
            let back = x - dir * 9.0;
            s.path("sq-head", &path_d(&[(x, y), (back, y - 6.0), (x - dir * 5.0, y), (back, y + 6.0)], true));
        }
        Tip::Cross => {
            let c = x + dir * CROSS;
            let stroke = |y1: f64, y2: f64| format!("M{} {} L{} {}", f1(c - CROSS), f1(y1), f1(c + CROSS), f1(y2));
            s.path("sq-cross", &(stroke(y - CROSS, y + CROSS) + &stroke(y + CROSS, y - CROSS)));
        }
    }
}
