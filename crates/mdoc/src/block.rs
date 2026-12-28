//! 앱의 자료 표 발행기가 쓰는 읽기 전용 도우미. 렌더 경로는 쓰지 않는다 — 칸 이스케이프는 CSV 표와 발행기의 한 정본이고,
//! 최상위 블록 범위는 표·:::chart 를 그 앞 기록 주석과 묶어 읽는 데 쓴다.
//!
//! 줄 번호는 1부터이고 머리말을 포함한 원문 줄이다. 받는 줄은 범위를 벗어난 값(0·음수·문서 밖)일 수 있다.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use goldmark::ast::{NodeData, NodeId, NodeKind, Tree};
use goldmark::parser::Config;

use crate::footnote_spans::{SPOT_PROBE, SpotParse, indent_cols, parse_spots};
use crate::gotext::{count, replace_all, runes, trim_left, trim_space};
use crate::later::{Meta, parse_frontmatter, split_frontmatter};
use crate::mdoc::{LineIndex, Options, normalize};
use crate::nesting::MAX_NESTING_DEPTH;
use crate::nodes::container;
use crate::state::{Pass, Shared};

/// 원문을 렌더와 같은 파서로 읽기만 한 것이다(변환 전 트리).
pub(crate) struct Reading {
    /// 정규화한 원문(머리말 포함)
    pub src: Vec<u8>,
    pub meta: Rc<Meta>,
    /// 파싱한 글 — 머리말은 줄바꿈만 남아 줄 번호가 원문과 같다. 바이트 자리는 다르다
    pub body: Rc<[u8]>,
    /// body 의 줄
    pub lines: Rc<LineIndex>,
    pub pass: Pass,
}

impl Reading {
    /// 중첩 상한을 넘으면 `None` 이다.
    pub fn new(src: &[u8]) -> Option<Self> {
        Self::with(normalize(src), |_, _| {})
    }

    /// src 는 정규화한 글이다. wrap 은 파서를 만들기 전에 구성을 고친다.
    pub fn with(src: Vec<u8>, wrap: impl FnOnce(&mut Config, &Shared)) -> Option<Self> {
        let (meta, body, ..) = parse_frontmatter(&src, &[]);
        let (meta, body): (_, Rc<[u8]>) = (Rc::new(meta), body.into());
        let pass = Pass::parse_with(body.clone(), &meta, &Rc::new(Options::default()), MAX_NESTING_DEPTH, wrap).ok()?;
        let lines = pass.st.borrow().lines.clone();
        Some(Self { src, meta, body, lines, pass })
    }

    pub fn tree(&self) -> &Tree {
        &self.pass.cx.tree
    }

    /// 최상위 블록들.
    pub fn tops(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.tree().children(self.pass.doc)
    }

    /// 블록이 시작하는 원문 줄. 모르면 0.
    pub fn block_line(&self, n: NodeId) -> usize {
        self.pass.st.borrow().block_line(self.tree(), n)
    }

    /// line 이 문서의 줄이면 그 번호.
    pub fn in_range(&self, line: isize) -> Option<usize> {
        usize::try_from(line).ok().filter(|l| (1..=self.lines.count()).contains(l))
    }

    /// 머리말의 줄 수(닫는 줄 포함). 없으면 `None`.
    pub fn frontmatter_end(&self) -> Option<usize> {
        let (_, end) = split_frontmatter(&self.src).filter(|_| self.meta.present)?;
        Some(count(&self.src[..end.checked_sub(1)?], "\n") + 1)
    }

    fn in_frontmatter(&self, l: usize) -> bool {
        self.frontmatter_end().is_some_and(|end| l <= end)
    }

    /// 표 t 의 줄 범위다.
    pub fn table_lines(&self, t: NodeId) -> TableLines {
        let tree = self.tree();
        let mut out = TableLines::default();
        for r in tree.children(t) {
            let line = self.lines.line(tree.pos(r));
            match tree.kind(r) {
                NodeKind::TABLE_HEADER => (out.start, out.end) = (line, line + 1), // 구분 행까지
                NodeKind::TABLE_ROW => out.end = line,
                _ => {}
            }
        }
        // 캡션: 다음 형제 문단의 첫 줄이 Table: · : 로 시작하면
        if let Some(p) = tree.next_sibling(t).filter(|&p| tree.kind(p) == NodeKind::PARAGRAPH)
            && let [first, ..] = tree[p].lines.as_slice()
            && is_caption(&first.value(&self.body))
        {
            out.caption_end = self.lines.line(tree[p].lines[tree[p].lines.len() - 1].start);
        }
        out
    }
}

/// 표가 차지한 줄이다.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TableLines {
    /// 머리 행 줄
    pub start: usize,
    /// 마지막 표 줄(본문 행이 없으면 구분 행)
    pub end: usize,
    /// 캡션 문단의 끝 줄. 없으면 0
    pub caption_end: usize,
}

/// `^[ \t]*(?:Table:|table:|:)`
fn is_caption(b: &[u8]) -> bool {
    let b = trim_left(b, b" \t");
    [&b"Table:"[..], b"table:", b":"].iter().any(|p| b.starts_with(p))
}

/// 읽기 전용 판정이 예기치 못하게 멈추면(panic) fallback 이다 — 앱이 부르므로 넣지 않는 쪽으로 끝낸다.
/// panic 이 곧 중단인 빌드(wasm 등)에서는 잡지 못한다.
pub(crate) fn guarded<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

/// 칸에서 백슬래시로 막는 글자다. GFM 표 칸의 `|`, 강조·코드·링크·이미지·raw HTML·엔티티·취소선·수식·각주.
/// CommonMark 는 ASCII 문장부호 어느 것이든 앞에 \ 를 붙이면 그 글자 그대로다 — GitHub·VS Code 에서도 같다.
const CELL_ESCAPES: &str = "\\`*_[]<>!&~|$";

/// 칸 원값(신뢰하지 않는 글)을 표 칸의 원문으로 바꾼다. 앞뒤 공백은 GFM 이 어차피 버린다. 칸 안의 줄바꿈은 `<br>`, 탭은 공백, 그 밖의
/// 제어 글자는 뺀다. 원래 글의 `<br>` 은 < 를 막아 글자 그대로 남는다. 결과는 (원문, `<br>` 로 바꾼 곳의 수, 뺀 제어 글자의 수)다.
pub fn escape_cell(s: &[u8]) -> (String, usize, usize) {
    let s = replace_all(s, "\r\n", "\n");
    let (mut out, mut brs, mut dropped) = (String::new(), 0, 0);
    for (_, c, _) in runes(trim_space(&s)) {
        match c {
            '\n' => {
                out.push_str("<br>");
                brs += 1;
            }
            '\t' => out.push(' '),
            '\0'..' ' | '\x7f' => dropped += 1,
            _ => {
                if CELL_ESCAPES.contains(c) {
                    out.push('\\');
                }
                out.push(c);
            }
        }
    }
    (out, brs, dropped)
}

/// 문서 최상위(목록·인용·컨테이너 밖)의 표 또는 :::chart 하나다.
#[derive(Clone, Debug, PartialEq)]
pub struct TopBlock {
    /// "table"(표)·"chart"(:::chart 컨테이너)·"html"(HTML 블록 — 자료 표 앞의 기록 주석 줄이 이것이다)
    pub kind: &'static str,
    /// start·end 는 블록의 줄 범위다. 표는 머리 행부터 캡션 끝(캡션이 없으면 마지막 표 줄)까지, 차트는 여는 줄부터 닫는 줄까지,
    /// HTML 블록은 첫 줄부터 끝 줄까지다. 닫히지 않은 차트는 closed 가 거짓이고 end 가 0 이다.
    pub start: usize,
    pub end: usize,
    pub closed: bool,
    /// 표가 있는지다 — 표는 늘 참이고, 차트는 안에 표가 있을 때만(첫 표 — 렌더가 그리는 표와 같다) 참이다. Go 판이 함께 싣는 표의
    /// 글(`Table`)은 table.rs 가 오면 이 칸을 대신한다.
    pub has_table: bool,
    /// 차트 여는 줄의 key=value 속성(적힌 순서, 키는 소문자)
    pub chart_attrs: Vec<(String, Vec<u8>)>,
}

impl TopBlock {
    /// 자료 블록(표·차트)인지다.
    pub(crate) fn is_data(&self) -> bool {
        matches!(self.kind, "table" | "chart")
    }
}

/// 원문 line 줄이 든 최상위 표·:::chart·HTML 블록을 읽는다. 그 줄이 최상위의 다른 블록(문단·목록·코드 등)이거나 표·차트가 다른 블록
/// 안에 있으면 `None` 이다. 렌더와 같은 파서로 읽는다.
pub fn top_block_at(src: &[u8], line: isize) -> Option<TopBlock> {
    let r = Reading::new(src)?;
    let line = r.in_range(line)?;
    let tree = r.tree();
    let block = |kind, start, end| TopBlock { kind, start, end, closed: true, has_table: false, chart_attrs: Vec::new() };
    for n in r.tops() {
        let node = &tree[n];
        if tree.kind(n) == NodeKind::TABLE {
            let t = r.table_lines(n);
            let end = t.end.max(t.caption_end);
            if (t.start..=end).contains(&line) {
                return Some(TopBlock { has_table: true, ..block("table", t.start, end) });
            }
        } else if let NodeData::HtmlBlock(h) = &node.data {
            let (Some(first), Some(last)) = (node.lines.first(), node.lines.last()) else { continue };
            let last = h.closure_line.as_ref().unwrap_or(last);
            let (start, end) = (r.lines.line(first.start), r.lines.line(last.start));
            if (start..=end).contains(&line) {
                return Some(block("html", start, end));
            }
        } else if let Some(c) = container(tree, n).filter(|c| c.name == b"chart") {
            let start = r.lines.line(tree.pos(n));
            // 닫히지 않은 컨테이너는 문서 끝까지 이어지므로 마지막 최상위 블록일 때만 그 뒤 줄도 그것의 것이다
            let inside = if c.end_line > 0 { line <= c.end_line } else { tree.next_sibling(n).is_none() };
            if line < start || !inside {
                continue;
            }
            return Some(TopBlock {
                closed: c.closed && c.end_line > 0,
                has_table: tree.children(n).any(|k| tree.kind(k) == NodeKind::TABLE),
                chart_attrs: c.attrs.data.clone(),
                ..block("chart", start, c.end_line)
            });
        }
    }
    None
}

/// 최상위 블록 하나(자료 표)를 넣을 자리다. `Ok` 는 넣을 줄이다 — 그 줄 머리에 넣는다(줄 수 + 1 이면 문서 끝). `Err` 는 넣지 못할 때
/// 커서가 든 블록의 꼴이다: "list"(목록·정의 목록)·"quote"(인용·알림)·"container"(::: 컨테이너 — 다단·차트 포함)·"footnote"(각주 정의
/// — 참조 여부·적은 자리와 무관)·"frontmatter"·"boundary"(넣어 보면 기존 글이 달리 읽히는 자리)·"complex"(중첩 상한을 넘어 읽지
/// 못한 문서)·""(범위 밖의 줄).
pub type InsertSpot = Result<usize, &'static str>;

/// 최상위 블록 하나의 시작이다.
struct Top {
    /// 각주 정의면 없다
    n: Option<NodeId>,
    start: usize,
    /// 각주 정의만 — 파서가 정한 끝
    end: usize,
}

/// 원문 line 줄(커서 줄)에 최상위 블록을 넣을 자리를 정한다. 커서 줄이 최상위 블록 사이(빈 줄·문서 끝)면 그 줄이고, 최상위
/// 문단·제목·표(캡션 포함)·코드·HTML 블록 따위 안이면 그 블록 끝 다음 줄이다 — 문단 중간을 가르지 않는다. 블록 끝은 다음 최상위 블록
/// 앞의 빈 줄을 뺀 마지막 줄이다. 목록·인용·컨테이너·각주 정의·머리말 안이면 `Err` 다(옮겨 넣지 않는다 — 예측 못 한 자리에 들어가지
/// 않게). 렌더와 같은 파서로 읽는다.
///
/// 넣은 결과가 정말 최상위 블록이 되는지(닫히지 않은 코드·HTML 블록이 삼키지 않는지)는 이 함수가 보증하지 않는다 — 호출자가 넣은
/// 글을 다시 읽어 확인한다.
pub fn insert_spot_at(src: &[u8], line: isize) -> InsertSpot {
    guarded(Err("complex"), || {
        let p = parse_spots(src).ok_or("complex")?;
        let line = p.r.in_range(line).ok_or("")?;
        let at = p.spot(line)?;
        // 넣는 세 층과 꼴이 같은 글로 그 자리의 경계를 본다. 실제로 넣을 때는 호출자가 마지막 자리·실제 글로 insert_fits_at 을 다시 부른다
        p.fits_at(at, SPOT_PROBE.as_bytes())?;
        Ok(at)
    })
}

/// 원문 line 줄 머리(줄 수 + 1 이면 글 끝)에 block(기록 주석 한 줄·표 또는 :::chart·빈 줄·캡션)을 그대로 넣어도 되는지다. 자리를
/// 옮기지 않는다 — 받으면 `Ok(line)` 이다. [`insert_spot_at`] 이 정한 자리를 호출자가 더 옮겼거나 넣을 실제 글이 탐침과 다를 때,
/// 넣기 직전에 부른다. 읽기 전용.
pub fn insert_fits_at(src: &[u8], line: isize, block: &[u8]) -> InsertSpot {
    guarded(Err("complex"), || {
        let p = parse_spots(src).ok_or("complex")?;
        let end = p.r.lines.count() + 1;
        let line = usize::try_from(line).ok().filter(|l| (1..=end).contains(l)).ok_or("")?;
        if p.r.in_frontmatter(line) {
            return Err("frontmatter");
        }
        p.fits_at(line, block)?;
        Ok(line)
    })
}

impl SpotParse {
    /// 커서 줄에서 넣을 줄을 정한다. 그 자리의 경계는 보지 않는다.
    fn spot(&self, line: usize) -> InsertSpot {
        let tree = self.r.tree();
        if self.r.in_frontmatter(line) {
            return Err("frontmatter");
        }
        // 각주 정의는 파서가 받아들인 구간으로 판정한다(footnote_spans.rs). 정의 안의 커서는 어디에 적었든 먼저 거부한다
        if self.spans.iter().any(|sp| (sp.start..=sp.end).contains(&line)) {
            return Err("footnote");
        }
        // 정의를 모은 목록은 뺀다 — 정의의 원래 자리는 위 구간이 맡는다
        let blocks = self.r.tops().filter(|&c| tree.kind(c) != NodeKind::FOOTNOTE_LIST);
        let blocks = blocks.map(|c| Top { n: Some(c), start: self.r.block_line(c), end: 0 }).filter(|t| t.start > 0);
        // 문서 바로 아래에서 연 정의는 최상위 블록이다 — 앞 블록(문단 등)의 끝을 그 앞에서 끊는다. 다른 블록 안에서 연 정의는 그 블록의 구간에 든다
        let notes = self.spans.iter().filter(|sp| sp.top_level).map(|sp| Top { n: None, start: sp.start, end: sp.end });
        let mut tops: Vec<Top> = blocks.chain(notes).collect();
        tops.sort_by_key(|t| t.start);

        let mut i = 0;
        while let Some(t) = tops.get(i).filter(|t| line >= t.start) {
            let (end, next) = self.span(&tops, i);
            if line > end {
                i = next;
                continue;
            }
            return match t.n.map(|n| tree.kind(n)) {
                None => Err("footnote"), // 위에서 거부했다
                Some(NodeKind::LIST | NodeKind::DEFINITION_LIST) => Err("list"),
                Some(NodeKind::BLOCKQUOTE) => Err("quote"),
                Some(_) if t.n.is_some_and(|n| container(tree, n).is_some()) => Err("container"),
                Some(_) => Ok(end + 1),
            };
        }
        Ok(line) // 앞 블록과 다음 블록 사이
    }

    /// tops[i] 의 원문 구간 끝 줄과 다음 블록 번호다 — 다음 블록 시작 직전에서 뒤쪽 빈 줄을 뺀 곳(표는 캡션까지).
    fn span(&self, tops: &[Top], mut i: usize) -> (usize, usize) {
        loop {
            let t = &tops[i];
            let mut next = i + 1;
            let Some(n) = t.n else { return (t.end, next) };
            let mut caption_end = 0;
            if self.r.tree().kind(n) == NodeKind::TABLE {
                caption_end = self.r.table_lines(n).caption_end; // 캡션 문단은 다음 형제다 — 표와 한 블록으로 본다
                while tops.get(next).is_some_and(|t| t.start <= caption_end) {
                    next += 1;
                }
            }
            let mut end = tops.get(next).map_or(self.r.lines.count(), |t| t.start - 1);
            while end > t.start && self.r.blank(end) {
                end -= 1;
            }
            end = end.max(caption_end);
            // 빈 줄 없이 바로 붙은 다음 블록이 네 칸 넘게 들여 쓴 줄로 시작하면 원문에서는 이 블록의 이어짐이다(링크 참조 정의를 떼고 남은
            // 문단 — `[a]: /u\n    글`). 사이에 넣으면 그 줄이 빈 줄 뒤의 들여 쓴 코드가 된다 — 한 블록으로 묶는다
            let joined = |t: &Top| t.n.is_some() && t.start == end + 1 && indent_cols(self.r.line(end + 1)) >= 4;
            if !tops.get(next).is_some_and(joined) {
                return (end, next);
            }
            i = next;
        }
    }

    /// at 줄 머리에 block 을 넣는 경계 판정이다 — 거부면 그 꼴이 `Err` 다. 커서에서 자리를 정하는 일(`spot`)과 떼어, 마지막
    /// 자리·실제 글로 다시 부를 수 있게 한다.
    fn fits_at(&self, at: usize, block: &[u8]) -> Result<(), &'static str> {
        let r = &self.r;
        let n = r.lines.count();
        // 각주 정의의 첫 줄 앞은 최상위 경계다(`본문\n[^a]: 끊음`). 그 다음 줄부터 끝 줄까지는 정의 안이다
        if self.spans.iter().any(|sp| sp.start < at && at <= sp.end) {
            return Err("footnote");
        }
        // 빈 줄 없이 바로 붙은 앞 줄 뒤의 네 칸 넘게 들여 쓴 줄은 앞 블록의 이어짐이다 — 사이에 넣으면 그 줄이 들여 쓴 코드가 된다(`span` 의 묶음과 같은 규칙)
        if at > 1 && at <= n && !r.blank(at - 1) && !r.blank(at) && indent_cols(r.line(at)) >= 4 {
            return Err("boundary");
        }
        // 넣는 세 층은 캡션 문단으로 끝난다 — 그 뒤 첫 내용 줄이 정의 표지(`: `)면 빈 줄이 몇이든 캡션이 용어가 되어 그 줄을 정의로 삼킨다
        if (at..=n).find(|&l| !r.blank(l)).is_some_and(|l| is_definition_mark(r.line(l))) {
            return Err("list");
        }
        // 그 글을 그 자리에 넣어 본다 — 새 표·차트가 최상위이고 기존 글이 그대로일 때만 받는다. 위 규칙이 못 본 경계 상호작용(빈 줄 없이
        // 붙은 다음 줄이 앞 블록 해석을 바꾸는 따위)은 옮기지 않고 거부한다
        if self.keeps_at(at, block) { Ok(()) } else { Err("boundary") }
    }
}

/// `^ {0,3}:(?:[ \t]|$)`
fn is_definition_mark(line: &[u8]) -> bool {
    let rest = trim_left(line, b" ");
    line.len() - rest.len() <= 3 && matches!(rest, [b':'] | [b':', b' ' | b'\t', ..])
}

/// src 의 line 줄 머리(줄 수 + 1 이면 글 끝)에 block(줄바꿈으로 끝나는 블록 글)을 넣을 바이트 위치와 넣을 글(앞뒤 빈 줄 포함), 끝에
/// 붙인 줄바꿈 수를 정한다. 앞뒤 빈 줄은 편집기의 CSV 표 넣기와 같은 규칙이다. src 는 LF 글이다.
pub fn insert_text(src: &[u8], line: isize, block: &[u8]) -> (usize, Vec<u8>, usize) {
    let lines = LineIndex::new(src);
    let pos = match usize::try_from(line) {
        Ok(l) if l > lines.count() => src.len(),
        Ok(l) if l > 0 => lines.start(l),
        _ => 0,
    };
    let (before, after) = src.split_at(pos);
    let pre = match before {
        [] | [.., b'\n', b'\n'] => "",
        [.., b'\n'] => "\n",
        _ => "\n\n",
    };
    let post = match after {
        [b'\n', b'\n', ..] => "",
        [] | [b'\n', ..] => "\n",
        _ => "\n\n",
    };
    (pos, [pre.as_bytes(), block, post.as_bytes()].concat(), post.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definition_marks() {
        for (s, want) in
            [(":", true), ("   : a", true), (":\ta", true), ("    : a", false), (":a", false), ("\t: a", false), ("", false)]
        {
            assert_eq!(is_definition_mark(s.as_bytes()), want, "{s:?}");
        }
    }

    /// 예기치 못한 멈춤은 거부로 끝난다.
    #[test]
    fn panics_are_refusals() {
        assert_eq!(guarded(Err("complex"), || -> InsertSpot { panic!("시험이 낸 것") }), Err("complex"));
    }

    /// 빈 문서와 끝 줄바꿈 뒤 빈 줄.
    #[test]
    fn edges_of_a_document() {
        assert_eq!(insert_spot_at(b"", 1), Ok(1));
        assert_eq!(insert_spot_at(b"", 0), Err(""));
        assert_eq!(insert_spot_at(b"", 2), Err(""));
        assert_eq!(insert_spot_at(b"a\n", 2), Ok(2));
        assert_eq!(insert_spot_at(b"a\n", isize::MIN), Err(""));
        assert_eq!(insert_fits_at(b"a\n", 3, SPOT_PROBE.as_bytes()), Ok(3));
        assert_eq!(insert_fits_at(b"a\n", 4, SPOT_PROBE.as_bytes()), Err(""));
        assert_eq!(top_block_at(b"", 1), None);
    }
}
