//! 순서도의 자리 — 참여자 사이 간격을 글 폭으로 정하고, 사건을 차례로 걸으며 세로 자리를 정한다. x 는 첫 참여자 상자의 왼쪽을 0 으로 둔
//! 값이고 그릴 때 옮긴다.

use super::{Arrow, Block, Chart, Event, MAX_NUM_DIGITS, Place};
use crate::float::format_f;
use crate::math::{max, min};
use crate::reader::Head;
use crate::{Error, LINE_H, lines_w, text_w, wrap_label};

/// 그림 위 여백.
pub(super) const PAD_T: f64 = 10.0;
/// 참여자 상자 폭. 긴 이름은 줄을 바꾼다.
pub(super) const ACTOR_W: f64 = 150.0;
/// 상자 안 글자의 좌우 여백 합.
const ACTOR_PAD: f64 = 10.0;
/// 참여자 사이 최소 간격.
const ACTOR_GAP: f64 = 50.0;
/// 참여자 상자 안 글자의 위아래 여백 합.
const ROW_PAD: f64 = 12.0;
/// 사람 모양의 높이와 이름까지의 사이.
pub(super) const GLYPH_H: f64 = 34.0;
pub(super) const GLYPH_GAP: f64 = 6.0;
/// box 사이 추가 간격.
const GROUP_GAP: f64 = 12.0;
/// box 띠 안쪽 여백.
pub(super) const GROUP_PAD: f64 = 8.0;
/// 메시지 글의 줄 너비와 행 최소 높이.
const MSG_WRAP: f64 = 220.0;
const MSG_MIN: f64 = 35.0;
const NOTE_WRAP: f64 = 200.0;
const NOTE_PAD: f64 = 10.0;
const NOTE_MIN: f64 = 50.0;
/// 묶음 여백 — 중첩마다 안쪽으로 깊이만큼.
pub(super) const LOOP_PAD: f64 = 10.0;
/// 묶음 머리 칸.
pub(super) const LABEL_W: f64 = 50.0;
pub(super) const LABEL_H: f64 = 20.0;
/// 머리 칸과 조건 글 사이.
pub(super) const LABEL_PAD: f64 = 6.0;
/// 조건 글의 줄 너비.
const COND_W: f64 = 240.0;
/// 활성 막대 폭.
pub(super) const ACTIVE_W: f64 = 10.0;
/// 자기 메시지가 내려가는 높이.
pub(super) const SELF_DROP: f64 = 24.0;
/// 번호 동그라미의 반지름.
pub(super) const NUM_R: f64 = 6.0;
pub(super) const TITLE_SIZE: f64 = 15.0;

/// 메시지 한 행.
pub(super) struct Message {
    pub arrow: Arrow,
    pub lines: Vec<String>,
    pub text_w: f64,
    /// 화살표의 시작과 먼 쪽 끝(자기 메시지는 오른쪽 끝).
    pub start: f64,
    pub over: f64,
    pub is_self: bool,
    /// 표시할 번호와 글자 크기.
    pub num: Option<(String, f64)>,
    /// 글의 위·아래.
    pub y0: f64,
    pub y1: f64,
    pub arrow_y: f64,
}

pub(super) struct Note {
    pub lines: Vec<String>,
    /// x·y·너비·높이.
    pub at: [f64; 4],
}

/// 묶음의 테두리.
pub(super) struct Frame {
    pub block: Block,
    /// 대괄호로 감싼 조건 글의 줄.
    pub lines: Vec<String>,
    /// 머리 줄 높이.
    pub head_h: f64,
    pub x1: f64,
    pub x2: f64,
    pub top: f64,
    pub bottom: f64,
    /// else·and·option 구획의 y 와 글 줄.
    pub sections: Vec<(f64, Vec<String>)>,
}

/// 활성 막대.
pub(super) struct Active {
    pub x: f64,
    pub y: f64,
    pub h: f64,
}

/// 참여자가 있는 무리의 띠.
pub(super) struct Band {
    pub left: f64,
    pub right: f64,
    /// 이름의 줄(이름이 없으면 빈 목록).
    pub lines: Vec<String>,
}

impl Band {
    /// 이름 칸 높이.
    pub fn strip(&self) -> f64 {
        self.lines.len() as f64 * LINE_H + 2.0 * GROUP_PAD
    }
}

#[derive(Default)]
pub(super) struct Layout {
    /// 참여자마다의 가운데와 이름 줄.
    pub center: Vec<f64>,
    pub names: Vec<Vec<String>>,
    /// 참여자 행의 높이와 위·아래 행의 자리.
    pub actor_h: f64,
    pub actor_top: f64,
    pub mirror_top: f64,
    pub bands: Vec<Band>,
    pub messages: Vec<Message>,
    pub notes: Vec<Note>,
    pub frames: Vec<Frame>,
    pub actives: Vec<Active>,
    pub min_x: f64,
    pub max_x: f64,
    /// 참여자별 열린 활성.
    open: Vec<Vec<Active>>,
    /// 열린 묶음(`frames` 의 차례).
    stack: Vec<usize>,
    pos: f64,
}

/// 세는 번호. 표시하지 않는 구간의 메시지도 센다.
struct Counter {
    next: f64,
    step: f64,
    shown: bool,
}

/// 빈 글은 줄이 없다.
fn wrap(text: &str, width: f64) -> Vec<String> {
    if text.is_empty() { Vec::new() } else { wrap_label(text, width) }
}

/// 조건 글을 대괄호로 감싸 줄로 나눈다.
fn cond_lines(text: &str) -> Vec<String> {
    if text.is_empty() { Vec::new() } else { wrap_label(&format!("[{text}]"), COND_W) }
}

/// 조건 글의 줄 수에 맞춘 머리·구획 줄 높이.
pub(super) fn strip_h(lines: usize) -> f64 {
    (lines as f64 * LINE_H + 12.0).max(LABEL_H + LOOP_PAD)
}

/// 이웃 참여자 가운데 사이에 필요한 간격 — 이웃 사이의 메시지·메모 글만 센다(건너뛴 메시지는 넓히지 않는다).
fn gaps(c: &Chart) -> Vec<f64> {
    let mut need = vec![ACTOR_GAP + ACTOR_W; c.actors.len() - 1];
    // i 의 왼쪽·오른쪽 간격
    let mut add = |gap: Option<usize>, w: f64| {
        if let Some(n) = gap.and_then(|g| need.get_mut(g))
            && w > *n
        {
            *n = w;
        }
    };
    let left = |i: usize| i.checked_sub(1);
    for (e, _) in &c.events {
        match e {
            Event::Message { from, to, text, .. } => {
                let w = lines_w(&wrap(text, MSG_WRAP)) + 2.0 * ACTOR_PAD + ACTOR_GAP;
                if from == to {
                    add(left(*from), w / 2.0 + ACTOR_GAP);
                    add(Some(*from), w / 2.0 + ACTOR_GAP);
                } else if from.abs_diff(*to) == 1 {
                    add(Some(*from.min(to)), w);
                }
            }
            Event::Note { place, actor, other, text } => {
                let w = lines_w(&wrap_label(text, NOTE_WRAP)) + 2.0 * ACTOR_PAD;
                match place {
                    Place::Right => add(Some(*actor), w + ACTOR_GAP),
                    Place::Left => add(left(*actor), w + ACTOR_GAP),
                    Place::Over => {
                        add(left(other.unwrap_or(*actor)), w / 2.0 + ACTOR_GAP);
                        add(Some(*actor), w / 2.0 + ACTOR_GAP);
                    }
                }
            }
            _ => {}
        }
    }
    need
}

pub(super) fn layout(c: &Chart, head: &Head) -> Result<Layout, Error> {
    let mut l = Layout { min_x: f64::MAX, max_x: -f64::MAX, ..Layout::default() };
    l.open.resize_with(c.actors.len(), Vec::new);
    let mut x = ACTOR_W / 2.0;
    l.center.push(x);
    for (pair, mut gap) in c.actors.windows(2).zip(gaps(c)) {
        if pair[0].group != pair[1].group {
            gap += 2.0 * GROUP_GAP;
        }
        x += gap;
        l.center.push(x);
    }
    l.actor_h = 36.0;
    for a in &c.actors {
        let lines = wrap_label(&a.name, ACTOR_W - ACTOR_PAD);
        let mut h = lines.len() as f64 * LINE_H + ROW_PAD;
        if a.person {
            h += GLYPH_H + GLYPH_GAP;
        }
        l.actor_h = max(l.actor_h, h);
        l.names.push(lines);
    }

    l.actor_top = PAD_T;
    if !head.title.text.is_empty() {
        l.actor_top += TITLE_SIZE + 8.0;
    }
    // 무리 이름은 띠 폭 안에서 줄을 바꾸고, 참여자 행은 가장 높은 이름 칸만큼 내려간다
    for (i, g) in c.groups.iter().enumerate().filter(|(i, _)| c.has_members(*i)) {
        let (mut left, mut right) = (f64::MAX, -f64::MAX);
        for (_, x) in c.actors.iter().zip(&l.center).filter(|(a, _)| a.group == Some(i)) {
            left = min(left, x - ACTOR_W / 2.0);
            right = max(right, x + ACTOR_W / 2.0);
        }
        l.bands.push(Band { left, right, lines: wrap(&g.name, max(right - left - 2.0 * GROUP_PAD, 100.0)) });
    }
    l.actor_top += l.bands.iter().filter(|b| !b.lines.is_empty()).map(Band::strip).fold(0.0, f64::max);
    l.pos = l.actor_top + l.actor_h + 10.0;

    let mut count = Counter { next: 1.0, step: 1.0, shown: false };
    for (e, line) in &c.events {
        match e {
            Event::Message { from, to, arrow, text } => l.message(*from, *to, *arrow, text, &mut count, *line)?,
            Event::Note { place, actor, other, text } => l.note(*place, *actor, *other, text),
            Event::Activate(i) => l.activate(*i),
            Event::Deactivate(i) => l.deactivate(*i),
            Event::Number { start, step } => {
                count.shown = true;
                if *start != 0.0 {
                    count.next = *start;
                }
                if *step != 0.0 {
                    count.step = *step;
                }
            }
            Event::NumberOff => count.shown = false,
            Event::Open { block, text } => l.open_frame(*block, text),
            Event::Section(text) => l.section(text),
            Event::End => l.close_frame(),
        }
    }
    // 닫히지 않은 활성은 막대를 그리지 않는다
    l.mirror_top = l.pos + 20.0;
    Ok(l)
}

impl Layout {
    /// 참여자의 활성 가장자리 — 열린 활성의 바깥쪽, 없으면 가운데 ±1.
    fn edges(&self, i: usize) -> (f64, f64) {
        if self.open[i].is_empty() {
            return (self.center[i] - 1.0, self.center[i] + 1.0);
        }
        let (mut left, mut right) = (f64::MAX, -f64::MAX);
        for a in &self.open[i] {
            left = min(left, a.x);
            right = max(right, a.x + ACTIVE_W);
        }
        (left, right)
    }

    /// 조각의 가로 범위를 그림 전체와 열린 묶음에 넣는다 — 겉의 묶음일수록 여백이 넓다.
    fn insert(&mut self, x1: f64, x2: f64) {
        self.min_x = min(self.min_x, x1);
        self.max_x = max(self.max_x, x2);
        for (k, &f) in self.stack.iter().enumerate() {
            let n = (self.stack.len() - k) as f64;
            let f = &mut self.frames[f];
            f.x1 = min(f.x1, x1 - n * LOOP_PAD);
            f.x2 = max(f.x2, x2 + n * LOOP_PAD);
        }
    }

    fn message(&mut self, a: usize, b: usize, arrow: Arrow, text: &str, n: &mut Counter, line: usize) -> Result<(), Error> {
        let lines = wrap(text, MSG_WRAP);
        let tw = lines_w(&lines);
        let ((fl, fr), (tl, tr)) = (self.edges(a), self.edges(b));
        let is_self = a == b;
        let (start, over) = if is_self {
            (fr, fr + max(ACTOR_W / 2.0, tw / 2.0))
        } else if fl <= tl {
            (fr, tl)
        } else {
            (fl, tr)
        };
        let y0 = self.pos + 6.0;
        let y1 = if tw == 0.0 { y0 } else { y0 + lines.len() as f64 * LINE_H };
        let arrow_y = y1 + 8.0;
        let mut num = None;
        if n.shown {
            let s = format_f(n.next);
            if s.len() > MAX_NUM_DIGITS {
                return Err(Error::new(
                    line,
                    format!("autonumber 번호가 {MAX_NUM_DIGITS} 자리를 넘음 — 번호는 {MAX_NUM_DIGITS} 자리까지 그린다"),
                ));
            }
            let size = match s.len() {
                6.. => 7.0,
                4.. => 9.0,
                _ => 11.0,
            };
            num = Some((s, size));
        }
        n.next = ((n.next + n.step) * 100.0).round() / 100.0;

        // 범위 — 글·선·번호
        let cx = (start + over) / 2.0;
        let (left, right) = if is_self { (start - tw / 2.0, over) } else { (cx - tw / 2.0, cx + tw / 2.0) };
        let (mut xl, mut xr) = (min(left, min(start, over)), max(right, max(start, over)));
        if let Some((s, size)) = &num {
            let out = 2.0 * NUM_R + 2.0;
            let edge = if is_self || start <= over { start - out } else { start + out };
            let w = text_w(s, *size);
            xl = min(xl, edge - w / 2.0);
            xr = max(xr, edge + w / 2.0);
        }
        self.insert(xl, xr);
        let mut row = max(MSG_MIN, y1 - y0 + 8.0 + 8.0);
        if is_self {
            row = max(row, y1 - y0 + 8.0 + SELF_DROP + 8.0);
        }
        self.pos += row;
        self.messages.push(Message { arrow, lines, text_w: tw, start, over, is_self, num, y0, y1, arrow_y });
        Ok(())
    }

    fn note(&mut self, place: Place, a: usize, other: Option<usize>, text: &str) {
        let lines = wrap_label(text, NOTE_WRAP);
        let mut w = max(NOTE_MIN, lines_w(&lines) + 2.0 * NOTE_PAD);
        let c = self.center[a];
        let x = match (place, other) {
            (Place::Left, _) => c - ACTOR_GAP / 2.0 - w,
            (Place::Right, _) => c + ACTOR_GAP / 2.0,
            (Place::Over, None) => c - w / 2.0,
            (Place::Over, Some(b)) => {
                let d = self.center[b];
                w = max(w, (c - d).abs() + ACTOR_GAP);
                min(c, d) - ACTOR_GAP / 2.0
            }
        };
        self.pos += LOOP_PAD;
        let h = lines.len() as f64 * LINE_H + 2.0 * NOTE_PAD;
        self.notes.push(Note { lines, at: [x, self.pos, w, h] });
        self.pos += h + LOOP_PAD;
        self.insert(x, x + w);
    }

    /// 활성 막대를 연다. 겹친 활성은 막대 폭의 절반씩 옆으로 민다.
    fn activate(&mut self, i: usize) {
        let x = self.center[i] + self.open[i].len() as f64 * ACTIVE_W / 2.0;
        self.open[i].push(Active { x, y: self.pos + 2.0, h: 0.0 });
        self.insert(x, x + ACTIVE_W);
    }

    /// 가장 최근의 활성을 막대로 만든다. 너무 짧으면 위를 올려 최소 높이를 만든다.
    fn deactivate(&mut self, i: usize) {
        let Some(mut a) = self.open[i].pop() else { return };
        if a.y + 18.0 > self.pos {
            a.y = self.pos - 6.0;
            self.pos += 12.0;
        }
        a.h = self.pos - a.y;
        self.insert(a.x, a.x + ACTIVE_W);
        self.actives.push(a);
    }

    fn open_frame(&mut self, block: Block, text: &str) {
        self.pos += LOOP_PAD;
        let lines = cond_lines(text);
        let head_h = if block == Block::Rect { 0.0 } else { strip_h(lines.len()) };
        self.stack.push(self.frames.len());
        let (x1, x2) = (f64::MAX, -f64::MAX);
        self.frames.push(Frame { block, lines, head_h, x1, x2, top: self.pos, bottom: 0.0, sections: Vec::new() });
        self.pos += head_h;
    }

    fn section(&mut self, text: &str) {
        self.pos += LOOP_PAD + 4.0;
        let lines = cond_lines(text);
        let h = strip_h(lines.len()) - 4.0;
        if let Some(&f) = self.stack.last() {
            self.frames[f].sections.push((self.pos, lines));
        }
        self.pos += h;
    }

    /// 묶음을 닫는다. 빈 묶음은 참여자 전체 범위에 그리고, 폭은 머리 칸과 조건 글이 들어가게 넓힌다.
    fn close_frame(&mut self) {
        let Some(i) = self.stack.pop() else { return };
        self.pos += LOOP_PAD;
        let f = &mut self.frames[i];
        f.bottom = self.pos;
        if f.x1 == f64::MAX {
            f.x1 = self.center[0] - ACTOR_W / 2.0 - LOOP_PAD;
            f.x2 = self.center[self.center.len() - 1] + ACTOR_W / 2.0 + LOOP_PAD;
        }
        let need = f.min_width();
        if f.x2 - f.x1 < need {
            let c = (f.x1 + f.x2) / 2.0;
            (f.x1, f.x2) = (c - need / 2.0, c + need / 2.0);
        }
        let (x1, x2) = (f.x1, f.x2);
        self.insert(x1, x2);
    }
}

impl Frame {
    /// 머리 칸·조건 글·구획 글이 들어가는 최소 폭.
    fn min_width(&self) -> f64 {
        if self.block == Block::Rect {
            return 0.0;
        }
        let mut need = 2.0 * LOOP_PAD + LABEL_W;
        let w = lines_w(&self.lines);
        if w > 0.0 {
            need += LABEL_PAD + w;
        }
        for (_, lines) in &self.sections {
            let w = lines_w(lines);
            if w > 0.0 && 2.0 * LOOP_PAD + w > need {
                need = 2.0 * LOOP_PAD + w;
            }
        }
        need
    }
}
