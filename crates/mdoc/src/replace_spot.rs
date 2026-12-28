//! 「스냅샷 바꾸기」의 범위 판정 — 읽기 전용이다. 렌더 경로·옵션은 바꾸지 않는다(block.rs `insert_spot_at` 과 같은 읽기 파싱,
//! 차트 값 읽기는 렌더의 변환을 그대로 부른다).

use crate::block::{Reading, guarded, top_block_at};
use crate::chart::{Chart, ChartSeries};
use crate::footnote_spans::parse_spots;
use crate::gotext::{contains, count};
use crate::mdoc::LineIndex;

/// 원문 from~to 줄(1부터, 양끝 포함 — 기록 주석 줄부터 블록 끝 줄까지)을 block(끝 줄바꿈 없는 세 층 글 — 기록 주석 한 줄·표 또는
/// :::chart·캡션)으로 바꿔도 되는지다. 받는 조건은 넷이다:
///
///   - 바꾸기 전: from 줄이 홀로 한 줄인 최상위 HTML 블록이고, from+1 줄에서 시작하는 최상위 표(캡션 포함)·닫힌 :::chart 가 정확히 to
///     줄에서 끝난다. 목록·인용·컨테이너(다단 포함)·각주 정의 안이면 최상위가 아니라 받지 않는다.
///   - 그 범위가 각주 정의 구간과 겹치지 않고 머리말 밖이다.
///   - 바꾼 뒤: from 줄이 다시 홀로 한 줄인 최상위 HTML 블록이고 from+1 줄에서 최상위 표·차트가 시작한다.
///   - 범위 밖 원문 구조(블록 꼴·조상·순서·글, 각주 정의 구간 — footnote_spans.rs `outline`)가 그대로다.
///
/// src 는 편집기 글이다(정규화해 읽는다 — 줄 번호는 편집기 줄과 같다). 읽기 전용이고 예기치 못한 멈춤(panic)은 거짓이다.
pub fn replace_fits_at(src: &[u8], from: isize, to: isize, block: &[u8]) -> bool {
    guarded(false, || fits(src, from, to, block).unwrap_or(false))
}

fn fits(src: &[u8], from: isize, to: isize, block: &[u8]) -> Option<bool> {
    if from < 1 || to <= from || contains(block, "\r") {
        return None;
    }
    let p = parse_spots(src)?;
    let to = p.r.in_range(to)?;
    let from = from as usize;
    if p.r.frontmatter_end().is_some_and(|end| from <= end) || !record_range(&p.r.src, from, to) {
        return None;
    }
    if p.spans.iter().any(|sp| sp.start <= to && from <= sp.end) {
        return None;
    }
    let s = &p.r.src;
    let lines = LineIndex::new(s);
    let pos = lines.start(from);
    let end = lines.next(to).map_or(s.len(), |n| n - 1); // to 줄의 줄바꿈은 남긴다 — 바꾸는 것은 줄 글뿐이다
    let out = [&s[..pos], block, &s[end..]].concat();
    let n = count(block, "\n") + 1;
    if !record_range(&out, from, from + n - 1) {
        return None;
    }
    let q = parse_spots(&out)?;
    let before = p.outline(|l| (l < from || l > to).then_some(l))?;
    let after = q.outline(replaced_lines(from, to, n))?;
    Some(before == after)
}

/// src 의 from 줄이 홀로 한 줄인 최상위 HTML 블록이고 from+1 줄에서 시작하는 최상위 표·닫힌 차트가 to 줄에서 끝나는지다.
fn record_range(src: &[u8], from: usize, to: usize) -> bool {
    let at = |line: usize| top_block_at(src, line as isize);
    at(from).is_some_and(|b| b.kind == "html" && b.start == from && b.end == from)
        && at(from + 1).is_some_and(|b| b.is_data() && b.closed && b.start == from + 1 && b.end == to)
}

/// from~to 줄을 n 줄 글로 바꾼 글의 줄 번호를 원문 줄 번호로 되돌린다 — 새 글 줄은 `None` 이다.
fn replaced_lines(from: usize, to: usize, n: usize) -> impl Fn(usize) -> Option<usize> {
    move |l| {
        if l < from {
            Some(l) // 자리를 모르는 블록(block_line 0)도 그대로 견준다
        } else if l < from + n {
            None
        } else {
            Some(l - n + (to - from + 1))
        }
    }
}

/// 원문 src 의 첫 최상위 차트를 렌더와 같은 판정(변환 — 단위·보조 축 unit2·% 추론·그리는 계열)으로 읽은 계열이다. 원·도넛은 첫 계열만
/// 그리므로 계열이 하나다. 차트로 그리지 않은 블록(표로 남음)은 건너뛰고, 첫 차트가 산점도·버블이면 `None` 이다. 「스냅샷 바꾸기」가 보존한
/// 차트 속성이 새 값 읽기를 바꾸는지 보려고 쓴다 — 읽기 전용이고 예기치 못한 멈춤(panic)은 `None` 이다.
pub fn chart_values(src: &[u8]) -> Option<Vec<ChartSeries>> {
    guarded(None, || {
        let mut r = Reading::new(src)?;
        r.pass.transform();
        let ch: &Chart = r.tops().find_map(|n| r.tree().ext(n))?;
        ch.scatter.is_none().then(|| ch.series.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaced_line_map() {
        // 3~5 줄을 두 줄로 바꾸면 새 글은 3·4 줄이고 5 줄은 원문 6 줄이다
        let m = replaced_lines(3, 5, 2);
        assert_eq!([0, 1, 2, 3, 4, 5, 6].map(m), [Some(0), Some(1), Some(2), None, None, Some(6), Some(7)]);
    }
}
