//! 남은 할 일 모음 `:::todos` 와 todo-left 경고(경고는 [!TODO] 알림만 센다).
//!
//! 모으는 대상은 알림 > [!TODO] 와 체크하지 않은 할 일 목록 항목(- [ ])이다 — 체크한 - [x] 는 뺀다. 노트(:::notes·:::speaker) 안의 것은
//! 목차(headings.rs `in_notes`)처럼 drop_notes 와 상관없이 뺀다. 각주 정의 안의 것도 뺀다([`walk_todos`]). 모음 자리(TodosNav) 자신은
//! 대상이 아니다. 항목은 문서 차례이고, 항목마다 첫 줄 글(인라인 서식은 글자로)·속한 제목 경로(번호 매김이 켜져 있으면 번호 포함)·그 자리
//! id 를 가진다.

use std::collections::HashSet;

use goldmark::ast::{NodeData, NodeId, NodeKind, Tree, Walk, WalkStatus};
use goldmark::renderer::RenderContext;
use goldmark::util::escape_html;

use crate::attrs::Attrs;
use crate::gotext::cat;
use crate::headings::inline_text;
use crate::mdoc::{WARN_BAD_ATTRIBUTE, WARN_DUPLICATE_ID, WARN_TODO_LEFT, WARN_TODOS_BODY};
use crate::nodes::{ALERT_HEADING, Alert, Container, TODOS_NAV, container, new_plain};
use crate::render::HtmlRenderer;
use crate::state::State;

/// 남은 할 일 하나다([`RenderResult::todos`](crate::RenderResult::todos)).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Todo {
    /// [!TODO] 알림이면 참, - [ ] 항목이면 거짓
    pub alert: bool,
    /// 원문 줄(1부터)
    pub line: usize,
    /// 첫 줄 글. 제목도 글도 없는 알림이면 비어 있다
    pub text: Vec<u8>,
    /// 속한 제목 경로(바깥부터) — 「2. 예산」·「2.1 인건비」
    pub path: Vec<Vec<u8>>,
    /// 그 자리 id(todo-k). 문서에 모음 자리가 없거나 발표 문서면 빈 글(id 를 달지 않는다)
    pub id: String,
}

/// 할 일과 그 노드(Alert 또는 ListItem)다.
#[derive(Clone, Debug)]
pub(crate) struct TodoItem {
    pub node: NodeId,
    pub todo: Todo,
}

/// n 아래의 컨테이너들(문서 차례).
pub(crate) fn containers_in(tree: &Tree, n: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut w = Walk::new(n);
    while let Some((c, entering)) = w.next(tree, WalkStatus::Continue) {
        if entering && container(tree, c).is_some() {
            out.push(c);
        }
    }
    out
}

impl State {
    /// `:::todos` 컨테이너를 정리한다 — `notes` 보다 먼저 부르므로 drop_notes 와 상관없이 경고와 판정이 같다.
    /// 노트 class 가 붙은 것(:::todos{.notes}·{.speaker})은 건드리지 않는다 — 노트 뜻이 먼저라 transform.rs `notes` 가 이름과 상관없이
    /// 노트로 정리하고 drop_notes 면 안을 뗀다. 여기서 속성을 먼저 지우면 노트가 본문 모음으로 바뀌어 비공개 글이 나간다.
    /// 몸통(자식 블록)이 있으면 모음으로 바꾸지 않고 보통 컨테이너(`<div class="todos">`)로 두고 경고한다(적은 글을 버리지 않는다).
    /// 속성(class·id·key=value)은 노트처럼 경고와 함께 버린다.
    /// 모음이 될 컨테이너를 돌려준다(노트 안에 있어 drop_notes 가 뗄 것도 함께 — 그래서 할 일 id 를 다는지가 노트 공개와 상관없이 같다).
    pub(crate) fn todos_containers(&mut self, tree: &mut Tree, doc: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        for n in containers_in(tree, doc) {
            let line = self.lines.line(tree.pos(n));
            let has_children = tree.has_children(n);
            let Some(c) = tree.ext_mut::<Container>(n) else { continue };
            if c.name != b"todos" || c.is_note() {
                continue;
            }
            if c.attrs != Attrs::default() || !c.width.is_empty() {
                self.warn(line, WARN_BAD_ATTRIBUTE, ":::todos 에는 class·id·속성을 붙이지 않습니다 — 버림");
                c.attrs = Attrs::default();
                c.width.clear();
            }
            if has_children {
                self.warn(
                    line,
                    WARN_TODOS_BODY,
                    ":::todos 는 빈 컨테이너로 씁니다 — 안에 글이 있어 할 일 모음 대신 보통 상자로 그림",
                );
                continue;
            }
            out.push(n);
        }
        out
    }

    /// 모음이 될 컨테이너 가운데 아직 문서에 붙어 있는 것(drop_notes 가 떼지 않은 것)을 모음 자리로 바꾼다.
    /// 발표(frontmatter slides) 문서에는 모음을 넣지 않는다(spec/slides.md) — 자리를 만들지 않고 컨테이너를
    /// 떼며, 그래서 빈 상자·인용·목록 항목만 남으면 그것도 뗀다(맨 위가 아닌 자리에서도 빈 장이 생기지 않게).
    /// 할 일에 todo-N id 를 다는지를 돌려준다 — 모음이 될 컨테이너가 있으면(노트 안이라 뗀 것도 센다) 참, 발표면 거짓.
    pub(crate) fn place_todos(&self, tree: &mut Tree, cs: &[NodeId]) -> bool {
        let drop = self.meta.slides.is_some();
        for &c in cs {
            if !attached(tree, c) {
                continue;
            }
            if drop {
                drop_emptied(tree, c);
                continue;
            }
            let nav = new_plain(tree, &TODOS_NAV);
            tree.set_pos(nav, tree.pos(c));
            if let Some(p) = tree.parent(c) {
                tree.replace_child(p, c, nav);
            }
        }
        !drop && !cs.is_empty()
    }

    /// 남은 할 일을 문서 차례로 모은다. 알림 판정(transform.rs `alert`) 뒤, 제목 id 배정(`process_headings`) 앞에 부른다.
    /// with_ids 면(문서에 모음 자리가 있으면) k 번째 할 일에 todo-k 를 단다 — 할 일 id 가 이긴다: 노트 밖 할 일의 차례로만 정하고, 겹치는
    /// 다른 id(제목·컨테이너, 본문·노트, 자동·직접 적은 것)는 비킨다(제목은 `process_headings`, 컨테이너는 `finish_todos`). 그래서 공개
    /// 할 일 id 는 drop_notes 와 상관없이 같다. 비킨 id 를 가리키는 문서 안 링크(#todo-1)는 원문 그대로 둔다 — 할 일로 간다.
    pub(crate) fn collect_todos(&mut self, tree: &mut Tree, doc: NodeId, with_ids: bool) {
        for t in walk_todos(tree, doc) {
            if let Found::Todo { node, alert } = t {
                let line = self.block_line(tree, node);
                let text = tree.first_child(node).map(|b| first_line_of(tree, b, &self.src)).unwrap_or_default();
                self.todos.push(TodoItem { node, todo: Todo { alert, line, text, ..Todo::default() } });
            }
        }
        if !with_ids {
            return;
        }
        for (i, it) in self.todos.iter_mut().enumerate() {
            it.todo.id = format!("todo-{}", i + 1);
            self.reserved.insert(it.todo.id.clone());
            if tree.kind(it.node) == NodeKind::LIST_ITEM {
                tree[it.node].set_attribute(&b"id"[..], it.todo.id.clone());
            }
        }
    }

    /// 제목 번호·id 를 정한 뒤(`process_headings`) 할 일마다 속한 제목 경로를 채우고, 할 일 id 와 겹치는 컨테이너 id 를 비키게 하고,
    /// 남은 [!TODO] 알림이 있으면 todo-left 경고 하나를 첫 알림 줄에 낸다(:::todos 유무와 상관없이 — - [ ] 항목은 세지 않는다).
    pub(crate) fn finish_todos(&mut self, tree: &mut Tree, doc: NodeId) {
        let mut stack: Vec<(usize, Vec<u8>)> = Vec::new(); // 제목 단계와 「번호 글」
        let mut i = 0;
        for t in walk_todos(tree, doc) {
            match t {
                Found::Todo { .. } => {
                    self.todos[i].todo.path.extend(stack.iter().map(|(_, label)| label.clone()));
                    i += 1;
                }
                Found::Heading(h) => {
                    let Some(info) = self.headings.get(&h) else { continue };
                    let level = heading_level(tree, h);
                    while stack.last().is_some_and(|(l, _)| *l >= level) {
                        stack.pop();
                    }
                    let label = if info.number.is_empty() { info.text.clone() } else { cat![info.number, " ", info.text] };
                    stack.push((level, label));
                }
            }
        }
        self.yield_container_ids(tree, doc);
        // 경고는 [!TODO] 알림만 센다 — - [ ] 는 모음에는 들지만 일부러 쓴 체크리스트 문서가 경고 0 으로 남게 세지 않는다
        let alerts: Vec<usize> = self.todos.iter().filter(|it| it.todo.alert).map(|it| it.todo.line).collect();
        if let Some(&first) = alerts.first() {
            let msg = format!("남은 할 일 알림 {}개 — 끝낸 일은 [!TODO] 알림을 지웁니다", alerts.len());
            self.warn(first, WARN_TODO_LEFT, msg);
        }
    }

    /// 할 일 id 와 겹치는 컨테이너 id(본문·노트 모두 — 컨테이너 id 는 늘 직접 적은 것)를 「id-1」·「id-2」… 가운데
    /// 어디에도 안 쓰인 것으로 바꾸고 duplicate-id 경고를 낸다(문서 차례). 제목 쪽은 `process_headings` 가 같은 규칙으로 비킨다.
    fn yield_container_ids(&mut self, tree: &mut Tree, doc: NodeId) {
        if self.reserved.is_empty() {
            return;
        }
        let mut all: HashSet<String> = self.reserved.clone();
        all.extend(self.headings.values().map(|h| h.id.clone()));
        let mut hits = Vec::new();
        for n in containers_in(tree, doc) {
            let Some(c) = container(tree, n).filter(|c| !c.attrs.id.is_empty()) else { continue };
            if self.reserved.contains(&c.attrs.id) {
                hits.push(n);
            } else {
                all.insert(c.attrs.id.clone());
            }
        }
        for n in hits {
            let line = self.lines.line(tree.pos(n));
            let Some(c) = tree.ext_mut::<Container>(n) else { continue };
            let id = free_id(&c.attrs.id, &mut all, &HashSet::new());
            let old = std::mem::replace(&mut c.attrs.id, id.clone());
            self.warn(line, WARN_DUPLICATE_ID, format!("컨테이너 id #{old} 가 할 일 id 와 겹침 — #{id} 로 바꿈"));
        }
    }

    /// 할 일 id 가 있을 때 컨테이너가 쓰는 id 가운데 할 일 id 가 아닌 것이다(할 일 id 와 겹친 컨테이너는 `finish_todos` 가
    /// 옮기고 그때 제목 id 를 피한다). `process_headings` 가 비킨 제목 id 를 고를 때 피한다. drop_notes 로 뗀 노트 속 컨테이너는 이미 없다.
    pub(crate) fn container_ids(&self, tree: &Tree, doc: NodeId) -> HashSet<String> {
        if self.reserved.is_empty() {
            return HashSet::new();
        }
        let ids = containers_in(tree, doc).into_iter().filter_map(|n| container(tree, n)).map(|c| c.attrs.id.clone());
        ids.filter(|id| !id.is_empty() && !self.reserved.contains(id)).collect()
    }

    /// 그 노드의 할 일 id 다(없으면 빈 글) — render.rs `alert` 가 쓴다.
    pub(crate) fn todo_id(&self, n: NodeId) -> &str {
        self.todos.iter().find(|it| it.node == n).map_or("", |it| &it.todo.id)
    }
}

pub(crate) fn heading_level(tree: &Tree, h: NodeId) -> usize {
    if let NodeData::Heading { level } = tree[h].data { level } else { 0 }
}

/// n 을 떼고, 그 때문에 빈 조상(노트가 아닌 컨테이너·인용·목록·목록 항목)을 위로 올라가며 함께 뗀다.
/// 노트 컨테이너는 떼지 않는다 — 노트 자리는 drop_notes 와 상관없이 맨 위 블록 구조가 같아야 한다.
fn drop_emptied(tree: &mut Tree, mut n: NodeId) {
    while let Some(p) = tree.parent(n) {
        tree.remove_child(p, n);
        if tree.has_children(p) || !emptiable(tree, p) {
            return;
        }
        n = p;
    }
}

fn emptiable(tree: &Tree, n: NodeId) -> bool {
    match container(tree, n) {
        Some(c) => !c.is_note(),
        None => matches!(tree.kind(n), NodeKind::BLOCKQUOTE | NodeKind::LIST | NodeKind::LIST_ITEM),
    }
}

/// n 이 문서(Document)까지 이어져 있는지다 — drop_notes 가 뗀 노트 안 블록은 조상 사슬이 문서 앞에서 끊긴다.
fn attached(tree: &Tree, n: NodeId) -> bool {
    std::iter::successors(tree.parent(n), |&p| tree.parent(p)).any(|p| tree.kind(p) == NodeKind::DOCUMENT)
}

/// [`walk_todos`] 가 만난 것.
enum Found {
    Todo {
        node: NodeId,
        alert: bool,
    },
    /// 경로를 쌓을 제목
    Heading(NodeId),
}

/// 모음 대상이 되는 할 일 노드와 제목을 문서 차례로 모은다.
/// 건너뛰는 곳: 노트(:::notes·:::speaker — 목차처럼 drop_notes 와 상관없이), 모음 자리(TodosNav), 각주 정의 목록(FootnoteList).
/// 각주 안 할 일은 본문·노트 각주 구분 없이 모으지 않는다 — goldmark 은 각주 정의를 어디에 적었든 문서 끝 목록으로 옮기므로 노트 조상
/// 검사로는 노트 전용 각주를 가를 수 없고, drop_notes 면 노트 전용 각주가 떨어져(transform.rs `prune_footnotes`) 모음이 달라진다.
/// 알림 상자 자체는 각주 안에서도 그대로 그린다.
fn walk_todos(tree: &Tree, doc: NodeId) -> Vec<Found> {
    let mut out = Vec::new();
    let mut w = Walk::new(doc);
    let mut status = WalkStatus::Continue;
    while let Some((n, entering)) = w.next(tree, status) {
        status = WalkStatus::Continue;
        if !entering {
            continue;
        }
        match tree.kind(n) {
            NodeKind::FOOTNOTE_LIST => status = WalkStatus::SkipChildren,
            NodeKind::HEADING => out.push(Found::Heading(n)),
            NodeKind::LIST_ITEM => {
                if task_box(tree, n) == Some(false) {
                    out.push(Found::Todo { node: n, alert: false });
                }
            }
            k if k == TODOS_NAV.kind() => status = WalkStatus::SkipChildren,
            _ if container(tree, n).is_some_and(Container::is_note) => status = WalkStatus::SkipChildren,
            _ if tree.ext::<Alert>(n).is_some_and(|a| a.alert_type == "todo") => out.push(Found::Todo { node: n, alert: true }),
            _ => {}
        }
    }
    out
}

/// 「id-1」·「id-2」… 가운데 used 에도 also 에도 없는 첫 것을 used 에 넣고 돌려준다.
pub(crate) fn free_id(id: &str, used: &mut HashSet<String>, also: &HashSet<String>) -> String {
    let found = (1..).map(|k| format!("{id}-{k}")).find(|c| !used.contains(c) && !also.contains(c));
    let found = found.unwrap_or_default(); // 끝없는 차례라 늘 있다
    used.insert(found.clone());
    found
}

/// 목록 항목의 할 일 상자(- [ ]·- [x])가 체크되었는지다. 할 일 항목이 아니면 `None`.
pub(crate) fn task_box(tree: &Tree, li: NodeId) -> Option<bool> {
    let first = tree.first_child(tree.first_child(li)?)?;
    if let NodeData::TaskCheckBox { checked } = tree[first].data { Some(checked) } else { None }
}

/// 블록 b(문단·글 블록)의 첫 줄 글이다 — 글자만(`plain_text` 와 같은 규칙), 첫 줄바꿈에서 멈춘다. 문단이 아니면 빈 글.
fn first_line_of(tree: &Tree, b: NodeId, src: &[u8]) -> Vec<u8> {
    match tree.kind(b) {
        NodeKind::PARAGRAPH | NodeKind::TEXT_BLOCK => inline_text(tree, b, src, true, false),
        k if k == ALERT_HEADING.kind() => inline_text(tree, b, src, true, false), // 제목이 있는 할 일 알림은 제목이 항목 글이다
        _ => Vec::new(),
    }
}

impl HtmlRenderer {
    /// 모음 자리를 그린다:
    /// `<nav class="todos"><ul><li class="todos-alert|todos-task"><a href="#todo-1"><span class="todos-path">2. 예산 › 2.1 인건비</span>`
    /// `<span class="todos-text">…</span></a></li></ul></nav>`. 경로가 없으면(첫 제목 앞) 경로 칸을 넣지 않는다.
    /// 남은 할 일이 없으면 `<p class="todos-empty">남은 할 일 없음</p>` 한 줄이다(lang 이 한국어가 아니면 영어).
    pub(crate) fn todos_nav(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if !entering {
            return WalkStatus::SkipChildren;
        }
        cx.push(r#"<nav class="todos""#);
        if let Some(v) = cx.tree[node].attribute(b"data-line").and_then(|v| v.as_bytes()) {
            cx.out.extend(cat![r#" data-line=""#, escape_html(v), "\""]);
        }
        cx.push(">\n");
        let st = self.st.borrow();
        if st.todos.is_empty() {
            let empty = if st.meta.korean() { "남은 할 일 없음" } else { "No remaining todos" };
            cx.push(cat![r#"<p class="todos-empty">"#, empty, "</p>\n</nav>\n"]);
            return WalkStatus::SkipChildren;
        }
        cx.push("<ul>\n");
        for TodoItem { todo: it, .. } in &st.todos {
            cx.push(cat![r#"<li class=""#, if it.alert { "todos-alert" } else { "todos-task" }, r#""><a"#]);
            if !it.id.is_empty() {
                // 본문에 모음 자리가 없으면 할 일에 id 가 없다 — 발표자 노트 안의 모음(speaker.rs)
                cx.push(cat![r##" href="#"##, escape_html(it.id.as_bytes()), "\""]);
            }
            cx.push(">");
            if !it.path.is_empty() {
                let path = it.path.join(" › ".as_bytes());
                cx.push(cat![r#"<span class="todos-path">"#, escape_html(&path), "</span> "]);
            }
            let text = if it.text.is_empty() { st.meta.alert_title("todo").as_bytes() } else { &it.text };
            cx.push(cat![r#"<span class="todos-text">"#, escape_html(text), "</span></a></li>\n"]);
        }
        cx.push("</ul>\n</nav>\n");
        WalkStatus::SkipChildren
    }
}
