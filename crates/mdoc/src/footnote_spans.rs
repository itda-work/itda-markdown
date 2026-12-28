//! 각주 정의의 원문 구간 — 넣을 자리 판정(block.rs `insert_spot_at`)의 읽기 전용 파싱에만 붙인다. 렌더에는 붙이지 않는다.
//!
//! goldmark 의 각주 파서는 닫을 때 정의를 원래 부모에서 떼어 문서 끝 목록으로 옮기고, AST 변환이 참조되지 않거나 같은 이름에서
//! 뽑히지 않은 정의를 지운다. 그래서 마지막 트리로는 정의의 원래 자리·소속을 알 수 없다. 원문을 따로 훑어 정의를 추정하지 않고
//! (nesting.rs 와 같은 까닭) 실제 파서가 받아들인 정의마다 `open` 때의 부모와 원래 `close` 를 부르기 전의 구간을 적는다.
//! 원래 파서에 다 맡기는 덮개다. 이름으로 합치거나 참조 여부로 거르지 않는다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use goldmark::ast::{NodeId, NodeKind, NodeType, Tree, Walk, WalkStatus};
use goldmark::parser::{BlockParser, Config, Context, State as Flags};
use goldmark::text::{Reader, Segment, SourceReader};
use goldmark::util::is_blank;

use crate::block::{Reading, insert_text, top_block_at};
use crate::gotext::{count, trim_left};
use crate::mdoc::{LineIndex, normalize};
use crate::state::Shared;

/// 파서가 받아들인 각주 정의 하나의 원문 구간(줄, 1부터)이다.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FootnoteSpan {
    pub start: usize,
    /// 정의가 `continue_block` 으로 받은 마지막 줄(또는 자손 블록 원문의 마지막 줄)이라 정의 뒤 빈 줄을 포함할 수 있다 — [`parse_spots`] 가 뺀다
    pub end: usize,
    /// 문서 바로 아래에서 열렸는지
    pub top_level: bool,
    /// `open` 때의 원래 부모
    pub parent: NodeKind,
}

#[derive(Default)]
pub(crate) struct FootnoteWatch {
    /// 붙인 횟수
    installed: usize,
    /// 열렸으나 아직 닫히지 않은 정의
    open: HashMap<NodeId, FootnoteSpan>,
    spans: Vec<FootnoteSpan>,
}

impl FootnoteWatch {
    /// 관찰기가 각주 파서에 한 번 붙었고 연 정의가 모두 닫혔는지다. 거짓이면 구간을 믿을 수 없다 — 호출자는 넣지 않는다.
    fn complete(&self) -> bool {
        self.installed == 1 && self.open.is_empty()
    }
}

struct FootnoteObserver {
    inner: Box<dyn BlockParser>,
    st: Shared,
    watch: Rc<RefCell<FootnoteWatch>>,
}

impl BlockParser for FootnoteObserver {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn trigger(&self) -> Option<&[u8]> {
        self.inner.trigger()
    }

    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, Flags)> {
        let (node, flags) = self.inner.open(parent, reader, cx)?; // 중첩 상한(NestingGate)도 이 안에서 돈다
        // 소속은 지금(close 가 옮기기 전)만 안다
        let parent = cx.tree.kind(parent);
        let span = FootnoteSpan { start: 0, end: 0, top_level: parent == NodeKind::DOCUMENT, parent };
        self.watch.borrow_mut().open.insert(node, span);
        Some((node, flags))
    }

    /// 정의가 받아들인 줄을 적는다. 닫힐 때의 읽는 자리로 끝을 추정하지 않는다 — 끝 줄바꿈 없는 마지막 줄을 새 블록이 먼저 먹으면
    /// 닫을 때는 남은 줄이 없어 그 줄이 정의 안으로 읽힌다(`[^a]: note\n\nbody`).
    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Flags {
        let start = reader.peek_line().1.start;
        let flags = self.inner.continue_block(node, reader, cx);
        if flags.has(Flags::CONTINUE)
            && let Some(span) = self.watch.borrow_mut().open.get_mut(&node)
        {
            span.end = span.end.max(self.st.borrow().lines.line(start));
        }
        flags
    }

    fn close(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        {
            let mut watch = self.watch.borrow_mut();
            if let Some(mut span) = watch.open.remove(&node) {
                let st = self.st.borrow();
                span.start = st.lines.line(cx.tree.pos(node)); // 정의 표식([^이름]:)의 자리
                span.end = span.end.max(last_line(&cx.tree, node, &st.lines, st.src.len())).max(span.start);
                watch.spans.push(span);
            }
        }
        self.inner.close(node, reader, cx); // 원래 close — 여기서 정의가 문서 끝 목록으로 옮겨진다
    }

    fn can_interrupt_paragraph(&self) -> bool {
        self.inner.can_interrupt_paragraph()
    }

    fn can_accept_indented_line(&self) -> bool {
        self.inner.can_accept_indented_line()
    }
}

/// node 와 자손 블록이 가진 원문의 마지막 줄이다. 게으른 이어짐(`[^a]: note\nlazy`)은 정의의 `continue_block` 을 거치지 않고
/// 문단이 줄을 받으므로 따로 본다.
fn last_line(tree: &Tree, node: NodeId, lines: &LineIndex, len: usize) -> usize {
    let mut last = 0;
    let mut w = Walk::new(node);
    while let Some((n, entering)) = w.next(tree, WalkStatus::Continue) {
        if entering && tree[n].node_type() == NodeType::Block {
            for s in tree[n].lines.iter().filter(|s| in_source(s, len)) {
                last = last.max(lines.line(s.start.max(s.stop - 1)));
            }
        }
    }
    last
}

/// 조각이 길이 len 인 원문 안을 가리키는지다. 드물게 아닌 조각이 있다(`*\n\t$$0`).
fn in_source(s: &Segment, len: usize) -> bool {
    s.start >= 0 && s.start <= s.stop && s.stop as usize <= len
}

/// 각주 정의 관찰기를 붙인다. 중첩 상한 덮개(NestingGate)는 그 안에 그대로 둔다.
pub(crate) fn watch_footnotes(c: &mut Config, st: &Shared) -> Rc<RefCell<FootnoteWatch>> {
    let watch = Rc::new(RefCell::new(FootnoteWatch::default()));
    let found = c.wrap_block_parser("Footnote", |inner| {
        Box::new(FootnoteObserver { inner, st: st.clone(), watch: watch.clone() }) //
    });
    watch.borrow_mut().installed += usize::from(found);
    watch
}

/// 넣을 자리 판정의 읽기 전용 파싱 결과다.
pub(crate) struct SpotParse {
    pub r: Reading,
    /// 정의 뒤 빈 줄을 뺀 각주 정의 구간이다(정의 안의 빈 줄은 뒤에 정의 내용이 있어 남는다)
    pub spans: Vec<FootnoteSpan>,
}

/// src 를 렌더와 같은 파서(+ 각주 관찰기)로 읽는다. 중첩 상한을 넘거나 관찰이 끝나지 않으면 `None` 이다.
pub(crate) fn parse_spots(src: &[u8]) -> Option<SpotParse> {
    parse_watched(src, watch_footnotes)
}

/// 관찰기를 붙이는 함수를 받는 [`parse_spots`] 다 — 시험이 관찰이 끝나지 않은 상태를 만들어 거부하는지 본다.
fn parse_watched(src: &[u8], watch: fn(&mut Config, &Shared) -> Rc<RefCell<FootnoteWatch>>) -> Option<SpotParse> {
    let mut watched = None;
    let r = Reading::with(normalize(src), |c, st| watched = Some(watch(c, st)))?;
    let watch = watched?;
    let watch = watch.borrow();
    if !watch.complete() {
        return None;
    }
    let mut spans = watch.spans.clone();
    for sp in &mut spans {
        while sp.end > sp.start && r.blank(sp.end) {
            sp.end -= 1;
        }
    }
    Some(SpotParse { r, spans })
}

impl Reading {
    /// l 줄(1부터)이 빈 줄인지다. 파서와 같은 빈 줄이다(공백·탭만 — \v·\f 는 글자다).
    pub fn blank(&self, l: usize) -> bool {
        is_blank(self.line(l))
    }

    /// l 줄(1부터)의 글이다(줄바꿈 빼고). 머리말 자리는 빈 줄이다.
    pub fn line(&self, l: usize) -> &[u8] {
        let end = self.lines.next(l).map_or(self.body.len(), |n| n - 1);
        &self.body[self.lines.start(l)..end]
    }
}

/// 줄 머리 들여쓰기 칸 수다(탭은 다음 4의 배수까지).
pub(crate) fn indent_cols(s: &[u8]) -> usize {
    let mut c = 0;
    for b in s {
        match b {
            b' ' => c += 1,
            b'\t' => c += 4 - c % 4,
            _ => break,
        }
    }
    c
}

/// 넣는 세 층(기록 주석 한 줄·표 또는 :::chart·빈 줄·캡션 문단)과 경계 꼴이 같은 글이다.
pub(crate) const SPOT_PROBE: &str = "<!-- itda-data -->\n| x |\n|---|\n| 1 |\n\nTable: x\n";

/// 기존 글 보존을 견줄 원문 구조의 한 칸이다.
#[derive(Debug, PartialEq)]
pub(crate) enum Outline {
    /// 조상 꼴 길(자신부터 문서까지)·시작 줄·원문 줄 글
    Block {
        path: Vec<NodeKind>,
        line: usize,
        text: Vec<u8>,
    },
    Footnote(FootnoteSpan),
}

impl SpotParse {
    /// at 줄에 block([`SPOT_PROBE`] 또는 넣을 실제 세 층)을 넣어 본 결과가 기존 글을 그대로 두는지다 — 넣은 기록 주석 바로 다음이
    /// 최상위 표·차트이고, 넣은 줄을 뺀 원문 구조(`outline`)가 같다.
    pub fn keeps_at(&self, at: usize, block: &[u8]) -> bool {
        let src = &self.r.src;
        let (pos, text, _) = insert_text(src, at as isize, block);
        let out = [&src[..pos], &text, &src[pos..]].concat();
        let lead = text.len() - trim_left(&text, b"\n").len();
        let table = count(&src[..pos], "\n") + lead + 2; // 기록 주석 다음 줄
        if top_block_at(&out, table as isize).is_none_or(|tb| !tb.is_data() || tb.start != table) {
            return false;
        }
        let Some(after) = parse_spots(&out).and_then(|q| q.outline(inserted_lines(src, pos, &text))) else { return false };
        self.outline(Some).is_some_and(|before| before == after)
    }

    /// 마지막 트리의 블록마다와 각주 정의 구간마다의 구조다. shift 는 줄 번호를 원문 줄 번호로 되돌린다. 새 글에서 시작한 블록(새
    /// 세 층)은 뺀다. 각주 정의 구간이 새 글에 걸치면 `None` 이다.
    pub fn outline(&self, shift: impl Fn(usize) -> Option<usize>) -> Option<Vec<Outline>> {
        let (tree, src) = (&self.r.pass.cx.tree, &self.r.body);
        let mut out = Vec::new();
        let mut w = Walk::new(self.r.pass.doc);
        let mut status = WalkStatus::Continue;
        while let Some((n, entering)) = w.next(tree, status) {
            status = WalkStatus::Continue;
            if !entering || tree[n].node_type() != NodeType::Block || tree.kind(n) == NodeKind::DOCUMENT {
                continue;
            }
            let Some(line) = shift(self.r.block_line(n)) else {
                status = WalkStatus::SkipChildren;
                continue;
            };
            let path = std::iter::successors(Some(n), |&a| tree.parent(a)).map(|a| tree.kind(a)).collect();
            let mut text = Vec::new();
            for s in &tree[n].lines {
                if in_source(s, src.len()) {
                    text.extend_from_slice(&s.value(src));
                } else {
                    text.push(0); // 원문 범위가 아닌 조각 — 읽지 않고 자리만 남긴다
                }
            }
            // 끝 줄바꿈 없던 마지막 줄 뒤에 넣으면 그 줄 글에 줄바꿈 하나가 붙는다 — 구조 변화가 아니다
            text.pop_if(|c| *c == b'\n');
            out.push(Outline::Block { path, line, text });
        }
        for sp in &self.spans {
            out.push(Outline::Footnote(FootnoteSpan { start: shift(sp.start)?, end: shift(sp.end)?, ..sp.clone() }));
        }
        Some(out)
    }
}

/// src 의 pos 바이트에 text 를 넣은 글의 줄 번호를 원문 줄 번호로 되돌리는 대응이다. 넣은 바이트 `pos..pos+text.len()` 안에서 시작하는
/// 줄은 새 글이라 `None` 이고, 그 앞 줄은 그대로, 그 뒤 줄은 넣은 바이트를 뺀 원문 위치의 줄이다. 줄 이동량과 넣은 글이 차지한 줄을
/// 따로 센다 — 끝 줄바꿈 없는 글(실제 표 캡션)을 빈 줄 둘 앞에 넣으면 마지막 부분 줄이 원문 빈 줄의 줄바꿈으로 끝나, 넣은 글의 줄바꿈
/// 수로는 그 줄이 새 글인지 알 수 없다.
pub(crate) fn inserted_lines(src: &[u8], pos: usize, text: &[u8]) -> impl Fn(usize) -> Option<usize> + use<> {
    let len = text.len();
    let before = LineIndex::new(src);
    let after = LineIndex::new(&[&src[..pos], text, &src[pos..]].concat());
    move |l| {
        if l < 1 {
            return Some(l); // 자리를 모르는 블록(빈 칸 따위 — block_line 0)은 그대로 견준다
        }
        if l > after.count() {
            return None;
        }
        match after.start(l) {
            b if b < pos => Some(l),
            b if b < pos + len => None,
            b => Some(before.line((b - len) as isize)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::{insert_fits_at, insert_spot_at};
    use crate::nodes::CONTAINER;

    fn spans(src: &str) -> Vec<(usize, usize, bool)> {
        parse_spots(src.as_bytes()).unwrap().spans.iter().map(|s| (s.start, s.end, s.top_level)).collect()
    }

    /// 커서 1~n 줄의 자리 — F 각주 정의 안·L 목록·Q 인용·C 컨테이너·M 머리말·X 읽지 못함·B 경계·? 범위 밖, 숫자는 넣을 줄.
    fn spot_string(src: &str, n: usize) -> String {
        let mark = |l: usize| match insert_spot_at(src.as_bytes(), l as isize) {
            Ok(line) => line.to_string(),
            Err(kind) => code(kind).to_owned(),
        };
        (1..=n).map(mark).collect::<Vec<_>>().join(" ")
    }

    fn code(kind: &str) -> &'static str {
        match kind {
            "footnote" => "F",
            "list" => "L",
            "quote" => "Q",
            "container" => "C",
            "frontmatter" => "M",
            "complex" => "X",
            "boundary" => "B",
            _ => "?",
        }
    }

    /// 구간은 파서가 받아들인 정의마다 하나다 — 참조되지 않아 트리에서 지워진 정의, 같은 이름 둘째 정의도 따로 남는다.
    /// 머리말 뒤의 것은 표본 견주기(spot_samples.rs)가 본다.
    #[test]
    fn footnote_spans() {
        for (src, want) in [
            ("[^a]:\n    - 하나\n    - 둘\n\n본문\n", vec![(1, 3, true)]),
            ("[^a]: 앞\n\n문단\n\n[^a]:\n    - 하나\n    - 둘\n\n본문[^a]\n", vec![(1, 1, true), (5, 7, true)]),
            ("[^a]:\n    - 하나\n    - 둘\n\n본문[^a]\n", vec![(1, 3, true)]),
            ("> [^a]: 글\n>     더\n\n본문[^a]\n", vec![(1, 2, false)]),
            ("- [^a]: 글\n      더\n\n본문[^a]\n", vec![(1, 2, false)]),
            ("[^a]:\n    글", vec![(1, 2, true)]),
            ("[^a]: 하나\n\n\n\n    둘\n\n본문\n", vec![(1, 5, true)]),
            ("```\n[^a]: 글\n```\n", vec![]),
            ("[^a]: 하나\r\n    둘\r\n\r\n본문\r\n", vec![(1, 2, true)]),
            ("[^a]: 하나\r    둘\r\r본문\r", vec![(1, 2, true)]),
            ("[^a]: 하나\n\t탭\n\n본문\n", vec![(1, 2, true)]),
            ("[^a]: 하나\n\n   세 칸\n\n본문\n", vec![(1, 1, true)]),
            ("[^a]: 하나\n\n    네 칸\n\n본문\n", vec![(1, 3, true)]),
            ("[^a]:\n\n본문\n", vec![(1, 1, true)]),
            ("[^a]: 하나\n게으른 줄\n\n본문\n", vec![(1, 2, true)]),
            ("[^a]: 하나\n\n    ```\n    code\n    ```\n\n본문\n", vec![(1, 5, true)]),
            ("[^a]: 하나\n\n    <div>\n    x\n    </div>\n\n본문\n", vec![(1, 5, true)]),
            ("[^a]: 하나\n\n    :::columns\n    왼\n    :::\n\n본문\n", vec![(1, 5, true)]),
            ("본문\n[^a]: 끊음\n뒤\n", vec![(2, 3, true)]),
            ("::: columns\n[^a]: 안\n:::\n\n끝\n", vec![(2, 2, false)]),
        ] {
            assert_eq!(spans(src), want, "{src:?}");
        }
        // 원래 부모는 close 가 정의를 옮기기 전의 것이다
        for (src, want) in [
            ("> [^a]: 글\n", NodeKind::BLOCKQUOTE),
            ("- [^a]: 글\n", NodeKind::LIST_ITEM),
            (":::columns\n[^a]: 글\n:::\n", CONTAINER.kind()),
        ] {
            let p = parse_spots(src.as_bytes()).unwrap();
            assert_eq!(p.spans.iter().map(|s| s.parent).collect::<Vec<_>>(), [want], "{src:?}");
        }
    }

    /// 끝 줄바꿈 없는 마지막 줄을 새 블록이 먹어도 그 줄을 정의 안으로 읽지 않는다. 줄바꿈 유무로 판정이 달라지지 않는다.
    #[test]
    fn end_of_file_pairs() {
        for (src, want) in [
            ("[^a]:\n    text", "F F"),
            ("[^a]: note\n\nbody", "F 2 4"),
            ("[^a]: note\n\n# heading", "F 2 4"),
            ("[^a]:\n    [^b]: inner\n\nbody", "F F 3 5"),
            ("[^a]: note\nlazy", "F F"),
        ] {
            let n = count(src.as_bytes(), "\n") + 1;
            assert_eq!(spot_string(src, n), want, "{src:?}");
            assert_eq!(spot_string(&format!("{src}\n"), n), want, "{src:?} + 줄바꿈");
        }
    }

    /// 다른 규칙은 통과하고 넣어 보기(`keeps_at`)만이 거부하는 입력.
    #[test]
    fn rejected_only_by_trying() {
        assert_eq!(spot_string("0\n    - \n00\n-", 4), "B B B L");
        assert_eq!(spot_string("0\n    - \n00\n-\n", 5), "B B B L 5");
    }

    /// 모든 커서에서, 각주 정의 안이면 받지 않고, 받으면 실제로 넣은 표가 최상위이며 기존 글의 구조가 그대로다(Go 시험의 `checkInsert`).
    /// 받은 커서의 수를 돌려준다.
    fn check_insert(src: &str) -> usize {
        // 자리 판정이 넣어 보는 글(`SPOT_PROBE`)과 다른 실제 세 층
        const BLOCK: &[u8] =
            "<!-- itda-data {\"v\":1,\"dataset\":\"s\"} -->\n| 지점 | 매출(원) |\n| :-- | --: |\n| 강남 | 100 |\n\n\
            Table: 지점 매출 · 판1 기준\n"
                .as_bytes();
        let p = parse_spots(src.as_bytes()).unwrap();
        let before = p.outline(Some).unwrap();
        let norm = &p.r.src;
        let mut taken = 0;
        for line in 1..=p.r.lines.count() {
            let Ok(at) = insert_spot_at(src.as_bytes(), line as isize) else { continue };
            taken += 1;
            let inside = p.spans.iter().any(|s| (s.start..=s.end).contains(&line));
            assert!(!inside, "각주 정의 안 커서 {line} 를 받음 → {at}\n{src:?}");
            let (pos, text, _) = insert_text(norm, at as isize, BLOCK);
            let out = [&norm[..pos], &text, &norm[pos..]].concat();
            let lead = text.iter().take_while(|&&c| c == b'\n').count();
            let table = count(&norm[..pos], "\n") + lead + 2; // 기록 주석 다음 줄
            let shown = String::from_utf8_lossy(&out);
            let top = top_block_at(&out, table as isize).map(|t| (t.kind, t.start));
            assert_eq!(top, Some(("table", table)), "커서 {line} → 줄 {at}: 넣은 표가 최상위가 아님\n{shown:?}");
            let after = parse_spots(&out).unwrap().outline(inserted_lines(norm, pos, &text));
            assert_eq!(after.as_ref(), Some(&before), "커서 {line} → 줄 {at}: 기존 글이 바뀜\n{shown:?}");
        }
        taken
    }

    /// 각주 정의의 꼴·감싼 컨테이너·참조·중복·빈 줄·앞뒤·끝 줄바꿈의 모든 조합 960 문서(Go 의 `TestInsertSpotFootnoteCombos`).
    /// 끝 줄바꿈 유무로 판정이 달라지지 않는다.
    #[test]
    fn footnote_combos() {
        let wraps: [fn(&str) -> String; 4] = [
            str::to_owned,
            |s| format!("> {}", s.replace('\n', "\n> ")),
            |s| format!("- {}", s.replace('\n', "\n  ")),
            |s| format!(":::columns\n{s}\n:::"),
        ];
        let (mut docs, mut taken) = (0, 0);
        for def in ["[^a]: 글", "[^a]:\n    - 하나\n    - 둘", "[^a]: 하나\n\n    둘", "[^a]:", "[^a]: 하나\n게으른 줄"]
        {
            for def in wraps.map(|wrap| wrap(def)) {
                for (reference, twice, blanks, first) in
                    (0..24).map(|k| (["본문", "본문[^a]"][k % 2], k / 2 % 2 == 1, k / 4 % 3 + 1, k / 12 == 1))
                {
                    let sep = "\n".repeat(blanks + 1);
                    let defs = if twice { format!("{def}{sep}문단{sep}{def}") } else { def.clone() };
                    let doc = if first { format!("{defs}{sep}{reference}") } else { format!("{reference}{sep}{defs}") };
                    let n = count(doc.as_bytes(), "\n") + 1;
                    let with_eol = format!("{doc}\n");
                    taken += check_insert(&doc) + check_insert(&with_eol);
                    assert_eq!(spot_string(&doc, n), spot_string(&with_eol, n), "끝 줄바꿈 유무로 판정이 다름\n{doc:?}");
                    docs += 2;
                }
            }
        }
        assert_eq!(docs, 960);
        assert!(taken > 2000, "받은 커서가 {taken}개뿐");
    }

    /// 관찰이 끝나지 않았으면 구간을 믿지 않고 거부한다. 중첩 상한을 넘은 문서도 같다.
    #[test]
    fn incomplete_watch() {
        let src = "본문\n\n[^a]: 각주\n".as_bytes();
        assert!(parse_spots(src).is_some());
        assert!(parse_watched(src, |_, _| Rc::default()).is_none(), "미설치");
        let twice = |c: &mut Config, st: &Shared| {
            let w = watch_footnotes(c, st);
            w.borrow_mut().installed += 1;
            w
        };
        assert!(parse_watched(src, twice).is_none(), "두 번 설치");
        let never_closed = |c: &mut Config, st: &Shared| {
            let w = watch_footnotes(c, st);
            let span = FootnoteSpan { start: 0, end: 0, top_level: true, parent: NodeKind::DOCUMENT };
            w.borrow_mut().open.insert(Tree::default().new_document(), span);
            // 첫 노드(문서)는 각주로 닫히지 않는다
            w
        };
        assert!(parse_watched(src, never_closed).is_none(), "닫히지 않은 정의");
        let deep = format!("{}x\n\n본문\n", "> ".repeat(2000));
        assert_eq!(insert_spot_at(deep.as_bytes(), 3), Err("complex"));
        assert_eq!(insert_fits_at(deep.as_bytes(), 2, SPOT_PROBE.as_bytes()), Err("complex"));
    }

    /// 끝 줄바꿈 없는 글이 원문 빈 줄과 한 줄이 되어도 그 줄은 새 글이다.
    #[test]
    fn inserted_line_map() {
        let src = b"# h\n\n\nbody\n";
        let (pos, text, _) = insert_text(src, 2, b"<!-- c -->\n| a |\n|---|\n\nTable: x");
        assert_eq!((pos, text.as_slice()), (4, &b"\n<!-- c -->\n| a |\n|---|\n\nTable: x"[..]));
        let m = inserted_lines(src, pos, &text);
        let got: Vec<_> = (0..=11).map(m).collect();
        let new = [None; 6];
        assert_eq!(got, [&[Some(0), Some(1)][..], &new, &[Some(3), Some(4), Some(5), None]].concat());
    }
}
