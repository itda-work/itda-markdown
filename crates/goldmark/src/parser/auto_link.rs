//! `<주소>`·`<전자우편>`.

use super::{Context, InlineParser};
use crate::ast::{AutoLink, AutoLinkType, NodeData, NodeId, NodeKind};
use crate::text::{BlockReader, Reader, Segment};
use crate::util;

pub struct AutoLinkParser;

impl InlineParser for AutoLinkParser {
    fn name(&self) -> &'static str {
        "AutoLink"
    }

    fn trigger(&self) -> &[u8] {
        b"<"
    }

    fn parse(&self, _parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let (line, segment) = block.peek_line();
        let line = line?;
        let (link_type, n) = match util::find_email_index(&line[1..]) {
            Some(n) => (AutoLinkType::Email, n),
            None => (AutoLinkType::Url, util::find_url_index(&line[1..])?),
        };
        if line.get(n + 1) != Some(&b'>') {
            return None;
        }
        block.advance(n as isize + 2);
        let segment = Segment::new(segment.start + 1, segment.start + 1 + n as isize);
        let link = AutoLink { link_type, protocol: None, segment };
        Some(cx.tree.new_inline(NodeKind::AUTO_LINK, NodeData::AutoLink(Box::new(link))))
    }
}
