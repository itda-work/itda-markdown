//! 취소선(`~~글~~`, `~글~`).

use crate::ast::{NodeData, NodeId, NodeKind, Tree, WalkStatus};
use crate::html::{self, GLOBAL_ATTRIBUTES};
use crate::parser::{Context, Delimiter, DelimiterProcessor, InlineParser, scan_delimiter};
use crate::renderer::{Error, NodeRenderer, RenderContext};
use crate::text::{BlockReader, Reader};
use crate::{Builder, Extender};

struct Processor;

impl DelimiterProcessor for Processor {
    fn is_delimiter(&self, c: u8) -> bool {
        c == b'~'
    }

    fn can_open_closer(&self, opener: &Delimiter, closer: &Delimiter) -> bool {
        opener.char == closer.char
    }

    fn on_match(&self, _consumes: usize, tree: &mut Tree) -> NodeId {
        tree.new_inline(NodeKind::STRIKETHROUGH, NodeData::None)
    }
}

pub struct StrikethroughParser;

impl InlineParser for StrikethroughParser {
    fn name(&self) -> &'static str {
        "Strikethrough"
    }

    fn trigger(&self) -> &[u8] {
        b"~"
    }

    fn parse(&self, _parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let before = block.preceding_character();
        let (line, segment) = block.peek_line();
        let mut d = scan_delimiter(&line?, before, 1, &Processor)?;
        if d.length > 2 || before == '~' {
            return None;
        }
        d.segment = segment.with_stop(segment.start + d.length as isize);
        block.advance(d.length as isize);
        Some(cx.push_delimiter(d))
    }
}

struct HtmlRenderer;

impl NodeRenderer for HtmlRenderer {
    fn kinds(&self) -> Vec<NodeKind> {
        vec![NodeKind::STRIKETHROUGH]
    }

    fn render(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> Result<WalkStatus, Error> {
        Ok(html::wrap(cx, node, entering, "del", &GLOBAL_ATTRIBUTES, "</del>"))
    }
}

pub struct Strikethrough;

impl Extender for Strikethrough {
    fn extend(&self, b: &mut Builder) {
        b.parser.add_inline_parser(StrikethroughParser, 500);
        b.renderer.add_node_renderer(HtmlRenderer, 500);
    }
}
