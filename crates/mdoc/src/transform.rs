//! goldmark 가 만든 AST 를 문법에 맞게 고친다.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use goldmark::ast::{AutoLinkType, NodeData, NodeId, NodeKind, NodeType, Tree, Walk, WalkStatus};
use regex::Regex;

use crate::attrs::{Attrs, css_length, parse_attrs};
use crate::gotext::{cat, clip_runes, equal_fold, fields, index, index_byte, quote, to_lower, to_string, trim_right, trim_space};
use crate::headings::{alt_text, plain_text};
use crate::imagebox::{BoxAt, BoxSides, is_box_key};
use crate::mdoc::{WARN_BAD_ATTRIBUTE, WARN_FIGURE_NO_DESC, WARN_RAW_HTML, WARN_REMOTE_IMAGE, WARN_UNSAFE_URL, slide_level};
use crate::nodes::{
    ALERT, ALERT_HEADING, Alert, Container, FIGURE, FIGURE_CAPTION, Figure, PAGE_BREAK, PAUSE, TABLE_CAPTION, TOC_NAV, TODOS_NAV,
    container, new_plain,
};
use crate::render::{has_child, inline_value};
use crate::speaker::in_speaker;
use crate::state::State;
use crate::todos::{containers_in, heading_level};
use crate::urls::{UrlKind, classify_image, classify_link};
use crate::youtube::{YtVideo, parse_youtube};

/// n 안의 노드를 문서 차례로 모은다(n 자신도 본다).
fn collect(tree: &Tree, n: NodeId, want: impl Fn(NodeKind) -> bool) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut w = Walk::new(n);
    while let Some((n, entering)) = w.next(tree, WalkStatus::Continue) {
        if entering && want(tree.kind(n)) {
            out.push(n);
        }
    }
    out
}

impl State {
    /// goldmark 가 만든 AST 를 문법에 맞게 고친다. 순서가 뜻을 가진다:
    /// raw HTML 을 먼저 걷어 내야 쪽 나눔·그림 판정이 남은 노드만 본다.
    pub(crate) fn transform(&mut self, tree: &mut Tree, doc: NodeId) {
        let src = self.src.clone();
        let todos = self.todos_containers(tree, doc); // notes 앞 — 노트를 빼든 내든 경고·할 일 id 가 같다(todos.rs). {.notes} 가 붙은 것은 notes 가 맡는다
        self.notes(tree, doc);
        let todo_ids = self.place_todos(tree, &todos);

        let all = collect(tree, doc, |_| true);
        let of = |kinds: &[NodeKind]| -> Vec<NodeId> { all.iter().copied().filter(|&n| kinds.contains(&tree.kind(n))).collect() };
        let html_blocks = of(&[NodeKind::HTML_BLOCK]);
        let mut raw_parents: Vec<NodeId> = of(&[NodeKind::RAW_HTML]).into_iter().filter_map(|n| tree.parent(n)).collect();
        let mut seen = HashSet::new();
        raw_parents.retain(|p| seen.insert(*p));
        let paras = of(&[NodeKind::PARAGRAPH]);
        let quotes = of(&[NodeKind::BLOCKQUOTE]);
        let tables = of(&[NodeKind::TABLE]);
        let headings = of(&[NodeKind::HEADING]);
        let images = of(&[NodeKind::IMAGE]);
        let links = of(&[NodeKind::LINK, NodeKind::AUTO_LINK]);
        let fences = of(&[NodeKind::FENCED_CODE_BLOCK]);
        let lists = of(&[NodeKind::LIST]);
        let named = |name: &str| -> Vec<NodeId> {
            all.iter().copied().filter(|&n| container(tree, n).is_some_and(|c| c.name == name.as_bytes())).collect()
        };
        let (charts, kpis) = (named("chart"), named("kpi"));
        for l in lists {
            ol_digits(tree, l);
        }
        for b in html_blocks {
            self.html_block(tree, b);
        }
        for p in raw_parents {
            self.raw_inline(tree, p);
        }
        for &p in &paras {
            self.special_paragraph(tree, p);
        }
        // 펜스 바로 앞 Deckset 줄 강조 지시어 문단은 펜스에 걸고 지운다. 아래 그림 판정은 지운 문단(부모 없음)을 건너뛴다
        for fc in fences {
            self.code_hl_directives(tree, fc);
        }
        for q in quotes {
            self.alert(tree, q);
        }
        for img in images {
            self.image(tree, img);
        }
        let mut figs = Vec::new();
        for &p in &paras {
            if tree.parent(p).is_some() {
                match figure(tree, p, &src) {
                    Some(f) => figs.push(f),
                    None => img_link(tree, p, &src),
                }
            }
        }
        // 섞인 문단의 마지막 줄 이미지를 그림으로 떼는 것은 다음 문단이 Figure: 캡션일 때만이다 —
        // Figure: 가 없는 섞인 문단(배지 줄 따위)은 그대로 둔다.
        for &p in &paras {
            if tree.parent(p).is_some() {
                figs.extend(split_trailing_image(tree, p, &src));
            }
        }
        for f in figs {
            figure_caption(tree, f, &src); // 그림 캡션 문단 — 표 캡션(`table_caption`)과 같은 자리에 둔다
        }
        for t in tables {
            table_caption(tree, t, &src);
        }
        for c in charts {
            self.chart(tree, c); // 표 캡션을 옮긴 뒤 — 캡션이 차트 캡션이 된다
        }
        for c in kpis {
            self.kpi(tree, c); // 표 캡션을 옮긴 뒤 — 3열 표 꼴은 캡션을 쓰지 않는다
        }
        self.collect_todos(tree, doc, todo_ids); // 알림 판정 뒤, 제목 id 앞 — 할 일 id 를 먼저 정해 제목 id 가 비킨다(todos.rs)
        self.process_headings(tree, &headings, doc);
        self.slide_splits(tree, doc); // 제목·그림 판정 뒤 — 슬라이드 경계와 분할 그림이 정해졌다
        self.image_boxes(tree, doc); // 그림·가로 배치·분할 판정 뒤 — 그림 여백이 놓일 자리가 정해졌다(imagebox.rs)
        for l in links {
            self.link(tree, l);
        }
        self.pitfalls(tree, doc);
        self.finish_todos(tree, doc); // 제목 번호·id 를 정한 뒤 — 경로·컨테이너 id 비키기·todo-left
        for c in tree.children(doc).collect::<Vec<_>>() {
            let line = self.block_line(tree, c);
            if line > 0 {
                tree[c].set_attribute(&b"data-line"[..], line.to_string());
            }
        }
        // 표마다(최상위·컨테이너·목록·인용 안) 머리 행의 원문 줄 — 미리보기에서 표 편집으로 가는 길. 값은 `table_at` 의 start 와 같다
        // (`table_line`). 차트로 바뀐 표는 노드가 없어 붙지 않는다. goldmark 표 렌더러는 data- 속성을 필터와 상관없이 낸다.
        for t in collect(tree, doc, |k| k == NodeKind::TABLE) {
            let line = self.table_line(tree, t);
            if line > 0 {
                tree[t].set_attribute(&b"data-table-line"[..], line.to_string());
            }
            self.table_words(tree, t); // 짧은 낱말을 쪼개지 않을 표·칸 표시(tablewords.rs) — 칸 글이 다 정해진 뒤
        }
    }

    /// 노트 컨테이너(nodes.rs `is_note` — 렌더가 붙이는 class 와 같은 `classes()` 로 판정한다)를 drop_notes 와 상관없이 늘 이름 notes 하나로
    /// 두고 다른 속성(class·id·data-*·너비)은 경고와 함께 버린다({.notes .page-break} 가 호스트에서는 쪽 나눔,
    /// 공유에서는 노트라 묶음이 갈렸다). 노트는 노트일 뿐 쪽 나눔 같은 구조 표지를 겸하지 않으므로, 렌더 결과의 노트 자리는 늘
    /// `<div class="notes" data-line="N">` 이다. drop_notes 면 자식도 모두 떼어 빈 자리로 남긴다 — 태그·속성이 호스트와 바이트 단위로 같으므로
    /// 맨 위 블록의 차례·종류·class 가 같고 slide_level·쪽 나눔·slides.js 묶음이 노트 공개와 상관없이 같다. 다른 변환 전에 부르므로
    /// 뗀 노트 안 제목·그림·차트·링크는 수집되지 않고, 노트의 .chart 같은 class 도 변환이 보지 않는다. 제목의 .notes 는 노트가 아니라
    /// `process_headings` 가 경고와 함께 버리므로 여기서 보지 않는다. 노트 안의 노트도 같게 정리하고(호스트에
    /// 그려지므로), drop_notes 면 바깥의 자식이라 함께 빠진다 — 먼저 모은 뒤 고치므로 걷는 중에 트리를 바꾸지 않는다. 경고는 drop_notes 와
    /// 상관없이 같다.
    ///
    /// 발표자 노트는 본문 렌더에서 이미 비어 있다 — 안쪽 줄을 지운 원문을 파싱했다(speaker.rs `mask_speakers`). 여기서는 자식을 한 번 더 떼고,
    /// 목록·인용 안에 든 자리에도 data-line 을 단다(화면이 그 줄로 글을 찾는다). 발표자 노트의 글을 그리는
    /// 렌더(speaker_pass)에서는 떼지 않고, 그 안에 든 노트 컨테이너는 상자 없이 글만 남긴다 — 발표자 노트 안의 것은 모두 그 노트의 글이다.
    fn notes(&mut self, tree: &mut Tree, doc: NodeId) {
        let mut found = containers_in(tree, doc);
        found.retain(|&n| container(tree, n).is_some_and(Container::is_note));
        let mut dropped = false;
        for n in found {
            let Some(c) = tree.ext_mut::<Container>(n) else { continue };
            let speaker = c.speaker;
            let before = Container {
                name: std::mem::replace(&mut c.name, b"notes".to_vec()),
                attrs: std::mem::take(&mut c.attrs),
                width: std::mem::take(&mut c.width),
                ..Container::default()
            };
            if self.speaker_pass {
                if in_speaker(tree, tree.parent(n)) {
                    unwrap(tree, n);
                }
                continue;
            }
            let line = self.lines.line(tree.pos(n));
            let (name, what) = if speaker { ("speaker", "발표자 노트") } else { ("notes", "슬라이드 노트") };
            let a = &before.attrs;
            if before.classes() != [name.as_bytes()]
                || !a.id.is_empty()
                || !a.data.is_empty()
                || a.unnumbered
                || !before.width.is_empty()
            {
                let msg = format!("{what}에는 다른 class·id·속성을 붙이지 않습니다 — 버림(쪽 나눔은 --- 로 따로 씁니다)");
                self.warn(line, WARN_BAD_ATTRIBUTE, msg);
            }
            if speaker {
                tree.remove_children(n);
                tree[n].set_attribute(&b"data-line"[..], line.to_string());
            } else if self.opts.drop_notes {
                tree.remove_children(n);
                dropped = true;
            }
        }
        if dropped {
            prune_footnotes(tree, doc);
        }
    }

    /// 블록이 시작하는 원문 줄이다. 정의 목록처럼 노드 위치가 첫 자식보다 뒤인 경우가 있어 자식까지 본다.
    pub(crate) fn block_line(&self, tree: &Tree, n: NodeId) -> usize {
        let chain = std::iter::successors(Some(n), |&n| tree.first_child(n));
        let best = chain.take_while(|&c| tree[c].node_type() == NodeType::Block).map(|c| tree.pos(c)).filter(|p| *p >= 0).min();
        self.lines.line(best.unwrap_or(-1))
    }
}

/// n 을 그 자식들로 바꾼다.
fn unwrap(tree: &mut Tree, n: NodeId) {
    let Some(p) = tree.parent(n) else { return };
    for c in tree.children(n).collect::<Vec<_>>() {
        tree.insert_before(p, Some(n), c);
    }
    tree.remove_child(p, n);
}

/// 노트를 뗀 뒤의 각주를 고친다. goldmark 은 파싱 때 각주 정의를 노트 안에 적었어도 문서 끝 목록(FootnoteList)으로
/// 옮겨 두므로, 노트를 떼도 노트에서만 가리킨 각주의 글이 남는다. 남길 각주는 남은 본문의 참조에서 출발해 남긴 각주 안의 참조를
/// 따라 전이적으로 모은다(방문한 번호는 다시 보지 않으므로 순환해도 끝난다). 모으지 못한 각주(노트에서만 닿는 것)와 남기지 않은
/// 참조로 돌아가는 되돌림 링크를 지우고, 남은 각주의 번호를 모은 차례(본문 참조가 나오는 차례, 그다음 각주 안 참조)로 1, 2, …
/// 다시 매긴 뒤 목록도 그 차례로 놓는다. 목록이 비어도 지우지 않는다 — 노트처럼 빈 자리로 남겨 맨 위 블록 구조가 호스트와 같다
/// (render.rs `footnote_list` 가 빈 목록은 빈 div 로 그린다).
fn prune_footnotes(tree: &mut Tree, doc: NodeId) {
    let mut list = None;
    let mut body = Vec::new();
    let mut w = Walk::new(doc);
    let mut status = WalkStatus::Continue;
    while let Some((n, entering)) = w.next(tree, status) {
        status = WalkStatus::Continue;
        match tree.kind(n) {
            NodeKind::FOOTNOTE_LIST if entering => {
                list = Some(n);
                status = WalkStatus::SkipChildren;
            }
            NodeKind::FOOTNOTE_LINK if entering => body.push(n),
            _ => {}
        }
    }
    let Some(list) = list else { return };
    let index_of = |tree: &Tree, n: NodeId| if let NodeData::Footnote(f) = &tree[n].data { Some(f.index) } else { None };
    let link_of =
        |tree: &Tree, n: NodeId| if let NodeData::FootnoteLink(l) = &tree[n].data { (l.index, l.ref_index) } else { (0, 0) };
    let defs: HashMap<isize, NodeId> = tree.children(list).filter_map(|c| Some((index_of(tree, c)?, c))).collect();
    let mut renum: HashMap<isize, isize> = HashMap::new();
    let mut kept = Vec::new(); // 남는 참조(본문 + 남긴 각주 안)
    let mut queue: Vec<isize> = Vec::new(); // 남길 각주 번호(모은 차례)
    let mut next = body;
    let mut i = 0;
    loop {
        for l in next {
            kept.push(l);
            let (idx, _) = link_of(tree, l);
            if defs.contains_key(&idx) && !renum.contains_key(&idx) {
                renum.insert(idx, renum.len() as isize + 1);
                queue.push(idx);
            }
        }
        let Some(idx) = queue.get(i) else { break };
        next = collect(tree, defs[idx], |k| k == NodeKind::FOOTNOTE_LINK);
        i += 1;
    }
    // 남는 참조의 (각주 번호, 같은 각주 안 참조 순번)
    let refs: HashSet<(isize, isize)> = kept.iter().map(|&l| link_of(tree, l)).collect();
    for (idx, &def) in &defs {
        if !renum.contains_key(idx) {
            tree.remove_child(list, def);
            continue;
        }
        for b in collect(tree, def, |k| k == NodeKind::FOOTNOTE_BACKLINK) {
            if !refs.contains(&link_of(tree, b)) {
                tree.detach(b);
            } else if let NodeData::FootnoteLink(l) = &mut tree[b].data {
                l.index = renum.get(&l.index).copied().unwrap_or(0);
            }
        }
    }
    for l in kept {
        if let NodeData::FootnoteLink(l) = &mut tree[l].data
            && let Some(&v) = renum.get(&l.index)
        {
            l.index = v;
        }
    }
    for idx in queue {
        let def = defs[&idx];
        if let NodeData::Footnote(f) = &mut tree[def].data {
            f.index = renum[&idx];
        }
        tree.append_child(list, def); // 새 번호 차례로
    }
}

// ---- raw HTML (1.9) 과 쪽 나눔 (1.4)

/// Go 의 `(?i)` 정규식이다 — ASCII 글자를 대소문자와, Go 가 함께 접는 ſ(s)·K(k, U+212A)의 묶음으로 바꾼다. `\s`·`\S` 도 Go 의 것이다.
fn fold_re(pattern: &str) -> Regex {
    let mut out = String::new();
    let mut cs = pattern.chars();
    while let Some(c) = cs.next() {
        match c {
            '\\' => match cs.next() {
                Some('s') => out.push_str(r"[\t\n\f\r ]"),
                Some('S') => out.push_str(r"[^\t\n\f\r ]"),
                Some(c) => out.extend(['\\', c]),
                None => {}
            },
            's' => out.push_str("[sSſ]"),
            'k' => out.push_str(r"[kK\x{212A}]"),
            c if c.is_ascii_lowercase() => out.extend(['[', c, c.to_ascii_uppercase(), ']']),
            c => out.push(c),
        }
    }
    Regex::new(&out).expect("정규식")
}

static PAGEBREAK_COMMENT: LazyLock<Regex> = LazyLock::new(|| fold_re(r"^<!--\s*pagebreak\s*-->$"));
/// 내용 없는 div 하나, style 은 page-break-after·break-after 의 always·page 한 가지만
static PAGEBREAK_DIV: LazyLock<Regex> = LazyLock::new(|| {
    fold_re(r#"^<div\s+style\s*=\s*("|')\s*(?:page-break-after|break-after)\s*:\s*(?:always|page)\s*;?\s*("|')\s*>\s*</div>$"#)
});
static BR_BLOCK: LazyLock<Regex> = LazyLock::new(|| fold_re(r"^(?:<br\s*/?>\s*)+$"));
static BR: LazyLock<Regex> = LazyLock::new(|| fold_re(r"<br\s*/?>"));
/// 속성 없는 허용 태그. br 은 <br/> 도 받는다. goldmark 의 태그 이름은 ASCII 라 접기도 ASCII 뿐이다.
static ALLOWED_TAG: LazyLock<Regex> = LazyLock::new(|| fold_re(r"^<(/?)(br|sub|sup|kbd|mark|u|ins|small)\s*(/?)>$"));

/// 짝으로 쓰는 허용 태그의 이름·여는 태그·닫는 태그.
const PAIR_TAGS: [(&str, &str, &str); 7] = [
    ("sub", "<sub>", "</sub>"),
    ("sup", "<sup>", "</sup>"),
    ("kbd", "<kbd>", "</kbd>"),
    ("mark", "<mark>", "</mark>"),
    ("u", "<u>", "</u>"),
    ("ins", "<ins>", "</ins>"),
    ("small", "<small>", "</small>"),
];

impl State {
    fn html_block(&mut self, tree: &mut Tree, b: NodeId) {
        let Some(parent) = tree.parent(b) else { return };
        let mut v = goldmark::text::lines_value(&tree[b].lines, &self.src);
        if let NodeData::HtmlBlock(h) = &tree[b].data
            && let Some(l) = h.closure_line
        {
            v.extend_from_slice(&l.value(&self.src));
        }
        let v = trim_space(&v);
        let text = to_string(v);
        let line = self.lines.line(tree.pos(b));
        if PAGEBREAK_COMMENT.is_match(&text) || PAGEBREAK_DIV.captures(&text).is_some_and(|m| m[1] == m[2]) {
            let pb = new_plain(tree, &PAGE_BREAK);
            tree.set_pos(pb, tree.pos(b));
            tree.replace_child(parent, b, pb);
            return;
        }
        if BR_BLOCK.is_match(&text) {
            self.br_blocks.insert(b, BR.find_iter(&text).count());
            return;
        }
        let lost = if v.starts_with(b"<!--") {
            // 주석은 조용히 버린다. 주석 뒤에 다른 HTML 이 붙어 있으면 그것은 알린다.
            index(v, "-->").map(|end| trim_space(&v[end + 3..])).filter(|rest| !rest.is_empty())
        } else {
            Some(v)
        };
        if let Some(lost) = lost {
            self.warn(line, WARN_RAW_HTML, cat!["렌더하지 않은 HTML: ", clip(lost)]);
        }
        tree.remove_child(parent, b);
    }

    /// 한 부모 아래의 인라인 HTML 을 거른다. 허용 태그도 같은 부모 안에서 짝이 맞을 때만 남긴다 —
    /// 닫히지 않은 `<u>` 가 뒤 문단까지 번지거나 `</small>` 하나가 바깥 구조를 깨지 않게 한다.
    fn raw_inline(&mut self, tree: &mut Tree, parent: NodeId) {
        let mut stack: Vec<(NodeId, &str, &str)> = Vec::new();
        for n in tree.children(parent).filter(|&c| tree.kind(c) == NodeKind::RAW_HTML).collect::<Vec<_>>() {
            let v = self.raw_value(tree, n);
            if v.starts_with(b"<!--") {
                self.drop_raw(tree, parent, n, None);
                continue;
            }
            let text = to_string(&v);
            let keep = ALLOWED_TAG.captures(&text).and_then(|m| {
                let (close, tag, selfclose) = (!m[1].is_empty(), m[2].to_ascii_lowercase(), !m[3].is_empty());
                if tag == "br" {
                    return (!close).then_some("<br>"); // </br> 은 버린다
                }
                if selfclose {
                    return None; // <sub/>
                }
                let &(name, open_tag, close_tag) = PAIR_TAGS.iter().find(|(t, ..)| *t == tag)?;
                if !close {
                    stack.push((n, name, open_tag));
                    return Some(open_tag);
                }
                stack.pop_if(|(_, t, _)| *t == name).map(|_| close_tag)
            });
            match keep {
                Some(tag) => {
                    self.raw_ok.insert(n, tag);
                }
                None => self.drop_raw(tree, parent, n, Some(&v)),
            }
        }
        for (n, _, tag) in stack {
            self.drop_raw(tree, parent, n, Some(tag.as_bytes()));
        }
    }

    /// 인라인 HTML 하나를 버린다. v 가 있으면 그 글로 경고한다.
    fn drop_raw(&mut self, tree: &mut Tree, parent: NodeId, n: NodeId, v: Option<&[u8]>) {
        if let Some(v) = v {
            let line = self.raw_line(tree, n);
            self.warn(line, WARN_RAW_HTML, cat!["렌더하지 않은 HTML: ", clip(v)]);
        }
        self.raw_ok.remove(&n);
        tree.remove_child(parent, n);
    }

    pub(crate) fn raw_value(&self, tree: &Tree, n: NodeId) -> Vec<u8> {
        if let NodeData::RawHtml(segs) = &tree[n].data { goldmark::text::lines_value(segs, &self.src) } else { Vec::new() }
    }

    fn raw_line(&self, tree: &Tree, n: NodeId) -> usize {
        if let NodeData::RawHtml(segs) = &tree[n].data { segs.first().map_or(0, |s| self.lines.line(s.start)) } else { 0 }
    }

    // ---- 한 줄 문단: \newpage (1.4) 와 [TOC] (1.8)

    fn special_paragraph(&mut self, tree: &mut Tree, p: NodeId) {
        let [line] = tree[p].lines[..] else { return };
        let v = line.value(&self.src);
        let v = trim_space(&v);
        let kind = if v == br"\newpage" {
            &PAGE_BREAK
        } else if equal_fold(v, "[TOC]") && !has_child(tree, p, NodeKind::LINK) {
            self.toc_placed = true;
            &TOC_NAV
        } else if v == b". . ." {
            &PAUSE
        } else {
            return;
        };
        let Some(parent) = tree.parent(p) else { return };
        let repl = new_plain(tree, kind);
        tree.set_pos(repl, tree.pos(p));
        tree.replace_child(parent, p, repl);
    }
}

/// 경고에 담을 HTML 을 한 줄 40자로 줄인다.
pub(crate) fn clip(s: &[u8]) -> Vec<u8> {
    let s = fields(s).join(&b' ');
    clip_runes(&s, 40).map_or(s, |c| cat![c, "…"])
}

// ---- 알림 (1.6)

static ALERT_MARK: LazyLock<Regex> =
    LazyLock::new(|| fold_re(r"^\[!(note|tip|important|warning|caution|todo|question)\](?:[ \t]+(\S.*))?$"));
/// 소문자로 바꾼 종류다. 끝의 것은 Go 의 `(?i)` 가 받지만 `ToLower` 가 바꾸지 않는 글자다.
const ALERT_TYPES: [&str; 8] = ["note", "tip", "important", "warning", "caution", "todo", "question", "queſtion"];

impl State {
    /// 첫 줄이 `[!NOTE]` 로 시작하는 인용을 알림으로 바꾼다. 표시는 지우고, 표시 뒤 같은 줄에 글이 있으면(빈칸으로 띄운다)
    /// 그 줄의 인라인을 제목(`ALERT_HEADING`)으로 옮긴다. 표시에 글이 붙은 꼴(`[!NOTE]글`·`[!NOTE]-`)은 인용 그대로다.
    /// `raw_inline`(인라인 HTML 거르기) 뒤에 부른다.
    fn alert(&mut self, tree: &mut Tree, q: NodeId) {
        let src = self.src.clone();
        let Some(p) = tree.first_child(q).filter(|&p| tree.kind(p) == NodeKind::PARAGRAPH) else { return };
        let Some(&first) = tree[p].lines.first() else { return };
        let line = first.value(&src);
        let text = to_string(trim_space(&line));
        let Some(m) = ALERT_MARK.captures(&text) else { return };
        let typ = to_lower(m[1].as_bytes());
        let Some(alert_type) = ALERT_TYPES.into_iter().find(|t| t.as_bytes() == typ) else { return };
        // 표시를 덮는 인라인이 모두 글자일 때만(링크 정의로 [!note] 가 링크가 된 경우는 알림이 아니다)
        let mark_end = first.start + index_byte(&line, b']').map_or(0, |i| i as isize + 1);
        let mut at = tree.first_child(p);
        loop {
            let Some(t) = at.and_then(|c| tree[c].text()) else { return };
            if t.segment.stop >= mark_end {
                break;
            }
            at = at.and_then(|c| tree.next_sibling(c));
        }
        let mut h = None;
        if m.get(2).is_none() {
            while let Some(c) = tree.first_child(p).filter(|&c| tree[c].text().is_some_and(|t| t.segment.start < first.stop)) {
                tree.remove_child(p, c);
            }
        } else {
            let mut cut = mark_end;
            while cut < first.stop && matches!(src[cut as usize], b' ' | b'\t') {
                cut += 1;
            }
            cut_front(tree, p, tree.first_child(p), cut);
            // 제목은 표시 줄 하나다. 맨 위 인라인의 줄 끝에는 늘 줄바꿈 표시를 단 글자 노드가 온다(빈 것이라도) — 표시 줄 안에 그것이 없으면
            // 그 줄에서 연 서식(강조·코드)이 다음 줄로 이어진 것이라 제목으로 떼지 못한다. 그때는 제목 없는 알림이고 그 줄 글은 본문이다.
            let end = if tree[p].lines.len() == 1 {
                tree.last_child(p) // 제목의 마지막 인라인
            } else {
                let brk = |&c: &NodeId| tree[c].text().is_some_and(|t| t.soft_line_break || t.hard_line_break);
                tree.children(p).find(brk).filter(|&c| tree[c].text().is_some_and(|t| t.segment.start < first.stop))
            };
            if let Some(end) = end {
                let head = new_plain(tree, &ALERT_HEADING);
                while let Some(c) = tree.first_child(p) {
                    tree.append_child(head, c);
                    if c == end {
                        break;
                    }
                }
                if let Some(t) = tree[end].text_mut() {
                    (t.soft_line_break, t.hard_line_break) = (false, false);
                }
                // 허용 인라인 HTML 의 짝(`raw_inline`)은 부모마다 본다 — 제목과 본문으로 갈린 짝(<u>제목 ⏎ 본문</u>)은 둘 다 버린다
                self.raw_inline(tree, head);
                self.raw_inline(tree, p);
                // 표시 뒤가 줄바꿈 표시(\)뿐이면 제목이 없는 것이다
                let blank = tree.children(head).all(|c| space_only(tree, c, &src));
                h = (!blank).then_some(head);
            }
        }
        if !tree.has_children(p) {
            tree.remove_child(q, p);
        }
        let a = tree.new_ext(&ALERT, NodeType::Block, false, Alert { alert_type });
        tree.set_pos(a, tree.pos(q));
        if let Some(h) = h {
            tree.append_child(a, h);
        }
        for c in tree.children(q).collect::<Vec<_>>() {
            tree.append_child(a, c);
        }
        if let Some(parent) = tree.parent(q) {
            tree.replace_child(parent, q, a);
        }
    }
}

/// 공백뿐인 글자 노드인지다.
fn space_only(tree: &Tree, n: NodeId, src: &[u8]) -> bool {
    tree[n].text().is_some_and(|t| trim_space(&t.segment.value(src)).is_empty())
}

// ---- 이미지 width·슬라이드 배치·그림 (1.7)

/// 그림 하나의 판정이다.
#[derive(Clone, Debug, Default)]
pub(crate) struct ImageInfo {
    pub kind: UrlKind,
    pub width: String,
    // 슬라이드 그림 배치: place 는 "" · "fit" · "left" · "right" · "full"(배경), fill 은 .fill(분할 패널·배경을 cover 로),
    // split 은 그림:글 비율(`SPLIT_RATIOS` 의 값, ""이면 1:1). no_alt 는 alt 가 Deckset 배치 키워드였다는 것 — 대체 글 대신 배치 지시라
    // alt 를 비운다.
    pub place: &'static str,
    pub fill: bool,
    pub split: &'static str,
    pub no_alt: bool,
    /// 목적지가 YouTube 동영상 주소인 그림이다(youtube.rs) — 대표 그림 + 링크 블록으로 낸다. 링크 안의 그림은 아니다(사용자 링크가 이긴다).
    pub yt: Option<YtVideo>,
    // 그림 여백(imagebox.rs): 처음엔 이미지 속성의 변, `image_boxes` 뒤에는 문서 값과 합친 변이다. box_at 은 변수를 다는
    // 자리 — 없으면 여백을 내지 않는다.
    pub margin: BoxSides,
    pub padding: BoxSides,
    pub box_at: Option<BoxAt>,
    /// 슬라이드의 분할 패널·배경 자리를 가진 그림이다(`slide_splits` 가 맨 위 블록에 data-slide-panel·data-slide-bg 를 단 것).
    pub slot: bool,
}

impl ImageInfo {
    fn is_side(&self) -> bool {
        matches!(self.place, "left" | "right")
    }

    fn is_slot_place(&self) -> bool {
        self.is_side() || self.place == "full"
    }
}

/// 이미지 속성으로 받는 배치 클래스다. 그 밖의 클래스·id 는 경고하고 버린다.
const IMAGE_PLACE_CLASSES: [&str; 5] = ["fit", "fill", "left", "right", "full"];

/// split= 으로 받는 그림:글 비율이다.
const SPLIT_RATIOS: [&str; 5] = ["1:1", "1:2", "1:3", "2:1", "3:1"];

/// Deckset 그림 지시 낱말(`left|right|fit|inline|filtered|original|[0-9]+%`)이다. alt 전체가 이 낱말로만 이루어졌을 때만 배치 지시로 읽는다.
fn deckset_word(w: &[u8]) -> bool {
    matches!(w, b"left" | b"right" | b"fit" | b"inline" | b"filtered" | b"original")
        || w.strip_suffix(b"%").is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit))
}

/// alt 글자가 Deckset 지시(낱말만)인지 보고 배치(place, fill)를 정한다. `None` 이면 지시가 아니다(보통 대체 글).
/// 받는 꼴: left·right → 분할 패널 cover, left fit·right fit(차례 무관) → 분할 패널 contain, fit 단독 → 배경 contain(.full),
/// inline → 보통 그림. 그 밖의 지시 낱말 조합(filtered·original·N% 등)은 `Some(None)` — 경고하고 보통 그림으로 둔다.
fn deckset_alt(alt: &[u8]) -> Option<Option<(&'static str, bool)>> {
    let mut words = fields(alt);
    if words.is_empty() || !words.iter().all(|w| deckset_word(w)) {
        return None;
    }
    words.sort_unstable();
    Some(match words.join(&b' ').as_slice() {
        b"left" => Some(("left", true)),
        b"right" => Some(("right", true)),
        b"fit left" => Some(("left", false)),
        b"fit right" => Some(("right", false)),
        b"fit" => Some(("full", false)),
        b"inline" => Some(("", false)),
        _ => None,
    })
}

impl State {
    fn image(&mut self, tree: &mut Tree, img: NodeId) {
        let line = self.lines.line(tree.pos(img));
        let Some(dest) = tree[img].link().map(|l| l.destination.clone()) else { return };
        let mut info = ImageInfo { kind: classify_image(&dest), ..ImageInfo::default() };
        if info.kind == UrlKind::Remote && !inside(tree, img, NodeKind::LINK) {
            info.yt = parse_youtube(&dest);
        }
        if info.kind == UrlKind::Blocked {
            self.warn(line, WARN_UNSAFE_URL, cat!["막은 이미지 주소: ", clip(&dest)]);
        }
        self.image_attrs(tree, img, line, &mut info);
        // YouTube 블록은 대표 그림이 원격일 때만(poster= 가 없을 때) 알린다 — poster 는 {…} 에서 읽으므로 끝에서 본다
        let poster = info.yt.as_ref().is_some_and(|yt| !yt.poster.is_empty());
        if info.kind == UrlKind::Remote && !self.opts.allow_remote_images && !poster {
            let msg = if info.yt.is_some() {
                "불러오지 않은 YouTube 대표 그림(i.ytimg.com — poster= 로 로컬 그림을 줄 수 있음): "
            } else {
                "불러오지 않은 원격 이미지: "
            };
            self.warn(line, WARN_REMOTE_IMAGE, cat![msg, clip(&dest)]);
        }
        // YouTube 블록은 배경 그림(.full·Deckset fit 단독)이 되지 않는다 — 글 아래 깔린 플레이어는 누를 수 없다. 배치를 다 읽은 뒤
        // 경고하고 제자리 .fit 으로 둔다
        if info.yt.is_some() && info.place == "full" {
            self.warn(line, WARN_BAD_ATTRIBUTE, "YouTube 블록은 배경 그림(.full)이 되지 않아 제자리 .fit 으로 둠");
            (info.place, info.fill) = ("fit", false);
        }
        self.images.insert(img, info);
    }

    /// 그림의 alt(Deckset 지시)와 바로 뒤의 {…} 를 읽는다.
    fn image_attrs(&mut self, tree: &mut Tree, img: NodeId, line: usize, info: &mut ImageInfo) {
        let src = self.src.clone();
        // Deckset 호환: alt 가 지시 낱말로만 이루어졌으면 배치 지시다. 아래 {…} 의 배치 클래스가 있으면 그쪽이 이긴다.
        // 안에 든 이미지의 설명이 있으면 지시가 아니다.
        let alt = alt_text(tree, img, &src);
        if let Some(known) = deckset_alt(&alt).filter(|_| alt == plain_text(tree, img, &src)) {
            info.no_alt = true;
            match known {
                Some((place, fill)) => (info.place, info.fill) = (place, fill),
                None => {
                    let msg = format!(
                        "Deckset 그림 지시 {} 는 받지 않아 보통 그림으로 둠(받는 것: left·right·left fit·right fit·fit·inline)",
                        quote(&alt)
                    );
                    self.warn(line, WARN_BAD_ATTRIBUTE, msg);
                }
            }
        }
        if self.opts.require_figure_desc && (trim_space(&alt).is_empty() || info.no_alt) && !in_image(tree, img) {
            // 게시용 검사(`Options::require_figure_desc`) — 렌더가 alt 로 내는 글이 없는 그림: alt 가 비었거나 공백뿐,
            // 또는 Deckset 지시 낱말뿐이라 alt 를 비우는 것(no_alt). 렌더는 그대로다. 다른 이미지의 alt 안에 든 이미지
            // (![바깥 ![](b.png)](a.png) 의 b.png)는 렌더되지 않으므로(render.rs 가 바깥 이미지의 자식을 걷지 않는다) 보지 않는다
            let msg = "그림에 설명이 없음 — ![설명](경로) 의 대괄호 안에 설명을 적는다(Deckset 배치는 {.fit} 같은 속성으로)";
            self.warn(line, WARN_FIGURE_NO_DESC, msg);
        }
        // 바로 뒤의 {…} (Pandoc link_attributes). 글자 노드가 쪼개져 있을 수 있어 이어 붙여 본다.
        let next = tree.next_sibling(img);
        let Some(seg) = next.and_then(|t| tree[t].text()).map(|t| t.segment) else { return };
        if seg.is_empty() || src[seg.start as usize] != b'{' {
            return;
        }
        let mut acc: Vec<u8> = Vec::new();
        let mut end = None;
        for c in std::iter::successors(next, |&c| tree.next_sibling(c)) {
            let Some(t) = tree[c].text().filter(|t| t.segment.start == seg.start + acc.len() as isize) else { break };
            acc.extend_from_slice(&t.segment.value(&src));
            end = index_byte(&acc, b'}');
            if end.is_some() || t.soft_line_break || t.hard_line_break {
                break;
            }
        }
        let Some(end) = end else { return };
        let a = match parse_attrs(&acc[1..end]) {
            Ok(a) => a,
            Err(e) => {
                self.warn(line, WARN_BAD_ATTRIBUTE, format!("이미지 속성을 읽지 못해 글자로 둠: {e}"));
                return;
            }
        };
        if let Some(w) = a.get("width") {
            match css_length(w) {
                Some(css) => info.width = css,
                None => {
                    self.warn(line, WARN_BAD_ATTRIBUTE, format!("이미지 width {} 는 길이 형식이 아니라 버림", quote(w)));
                }
            }
        }
        self.image_place(line, info, &a);
        info.margin = self.image_box_attrs(line, &a, "margin");
        info.padding = self.image_box_attrs(line, &a, "padding");
        let is_yt = info.yt.is_some();
        if let (Some(p), Some(yt)) = (a.get("poster"), &mut info.yt) {
            if classify_image(p) == UrlKind::Ok {
                yt.poster = p.to_vec();
            } else {
                let msg = format!("YouTube poster {} 는 로컬 그림(상대 경로·data:image)이 아니라 버림", quote(&clip(p)));
                self.warn(line, WARN_BAD_ATTRIBUTE, msg);
            }
        }
        // 노트 밖의 .speaker 는 speaker-exposed 가 알렸다(speakerexposed.rs)
        let bad_class = |c: &String| {
            !IMAGE_PLACE_CLASSES.contains(&c.as_str()) && (self.speaker_pass || !equal_fold(c.as_bytes(), "speaker"))
        };
        let bad_key = |k: &str| !matches!(k, "width" | "split") && !is_box_key(k) && (k != "poster" || !is_yt);
        if !a.id.is_empty() || a.unnumbered || a.classes.iter().any(bad_class) || a.data.iter().any(|(k, _)| bad_key(k)) {
            let msg = "이미지 속성은 width·split·margin·padding(-x·-y·-top·-right·-bottom·-left 포함, YouTube 그림은 poster 도)과 클래스 .fit·.fill·.left·.right·.full 만 받아 나머지는 버림";
            self.warn(line, WARN_BAD_ATTRIBUTE, msg);
        }
        if let Some(parent) = tree.parent(img) {
            cut_front(tree, parent, next, seg.start + end as isize + 1);
        }
    }

    /// 이미지 속성의 배치 클래스·split 을 읽는다. 배치 클래스(.fit·.left·.right·.full)가 있으면 Deckset alt
    /// 지시를 통째로 덮는다(.fill 도 속성에 적힌 것만). 배치 클래스 없이 .fill 만 있으면 alt 지시의 분할·배경 그림에 더한다. .left·.right·
    /// .full 을 둘 이상 적으면 먼저 적힌 쪽 + 경고, 그 셋 가운데 하나가 있으면 .fit 은 겹친 뜻이라 경고 없이 버린다.
    /// .fill 은 분할 그림(.left·.right)과 배경(.full)에만, split 은 분할 그림에만 뜻이 있어 그 밖에서는 경고하고 버린다. split 이 받는
    /// 비율이 아니면 경고하고 1:1.
    fn image_place(&mut self, line: usize, info: &mut ImageInfo, a: &Attrs) {
        let mut side = "";
        for c in a.classes.iter().filter_map(|c| ["left", "right", "full"].into_iter().find(|s| c == s)) {
            if side.is_empty() {
                side = c;
            } else if c != side {
                let msg = format!("이미지 배치 .left·.right·.full 은 하나만 — 먼저 적은 .{side} 를 씀");
                self.warn(line, WARN_BAD_ATTRIBUTE, msg);
            }
        }
        let fill = a.has("fill");
        if !side.is_empty() {
            (info.place, info.fill) = (side, fill);
        } else if a.has("fit") {
            (info.place, info.fill) = ("fit", false);
        } else if fill && info.is_slot_place() {
            info.fill = true;
        }
        if fill && !info.is_slot_place() {
            self.warn(line, WARN_BAD_ATTRIBUTE, "이미지 .fill 은 .left·.right·.full 과 함께만 받아 버림");
        }
        let Some(split) = a.get("split") else { return };
        if !info.is_side() {
            self.warn(line, WARN_BAD_ATTRIBUTE, "이미지 split 은 .left·.right 와 함께만 받아 버림");
            return;
        }
        match SPLIT_RATIOS.into_iter().find(|r| r.as_bytes() == split) {
            None => {
                let msg = format!("이미지 split {} 는 1:1·1:2·1:3·2:1·3:1 이 아니라 1:1 로 둠", quote(split));
                self.warn(line, WARN_BAD_ATTRIBUTE, msg);
            }
            Some("1:1") => {}
            Some(r) => info.split = r,
        }
    }
}

fn inside(tree: &Tree, n: NodeId, kind: NodeKind) -> bool {
    std::iter::successors(tree.parent(n), |&p| tree.parent(p)).any(|p| tree.kind(p) == kind)
}

/// 그림이 다른 이미지의 alt 안에 있는지다 — 그런 그림은 HTML 에 나가지 않는다(렌더는 바깥 이미지의 자식을 걷지 않고,
/// 바깥 이미지의 alt 를 만들 때도 건너뛴다 — headings.rs `inline_text`).
pub(crate) fn in_image(tree: &Tree, n: NodeId) -> bool {
    inside(tree, n, NodeKind::IMAGE)
}

impl State {
    /// 분할 그림(.left·.right)의 패널 여부와 배경 그림(.full)의 배경 여부, 가로 배치(fit-row)를 정한다
    /// (판정은 여기서만 하고 slides.js 는 표시된 블록만 옮긴다).
    ///  0. 가로 배치: 맨 위 문단이 .fit 그림 2장 이상만으로 되어 있으면 class fit-row 를 단다(`fit_row`). 아래 1·2 에서 .fit 으로 바뀌기 전의
    ///     배치로 본다 — 분할·배경 그림이 섞인 문단은 가로 배치가 아니다(경고).
    ///  1. 패널·배경 후보는 맨 위 블록이 그 그림 하나뿐인 것 — 그림 하나뿐인 그림(Figure, 캡션은 함께)과 그림 하나만 감싼 링크 하나뿐인
    ///     문단(`slot_image`). 그 밖(목록·인용·다단·상자·글과 섞인 문단·제목·노트·각주 안)의 분할·배경 그림은 경고하고 제자리 .fit 으로 둔다.
    ///  2. 그림 자리(패널 또는 배경)는 슬라이드당 하나 — 먼저 적은 후보가 자리를 갖고, 두 번째부터는 종류와 상관없이 경고하고 .fit.
    ///     자리를 가진 후보의 맨 위 블록에 data-slide-panel(분할) 또는 data-slide-bg(배경)를 단다(slides.js takeSlot 이 그 블록을 옮긴다).
    ///
    /// 슬라이드는 slides.js groups 가 렌더된 맨 위 블록을 보는 분기를 같은 차례로 옮겨 가른다(lvl 은 frontmatter slides.level, 없으면
    /// `slide_level` — 화면이 받는 값과 같다): 목차 자리(TOC_NAV)·할 일 모음 자리(TODOS_NAV)·class notes 블록은 건너뛰고, 쪽 나눔·가로줄·class
    /// page-break 블록(:::page-break 컨테이너, {.page-break} 제목)·슬라이드 단계 이하의 제목은 경계, 각주 목록·class footnotes 블록은 앞뒤가
    /// 경계인 제 슬라이드, 그 밖은 지금 슬라이드의 본문이다.
    fn slide_splits(&mut self, tree: &mut Tree, doc: NodeId) {
        let mut lvl = slide_level(tree, doc);
        if let Some(l) = self.meta.slides.as_ref().map(|s| s.level).filter(|l| *l > 0) {
            lvl = l as usize;
        }
        let tops: Vec<NodeId> = tree.children(doc).collect();
        for &c in &tops {
            if tree.kind(c) == NodeKind::PARAGRAPH {
                self.fit_row(tree, c);
            }
        }
        let cands: HashSet<NodeId> = tops.iter().filter_map(|&c| self.slot_image(tree, c)).collect();
        for img in collect(tree, doc, |k| k == NodeKind::IMAGE) {
            let Some(info) = self.images.get(&img).filter(|i| !cands.contains(&img) && i.is_slot_place()) else { continue };
            let msg = if info.is_side() {
                "분할 그림(.left·.right)은 그림 하나뿐인 줄에서만 패널 — 이 그림은 제자리 .fit 으로 둠"
            } else {
                "배경 그림(.full)은 그림 하나뿐인 줄에서만 배경 — 이 그림은 제자리 .fit 으로 둠"
            };
            self.set_fit(tree, img, msg);
        }
        let skip = [TOC_NAV.kind(), TODOS_NAV.kind()];
        let breaks = [NodeKind::THEMATIC_BREAK, PAGE_BREAK.kind(), NodeKind::FOOTNOTE_LIST];
        let mut seen = ""; // 이 슬라이드의 그림 자리를 가진 종류 — "" · "panel" · "bg"
        for c in tops {
            let kind = tree.kind(c);
            let classes = self.top_classes(tree, c);
            let has = |name: &str| classes.contains(&name.as_bytes());
            if skip.contains(&kind) || has("notes") {
                continue;
            }
            let opens = kind == NodeKind::HEADING && lvl > 0 && heading_level(tree, c) <= lvl;
            if breaks.contains(&kind) || has("page-break") || opens || has("footnotes") {
                seen = ""; // 각주는 제 슬라이드 — 안에 후보가 없고 뒤는 새 슬라이드다
                continue;
            }
            let Some(img) = self.slot_image(tree, c) else { continue };
            let Some(info) = self.images.get_mut(&img) else { continue };
            let (kind, attr) = if info.place == "full" { ("bg", "data-slide-bg") } else { ("panel", "data-slide-panel") };
            let msg = match (seen, kind) {
                ("", _) => {
                    info.slot = true;
                    seen = kind;
                    tree[c].set_attribute(attr.as_bytes(), "1");
                    continue;
                }
                ("panel", "panel") => "분할 그림(.left·.right)은 슬라이드당 하나 — 이 그림은 .fit 으로 둠",
                ("bg", "bg") => "배경 그림(.full)은 슬라이드당 하나 — 이 그림은 .fit 으로 둠",
                _ => "분할 그림과 배경 그림은 합쳐 슬라이드당 하나 — 먼저 적은 쪽을 쓰고 이 그림은 .fit 으로 둠",
            };
            self.set_fit(tree, img, msg);
        }
    }

    /// 분할·배경이 되지 못한 그림을 경고하고 제자리 .fit 으로 둔다.
    fn set_fit(&mut self, tree: &Tree, img: NodeId, msg: &str) {
        self.warn(self.lines.line(tree.pos(img)), WARN_BAD_ATTRIBUTE, msg);
        if let Some(info) = self.images.get_mut(&img) {
            (info.place, info.fill, info.split) = ("fit", false, "");
        }
    }

    /// 맨 위 문단 p 가 .fit 그림 2장 이상만으로 되어 있으면(그림 하나만 감싼 링크도 그림 한 장, 사이에는 빈 글자·줄바꿈만)
    /// class fit-row 를 단다(slides.js·pager.js 가 같은 높이로 가로에 늘어놓는다. 문서에는 규칙이 없어 지금과 같은 문단이다).
    /// .fit 그림이 2장 이상인데 다른 것(글·서식·다른 배치의 그림·.fit 아닌 그림)이 섞였으면 경고하고 그대로 둔다(각 그림은 제자리 .fit).
    /// .fit 그림 가운데 YouTube 블록이 있어도 경고하고 그대로 둔다.
    fn fit_row(&mut self, tree: &mut Tree, p: NodeId) {
        let is_fit = |n: NodeId| self.images.get(&n).is_some_and(|i| i.place == "fit");
        let mut fits = collect(tree, p, |k| k == NodeKind::IMAGE);
        fits.retain(|&n| is_fit(n));
        if fits.len() < 2 {
            return;
        }
        let line = self.lines.line(tree.pos(p));
        if fits.iter().any(|n| self.images[n].yt.is_some()) {
            // YouTube 블록은 가로 배치에 넣지 않는다 — 누르면 대표 그림 자리가 플레이어로 바뀌어 줄의 같은 높이가 깨진다
            self.warn(line, WARN_BAD_ATTRIBUTE, "가로 배치에는 YouTube 블록을 넣지 않음 — 각 그림을 제자리 .fit 으로 둠");
            return;
        }
        let pure = tree.children(p).all(|k| match tree.kind(k) {
            NodeKind::TEXT => space_only(tree, k, &self.src),
            NodeKind::IMAGE => is_fit(k),
            NodeKind::LINK => sole_child(tree, k, &self.src).is_some_and(is_fit),
            _ => false,
        });
        if !pure {
            let msg = "가로 배치는 .fit 그림만 든 문단만 — 글·다른 그림이 섞여 각 그림을 제자리 .fit 으로 둠";
            self.warn(line, WARN_BAD_ATTRIBUTE, msg);
            return;
        }
        tree[p].set_attribute(&b"class"[..], "fit-row");
    }

    /// 맨 위 블록 c 가 분할 그림(.left·.right)이나 배경 그림(.full) 하나뿐이면 그 그림이다:
    /// 그림(Figure)의 자식이 이미지 하나(+ Figure: 캡션)이거나, 문단의 내용이 링크 하나이고 그 링크의 내용이 이미지 하나인 것. 빈 글자
    /// (속성을 떼고 남은 공백)는 세지 않는다.
    fn slot_image(&self, tree: &Tree, c: NodeId) -> Option<NodeId> {
        let img = if tree.kind(c) == FIGURE.kind() {
            let mut kids = tree.children(c).filter(|&k| tree.kind(k) != FIGURE_CAPTION.kind());
            kids.next().filter(|_| kids.next().is_none())?
        } else if tree.kind(c) == NodeKind::PARAGRAPH {
            linked_image(tree, c, &self.src)?
        } else {
            return None;
        };
        self.images.get(&img).filter(|i| i.is_slot_place()).map(|_| img)
    }

    /// 맨 위 블록이 렌더될 때 갖는 class 다 — slides.js groups 가 class 로 고르는 분기(.notes·.page-break·.footnotes)를
    /// 같게 보려고 쓴다. 컨테이너는 이름과 클래스, 제목은 `process_headings` 가 남긴 class 다.
    fn top_classes<'a>(&'a self, tree: &'a Tree, n: NodeId) -> Vec<&'a [u8]> {
        match container(tree, n) {
            Some(c) => c.classes(),
            None => self.headings.get(&n).iter().flat_map(|i| &i.classes).map(String::as_bytes).collect(),
        }
    }
}

/// 문단의 내용이 링크 하나이고 그 링크의 내용이 이미지 하나이면 그 이미지다.
fn linked_image(tree: &Tree, p: NodeId, src: &[u8]) -> Option<NodeId> {
    let l = sole_child(tree, p, src).filter(|&l| tree.kind(l) == NodeKind::LINK)?;
    sole_child(tree, l, src).filter(|&i| tree.kind(i) == NodeKind::IMAGE)
}

/// n 의 자식 가운데 빈 글자가 아닌 것이 하나뿐이면 그것이다.
pub(crate) fn sole_child(tree: &Tree, n: NodeId, src: &[u8]) -> Option<NodeId> {
    let mut rest = tree.children(n).filter(|&k| !space_only(tree, k, src));
    rest.next().filter(|_| rest.next().is_none())
}

/// 번호 목록(`<ol>`)에 가장 큰 번호의 자릿수 class(ol-d2 … ol-d9)를 단다. 가장 큰 번호 = 시작 번호 + 항목 수 − 1.
/// 번호(::marker)는 목록 바깥 들여쓰기 칸에 그려지고 쪽 본문 상자가 그 밖을 잘라 내므로, base.css 가 이 class 에서만 들여쓰기를
/// 자릿수만큼 넓힌다. 한 자리(9 이하)는 class 가 없어 모양이 그대로다. 아홉 자리 이상은 ol-d9 하나다(goldmark 의 시작 번호는
/// 아홉 자리까지). 글머리 목록은 대상이 아니다. 중첩 목록은 목록마다 따로 센다. 쪽을 넘어 나뉜 뒷조각(pager.js splitList)은
/// 원래 목록을 얕게 복제해 class 가 그대로 남는다 — 뒷조각의 번호도 같은 가장 큰 번호 이하다.
fn ol_digits(tree: &mut Tree, l: NodeId) {
    let Some(start) = tree[l].list().filter(|l| l.is_ordered()).map(|l| l.start) else { return };
    let n = tree.children(l).filter(|&c| tree.kind(c) == NodeKind::LIST_ITEM).count() as isize;
    let d = (start + n - 1).max(0).to_string().len();
    if d < 2 {
        return;
    }
    let class = format!("ol-d{}", d.min(9));
    let old = tree[l].attribute(b"class").and_then(|v| v.as_bytes()).filter(|v| !v.is_empty());
    let class = old.map_or_else(|| class.clone().into_bytes(), |v| cat![v, " ", class]);
    tree[l].set_attribute(&b"class"[..], class);
}

/// from 부터 이어지는 글자 노드에서 cut 앞부분을 지운다.
fn cut_front(tree: &mut Tree, parent: NodeId, from: Option<NodeId>, cut: isize) {
    let mut at = from;
    while let Some(c) = at {
        let next = tree.next_sibling(c);
        let Some(t) = tree[c].text_mut() else { return };
        if t.segment.stop <= cut && !t.soft_line_break && !t.hard_line_break {
            tree.remove_child(parent, c);
            at = next;
            continue;
        }
        if t.segment.start < cut {
            t.segment = t.segment.with_start(cut.min(t.segment.stop));
        }
        return;
    }
}

/// 이미지의 title 로 정한 캡션을 단 빈 그림이다.
fn new_figure(tree: &mut Tree, img: NodeId, pos: isize) -> NodeId {
    let caption = tree[img].link().and_then(|l| l.title.as_ref()).map(|t| inline_value(t)).unwrap_or_default();
    let f = tree.new_ext(&FIGURE, NodeType::Block, false, Figure { caption });
    tree.set_pos(f, pos);
    f
}

/// 이미지 하나만 있는 문단을 그림으로 바꾼다. 캡션은 title 이다(alt 는 쓰지 않는다).
/// 만든 그림을 돌려준다 — 그림 캡션 문단(`figure_caption`)이 이어서 본다.
fn figure(tree: &mut Tree, p: NodeId, src: &[u8]) -> Option<NodeId> {
    let img = sole_child(tree, p, src).filter(|&i| tree.kind(i) == NodeKind::IMAGE)?;
    let parent = tree.parent(p)?;
    let f = new_figure(tree, img, tree.pos(p));
    tree.append_child(f, img);
    tree.remove_children(p);
    tree.replace_child(parent, p, f);
    Some(f)
}

/// 그림 하나만 감싼 링크 하나뿐인 문단(링크 단 그림 한 줄 — `[![](a.png)](url)`)에 class img-link 를 단다.
/// 판정은 분할 패널 후보(`slot_image`)의 문단 꼴과 같다 — 빈 글자는 세지 않는다. 문단(노드 종류)은 그대로 두고 HTML 출력의 class 만 더한다:
/// base.css 가 이 문단의 그림에 그림 테두리(--img-border)를 두른다(figure 와 같은 대접 — 문장 속 그림이 아니다). 사용자가 쓰는 어휘가 아니다.
fn img_link(tree: &mut Tree, p: NodeId, src: &[u8]) {
    if linked_image(tree, p, src).is_some() {
        tree[p].set_attribute(&b"class"[..], "img-link");
    }
}

// ---- 그림 캡션 문단·표 캡션 (1.7)

/// 표 캡션 문단의 접두다. 그림의 것과는 섞지 않는다 — 표 편집기(`table_at`)가 이쪽을 쓴다.
const TABLE_CAPTION_WORDS: [&str; 3] = ["Table:", "table:", ":"];
const FIGURE_CAPTION_WORDS: [&str; 2] = ["Figure:", "figure:"];

/// 줄 v 가 `^[ \t]*(?:접두)[ \t]*` 에 맞으면 접두가 끝난 자리다.
fn caption_prefix(v: &[u8], words: &[&str]) -> Option<usize> {
    let blanks = |v: &[u8]| v.iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
    let lead = blanks(v);
    let word = words.iter().find(|w| v[lead..].starts_with(w.as_bytes()))?.len();
    Some(lead + word + blanks(&v[lead + word..]))
}

/// 표 캡션 문단의 첫 줄이면 접두가 끝난 자리다.
pub(crate) fn table_caption_prefix(v: &[u8]) -> Option<usize> {
    caption_prefix(v, &TABLE_CAPTION_WORDS)
}

/// p 가 캡션 문단이면 접두 다음의 원문 위치다.
fn caption_cut(tree: &Tree, p: NodeId, src: &[u8], words: &[&str]) -> Option<isize> {
    let first = tree[p].lines.first().filter(|_| tree.kind(p) == NodeKind::PARAGRAPH)?;
    Some(first.start + caption_prefix(&first.value(src), words)? as isize)
}

/// n 바로 다음의 캡션 문단을 kind 노드로 바꾼 것이다(아직 어디에도 달지 않았다). 접두를 떼고 문단의 인라인을 통째로 옮기므로
/// 서식이 살고 여러 줄 캡션도 그대로 담긴다.
fn take_caption(tree: &mut Tree, n: NodeId, src: &[u8], words: &[&str], kind: &goldmark::ast::ExtKind) -> Option<NodeId> {
    let p = tree.next_sibling(n)?;
    let cut = caption_cut(tree, p, src, words)?;
    let first = tree.first_child(p).filter(|&t| tree[t].text().is_some())?;
    cut_front(tree, p, Some(first), cut);
    let c = new_plain(tree, kind);
    tree.move_children(p, c);
    tree.detach(p);
    Some(c)
}

/// 문단의 마지막 줄이 이미지 하나뿐이고(앞 줄과 줄바꿈으로 갈린) 다음 문단이
/// Figure: 캡션이면, 그 줄을 떼어 문단 뒤에 그림으로 만든다 — 문장 아래 줄에 붙인 그림에도 캡션을 달 수
/// 있게 한다. 떼어 낸 그림은 이미지의 원문 줄을 위치로 갖는다(최상위면 data-line 이 된다). 마지막 줄에 글이 섞였거나(글
/// ![a](b)) 문단이 한 줄이면 그대로 둔다(`None`) — 한 줄 그림 문단은 `figure` 가 먼저 그림으로 만든다.
fn split_trailing_image(tree: &mut Tree, p: NodeId, src: &[u8]) -> Option<NodeId> {
    caption_cut(tree, tree.next_sibling(p)?, src, &FIGURE_CAPTION_WORDS)?;
    let kids: Vec<NodeId> = tree.children(p).collect();
    // 줄바꿈이 아니고 공백뿐인 글자 노드
    let space = |n: NodeId| space_only(tree, n, src) && tree[n].text().is_some_and(|t| !t.soft_line_break && !t.hard_line_break);
    let i = kids.iter().rposition(|&n| !space(n))?; // 이미지 뒤 공백
    let img = Some(kids[i]).filter(|&n| tree.kind(n) == NodeKind::IMAGE)?;
    let i = kids[..i].iter().rposition(|&n| !space(n))?; // 이미지 앞 공백
    let br = tree[kids[i]].text_mut().filter(|t| t.soft_line_break || t.hard_line_break)?;
    // 끝 줄바꿈(강제 줄바꿈 꼬리 공백 포함)을 지운다 — 앞 문장은 문단으로 남는다.
    (br.soft_line_break, br.hard_line_break) = (false, false);
    let v = br.segment.value(src);
    let tail = v.len() - trim_right(&v, b" \t").len();
    if tail > 0 {
        br.segment = br.segment.with_stop(br.segment.stop - tail as isize);
    }
    let f = new_figure(tree, img, tree.pos(img));
    for &n in &kids[i + 1..] {
        tree.remove_child(p, n);
    }
    tree.append_child(f, img);
    let parent = tree.parent(p)?;
    tree.insert_after(parent, p, f);
    Some(f)
}

/// 그림 바로 다음의 Figure: 문단을 `<figcaption>` 으로 옮긴다(`table_caption` 과 같은 꼴). 캡션 문단이 있으면
/// 이미지 title 캡션보다 우선한다(렌더가 FIGURE_CAPTION 자식이 있으면 title 캡션을 내지 않는다).
fn figure_caption(tree: &mut Tree, f: NodeId, src: &[u8]) {
    if let Some(c) = take_caption(tree, f, src, &FIGURE_CAPTION_WORDS, &FIGURE_CAPTION) {
        tree.append_child(f, c);
    }
}

/// 표 바로 다음의 Table: · : 문단을 `<caption>` 으로 옮긴다.
fn table_caption(tree: &mut Tree, t: NodeId, src: &[u8]) {
    if let Some(c) = take_caption(tree, t, src, &TABLE_CAPTION_WORDS, &TABLE_CAPTION) {
        tree.insert_before(t, tree.first_child(t), c);
    }
}

// ---- 링크 (1.9)

/// 링크 하나의 판정이다.
#[derive(Clone, Debug)]
pub(crate) struct LinkInfo {
    pub kind: UrlKind,
    pub href: Vec<u8>,
}

impl State {
    fn link(&mut self, tree: &Tree, n: NodeId) {
        let href = match &tree[n].data {
            NodeData::Link(l) => l.destination.to_vec(),
            NodeData::AutoLink(l) => {
                let url = l.url(&self.src);
                if l.link_type == AutoLinkType::Email && !to_lower(&url).starts_with(b"mailto:") {
                    cat!["mailto:", url]
                } else {
                    url.into_owned()
                }
            }
            _ => Vec::new(),
        };
        let kind = classify_link(&href);
        if kind == UrlKind::Blocked {
            self.warn(self.lines.line(tree.pos(n)), WARN_UNSAFE_URL, cat!["막은 링크 주소: ", clip(&href)]);
        }
        self.links.insert(n, LinkInfo { kind, href });
    }
}
