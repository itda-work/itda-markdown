//! 표(GFM).

use crate::ast::{Alignment, AttrValue, NodeData, NodeId, NodeKind, WalkStatus};
use crate::html::{AttributeFilter, GLOBAL_ATTRIBUTES, open_tag, render_attributes};
use crate::parser::{AstTransformer, Context, EscapedPipeCell, ParagraphTransformer};
use crate::renderer::{Error, NodeRenderer, RenderContext};
use crate::text::{Reader, Segment, SourceReader};
use crate::util;
use crate::{Builder, Extender};

/// 칸의 정렬을 HTML 로 적는 법.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellAlignMethod {
    /// XHTML 이면 `Attribute`, 아니면 `Style`.
    #[default]
    Default,
    /// `align` 속성.
    Attribute,
    /// `style` 속성의 `text-align`.
    Style,
    /// 적지 않는다.
    None,
}

/// 구분 줄(`|:--|--:|`)의 정렬. 구분 줄이 아니면 `None`.
fn parse_delimiter(line: &[u8]) -> Option<Vec<Alignment>> {
    if util::indent_width(line, 0).0 > 3
        || line.iter().all(|&c| c == b'-')
        || !line.iter().all(|&c| util::is_space(c) || matches!(c, b'-' | b'|' | b':'))
    {
        return None;
    }
    let mut cols: Vec<&[u8]> = line.split(|&c| c == b'|').collect();
    if util::is_blank(cols[0]) {
        cols.remove(0);
    }
    if cols.last().is_some_and(|c| util::is_blank(c)) {
        cols.pop();
    }
    let ret: Option<Vec<Alignment>> = cols
        .into_iter()
        .map(|col| {
            let col = util::trim_space(col);
            let (left, col) = col.strip_prefix(b":").map_or((false, col), |c| (true, c));
            let (right, col) = col.strip_suffix(b":").map_or((false, col), |c| (true, c));
            if col.is_empty() || col.iter().any(|&c| c != b'-') {
                return None;
            }
            Some(match (left, right) {
                (true, true) => Alignment::Center,
                (true, false) => Alignment::Left,
                (false, true) => Alignment::Right,
                (false, false) => Alignment::None,
            })
        })
        .collect();
    ret.filter(|r| !r.is_empty())
}

fn new_cell(alignment: Alignment, cx: &mut Context) -> NodeId {
    cx.tree.new_block(NodeKind::TABLE_CELL, NodeData::TableCell { alignment })
}

/// 줄 하나를 `row` 의 칸들로 만든다.
fn parse_row(line: Segment, alignments: &[Alignment], row: NodeId, source: &[u8], cx: &mut Context) {
    let is_header = cx.tree.kind(row) == NodeKind::TABLE_HEADER;
    let start = line.start;
    let base = line.start - line.padding;
    cx.tree.set_pos(row, start);
    let segment = line.trim_left_space(source).trim_right_space(source);
    let text = segment.value(source);
    let mut pos = usize::from(text.first() == Some(&b'|'));
    let limit = text.len() - usize::from(text.last() == Some(&b'|'));
    let mut i = 0;
    while pos < limit {
        if i >= alignments.len() && !is_header {
            return; // 머리보다 많은 칸은 버린다
        }
        let cell = new_cell(alignments.get(i).copied().unwrap_or(Alignment::None), cx);
        cx.tree.set_pos(cell, base + pos as isize);
        let mut has_backtick = false;
        let mut escaped = Vec::new();
        let mut close = pos;
        while close < limit {
            match text[close] {
                b'`' => has_backtick = true,
                b'|' => {
                    if close == 0 || text[close - 1] != b'\\' {
                        break;
                    }
                    if has_backtick {
                        escaped.push(segment.start + close as isize - 1);
                    }
                }
                _ => {}
            }
            close += 1;
        }
        if !escaped.is_empty() {
            cx.builtin.escaped_pipes.push(EscapedPipeCell { cell, pos: escaped, transformed: false });
        }
        let s = Segment::new(segment.start + pos as isize, segment.start + close as isize);
        cx.tree[cell].lines.push(s.trim_left_space(source).trim_right_space(source));
        cx.tree.append_child(row, cell);
        pos = close + 1;
        i += 1;
    }
    for _ in i..alignments.len() {
        let cell = new_cell(Alignment::None, cx);
        cx.tree.append_child(row, cell);
    }
}

/// 문단의 구분 줄을 찾아 그 앞줄부터를 표로 바꾼다.
pub struct TableTransformer;

impl ParagraphTransformer for TableTransformer {
    fn name(&self) -> &'static str {
        "Table"
    }

    fn transform(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        let source = reader.source();
        let pos = cx.tree.pos(node);
        let mut i = 1;
        while let Some(&line) = cx.tree[node].lines.get(i) {
            let Some(alignments) = parse_delimiter(&line.value(source)) else {
                i += 1;
                continue;
            };
            let header = cx.tree.new_block(NodeKind::TABLE_HEADER, NodeData::None);
            let head_line = cx.tree[node].lines[i - 1];
            parse_row(head_line, &alignments, header, source, cx);
            if alignments.len() as isize != cx.tree.child_count(header) {
                return;
            }
            let table = cx.tree.new_block(NodeKind::TABLE, NodeData::None);
            cx.tree.set_pos(table, pos);
            cx.tree.append_child(table, header);
            for l in cx.tree[node].lines.split_off(i + 1) {
                let row = cx.tree.new_block(NodeKind::TABLE_ROW, NodeData::None);
                parse_row(l, &alignments, row, source, cx);
                cx.tree.append_child(table, row);
            }
            cx.tree[table].data = NodeData::Table { alignments };
            cx.tree[node].lines.truncate(i - 1);
            if let Some(parent) = cx.tree.parent(node) {
                cx.tree.insert_after(parent, node, table);
            }
            match cx.tree[node].lines.last_mut() {
                Some(l) => l.stop -= 1, // 표 앞에 남은 문단의 마지막 줄바꿈
                None => cx.tree.detach(node),
            }
            i += 1;
        }
    }
}

/// 칸 안 코드 스팬의 `\|` 에서 `\` 를 뺀다.
struct EscapedPipes;

impl AstTransformer for EscapedPipes {
    fn name(&self) -> &'static str {
        "TableEscapedPipes"
    }

    fn transform(&self, _document: NodeId, _reader: &mut SourceReader<'_>, cx: &mut Context) {
        let mut cells = std::mem::take(&mut cx.builtin.escaped_pipes);
        for i in 0..cells.len() {
            if cells[i].transformed {
                continue;
            }
            let Ok(()) = cx.tree.walk(cells[i].cell, |tree, n, entering| {
                if !entering || tree.kind(n) != NodeKind::CODE_SPAN {
                    return Ok::<_, std::convert::Infallible>(WalkStatus::Continue);
                }
                let mut child = tree.first_child(n);
                while let Some(c) = child {
                    child = tree.next_sibling(c);
                    let Some(whole) = tree[c].text().map(|t| t.segment) else { continue };
                    let (mut last, mut segment) = (c, whole);
                    for cell in &mut cells {
                        for &pos in cell.pos.iter().filter(|&&p| whole.start <= p && p < whole.stop) {
                            let before = tree.new_raw_text(segment.with_stop(pos));
                            segment = segment.with_start(pos + 1);
                            let after = tree.new_raw_text(segment);
                            tree.insert_after(n, last, before);
                            tree.insert_after(n, before, after);
                            tree.remove_child(n, last);
                            last = after;
                            cell.transformed = true;
                        }
                    }
                }
                Ok(WalkStatus::Continue)
            });
        }
    }
}

static TABLE_ATTRIBUTES: AttributeFilter = AttributeFilter::extend(
    &GLOBAL_ATTRIBUTES,
    &["align", "bgcolor", "border", "cellpadding", "cellspacing", "frame", "rules", "summary", "width"],
);
/// `<thead>` 와 `<tr>`.
static ROW_ATTRIBUTES: AttributeFilter =
    AttributeFilter::extend(&GLOBAL_ATTRIBUTES, &["align", "bgcolor", "char", "charoff", "valign"]);
/// `<th>` 와 `<td>`.
static CELL_ATTRIBUTES: AttributeFilter = AttributeFilter::extend(
    &GLOBAL_ATTRIBUTES,
    &[
        "abbr", "align", "axis", "bgcolor", "char", "charoff", "colspan", "headers", "height", "rowspan", "scope", "valign",
        "width",
    ],
);

struct HtmlRenderer {
    align: CellAlignMethod,
}

impl HtmlRenderer {
    fn cell(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) {
        let is_head = cx.tree.is(cx.tree.parent(node), NodeKind::TABLE_HEADER);
        if !entering {
            cx.push(if is_head { "</th>\n" } else { "</td>\n" });
            return;
        }
        cx.push(if is_head { "<th" } else { "<td" });
        let NodeData::TableCell { alignment } = cx.tree[node].data else { return };
        if alignment != Alignment::None {
            let method = match self.align {
                CellAlignMethod::Default if cx.options.xhtml => CellAlignMethod::Attribute,
                CellAlignMethod::Default => CellAlignMethod::Style,
                m => m,
            };
            match method {
                CellAlignMethod::Attribute if cx.tree[node].attribute(b"align").is_none() => {
                    cx.push(format!(" align=\"{}\"", alignment.as_str()));
                }
                CellAlignMethod::Style => {
                    let mut style = match cx.tree[node].attribute(b"style") {
                        Some(AttrValue::Bytes(v)) => [v, &b";"[..]].concat(),
                        Some(_) => b";".to_vec(),
                        None => Vec::new(),
                    };
                    style.extend_from_slice(format!("text-align:{}", alignment.as_str()).as_bytes());
                    cx.tree[node].set_attribute(&b"style"[..], style);
                }
                _ => {}
            }
        }
        render_attributes(cx.out, &cx.tree[node], &CELL_ATTRIBUTES);
        cx.push(">");
    }
}

impl NodeRenderer for HtmlRenderer {
    fn kinds(&self) -> Vec<NodeKind> {
        vec![NodeKind::TABLE, NodeKind::TABLE_HEADER, NodeKind::TABLE_ROW, NodeKind::TABLE_CELL]
    }

    fn render(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> Result<WalkStatus, Error> {
        match (cx.tree.kind(node), entering) {
            (NodeKind::TABLE, true) => open_tag(cx, node, "table", &TABLE_ATTRIBUTES, ">\n"),
            (NodeKind::TABLE, false) => cx.push("</table>\n"),
            (NodeKind::TABLE_HEADER, true) => open_tag(cx, node, "thead", &ROW_ATTRIBUTES, ">\n<tr>\n"),
            (NodeKind::TABLE_HEADER, false) => {
                cx.push("</tr>\n</thead>\n");
                if cx.tree.next_sibling(node).is_some() {
                    cx.push("<tbody>\n");
                }
            }
            (NodeKind::TABLE_ROW, true) => open_tag(cx, node, "tr", &ROW_ATTRIBUTES, ">\n"),
            (NodeKind::TABLE_ROW, false) => {
                cx.push("</tr>\n");
                if cx.tree.next_sibling(node).is_none() {
                    cx.push("</tbody>\n");
                }
            }
            _ => self.cell(node, entering, cx),
        }
        Ok(WalkStatus::Continue)
    }
}

/// 표 확장.
#[derive(Clone, Copy, Debug, Default)]
pub struct Table {
    pub align: CellAlignMethod,
}

impl Extender for Table {
    fn extend(&self, b: &mut Builder) {
        b.parser.add_paragraph_transformer(TableTransformer, 200);
        b.parser.add_ast_transformer(EscapedPipes, 0);
        b.renderer.add_node_renderer(HtmlRenderer { align: self.align }, 500);
    }
}
