//! HTML 렌더러. goldmark `renderer/html/html.go` 를 옮겼다.

use crate::ast::{AttrValue, AutoLinkType, Link, Node, NodeData, NodeId, NodeKind, Walk, WalkStatus};
use crate::renderer::{Error, NodeRenderer, RenderContext};
use crate::util;

// ---- 속성

/// 요소에 낼 속성 이름. `data-` 로 시작하는 것은 언제나 낸다.
pub struct AttributeFilter {
    base: Option<&'static AttributeFilter>,
    names: &'static [&'static str],
}

impl AttributeFilter {
    pub const fn new(names: &'static [&'static str]) -> Self {
        Self { base: None, names }
    }

    pub const fn extend(base: &'static AttributeFilter, names: &'static [&'static str]) -> Self {
        Self { base: Some(base), names }
    }

    pub fn contains(&self, name: &[u8]) -> bool {
        name.starts_with(b"data-")
            || self.names.iter().any(|n| n.as_bytes() == name)
            || self.base.is_some_and(|b| b.contains(name))
    }
}

pub static GLOBAL_ATTRIBUTES: AttributeFilter = AttributeFilter::new(&[
    "accesskey",
    "autocapitalize",
    "autofocus",
    "class",
    "contenteditable",
    "dir",
    "draggable",
    "enterkeyhint",
    "hidden",
    "id",
    "inert",
    "inputmode",
    "is",
    "itemid",
    "itemprop",
    "itemref",
    "itemscope",
    "itemtype",
    "lang",
    "part",
    "role",
    "slot",
    "spellcheck",
    "style",
    "tabindex",
    "title",
    "translate",
]);
pub static BLOCKQUOTE_ATTRIBUTES: AttributeFilter = AttributeFilter::extend(&GLOBAL_ATTRIBUTES, &["cite"]);
pub static LIST_ATTRIBUTES: AttributeFilter = AttributeFilter::extend(&GLOBAL_ATTRIBUTES, &["start", "reversed", "type"]);
pub static LIST_ITEM_ATTRIBUTES: AttributeFilter = AttributeFilter::extend(&GLOBAL_ATTRIBUTES, &["value"]);
pub static THEMATIC_BREAK_ATTRIBUTES: AttributeFilter =
    AttributeFilter::extend(&GLOBAL_ATTRIBUTES, &["align", "color", "noshade", "size", "width"]);
pub static LINK_ATTRIBUTES: AttributeFilter = AttributeFilter::extend(
    &GLOBAL_ATTRIBUTES,
    &["download", "href", "lang", "media", "ping", "referrerpolicy", "rel", "shape", "target"],
);
pub static IMAGE_ATTRIBUTES: AttributeFilter = AttributeFilter::extend(
    &GLOBAL_ATTRIBUTES,
    &[
        "align",
        "border",
        "crossorigin",
        "decoding",
        "height",
        "importance",
        "intrinsicsize",
        "ismap",
        "loading",
        "referrerpolicy",
        "sizes",
        "srcset",
        "usemap",
        "width",
    ],
);

/// 속성을 ` 이름="값"` 으로 낸다. 글이 아닌 값은 빈 값이 된다(원본과 같다).
pub fn render_attributes(out: &mut Vec<u8>, node: &Node, filter: &AttributeFilter) {
    for a in node.attributes().into_iter().flatten().filter(|a| filter.contains(&a.name)) {
        out.push(b' ');
        out.extend_from_slice(&a.name);
        out.extend_from_slice(b"=\"");
        if let AttrValue::Bytes(v) = &a.value {
            write_raw(out, v);
        }
        out.push(b'"');
    }
}

// ---- 글

/// 글을 이스케이프해 낸다. `\` 와 엔티티는 풀지 않는다(`Writer.RawWrite`).
pub fn write_raw(out: &mut Vec<u8>, b: &[u8]) {
    let mut done = 0;
    for (i, &c) in b.iter().enumerate() {
        if let Some(e) = util::escape_html_byte(c) {
            out.extend_from_slice(&b[done..i]);
            out.extend_from_slice(e);
            done = i + 1;
        }
    }
    out.extend_from_slice(&b[done..]);
}

/// 그대로 내되 NUL 만 U+FFFD 로 바꾼다(`Writer.SecureWrite`).
pub fn write_secure(out: &mut Vec<u8>, b: &[u8]) {
    for (i, part) in b.split(|&c| c == 0).enumerate() {
        if i > 0 {
            out.extend_from_slice("\u{fffd}".as_bytes());
        }
        out.extend_from_slice(part);
    }
}

/// `\` 로 푼 문장부호와 엔티티를 풀고 이스케이프해 낸다(`Writer.Write`).
pub fn write_text(out: &mut Vec<u8>, b: &[u8]) {
    let mut done = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if i + 1 < b.len() && util::is_punct(b[i + 1]) => {
                write_raw(out, &b[done..i]);
                done = i + 1;
                i += 2;
            }
            b'&' => {
                let mut buf = [0; 4];
                let found = if b.get(i + 1) == Some(&b'#') {
                    util::text_numeric_reference(&b[i..]).map(|(c, n)| (&*c.encode_utf8(&mut buf), n))
                } else {
                    util::entity_reference(&b[i..])
                };
                if let Some((chars, n)) = found {
                    write_raw(out, &b[done..i]);
                    write_raw(out, chars.as_bytes());
                    i += n;
                    done = i;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    write_raw(out, &b[done..]);
}

/// 스크립트를 부를 수 있는 주소. `data:` 는 png·gif·jpeg·webp 그림만 된다.
pub fn is_dangerous_url(url: &[u8]) -> bool {
    let has = |b: &[u8], p: &str| b.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p.as_bytes()));
    if has(url, "data:image/") {
        return !["png;", "gif;", "jpeg;", "webp;"].iter().any(|t| has(&url[11..], t));
    }
    ["javascript:", "vbscript:", "file:", "data:"].iter().any(|p| has(url, p))
}

// ---- 노드

/// 여는 태그. 속성이 있으면 `filter` 로 거른다.
pub(crate) fn open_tag(cx: &mut RenderContext<'_>, node: NodeId, tag: &str, filter: &AttributeFilter, end: &str) {
    cx.push("<");
    cx.push(tag);
    render_attributes(cx.out, &cx.tree[node], filter);
    cx.push(end);
}

/// 들어갈 때 여는 태그, 나올 때 닫는 글을 낸다.
pub(crate) fn wrap(
    cx: &mut RenderContext<'_>,
    node: NodeId,
    entering: bool,
    tag: &str,
    filter: &AttributeFilter,
    close: &str,
) -> WalkStatus {
    if entering {
        open_tag(cx, node, tag, filter, ">");
    } else {
        cx.push(close);
    }
    WalkStatus::Continue
}

const OMITTED: &str = "<!-- raw HTML omitted -->";

/// CommonMark 노드를 그린다.
pub struct HtmlRenderer;

impl NodeRenderer for HtmlRenderer {
    fn kinds(&self) -> Vec<NodeKind> {
        vec![
            NodeKind::HEADING,
            NodeKind::BLOCKQUOTE,
            NodeKind::CODE_BLOCK,
            NodeKind::FENCED_CODE_BLOCK,
            NodeKind::HTML_BLOCK,
            NodeKind::LIST,
            NodeKind::LIST_ITEM,
            NodeKind::PARAGRAPH,
            NodeKind::TEXT_BLOCK,
            NodeKind::THEMATIC_BREAK,
            NodeKind::LINK_REFERENCE_DEFINITION,
            NodeKind::AUTO_LINK,
            NodeKind::CODE_SPAN,
            NodeKind::EMPHASIS,
            NodeKind::IMAGE,
            NodeKind::LINK,
            NodeKind::RAW_HTML,
            NodeKind::TEXT,
            NodeKind::STRING,
        ]
    }

    fn render(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> Result<WalkStatus, Error> {
        let global = &GLOBAL_ATTRIBUTES;
        Ok(match cx.tree.kind(node) {
            NodeKind::HEADING => {
                let NodeData::Heading { level } = cx.tree[node].data else { return Ok(WalkStatus::Continue) };
                wrap(cx, node, entering, &format!("h{level}"), global, &format!("</h{level}>\n"))
            }
            NodeKind::BLOCKQUOTE => {
                if entering {
                    // 속성이 있으면 줄을 바꾸지 않는다(원본과 같다)
                    let end = if cx.tree[node].attributes().is_some() { ">" } else { ">\n" };
                    open_tag(cx, node, "blockquote", &BLOCKQUOTE_ATTRIBUTES, end);
                } else {
                    cx.push("</blockquote>\n");
                }
                WalkStatus::Continue
            }
            NodeKind::CODE_BLOCK | NodeKind::FENCED_CODE_BLOCK => code_block(cx, node, entering),
            NodeKind::HTML_BLOCK => html_block(cx, node, entering),
            NodeKind::LIST => list(cx, node, entering),
            NodeKind::LIST_ITEM => {
                wrap(cx, node, entering, "li", &LIST_ITEM_ATTRIBUTES, "</li>\n");
                if entering && cx.tree.first_child(node).is_some_and(|c| cx.tree.kind(c) != NodeKind::TEXT_BLOCK) {
                    cx.push("\n");
                }
                WalkStatus::Continue
            }
            NodeKind::PARAGRAPH => wrap(cx, node, entering, "p", global, "</p>\n"),
            NodeKind::TEXT_BLOCK => {
                if !entering && cx.tree.next_sibling(node).is_some() && cx.tree.has_children(node) {
                    cx.push("\n");
                }
                WalkStatus::Continue
            }
            NodeKind::THEMATIC_BREAK => {
                if entering {
                    let end = if cx.options.xhtml { " />\n" } else { ">\n" };
                    open_tag(cx, node, "hr", &THEMATIC_BREAK_ATTRIBUTES, end);
                }
                WalkStatus::Continue
            }
            NodeKind::LINK_REFERENCE_DEFINITION => WalkStatus::SkipChildren,
            NodeKind::AUTO_LINK => auto_link(cx, node, entering),
            NodeKind::CODE_SPAN => code_span(cx, node, entering),
            NodeKind::EMPHASIS => {
                let strong = matches!(cx.tree[node].data, NodeData::Emphasis { level: 2 });
                let (tag, close) = if strong { ("strong", "</strong>") } else { ("em", "</em>") };
                wrap(cx, node, entering, tag, global, close)
            }
            NodeKind::IMAGE => image(cx, node, entering),
            NodeKind::LINK => link(cx, node, entering),
            NodeKind::RAW_HTML => {
                if entering {
                    raw_html(cx, node);
                }
                WalkStatus::SkipChildren
            }
            NodeKind::TEXT | NodeKind::STRING => {
                if entering {
                    text(cx, node);
                }
                WalkStatus::Continue
            }
            _ => WalkStatus::Continue,
        })
    }
}

fn code_block(cx: &mut RenderContext<'_>, node: NodeId, entering: bool) -> WalkStatus {
    if !entering {
        cx.push("</code></pre>\n");
        return WalkStatus::Continue;
    }
    cx.push("<pre><code");
    if let Some(language) = cx.tree.language(node, cx.source) {
        cx.push(" class=\"language-");
        write_text(cx.out, &language);
        cx.push("\"");
    }
    cx.push(">");
    for l in &cx.tree[node].lines {
        write_raw(cx.out, &l.value(cx.source));
    }
    WalkStatus::Continue
}

fn html_block(cx: &mut RenderContext<'_>, node: NodeId, entering: bool) -> WalkStatus {
    let n = &cx.tree[node];
    let closure = if let NodeData::HtmlBlock(h) = &n.data { h.closure_line } else { None };
    if !entering && closure.is_none() {
        return WalkStatus::Continue;
    }
    if !cx.options.allow_unsafe {
        cx.push(OMITTED);
        cx.push("\n");
        return WalkStatus::Continue;
    }
    let lines = if entering { &n.lines[..] } else { closure.as_slice() };
    for l in lines {
        write_secure(cx.out, &l.value(cx.source));
    }
    WalkStatus::Continue
}

fn list(cx: &mut RenderContext<'_>, node: NodeId, entering: bool) -> WalkStatus {
    let Some(l) = cx.tree[node].list() else { return WalkStatus::Continue };
    let (ordered, start) = (l.is_ordered(), l.start);
    if !entering {
        cx.push(if ordered { "</ol>\n" } else { "</ul>\n" });
        return WalkStatus::Continue;
    }
    let tag = match (ordered, start) {
        (false, _) => "ul".to_owned(),
        (true, 1) => "ol".to_owned(),
        (true, n) => format!("ol start=\"{n}\""),
    };
    open_tag(cx, node, &tag, &LIST_ATTRIBUTES, ">\n");
    WalkStatus::Continue
}

fn auto_link(cx: &mut RenderContext<'_>, node: NodeId, entering: bool) -> WalkStatus {
    let NodeData::AutoLink(a) = &cx.tree[node].data else { return WalkStatus::Continue };
    if !entering {
        return WalkStatus::Continue;
    }
    let (url, label) = (a.url(cx.source), a.label(cx.source));
    let url = util::url_escape(&url, false);
    let has_mailto = url.get(..7).is_some_and(|p| p.eq_ignore_ascii_case(b"mailto:"));
    cx.out.extend_from_slice(b"<a href=\"");
    if a.link_type == AutoLinkType::Email && !has_mailto {
        cx.out.extend_from_slice(b"mailto:");
    }
    if cx.options.allow_unsafe || !is_dangerous_url(&url) {
        write_raw(cx.out, &url);
    }
    cx.out.push(b'"');
    render_attributes(cx.out, &cx.tree[node], &LINK_ATTRIBUTES);
    cx.out.push(b'>');
    write_raw(cx.out, &label);
    cx.push("</a>");
    WalkStatus::Continue
}

fn code_span(cx: &mut RenderContext<'_>, node: NodeId, entering: bool) -> WalkStatus {
    wrap(cx, node, entering, "code", &GLOBAL_ATTRIBUTES, "</code>");
    if !entering {
        return WalkStatus::Continue;
    }
    for t in cx.tree.children(node).filter_map(|c| cx.tree[c].text()) {
        let v = t.segment.value(cx.source);
        match v.strip_suffix(b"\n") {
            Some(v) => {
                write_raw(cx.out, v);
                cx.out.push(b' ');
            }
            None => write_raw(cx.out, &v),
        }
    }
    WalkStatus::SkipChildren
}

fn write_destination(cx: &mut RenderContext<'_>, link: &Link) {
    let url = util::url_escape(&link.destination, true);
    if cx.options.allow_unsafe || !is_dangerous_url(&url) {
        write_raw(cx.out, &url);
    }
    cx.push("\"");
}

fn write_title(cx: &mut RenderContext<'_>, link: &Link) {
    if let Some(title) = &link.title {
        cx.push(" title=\"");
        write_text(cx.out, title);
        cx.push("\"");
    }
}

fn link(cx: &mut RenderContext<'_>, node: NodeId, entering: bool) -> WalkStatus {
    if !entering {
        cx.push("</a>");
        return WalkStatus::Continue;
    }
    let Some(l) = cx.tree[node].link().cloned() else { return WalkStatus::Continue };
    cx.push("<a href=\"");
    write_destination(cx, &l);
    write_title(cx, &l);
    render_attributes(cx.out, &cx.tree[node], &LINK_ATTRIBUTES);
    cx.push(">");
    WalkStatus::Continue
}

fn image(cx: &mut RenderContext<'_>, node: NodeId, entering: bool) -> WalkStatus {
    if !entering {
        return WalkStatus::Continue;
    }
    let Some(l) = cx.tree[node].link().cloned() else { return WalkStatus::Continue };
    cx.push("<img src=\"");
    write_destination(cx, &l);
    cx.push(" alt=\"");
    render_texts(cx, node);
    cx.push("\"");
    write_title(cx, &l);
    render_attributes(cx.out, &cx.tree[node], &IMAGE_ATTRIBUTES);
    cx.push(if cx.options.xhtml { " />" } else { ">" });
    WalkStatus::SkipChildren
}

/// 자손의 글만 그린다(그림의 `alt`).
pub fn render_texts(cx: &mut RenderContext<'_>, node: NodeId) {
    let mut w = Walk::new(node);
    while let Some((n, entering)) = w.next(cx.tree, WalkStatus::Continue) {
        if entering && matches!(cx.tree.kind(n), NodeKind::TEXT | NodeKind::STRING) {
            text(cx, n);
        }
    }
}

fn raw_html(cx: &mut RenderContext<'_>, node: NodeId) {
    if !cx.options.allow_unsafe {
        cx.push(OMITTED);
    } else if let NodeData::RawHtml(segments) = &cx.tree[node].data {
        for s in segments {
            cx.out.extend_from_slice(&s.value(cx.source));
        }
    }
}

fn text(cx: &mut RenderContext<'_>, node: NodeId) {
    let n = &cx.tree[node];
    match &n.data {
        NodeData::Text(t) => {
            let v = t.segment.value(cx.source);
            if n.raw {
                write_raw(cx.out, &v);
                return;
            }
            write_text(cx.out, &v);
            if t.hard_line_break {
                cx.push(if cx.options.xhtml { "<br />\n" } else { "<br>\n" });
            } else if t.soft_line_break {
                cx.push("\n");
            }
        }
        NodeData::String { value, code: true } => cx.out.extend_from_slice(value),
        NodeData::String { value, .. } if n.raw => write_raw(cx.out, value),
        NodeData::String { value, .. } => write_text(cx.out, value),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(s: &str) -> String {
        let mut out = Vec::new();
        write_text(&mut out, s.as_bytes());
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn text_is_unescaped_then_escaped() {
        assert_eq!(written(r"\*a\\*\b\"), r"*a\*\b\");
        assert_eq!(written("&amp;&lt;&nope;&#60;&#x3C;&#0;\0"), "&amp;&lt;&amp;nope;&lt;&lt;\u{fffd}\u{fffd}");
        assert_eq!(written(r"\&amp;"), "&amp;amp;");
    }

    #[test]
    fn dangerous_urls() {
        for u in ["javascript:x", "JavaScript:x", "data:text/html", "data:image/svg+xml;", "file:///", "vbscript:"] {
            assert!(is_dangerous_url(u.as_bytes()), "{u}");
        }
        for u in ["", "http://a", "data:image/png;base64,", "javascript"] {
            assert!(!is_dangerous_url(u.as_bytes()), "{u}");
        }
    }
}
