//! 문서 트리. goldmark `ast/`·`extension/ast/` 를 옮겼다.
//!
//! 노드는 [`Tree`] 가 모두 갖고, 밖에서는 번호([`NodeId`])로 가리킨다. 트리에서 떼어 낸 노드도 번호와 자료는 남는다
//! (번호를 다시 쓰지 않는다). 종류마다 다른 자료는 [`NodeData`] 이고, 바깥 크레이트의 종류는 [`Tree::new_ext`] 로 만든다.

use std::any::Any;
use std::borrow::Cow;
use std::ops::{Index, IndexMut};
use std::sync::{Arc, Mutex, OnceLock};

use crate::store::Store;
use crate::text::{Segment, Segments, lines_value};

/// 나눠 갖는 바이트(링크 주소 등). 참조 하나를 여러 링크가 써도 베끼지 않는다.
pub type Bytes = Arc<[u8]>;

/// 노드 번호. 같은 [`Tree`] 안에서만 뜻이 있다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(std::num::NonZeroU32);

impl NodeId {
    fn at(self) -> usize {
        self.0.get() as usize - 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeType {
    Block,
    Inline,
    Document,
}

// ---- 종류

/// 노드 종류. 내장 종류는 상수고, 바깥 종류는 [`ExtKind`] 로 만든다.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeKind(u16);

macro_rules! kinds {
    ($($name:ident = $text:literal,)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        enum Builtin { $($name,)* }
        impl NodeKind {
            $(pub const $name: NodeKind = NodeKind(Builtin::$name as u16);)*
        }
        const BUILTIN_NAMES: &[&str] = &[$($text,)*];
    };
}

kinds! {
    DOCUMENT = "Document",
    TEXT_BLOCK = "TextBlock",
    PARAGRAPH = "Paragraph",
    HEADING = "Heading",
    THEMATIC_BREAK = "ThematicBreak",
    CODE_BLOCK = "CodeBlock",
    FENCED_CODE_BLOCK = "FencedCodeBlock",
    BLOCKQUOTE = "Blockquote",
    LIST = "List",
    LIST_ITEM = "ListItem",
    HTML_BLOCK = "HTMLBlock",
    LINK_REFERENCE_DEFINITION = "LinkReferenceDefinition",
    TEXT = "Text",
    STRING = "String",
    CODE_SPAN = "CodeSpan",
    EMPHASIS = "Emphasis",
    LINK = "Link",
    IMAGE = "Image",
    AUTO_LINK = "AutoLink",
    RAW_HTML = "RawHTML",
    DELIMITER = "Delimiter",
    LINK_LABEL_STATE = "LinkLabelState",
    TABLE = "Table",
    TABLE_HEADER = "TableHeader",
    TABLE_ROW = "TableRow",
    TABLE_CELL = "TableCell",
    STRIKETHROUGH = "Strikethrough",
    TASK_CHECK_BOX = "TaskCheckBox",
    DEFINITION_LIST = "DefinitionList",
    DEFINITION_TERM = "DefinitionTerm",
    DEFINITION_DESCRIPTION = "DefinitionDescription",
    FOOTNOTE_LIST = "FootnoteList",
    FOOTNOTE = "Footnote",
    FOOTNOTE_LINK = "FootnoteLink",
    FOOTNOTE_BACKLINK = "FootnoteBacklink",
}

static EXT_NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

fn ext_names() -> std::sync::MutexGuard<'static, Vec<&'static str>> {
    EXT_NAMES.lock().unwrap_or_else(|e| e.into_inner())
}

impl NodeKind {
    pub fn name(self) -> &'static str {
        let i = usize::from(self.0);
        match BUILTIN_NAMES.get(i) {
            Some(n) => n,
            None => ext_names()[i - BUILTIN_NAMES.len()],
        }
    }

    /// 종류를 열쇠로 하는 표의 자리. 0 부터 촘촘하다.
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

impl std::fmt::Debug for NodeKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// 바깥 크레이트의 노드 종류. `static` 으로 둔다.
///
/// ```
/// use goldmark::ast::ExtKind;
/// static MARK: ExtKind = ExtKind::new("Mark");
/// assert_eq!(MARK.kind().name(), "Mark");
/// ```
pub struct ExtKind {
    name: &'static str,
    kind: OnceLock<NodeKind>,
}

impl ExtKind {
    pub const fn new(name: &'static str) -> Self {
        Self { name, kind: OnceLock::new() }
    }

    /// 처음 부를 때 번호를 받는다. 번호는 실행마다 다를 수 있다.
    pub fn kind(&self) -> NodeKind {
        *self.kind.get_or_init(|| {
            let mut names = ext_names();
            names.push(self.name);
            NodeKind(u16::try_from(BUILTIN_NAMES.len() + names.len() - 1).expect("노드 종류가 너무 많음"))
        })
    }
}

// ---- 자료

/// 속성 값.
#[derive(Clone, Debug, PartialEq)]
pub enum AttrValue {
    Bytes(Vec<u8>),
    Number(f64),
    Bool(bool),
    Null,
    Array(Vec<AttrValue>),
    Attributes(Vec<Attribute>),
}

impl AttrValue {
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(b) => Some(b),
            _ => None,
        }
    }
}

impl From<&str> for AttrValue {
    fn from(v: &str) -> Self {
        Self::Bytes(v.as_bytes().to_vec())
    }
}

impl From<String> for AttrValue {
    fn from(v: String) -> Self {
        Self::Bytes(v.into_bytes())
    }
}

impl From<Vec<u8>> for AttrValue {
    fn from(v: Vec<u8>) -> Self {
        Self::Bytes(v)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attribute {
    pub name: Cow<'static, [u8]>,
    pub value: AttrValue,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Text {
    pub segment: Segment,
    pub soft_line_break: bool,
    pub hard_line_break: bool,
}

#[derive(Clone, Debug)]
pub struct List {
    pub marker: u8,
    pub is_tight: bool,
    pub start: isize,
}

impl List {
    pub fn is_ordered(&self) -> bool {
        matches!(self.marker, b'.' | b')')
    }

    pub fn can_continue(&self, marker: u8, ordered: bool) -> bool {
        marker == self.marker && ordered == self.is_ordered()
    }
}

#[derive(Clone, Debug)]
pub struct HtmlBlock {
    /// CommonMark 의 HTML 블록 종류 1~7.
    pub block_type: u8,
    /// 블록을 닫은 줄. 여는 줄에서 닫혔거나 닫히지 않았으면 없다.
    pub closure_line: Option<Segment>,
}

#[derive(Clone, Debug)]
pub struct LinkReferenceDefinition {
    pub label: Bytes,
    pub destination: Bytes,
    pub title: Option<Bytes>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceLinkType {
    Full,
    Collapsed,
    Shortcut,
}

/// 링크가 참조로 쓰였을 때의 원문.
#[derive(Clone, Debug)]
pub struct ReferenceLink {
    pub link_type: ReferenceLinkType,
    pub value: Vec<u8>,
}

/// 링크와 그림.
#[derive(Clone, Debug, Default)]
pub struct Link {
    pub destination: Bytes,
    pub title: Option<Bytes>,
    pub reference: Option<ReferenceLink>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoLinkType {
    Email,
    Url,
}

#[derive(Clone, Debug)]
pub struct AutoLink {
    pub link_type: AutoLinkType,
    /// `www.` 처럼 스킴이 없는 주소에 붙일 스킴.
    pub protocol: Option<&'static str>,
    pub segment: Segment,
}

impl AutoLink {
    pub fn label<'a>(&self, source: &'a [u8]) -> Cow<'a, [u8]> {
        self.segment.value(source)
    }

    pub fn url<'a>(&self, source: &'a [u8]) -> Cow<'a, [u8]> {
        let label = self.label(source);
        match self.protocol {
            None => label,
            Some(p) => Cow::Owned([p.as_bytes(), b"://", &label].concat()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    Left = 1,
    Right,
    Center,
    None,
}

impl Alignment {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Center => "center",
            Self::None => "none",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DefinitionList {
    pub offset: isize,
    /// 용어가 될 문단. 설명을 열 때 용어로 바뀌고 없어진다.
    pub temporary_paragraph: Option<NodeId>,
}

#[derive(Clone, Debug)]
pub struct Footnote {
    pub reference: Bytes,
    /// 본문에서 부른 차례(1 부터). 부르지 않았으면 -1.
    pub index: isize,
}

/// 각주를 부른 자리와, 각주에서 그 자리로 돌아가는 링크.
#[derive(Clone, Copy, Debug, Default)]
pub struct FootnoteLink {
    pub index: isize,
    pub ref_count: isize,
    pub ref_index: isize,
}

/// 종류마다 다른 자료.
#[derive(Default)]
pub enum NodeData {
    /// 자료가 없는 종류.
    #[default]
    None,
    Heading {
        level: usize,
    },
    List(List),
    ListItem {
        offset: isize,
    },
    /// 여는 줄의 언어 등.
    FencedCodeBlock {
        info: Option<Segment>,
    },
    HtmlBlock(Box<HtmlBlock>),
    LinkReferenceDefinition(Box<LinkReferenceDefinition>),
    Text(Text),
    String {
        value: Vec<u8>,
        /// 값이 이미 HTML 이다.
        code: bool,
    },
    Emphasis {
        level: usize,
    },
    Link(Box<Link>),
    AutoLink(Box<AutoLink>),
    RawHtml(Segments),
    /// 파싱하는 동안만 있다. 값은 [`Context::delimiter`](crate::parser::Context::delimiter) 로 본다.
    Delimiter(usize),
    LinkLabelState {
        segment: Segment,
        is_image: bool,
    },
    Table {
        alignments: Vec<Alignment>,
    },
    TableCell {
        alignment: Alignment,
    },
    TaskCheckBox {
        checked: bool,
    },
    DefinitionList(DefinitionList),
    DefinitionDescription {
        tight: bool,
    },
    FootnoteList {
        count: isize,
    },
    Footnote(Footnote),
    FootnoteLink(FootnoteLink),
    /// 바깥 크레이트의 자료. [`Tree::ext`] 로 꺼낸다.
    Ext(Box<dyn Any>),
}

/// 노드 하나. 트리의 이음은 [`Tree`] 의 메서드로만 바꾼다.
pub struct Node {
    kind: NodeKind,
    node_type: NodeType,
    first_child: Option<NodeId>,
    last_child: Option<NodeId>,
    parent: Option<NodeId>,
    next: Option<NodeId>,
    prev: Option<NodeId>,
    child_count: isize,
    pos: Option<isize>,
    attributes: Option<Vec<Attribute>>,
    /// 블록이 가진 줄. 인라인 노드에서는 비어 있다.
    pub lines: Segments,
    /// 블록 앞에 빈 줄이 있었는지.
    pub blank_previous_lines: bool,
    /// 블록이면 안의 글을 인라인으로 파싱하지 않고, 글이면 `\` 와 엔티티를 풀지 않는다.
    pub raw: bool,
    pub data: NodeData,
}

impl Node {
    pub fn kind(&self) -> NodeKind {
        self.kind
    }

    pub fn node_type(&self) -> NodeType {
        self.node_type
    }

    /// 속성. 한 번도 단 적이 없으면 `None` 이다(렌더러가 이것으로 여는 태그의 꼴을 가른다).
    pub fn attributes(&self) -> Option<&[Attribute]> {
        self.attributes.as_deref()
    }

    pub fn attribute(&self, name: &[u8]) -> Option<&AttrValue> {
        self.attributes.as_ref()?.iter().find(|a| *a.name == *name).map(|a| &a.value)
    }

    /// 속성을 단다. 이름이 이미 있으면 그 자리의 값을 바꾼다.
    pub fn set_attribute(&mut self, name: impl Into<Cow<'static, [u8]>>, value: impl Into<AttrValue>) {
        let (name, value) = (name.into(), value.into());
        let list = self.attributes.get_or_insert_default();
        match list.iter_mut().find(|a| a.name == name) {
            Some(a) => a.value = value,
            None => list.push(Attribute { name, value }),
        }
    }

    pub fn remove_attributes(&mut self) {
        self.attributes = None;
    }

    pub fn text(&self) -> Option<&Text> {
        if let NodeData::Text(t) = &self.data { Some(t) } else { None }
    }

    pub fn text_mut(&mut self) -> Option<&mut Text> {
        if let NodeData::Text(t) = &mut self.data { Some(t) } else { None }
    }

    /// 링크·그림의 자료.
    pub fn link(&self) -> Option<&Link> {
        if let NodeData::Link(l) = &self.data { Some(l) } else { None }
    }

    pub fn link_mut(&mut self) -> Option<&mut Link> {
        if let NodeData::Link(l) = &mut self.data { Some(l) } else { None }
    }

    pub fn list(&self) -> Option<&List> {
        if let NodeData::List(l) = &self.data { Some(l) } else { None }
    }

    /// 바깥 크레이트의 자료. 타입이 다르면 `None`.
    pub fn ext<T: 'static>(&self) -> Option<&T> {
        if let NodeData::Ext(e) = &self.data { e.downcast_ref() } else { None }
    }

    pub fn ext_mut<T: 'static>(&mut self) -> Option<&mut T> {
        if let NodeData::Ext(e) = &mut self.data { e.downcast_mut() } else { None }
    }
}

/// 노드 아레나.
#[derive(Default)]
pub struct Tree {
    nodes: Vec<Node>,
    /// 문서에 딸린 값(`Document.Meta`).
    pub meta: Store,
}

impl Index<NodeId> for Tree {
    type Output = Node;
    fn index(&self, id: NodeId) -> &Node {
        &self.nodes[id.at()]
    }
}

impl IndexMut<NodeId> for Tree {
    fn index_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.at()]
    }
}

impl Tree {
    pub fn new() -> Self {
        Self::default()
    }

    /// 만든 노드의 수(떼어 낸 것도).
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    // ---- 만들기

    fn push(&mut self, kind: NodeKind, node_type: NodeType, raw: bool, data: NodeData) -> NodeId {
        self.nodes.push(Node {
            kind,
            node_type,
            first_child: None,
            last_child: None,
            parent: None,
            next: None,
            prev: None,
            child_count: 0,
            pos: None,
            attributes: None,
            lines: Segments::new(),
            blank_previous_lines: false,
            raw,
            data,
        });
        let n = u32::try_from(self.nodes.len()).ok().and_then(std::num::NonZeroU32::new);
        NodeId(n.expect("노드가 너무 많음"))
    }

    /// 내장 블록. 안을 인라인으로 파싱하지 않는 종류(코드·HTML·참조 정의)는 `raw` 다.
    pub fn new_block(&mut self, kind: NodeKind, data: NodeData) -> NodeId {
        let raw = matches!(
            kind,
            NodeKind::CODE_BLOCK | NodeKind::FENCED_CODE_BLOCK | NodeKind::HTML_BLOCK | NodeKind::LINK_REFERENCE_DEFINITION
        );
        self.push(kind, NodeType::Block, raw, data)
    }

    /// 내장 인라인.
    pub fn new_inline(&mut self, kind: NodeKind, data: NodeData) -> NodeId {
        self.push(kind, NodeType::Inline, false, data)
    }

    /// 바깥 크레이트의 노드. 자료가 없으면 `()` 를 준다.
    pub fn new_ext<T: Any>(&mut self, kind: &ExtKind, node_type: NodeType, raw: bool, data: T) -> NodeId {
        self.push(kind.kind(), node_type, raw, NodeData::Ext(Box::new(data)))
    }

    pub fn new_document(&mut self) -> NodeId {
        self.push(NodeKind::DOCUMENT, NodeType::Document, false, NodeData::None)
    }

    pub fn new_text(&mut self, segment: Segment) -> NodeId {
        self.new_inline(NodeKind::TEXT, NodeData::Text(Text { segment, ..Text::default() }))
    }

    /// `\` 와 엔티티를 풀지 않는 글.
    pub fn new_raw_text(&mut self, segment: Segment) -> NodeId {
        let n = self.new_text(segment);
        self[n].raw = true;
        n
    }

    /// 원문에 없는 글.
    pub fn new_string(&mut self, value: impl Into<Vec<u8>>) -> NodeId {
        self.new_inline(NodeKind::STRING, NodeData::String { value: value.into(), code: false })
    }

    // ---- 읽기

    pub fn kind(&self, n: NodeId) -> NodeKind {
        self[n].kind
    }

    pub fn is(&self, n: Option<NodeId>, kind: NodeKind) -> bool {
        n.is_some_and(|n| self.kind(n) == kind)
    }

    pub fn parent(&self, n: NodeId) -> Option<NodeId> {
        self[n].parent
    }

    pub fn first_child(&self, n: NodeId) -> Option<NodeId> {
        self[n].first_child
    }

    pub fn last_child(&self, n: NodeId) -> Option<NodeId> {
        self[n].last_child
    }

    pub fn next_sibling(&self, n: NodeId) -> Option<NodeId> {
        self[n].next
    }

    pub fn previous_sibling(&self, n: NodeId) -> Option<NodeId> {
        self[n].prev
    }

    pub fn has_children(&self, n: NodeId) -> bool {
        self[n].first_child.is_some()
    }

    /// 자식 수. [`Tree::insert_before`] 에 적은 버그 때문에 실제보다 클 수 있다.
    pub fn child_count(&self, n: NodeId) -> isize {
        self[n].child_count
    }

    /// 자식들. 도는 동안 트리를 고치려면 [`Tree::next_sibling`] 으로 직접 돈다.
    pub fn children(&self, n: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        std::iter::successors(self[n].first_child, |&c| self[c].next)
    }

    /// 원문에서의 자리. 없으면 -1.
    pub fn pos(&self, n: NodeId) -> isize {
        let mut node = &self[n];
        loop {
            match node.kind {
                NodeKind::DOCUMENT => return 0,
                NodeKind::STRING => return -1,
                NodeKind::TEXT => return node.text().map_or(-1, |t| t.segment.start),
                NodeKind::TEXT_BLOCK | NodeKind::PARAGRAPH | NodeKind::LINK_REFERENCE_DEFINITION | NodeKind::DEFINITION_TERM => {
                    return node.lines.first().map_or(-1, |l| l.start);
                }
                NodeKind::DEFINITION_LIST => match node.first_child {
                    Some(c) => node = &self[c],
                    None => return -1,
                },
                _ => return node.pos.unwrap_or(-1),
            }
        }
    }

    /// 자리를 적는다. 줄이나 구간에서 자리를 얻는 종류([`Tree::pos`])에는 효과가 없다.
    pub fn set_pos(&mut self, n: NodeId, v: isize) {
        self[n].pos = Some(v);
    }

    pub fn ext<T: 'static>(&self, n: NodeId) -> Option<&T> {
        self[n].ext()
    }

    pub fn ext_mut<T: 'static>(&mut self, n: NodeId) -> Option<&mut T> {
        self[n].ext_mut()
    }

    /// 노드가 가진 글(`Node.Text`). 링크 주소나 표시 글자는 들지 않는다.
    pub fn text(&self, n: NodeId, source: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut w = Walk::new(n);
        let mut status = WalkStatus::Continue;
        while let Some((c, entering)) = w.next(self, status) {
            status = WalkStatus::Continue;
            let node = &self[c];
            if entering {
                status = WalkStatus::SkipChildren;
                match &node.data {
                    NodeData::Text(t) => out.extend_from_slice(&t.segment.value(source)),
                    NodeData::String { value, .. } => out.extend_from_slice(value),
                    NodeData::AutoLink(a) => out.extend_from_slice(&a.label(source)),
                    NodeData::RawHtml(s) => out.extend(lines_value(s, source)),
                    NodeData::HtmlBlock(h) => {
                        out.extend(lines_value(&node.lines, source));
                        if let Some(l) = h.closure_line {
                            out.extend_from_slice(&l.value(source));
                        }
                    }
                    _ if matches!(
                        node.kind,
                        NodeKind::TEXT_BLOCK | NodeKind::PARAGRAPH | NodeKind::CODE_BLOCK | NodeKind::FENCED_CODE_BLOCK
                    ) =>
                    {
                        out.extend(lines_value(&node.lines, source));
                    }
                    _ => status = WalkStatus::Continue,
                }
            } else if c != n && node.text().is_some_and(|t| t.soft_line_break) {
                out.push(b'\n');
            }
        }
        out
    }

    /// 코드 블록의 언어(여는 줄의 첫 낱말). 여는 줄에 아무것도 없으면 `None`.
    pub fn language<'a>(&self, n: NodeId, source: &'a [u8]) -> Option<Cow<'a, [u8]>> {
        let NodeData::FencedCodeBlock { info: Some(info) } = &self[n].data else { return None };
        let v = info.value(source);
        let end = v.iter().position(|&c| c == b' ').unwrap_or(v.len());
        Some(match v {
            Cow::Borrowed(b) => Cow::Borrowed(&b[..end]),
            Cow::Owned(mut o) => {
                o.truncate(end);
                Cow::Owned(o)
            }
        })
    }

    // ---- 고치기

    /// 자식을 뗀다. `child` 가 `parent` 의 자식이 아니면 아무것도 하지 않는다.
    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) {
        if self[child].parent != Some(parent) {
            return;
        }
        let (prev, next) = (self[child].prev, self[child].next);
        match prev {
            Some(p) => self[p].next = next,
            None => self[parent].first_child = next,
        }
        match next {
            Some(x) => self[x].prev = prev,
            None => self[parent].last_child = prev,
        }
        self[parent].child_count -= 1;
        self.isolate(child);
    }

    fn isolate(&mut self, n: NodeId) {
        let n = &mut self[n];
        n.parent = None;
        n.prev = None;
        n.next = None;
    }

    /// 부모에서 뗀다. 부모가 없으면 아무것도 하지 않는다.
    pub fn detach(&mut self, n: NodeId) {
        if let Some(p) = self[n].parent {
            self.remove_child(p, n);
        }
    }

    pub fn remove_children(&mut self, parent: NodeId) {
        let mut c = self[parent].first_child;
        while let Some(n) = c {
            c = self[n].next;
            self.isolate(n);
        }
        let p = &mut self[parent];
        p.first_child = None;
        p.last_child = None;
        p.child_count = 0;
    }

    /// 맨 뒤 자식으로 단다. 다른 부모에 있으면 먼저 뗀다(아래 삽입들도 같다).
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        self.detach(child);
        match self[parent].last_child {
            None => self[parent].first_child = Some(child),
            Some(last) => {
                self[last].next = Some(child);
                self[child].prev = Some(last);
            }
        }
        self[child].parent = Some(parent);
        self[parent].last_child = Some(child);
        self[parent].child_count += 1;
    }

    /// `before` 앞에 넣는다. `before` 가 없으면 맨 뒤에 단다. `before` 가 `parent` 의 자식이 아니면 넣지 않는다.
    ///
    /// 원본의 버그를 그대로 둔다: 맨 뒤에 달 때와 넣지 못했을 때도 자식 수를 하나 더 센다.
    pub fn insert_before(&mut self, parent: NodeId, before: Option<NodeId>, child: NodeId) {
        self[parent].child_count += 1;
        let Some(before) = before else {
            self.append_child(parent, child);
            return;
        };
        self.detach(child);
        if self[before].parent != Some(parent) {
            return;
        }
        let prev = self[before].prev;
        match prev {
            Some(p) => self[p].next = Some(child),
            None => self[parent].first_child = Some(child),
        }
        self[child].prev = prev;
        self[child].next = Some(before);
        self[before].prev = Some(child);
        self[child].parent = Some(parent);
    }

    /// `after` 뒤에 넣는다.
    pub fn insert_after(&mut self, parent: NodeId, after: NodeId, child: NodeId) {
        let next = self[after].next;
        self.insert_before(parent, next, child);
    }

    /// `old` 자리에 `new` 를 넣는다.
    pub fn replace_child(&mut self, parent: NodeId, old: NodeId, new: NodeId) {
        self.insert_before(parent, Some(old), new);
        self.remove_child(parent, old);
    }

    /// `from` 의 자식을 모두 `to` 의 맨 뒤로 옮긴다.
    pub fn move_children(&mut self, from: NodeId, to: NodeId) {
        while let Some(c) = self[from].first_child {
            self.append_child(to, c);
        }
    }

    /// 자식을 정렬한다. `less(a, b)` 는 `a` 가 `b` 보다 앞이면 참이다. 앞뒤가 없는 둘은 차례가 뒤집힌다(원본과 같다).
    pub fn sort_children(&mut self, parent: NodeId, less: impl Fn(&Tree, NodeId, NodeId) -> bool) {
        let mut sorted: Option<NodeId> = None;
        let mut tail: Option<NodeId> = None;
        let mut current = self[parent].first_child;
        while let Some(cur) = current {
            current = self[cur].next;
            // 이미 차례대로면 앞에서부터 훑지 않고 끝에 붙인다
            if let Some(t) = tail.filter(|&t| less(self, t, cur)) {
                self[t].next = Some(cur);
                self[cur].prev = Some(t);
                self[cur].next = None;
                tail = Some(cur);
                continue;
            }
            tail = tail.or(Some(cur));
            match sorted {
                Some(head) if less(self, head, cur) => {
                    let mut c = head;
                    while let Some(n) = self[c].next.filter(|&n| less(self, n, cur)) {
                        c = n;
                    }
                    let next = self[c].next;
                    self[cur].next = next;
                    self[cur].prev = Some(c);
                    if let Some(n) = next {
                        self[n].prev = Some(cur);
                    }
                    self[c].next = Some(cur);
                }
                _ => {
                    self[cur].next = sorted;
                    self[cur].prev = None;
                    if let Some(h) = sorted {
                        self[h].prev = Some(cur);
                    }
                    sorted = Some(cur);
                }
            }
        }
        self[parent].first_child = sorted;
        if let Some(last) = self.children(parent).last() {
            self[parent].last_child = Some(last);
        }
    }

    /// 앞 글에 이어지면 그 글을 늘리고, 아니면 글을 새로 단다.
    pub fn merge_or_append_text(&mut self, parent: NodeId, s: Segment) {
        let last = self[parent].last_child;
        if !self.extend_text(last, s) {
            let t = self.new_text(s);
            self.append_child(parent, t);
        }
    }

    /// `n` 을 글로 바꾼다. 앞 글에 이어지면 그 글을 늘리고 `n` 은 뺀다.
    pub fn merge_or_replace_text(&mut self, parent: NodeId, n: NodeId, s: Segment) {
        let prev = self[n].prev;
        if self.extend_text(prev, s) {
            self.remove_child(parent, n);
        } else {
            let t = self.new_text(s);
            self.replace_child(parent, n, t);
        }
    }

    fn extend_text(&mut self, n: Option<NodeId>, s: Segment) -> bool {
        match n.and_then(|n| self[n].text_mut()) {
            Some(t) if t.segment.stop == s.start && !t.soft_line_break => {
                t.segment = t.segment.with_stop(s.stop);
                true
            }
            _ => false,
        }
    }

    // ---- 걷기

    /// 깊이 우선으로 걷는다. 노드마다 들어갈 때(`true`)와 나올 때(`false`) 부른다. 스택은 힙에 둔다.
    ///
    /// 걷는 동안 트리를 고쳐도 된다. 다음 형제는 노드에서 나온 뒤에 읽으므로, 지금 노드를 떼면 그 뒤 형제로 가지 않는다.
    pub fn walk<E>(&mut self, n: NodeId, mut f: impl FnMut(&mut Tree, NodeId, bool) -> Result<WalkStatus, E>) -> Result<(), E> {
        let mut w = Walk::new(n);
        let mut status = WalkStatus::Continue;
        while let Some((c, entering)) = w.next(self, status) {
            status = f(self, c, entering)?;
        }
        Ok(())
    }
}

/// 걷는 함수가 돌려주는 것.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalkStatus {
    Stop,
    SkipChildren,
    Continue,
}

enum Step {
    Start,
    Entered,
    Left,
    Done,
}

/// 트리를 걷는 자리. 트리를 빌리지 않아 걸음 사이에 고칠 수 있다.
pub struct Walk {
    stack: Vec<NodeId>,
    current: NodeId,
    step: Step,
}

impl Walk {
    pub fn new(root: NodeId) -> Self {
        Self { stack: Vec::new(), current: root, step: Step::Start }
    }

    /// 다음 걸음 (노드, 들어가는지). `last` 는 앞 걸음의 결과고 첫 걸음에서는 보지 않는다.
    pub fn next(&mut self, tree: &Tree, last: WalkStatus) -> Option<(NodeId, bool)> {
        match self.step {
            Step::Done => return None,
            Step::Start => {
                self.step = Step::Entered;
                return Some((self.current, true));
            }
            _ if last == WalkStatus::Stop => {
                self.step = Step::Done;
                return None;
            }
            Step::Entered => {
                if last != WalkStatus::SkipChildren
                    && let Some(c) = tree.first_child(self.current)
                {
                    self.stack.push(self.current);
                    self.current = c;
                    return Some((c, true));
                }
            }
            Step::Left => {
                let Some(parent) = self.stack.pop() else {
                    self.step = Step::Done;
                    return None;
                };
                if let Some(n) = tree.next_sibling(self.current) {
                    self.stack.push(parent);
                    self.current = n;
                    self.step = Step::Entered;
                    return Some((n, true));
                }
                self.current = parent;
            }
        }
        self.step = Step::Left;
        Some((self.current, false))
    }
}
