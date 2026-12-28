//! 탭으로 나뉜 표 — 엑셀·시트 복사본(TSV)을 붙여 넣은 자리를 표로 바꿔도 되는지 본다.
//!
//! 탭 글을 표로 읽는 `TabTable`·`TabBlockAt` 은 아직 없다 — table.rs 의 `Table`·`format_cell` 과 칸 수 상한이 있어야 한다.

use goldmark::ast::{NodeId, NodeKind, Tree, Walk, WalkStatus};

use crate::block::Reading;
use crate::mdoc::normalize;
use crate::nodes::CONTAINER;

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
