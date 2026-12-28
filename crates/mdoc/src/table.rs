//! 문서 창의 표 편집 그리드. 원문의 GFM 표 하나를 칸 글(마크다운 원문 그대로)·열 정렬·캡션으로 읽고([`table_at`]),
//! 고친 것을 열 너비를 맞춘 표 원문으로 쓴다([`format_table`]). 렌더와 같은 파서(컨테이너·CJK 확장)로 읽으므로
//! :::chart·:::approval·:::actions·목록·인용 안 표도 찾고, 칸 나누기(\| ·코드 스팬 안 |)가 렌더와 같다.

use std::rc::Rc;

use goldmark::ast::{Alignment, NodeData, NodeId, NodeKind, Tree, Walk, WalkStatus};
use text_width::str_width;

use crate::gotext::{cat, index_byte, replace_all, runes, to_string, trim, trim_left, trim_right, trim_space};
use crate::later::parse_frontmatter;
use crate::mdoc::{Options, normalize};
use crate::nesting::MAX_NESTING_DEPTH;
use crate::nodes::container;
use crate::state::{Pass, State};
use crate::tablewords::cells;
use crate::transform::table_caption_prefix;

/// 원문의 표 하나다. 줄 번호는 1부터 센 원문 줄이다(frontmatter 포함 — 편집기 줄과 같다).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// 머리 행 줄
    pub start: usize,
    /// 마지막 표 줄(본문 행이 없으면 구분 행)
    pub end: usize,
    // header 는 머리 칸, align 은 열마다 ""(없음)·"left"·"center"·"right", rows 는 본문 행이다. 칸 글은 원문 그대로다
    // (앞뒤 공백만 뗀다 — \| ·**굵게**·<br> 는 글자 그대로). 셋의 열 수는 같다(짧은 행은 빈 칸으로 채운다).
    pub header: Vec<Vec<u8>>,
    pub align: Vec<String>,
    pub rows: Vec<Vec<Vec<u8>>>,
    /// 표 바로 다음 캡션 문단의 글(접두 뺌, 여러 줄이면 \n 으로 잇는다 — 줄 끝 공백(강제 줄바꿈)은 둔다)
    pub caption: Vec<u8>,
    /// 원문의 접두("Table:"·"table:"·":", 캡션이 없으면 빈 글)
    pub caption_prefix: Vec<u8>,
    // 캡션 문단의 줄 범위(없으면 0)
    pub caption_start: usize,
    pub caption_end: usize,
    /// :::chart 바로 안의 표인지다 — 새 캡션의 접두가 ":" 다.
    pub in_chart: bool,
    /// 머리 행 줄 앞의 컨테이너 표시(인용의 "> "·목록 항목의 "- " 등)
    pub head_prefix: Vec<u8>,
    /// 그 밖의 줄(구분 행·본문 행·캡션) 앞의 것
    pub prefix: Vec<u8>,
    /// 읽으며 바꿔 보인 것(머리 행보다 긴 행 — 열을 늘림)이다.
    pub notes: Vec<String>,
    /// GFM 표가 아니라 탭으로 나뉜 줄들을 읽은 것인지다 — 화면은 그 줄 범위를 표로 바꾸며 앞뒤 빈 줄을 보충한다.
    pub tabs: bool,
}

/// 원문 line 줄이 든 표를 읽는다. 표 줄(머리·구분·본문 행)과 바로 아래 캡션 문단 줄이 그 표의 줄이다.
pub fn table_at(src: &[u8], line: usize) -> Option<Table> {
    let src = normalize(src);
    let (meta, body, _, _) = parse_frontmatter(&src, &[]);
    let pass = Pass::parse(body.into(), &Rc::new(meta), &Rc::new(Options::default()), MAX_NESTING_DEPTH).ok()?;
    if line < 1 {
        return None;
    }
    let (st, tree) = (pass.st.borrow(), &pass.cx.tree);
    let mut w = Walk::new(pass.doc);
    let mut status = WalkStatus::Continue;
    while let Some((n, entering)) = w.next(tree, status) {
        status = WalkStatus::Continue;
        if !entering || tree.kind(n) != NodeKind::TABLE {
            continue;
        }
        let tb = st.read_table(tree, n);
        if (tb.start..=tb.end.max(tb.caption_end)).contains(&line) {
            return Some(tb);
        }
        status = WalkStatus::SkipChildren;
    }
    None
}

impl State {
    pub(crate) fn read_table(&self, tree: &Tree, t: NodeId) -> Table {
        let mut tb = Table::default();
        if let NodeData::Table { alignments } = &tree[t].data {
            let name = |a: &Alignment| if *a == Alignment::None { "" } else { a.as_str() }.to_owned();
            tb.align = alignments.iter().map(name).collect();
        }
        let mut cols = tb.align.len();
        let mut long = 0;
        for r in tree.children(t) {
            let mut cs: Vec<Vec<u8>> = cells(tree, r).into_iter().map(|c| self.cell_source(tree, c)).collect();
            let pos = tree.pos(r) as usize;
            match tree.kind(r) {
                NodeKind::TABLE_HEADER => {
                    cols = cols.max(cs.len());
                    tb.header = cs;
                    tb.start = self.table_line(tree, t);
                    tb.end = tb.start + 1; // 구분 행
                    tb.head_prefix = self.src[self.lines.start(tb.start)..pos].to_vec();
                    // 구분 행 앞의 컨테이너 표시(공백·탭·>)다. 구분 행 글에는 > 가 없다.
                    let l = self.src_line(tb.start + 1);
                    tb.prefix = l[..l.len() - trim_left(l, b" \t>").len()].to_vec();
                }
                NodeKind::TABLE_ROW => {
                    // goldmark 는 머리 행보다 많은 칸을 버린다 — 남는 칸은 줄을 같은 규칙으로 다시 나눠 살린다
                    let extra = split_row(&self.src[pos..self.line_end(pos)]);
                    if extra.len() > cs.len() {
                        cs.extend(extra.into_iter().skip(cs.len()));
                        long += 1;
                    }
                    cols = cols.max(cs.len());
                    tb.rows.push(cs);
                    tb.end = self.lines.line(pos as isize);
                }
                _ => {}
            }
        }
        if long > 0 {
            tb.notes.push(format!("머리 행보다 긴 행 {long}개 — 열을 늘려 보입니다"));
        }
        for row in tb.rows.iter_mut().chain([&mut tb.header]) {
            row.resize(cols.max(row.len()), Vec::new());
        }
        tb.align.resize(cols, String::new());
        tb.in_chart = tree.parent(t).and_then(|p| container(tree, p)).is_some_and(|c| c.name == b"chart");
        // 캡션: 다음 형제 문단의 첫 줄이 Table: · : 로 시작하면(transform.rs `table_caption` 과 같은 판정)
        let Some(p) = tree.next_sibling(t).filter(|&p| tree.kind(p) == NodeKind::PARAGRAPH) else { return tb };
        let lines = &tree[p].lines;
        let (Some(first), Some(last)) = (lines.first(), lines.last()) else { return tb };
        let v = first.value(&self.src);
        if let Some(cut) = table_caption_prefix(&v) {
            tb.caption_prefix = trim_space(&v[..cut]).to_vec();
            // 줄 종결자만 뗀다 — 줄 끝 공백 둘은 강제 줄바꿈(<br>)이라 지우면 렌더가 바뀐다
            let mut parts = vec![trim_right(&v[cut..], b"\r\n").to_vec()];
            parts.extend(lines[1..].iter().map(|s| trim_right(&s.value(&self.src), b"\r\n").to_vec()));
            tb.caption = parts.join(&b'\n');
            tb.caption_start = self.lines.line(first.start);
            tb.caption_end = self.lines.line(last.start);
        }
        tb
    }

    /// 표의 머리 행 원문 줄(1부터, frontmatter 포함)이다 — [`table_at`] 의 start 와 렌더의 data-table-line(transform.rs)이 함께 쓴다.
    /// 머리 행이 없으면 0. 캡션을 옮긴 표(transform.rs `table_caption`)는 첫 자식이 캡션이라 머리 행을 찾아 본다.
    pub(crate) fn table_line(&self, tree: &Tree, t: NodeId) -> usize {
        let head = tree.children(t).find(|&c| tree.kind(c) == NodeKind::TABLE_HEADER);
        head.map_or(0, |h| self.lines.line(tree.pos(h)))
    }

    /// 칸의 원문이다 — goldmark 가 앞뒤 공백을 뗀 세그먼트(\| 는 그대로). 짧은 행을 채운 빈 칸은 세그먼트가 없다.
    fn cell_source(&self, tree: &Tree, c: NodeId) -> Vec<u8> {
        tree[c].lines.first().map(|s| s.value(&self.src).into_owned()).unwrap_or_default()
    }

    pub(crate) fn line_end(&self, pos: usize) -> usize {
        index_byte(&self.src[pos..], b'\n').map_or(self.src.len(), |i| pos + i)
    }
}

/// 표 한 줄을 goldmark 표 확장(parseRow)과 같은 규칙으로 칸 원문으로 나눈다: 앞뒤 공백·앞뒤 | 를 떼고, 앞 글자가 \ 가
/// 아닌 | 에서 나눈다(코드 스팬 안의 | 도 나눈다 — GFM). 칸마다 앞뒤 공백을 뗀다.
pub(crate) fn split_row(line: &[u8]) -> Vec<Vec<u8>> {
    let line = trim_space(line);
    let line = line.strip_prefix(b"|").unwrap_or(line);
    let line = line.strip_suffix(b"|").unwrap_or(line);
    if line.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0;
    for i in 0..=line.len() {
        if i == line.len() || line[i] == b'|' && (i == 0 || line[i - 1] != b'\\') {
            out.push(trim_space(&line[start..i]).to_vec());
            start = i + 1;
        }
    }
    out
}

/// 줄 끝을 \n 하나로 맞춘다.
fn unix_lines(s: &[u8]) -> Vec<u8> {
    replace_all(&replace_all(s, "\r\n", "\n"), "\r", "\n")
}

/// 그리드 칸의 글을 표 칸 원문으로 바꾼다. 바꾸는 것은 셋뿐이다: 양끝 공백 제거, 칸 안 줄바꿈 → <br>,
/// 앞 글자가 \ 가 아닌 | → \|. 다른 글자(**·[·< …)는 원문이므로 막지 않는다.
pub fn format_cell(s: &[u8]) -> Vec<u8> {
    let s = unix_lines(s);
    let s = trim_space(&s);
    if !s.iter().any(|c| matches!(c, b'\n' | b'|')) {
        return s.to_vec();
    }
    let mut out = String::new();
    let mut prev = '\0';
    for (_, c, _) in runes(s) {
        match c {
            '\n' => out.push_str("<br>"),
            '|' if prev != '\\' => out.push_str(r"\|"),
            c => out.push(c),
        }
        prev = c;
    }
    out.into_bytes()
}

/// 표 쓰기 예산 — [`write_table`] 이 쓰기 전에 센다. 가장 긴 칸 폭으로 모든 행을 채우므로 칸 하나가 길고 행이 많으면
/// 맞춘 출력이 입력보다 훨씬 커진다. 시험이 작게 바꾼다.
pub(crate) struct Limits {
    /// 열 수 × (본문 행 + 머리 행)
    pub cells: usize,
    /// 칸·캡션·접두 글 바이트 합
    input: usize,
    /// 쓴 표 원문 바이트(문서 창의 문서 상한과 같다)
    output: usize,
}

pub(crate) const LIMITS: Limits = Limits { cells: 200_000, input: 8 << 20, output: 8 << 20 };

/// 표가 예산을 넘어 쓰지 못할 때다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableTooBig;

impl std::fmt::Display for TableTooBig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("표가 너무 커서 쓰지 못함")
    }
}

impl std::error::Error for TableTooBig {}

/// [`write_table`] 의 결과다. note 는 열 너비를 맞추지 않았을 때의 알림이다(맞췄으면 "").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableText {
    pub markdown: Vec<u8>,
    pub note: &'static str,
}

/// [`format_table`] 에 예산을 씌운 것이다. 칸 수·입력 바이트가 예산을 넘으면
/// [`TableTooBig`]. 열을 맞춘 출력이 상한을 넘을 것이면 만들기 전에 알고 맞춤 없이(| a | b | 꼴, 구분 행 최소 너비) 쓰고
/// note 로 알린다. 그것도 넘으면 [`TableTooBig`].
pub fn write_table(t: &Table) -> Result<TableText, TableTooBig> {
    write_table_within(t, &LIMITS)
}

fn write_table_within(t: &Table, max: &Limits) -> Result<TableText, TableTooBig> {
    let cols = table_cols(t);
    // cols × (행 + 1) > 상한 을 곱하지 않고 센다
    if t.rows.len() >= max.cells / cols {
        return Err(TableTooBig);
    }
    let mut input = t.caption.len() + t.caption_prefix.len() + t.head_prefix.len() + t.prefix.len();
    for c in std::iter::once(&t.header).chain(&t.rows).flatten() {
        input += c.len();
        if input > max.input {
            return Err(TableTooBig);
        }
    }
    let g = TableGrid::new(t, cols);
    if g.size(true) <= max.output {
        return Ok(TableText { markdown: g.format(true), note: "" });
    }
    if g.size(false) <= max.output {
        return Ok(TableText { markdown: g.format(false), note: "표가 커서 열 너비를 맞추지 않음" });
    }
    Err(TableTooBig)
}

/// t 를 표 원문으로 쓴다 — 표 줄과(캡션이 있으면) 빈 줄 하나 뒤의 캡션 문단. 끝 줄바꿈은 없다.
/// 열 너비는 칸의 표시 폭에 맞추고(최소 3), 정렬 행도 그 너비다. 오른쪽 정렬 열은 왼쪽을, 가운데 정렬 열은 양쪽을 채운다.
/// 캡션 접두는 원래 것(caption_prefix)을 지키고, 없으면 차트 안은 ":", 밖은 "Table:" 이다. 캡션이 공백뿐이면 캡션 문단을 쓰지 않는다.
/// 캡션 첫 줄은 왼쪽만 다듬고 줄 끝 공백(강제 줄바꿈)과 뒤 줄은 그대로 둔다. 크기 예산은 보지 않는다 — 화면이 보낸 표는 [`write_table`] 로.
pub fn format_table(t: &Table) -> Vec<u8> {
    TableGrid::new(t, table_cols(t)).format(true)
}

fn table_cols(t: &Table) -> usize {
    t.rows.iter().map(Vec::len).fold(t.header.len().max(t.align.len()).max(1), usize::max)
}

/// 표를 전치한다 — [header, ...rows] 행렬을 뒤집는다. 왼쪽 위 칸(`header[0]`)은 제자리다
/// (새 머리 행 = 옛 첫 열, 새 본문 행 = 옛 2열 이후). 열 정렬은 새 첫 열이 옛 첫 열의 정렬을 물려받고, 나머지 새 열은
/// 옛 2열 이후의 정렬이 모두 같으면 그 값, 아니면 없음("")이다. 캡션·접두·줄 범위는 그대로 — 화면은 그 표 줄만 바꿔 넣는다.
pub fn transpose_table(t: &Table) -> Table {
    let old: Vec<&Vec<Vec<u8>>> = std::iter::once(&t.header).chain(&t.rows).collect(); // 원본 행렬(머리 행이 0행)
    let column = |c: usize| -> Vec<Vec<u8>> { old.iter().map(|r| r.get(c).cloned().unwrap_or_default()).collect() };
    // 옛 2열 이후의 정렬이 모두 같으면 그 값
    let rest = t.align.get(1).filter(|a| t.align[1..].iter().all(|b| b == *a)).cloned().unwrap_or_default();
    let mut align = vec![rest; old.len()];
    align[0] = t.align.first().cloned().unwrap_or_default();
    Table {
        header: column(0),
        rows: (1..table_cols(t)).map(column).collect(),
        align,
        notes: Vec::new(), // 읽으며 단 알림(머리 행보다 긴 행)은 전치 뒤 성립하지 않는다
        ..t.clone()
    }
}

/// 쓸 표다.
struct TableGrid<'a> {
    t: &'a Table,
    /// [`format_cell`] 을 거친 글과 표시 폭. 0 은 머리 행
    rows: Vec<Vec<(Vec<u8>, usize)>>,
    align: Vec<&'a str>,
    /// 열 너비(최소 3)
    width: Vec<usize>,
    /// 캡션 문단 줄(앞 빈 줄 포함)
    caption: Vec<Vec<u8>>,
}

impl<'a> TableGrid<'a> {
    fn new(t: &'a Table, cols: usize) -> Self {
        let mut width = vec![3; cols];
        let mut rows = Vec::with_capacity(t.rows.len() + 1);
        for r in std::iter::once(&t.header).chain(&t.rows) {
            let mut out = Vec::with_capacity(cols);
            for (i, max) in width.iter_mut().enumerate() {
                let cell = r.get(i).map(|c| format_cell(c)).unwrap_or_default();
                // 칸 글의 표시 폭이다. East Asian ambiguous(·, ①, ─ …)는 좁게(1) 센다 — 고정폭 편집기 글꼴이 대개 그렇다.
                let w = str_width(&to_string(&cell));
                *max = w.max(*max);
                out.push((cell, w));
            }
            rows.push(out);
        }
        let mut caption = Vec::new();
        let c = unix_lines(&t.caption);
        if !trim_space(&c).is_empty() {
            let prefix: &[u8] = match (t.caption_prefix.is_empty(), t.in_chart) {
                (false, _) => &t.caption_prefix,
                (true, true) => b":",
                (true, false) => b"Table:",
            };
            caption.push(trim_right(&t.prefix, b" \t").to_vec());
            for (i, l) in trim(&c, b"\n").split(|&c| c == b'\n').enumerate() {
                caption.push(if i == 0 { cat![&t.prefix, prefix, " ", trim_left(l, b" \t")] } else { cat![&t.prefix, l] });
            }
        }
        let align = (0..cols).map(|i| t.align.get(i).map_or("", String::as_str)).collect();
        Self { t, rows, align, width, caption }
    }

    /// `format(aligned)` 의 바이트 수다 — 글을 만들지 않고 센다.
    fn size(&self, aligned: bool) -> usize {
        let mut n = 0;
        for (r, row) in self.rows.iter().enumerate() {
            let prefix = if r == 0 { &self.t.head_prefix } else { &self.t.prefix };
            n += prefix.len() + 2; // 접두·첫 | ·줄바꿈
            for ((c, w), width) in row.iter().zip(&self.width) {
                n += c.len() + 3 + if aligned { width - w } else { 0 };
            }
        }
        n += self.t.prefix.len() + 2; // 구분 행
        n += self.width.iter().map(|&w| if aligned { w + 3 } else { 6 }).sum::<usize>();
        n += self.caption.iter().map(|l| l.len() + 1).sum::<usize>();
        n - 1 // 끝 줄바꿈 없음
    }

    /// 표 원문을 쓴다. aligned 가 아니면 칸을 채우지 않고 구분 행은 최소 너비(---·:--·:-:·--:)다.
    fn format(&self, aligned: bool) -> Vec<u8> {
        let mut lines = Vec::with_capacity(self.rows.len() + 1 + self.caption.len());
        for (r, row) in self.rows.iter().enumerate() {
            let mut l = cat![if r == 0 { &self.t.head_prefix } else { &self.t.prefix }, "|"];
            for (i, (c, w)) in row.iter().enumerate() {
                let gap = if aligned { self.width[i] - w } else { 0 };
                let left = match self.align[i] {
                    "right" => gap,
                    "center" => gap / 2,
                    _ => 0,
                };
                l.extend(cat![" ", " ".repeat(left), c, " ".repeat(gap - left), " |"]);
            }
            lines.push(l);
            if r == 0 {
                lines.push(self.delimiter_row(aligned));
            }
        }
        lines.extend(self.caption.iter().cloned());
        lines.join(&b'\n')
    }

    fn delimiter_row(&self, aligned: bool) -> Vec<u8> {
        let mut l = cat![&self.t.prefix, "|"];
        for (align, &w) in self.align.iter().zip(&self.width) {
            let w = if aligned { w } else { 3 };
            let (a, b) = match *align {
                "left" => (":", ""),
                "center" => (":", ":"),
                "right" => ("", ":"),
                _ => ("", ""),
            };
            l.extend(cat![" ", a, "-".repeat(w - a.len() - b.len()), b, " |"]);
        }
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gotext::contains;

    #[test]
    fn budget() {
        let t =
            Table { header: vec![b"a".to_vec(), "가나다라".into()], rows: vec![vec![b"b".to_vec()]; 3], ..Table::default() };
        let full = format_table(&t);
        assert_eq!(TableGrid::new(&t, 2).size(true), full.len());
        assert!(contains(&full, "| a   | 가나다라 |"));
        let max = |cells, input, output| Limits { cells, input, output };
        assert_eq!(write_table_within(&t, &max(7, 100, 1000)), Err(TableTooBig));
        assert_eq!(write_table_within(&t, &max(8, 15, 1000)), Err(TableTooBig));
        let short = write_table_within(&t, &max(8, 16, full.len() - 1)).unwrap();
        assert_eq!((short.markdown.len(), short.note.is_empty()), (TableGrid::new(&t, 2).size(false), false));
        assert_eq!(write_table_within(&t, &max(8, 16, short.markdown.len() - 1)), Err(TableTooBig));
        assert_eq!(write_table_within(&t, &max(8, 16, full.len())).unwrap().markdown, full);
    }
}
