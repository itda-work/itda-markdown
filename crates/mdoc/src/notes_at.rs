//! 노트 컨테이너의 원문 자리.

use goldmark::ast::{NodeId, Walk, WalkStatus};

use crate::block::Reading;
use crate::nodes::{Container, container};

/// 노트 컨테이너(슬라이드 노트 `:::notes`·발표자 노트 `:::speaker`) 하나의 원문 자리다(줄은 1부터, 머리말을 포함한 원문 줄 번호).
/// inner_start > inner_end 면 안쪽에 줄이 없다(여는 줄 바로 다음이 닫는 줄 — inner_start 는 닫는 줄, inner_end 는 여는 줄이다).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    /// 여는 ::: 줄
    pub open: usize,
    /// 닫는 ::: 줄
    pub close: usize,
    pub inner_start: usize,
    pub inner_end: usize,
    /// 안쪽 원문(줄 끝 \n 으로 이어 붙이고 마지막 \n 은 뺀다). 인용·목록 안이면 그 표시까지 원문 그대로다
    pub inner: Vec<u8>,
}

/// line 줄이 든 노트 컨테이너를 찾는다. 판정은 렌더와 같은 [`Container::is_note`] 이고, 렌더와 같은 파서·같은 깊이 상한을 쓴다
/// (상한을 넘으면 `None`). 노트 안 노트면 가장 안쪽을 고른다. 닫는 줄이 없는 노트는 바꿔 넣을 줄 범위가 정해지지 않으므로 `None` 이다 —
/// 그 안의 줄이면 바깥 노트로 올라가지도 않는다.
pub fn notes_at(src: &[u8], line: isize) -> Option<Notes> {
    let r = Reading::new(src)?;
    let line = r.in_range(line)?;
    let mut found = None;
    let mut w = Walk::new(r.pass.doc);
    while let Some((n, entering)) = w.next(r.tree(), WalkStatus::Continue) {
        if let Some(c) = container(r.tree(), n).filter(|c| entering && c.is_note())
            && r.contains_line(n, c, line)
        {
            found = Some((n, c)); // 바깥부터 들어가므로 마지막에 찾은 것이 가장 안쪽이다
        }
    }
    let (n, c) = found.filter(|(_, c)| c.closed && c.end_line > 0)?;
    let open = r.lines.line(r.tree().pos(n));
    let (inner_start, inner_end) = (open + 1, c.end_line - 1);
    let inner = (inner_start..=inner_end).map(|l| r.line(l)).collect::<Vec<_>>().join(&b'\n');
    Some(Notes { open, close: c.end_line, inner_start, inner_end, inner })
}

impl Reading {
    /// line 이 컨테이너의 여는 줄부터 끝까지에 드는지다. 닫히지 않은 컨테이너는 닫는 줄이 없어 끝을 다음 형제(없으면 부모의 다음 형제…)의
    /// 앞까지로 본다 — 그 뒤 줄이 바깥 노트로 올라가 잘못된 범위를 바꾸지 않게 한다.
    fn contains_line(&self, n: NodeId, c: &Container, line: usize) -> bool {
        let tree = self.tree();
        let open = self.lines.line(tree.pos(n));
        if open < 1 || line < open {
            return false;
        }
        if c.closed && c.end_line > 0 {
            return line <= c.end_line;
        }
        let after = std::iter::successors(Some(n), |&n| tree.parent(n)).find_map(|n| tree.next_sibling(n));
        after.is_none_or(|s| line < self.block_line(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nesting::MAX_NESTING_DEPTH;

    /// 깊이 상한을 넘는 문서는 렌더가 원문으로 보이므로 노트 자리도 없다.
    #[test]
    fn depth_guard() {
        let doc = |n: usize| format!("{}:::notes\n글\n:::\n", ":::box\n".repeat(n));
        assert_eq!(notes_at(doc(MAX_NESTING_DEPTH + 5).as_bytes(), MAX_NESTING_DEPTH as isize + 7), None);
        assert!(notes_at(doc(MAX_NESTING_DEPTH - 1).as_bytes(), MAX_NESTING_DEPTH as isize).is_some());
    }

    /// 안쪽이 빈 노트와 범위 밖.
    #[test]
    fn empty_inner() {
        let want = Notes { open: 1, close: 2, inner_start: 2, inner_end: 1, inner: vec![] };
        assert_eq!(notes_at(b":::notes\n:::\n", 1), Some(want));
        assert_eq!(notes_at(b":::notes\n:::\n", -1), None);
        assert_eq!(notes_at(b":::notes\n:::\n", 4), None);
    }
}
