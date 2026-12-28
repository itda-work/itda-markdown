//! 블록 하나에서 링크로 닫아 보는 ] 의 수 상한.

use goldmark::ast::NodeId;
use goldmark::parser::{Context, InlineParser};
use goldmark::text::{BlockReader, Reader};

use crate::mdoc::WARN_TOO_COMPLEX;
use crate::state::Shared;

/// 블록 하나에서 링크로 닫아 보는 ] 의 수 상한이다. 넘는 ] 는 글자다(경고 한 번).
/// goldmark 링크 파서는 ]( 마다 주소를 줄 끝까지 읽어 `[a](` 반복이 이차 시간이다. 사람이 쓰는 문단의 링크는 수십 개다.
pub const MAX_LINK_CLOSERS_PER_BLOCK: usize = 200;

/// 링크 파서(200)보다 먼저 ] 를 세어, 블록의 상한을 넘으면 ] 를 글자로 읽는다.
pub(crate) struct LinkCloserGuard {
    pub st: Shared,
}

impl InlineParser for LinkCloserGuard {
    fn name(&self) -> &'static str {
        "LinkCloserGuard"
    }

    fn trigger(&self) -> &[u8] {
        b"]"
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let mut st = self.st.borrow_mut();
        let n = st.closers.entry(parent).or_default();
        *n += 1;
        let n = *n;
        if n <= MAX_LINK_CLOSERS_PER_BLOCK {
            return None;
        }
        let (_, seg) = block.peek_line();
        if n == MAX_LINK_CLOSERS_PER_BLOCK + 1 {
            let line = st.lines.line(seg.start);
            let msg = format!("링크 표시(])가 {MAX_LINK_CLOSERS_PER_BLOCK} 개를 넘어 이 문단의 뒤의 것은 글자로 둠");
            st.warn(line, WARN_TOO_COMPLEX, msg);
        }
        block.advance(1);
        Some(cx.tree.new_text(seg.with_stop(seg.start + 1)))
    }
}
