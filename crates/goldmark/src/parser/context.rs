//! 문서 하나를 파싱하는 동안의 상태(`parser.Context`).

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::{Delimiter, HeadingConfig, delimiter};
use crate::ast::{Bytes, NodeData, NodeId, NodeKind, Tree};
use crate::store::Store;
use crate::util;

/// 링크 참조 정의.
#[derive(Clone, Debug)]
pub struct Reference {
    pub label: Bytes,
    pub destination: Bytes,
    pub title: Option<Bytes>,
}

/// 참조 정의를 적고 찾는 곳. [`Context::references`] 를 갈아 끼우면 찾는 규칙을 바꿀 수 있다.
///
/// `key` 는 [`util::to_link_reference`] 로 고른 이름이다.
pub trait References {
    fn add(&self, key: Vec<u8>, reference: Reference, cx: &mut Context);
    fn find(&self, key: &[u8], cx: &mut Context) -> Option<Reference>;
}

/// 이름마다 처음 적은 정의를 쓴다.
#[derive(Default)]
pub struct DefaultReferences(RefCell<HashMap<Vec<u8>, Reference>>);

impl References for DefaultReferences {
    fn add(&self, key: Vec<u8>, reference: Reference, _cx: &mut Context) {
        self.0.borrow_mut().entry(key).or_insert(reference);
    }

    fn find(&self, key: &[u8], _cx: &mut Context) -> Option<Reference> {
        self.0.borrow().get(key).cloned()
    }
}

/// 요소의 id 를 짓는다.
pub trait Ids {
    fn generate(&mut self, value: &[u8], kind: NodeKind) -> Vec<u8>;
    /// 이미 쓴 id 를 적는다.
    fn put(&mut self, value: &[u8]);
}

/// ASCII 영숫자와 공백·`-`·`_`(모두 `-` 로)만 남기고, 겹치면 `-1`·`-2`… 를 붙인다.
#[derive(Default)]
pub struct DefaultIds(HashSet<Vec<u8>>);

impl Ids for DefaultIds {
    fn generate(&mut self, value: &[u8], kind: NodeKind) -> Vec<u8> {
        let value = util::trim_space(value);
        let mut id = Vec::new();
        let mut i = 0;
        while i < value.len() {
            let c = value[i];
            let n = util::utf8_len(c);
            i += n;
            if n != 1 {
                continue;
            }
            if util::is_alpha_numeric(c) {
                id.push(c.to_ascii_lowercase());
            } else if util::is_space(c) || matches!(c, b'-' | b'_') {
                id.push(b'-');
            }
        }
        if id.is_empty() {
            id.extend_from_slice(if kind == NodeKind::HEADING { b"heading" } else { b"id" });
        }
        if self.0.insert(id.clone()) {
            return id;
        }
        let mut i = 1;
        loop {
            let next = [&id[..], format!("-{i}").as_bytes()].concat();
            if self.0.insert(next.clone()) {
                return next;
            }
            i += 1;
        }
    }

    fn put(&mut self, value: &[u8]) {
        self.0.insert(value.to_vec());
    }
}

/// 열려 있는 블록.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub node: NodeId,
    pub(crate) parser: usize,
}

/// 확장이 [`Context::abort`] 로 멈춘 파싱. 준 값이 들어 있다.
pub struct Aborted(pub Box<dyn Any>);

impl std::fmt::Debug for Aborted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Aborted")
    }
}

impl std::fmt::Display for Aborted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("확장이 파싱을 멈춤")
    }
}

impl std::error::Error for Aborted {}

pub(crate) struct FenceData {
    pub char: u8,
    pub indent: isize,
    pub length: usize,
    pub node: NodeId,
}

pub(crate) struct EscapedPipeCell {
    pub cell: NodeId,
    /// 원문에서 `\` 의 자리.
    pub pos: Vec<isize>,
    pub transformed: bool,
}

/// 내장 파서들의 상태.
#[derive(Default)]
pub(crate) struct Builtin {
    pub temporary_paragraph: Option<NodeId>,
    pub skip_list: bool,
    pub empty_item_with_blank_lines: bool,
    pub fence: Option<FenceData>,
    pub link_labels: Vec<NodeId>,
    pub link_bottoms: Vec<delimiter::Bottom>,
    pub escaped_pipes: Vec<EscapedPipeCell>,
    pub footnote_list: Option<NodeId>,
    /// 이름마다 `footnote_list` 의 첫 정의. 참조마다 목록을 훑지 않게 한다.
    pub footnotes: HashMap<Bytes, NodeId>,
    pub footnote_links: Vec<NodeId>,
}

/// 문서 하나의 상태. 트리도 여기 있다. 문서마다 새로 만든다.
pub struct Context {
    pub tree: Tree,
    /// 확장의 상태.
    pub store: Store,
    pub ids: Box<dyn Ids>,
    pub references: Rc<dyn References>,
    /// 지금 줄에서 공백이 아닌 첫 바이트의 자리. 빈 줄이면 `None`. [`super::BlockParser::open`] 안에서만 맞다.
    pub block_offset: Option<usize>,
    /// 지금 줄의 들여쓰기 너비. 빈 줄이면 -1. [`super::BlockParser::open`] 안에서만 맞다.
    pub block_indent: isize,
    pub heading: HeadingConfig,
    pub(crate) builtin: Builtin,
    pub(crate) opened_blocks: Vec<Block>,
    /// 구분자 목록. 짝을 찾을 때 되풀이해 훑으므로 노드 밖에 잇따라 둔다. 목록이 비면 다음에 넣을 때 비운다.
    pub(super) delimiters: Vec<Slot>,
    pub(super) first_delimiter: Option<usize>,
    pub(super) last_delimiter: Option<usize>,
    aborted: Option<Box<dyn Any>>,
}

/// `delimiters` 의 칸. 이웃은 칸의 자리로 가리킨다.
pub(super) struct Slot {
    pub delimiter: Delimiter,
    pub node: NodeId,
    pub previous: Option<usize>,
    pub next: Option<usize>,
    listed: bool,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            tree: Tree::new(),
            store: Store::default(),
            ids: Box::new(DefaultIds::default()),
            references: Rc::new(DefaultReferences::default()),
            block_offset: None,
            block_indent: -1,
            heading: HeadingConfig::default(),
            builtin: Builtin::default(),
            opened_blocks: Vec::new(),
            delimiters: Vec::new(),
            first_delimiter: None,
            last_delimiter: None,
            aborted: None,
        }
    }
}

impl Context {
    pub fn new() -> Self {
        Self::default()
    }

    // ---- 멈추기

    /// 파싱을 멈춘다. 파서가 이 호출에서 돌아오면 [`super::Parser::parse`] 가 `v` 를 담은 오류를 낸다.
    pub fn abort(&mut self, v: impl Any) {
        self.aborted.get_or_insert_with(|| Box::new(v));
    }

    pub fn is_aborted(&self) -> bool {
        self.aborted.is_some()
    }

    pub(super) fn check(&mut self) -> Result<(), Aborted> {
        self.aborted.take().map_or(Ok(()), |v| Err(Aborted(v)))
    }

    // ---- 열린 블록

    /// 열려 있는 블록. 바깥쪽이 먼저다.
    pub fn opened_blocks(&self) -> &[Block] {
        &self.opened_blocks
    }

    pub fn last_opened_block(&self) -> Option<Block> {
        self.opened_blocks.last().copied()
    }

    // ---- 참조

    /// 참조 정의를 적는다.
    pub fn add_reference(&mut self, reference: Reference) {
        let references = self.references.clone();
        references.add(util::to_link_reference(&reference.label), reference, self);
    }

    /// 이름의 정의를 찾는다. 이름은 고르지 않은 원문이다.
    pub fn find_reference(&mut self, label: &[u8]) -> Option<Reference> {
        let references = self.references.clone();
        references.find(&util::to_link_reference(label), self)
    }

    /// 닫히지 않은 `[` 가 앞에 있는지.
    pub fn is_in_link_label(&self) -> bool {
        !self.builtin.link_labels.is_empty()
    }

    // ---- 구분자

    pub fn first_delimiter(&self) -> Option<NodeId> {
        self.first_delimiter.map(|i| self.delimiters[i].node)
    }

    pub fn last_delimiter(&self) -> Option<NodeId> {
        self.last_delimiter.map(|i| self.delimiters[i].node)
    }

    /// 목록에 있는 구분자의 자리.
    pub(super) fn delimiter_index(&self, n: NodeId) -> Option<usize> {
        let NodeData::Delimiter(i) = self.tree[n].data else { return None };
        self.delimiters.get(i).filter(|s| s.node == n && s.listed).map(|_| i)
    }

    /// 목록에 있는 구분자. 구분자가 아니거나 목록에서 빠졌으면 `None`.
    pub fn delimiter(&self, n: NodeId) -> Option<&Delimiter> {
        self.delimiter_index(n).map(|i| &self.delimiters[i].delimiter)
    }

    /// 구분자 노드를 만들어 목록 뒤에 넣는다. 인라인 파서는 이 노드를 돌려준다.
    pub fn push_delimiter(&mut self, delimiter: Delimiter) -> NodeId {
        if self.last_delimiter.is_none() {
            self.delimiters.clear(); // 모두 빠진 것이다
        }
        let i = self.delimiters.len();
        let node = self.tree.new_inline(NodeKind::DELIMITER, NodeData::Delimiter(i));
        self.delimiters.push(Slot { delimiter, node, previous: self.last_delimiter, next: None, listed: true });
        match self.last_delimiter {
            Some(l) => self.delimiters[l].next = Some(i),
            None => self.first_delimiter = Some(i),
        }
        self.last_delimiter = Some(i);
        node
    }

    /// 구분자를 목록에서 뺀다. 남은 글자가 있으면 글로 바꾸고, 없으면 트리에서도 뗀다. 목록에 없으면 아무것도 하지 않는다.
    pub fn remove_delimiter(&mut self, n: NodeId) {
        let Some(i) = self.delimiter_index(n) else { return };
        let s = &mut self.delimiters[i];
        s.listed = false;
        let (previous, next, segment, length) = (s.previous, s.next, s.delimiter.segment, s.delimiter.length);
        match previous {
            Some(p) => self.delimiters[p].next = next,
            None => self.first_delimiter = next,
        }
        match next {
            Some(x) => self.delimiters[x].previous = previous,
            None => self.last_delimiter = previous,
        }
        let Some(parent) = self.tree.parent(n) else { return };
        if length != 0 {
            self.tree.merge_or_replace_text(parent, n, segment);
        } else {
            self.tree.remove_child(parent, n);
        }
    }

    /// 마지막 구분자부터 앞 형제로 `bottom` 앞까지 가며 구분자를 뺀다.
    pub(super) fn clear_delimiters(&mut self, bottom: Option<NodeId>) {
        let mut c = self.last_delimiter();
        while let Some(n) = c.filter(|_| c != bottom) {
            c = self.tree.previous_sibling(n);
            self.remove_delimiter(n);
        }
    }
}
