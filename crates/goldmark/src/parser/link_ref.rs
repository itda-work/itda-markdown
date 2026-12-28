//! 링크 참조 정의(`[이름]: 주소 "제목"`). 문단이 닫힐 때 문단 머리에서 뽑는다.

use super::link::{CLOSURE, join, join_title, parse_destination, title_closer};
use super::{Context, ParagraphTransformer, Reference};
use crate::ast::{Bytes, LinkReferenceDefinition, NodeData, NodeId, NodeKind};
use crate::text::{BlockReader, Reader, Segment, SourceReader};
use crate::util;

pub struct LinkReferenceTransformer;

struct Definition {
    node: NodeId,
    start: isize,
    end: isize,
}

impl ParagraphTransformer for LinkReferenceTransformer {
    fn name(&self) -> &'static str {
        "LinkReference"
    }

    fn transform(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        let source = reader.source();
        let mut block = BlockReader::new(source, &cx.tree[node].lines);
        let mut removes = Vec::new();
        while let Some(Definition { node: def, start, mut end }) = parse_definition(&mut block, cx) {
            if start == 0 {
                cx.tree[def].blank_previous_lines = cx.tree[node].blank_previous_lines;
            }
            if let Some(parent) = cx.tree.parent(node) {
                cx.tree.insert_before(parent, Some(node), def);
            }
            for i in start + 1..end {
                let l = cx.tree[node].lines[i as usize];
                cx.tree[def].lines.push(l);
            }
            if let Some(l) = cx.tree[def].lines.last_mut() {
                *l = l.trim_right_space(source);
            }
            if start == end {
                end += 1;
            }
            removes.push((start, end));
        }

        let mut offset = 0;
        for (start, end) in removes {
            let lines = &mut cx.tree[node].lines;
            if lines.is_empty() {
                break;
            }
            lines.drain((start - offset) as usize..(end - offset) as usize);
            offset = end;
        }
        if cx.tree[node].lines.is_empty() {
            cx.tree.detach(node);
        }
    }
}

fn define(label: Vec<u8>, destination: Bytes, title: Option<Bytes>, at: Segment, cx: &mut Context) -> NodeId {
    let label: Bytes = label.into();
    let data = LinkReferenceDefinition { label: label.clone(), destination: destination.clone(), title: title.clone() };
    let n = cx.tree.new_block(NodeKind::LINK_REFERENCE_DEFINITION, NodeData::LinkReferenceDefinition(Box::new(data)));
    cx.tree[n].lines.push(at);
    cx.add_reference(Reference { label, destination, title });
    n
}

fn parse_definition(block: &mut BlockReader<'_>, cx: &mut Context) -> Option<Definition> {
    block.skip_spaces();
    let (line, _) = block.peek_line();
    let line = line?;
    let (start, at) = block.position();
    let (width, mut pos) = util::indent_width(&line, 0);
    if width > 3 {
        return None;
    }
    if width != 0 {
        pos += 1;
    }
    if line[pos] != b'[' {
        return None;
    }
    block.advance(pos as isize + 1);
    let segments = block.find_closure(b'[', b']', CLOSURE)?;
    let label = join(block, &segments);
    if util::is_blank(&label) || block.peek() != b':' {
        return None;
    }
    block.advance(1);
    block.skip_spaces();
    let destination = parse_destination(block)?;
    let (line, _) = block.peek_line();
    let is_new_line = line.is_none_or(|l| util::is_blank(&l));

    let (end, _) = block.position();
    let (_, spaces, _) = block.skip_spaces();
    let opener = block.peek();
    let Some(closer) = title_closer(opener) else {
        if !is_new_line {
            return None;
        }
        return Some(Definition { node: define(label, destination, None, at, cx), start, end: end + 1 });
    };
    if spaces == 0 {
        return None;
    }
    block.advance(1);
    let Some(segments) = block.find_closure(opener, closer, CLOSURE) else {
        if !is_new_line {
            return None;
        }
        let node = define(label, destination, None, at, cx);
        block.advance_line();
        return Some(Definition { node, start, end: end + 1 });
    };
    let title = join_title(block, &segments);
    let (line, _) = block.peek_line();
    if line.is_some_and(|l| !util::is_blank(&l)) {
        if !is_new_line {
            return None;
        }
        return Some(Definition { node: define(label, destination, title, at, cx), start, end });
    }
    let (end, _) = block.position();
    Some(Definition { node: define(label, destination, title, at, cx), start, end: end + 1 })
}
