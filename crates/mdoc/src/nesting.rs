//! 블록 중첩 깊이 상한(1.10) — 넘는 문서는 통째 안전 모드.
//!
//! goldmark 은 줄마다 열린 블록을 모두 돌고(줄당 O(깊이)) 한 줄에 n 겹을 열 때도 O(n²) 이다. 실제 파서가 컨테이너
//! 블록(인용·목록·:::·각주 정의·정의 목록 — 목록 항목·정의 설명은 목록·정의 목록과 한 겹)을 `MAX_NESTING_DEPTH`+1 번째 겹으로
//! 받아들이는 순간 그 파싱을 통째로 버리고([`Context::abort`]), 문서 전체를 원문 글자로 보인다([`render_raw`], 경고 too-complex 는 그 겹을
//! 연 줄에). 넘지 않으면 파싱을 끝까지 하고 결과는 상한이 없을 때와 같다 — 막거나 건너뛰는 블록이 없다.
//!
//! 깊이는 원문을 따로 훑어 추정하지 않고 goldmark 이 실제로 받아들인 블록의 조상으로 잰다. 그래서 코드·HTML·수식 안의 글자,
//! 인용 뒤 공백·탭 들여쓰기 같은 문법 차이는 판정에 들어오지 않는다.
//!
//! 받아들임의 근거: `open` 이 돌려준 노드를 버리고 다시 고르는 길은 `REQUIRE_PARAGRAPH` 분기 하나뿐이고, 깊이를 세는 파서 가운데 그것을
//! 돌려주는 것은 정의 목록의 첫 항목뿐이다. 그래서 정의 목록은 그 목록이 받아들여진 뒤 같은 줄에서 바로 이어 여는 정의 설명의 `open` 에서 센다.

use goldmark::Markdown;
use goldmark::ast::{NodeId, NodeKind, Tree};
use goldmark::parser::{BlockParser, Config, Context, State as Flags};
use goldmark::text::{Reader, SourceReader};
use goldmark::util::escape_html;

use crate::container::CLOSE_MARK;
use crate::doc::Doc;
use crate::gotext::{cat, count, replace_all};
use crate::mdoc::{RenderResult, WARN_TOO_COMPLEX, Warning};
use crate::meta::{Meta, split_frontmatter};
use crate::nodes::CONTAINER;
use crate::refscope::ScopedReferences;
use crate::state::Shared;

/// 컨테이너 블록 중첩의 상한이다. 목록 항목·정의 설명은 목록·정의 목록과 한 겹으로 센다
/// (`> - ` 반복은 인용과 목록을 합해 64겹). 사람이 쓰는 문서의 중첩은 몇 겹이다.
pub const MAX_NESTING_DEPTH: usize = 64;

/// 상한을 넘는 겹을 받아들인 순간 파싱을 멈추며 남기는 값 — 그 줄이다.
struct NestingAbort(usize);

/// n 과 그 조상 가운데 깊이에 들어가는 블록의 수다.
fn nesting_depth(tree: &Tree, n: NodeId) -> usize {
    let counted = |n: &NodeId| match tree.kind(*n) {
        NodeKind::BLOCKQUOTE | NodeKind::LIST | NodeKind::FOOTNOTE | NodeKind::DEFINITION_LIST => true,
        k => k == CONTAINER.kind(),
    };
    std::iter::successors(Some(n), |&n| tree.parent(n)).filter(counted).count()
}

/// 깊이에 들어가는 블록을 여는 블록 파서를 감싼다. 원래 `open` 을 그대로 부르고, 받아들여질 노드가 상한을 넘는
/// 겹이면 파싱을 멈춘다. 나머지는 그대로다.
struct NestingGate {
    inner: Box<dyn BlockParser>,
    st: Shared,
    /// 참이면 `open` 이 돌려준 노드가 한 겹이다(인용·목록·:::·각주 정의). 거짓이면 노드는 세지 않고 부모(정의 목록)까지 센다 — 정의 설명
    counts_self: bool,
}

impl BlockParser for NestingGate {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn trigger(&self) -> Option<&[u8]> {
        self.inner.trigger()
    }

    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, Flags)> {
        let (node, flags) = self.inner.open(parent, reader, cx)?;
        // 닫는 줄 표시는 겹이 아니다
        if cx.tree.kind(node) != CLOSE_MARK.kind() && !flags.has(Flags::REQUIRE_PARAGRAPH) {
            let st = self.st.borrow();
            if nesting_depth(&cx.tree, parent) + usize::from(self.counts_self) > st.nesting_limit {
                cx.abort(NestingAbort(st.lines.line(reader.peek_line().1.start)));
            }
        }
        Some((node, flags))
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Flags {
        self.inner.continue_block(node, reader, cx)
    }

    fn close(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        self.inner.close(node, reader, cx);
    }

    fn can_interrupt_paragraph(&self) -> bool {
        self.inner.can_interrupt_paragraph()
    }

    fn can_accept_indented_line(&self) -> bool {
        self.inner.can_accept_indented_line()
    }
}

/// 깊이에 들어가는 블록 파서에 [`NestingGate`] 를 씌운다(확장이 넣은 것까지 — 확장을 모두 끼운 뒤에 부른다).
/// 목록 항목은 목록 바로 안에서만 열린다(목록이 센다). 나머지는 자식을 갖지 않는 블록이다.
pub(crate) fn wrap_nesting_gates(c: &mut Config, st: &Shared) {
    let gated = ["Container", "Blockquote", "List", "Footnote", "DefinitionDescription"];
    for name in gated {
        let counts_self = name != "DefinitionDescription";
        let found = c.wrap_block_parser(name, |inner| Box::new(NestingGate { inner, st: st.clone(), counts_self }));
        assert!(found, "블록 파서 {name} 이 없음 — 중첩 상한을 걸지 못함");
    }
}

/// 상태의 원문을 파싱한다. 상한을 넘는 겹을 받아들이면 그 줄(1부터)을 돌려주고 AST 는 버린다.
pub(crate) fn parse_guarded(md: &Markdown, st: &Shared) -> Result<(Context, NodeId), usize> {
    let src = st.borrow().src.clone();
    let mut cx = Context::new();
    // 참조 정의에 출처(노트 안·밖)를 단다 — 노트 안 정의는 그 노트 안 참조에만 쓴다(refscope.rs)
    cx.references = std::rc::Rc::new(ScopedReferences { st: st.clone() });
    match md.parser.parse(&mut SourceReader::new(&src), &mut cx) {
        Ok(doc) => Ok((cx, doc)),
        Err(e) => Err(e.0.downcast_ref::<NestingAbort>().map_or(1, |a| a.0.max(1))),
    }
}

/// 본문에서 frontmatter 자리(빈 줄로 바꾼 줄)의 수다.
pub(crate) fn frontmatter_lines(src: &[u8], meta: &Meta) -> usize {
    split_frontmatter(src).filter(|_| meta.present).map_or(0, |(_, end)| count(&src[..end], "\n"))
}

/// 원문의 줄들이다. 끝 줄바꿈 뒤의 빈 줄은 세지 않는다.
pub(crate) fn body_lines(body: &[u8]) -> Vec<&[u8]> {
    let mut lines: Vec<&[u8]> = body.split(|&c| c == b'\n').collect();
    lines.pop_if(|l| l.is_empty());
    lines
}

/// 안전 모드의 결과다 — 본문 전체를 이스케이프한 원문 글자로 보인다. 줄마다 data-line(원문 줄)을 붙인 span 이고,
/// pre 의 data-line 은 첫 내용 줄이다(쪽 나눔 pager.js splitPre 가 조각마다 이어 단다). frontmatter 자리 skip 줄(본문에서는 빈 줄)은 뺀다.
/// 경고는 frontmatter 의 것과 too-complex 하나다(중단한 파싱의 경고는 버린다).
pub(crate) fn render_raw(meta: &Meta, body: &[u8], mut warnings: Vec<Warning>, over_line: usize, skip: usize) -> RenderResult {
    let lines = body_lines(body);
    let first = skip.min(lines.len());
    let mut html = cat![format!(r#"<pre class="raw-source" data-line="{}"><code>"#, first + 1)];
    for (i, l) in lines.iter().enumerate().skip(first) {
        html.extend(cat![format!(r#"<span data-line="{}">"#, i + 1), escape_raw(l), "</span>\n"]);
    }
    html.extend_from_slice(b"</code></pre>\n");
    let msg = format!("블록 중첩(인용·목록·::: 등)이 {MAX_NESTING_DEPTH} 겹을 넘어 문서 전체를 원문 글자로 보임");
    warnings.push(Warning::new(over_line, WARN_TOO_COMPLEX, msg));
    RenderResult { meta: meta.clone(), html, warnings, ..RenderResult::default() }
}

/// 원문 b 를 글자 그대로 보이는 HTML 이다.
pub(crate) fn escape_raw(b: &[u8]) -> Vec<u8> {
    escape_html(&replace_all(b, "\0", "\u{fffd}")).into_owned()
}

/// 노트를 빼야 하는 렌더(`Options::drop_notes`)나 발표자 노트가 있을 만한 문서가 블록 중첩 상한을 넘었을 때 본문 대신 내는 안내다.
pub const WITHHELD_NOTICE: &str = "이 문서는 구조가 너무 깊어 본문을 보일 수 없습니다.";

/// 발표자 노트로 적으려던 글이 본문에 있을 수 있는 문서(speakerexposed.rs)를 `Options::speaker` 없이 렌더할 때 본문 대신 내는 안내다.
/// 문서를 보는 사람이 읽는 글이라 까닭은 적지 않는다 — 저자는 경고(speaker-exposed)로 안다.
pub const EXPOSED_NOTICE: &str = "이 문서는 고치는 중이라 지금은 보일 수 없습니다.";

/// 본문을 낼 수 없는 문서다. HTML 은 안내 한 줄뿐이고 목차·문서 모델·원문은 없다.
pub(crate) fn withheld_doc(meta: &Meta, notice: &'static str, warnings: Vec<Warning>) -> Doc {
    let html = cat![r#"<p class="raw-withheld">"#, notice, "</p>\n"];
    let result = RenderResult { meta: meta.clone(), html, warnings, ..RenderResult::default() };
    Doc { result, withheld: Some(notice), ..Doc::default() }
}

/// 노트를 빼야 하는 문서의 안전 모드 결과다. [`render_raw`] 는 원문 글자 그대로라 노트를 뺄 수 없으므로 본문 대신 안내 한 줄만
/// 낸다. 목차·슬라이드 단계는 비고, 경고는 frontmatter 의 것과 too-complex 하나다(원문 글을 싣지 않는다).
pub(crate) fn withheld_raw(meta: &Meta, mut warns: Vec<Warning>, over_line: usize) -> Doc {
    let msg = format!("블록 중첩(인용·목록·::: 등)이 {MAX_NESTING_DEPTH} 겹을 넘어 노트를 뺄 수 없음 — 본문 대신 안내만 보임");
    warns.push(Warning::new(over_line, WARN_TOO_COMPLEX, msg));
    withheld_doc(meta, WITHHELD_NOTICE, warns)
}

#[cfg(test)]
mod tests {
    use goldmark::ast::{Walk, WalkStatus};

    use super::*;
    use crate::mdoc::{Options, parse_limit};
    use crate::state::Pass;

    /// 상한 없이 파싱한 트리의 가장 깊은 겹 수다. 각주 정의는 닫히며 문서 끝으로 옮겨져 이 방법으로 재지 못하므로 원문에 넣지 않는다.
    fn real_depth(src: &str) -> usize {
        let p = Pass::parse(src.as_bytes().into(), &Default::default(), &Default::default(), usize::MAX).unwrap();
        let (tree, mut walk, mut depth) = (&p.cx.tree, Walk::new(p.doc), 0);
        while let Some((n, entering)) = walk.next(tree, WalkStatus::Continue) {
            if entering {
                depth = depth.max(nesting_depth(tree, n));
            }
        }
        depth
    }

    /// 판정이 실제 깊이와 같고, 상한 안의 문서는 상한 없는 렌더와 같다. 안전 모드인지를 돌려준다.
    fn decision(src: &str) -> bool {
        let opts = Options::default();
        let got = parse_limit(src.as_bytes(), &opts, MAX_NESTING_DEPTH).unwrap().result;
        let raw = got.html.starts_with(b"<pre class=\"raw-source\"");
        assert_eq!(raw, real_depth(src) > MAX_NESTING_DEPTH, "{src:?}");
        if raw {
            assert_eq!(got.warnings.last().unwrap().code, WARN_TOO_COMPLEX);
        } else {
            let free = parse_limit(src.as_bytes(), &opts, usize::MAX).unwrap().result;
            assert!(got.html == free.html && got.warnings == free.warnings && got.toc == free.toc, "{src:?}");
        }
        raw
    }

    /// 이 파일 머리의 근거를 소스에서 다시 본다(Go 의 `TestNestingGoldmarkContract`): 연 노드를 버리는 길은 하나고, `REQUIRE_PARAGRAPH` 를
    /// 돌려주는 것은 정의 목록과 밑줄 제목뿐이다. 상한을 건 파서가 빠지면 [`wrap_nesting_gates`] 가 panic 한다.
    #[test]
    fn accepted_blocks_contract() {
        const FLAG: &str = "REQUIRE_PARAGRAPH";
        let mut users = Vec::new();
        for dir in ["extension", "parser"] {
            for e in std::fs::read_dir(testkit::repo("crates/goldmark/src").join(dir)).unwrap() {
                let path = e.unwrap().path();
                if std::fs::read_to_string(&path).unwrap().contains(FLAG) {
                    users.push(format!("{dir}/{}", path.file_name().unwrap().to_str().unwrap()));
                }
            }
        }
        users.sort();
        assert_eq!(users, ["extension/definition_list.rs", "parser/heading.rs", "parser/mod.rs"]);
        let parser = testkit::read("crates/goldmark/src/parser/mod.rs");
        assert_eq!(parser.matches(FLAG).count(), 2, "상수와, 여는 길의 판정 하나");
        assert!(!testkit::read("crates/mdoc/src/container.rs").contains(FLAG));
    }

    /// 얕은 문서는 되풀이해도, 같은 문서의 어느 꼴이어도 보통 렌더다.
    #[test]
    fn syntax_variants() {
        for unit in [
            "> :::note\n> 안내\n>:::\n>\n",
            ">:::note\n>안내\n>:::\n>\n",
            ">\t:::note\n>\t안내\n>\t:::\n>\n",
            "-\t:::note\n\t안내\n\t:::\n\n",
            "1.\t:::note\n\t안내\n\t:::\n\n",
            "- :::note\n  안내\n  :::\n\n",
            "> :::note\n> 안내\n> :::\n>\n",
            "> - :::tip\n>   안내\n>   :::\n",
            "  :::note\n  안내\n:::\n\n",
            "- a\n\n\t:::note\n\t```\n\t:::\n\t```\n\t:::\n\n",
            "용어\n: :::note\n  안내\n  :::\n\n",
            "1. 단계\n\n   :::note\n   안내\n\n   ```sh\n   x\n   ```\n   :::\n",
        ] {
            for n in [64, 65, 200] {
                assert!(!decision(&unit.repeat(n)), "{unit:?} ×{n}");
            }
        }
    }

    /// 조각을 아무렇게나 이은 문서. 열에 하나는 상한 언저리의 깊은 조각을 섞는다.
    #[test]
    fn random_docs() {
        #[rustfmt::skip]
        const ATOMS: &[&str] = &[
            "글 ", "- 항목\n", "1. 번호\n", "> 인용\n", "\n", ":::box\n", ":::\n", ":::note\n안\n:::\n", "| a | b |\n|---|---|\n| 1 | 2 |\n",
            "## 제목\n", "    들여쓴 코드\n", "[링크](#a) ", "$x^2$ ", "$$\n", "```\n", "<div>\n", "</div>\n", "용어\n: 설명\n",
            "  - 안 항목\n", "> > 두 겹\n", "- [ ] 할 일\n", "* 별\n", "+ 더하기\n", "2) 괄호\n", "---\n", "[TOC]\n", "\\\n",
            "*", "**", "_", "x~", "x~~", "x`", "> ", "- ", "1. ", "#", "## ", "\n\n", "    ", "| ", "[", "]", "!", "\\", "$", "{", "}", "&", "=", " ", "가",
        ];
        let mut seed = 126_u64;
        let mut rnd = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let (docs, mut raw) = (if cfg!(debug_assertions) { 2000 } else { 10_000 }, 0);
        for i in 0..docs {
            let mut src = String::new();
            for _ in 0..=rnd(40) {
                if i % 10 == 9 && rnd(8) == 0 {
                    let n = MAX_NESTING_DEPTH - 2 + rnd(5);
                    src += &match rnd(4) {
                        0 => "> ".repeat(n) + "x\n",
                        1 => ":::box\n".repeat(n),
                        2 => "1. ".repeat(n) + "x\n",
                        _ => "> - ".repeat(MAX_NESTING_DEPTH / 2 - 1 + rnd(3)) + "x\n",
                    };
                } else {
                    src += ATOMS[rnd(ATOMS.len())];
                }
            }
            let is_raw = decision(&src);
            assert!(i % 10 == 9 || !is_raw, "깊은 조각 없는 문서가 안전 모드 {src:?}");
            raw += usize::from(is_raw);
        }
        assert!(raw >= docs / 100, "상한을 넘는 문서가 너무 적음: {raw}");
    }
}
