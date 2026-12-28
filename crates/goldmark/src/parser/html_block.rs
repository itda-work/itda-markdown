//! HTML 블록.

use std::sync::LazyLock;

use regex::bytes::Regex;

use super::{BlockParser, Context, State};
use crate::ast::{HtmlBlock, NodeData, NodeId, NodeKind};
use crate::text::{Reader, SourceReader};
use crate::util;

const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "meta",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

fn is_block_tag(name: &[u8]) -> bool {
    let name = name.to_ascii_lowercase();
    BLOCK_TAGS.binary_search_by(|t| t.as_bytes().cmp(&name)).is_ok()
}

const RAW_TAGS: [&str; 4] = ["script", "pre", "style", "textarea"];

/// 앞이 원문 태그 이름이면 그 뒤의 글. 대소문자를 가리지 않고, 원본의 정규식처럼 `ſ`(U+017F)도 s 로 본다.
fn strip_raw_tag(b: &[u8]) -> Option<&[u8]> {
    RAW_TAGS.iter().find_map(|t| {
        t.bytes().try_fold(b, |rest, want| match rest {
            [c, tail @ ..] if c.eq_ignore_ascii_case(&want) => Some(tail),
            [0xc5, 0xbf, tail @ ..] if want == b's' => Some(tail),
            _ => None,
        })
    })
}

/// 줄에 `</script>` 같은 닫는 태그가 있는지.
fn has_raw_close(mut line: &[u8]) -> bool {
    while let Some(i) = util::find(line, b"</") {
        line = &line[i + 2..];
        if strip_raw_tag(line).is_some_and(|rest| rest.first() == Some(&b'>')) {
            return true;
        }
    }
    false
}

/// 6 형: `<이름` 이나 `</이름` 뒤가 공백·`>`·`/>`·줄 끝이면 이름.
fn type6_name(tag: &[u8]) -> Option<&[u8]> {
    let mut b = &tag[1..];
    if b.first() == Some(&b'/') {
        b = &b[1..];
        b = &b[b.iter().take_while(|&&c| c == b' ').count()..];
    }
    if !b.first()?.is_ascii_alphabetic() {
        return None;
    }
    let n = b.iter().take_while(|&&c| c.is_ascii_alphanumeric() || c == b'-').count();
    let rest = &b[n..];
    let ok = matches!(rest, [] | [b' ' | b'>' | b'\n', ..]) || rest.starts_with(b"/>") || rest.starts_with(b"\r\n");
    ok.then(|| &b[..n])
}

/// 7 형: 온전한 태그 하나만 있는 줄. 묶음은 (`/` 와 공백, 이름, 속성)이다.
static TYPE7: LazyLock<Regex> = LazyLock::new(|| {
    let attribute = "(?:[\\r\\n \\t]+[a-zA-Z_:][a-zA-Z0-9:._-]*(?:[\\r\\n \\t]*=[\\r\\n \\t]*(?:[^\"'=<>`\\x00-\\x20]+|'[^']*'|\"[^\"]*\"))?)";
    Regex::new(&format!("(?-u)^<(/[ ]*)?([a-zA-Z]+[a-zA-Z0-9\\-]*)({attribute}*)[ ]*(?:>|/>)[ ]*(?:\\r\\n|\\n)?$"))
        .expect("정규식")
});

fn block_type(line: &[u8], after_paragraph: bool) -> Option<u8> {
    let indent = line.iter().take_while(|&&c| c == b' ').count();
    let tag = &line[indent..];
    if indent > 3 || tag.first() != Some(&b'<') {
        return None;
    }
    if let Some(rest) = strip_raw_tag(&tag[1..])
        && (matches!(rest, [] | [b'\t' | b'\n' | 0x0c | b'\r' | b' ' | b'>', ..]) || rest.starts_with(b"/>"))
    {
        return Some(1);
    }
    match tag {
        [_, b'!', b'-', b'-', ..] => return Some(2),
        [_, b'?', ..] => return Some(3),
        [_, b'!', b'A'..=b'Z', ..] => return Some(4),
        _ if tag.starts_with(b"<![CDATA[") => return Some(5),
        _ => {}
    }
    let name6 = type6_name(tag);
    if name6.is_some_and(is_block_tag) {
        return Some(6);
    }
    let m = TYPE7.captures(tag)?;
    let name = &m[2];
    if is_block_tag(name) {
        return Some(6);
    }
    let excluded = ["script", "style", "pre"].iter().any(|t| name.eq_ignore_ascii_case(t.as_bytes()));
    let is_close = m.get(1).is_some_and(|g| g.as_bytes() == b"/");
    // 7 형은 문단을 끊지 못한다
    (!excluded && !after_paragraph && !(is_close && !m[3].is_empty())).then_some(7)
}

pub struct HtmlBlockParser;

impl BlockParser for HtmlBlockParser {
    fn name(&self) -> &'static str {
        "HTMLBlock"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b"<")
    }

    fn open(&self, _parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)> {
        let (line, segment) = reader.peek_line();
        let last = cx.last_opened_block().map(|b| b.node);
        let block_type = block_type(&line?, cx.tree.is(last, NodeKind::PARAGRAPH))?;
        let data = NodeData::HtmlBlock(Box::new(HtmlBlock { block_type, closure_line: None }));
        let node = cx.tree.new_block(NodeKind::HTML_BLOCK, data);
        reader.advance_to_eol();
        cx.tree[node].lines.push(segment);
        Some((node, State::NO_CHILDREN))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> State {
        let (line, segment) = reader.peek_line();
        let line = line.unwrap_or_default();
        let source = reader.source();
        let n = &mut cx.tree[node];
        let NodeData::HtmlBlock(html) = &mut n.data else { return State::CLOSE };
        let closes = |line: &[u8]| match html.block_type {
            1 => has_raw_close(line),
            2 => util::find(line, b"-->").is_some(),
            3 => util::find(line, b"?>").is_some(),
            4 => line.contains(&b'>'),
            5 => util::find(line, b"]]>").is_some(),
            _ => false,
        };
        if html.block_type >= 6 {
            if util::is_blank(&line) {
                return State::CLOSE;
            }
        } else if n.lines.len() == 1 && closes(&n.lines[0].value(source)) {
            return State::CLOSE; // 여는 줄에서 닫혔다
        } else if closes(&line) {
            html.closure_line = Some(segment);
            reader.advance_to_eol();
            return State::CLOSE;
        }
        n.lines.push(segment);
        reader.advance_to_eol();
        State::CONTINUE | State::NO_CHILDREN
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_sorted() {
        assert!(BLOCK_TAGS.is_sorted());
    }

    #[test]
    fn types() {
        for (line, want) in [
            ("<script>\n", Some(1)),
            ("  <PRE\n", Some(1)),
            ("<\u{17f}cript a\n", Some(1)),
            ("<!-- a", Some(2)),
            ("<?php", Some(3)),
            ("<!DOCTYPE", Some(4)),
            ("<![CDATA[", Some(5)),
            ("</ div >x\n", Some(6)),
            ("<div\r\n", Some(6)),
            ("<a b='c' d>  \n", Some(7)),
            ("</a b>\n", None),
            ("</ a b>\n", Some(7)),
            ("<a> b\n", None),
            ("    <div>\n", None),
        ] {
            assert_eq!(block_type(line.as_bytes(), false), want, "{line:?}");
        }
        assert_eq!(block_type(b"<a>\n", true), None);
    }
}
