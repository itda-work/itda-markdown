//! 수식(1.10). 표기는 Pandoc tex_math_dollars 다:
//!
//!   - `$…$` 글 안 수식: 여는 $ 바로 뒤가 공백이 아니고, 닫는 $ 바로 앞이 공백이 아니며, 닫는 $ 바로 뒤가 숫자가 아니다.
//!     그래서 "$30 와 $40" 같은 금액은 수식이 아니다. 줄을 넘어도 되지만(빈 줄은 문단을 끝낸다) 공백 바로 뒤의 $ 는 닫지 못한다.
//!   - `$$…$$` 블록 수식: 글 안에 있으면 그 자리에서 블록 꼴로, 줄 머리의 $$ 로 시작하면 블록 하나다(빈 줄 전까지 닫는 $$ 를 찾는다).
//!   - `\$` 는 글자 $ 다(goldmark 의 이스케이프 — 이 파서가 불리지 않는다). 수식 안의 \$ 는 닫지 않는다.
//!   - 코드·코드 블록 안의 $ 는 글자다(코드가 먼저 읽힌다). ```` ```math ```` 코드 블록은 GitHub 처럼 블록 수식이다.
//!   - 표 칸 안에서는 `\|` 가 | 다(GFM 규칙 — 칸을 나누지 않는 세로줄). 칸 안에서 ‖ 는 \Vert 로 쓴다.
//!
//! 그리기는 texmath(Temml → 허용 목록 MathML). 그리지 못한 수식은 원문 글자 그대로 두고 줄 번호 경고를 낸다.

use goldmark::ast::{NodeId, NodeKind, NodeType, Tree, WalkStatus};
use goldmark::parser::{self, BlockParser, Context, InlineParser};
use goldmark::renderer::RenderContext;
use goldmark::text::{BlockReader, Reader, Segment, SourceReader, lines_value};
use goldmark::util::{escape_html, is_blank};

use crate::gotext::{cat, clip_runes, replace_all, trim_right, trim_space};
use crate::mathscan::{TexScanner, TexTok};
use crate::mdoc::WARN_MATH;
use crate::nodes::{MATH_BLOCK, MATH_INLINE};
use crate::render::{HtmlRenderer, data_attrs};
use crate::state::{Shared, State};

/// 문서 하나에서 그리는 수식 수의 상한이다. 넘는 수식은 원문 글자로 둔다(경고 한 번).
pub const MAX_MATH_PER_DOC: usize = 2000;

/// 글 안의 `$…$` 또는 `$$…$$` 다.
#[derive(Debug)]
pub struct MathInline {
    pub tex: Vec<u8>,
    /// 구분자를 포함한 원문 — 그리지 못하면 이 글자를 낸다
    pub raw: Vec<u8>,
    pub display: bool,
    pub line: usize,
}

/// 줄 머리의 $$ 로 연 블록 수식이다. closed 가 거짓이면 닫는 $$ 없이 끝난 것이다(원문 + 경고).
#[derive(Debug, Default)]
pub struct MathBlock {
    pub(crate) closed: bool,
    /// 읽은 줄(여는 $$·닫는 $$ 포함, 인용·목록 표지 뺌) — 그리지 못하면 이 원문을 그대로 낸다
    pub(crate) raw: Vec<Segment>,
    sc: TexScanner,
    /// 지금 열린 \text{…} 의 } 를 가린 주석의 줄의 % 부터다(sc.text_pct 가 있을 때만) — 닫히지 않으면 그 까닭으로 알린다.
    pct_text: Vec<u8>,
}

impl MathBlock {
    /// 블록 수식의 한 줄을 읽어(상태는 줄을 넘어 이어진다) 닫는 $$ 의 자리를 찾는다. 둘째 값은 그 $$ 뒤에 글이 더 있는지다.
    /// 이스케이프 판정은 TexScanner 가 한다 — a\\$$ 의 $$ 는 닫는다.
    fn scan_line(&mut self, line: &[u8]) -> Option<(usize, bool)> {
        self.sc.newline();
        let mut i = 0;
        while i < line.len() {
            let had = self.sc.text_pct.is_some();
            let (next, tok) = self.sc.step(line, i);
            if let Some(at) = self.sc.text_pct.filter(|_| !had) {
                self.pct_text = line[at..].to_vec();
            }
            if tok == TexTok::Dollar && line.get(next) == Some(&b'$') {
                return Some((i, !trim_space(&line[i + 2..]).is_empty()));
            }
            i = next;
        }
        None
    }

    /// 읽은 줄 그대로(구분자 포함, 끝 줄바꿈 뺌).
    pub(crate) fn raw_text(&self, src: &[u8]) -> Vec<u8> {
        trim_right(&lines_value(&self.raw, src), b"\n").to_vec()
    }
}

// ---- 글 안 수식

pub(crate) struct MathInlineParser {
    pub st: Shared,
}

impl InlineParser for MathInlineParser {
    fn name(&self) -> &'static str {
        "MathInline"
    }

    fn trigger(&self) -> &[u8] {
        b"$"
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        self.scan(parent, block, cx)
    }
}

impl MathInlineParser {
    pub(crate) fn node(
        &self,
        parent: NodeId,
        src: &[u8],
        (start, stop): (isize, isize),
        tex: &[u8],
        display: bool,
        cx: &mut Context,
    ) -> NodeId {
        let tex = trim_space(tex);
        let tex = if in_table_cell(&cx.tree, parent) { replace_all(tex, r"\|", "|") } else { tex.to_vec() };
        let raw = src[start as usize..stop as usize].to_vec();
        let line = self.st.borrow().lines.line(start);
        cx.tree.new_ext(&MATH_INLINE, NodeType::Inline, false, MathInline { tex, raw, display, line })
    }
}

/// n(자신 포함)이 표 칸 안인지다.
pub(crate) fn in_table_cell(tree: &Tree, n: NodeId) -> bool {
    std::iter::successors(Some(n), |&n| tree.parent(n)).any(|n| tree.kind(n) == NodeKind::TABLE_CELL)
}

// ---- 블록 수식: 줄 머리의 $$

pub(crate) struct MathBlockParser {
    pub st: Shared,
}

impl BlockParser for MathBlockParser {
    fn name(&self) -> &'static str {
        "MathBlock"
    }

    fn trigger(&self) -> Option<&[u8]> {
        Some(b"$")
    }

    fn open(&self, _parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, parser::State)> {
        let (line, seg) = reader.peek_line();
        let line = line?;
        let pos = cx.block_offset?;
        if !line[pos..].starts_with(b"$$") || line[pos..].starts_with(b"$$$") {
            return None;
        }
        let from = seg.start + pos as isize;
        let mut n = MathBlock { raw: vec![Segment::new(from, seg.stop)], ..MathBlock::default() };
        let rest = &line[pos + 2..];
        let (inner, state) = match n.scan_line(rest) {
            // $$x$$ 뒤에 글이 있으면 문단 안의 수식이다(글 안 파서가 읽는다). 빈 $$ $$ 도 문단(글자)이다
            Some((k, trailing)) if trailing || trim_space(&rest[..k]).is_empty() => return None,
            Some((k, _)) => {
                n.closed = true;
                (Some(Segment::new(from + 2, from + 2 + k as isize)), parser::State::CLOSE)
            }
            None => ((!trim_space(rest).is_empty()).then(|| Segment::new(from + 2, seg.stop)), parser::State::NO_CHILDREN),
        };
        let node = cx.tree.new_ext(&MATH_BLOCK, NodeType::Block, true, n);
        cx.tree[node].lines.extend(inner);
        reader.advance_to_eol();
        Some((node, state))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> parser::State {
        let (line, seg) = reader.peek_line();
        let line = line.unwrap_or_default();
        if is_blank(&line) {
            return parser::State::CLOSE; // 빈 줄 — 닫는 $$ 없이 끝남(close 가 경고)
        }
        let Some(n) = cx.tree.ext_mut::<MathBlock>(node) else { return parser::State::CLOSE };
        n.raw.push(seg);
        if let Some((k, false)) = n.scan_line(&line) {
            n.closed = true;
            if !trim_space(&line[..k]).is_empty() {
                cx.tree[node].lines.push(Segment::new(seg.start, seg.start + k as isize));
            }
            reader.advance_to_eol();
            return parser::State::CLOSE;
        }
        // 줄 가운데의 $$(뒤에 글이 있음)는 닫지 않는다 — 그 줄은 내용이고 Temml 이 오류를 알린다
        cx.tree[node].lines.push(seg);
        reader.advance_to_eol();
        parser::State::CONTINUE | parser::State::NO_CHILDREN
    }

    fn close(&self, node: NodeId, _reader: &mut SourceReader<'_>, cx: &mut Context) {
        let Some(n) = cx.tree.ext::<MathBlock>(node).filter(|n| !n.closed) else { return };
        let mut msg = cat!["닫는 $$ 가 없어 수식을 그리지 않고 원문 그대로 둠"];
        if n.sc.text_pct.is_some() {
            // 그 \text 가 닫혔으면 step 이 지웠다 — % 가 까닭이 아니다
            let why = cat![
                " — \\text{…} 안의 「",
                clip_lost(&n.pct_text),
                "」(% 부터 줄 끝)는 TeX 주석이라 닫는 } 를 가림, 퍼센트 기호면 \\%"
            ];
            msg.extend(why);
        }
        let mut st = self.st.borrow_mut();
        let line = st.lines.line(cx.tree.pos(node));
        st.warn(line, WARN_MATH, msg);
    }

    fn can_interrupt_paragraph(&self) -> bool {
        true
    }

    fn can_accept_indented_line(&self) -> bool {
        false
    }
}

/// 블록의 줄을 이어 붙인 원문이다(앞뒤 공백을 뗀다).
pub(crate) fn raw_lines(tree: &Tree, n: NodeId, src: &[u8]) -> Vec<u8> {
    trim_space(&lines_value(&tree[n].lines, src)).to_vec()
}

// ---- 그리기

impl State {
    /// 수식 하나를 그린다. 그리지 못하면 경고를 남긴다(원문은 부른 쪽이 글자로 쓴다).
    /// `Options::no_math` 면 렌더러를 부르지 않고 경고 없이 `None` 이다 — 수식을 그리는 모든 길의 마지막 문이다.
    pub(crate) fn math(&mut self, tex: &[u8], display: bool, line: usize) -> Option<String> {
        if self.opts.no_math {
            return None;
        }
        self.math_count += 1;
        if self.math_count > MAX_MATH_PER_DOC {
            if self.math_count == MAX_MATH_PER_DOC + 1 {
                self.warn(line, WARN_MATH, format!("수식이 {MAX_MATH_PER_DOC} 개를 넘어 뒤의 수식은 원문 그대로 둠"));
            }
            return None;
        }
        match texmath::render(tex, display) {
            Err(e) => {
                self.warn(line, WARN_MATH, format!("수식을 그리지 않고 원문 그대로 둠: {e}"));
                None
            }
            Ok(out) => {
                if let Some(lost) = percent_loss(tex) {
                    let msg = cat!["수식 안의 「", lost, "」(% 부터 줄 끝)는 TeX 주석이라 그리지 않음 — 퍼센트 기호면 \\%"];
                    self.warn(line, WARN_MATH, msg);
                }
                Some(out)
            }
        }
    }
}

/// 경고에 실을 사라진 글이다 — 앞뒤 공백을 떼고 20자가 넘으면 줄인다.
pub(crate) fn clip_lost(s: &[u8]) -> Vec<u8> {
    let s = trim_space(s);
    clip_runes(s, 20).map_or_else(|| s.to_vec(), |c| cat![c, "…"])
}

/// TeX 주석(이스케이프하지 않은 %)이 보일 글을 조용히 지우는 첫 자리를 돌려준다.
/// 그런 자리는 둘이다: 숫자 바로 뒤의 %(「50%」 — 퍼센트로 쓴 것이다. 그리면 % 가 사라진다), 그리고 같은 줄에서 앞뒤로 글이 있는
/// %(「a % b」 — 뒤의 글이 사라진다). 줄 머리(공백 뒤)부터 시작하는 주석 줄과 줄 끝에 홀로 남은 % 는 일부러 쓴 주석으로 보고 둔다.
/// 이스케이프는 TexScanner 와 같다 — \ 는 다음 글자와 짝이라 \% 는 글자이고 \\% 의 % 는 주석이다.
/// 돌려주는 값은 % 부터 그 줄 끝까지(앞뒤 공백을 뗌, 길면 줄임)다.
fn percent_loss(tex: &[u8]) -> Option<Vec<u8>> {
    for line in tex.split(|&c| c == b'\n') {
        let mut i = 0;
        while i < line.len() {
            match line[i] {
                b'\\' => i += 1, // 짝 글자를 건너뛴다
                b'%' => {
                    let after_digit = i > 0 && line[i - 1].is_ascii_digit();
                    if after_digit || !trim_space(&line[..i]).is_empty() && !trim_space(&line[i + 1..]).is_empty() {
                        return Some(clip_lost(&line[i..]));
                    }
                    break; // 이 줄의 나머지는 주석이다
                }
                _ => {}
            }
            i += 1;
        }
    }
    None
}

impl HtmlRenderer {
    pub(crate) fn math_inline(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        let Some(n) = cx.tree.ext::<MathInline>(node).filter(|_| entering) else { return WalkStatus::SkipChildren };
        let mut st = self.st.borrow_mut();
        if st.opts.no_math {
            // 수식을 끈 렌더: 구분자를 포함한 원문을 코드 글자로(그리지 못한 수식의 오류 표시와 구별한다).
            // 표 칸 안에서는 \| 가 | 다(GFM) — 보는 사람에게 원문에 없는 역슬래시를 보이지 않는다
            let raw = if in_table_cell(cx.tree, node) { replace_all(&n.raw, r"\|", "|") } else { n.raw.clone() };
            cx.push(cat!["<code>", escape_html(&raw), "</code>"]);
            return WalkStatus::SkipChildren;
        }
        if let Some(out) = st.math(&n.tex, n.display, n.line) {
            cx.push(&out);
            st.math_out.insert(node, out);
        } else {
            let out = cat![r#"<span class="math-error">"#, escape_html(&n.raw), "</span>"];
            cx.push(out);
        }
        WalkStatus::SkipChildren
    }

    pub(crate) fn math_block(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        let Some(n) = cx.tree.ext::<MathBlock>(node).filter(|_| entering) else { return WalkStatus::SkipChildren };
        let (closed, raw) = (n.closed, n.raw_text(cx.source));
        let mut st = self.st.borrow_mut();
        if st.opts.no_math {
            // 수식을 끈 렌더: 읽은 줄 그대로(구분자 포함)를 ```math 의 원문과 같은 꼴의 코드 블록에
            cx.push("<pre");
            data_attrs(cx, node);
            cx.push(cat![r#"><code class="language-math">"#, escape_html(&raw), "\n</code></pre>\n"]);
            return WalkStatus::SkipChildren;
        }
        if closed {
            let line = st.lines.line(cx.tree.pos(node));
            if let Some(out) = st.math(&raw_lines(cx.tree, node, cx.source), true, line) {
                math_div(cx, node, &out);
                st.math_out.insert(node, out);
                return WalkStatus::SkipChildren;
            }
        }
        // 그리지 못한 블록: 원문 줄을 그대로(구분자 포함) 한 문단에
        cx.push(r#"<p class="math-error""#);
        data_attrs(cx, node);
        cx.push(cat![">", escape_html(&raw), "</p>\n"]);
        WalkStatus::SkipChildren
    }
}

pub(crate) fn math_div(cx: &mut RenderContext<'_>, n: NodeId, out: &str) {
    cx.push(r#"<div class="math-display""#);
    data_attrs(cx, n);
    cx.push(cat![">", out, "</div>\n"]);
}
