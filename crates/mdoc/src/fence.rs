//! 닫는 펜스가 있던 줄.

use goldmark::ast::NodeId;
use goldmark::parser::{BlockParser, Config, Context, State as Flags};
use goldmark::text::{Reader, SourceReader};

use crate::state::Shared;

/// goldmark 가 실제 닫는 펜스를 소비한 줄만 기록한다.
/// 컨테이너나 문서 끝에서 암묵적으로 닫히면 `continue_block` 이 CLOSE 를 돌려주지 않는다.
struct FenceCloser {
    inner: Box<dyn BlockParser>,
    st: Shared,
}

impl BlockParser for FenceCloser {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn trigger(&self) -> Option<&[u8]> {
        self.inner.trigger()
    }

    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, Flags)> {
        self.inner.open(parent, reader, cx)
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Flags {
        let start = reader.peek_line().1.start;
        let result = self.inner.continue_block(node, reader, cx);
        if result.has(Flags::CLOSE) {
            let mut st = self.st.borrow_mut();
            let line = st.lines.line(start);
            st.fence_closes.insert(node, line);
        }
        result
    }

    fn close(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        self.inner.close(node, reader, cx);
    }

    fn can_interrupt_paragraph(&self) -> bool {
        self.inner.can_interrupt_paragraph()
    }

    fn can_accept_indented_line(&self) -> bool {
        self.inner.can_accept_indented_line()
    }
}

/// 기본 fenced 파서를 그 자리에서 감싼다. 우선순위 700과 다른 파서의 순서는 그대로다.
pub(crate) fn wrap_fence_closer(c: &mut Config, st: &Shared) {
    let found = c.wrap_block_parser("FencedCodeBlock", |inner| Box::new(FenceCloser { inner, st: st.clone() }));
    assert!(found, "블록 파서 FencedCodeBlock 이 없음");
}
