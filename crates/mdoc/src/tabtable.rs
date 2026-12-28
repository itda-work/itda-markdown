//! 탭으로 나뉜 표 — 엑셀·시트 복사본(TSV)을 표 편집 그리드·표 원문으로 읽는다. 문서 창의 붙여넣기 자동 변환([`tab_paste_spot`] +
//! [`tab_table`])과 「표 편집」의 탭 줄 경로([`tab_block_at`] — `table_at` 이 실패했을 때)가 쓴다. 쓰기는 GFM 표와 같이 `write_table`
//! 이다(열 너비 맞춤, 첫 줄 = 머리 행, 정렬 없음).

use goldmark::ast::{NodeId, NodeKind, Tree, Walk, WalkStatus};

use crate::block::Reading;
use crate::gotext::replace_all;
use crate::mdoc::normalize;
use crate::nodes::CONTAINER;
use crate::table::{LIMITS, Table, TableTooBig, format_cell};

/// [`tab_table`] 이 표로 읽지 못한 까닭이다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TabTableError {
    /// 탭으로 나뉜 표가 아니다
    NotTabTable,
    /// 표이지만 칸 수가 예산을 넘는다
    TooBig,
}

impl std::fmt::Display for TabTableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotTabTable => f.write_str("탭으로 나뉜 표가 아님"),
            Self::TooBig => TableTooBig.fmt(f),
        }
    }
}

impl std::error::Error for TabTableError {}

/// 탭으로 나뉜 글 text 를 표로 읽는다. 판정(모두 맞아야 표):
///   - \r\n·\r 은 \n 으로 보고 끝 줄바꿈 하나는 무시한다.
///   - 행은 줄바꿈으로, 칸은 탭으로 나눈다. 다만 따옴표 칸(`quoted_cell`)은 짝 따옴표까지 한 칸이다(그 안의 탭·줄바꿈은 칸 글, "" 는
///     "). 그 밖의 " 는 글자 그대로다.
///   - 행이 2개 이상이고, 행마다 칸이 2개 이상이며, 모든 행의 칸 수가 같다. 탭 없는 줄(빈 줄 포함, 따옴표 칸 안의 줄은 빼고)이 있으면
///     표가 아니다. 모든 칸이 빈 행(탭·공백만 있는 줄)도 칸 수가 맞으면 행이다.
///   - 모든 행이 탭으로 시작하지는 않는다 — 그러면 탭 들여쓰기(코드·목록)로 보고 표로 읽지 않는다.
///   - 칸 수(행 × 열)가 상한을 넘으면 [`TabTableError::TooBig`] 이다(칸을 모으지 않고 판정만 끝까지 한다).
///
/// 칸 글은 [`format_cell`] 을 거친다. 첫 행이 머리 행, 나머지가 본문 행이고 정렬은 없다(""). 줄 범위(start·end)는 0 이다 — 문서 안
/// 자리는 [`tab_block_at`] 이 정한다.
pub fn tab_table(text: &[u8]) -> Result<Table, TabTableError> {
    let text = replace_all(&replace_all(text, "\r\n", "\n"), "\r", "\n");
    parse(text.strip_suffix(b"\n").unwrap_or(&text), LIMITS.cells)
}

/// [`tab_table`] 의 판정이다(text 는 \n 줄바꿈, 끝 줄바꿈은 뗀 뒤).
fn parse(text: &[u8], max_cells: usize) -> Result<Table, TabTableError> {
    let mut rows = Vec::new();
    let (mut cols, mut count, mut indented, mut cells) = (None, 0, 0, 0);
    let mut i = 0;
    loop {
        indented += usize::from(text.get(i) == Some(&b'\t'));
        let mut row = Vec::new();
        let mut n = 0;
        loop {
            let (cell, end) = quoted_cell(text, i).unwrap_or_else(|| {
                let end = text[i..].iter().position(|c| matches!(c, b'\t' | b'\n')).map_or(text.len(), |j| i + j);
                (text[i..end].to_vec(), end)
            });
            i = end;
            n += 1;
            cells += 1;
            if cells <= max_cells {
                row.push(format_cell(&cell));
            } else {
                (rows, row) = (Vec::new(), Vec::new());
            }
            if text.get(i) != Some(&b'\t') {
                break;
            }
            i += 1;
        }
        if n < 2 || cols.is_some_and(|c| c != n) {
            return Err(TabTableError::NotTabTable);
        }
        cols = Some(n);
        count += 1;
        if cells <= max_cells {
            rows.push(row);
        }
        if i >= text.len() {
            break;
        }
        i += 1; // \n
    }
    if count < 2 || indented == count {
        return Err(TabTableError::NotTabTable);
    }
    if cells > max_cells {
        return Err(TabTableError::TooBig);
    }
    let header = rows.remove(0);
    Ok(Table { align: vec![String::new(); header.len()], header, rows, tabs: true, ..Table::default() })
}

/// text 의 i 에서 시작하는 칸이 따옴표 칸이면 칸 글과 닫는 따옴표 다음 자리다(엑셀 규칙 — 탭·줄바꿈·" 가 든 칸만 따옴표로 감싸
/// 복사한다). 칸이 " 로 시작하고, 짝 따옴표("" 는 글자 ")가 있으며 그 바로 뒤가 탭·줄바꿈·끝이고, 그 안에 탭·줄바꿈·"" 중 하나가 있을
/// 때만이다. 아니면 `None` 이고 칸은 글자 그대로(따옴표 포함) 다음 탭·줄바꿈까지다 — 짝이 없는 " 로 시작한 칸이 뒤 줄을 삼키지 않는다.
fn quoted_cell(text: &[u8], i: usize) -> Option<(Vec<u8>, usize)> {
    if text.get(i) != Some(&b'"') {
        return None;
    }
    let mut special = false;
    let mut j = i + 1;
    loop {
        match (text.get(j)?, text.get(j + 1)) {
            (b'"', Some(b'"')) => {
                special = true;
                j += 1;
            }
            (b'"', None | Some(b'\t' | b'\n')) if special => {
                return Some((replace_all(&text[i + 1..j], "\"\"", "\""), j + 1));
            }
            (b'"', _) => return None,
            (b'\t' | b'\n', _) => special = true,
            _ => {}
        }
        j += 1;
    }
}

/// 원문 line 줄이 든 탭 표 줄들을 읽는다(「표 편집」 — `table_at` 이 실패했을 때). 그 줄이 든 문단 하나가 대상이다: 문단의 조상이
/// 문서·::: 컨테이너뿐이고(목록·인용 안은 아님), 문단의 원문 줄 전체가 [`tab_table`] 의 판정을 지난다. 문단 바로 앞·뒤 줄이 탭을
/// 품으면(모든 칸이 빈 행이 문단을 나눈 경우, 머리 행이 탭으로 시작해 들여 쓴 코드가 된 경우 따위 — 더 큰 탭 덩어리의 일부) 읽지
/// 않는다. 판정은 문서 그대로의 파싱이라 #·-·1.·> 따위로 시작하는 탭 줄이 제목·목록·인용이 되면 그 줄은 문단이 아니어서 읽지
/// 않는다(붙여넣기 판정 [`tab_paste_spot`] 과 다르다). start·end 는 문단의 첫·끝 줄이다.
pub fn tab_block_at(src: &[u8], line: isize) -> Option<Table> {
    let r = Reading::new(src)?;
    let line = r.in_range(line)?;
    let tree = r.tree();
    let mut w = Walk::new(r.pass.doc);
    while let Some((n, entering)) = w.next(tree, WalkStatus::Continue) {
        if !entering || tree.kind(n) != NodeKind::PARAGRAPH {
            continue;
        }
        let Some((first, last)) = r.block_lines(n).filter(|(s, e)| (*s..=*e).contains(&line)) else { continue };
        let st = r.pass.st.borrow();
        // 탭·공백만 있는 줄 — 모든 칸이 빈 행 — 도 탭 줄이다
        let tab_line = |l: usize| st.src_line(l).contains(&b'\t');
        if !plain_ancestry(tree, n) || tab_line(first - 1) || tab_line(last + 1) {
            return None;
        }
        let lines: Vec<&[u8]> = (first..=last).map(|l| st.src_line(l)).collect();
        return parse(&lines.join(&b'\n'), LIMITS.cells).ok().map(|t| Table { start: first, end: last, ..t });
    }
    None
}

/// 붙여넣기 뒤의 원문 src 에서, first 줄부터 붙여 넣은 글 text 가 든 자리가 표로 바꿔도 되는 자리인지다(붙여넣기 자동 변환). last 는
/// text 의 마지막 글자가 든 줄이다(text 가 줄바꿈으로 끝나면 그 앞 줄). src 의 그 줄들이 text 와 맞지 않으면 거짓이다. 판정은 두 번
/// 한다:
///   - 붙여 넣은 글 자체의 마크다운(#·-·1.·>·= 로 시작하는 행, 탭으로 시작해 들여 쓴 코드가 되는 머리 행, 모든 칸이 빈 행 따위)에
///     휘둘리지 않게, 붙여 넣은 글의 줄마다 같은 줄 수의 중립 자리표시(x)로 바꾼 원문을 파싱한다 — first 줄의 붙여 넣기 앞 글과
///     마지막 줄의 뒤 글은 그대로 둔다. first..last 줄마다 조상이 문서·::: 컨테이너뿐인 문단의 줄이어야 한다(펜스 코드·들여 쓴 코드·
///     기존 표·HTML 블록·제목·목록·인용·머리말 안이면 거짓).
///   - 붙여 넣기 전 원문(그 줄 = 앞 글 + 뒤 글)에서 first 줄이 들여 쓴 코드 블록 안(블록 사이 빈 줄 포함)이면 거짓이다 — 자리표시는
///     코드 블록 사이 빈 줄을 문단으로 바꿔 놓기 때문이다.
pub fn tab_paste_spot(src: &[u8], text: &[u8], first: isize, last: isize) -> bool {
    let (src, text) = (normalize(src), normalize(text));
    let lines: Vec<&[u8]> = src.split(|&c| c == b'\n').collect();
    let pasted: Vec<&[u8]> = text.split(|&c| c == b'\n').collect();
    let span = pasted.len();
    let tail_empty = pasted[span - 1].is_empty();
    let Some(first) = usize::try_from(first).ok().filter(|&f| f >= 1 && f <= lines.len()) else { return false };
    let want = first + span - 1 - usize::from(tail_empty);
    let end = first + span - 1; // text 가 닿은 마지막 줄(줄바꿈으로 끝나면 뒤 글만 남은 줄)
    if span < 2 || last != want as isize || end > lines.len() {
        return false;
    }
    let last = want;
    let Some(prefix) = lines[first - 1].strip_suffix(pasted[0]) else { return false };
    let Some(suffix) = lines[end - 1].strip_prefix(pasted[span - 1]) else { return false };
    if lines[first..end - 1] != pasted[1..span - 1] {
        return false;
    }
    // 붙여 넣기 전 원문의 그 줄이 들여 쓴 코드 블록 안이면 거짓
    let joined = [prefix, suffix].concat();
    let before = [&lines[..first - 1], &[&joined], &lines[end..]].concat().join(&b'\n');
    if in_indented_code(before, first) {
        return false;
    }
    let mark = |k: usize| -> &[u8] { if k < span - 1 || !tail_empty { b"x" } else { b"" } };
    let head = [prefix, mark(0)].concat();
    let tail = [mark(span - 1), suffix].concat();
    let mut neutral = lines.clone();
    neutral[first - 1..end].fill(b"x");
    (neutral[first - 1], neutral[end - 1]) = (&head, &tail);
    let Some(r) = Reading::with(neutral.join(&b'\n'), |_, _| {}) else { return false };
    if last > r.lines.count() {
        return false;
    }
    let mut covered = vec![false; last - first + 1]; // 받는 문단이 덮은 줄
    let mut w = Walk::new(r.pass.doc);
    while let Some((n, entering)) = w.next(r.tree(), WalkStatus::Continue) {
        if !entering || r.tree().kind(n) != NodeKind::PARAGRAPH || !plain_ancestry(r.tree(), n) {
            continue;
        }
        if let Some((s, e)) = r.block_lines(n) {
            for l in s.max(first)..=e.min(last) {
                covered[l - first] = true;
            }
        }
    }
    covered.iter().all(|&c| c)
}

/// src(정규화한 글)의 line 줄이 들여 쓴 코드 블록의 첫·끝 줄 사이(블록 안 빈 줄 포함)인지다. 읽지 못한 문서는 참이다.
fn in_indented_code(src: Vec<u8>, line: usize) -> bool {
    let Some(r) = Reading::with(src, |_, _| {}) else { return true };
    let mut w = Walk::new(r.pass.doc);
    while let Some((n, _)) = w.next(r.tree(), WalkStatus::Continue) {
        if r.tree().kind(n) == NodeKind::CODE_BLOCK && r.block_lines(n).is_some_and(|(s, e)| (s..=e).contains(&line)) {
            return true;
        }
    }
    false
}

impl Reading {
    /// 줄 블록(문단·코드)의 첫·끝 원문 줄이다. 줄이 없으면 `None`.
    fn block_lines(&self, n: NodeId) -> Option<(usize, usize)> {
        let lines = &self.tree()[n].lines;
        Some((self.lines.line(lines.first()?.start), self.lines.line(lines.last()?.start)))
    }
}

/// n 의 조상이 문서·::: 컨테이너뿐인지다 — 그 안의 줄은 앞에 컨테이너 표시(목록 들여쓰기·인용 >)가 없다.
fn plain_ancestry(tree: &Tree, n: NodeId) -> bool {
    let mut above = std::iter::successors(tree.parent(n), |&p| tree.parent(p)).map(|p| tree.kind(p));
    above.find(|&k| k != CONTAINER.kind()) == Some(NodeKind::DOCUMENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::{format_table, table_at, write_table};

    fn all(t: &Table) -> Vec<Vec<&str>> {
        let rows = std::iter::once(&t.header).chain(&t.rows);
        rows.map(|r| r.iter().map(|c| std::str::from_utf8(c).unwrap()).collect()).collect()
    }

    /// 쓴 표를 렌더와 같은 파서로 다시 읽으면 같은 칸이다.
    #[test]
    fn reads_and_writes_back() {
        let t = tab_table("모델\t맞는 일\nHaiku\t분류 · 추출\n키|값\t**굵게**  \n".as_bytes()).unwrap();
        assert!(t.tabs && t.align == ["", ""] && t.start == 0);
        assert_eq!(all(&t), [["모델", "맞는 일"], ["Haiku", "분류 · 추출"], [r"키\|값", "**굵게**"]]);
        let back = table_at(&format_table(&t), 1).unwrap();
        assert_eq!((back.header, back.rows), (t.header, t.rows));
        let out = write_table(&tab_table(b"a\tb\na\tb\na\tb\n").unwrap()).unwrap();
        assert_eq!(out.markdown, b"| a   | b   |\n| --- | --- |\n| a   | b   |\n| a   | b   |");
    }

    /// 상한을 넘어도 판정은 끝까지 한다 — 표가 아니면 표가 아니라고 한다.
    #[test]
    fn too_big() {
        assert!(parse(b"a\tb\na\tb\na\tb", 6).is_ok());
        assert_eq!(parse(b"a\tb\na\tb\na\tb\na\tb", 6), Err(TabTableError::TooBig));
        assert_eq!(parse(b"a\tb\na\tb\na\tb\na\tb\nc", 6), Err(TabTableError::NotTabTable));
    }

    /// 줄 번호가 터무니없어도 넘치지 않는다.
    #[test]
    fn lines_out_of_range() {
        for first in [isize::MIN, -1, 0, 4, isize::MAX] {
            assert!(!tab_paste_spot(b"a\tb\nc\td\n", b"a\tb\nc\td", first, first.saturating_add(1)), "{first}");
        }
        assert!(tab_paste_spot(b"a\tb\nc\td\n", b"a\tb\nc\td", 1, 2));
        assert!(!tab_paste_spot(b"", b"", 1, 1));
    }
}
