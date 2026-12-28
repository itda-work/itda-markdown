//! KPI 타일(표준 어휘 kpi). `:::kpi` 안에 요구 구조가 있을 때만 KPI 마크업으로 그린다 — 구조 게이트:
//!
//!   - 바로 안의 첫 정의 목록: 용어 = 이름, 첫 설명 = 큰 값, 둘째 이후 설명 = 보조 글.
//!   - 정의 목록이 없으면 바로 안의 첫 3열 표: 행마다 1열 = 이름, 2열 = 값, 3열 = 보조 글(머리 행은 자유 — 쓰지 않는다).
//!   - 둘 다 있으면 정의 목록이 KPI 이고 표는 그대로 뒤에 남는다(kpi-ambiguous).
//!   - 둘 다 없으면 손대지 않는다 — 종전 그대로 `<div class="kpi">` 다(회사 테마가 kpi 를 자기 어휘로 쓴 문서와 호환).
//!
//! 마크업: `<div class="kpi kpi-tiles"><dl><div class="kpi-item"><dt>이름</dt><dd>값</dd><dd class="kpi-up">▲ 보조 글</dd></div>…</dl></div>`.
//! 보조 글이 ▲·+ 로 시작하면 kpi-up, ▼·−·- 로 시작하면 kpi-down 이다 — 기호는 글자로 남는다(색만으로 뜻을 전하지 않게).
//! kpi-tiles 는 게이트를 지났다는 표식이다 — 화면(web 의 slides.js SINGLE·base.css)은 .kpi 가 아니라 이것만 보고
//! KPI 로 다룬다. 구조 없는 회사 어휘 .kpi 는 표식이 없어 종전 모양·나눔 그대로다.
//! 원문은 정의 목록·표 그대로라 다른 뷰어에서도 읽힌다.
//!
//! [`kpi`]·[`kpi_from_list`]·[`kpi_from_row`] 는 판정과 묶음만 정하고, `State::kpi` 가 그대로 노드를 옮긴다.

use goldmark::ast::{ExtKind, NodeData, NodeId, NodeKind, Tree, WalkStatus};
use goldmark::renderer::RenderContext;

use crate::chart::cells;
use crate::gotext::trim_space;
use crate::headings::plain_text;
use crate::mdoc::{WARN_KPI_AMBIGUOUS, Warning};
use crate::nodes::{Container, new_plain};
use crate::render::HtmlRenderer;
use crate::state::State;

/// KPI 항목 묶음(`<dl>`). 자식은 [`KPI_ITEM`] 이다.
pub static KPI_LIST: ExtKind = ExtKind::new("KPIList");
/// KPI 하나(`<div class="kpi-item">`). 자식은 정의 목록의 dt·dd 다.
pub static KPI_ITEM: ExtKind = ExtKind::new("KPIItem");

/// 게이트를 지난 컨테이너의 class 목록 맨 앞에 더한다.
pub const KPI_TILES: &str = "kpi-tiles";

/// KPI 로 그릴 자식.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// 바로 안의 첫 정의 목록
    List,
    /// 바로 안의 첫 3열 표
    Table,
}

/// 구조 게이트. 바로 안에 정의 목록이 있는지, 3열 표가 있는지로 무엇을 KPI 로 그릴지 정한다. `line` 은 여는 줄이다.
/// `None` 이 아니면 컨테이너의 class 맨 앞에 [`KPI_TILES`] 를 더한다.
pub fn kpi(line: usize, has_list: bool, has_table3: bool) -> (Option<Source>, Option<Warning>) {
    match (has_list, has_table3) {
        (true, true) => {
            let message = ":::kpi 안에 정의 목록과 3열 표가 함께 있어 정의 목록을 KPI 로 그리고 표는 그대로 둠";
            (Some(Source::List), Some(Warning::new(line, WARN_KPI_AMBIGUOUS, message)))
        }
        (true, false) => (Some(Source::List), None),
        (false, true) => (Some(Source::Table), None),
        (false, false) => (None, None),
    }
}

/// 정의 목록의 자식 하나.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListChild<'a> {
    Term,
    /// 설명과 그 글자(Go `plainText`)
    Description(&'a [u8]),
}

/// KPI 항목 하나(`<div class="kpi-item">`)에 드는 dt·dd 하나.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    /// 정의 목록에서는 자식의 차례, 표에서는 칸의 차례(0 부터).
    pub from: usize,
    /// dt 인지(아니면 dd)
    pub term: bool,
    /// dd 에 다는 class(kpi-up·kpi-down)
    pub class: Option<&'static str>,
}

/// 정의 목록을 KPI 항목으로 묶는다. 용어가 새 항목을 연다(설명 없이 이어진 용어는 같은 항목).
pub fn kpi_from_list(children: &[ListChild]) -> Vec<Vec<Part>> {
    let mut items: Vec<Vec<Part>> = Vec::new();
    let mut descs = 0;
    for (from, c) in children.iter().enumerate() {
        let term = *c == ListChild::Term;
        if items.is_empty() || term && descs > 0 {
            items.push(Vec::new()); // 용어 없이 온 설명은 이름 없는 항목이 된다
            descs = 0;
        }
        let mut class = None;
        if let ListChild::Description(text) = c {
            if descs > 0 {
                class = kpi_trend(text);
            }
            descs += 1;
        }
        items.last_mut().expect("위에서 열었다").push(Part { from, term, class });
    }
    items
}

/// 3열 표의 몸 행 하나를 KPI 항목으로 바꾼다. `cells` 는 칸의 글자(Go `plainText`)다. 머리 행·캡션은 쓰지 않는다.
/// 칸의 인라인(강조·링크 등)은 그대로 옮긴다. 칸이 없는 행에도 빈 dt 가 있다 — 그때는 `from` 의 칸이 없다.
pub fn kpi_from_row(cells: &[&[u8]]) -> Vec<Part> {
    let mut parts = vec![Part { from: 0, term: true, class: None }];
    for (from, text) in cells.iter().enumerate().skip(1) {
        if from == 2 && trim_space(text).is_empty() {
            break; // 빈 보조 글은 내지 않는다
        }
        parts.push(Part { from, term: false, class: if from == 2 { kpi_trend(text) } else { None } });
    }
    parts
}

/// 보조 글의 첫 글자로 증감 class 를 정한다.
pub fn kpi_trend(text: &[u8]) -> Option<&'static str> {
    let text = trim_space(text);
    let starts = |marks: &[&str]| marks.iter().any(|m| text.starts_with(m.as_bytes()));
    if starts(&["▲", "+"]) {
        Some("kpi-up")
    } else if starts(&["▼", "−", "-"]) {
        Some("kpi-down")
    } else {
        None
    }
}

/// `<dl>` 을 열고 닫는 글.
pub fn kpi_list(entering: bool) -> &'static str {
    if entering { "<dl>\n" } else { "</dl>\n" }
}

/// 항목을 열고 닫는 글.
pub fn kpi_item(entering: bool) -> &'static str {
    if entering { "<div class=\"kpi-item\">\n" } else { "</div>\n" }
}

// ---- 문서 트리

impl State {
    /// `:::kpi` 컨테이너 하나를 구조 게이트대로 바꾼다. 표 캡션을 옮긴 뒤에 부른다 — 3열 표 꼴은 캡션을 쓰지 않는다.
    pub(crate) fn kpi(&mut self, tree: &mut Tree, c: NodeId) {
        let list = tree.children(c).find(|&n| tree.kind(n) == NodeKind::DEFINITION_LIST);
        let three = |n: &NodeId| matches!(&tree[*n].data, NodeData::Table { alignments } if alignments.len() == 3);
        let table = tree.children(c).find(three);
        let (source, warn) = kpi(self.lines.line(tree.pos(c)), list.is_some(), table.is_some());
        self.warns.extend(warn);
        let Some(source) = source else { return };
        let Some(old) = (if source == Source::List { list } else { table }) else { return };
        if let Some(ct) = tree.ext_mut::<Container>(c) {
            ct.attrs.classes.insert(0, KPI_TILES.into());
        }
        let node = new_plain(tree, &KPI_LIST);
        tree.set_pos(node, tree.pos(old));
        match source {
            Source::List => self.move_list(tree, old, node),
            Source::Table => self.move_table(tree, old, node),
        }
        tree.replace_child(c, old, node);
    }

    /// 정의 목록의 dt·dd 를 KPI 묶음의 항목으로 옮긴다(Go `kpiFromList`).
    fn move_list(&self, tree: &mut Tree, dl: NodeId, list: NodeId) {
        let kids: Vec<NodeId> = tree.children(dl).collect();
        let text = |&n: &NodeId| (tree.kind(n) != NodeKind::DEFINITION_TERM).then(|| plain_text(tree, n, &self.src));
        let texts: Vec<Option<Vec<u8>>> = kids.iter().map(text).collect();
        let children: Vec<ListChild> =
            texts.iter().map(|t| t.as_deref().map_or(ListChild::Term, ListChild::Description)).collect();
        for parts in kpi_from_list(&children) {
            let item = new_plain(tree, &KPI_ITEM);
            tree.append_child(list, item);
            for p in parts {
                add_part(tree, item, kids[p.from], p.class);
            }
        }
    }

    /// 표의 몸 행마다 항목을 만들고 칸의 인라인을 옮긴다(Go `kpiFromTable`).
    fn move_table(&self, tree: &mut Tree, t: NodeId, list: NodeId) {
        let rows: Vec<NodeId> = tree.children(t).filter(|&n| tree.kind(n) == NodeKind::TABLE_ROW).collect();
        for row in rows {
            let row: Vec<NodeId> = cells(tree, row).collect();
            let texts: Vec<Vec<u8>> = row.iter().map(|&n| plain_text(tree, n, &self.src)).collect();
            let item = new_plain(tree, &KPI_ITEM);
            tree.append_child(list, item);
            for p in kpi_from_row(&texts.iter().map(Vec::as_slice).collect::<Vec<_>>()) {
                let node = if p.term {
                    tree.new_block(NodeKind::DEFINITION_TERM, NodeData::None)
                } else {
                    tree.new_block(NodeKind::DEFINITION_DESCRIPTION, NodeData::DefinitionDescription { tight: true })
                };
                if let Some(&cell) = row.get(p.from) {
                    tree.move_children(cell, node);
                }
                add_part(tree, item, node, p.class);
            }
        }
    }
}

fn add_part(tree: &mut Tree, item: NodeId, part: NodeId, class: Option<&str>) {
    tree.append_child(item, part);
    if let Some(class) = class {
        tree[part].set_attribute(&b"class"[..], class);
    }
}

impl HtmlRenderer {
    pub(crate) fn kpi_list(&self, _: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        cx.push(kpi_list(entering));
        WalkStatus::Continue
    }

    pub(crate) fn kpi_item(&self, _: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        cx.push(kpi_item(entering));
        WalkStatus::Continue
    }
}
