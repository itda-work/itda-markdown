//! 발표자 노트 `:::speaker`.
//!
//! 발표자 노트의 글은 렌더 결과의 본문(HTML·목차·경고 글·문서 모델)에 어떤 Options 로도 들지 않는다. 변환된 AST 에서 노트를 골라 떼는 대신,
//! 첫 파싱으로 발표자 노트가 차지한 줄을 알아낸 뒤 그 안쪽 줄의 글을 지운 원문을 다시 파싱해 그것만 렌더한다(mdoc.rs `parse_limit`). goldmark 은
//! 각주 정의를 문서 끝 목록으로 옮기고, 참조 정의를 문서 전역에서 찾고, 빈 줄로 목록 간격을 정한다 — 파싱 뒤에 떼면 그 하나하나를 되돌려야
//! 하지만, 글이 없는 원문에서는 나올 것이 없다. 줄 수가 그대로라 줄 번호(data-line·경고)도 그대로다. 발표자 노트가 없는 문서는 한 번만 파싱한다.
//!
//! 글은 `Options::speaker` 가 참일 때만 첫 파싱의 AST 에서 따로 그려 `RenderResult::speaker` 에 싣는다([`Pass::render_speakers`]). 거짓이면 변환도
//! 하지 않으므로 발표자 노트 안의 코드 블록 src 파일을 읽지 않는다(`Options::read_include` 를 부르지 않는다).

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use goldmark::ast::{Footnote, FootnoteLink, NodeData, NodeId, NodeKind, Tree, Walk, WalkStatus};
use goldmark::parser::Context;
use goldmark::renderer::Error;
use goldmark::text::{Reader, SourceReader};

use crate::gotext::{cat, contains, index_byte, runes, to_lower, trim_right};
use crate::mdoc::*;
use crate::nesting::escape_raw;
use crate::nodes::{Container, container};
use crate::render::EditorCodeBlock;
use crate::speakerexposed::{ColonKind, colon_kind_of, speaker_attr};
use crate::state::{Pass, State};

/// 발표자 노트 하나의 글이다.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeakerNote {
    /// 여는 줄의 원문 줄(1부터)이다. 본문 HTML 의 빈 자리 `<div class="notes" data-line="N">` 의 N 과 같다. 빈 자리가 없을 때도
    /// 있다 — 바깥의 슬라이드 노트를 뺐거나(`Options::drop_notes`), 본문에서 닿지 않는 각주 정의 안의 것이다.
    pub line: usize,
    /// 노트 안쪽의 글이다(감싼 div 없음). 그 노트에서 닿는 각주는 1부터 번호를 매겨 끝에 붙는다. 빈 노트면 빈 글.
    pub html: Vec<u8>,
}

/// 발표자 노트가 `continue_block` 으로 받은 줄 하나다 — line 은 원문 줄(1부터), start 는 조상(인용·목록 등)이 먹고 남은 글의 원문 위치.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LineCut {
    pub line: usize,
    pub start: usize,
}

/// n(자신 포함)이 발표자 노트 안인지다.
pub(crate) fn in_speaker(tree: &Tree, n: Option<NodeId>) -> bool {
    std::iter::successors(n, |&n| tree.parent(n)).any(|n| container(tree, n).is_some_and(|c| c.speaker))
}

impl State {
    /// 발표자 노트 n 의 안쪽 끝 줄이다(container.rs `close` 가 부른다). 닫는 줄로 닫혔으면 그 앞 줄이고, 아니면 닫히게 한 줄의 앞 줄 또는
    /// 원문의 마지막 줄이다. 원문의 마지막 줄에서 닫힐 때는 리더의 자리만으로 그 줄이 노트의 것인지 알 수 없다(끝 줄바꿈 없는 마지막 줄을 새
    /// 블록이 먼저 먹으면 자리가 원문 끝이다) — 노트가 그 줄을 받았거나, 그 줄에서 새로 열린 블록이 없으면(조상을 건너뛴 게으른 이어짐) 노트의 것이다.
    pub(crate) fn inner_end(&self, node: NodeId, reader: &SourceReader<'_>, cx: &Context) -> usize {
        let Some(n) = container(&cx.tree, node) else { return 0 };
        if n.end_line > 0 {
            return n.end_line - 1;
        }
        let (ln, seg) = reader.position();
        let line = ln as usize + 1;
        if seg.start < self.src.len() as isize {
            return line - 1;
        }
        if n.cuts.last().is_some_and(|c| c.line == line) {
            return line;
        }
        let opened = cx.opened_blocks().iter().any(|b| b.node != node && self.lines.line(cx.tree.pos(b.node)) == line);
        line - usize::from(opened)
    }

    /// 발표자 노트의 안쪽 줄을 빈 줄로 바꾼 원문이다. 인용 안의 노트는 줄 머리의 인용 표시(>)만 남긴다 — 그것까지 지우면 인용이
    /// 끊겨 닫는 줄이 노트에 닿지 않는다. 표시 없이 이어진 줄(게으른 이어짐)은 앞줄의 표시를 이어 쓴다.
    pub(crate) fn mask_speakers(&self, tree: &Tree) -> Vec<u8> {
        let (src, lines) = (&self.src, &self.lines);
        let mut out = Vec::with_capacity(src.len());
        let mut at = 0; // 여기까지 옮겼다
        for (node, n) in self.speaker_notes(tree) {
            let open = lines.line(tree.pos(node));
            if n.inner_end <= open {
                continue;
            }
            out.extend_from_slice(&src[at..lines.start(open + 1)]);
            let mut quote = Vec::new();
            let mut cuts = n.cuts.iter().peekable();
            for l in open + 1..=n.inner_end {
                while let Some(cut) = cuts.next_if(|c| c.line <= l) {
                    quote = quote_marks(&src[lines.start(cut.line)..cut.start]);
                }
                out.extend_from_slice(&quote);
                if l < lines.count() {
                    out.push(b'\n');
                }
            }
            at = lines.next(n.inner_end).unwrap_or(src.len());
        }
        out.extend_from_slice(&src[at..]);
        out
    }

    fn speaker_notes<'a>(&'a self, tree: &'a Tree) -> impl Iterator<Item = (NodeId, &'a Container)> {
        self.speakers.iter().filter_map(|&n| Some((n, container(tree, n)?)))
    }

    /// 발표자 노트의 여는 줄이다(원문 차례).
    pub(crate) fn speaker_lines(&self, tree: &Tree) -> Vec<usize> {
        self.speakers.iter().map(|&n| self.lines.line(tree.pos(n))).collect()
    }

    /// 발표자 노트의 안쪽 줄을 원문 글자로 둔 HTML 이다(상한을 넘은 노트).
    fn raw_speaker(&self, tree: &Tree, node: NodeId) -> Vec<u8> {
        let open = self.lines.line(tree.pos(node));
        let end = container(tree, node).map_or(0, |n| n.inner_end);
        if end <= open {
            return Vec::new();
        }
        let raw = &self.src[self.lines.start(open + 1)..self.lines.next(end).unwrap_or(self.src.len())];
        cat![r#"<pre class="raw-source"><code>"#, escape_raw(raw), "</code></pre>\n"]
    }

    /// 렌더한 본문이 쓴 제목·컨테이너·할 일 id 다.
    fn used_ids(&self, tree: &Tree, doc: NodeId) -> HashSet<String> {
        let mut ids = self.reserved.clone();
        ids.extend(self.headings.values().map(|h| h.id.clone()));
        let containers = nodes_in(tree, doc, |n| container(tree, n).is_some());
        ids.extend(
            containers.into_iter().filter_map(|n| container(tree, n)).map(|c| c.attrs.id.clone()).filter(|id| !id.is_empty()),
        );
        ids
    }

    /// 원문 줄 line 앞에서 연 발표자 노트 가운데 마지막 것이다. 노트는 원문 차례이고 겹치지 않는다(가장 바깥 것만 모은다 —
    /// container.rs `open`).
    pub(crate) fn speaker_before<'a>(&self, tree: &'a Tree, line: usize) -> Option<(NodeId, &'a Container)> {
        let i = self.speakers.partition_point(|&n| self.lines.line(tree.pos(n)) < line);
        let n = *self.speakers.get(i.checked_sub(1)?)?;
        Some((n, container(tree, n)?))
    }

    /// 원문 줄 line 이 발표자 노트의 안쪽 줄인지다. 경고·코드 블록마다 부르므로 노트를 모두 훑지 않는다.
    pub(crate) fn in_speaker_lines(&self, tree: &Tree, line: usize) -> bool {
        self.speaker_before(tree, line).is_some_and(|(_, n)| line <= n.inner_end)
    }

    /// 발표자 노트 안쪽 줄의 경고다. 문구는 코드마다 정한 글(`speaker_warn_text`)로 바꾼다 — 원래 문구에는 원문 조각(막은 주소·버린
    /// HTML·이름)이 들 수 있다. Fix 는 indented-close 뿐이고 바꿀 줄의 공백과 ::: 만 담는다(indentclose.rs).
    pub(crate) fn speaker_warnings(&self, tree: &Tree) -> Vec<Warning> {
        let inside = self.warns.iter().filter(|w| self.in_speaker_lines(tree, w.line));
        // 두 노트가 함께 쓰는 각주는 두 번 그린다
        let once = unique(inside, |w| (w.line, w.code));
        let plain = |w: &Warning| {
            let msg = speaker_warn_text(w.code).map_or_else(|| format!("확인할 곳이 있음({})", w.code), str::to_owned);
            Warning { fix: w.fix.clone(), ..Warning::new(w.line, w.code, format!("발표자 노트 안 — {msg}")) }
        };
        once.into_iter().map(plain).collect()
    }

    /// 발표자 노트 안쪽 코드 블록의 편집기 토큰이다(줄마다 하나).
    pub(crate) fn speaker_tokens(&self, tree: &Tree) -> Vec<EditorCodeBlock> {
        let inside = self.editor_tokens.iter().filter(|b| self.in_speaker_lines(tree, b.line));
        unique(inside, |b| b.line).into_iter().cloned().collect()
    }
}

/// 줄 머리 b 에서 인용 표시와 그 자리만 남긴 글이다(표시가 없으면 빈 글). 표시·탭이 아닌 글자는 모두 공백 하나가 된다.
fn quote_marks(b: &[u8]) -> Vec<u8> {
    let keep: Vec<u8> = runes(b).map(|(_, c, _)| if matches!(c, '>' | '\t') { c as u8 } else { b' ' }).collect();
    trim_right(&keep, b" \t").to_vec()
}

/// 발표자 노트로 적으려던 줄일 수 있는 원문 줄이다 — 「:::」 과 「speaker」(대소문자 무관)가 함께 있는 줄, 여는 줄로 보이는
/// 줄(speakerexposed.rs `colon_kind_of`), speaker 가 든 {…}. 중첩 상한을 넘어 파싱 결과가 없는 문서에서 원문을 보여도 되는지 정하므로 넓게
/// 본다: 코드 안의 줄이나 닫힌 뒤의 글도 센다(nesting.rs `withheld_raw`).
pub(crate) fn speaker_like_lines(body: &[u8]) -> Vec<usize> {
    let like = |l: &[u8]| {
        contains(l, ":::") && contains(&to_lower(l), "speaker")
            || colon_kind_of(l) == ColonKind::Speaker
            || index_byte(l, b'{').is_some_and(|i| speaker_attr(&l[i..]))
    };
    body.split(|&c| c == b'\n').enumerate().filter(|(_, l)| like(l)).map(|(i, _)| i + 1).collect()
}

/// 문서 하나의 발표자 노트 HTML(`SpeakerNote::html`)의 합이다(바이트). 노트마다 쓴 각주의 정의를 따로 그리므로, 긴 정의
/// 하나를 노트 여럿이 함께 쓰면 합이 원문 크기의 제곱으로 는다. 넘는 노트부터는 원문 글자로 둔다(경고 too-complex 한 번 — 원문 글자는 노트끼리
/// 겹치지 않아 이 합에 세지 않는다).
pub const MAX_SPEAKER_BYTES_PER_DOC: usize = 8 << 20;

impl Pass {
    /// 첫 파싱의 AST 에서 발표자 노트만 남겨 변환하고 노트마다 HTML 을 그린다. self 는 첫 파싱, main 은 본문을 다 그린
    /// 것이다 — 노트 안 `[TOC]`·:::todos 는 본문의 목차·할 일을 보이고, 노트 안 제목·컨테이너의 id 는 본문이 쓴 id 를 비킨다. 수식·그림·코드
    /// 강조의 문서당 상한은 본문과 따로 센다. 경고와 편집기 토큰은 self 에 모인다(`speaker_warnings`·`speaker_tokens` 가 걸러 낸다).
    pub(crate) fn render_speakers(&mut self, main: &Pass) -> Result<Vec<SpeakerNote>, Error> {
        let speakers = {
            let mut st = self.st.borrow_mut();
            st.speaker_pass = true;
            st.reserved = main.st.borrow().used_ids(&main.cx.tree, main.doc);
            st.speakers.clone()
        };
        let (tree, doc) = (&mut self.cx.tree, self.doc);
        let list = tree.last_child(doc).filter(|&n| tree.kind(n) == NodeKind::FOOTNOTE_LIST);
        if let Some(list) = list {
            tree.remove_child(doc, list);
        }
        for &n in &speakers {
            tree.detach(n);
        }
        tree.remove_children(doc);
        for &n in &speakers {
            tree.append_child(doc, n);
        }
        let notes = SpeakerFootnotes::new(tree, doc, list);
        self.transform();
        notes.thin_references(&mut self.cx.tree);
        {
            let (mut st, main) = (self.st.borrow_mut(), main.st.borrow());
            st.toc = main.toc.clone();
            st.todos = main.todos.clone();
        }
        let mut out = Vec::with_capacity(speakers.len());
        let mut left = MAX_SPEAKER_BYTES_PER_DOC;
        let mut full = false;
        for n in speakers {
            let line = self.st.borrow().lines.line(self.cx.tree.pos(n));
            let mut html = Vec::new();
            if !full {
                match self.render_speaker(n, line, &notes, left)? {
                    Some(h) => html = h,
                    None => {
                        full = true;
                        let mb = MAX_SPEAKER_BYTES_PER_DOC >> 20;
                        let msg = format!("발표자 노트를 그린 글의 합이 {mb}MB 를 넘어 이 노트부터는 원문 글자로 둠");
                        main.st.borrow_mut().warn(line, WARN_TOO_COMPLEX, msg);
                    }
                }
                left -= html.len();
            }
            if full {
                html = self.st.borrow().raw_speaker(&self.cx.tree, n);
            }
            out.push(SpeakerNote { line, html });
        }
        Ok(out)
    }

    /// 발표자 노트 하나의 HTML 이다. left 바이트를 넘으면 `None`.
    fn render_speaker(
        &mut self,
        n: NodeId,
        line: usize,
        notes: &SpeakerFootnotes,
        left: usize,
    ) -> Result<Option<Vec<u8>>, Error> {
        self.st.borrow_mut().footnote_prefix = format!("sn{line}-").into_bytes();
        let list = notes.number(&mut self.cx.tree, n);
        let parts: Vec<NodeId> = self.cx.tree.children(n).chain(list).collect();
        let mut out = Vec::new();
        for c in parts {
            self.render(c, &mut out)?;
            if out.len() > left {
                return Ok(None);
            }
        }
        Ok(Some(out))
    }
}

/// n 과 그 안의 노드 가운데 want 인 것이다(문서 차례).
fn nodes_in(tree: &Tree, n: NodeId, want: impl Fn(NodeId) -> bool) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut w = Walk::new(n);
    while let Some((n, entering)) = w.next(tree, WalkStatus::Continue) {
        if entering && want(n) {
            out.push(n);
        }
    }
    out
}

/// 발표자 노트마다 따로 매기는 각주다. goldmark 은 각주 번호를 문서 전체에서 매기고 정의를 문서 끝 목록 하나에 모으므로,
/// 노트 하나를 그릴 때마다 그 노트에서 닿는 정의만 모아 1부터 다시 매긴다. 같은 정의를 두 노트가 쓰면 두 번 그린다.
struct SpeakerFootnotes {
    def: HashMap<NodeId, NodeId>,
}

impl SpeakerFootnotes {
    /// 참조마다 정의를 적어 두고, 발표자 노트에서 닿지 않는 정의를 뺀 목록을 doc 끝에 붙인다(변환이 정의 안도 보게).
    fn new(tree: &mut Tree, doc: NodeId, list: Option<NodeId>) -> Self {
        let mut f = Self { def: HashMap::new() };
        let Some(list) = list else { return f };
        let by_index: HashMap<isize, NodeId> = tree
            .children(list)
            .filter_map(|d| if let NodeData::Footnote(n) = &tree[d].data { Some((n.index, d)) } else { None })
            .collect();
        for root in [doc, list] {
            for l in footnote_links(tree, root) {
                if let Some(&d) = link(tree, l).and_then(|k| by_index.get(&k.index)) {
                    f.def.insert(l, d);
                }
            }
        }
        let (_, reached, _) = f.reach(tree, doc);
        tree.remove_children(list);
        for &d in &reached {
            tree.append_child(list, d);
        }
        if !reached.is_empty() {
            tree.append_child(doc, list);
        }
        f
    }

    /// root 의 참조와, 거기서 정의를 거쳐 닿는 참조·정의를 만난 차례로 모은다(정의는 한 번씩이라 순환해도 끝난다).
    /// 셋째는 정의가 몇 번째인지다(1부터).
    fn reach(&self, tree: &Tree, root: NodeId) -> (Vec<NodeId>, Vec<NodeId>, HashMap<NodeId, isize>) {
        let mut links = footnote_links(tree, root);
        let mut defs = Vec::new();
        let mut order = HashMap::new();
        let mut i = 0;
        while i < links.len() {
            if let Some(&d) = self.def.get(&links[i])
                && let Entry::Vacant(e) = order.entry(d)
            {
                defs.push(d);
                e.insert(defs.len() as isize);
                links.extend(footnote_links(tree, d));
            }
            i += 1;
        }
        (links, defs, order)
    }

    /// 정의 안에 잇따른 참조 정의(`[이름]: 주소`)를 하나만 남긴다. 그려지지 않아 [`MAX_SPEAKER_BYTES_PER_DOC`] 가 세지 않는데, 노트마다
    /// 정의를 다시 훑는다. 하나는 남긴다 — 렌더러가 첫 자식의 종류와 다음 형제가 있는지를 본다.
    fn thin_references(&self, tree: &mut Tree) {
        let is_def = |tree: &Tree, n: NodeId| tree.kind(n) == NodeKind::LINK_REFERENCE_DEFINITION;
        for d in self.def.values().copied().collect::<HashSet<_>>() {
            for r in nodes_in(tree, d, |n| is_def(tree, n) && tree.previous_sibling(n).is_some_and(|p| is_def(tree, p))) {
                tree.detach(r);
            }
        }
    }

    /// 노트 n 의 참조와 정의에 1부터 번호를 매기고, 정의의 되돌림 링크를 이 노트의 참조로 다시 단 목록을 돌려준다(각주가 없으면 `None`).
    fn number(&self, tree: &mut Tree, n: NodeId) -> Option<NodeId> {
        let (links, defs, order) = self.reach(tree, n);
        if defs.is_empty() {
            return None;
        }
        let mut refs: HashMap<Option<NodeId>, isize> = HashMap::new();
        for &l in &links {
            let d = self.def.get(&l).copied();
            let count = refs.entry(d).or_default();
            if let NodeData::FootnoteLink(k) = &mut tree[l].data {
                k.index = d.and_then(|d| order.get(&d).copied()).unwrap_or(0);
                k.ref_index = *count;
            }
            *count += 1;
        }
        for &l in &links {
            if let NodeData::FootnoteLink(k) = &mut tree[l].data {
                k.ref_count = refs[&self.def.get(&l).copied()];
            }
        }
        let list = tree.new_block(NodeKind::FOOTNOTE_LIST, NodeData::FootnoteList { count: defs.len() as isize });
        for (i, &d) in defs.iter().enumerate() {
            let index = i as isize + 1;
            if let NodeData::Footnote(Footnote { index: at, .. }) = &mut tree[d].data {
                *at = index;
            }
            let old = nodes_in(tree, d, |n| tree.kind(n) == NodeKind::FOOTNOTE_BACKLINK);
            // 되돌림 링크가 있던 자리 — goldmark 이 마지막 문단 끝(없으면 정의 끝)에 달았다
            let at = old.first().and_then(|&b| tree.parent(b)).unwrap_or(d);
            for b in old {
                tree.detach(b);
            }
            let ref_count = refs.get(&Some(d)).copied().unwrap_or(0);
            for ref_index in 0..ref_count {
                let back = NodeData::FootnoteLink(FootnoteLink { index, ref_count, ref_index });
                let b = tree.new_inline(NodeKind::FOOTNOTE_BACKLINK, back);
                tree.append_child(at, b);
            }
            tree.append_child(list, d);
        }
        Some(list)
    }
}

/// n 안의 각주 참조다(문서 차례).
fn footnote_links(tree: &Tree, n: NodeId) -> Vec<NodeId> {
    nodes_in(tree, n, |n| tree.kind(n) == NodeKind::FOOTNOTE_LINK)
}

fn link(tree: &Tree, n: NodeId) -> Option<&FootnoteLink> {
    if let NodeData::FootnoteLink(l) = &tree[n].data { Some(l) } else { None }
}

/// 경고의 문구를 원문 조각이 없는 것으로 바꾼다(노트 글이 본문에 드러난 문서 — mdoc.rs `parse_limit`). 줄·코드·Fix 는 그대로다.
/// `speaker_warn_text` 에 없는 코드의 문구에는 본문의 글이 없다.
pub(crate) fn plain_warnings(ws: &mut [Warning]) {
    for w in ws {
        if let Some(msg) = speaker_warn_text(w.code) {
            w.message = msg.into();
        }
    }
}

/// 발표자 노트 안 경고의 문구다. 원문 조각을 넣지 않는다.
fn speaker_warn_text(code: &str) -> Option<&'static str> {
    Some(match code {
        WARN_RAW_HTML => "렌더하지 않은 HTML",
        WARN_UNSAFE_URL => "막은 링크·이미지 주소",
        WARN_REMOTE_IMAGE => "불러오지 않은 원격 이미지",
        WARN_BAD_ATTRIBUTE => "쓰지 않는 {…} 속성을 버리거나 글자로 둠",
        WARN_UNCLOSED_CONTAINER => "::: 가 닫히지 않아 감싼 블록 끝에서 닫음",
        WARN_UNKNOWN_CONTAINER => "모르는 컨테이너 이름",
        WARN_DUPLICATE_ID => "id 가 다른 id 와 겹침",
        WARN_TOO_COMPLEX => "강조·링크 표시가 너무 많아 글자로 둠",
        WARN_MATH => "그리지 않은 수식이 있거나 수식의 글이 빠짐",
        WARN_DIAGRAM => "그리지 않은 그림이 있거나 그림에서 쓰지 않은 줄이 있음",
        WARN_CHART => "그리지 못한 차트(표로 둠)이거나 차트에서 쓰지 않은 값이 있음",
        WARN_TILDE_RANGE => "범위로 보이는 ~ 가 취소선이 됨",
        WARN_DATE_LIST => "줄 머리 날짜가 번호 목록이 됨",
        WARN_LIST_MARKER => "목록 항목에 기호·항목 번호를 글자로 적음",
        WARN_INDENTED_CLOSE => {
            "::: 가 4칸 이상 들여써져 닫는 줄로 읽히지 않음 — 들여쓰기를 여는 ::: 와 같은 칸으로 줄이고 앞에 빈 줄을 둔다"
        }
        WARN_KPI_AMBIGUOUS => ":::kpi 안에 정의 목록과 3열 표가 함께 있음",
        WARN_TODOS_BODY => ":::todos 는 빈 컨테이너로 씁니다 — 보통 상자로 그림",
        WARN_NOTE_REF_SCOPE => "참조의 정의가 다른 노트 안에만 있어 쓰지 않음",
        WARN_FIGURE_NO_DESC => "그림에 설명이 없음",
        WARN_CODE_SRC_UNCHECKED => "문서 경로를 몰라 코드 블록의 src 를 확인하지 못함",
        WARN_CODE_SRC_MISSING => "코드 블록의 src 파일이 없거나 읽지 못함",
        WARN_CODE_SRC_OUTSIDE => "코드 블록의 src 가 문서 폴더 밖을 가리킴",
        WARN_CODE_SRC_HIDDEN => "코드 블록의 src 경로에 숨긴 이름이 있음",
        WARN_CODE_SRC_LINK => "코드 블록의 src 가 심볼릭 링크를 거침",
        WARN_CODE_SRC_EXT => "코드 블록의 src 가 불러올 수 없는 확장자임",
        WARN_CODE_SRC_TOO_LARGE => "코드 블록의 src 파일이 너무 큼",
        WARN_CODE_SRC_NOT_UTF8 => "코드 블록의 src 파일이 UTF-8 글이 아님",
        WARN_CODE_SRC_NOT_ALLOWED => "코드 블록의 src 가 강의의 files: 에 없음",
        WARN_CODE_SRC_UNCOMMITTED => "코드 블록의 src 파일이 커밋에 없음",
        WARN_CODE_SRC_IGNORED => "코드 블록의 src 와 블록 안 글 가운데 하나만 씀",
        WARN_CODE_SRC_EOL => "코드 블록의 src 파일에 줄 끝이 섞여 있음",
        WARN_CODE_MARK_EMPTY => "코드 블록의 mark= 값이 비어 버림",
        WARN_CODE_MARK_TOO_LONG => "코드 블록의 mark= 값이 너무 길어 버림",
        WARN_CODE_MARK_TOO_MANY => "코드 블록의 mark= 값이 너무 많아 뒤의 것을 버림",
        WARN_CODE_MARK_MISSING => "코드 블록의 mark= 값이 코드에 없음",
        WARN_CODE_MARK_IGNORED => "그림·수식 블록의 mark= 는 쓰지 않음",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 노트 밖에서만 나는 경고 말고는 모든 코드에 노트 안의 문구가 있다.
    #[test]
    fn warn_texts() {
        let outside = [
            WARN_FRONTMATTER_INVALID,
            WARN_FRONTMATTER_VALUE,
            WARN_FRONTMATTER_TYPO,
            WARN_FOLDER_SLIDES_UNUSED,
            WARN_TODO_LEFT,
            WARN_SPEAKER_EXPOSED,
        ];
        for code in crate::mdoc::tests::warn_codes() {
            assert_eq!(speaker_warn_text(code).is_none(), outside.contains(&code), "{code}");
        }
    }
}
