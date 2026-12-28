//! `:::` 컨테이너 파서(1.5, Pandoc fenced_divs).
//!
//! 여는 줄: 콜론 3개 이상 + 이름 그리고/또는 {속성}. 줄 끝 콜론은 무시한다.
//! 닫는 줄: 콜론만 있는 줄. 가장 안쪽에 열린 컨테이너를 닫는다.
//! 문단 중간에서는 열리지 않는다(`open` 이 막는다).

use goldmark::ast::{ExtKind, NodeId, NodeKind, NodeType};
use goldmark::parser::{BlockParser, Context, State as Flags};
use goldmark::text::{Reader, SourceReader};
use goldmark::util::indent_width;

use crate::attrs::{css_length, is_class_rune, parse_attrs};
use crate::gotext::{cat, quote, runes, trim_left};
use crate::mdoc::{WARN_BAD_ATTRIBUTE, WARN_UNCLOSED_CONTAINER};
use crate::nodes::{CONTAINER, Container, container};
use crate::speaker::{LineCut, in_speaker};
use crate::speakerexposed::{ColonKind, colon_kind_of};
use crate::state::Shared;

/// 여는 줄의 이름과 {…} 안쪽이다.
/// Go 의 `^(:{3,})[ \t]*([\p{L}\p{N}_-]+)?[ \t]*(?:\{([^{}\n]*)\})?[ \t]*:*[ \t]*\n?$` 와 같고, 둘 다 없는 줄은 `None` 이다.
fn open_line(b: &[u8]) -> Option<(&[u8], Option<&[u8]>)> {
    let rest = trim_left(b, b":");
    if b.len() - rest.len() < 3 {
        return None;
    }
    let rest = trim_left(rest, b" \t");
    let n = runes(rest).find(|&(_, c, _)| !is_class_rune(c)).map_or(rest.len(), |(at, ..)| at);
    let (name, rest) = rest.split_at(n);
    let mut rest = trim_left(rest, b" \t");
    let mut attrs = None;
    if let Some(inner) = rest.strip_prefix(b"{") {
        let end = inner.iter().position(|c| matches!(c, b'{' | b'}' | b'\n')).filter(|&i| inner[i] == b'}')?;
        attrs = Some(&inner[..end]);
        rest = &inner[end + 1..];
    }
    let rest = trim_left(trim_left(trim_left(rest, b" \t"), b":"), b" \t");
    (matches!(rest, b"" | b"\n") && (!name.is_empty() || attrs.is_some())).then_some((name, attrs))
}

/// 닫는 줄(`^:{3,}[ \t]*\n?$`)인지다. 열린 컨테이너마다 줄마다 부르므로 정규식을 쓰지 않는다.
pub(crate) fn is_close_line(b: &[u8]) -> bool {
    let rest = trim_left(b, b":");
    b.len() - rest.len() >= 3 && matches!(trim_left(rest, b" \t"), b"" | b"\n")
}

/// 넘긴 닫는 줄을 받은 자리다(`open`). 그 줄을 다른 블록이 갖지 않게 하고, 닫힐 때 트리에서 빠진다.
pub(crate) static CLOSE_MARK: ExtKind = ExtKind::new("closeMark");

pub(crate) struct ContainerParser {
    pub st: Shared,
}

impl BlockParser for ContainerParser {
    fn name(&self) -> &'static str {
        "Container"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b":")
    }

    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, Flags)> {
        let (line, seg) = reader.peek_line();
        let line = line?;
        let head = line.get(cx.block_offset?..).filter(|b| !b.is_empty())?;
        let mut st = self.st.borrow_mut();
        let line_no = st.lines.line(seg.start);
        // 바깥 컨테이너가 안쪽에 넘긴 닫는 줄이 안쪽까지 닿지 못하고(사이의 목록 항목·인용이 끝나서) 블록을 새로 여는 자리로 왔다 —
        // 이 줄은 아직 열린 가장 안쪽 컨테이너(넘긴 컨테이너 가운데 마지막)의 것이다. 닫는 줄을 표시로 받고 그 컨테이너는 다음 줄에서 닫는다.
        if st.passed_by.is_some() && reader.position().0 == st.passed_line && is_close_line(head) {
            if let Some(c) = st.passed_by.take().and_then(|n| cx.tree.ext_mut::<Container>(n)) {
                (c.closed, c.close_next) = (true, true);
                c.end_line = line_no;
            }
            reader.advance_to_eol();
            return Some((cx.tree.new_ext(&CLOSE_MARK, NodeType::Block, false, ()), Flags::NO_CHILDREN));
        }
        // 문단 중간에서는 열리지 않는다. 위의 닫는 줄은 문단(게으른 이어짐)도 끊어야 해서 can_interrupt_paragraph 대신 여기서 막는다
        if cx.last_opened_block().is_some_and(|b| cx.tree.kind(b.node) == NodeKind::PARAGRAPH) {
            return None;
        }
        let (name, attrs) = open_line(head)?;
        let mut n = Container { name: name.to_vec(), speaker: name == b"speaker", ..Container::default() };
        if let Some(s) = attrs {
            n.attrs = match parse_attrs(s) {
                Ok(a) => a,
                Err(e) => {
                    // 속성을 못 읽은 여는 줄은 컨테이너로 보지 않는다 — 글자로 남아 틀린 곳이 보인다
                    let mut msg = String::from("컨테이너 속성을 읽지 못함");
                    if colon_kind_of(head) != ColonKind::Speaker {
                        msg = format!("{msg}: {e}");
                    }
                    st.warn(line_no, WARN_BAD_ATTRIBUTE, msg);
                    return None;
                }
            };
            n.speaker = n.speaker || n.attrs.has("speaker");
            // column(이름 :::column 또는 Pandoc 식 클래스 {.column}) 말고는 width 도 data-width 로만 나간다
            let column = n.name == b"column" || n.attrs.has("column");
            if let Some(w) = n.attrs.get("width").filter(|_| column) {
                match css_length(w) {
                    Some(css) => n.width = css,
                    None => {
                        let what = if n.speaker { " 가 ".into() } else { format!(" {} 는 ", quote(w)) };
                        let msg = format!("column width{what}길이 형식(40%·60mm 등)이 아니라 버림");
                        st.warn(line_no, WARN_BAD_ATTRIBUTE, msg);
                    }
                }
                n.attrs.data = n.attrs.without("width");
            }
        }
        st.check_container_name(&n, line_no);
        let speaker = n.speaker;
        let node = cx.tree.new_ext(&CONTAINER, NodeType::Block, false, n);
        if speaker && !in_speaker(&cx.tree, Some(parent)) {
            st.speakers.push(node); // 안쪽 줄을 지우고 다시 파싱한다(speaker.rs)
        }
        reader.advance_to_eol();
        st.containers.push(node);
        st.opened.push(node);
        Some((node, Flags::HAS_CHILDREN))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Flags {
        let last = cx.last_opened_block().map(|b| cx.tree.kind(b.node));
        // 닫는 줄 표시, 또는 앞 줄의 닫는 줄을 표시로 받은 컨테이너
        let Some(n) = cx.tree.ext_mut::<Container>(node).filter(|n| !n.close_next) else { return Flags::CLOSE };
        let mut st = self.st.borrow_mut();
        let (line, seg) = reader.peek_line();
        let line = line.unwrap_or_default();
        let line_no = st.lines.line(seg.start);
        if n.speaker {
            n.cuts.push(LineCut { line: line_no, start: seg.start as usize });
        }
        let (w, pos) = indent_width(&line, reader.line_offset());
        if w >= 4 || pos >= line.len() || !is_close_line(&line[pos..]) {
            return Flags::CONTINUE | Flags::HAS_CHILDREN;
        }
        // 닫는 줄은 가장 안쪽에 열린 컨테이너의 것이다. goldmark 은 열린 블록을 바깥부터 묻기 때문에 바깥이 먼저 이 줄을 본다 —
        // 이 노드 안쪽에 열린 컨테이너가 있으면(사이에 목록·인용·각주·정의 목록이 있어도) 가져가지 않고 안쪽 블록들에 넘긴다.
        // 가장 안쪽 열린 블록이 fenced 코드여도 넘긴다(코드 안의 ::: 는 코드다). 넘긴 줄은 goldmark 의 실제 이어가기를 따라
        // 안쪽 컨테이너가 받아 닫거나, 사이 블록이 끝나 블록을 여는 자리로 오면 open 이 아직 열린 가장 안쪽 넘긴 컨테이너를 닫는다.
        // 열린 컨테이너는 state 의 스택으로 알고 열린 블록 목록을 훑지 않는다(줄마다 깊이의 제곱이 된다).
        if st.containers.last() != Some(&node) || last == Some(NodeKind::FENCED_CODE_BLOCK) {
            st.passed_by = Some(node);
            st.passed_line = reader.position().0;
            return Flags::CONTINUE | Flags::HAS_CHILDREN;
        }
        st.passed_by = None;
        reader.advance_to_eol();
        n.closed = true;
        n.end_line = line_no;
        Flags::CLOSE
    }

    fn close(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        let mut st = self.st.borrow_mut();
        let Some(n) = container(&cx.tree, node) else {
            cx.tree.detach(node); // 닫는 줄 표시는 트리에 남기지 않는다
            return;
        };
        let (closed, speaker) = (n.closed, n.speaker);
        // 닫힌 컨테이너를 스택에서 뺀다. goldmark 은 안쪽부터 닫으므로 늘 맨 위다
        if let Some(i) = st.containers.iter().rposition(|&c| c == node) {
            st.containers.remove(i);
        }
        if speaker {
            let end = st.inner_end(node, reader, cx);
            if let Some(n) = cx.tree.ext_mut::<Container>(node) {
                n.inner_end = end;
            }
        }
        // 발표자 노트의 것은 speaker-exposed 가 알린다(speakerexposed.rs)
        if !closed && !st.indented_close(&cx.tree, node) && (!speaker || in_speaker(&cx.tree, cx.tree.parent(node))) {
            let label = container(&cx.tree, node).map(|n| st.label(n)).unwrap_or_default();
            let line = st.lines.line(cx.tree.pos(node));
            st.warn(line, WARN_UNCLOSED_CONTAINER, cat![":::", label, " 가 닫히지 않아 감싼 블록 끝에서 닫음"]);
        }
    }

    /// 막는 것은 `open` 이다.
    fn can_interrupt_paragraph(&self) -> bool {
        true
    }

    fn can_accept_indented_line(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 정규식 `^:{3,}[ \t]*\n?$` 과 같다.
    #[test]
    fn close_lines() {
        let re = regex::bytes::Regex::new(r"^:{3,}[ \t]*\n?$").unwrap();
        for s in [":::", ":::\n", "::::  \n", ":: ", "::: x", ":::\t", "", ":::\n\n", " :::", "::::::::\t \n", ":::a", "::: \n "]
        {
            assert_eq!(is_close_line(s.as_bytes()), re.is_match(s.as_bytes()), "{s:?}");
        }
    }

    #[test]
    fn open_lines() {
        for (s, want) in [
            (":::notes\n", Some(("notes", None))),
            ("::::: 가-1_ {.a b=c} ::: \n", Some(("가-1_", Some(".a b=c")))),
            (":::{.a}", Some(("", Some(".a")))),
            (":::{}", Some(("", Some("")))),
            ("::: :::", None),
            (":::", None),
            ("::a", None),
            (":::a b", None),
            (":::a {b", None),
            (":::a {b{c}}", None),
            (":::a {b}{c}", None),
            (":::a:::\n", Some(("a", None))),
            (":::a::: :", None),
        ] {
            let got = open_line(s.as_bytes());
            assert_eq!(got, want.map(|(n, a): (&str, Option<&str>)| (n.as_bytes(), a.map(str::as_bytes))), "{s:?}");
        }
    }
}
