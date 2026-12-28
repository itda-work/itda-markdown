//! 표 칸의 짧은 낱말 지키기. 쪽의 overflow-wrap: anywhere(web/base.css .page)는 긴 URL 이 쪽 밖으로 나가지 않게 하지만 칸의 최소 너비도 한 글자로
//! 만들어, 긴 글 열 옆의 「담당자」 가 한 글자씩 세로로 쪼개졌다. 낱말마다 쪼갤지를 CSS 로는 가를 수 없어(overflow-wrap: break-word 로 두면 URL 표·
//! 열 많은 표가 쪽을 넘고, max-width 로 막으면 긴 글 열까지 좁아진다 — WebKit 실측) 렌더가 표시하고 CSS 가 따른다:
//!
//! - `table[data-words="s|m|l"]`: 이 표는 낱말을 쪼개지 않아도 들어간다. 값은 필요한 너비의 단계다 — 좁은 이어보기에서 어디까지 지킬지 CSS 가 고른다
//! - `th·td[data-word-break]`: 이 칸의 낱말은 쪼개도 된다. 값이 비면 긴 낱말이 있는 칸, "room" 이면 자리가 모자랄 것 같아 푼 칸이다
//! - `th·td[data-word-nowrap]`: 이 칸은 `<br>` 말고는 줄을 바꾸지 않는다(data-word-break 가 함께 있으면 그쪽이 이긴다). 값이 비면 줄마다 한 낱말인
//!   칸, "line" 이면 여러 낱말이 든 짧은 칸이다 — 자리를 더 쓰므로 이어보기는 본문 폭이 다 있을 때만 지킨다
//!
//! data-word-nowrap 이 따로 있는 까닭: WebKit 은 한글이 섞인 글에서 word-break: keep-all 이어도 쉼표·괄호·가운뎃점·빗금 따위의 뒤에서 줄을 바꿔, 지키는
//! 칸의 「12,000,000원」 이 「12,/000,/000원」 이 됐다(CSS 의 line-break 값으로는 막지 못한다 — 실측). 낱말 안에 그런 자리가 있는 칸 가운데 줄마다 한
//! 낱말인 칸은 늘, 여러 낱말이 든 칸은 가장 긴 줄도 `WORD_KEEP_MAX` 안이고 본문 폭에 자리가 남을 때만 단다(「예산 12,000,000원」·「12월 24일(목)」).
//! 한계: 그 밖의 여러 낱말 칸(「김철수(팀장), 이영희(과장)」)에서는 낱말이 문장부호 뒤에서 나뉜다 — 낱말마다 표시하려면 칸 글을 요소로 감싸야 해서 하지
//! 않았다.
//!
//! 너비는 표 글자 크기(em)로 어림한다 — 렌더는 글꼴·테마를 모른다. 쪽·슬라이드에서는 쪽 나눔기(web/pager.js fitQueueWords)가 실제로 재어, 자리가 있으면
//! "room" 칸도 지키고 넘치는 표는 표시를 뗀다. 스크립트가 없는 HTML(내보내기·CLI)과 이어보기는 이 어림뿐이다. 칸 안 그림·수식의 너비는 세지 않는다.

use goldmark::ast::{NodeData, NodeId, NodeKind, Tree, Walk, WalkStatus};
use text_width::char_width;

use crate::gotext::{is_letter, is_mark, is_nonspacing, is_number, is_space_separator, is_upper, runes};
use crate::nodes::{ALERT, Container, MATH_INLINE, container};
use crate::render::inline_value;
use crate::state::State;

/// 지킬 낱말의 상한이다. A4 본문의 표 너비(내장 테마 44~54em)의 약 1/5 로, 한글 11자(「개인정보보호책임자」 9자)·날짜 「2026-12-24(목)」·
/// 금액 「11,604,924원」·전화번호·영문 18자 안팎이 안에 들고 URL·전자우편·파일 경로는 밖이다.
const WORD_KEEP_MAX: f64 = 10.0;
// 쪼개도 되는 칸의 최소 너비다(긴 낱말 칸·자리 때문에 푼 칸 — base.css 의 min-width 와 같은 값). 이웃 짧은 열을 지키느라
// 이 칸이 표시가 없을 때보다 더 잘게 쪼개지지 않게, 낱말이 두 줄에 들 너비로 둔다: 날짜 범위 「2027.1.4.(월)~2027.3.12.(금)」 은 「~」 앞뒤가 8em 안이고,
// 푼 칸의 낱말은 WORD_KEEP_MAX 안이라 그 절반이다. 2em 일 때는 3줄이던 날짜 범위가 9줄이 됐다(WebKit 실측).
const WORD_BREAK_MIN: f64 = 8.0;
const WORD_ROOM_MIN: f64 = WORD_KEEP_MAX / 2.0;
// WORD_TEXT_LONG 보다 긴 글(두 줄은 될 글)이 있는 열은 글 열이다. 남는 너비가 글 길이대로 가므로 낱말을 먼저 풀되, 짧은 열을 지키느라 세로로 길어져
// 한 쪽을 넘지 않게 가장 긴 칸이 WORD_TEXT_LINES 줄(A4 한 쪽은 약 50줄)에 들 너비와 WORD_TEXT_MIN 을 남긴다.
const WORD_TEXT_LONG: f64 = 20.0;
const WORD_TEXT_LINES: f64 = 20.0;
const WORD_TEXT_MIN: f64 = 4.0;
/// 칸 하나의 좌우 안쪽 여백과 선이다(내장 테마 1.2~1.8em).
const WORD_CELL_PAD: f64 = 1.5;
// 코드 글자 하나(고정폭 — base.css 의 0.88em × 글자 너비 0.6)와 코드 상자 좌우 여백(6pt)의 너비다.
const WORD_CODE_EM: f64 = 0.55;
const WORD_CODE_PAD: f64 = 0.6;
/// 본문 폭 표에서 열 최소 너비의 합의 상한이다. 가장 좁은 내장 테마(contrast)는 44em 이지만 칸 여백도 좁다(1.2em).
const WORD_ROOM: f64 = 45.0;
// 필요한 너비의 단계: s 는 휴대폰 폭에도, m 은 본문 폭의 2/3 쯤에도 들어간다. base.css 의 @container 문턱이 이 값에서 나왔다.
const WORD_ROOM_S: f64 = 19.0;
const WORD_ROOM_M: f64 = 30.0;

/// 표의 한 열이다.
#[derive(Default)]
struct WordCol {
    /// 낱말을 지킬 칸(가장 넓은 낱말이 넓은 것부터). 앞의 `freed` 개는 자리 때문에 풀었다.
    cells: Vec<WordCell>,
    freed: usize,
    /// 낱말과 상관없이 남길 너비
    floor: f64,
    /// 글 열
    long: bool,
}

impl WordCol {
    /// 지킬 낱말 가운데 가장 넓은 것의 너비다.
    fn top(&self) -> f64 {
        self.cells.get(self.freed).map_or(0.0, |c| c.word)
    }
}

#[derive(Clone, Copy)]
struct WordCell {
    n: NodeId,
    /// 칸에서 가장 넓은 낱말의 너비
    word: f64,
    /// 가장 긴 줄(<br> 사이)의 너비
    line: f64,
    /// 낱말 안에 WebKit 이 줄을 바꿀 수 있는 자리가 있는지
    cut: bool,
}

impl WordCell {
    /// 낱말 안에서 줄이 바뀔 수 있는 칸에 줄바꿈을 막는 표시를 단다 — 줄마다 한 낱말이거나 가장 긴 줄이 wide 안일 때만.
    fn nowrap(&self, tree: &mut Tree, wide: f64) {
        if !self.cut {
            return;
        }
        if self.line == self.word {
            tree[self.n].set_attribute(&b"data-word-nowrap"[..], "");
        } else if self.line <= wide {
            tree[self.n].set_attribute(&b"data-word-nowrap"[..], "line");
        }
    }
}

/// 표 행의 칸들이다.
pub(crate) fn cells(tree: &Tree, row: NodeId) -> Vec<NodeId> {
    tree.children(row).filter(|&c| tree.kind(c) == NodeKind::TABLE_CELL).collect()
}

impl State {
    /// 표 하나에 위 표시를 단다. 상한을 넘는 낱말이 있는 칸은 쪼개도 되는 칸으로 두고, 열 최소 너비의 합이 놓인 자리를 넘으면 글 열부터, 그다음
    /// 가장 넓은 열부터(같으면 뒤 열부터) 그 열에서 가장 넓은 칸을 풀어 들어갈 때까지 줄인다. 푼 열도 `WORD_ROOM_MIN` 은 차지한다. 다 풀어도 안
    /// 들어가면(열이 아주 많은 표, 긴 낱말 열이 여럿인 표) 아무것도 달지 않는다 — 표시가 없으면 화면이 글 길이대로 나누므로 어느 칸도 전보다 잘게
    /// 부서지지 않는다. 남는 자리는 여러 낱말이 든 짧은 칸을 한 줄로 두는 데 쓴다. 단계(s·m·l)는 그 전에 정한다 — 단계가 올라가면 좁은
    /// 이어보기에서 짧은 낱말까지 잃는다.
    pub(crate) fn table_words(&self, tree: &mut Tree, t: NodeId) {
        let NodeData::Table { alignments } = &tree[t].data else { return };
        let mut cols: Vec<WordCol> = alignments.iter().map(|_| WordCol::default()).collect();
        let mut long = Vec::new(); // 긴 낱말이 있는 칸
        for r in tree.children(t) {
            for (c, n) in cols.iter_mut().zip(cells(tree, r)) {
                let (x, all) = self.cell_widths(tree, n);
                if all > WORD_TEXT_LONG {
                    c.long = true;
                    c.floor = c.floor.max(WORD_TEXT_MIN).max(all / WORD_TEXT_LINES);
                }
                if x.word > WORD_KEEP_MAX {
                    long.push(x);
                    c.floor = c.floor.max(WORD_BREAK_MIN);
                } else {
                    c.cells.push(x);
                }
            }
        }
        for c in &mut cols {
            c.cells.sort_by(|a, b| b.word.total_cmp(&a.word));
        }
        let room = self.table_room(tree, t);
        let mut need;
        loop {
            need = 0.0;
            let mut next: Option<usize> = None; // 다음에 풀 열
            for (i, c) in cols.iter().enumerate() {
                need += c.top().max(c.floor) + WORD_CELL_PAD;
                let better = |n: &WordCol| c.long && !n.long || c.long == n.long && c.top() >= n.top();
                if c.top() > c.floor.max(WORD_ROOM_MIN) && next.is_none_or(|n| better(&cols[n])) {
                    next = Some(i);
                }
            }
            if need <= room {
                break;
            }
            let Some(next) = next.map(|i| &mut cols[i]) else { return };
            let top = next.top();
            while next.freed < next.cells.len() && next.top() == top {
                next.freed += 1;
            }
            next.floor = next.floor.max(WORD_ROOM_MIN);
        }
        let full = need * WORD_ROOM / room; // 다단 칸 안의 표는 본문 폭으로 고쳐 단계를 정한다
        let size = if full <= WORD_ROOM_S {
            "s"
        } else if full <= WORD_ROOM_M {
            "m"
        } else {
            "l"
        };
        tree[t].set_attribute(&b"data-words"[..], size);
        for x in long {
            tree[x.n].set_attribute(&b"data-word-break"[..], "");
        }
        for x in cols.iter().flat_map(|c| &c.cells[..c.freed]) {
            tree[x.n].set_attribute(&b"data-word-break"[..], "room");
            x.nowrap(tree, 0.0); // 쪽 나눔기가 되살리면 쓴다
        }
        for c in &cols {
            let kept = &c.cells[c.freed..];
            let mut wide = 0.0f64;
            if !c.long {
                wide = kept.iter().filter(|x| x.cut && x.line <= WORD_KEEP_MAX).fold(wide, |w, x| w.max(x.line));
            }
            let mut more = (wide - c.top().max(c.floor)).max(0.0);
            if need + more > room {
                (more, wide) = (0.0, 0.0);
            }
            need += more;
            for x in kept {
                x.nowrap(tree, wide);
            }
        }
    }

    /// 표가 놓인 자리의 너비 어림이다. 본문 폭에서 다단 칸은 제 몫(width 의 % 또는 칸 수로 나눈 것)에서 단 사이의 몫을, 목록·인용·상자는 들여쓰기를 뺀다.
    fn table_room(&self, tree: &Tree, n: NodeId) -> f64 {
        let Some(p) = tree.parent(n) else { return WORD_ROOM };
        let room = self.table_room(tree, p);
        let Some(c) = container(tree, p) else {
            let k = tree.kind(p);
            return if matches!(k, NodeKind::LIST_ITEM | NodeKind::BLOCKQUOTE) || k == ALERT.kind() { room - 2.0 } else { room };
        };
        if c.classes().contains(&&b"columns"[..]) {
            return room;
        }
        if !is_column(c) {
            return room - 2.0;
        }
        if let Some(pct) = c.width.strip_suffix('%').and_then(|v| v.parse::<f64>().ok()) {
            return room * pct.min(100.0) / 100.0 - 1.0;
        }
        let siblings = tree.parent(p).into_iter().flat_map(|g| tree.children(g));
        let count = siblings.filter(|&c| container(tree, c).is_some_and(is_column)).count();
        room / count as f64 - 1.0
    }

    /// 칸의 낱말·줄 너비와 칸 글 전체의 너비다. 낱말은 공백과 `<br>` 사이다 — word-break: keep-all 이라 한글도 공백에서 줄이 바뀐다. 그림·수식이
    /// 든 칸은 그 너비를 모르므로 줄을 바꾸지 않을 칸(cut)으로 보지 않는다.
    fn cell_widths(&self, tree: &Tree, cell: NodeId) -> (WordCell, f64) {
        let mut m =
            Measure { x: WordCell { n: cell, word: 0.0, line: 0.0, cut: false }, w: 0.0, line: 0.0, all: 0.0, mark: false };
        let mut inline = false;
        let mut w = Walk::new(cell);
        let mut status = WalkStatus::Continue;
        while let Some((c, entering)) = w.next(tree, status) {
            status = WalkStatus::Continue;
            if !entering {
                continue;
            }
            let kind = tree.kind(c);
            match &tree[c].data {
                NodeData::Text(t) => {
                    let v = t.segment.value(&self.src);
                    if tree[c].raw {
                        m.add(&v, true);
                    } else {
                        m.add(&inline_value(&v), false);
                    }
                }
                NodeData::String { value, .. } => m.add(value, false),
                NodeData::AutoLink(l) => m.add(&l.label(&self.src), false),
                NodeData::RawHtml(_) if self.raw_ok.get(&c) == Some(&"<br>") => {
                    (m.w, m.line, m.mark) = (0.0, 0.0, false);
                }
                _ if kind == NodeKind::CODE_SPAN => m.grow(WORD_CODE_PAD),
                _ if kind == NodeKind::IMAGE || kind == MATH_INLINE.kind() => {
                    m.w = 0.0;
                    inline = true;
                    status = WalkStatus::SkipChildren;
                }
                _ => {}
            }
        }
        m.x.cut = m.x.cut && !inline;
        (m.x, m.all)
    }
}

/// `cell_widths` 가 글자를 더해 가는 자리다.
struct Measure {
    x: WordCell,
    w: f64,
    line: f64,
    all: f64,
    /// 바로 앞 글자가 낱말 안의 문장부호·기호인지
    mark: bool,
}

impl Measure {
    fn grow(&mut self, em: f64) {
        self.w += em;
        self.line += em;
        self.all += em;
        self.x.word = self.x.word.max(self.w);
        self.x.line = self.x.line.max(self.line);
    }

    fn add(&mut self, s: &[u8], code: bool) {
        for (_, c, _) in runes(s) {
            let em = if code && char_width(c) < 2 { WORD_CODE_EM } else { char_em(c) };
            if c != '\u{a0}' && c.is_whitespace() || c == '\u{200b}' {
                (self.w, self.mark) = (0.0, false);
                self.line += em;
                self.all += em;
                continue;
            }
            self.x.cut |= self.mark;
            self.mark = !(is_letter(c) || is_mark(c) || is_number(c) || is_space_separator(c));
            self.grow(em);
        }
    }
}

fn is_column(c: &Container) -> bool {
    c.classes().contains(&&b"column"[..])
}

/// 글자 하나의 너비 어림(em)이다. Pretendard 실측(한글 0.86, 굵은 숫자 0.66, 소문자 평균 0.54, 대문자 평균 0.67, W 1.0)보다 조금 넉넉하다.
fn char_em(c: char) -> f64 {
    if is_nonspacing(c) {
        0.0
    } else if char_width(c) == 2 {
        0.88
    } else if "mwMW@%".contains(c) {
        0.95
    } else if " ,.:;'!|·()[]/-".contains(c) {
        0.4
    } else if is_upper(c) {
        0.68
    } else if diagram::unicode::is_digit(c) {
        0.65
    } else {
        0.55
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_width() {
        for (src, want) in [("`iiWW`", 4.0 * WORD_CODE_EM), ("`가나`", 2.0 * char_em('가'))] {
            let p = crate::state::Pass::parse(src.as_bytes().into(), &Default::default(), &Default::default(), 64).unwrap();
            let (cell, _) = p.st.borrow().cell_widths(&p.cx.tree, p.cx.tree.first_child(p.doc).unwrap());
            assert!((cell.word - want - WORD_CODE_PAD).abs() < 1e-9, "{src}: {}", cell.word);
        }
    }

    /// 어림의 최소 너비가 `web/base.css` 의 규칙과 같다(규칙마다 세 곳).
    #[test]
    fn min_width_matches_css() {
        let css = include_str!("../../../web/base.css");
        for (name, want) in [("[data-word-break]", WORD_BREAK_MIN), ("[data-word-break=\"room\"]", WORD_ROOM_MIN)] {
            let rule = format!("{name}) {{ min-width: ");
            let got: Vec<f64> = css.split(&rule).skip(1).map(|s| s.split("em; }").next().unwrap().parse().unwrap()).collect();
            assert_eq!(got, [want; 3], "{name}");
        }
        const { assert!(WORD_ROOM_MIN * 2.0 >= WORD_KEEP_MAX) };
    }
}
