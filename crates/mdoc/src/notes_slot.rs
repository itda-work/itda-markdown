//! 새 노트를 넣을 자리.

use goldmark::ast::{NodeId, NodeKind};

use crate::block::{Reading, guarded};
use crate::gotext::trim_space;
use crate::math::MathBlock;
use crate::mdoc::LineIndex;
use crate::nodes::container;

/// 슬라이드 한 장에 새 노트(`:::notes`·`:::speaker` 컨테이너)를 넣을 자리다. 줄 번호는 1부터, 머리말 포함이다. line 줄의 머리에
/// 넣는다 — 문서 끝이면 줄 수 + 1 이다(끝이 줄바꿈이면 그 뒤 빈 마지막 줄이 line 이다).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoteSlot {
    pub line: usize,
    /// line-1 줄이 있고 빈 줄이 아니라서 넣는 글 앞에 빈 줄을 하나 더해야 하는지다(::: 는 문단 중간에서 열리지 않는다)
    pub pad_before: bool,
    /// line 줄이 있고 빈 줄이 아니라서 넣는 글 뒤에 빈 줄을 더해야 하는지다
    pub pad_after: bool,
}

/// 원문 line 줄(그 장에 그려진 마지막 블록의 줄)이 든 최상위 블록(문서의 직계 자식 — 목록·인용·::: 안의 줄이면 그것을 감싼 최상위
/// 블록) 뒤에 노트를 넣을 자리를 정한다. 블록 끝은 다음 최상위 블록 시작 앞에서 빈 줄을 뺀 마지막 줄이다(block.rs 의 `span` 과 같은
/// 규칙 — 코드 펜스의 닫는 줄·표 캡션·컨테이너의 닫는 :::·HTML 블록의 끝 줄·목록의 마지막 항목이 저절로 든다). 그 다음 줄이 빈
/// 줄이면(문서 끝의 빈 마지막 줄은 빼고) 그 빈 줄 다음에 넣는다 — 앞뒤 블록과 빈 줄 하나로 띄운다. 닫히지 않은 코드 펜스·:::
/// 컨테이너·$$ 수식은 문서 끝까지이므로 문서 끝이다(그 안에 들어가 노트가 되지 않는다 — 호출자가 넣은 글을 `notes_at` 으로 다시 읽어
/// 거부한다). line 이 0 이면 머리말 다음 줄(그 줄이 빈 줄이면 그 다음, 머리말이 없으면 1) — 표지(제목 슬라이드)의 노트다.
/// 어느 블록에도 들지 않는 줄(블록 사이 빈 줄·머리말 안·범위 밖)·중첩 상한을 넘은 문서는 `None` 이다. 렌더와 같은 파서로 읽는다.
pub fn note_slot_at(src: &[u8], line: isize) -> Option<NoteSlot> {
    guarded(None, || slot(&Reading::new(src)?, line))
}

fn slot(r: &Reading, line: isize) -> Option<NoteSlot> {
    let tree = r.tree();
    let n = r.lines.count();
    let line = usize::try_from(line).ok().filter(|&l| l <= n)?;
    // 빈 줄 판정은 원문으로 — 머리말의 닫는 --- 도 빈 줄이 아니다
    let orig = LineIndex::new(&r.src);
    let blank = |l: usize| {
        let text = |l| &r.src[orig.start(l)..orig.next(l).unwrap_or(r.src.len())];
        l < 1 || l > orig.count() || trim_space(text(l)).is_empty()
    };
    // 문서 끝에 넣는 줄이다 — 끝이 줄바꿈이면 그 뒤 빈 마지막 줄(위치가 글 끝), 아니면 줄 수 + 1
    let doc_end = if r.src.ends_with(b"\n") { n } else { n + 1 };
    let pad = |at: usize| {
        let pad_after = at <= n && at != doc_end && !blank(at);
        Some(NoteSlot { line: at, pad_before: at > 1 && !blank(at - 1), pad_after })
    };
    // 블록 뒤 빈 줄 다음 — 빈 줄을 더 넣지 않는다
    let after = |end: usize| pad(if end + 1 < doc_end && blank(end + 1) { end + 2 } else { end + 1 });
    if line == 0 {
        return r.frontmatter_end().map_or_else(|| pad(1), after);
    }
    // 각주 정의는 문서 끝 목록으로 옮겨져 원래 자리가 없다 — 그 줄은 앞 블록의 구간에 든다
    let tops = r.tops().filter(|&c| tree.kind(c) != NodeKind::FOOTNOTE_LIST);
    let tops: Vec<(NodeId, usize)> = tops.map(|c| (c, r.block_line(c))).filter(|t| t.1 > 0).collect();
    let mut i = 0;
    while let Some(&(t, start)) = tops.get(i).filter(|t| line >= t.1) {
        let mut next = i + 1;
        let mut caption_end = 0;
        if tree.kind(t) == NodeKind::TABLE {
            caption_end = r.table_lines(t).caption_end; // 캡션 문단은 다음 형제다 — 표와 한 블록으로 본다
            while tops.get(next).is_some_and(|t| t.1 <= caption_end) {
                next += 1;
            }
        }
        let mut end = tops.get(next).map_or(n, |t| t.1 - 1);
        while end > start && blank(end) {
            end -= 1;
        }
        end = end.max(caption_end);
        if line > end {
            i = next;
            continue;
        }
        return if next >= tops.len() && r.unclosed_tail(t) { pad(doc_end) } else { after(end) };
    }
    None
}

impl Reading {
    /// 마지막 최상위 블록 t 가 닫는 줄 없이 문서 끝까지 이어지는 코드 펜스·::: 컨테이너·$$ 수식(또는 그것으로 끝나는 목록·인용)인지다 —
    /// 그 뒤 어디에 넣어도 그 블록 안이다.
    fn unclosed_tail(&self, t: NodeId) -> bool {
        let tree = self.tree();
        for n in std::iter::successors(Some(t), |&n| tree.last_child(n)) {
            if tree.kind(n) == NodeKind::FENCED_CODE_BLOCK {
                return self.pass.st.borrow().fence_closes.get(&n).is_none_or(|&l| l == 0);
            }
            if let Some(c) = container(tree, n) {
                return !c.closed || c.end_line == 0; // 닫힌 컨테이너 안은 그 닫는 줄에서 끝난다
            }
            if let Some(m) = tree.ext::<MathBlock>(n) {
                return !m.closed;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nesting::MAX_NESTING_DEPTH;
    use crate::notes_at::notes_at;

    #[test]
    fn depth_guard() {
        let src = format!("{}글\n", ":::box\n".repeat(MAX_NESTING_DEPTH + 5));
        assert_eq!(note_slot_at(src.as_bytes(), MAX_NESTING_DEPTH as isize + 6), None);
    }

    /// 화면이 넣는 글을 똑같이 만든다 — 돌려주는 줄은 여는 ::: 줄이다.
    fn insert_note(src: &str, slot: NoteSlot, md: &str) -> (String, usize) {
        let blank = |on: bool| if on { "\n" } else { "" };
        let mut text = format!("{}:::notes\n{md}\n:::\n{}", blank(slot.pad_before), blank(slot.pad_after));
        let lines = LineIndex::new(src.as_bytes());
        let mut pos = src.len();
        if slot.line <= lines.count() {
            pos = lines.start(slot.line);
        } else if !src.ends_with('\n') {
            text.insert(0, '\n');
        }
        (format!("{}{text}{}", &src[..pos], &src[pos..]), slot.line + usize::from(slot.pad_before))
    }

    /// 그 자리에 넣은 노트를 `notes_at` 이 여는 줄에서 읽는다. 닫히지 않은 펜스 뒤에 넣은 글은 코드 안이라 읽히지 않는다.
    #[test]
    fn round_trip() {
        for (src, line, ok) in [
            ("문단\n", 1, true),
            ("문단", 1, true),
            ("첫 문단\n둘째 줄\n\n둘째 문단\n", 2, true),
            ("첫 문단\n\n\n둘째 문단\n", 1, true),
            ("# 장\n\n```go\nx := 1\ny := 2\n```\n\n# 다음\n", 4, true),
            ("| a | b |\n|---|---|\n| 1 | 2 |\n\nTable: 캡션\n\n뒤 문단\n", 2, true),
            (":::columns\n\n:::column\n왼쪽\n:::\n\n:::column\n오른쪽\n:::\n\n:::\n다음 줄\n", 8, true),
            ("- 하나\n- 둘\n  - 셋\n\n뒤\n", 3, true),
            ("# 제목만\n## 다음 제목\n", 1, true),
            ("# 장\n", 0, true),
            ("# 장\n\n```\n코드\n", 4, false),
        ] {
            let slot = note_slot_at(src.as_bytes(), line).unwrap();
            let (next, open) = insert_note(src, slot, "본문");
            let got = notes_at(next.as_bytes(), open as isize);
            assert_eq!(got.is_some_and(|n| n.inner == "본문".as_bytes()), ok, "{next:?}");
        }
    }
}
