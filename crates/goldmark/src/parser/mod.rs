//! 파서. goldmark `parser/parser.go` 를 옮겼다.
//!
//! 블록을 줄 단위로 먼저 파싱하고, 블록마다 가진 줄을 인라인으로 파싱한 뒤, 트리 변환기를 돌린다.

mod attribute;
mod auto_link;
mod blockquote;
mod code_block;
mod code_span;
mod context;
mod delimiter;
mod emphasis;
mod fenced_code_block;
mod heading;
mod html_block;
mod link;
mod link_ref;
mod list;
mod paragraph;
mod raw_html;
mod thematic_break;

pub use attribute::parse_attributes;
pub use auto_link::AutoLinkParser;
pub use blockquote::BlockquoteParser;
pub use code_block::CodeBlockParser;
pub use code_span::CodeSpanParser;
pub use context::{Aborted, Block, Context, DefaultIds, DefaultReferences, Ids, Reference, References};
pub use delimiter::{Bottom, Delimiter, DelimiterProcessor, process_delimiters, scan_delimiter};
pub use emphasis::EmphasisParser;
pub use fenced_code_block::FencedCodeBlockParser;
pub use heading::{AtxHeadingParser, HeadingConfig, SetextHeadingParser};
pub use html_block::HtmlBlockParser;
pub use link::LinkParser;
pub use link_ref::LinkReferenceTransformer;
pub use list::{ListItemParser, ListParser};
pub use paragraph::ParagraphParser;
pub use raw_html::RawHtmlParser;
pub use thematic_break::ThematicBreakParser;

pub(crate) use context::{EscapedPipeCell, FenceData};
pub(crate) use list::paragraph_to_text_block;

use crate::ast::{NodeId, NodeKind};
use crate::text::{BlockReader, Reader, SourceReader};
use crate::util;

/// 블록 파서가 돌려주는 상태. `|` 로 잇는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State(u8);

impl State {
    /// 블록이 이어진다.
    pub const CONTINUE: State = State(1);
    /// 블록이 끝났다.
    pub const CLOSE: State = State(2);
    /// 안에 블록을 더 열 수 있다.
    pub const HAS_CHILDREN: State = State(4);
    pub const NO_CHILDREN: State = State(8);
    /// 바로 앞 블록이 문단이어야 한다. 그 문단이 변환기로 바뀌면 연 것을 버리고 다시 고른다.
    pub const REQUIRE_PARAGRAPH: State = State(16);

    pub fn has(self, s: State) -> bool {
        self.0 & s.0 != 0
    }
}

impl std::ops::BitOr for State {
    type Output = State;
    fn bitor(self, o: State) -> State {
        State(self.0 | o.0)
    }
}

/// 블록 파서. 상태는 [`Context::store`] 나 자기 안(`RefCell`)에 둔다.
pub trait BlockParser {
    /// 등록한 파서를 찾아 감쌀 때 쓰는 이름([`Config::wrap_block_parser`]). 겹치지 않게 짓는다.
    fn name(&self) -> &'static str;
    /// 줄의 첫 글자로 거른다. `None` 이면 어느 줄에서나 부른다.
    fn trigger(&self) -> Option<&[u8]>;
    /// 블록을 연다. 열지 않으면 리더를 움직이지 않고 `None` 을 낸다.
    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, State)>;
    /// 다음 줄에서 이어지는지 본다.
    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> State;
    /// 블록이 끝났을 때 부른다.
    fn close(&self, _node: NodeId, _reader: &mut SourceReader<'_>, _cx: &mut Context) {}
    /// 문단을 끊고 열 수 있는지.
    fn can_interrupt_paragraph(&self) -> bool;
    /// 너비 4 이상 들어간 줄에서도 열 수 있는지.
    fn can_accept_indented_line(&self) -> bool {
        false
    }
}

/// 인라인 파서.
pub trait InlineParser {
    fn name(&self) -> &'static str;
    /// 부를 바이트. ASCII 문장부호만 된다. 공백(` `)은 공백과 줄 머리의 문장부호 아닌 글자에서 부른다.
    fn trigger(&self) -> &[u8];
    /// 노드를 내면 부모에 단다. `None` 이면 리더의 자리는 파서를 부르기 전으로 되돌아간다.
    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId>;
    /// 블록의 인라인을 다 읽은 뒤 부른다.
    fn close_block(&self, _parent: NodeId, _block: &mut BlockReader<'_>, _cx: &mut Context) {}
}

/// 문단이 닫힐 때 문단을 다른 블록으로 바꾼다. 문단을 트리에서 떼면 뒤의 변환기는 부르지 않는다.
pub trait ParagraphTransformer {
    fn name(&self) -> &'static str;
    fn transform(&self, paragraph: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context);
}

/// 다 읽은 트리를 고친다.
pub trait AstTransformer {
    fn name(&self) -> &'static str;
    fn transform(&self, document: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context);
}

/// 우선순위가 있는 값. 작은 수가 먼저다. 같으면 등록한 차례다.
pub struct Prioritized<T: ?Sized> {
    pub priority: i32,
    pub value: Box<T>,
}

impl<T: ?Sized> Prioritized<T> {
    pub fn new(value: Box<T>, priority: i32) -> Self {
        Self { priority, value }
    }
}

/// 파서 구성. 확장이 여기에 파서·변환기를 더한다.
pub struct Config {
    pub block_parsers: Vec<Prioritized<dyn BlockParser>>,
    pub inline_parsers: Vec<Prioritized<dyn InlineParser>>,
    pub paragraph_transformers: Vec<Prioritized<dyn ParagraphTransformer>>,
    pub ast_transformers: Vec<Prioritized<dyn AstTransformer>>,
    pub heading: HeadingConfig,
}

impl Default for Config {
    /// CommonMark 파서들.
    fn default() -> Self {
        let mut c = Self::empty();
        c.add_block_parser(SetextHeadingParser, 100);
        c.add_block_parser(ThematicBreakParser, 200);
        c.add_block_parser(ListParser, 300);
        c.add_block_parser(ListItemParser, 400);
        c.add_block_parser(CodeBlockParser, 500);
        c.add_block_parser(AtxHeadingParser, 600);
        c.add_block_parser(FencedCodeBlockParser, 700);
        c.add_block_parser(BlockquoteParser, 800);
        c.add_block_parser(HtmlBlockParser, 900);
        c.add_block_parser(ParagraphParser, 1000);
        c.add_inline_parser(CodeSpanParser, 100);
        c.add_inline_parser(LinkParser, 200);
        c.add_inline_parser(AutoLinkParser, 300);
        c.add_inline_parser(RawHtmlParser, 400);
        c.add_inline_parser(EmphasisParser, 500);
        c.add_paragraph_transformer(LinkReferenceTransformer, 100);
        c
    }
}

fn wrap<T: ?Sized>(
    list: &mut [Prioritized<T>],
    is: impl Fn(&T) -> bool,
    f: impl FnOnce(Box<T>) -> Box<T>,
    placeholder: impl FnOnce() -> Box<T>,
) -> bool {
    let Some(p) = list.iter_mut().find(|p| is(&p.value)) else { return false };
    let inner = std::mem::replace(&mut p.value, placeholder());
    p.value = f(inner);
    true
}

impl Config {
    /// 파서가 하나도 없는 구성.
    pub fn empty() -> Self {
        Self {
            block_parsers: Vec::new(),
            inline_parsers: Vec::new(),
            paragraph_transformers: Vec::new(),
            ast_transformers: Vec::new(),
            heading: HeadingConfig::default(),
        }
    }

    pub fn add_block_parser(&mut self, p: impl BlockParser + 'static, priority: i32) {
        self.block_parsers.push(Prioritized::new(Box::new(p), priority));
    }

    pub fn add_inline_parser(&mut self, p: impl InlineParser + 'static, priority: i32) {
        self.inline_parsers.push(Prioritized::new(Box::new(p), priority));
    }

    pub fn add_paragraph_transformer(&mut self, t: impl ParagraphTransformer + 'static, priority: i32) {
        self.paragraph_transformers.push(Prioritized::new(Box::new(t), priority));
    }

    pub fn add_ast_transformer(&mut self, t: impl AstTransformer + 'static, priority: i32) {
        self.ast_transformers.push(Prioritized::new(Box::new(t), priority));
    }

    /// 이름이 `name` 인 블록 파서를 같은 자리에서 감싼다. 없으면 거짓.
    pub fn wrap_block_parser(&mut self, name: &str, f: impl FnOnce(Box<dyn BlockParser>) -> Box<dyn BlockParser>) -> bool {
        wrap(&mut self.block_parsers, |p| p.name() == name, f, || Box::new(ParagraphParser))
    }

    /// 이름이 `name` 인 인라인 파서를 같은 자리에서 감싼다. 없으면 거짓.
    pub fn wrap_inline_parser(&mut self, name: &str, f: impl FnOnce(Box<dyn InlineParser>) -> Box<dyn InlineParser>) -> bool {
        wrap(&mut self.inline_parsers, |p| p.name() == name, f, || Box::new(EmphasisParser))
    }
}

type Triggers = [Option<Vec<usize>>; 256];

/// 조립한 파서. 여러 문서에 다시 쓸 수 있다.
pub struct Parser {
    block_parsers: Vec<Box<dyn BlockParser>>,
    /// 줄 첫 글자마다 부를 블록 파서. 없으면 `free_block_parsers` 다.
    block_triggers: Triggers,
    free_block_parsers: Vec<usize>,
    inline_parsers: Vec<Box<dyn InlineParser>>,
    inline_triggers: Triggers,
    paragraph_transformers: Vec<Box<dyn ParagraphTransformer>>,
    ast_transformers: Vec<Box<dyn AstTransformer>>,
    heading: HeadingConfig,
}

fn sorted<T: ?Sized>(mut v: Vec<Prioritized<T>>) -> Vec<Box<T>> {
    v.sort_by_key(|p| p.priority);
    v.into_iter().map(|p| p.value).collect()
}

enum Opened {
    ParagraphContinuation,
    NewBlocks,
    NoBlocks,
}

struct LineStat {
    line: isize,
    level: usize,
    blank: bool,
}

fn is_blank_line(line: isize, level: usize, stats: &[LineStat]) -> bool {
    if stats.is_empty() {
        return true;
    }
    let Some(top) = stats.len().checked_sub(level) else { return false };
    for s in stats[..top].iter().rev() {
        if s.line == line && s.level <= level {
            return s.blank;
        } else if s.line < line {
            break;
        }
    }
    false
}

impl Parser {
    pub fn new(config: Config) -> Self {
        let block_parsers = sorted(config.block_parsers);
        let mut block_triggers: Triggers = [const { None }; 256];
        let mut free_block_parsers = Vec::new();
        for (i, p) in block_parsers.iter().enumerate() {
            match p.trigger() {
                None => free_block_parsers.push(i),
                Some(t) => t.iter().for_each(|&c| block_triggers[usize::from(c)].get_or_insert_default().push(i)),
            }
        }
        // 첫 글자가 맞는 것들 뒤에 아무 줄에서나 부르는 것들이 온다. 우선순위로 섞지 않는다(원본과 같다)
        for t in block_triggers.iter_mut().flatten() {
            t.extend_from_slice(&free_block_parsers);
        }
        let inline_parsers = sorted(config.inline_parsers);
        let mut inline_triggers: Triggers = [const { None }; 256];
        for (i, p) in inline_parsers.iter().enumerate() {
            p.trigger().iter().for_each(|&c| inline_triggers[usize::from(c)].get_or_insert_default().push(i));
        }
        Self {
            block_parsers,
            block_triggers,
            free_block_parsers,
            inline_parsers,
            inline_triggers,
            paragraph_transformers: sorted(config.paragraph_transformers),
            ast_transformers: sorted(config.ast_transformers),
            heading: config.heading,
        }
    }

    /// 글을 읽어 `cx.tree` 에 문서를 만든다. 확장이 [`Context::abort`] 를 부르면 그 값을 담은 오류를 낸다.
    pub fn parse(&self, reader: &mut SourceReader<'_>, cx: &mut Context) -> Result<NodeId, Aborted> {
        cx.heading = self.heading;
        let root = cx.tree.new_document();
        self.parse_blocks(root, reader, cx);
        cx.check()?;
        let mut block = BlockReader::new(reader.source(), &[]);
        self.parse_inlines(root, &mut block, cx);
        cx.check()?;
        for t in &self.ast_transformers {
            t.transform(root, reader, cx);
            cx.check()?;
        }
        Ok(root)
    }

    /// 문단 변환기를 돌린다. 문단이 트리에서 빠졌으면 참.
    fn transform_paragraph(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> bool {
        for t in &self.paragraph_transformers {
            t.transform(node, reader, cx);
            if cx.tree.parent(node).is_none() {
                return true;
            }
        }
        false
    }

    /// 열린 블록 `to..=from` 을 안쪽부터 닫는다. `from` 이 `to` 보다 하나 작으면 닫을 것이 없다.
    fn close_blocks(&self, from: isize, to: usize, reader: &mut SourceReader<'_>, cx: &mut Context) {
        let end = (from + 1) as usize;
        for i in (to..end).rev() {
            let Block { node, parser } = cx.opened_blocks[i];
            if cx.tree.kind(node) == NodeKind::PARAGRAPH && cx.tree.parent(node).is_some() {
                self.transform_paragraph(node, reader, cx);
            }
            // 변환기가 뗀 노드는 닫지 않는다
            if cx.tree.parent(node).is_some() {
                self.block_parsers[parser].close(node, reader, cx);
            }
        }
        cx.opened_blocks.drain(to..end);
    }

    fn open_blocks(&self, mut parent: NodeId, blank: bool, reader: &mut SourceReader<'_>, cx: &mut Context) -> Opened {
        let mut opened = false;
        let mut last_block = cx.last_opened_block();
        let mut continuable = last_block.is_some_and(|b| cx.tree.kind(b.node) == NodeKind::PARAGRAPH);
        'retry: loop {
            let (line, _) = reader.peek_line();
            let line = line.unwrap_or_default();
            let (w, pos) = util::indent_width(&line, reader.line_offset());
            if w >= line.len() as isize {
                cx.block_offset = None;
                cx.block_indent = -1;
            } else {
                cx.block_offset = Some(pos);
                cx.block_indent = w;
            }
            if line.is_empty() || line[0] == b'\n' {
                break;
            }
            let parsers =
                line.get(pos).and_then(|&c| self.block_triggers[usize::from(c)].as_ref()).unwrap_or(&self.free_block_parsers);
            for &id in parsers {
                let bp = &self.block_parsers[id];
                if continuable && !opened && !bp.can_interrupt_paragraph() {
                    continue;
                }
                if w > 3 && !bp.can_accept_indented_line() {
                    continue;
                }
                last_block = cx.last_opened_block();
                let (_, block_pos) = reader.position();
                let Some((node, state)) = bp.open(parent, reader, cx) else {
                    if cx.is_aborted() {
                        return Opened::NoBlocks;
                    }
                    continue;
                };
                if cx.is_aborted() {
                    return Opened::NoBlocks;
                }
                cx.tree.set_pos(node, block_pos.start + cx.block_offset.unwrap_or(0) as isize);
                // 앞 문단이 표 등으로 바뀌면 이 파서는 열지 못한 것이다:
                //
                //     0
                //     -:
                //     -
                //
                // 셋째 줄의 - 는 제목 밑줄처럼 보이지만 앞 두 줄이 표라서 빈 목록이다
                if state.has(State::REQUIRE_PARAGRAPH)
                    && let Some(last) = last_block
                    && cx.tree.last_child(parent) == Some(last.node)
                {
                    self.block_parsers[last.parser].close(last.node, reader, cx);
                    cx.opened_blocks.pop();
                    if self.transform_paragraph(last.node, reader, cx) {
                        continuable = false;
                        continue 'retry;
                    }
                }
                cx.tree[node].blank_previous_lines = blank;
                if last_block.is_some_and(|b| cx.tree.parent(b.node).is_none()) {
                    let at = cx.opened_blocks.len() - 1;
                    self.close_blocks(at as isize, at, reader, cx);
                }
                cx.tree.append_child(parent, node);
                opened = true;
                cx.opened_blocks.push(Block { node, parser: id });
                if state.has(State::HAS_CHILDREN) {
                    parent = node;
                    continue 'retry;
                }
                break;
            }
            break;
        }
        if opened {
            return Opened::NewBlocks;
        }
        if continuable
            && let Some(b) = last_block
            && self.block_parsers[b.parser].continue_block(b.node, reader, cx).has(State::CONTINUE)
        {
            return Opened::ParagraphContinuation;
        }
        Opened::NoBlocks
    }

    fn parse_blocks(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        cx.opened_blocks.clear();
        let mut stats: Vec<LineStat> = Vec::with_capacity(128);
        // 빈 줄로 나뉜 덩어리마다
        loop {
            if !reader.skip_blank_lines().2 {
                return;
            }
            if !matches!(self.open_blocks(parent, true, reader, cx), Opened::NewBlocks) {
                return;
            }
            reader.advance_line();
            stats.clear();
            // 열린 블록이 있는 동안 줄마다
            while !cx.opened_blocks.is_empty() {
                let last = cx.opened_blocks.len() - 1;
                for i in 0..=last {
                    let be = cx.opened_blocks[i];
                    let (line, _) = reader.peek_line();
                    let Some(line) = line else {
                        self.close_blocks(last as isize, 0, reader, cx);
                        reader.advance_line();
                        return;
                    };
                    let (line_num, _) = reader.position();
                    stats.push(LineStat { line: line_num, level: i, blank: util::is_blank(&line) });
                    // 문단이 이어지는지는 open_blocks 가 정한다
                    if cx.tree.kind(be.node) != NodeKind::PARAGRAPH {
                        let state = self.block_parsers[be.parser].continue_block(be.node, reader, cx);
                        if cx.is_aborted() {
                            return;
                        }
                        if state.has(State::CONTINUE) {
                            if state.has(State::HAS_CHILDREN) && i == last {
                                let blank = is_blank_line(line_num - 1, i + 1, &stats);
                                self.open_blocks(be.node, blank, reader, cx);
                                break;
                            }
                            continue;
                        }
                    }
                    // 이 블록이 끝났거나, 문단이 표시 없이 이어진다
                    let blank = is_blank_line(line_num - 1, i, &stats);
                    let this_parent = if i == 0 { parent } else { cx.opened_blocks[i - 1].node };
                    let last_node = cx.opened_blocks[last].node;
                    let result = self.open_blocks(this_parent, blank, reader, cx);
                    if cx.is_aborted() {
                        return;
                    }
                    if !matches!(result, Opened::ParagraphContinuation) {
                        // 마지막 문단이 변환기로 바뀌어 그 자리에 새 블록이 들어왔다
                        let mut from = last as isize;
                        if cx.opened_blocks.get(last).map(|b| b.node) != Some(last_node) {
                            from -= 1;
                        }
                        self.close_blocks(from, i, reader, cx);
                    }
                    break;
                }
                if cx.is_aborted() {
                    return;
                }
                reader.advance_line();
            }
        }
    }

    /// 블록을 안쪽부터(후위 차례로) 돌며 인라인을 읽는다.
    fn parse_inlines(&self, root: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) {
        let mut stack = Vec::new();
        let mut cur = root;
        loop {
            while let Some(c) = cx.tree.first_child(cur) {
                stack.push(cur);
                cur = c;
            }
            loop {
                self.parse_block(block, cur, cx);
                if cx.is_aborted() {
                    return;
                }
                let Some(&parent) = stack.last() else { return };
                if let Some(n) = cx.tree.next_sibling(cur) {
                    cur = n;
                    break;
                }
                stack.pop();
                cur = parent;
            }
        }
    }

    fn parse_block(&self, block: &mut BlockReader<'_>, parent: NodeId, cx: &mut Context) {
        if cx.tree[parent].raw {
            return;
        }
        let mut escaped = false;
        block.reset(&cx.tree[parent].lines);
        'lines: while let (Some(line), _) = block.peek_line() {
            let mut len = line.len();
            let newline = line[len - 1] == b'\n';
            let (mut hard, mut visible) = (false, false);
            if newline {
                let at = |back: usize| line[len - back];
                let mut cut = 0;
                if len >= 2 && at(2) == b'\\' && (len == 2 || at(3) != b'\\') {
                    (cut, visible) = (2, true); // `\` 와 줄바꿈
                } else if len >= 3 && at(3) == b'\\' && at(2) == b'\r' && (len == 3 || at(4) != b'\\') {
                    (cut, visible) = (3, true); // `\` 와 CR LF
                } else if len >= 3 && at(3) == b' ' && at(2) == b' ' {
                    cut = 3; // 공백 둘과 줄바꿈
                } else if len >= 4 && at(4) == b' ' && at(3) == b' ' && at(2) == b'\r' {
                    cut = 4; // 공백 둘과 CR LF
                }
                hard = cut > 0;
                len -= cut;
                if hard && !visible {
                    // 둘을 넘는 빈칸도 뺀다. 아래에서 마지막 조각의 끝만 다듬으면 앞 조각에 붙은 빈칸이 남는다
                    len = line[..len].trim_ascii_end().len();
                }
            }

            let (l, mut start) = block.position();
            let mut n = 0;
            for (i, &c) in line[..len].iter().enumerate() {
                if c == b'\n' {
                    break;
                }
                let space = matches!(c, b' ' | b'\t');
                let punct = util::is_punct(c);
                if (punct && !escaped) || space || i == 0 {
                    let trigger = if punct { c } else { b' ' };
                    if let Some(parsers) = &self.inline_triggers[usize::from(trigger)] {
                        block.advance(n);
                        n = 0;
                        let (saved_line, saved_pos) = block.position();
                        if i != 0 {
                            cx.tree.merge_or_append_text(parent, start.between(saved_pos));
                            start = saved_pos;
                        }
                        for &p in parsers {
                            if let Some(node) = self.inline_parsers[p].parse(parent, block, cx) {
                                if cx.tree.pos(node) < 0 {
                                    cx.tree.set_pos(node, start.start);
                                }
                                cx.tree.append_child(parent, node);
                                if cx.is_aborted() {
                                    return;
                                }
                                continue 'lines;
                            }
                            if cx.is_aborted() {
                                return;
                            }
                            block.set_position(saved_line, saved_pos);
                        }
                    }
                }
                escaped = !escaped && c == b'\\';
                n += 1;
            }
            if n != 0 {
                block.advance(n);
            }
            let (current_line, current) = block.position();
            if l != current_line {
                continue;
            }
            let mut diff = start.between(current);
            if !visible {
                diff = diff.trim_right_space(block.source());
            }
            let t = cx.tree.new_text(diff);
            if let Some(t) = cx.tree[t].text_mut() {
                t.soft_line_break = newline && !hard;
                t.hard_line_break = hard;
            }
            cx.tree.append_child(parent, t);
            block.advance_line();
        }

        process_delimiters(None, cx);
        for p in &self.inline_parsers {
            p.close_block(parent, block, cx);
        }
    }
}
