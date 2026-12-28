//! 블록 중첩 상한(`nesting.rs`)의 시험 — Go 의 `nesting_test.go`·`nestingcmp_test.go` 가운데 지어낸 문서로 판정을 보는 것이다.
//!
//! 문서의 결과는 둘 가운데 하나다. 실제 깊이가 상한 안이면 상한 없는 렌더와 결과 전체가 같고, 넘으면 문서 전체가 원문 글자이며 경고는 65번째
//! 겹을 연 줄에 난다. 실제 깊이는 제품의 판정([`nesting_depth`](super::nesting))을 쓰지 않고 여기서 따로 센다([`real_depth`]).
//!
//! 생성기와 조각은 Go 시험과 같고 난수는 다르다(씨는 고정). 글은 Go 시험의 것이 아니다. 개발 빌드는 문서 수를 줄이고([`cases`]), Go 시험과
//! 같은 수는 릴리스 빌드(`just rs-props`, CI 의 `rust-wasm` 잡)에서 본다.

use std::cell::RefCell;
use std::rc::Rc;

use goldmark::ast::{NodeId, NodeKind};
use goldmark::parser::{BlockParser, Context, State as Flags};
use goldmark::text::SourceReader;
use testkit::{Rng, cases};

use crate::mdoc::{Options, RenderResult, WARN_TOO_COMPLEX, normalize, parse_limit};
use crate::meta::parse_frontmatter;
use crate::nesting::MAX_NESTING_DEPTH;
use crate::nodes::CONTAINER;
use crate::state::Pass;
use crate::textprop_test::{TEXT_ATOMS, rendered_text};

/// 받아들인 블록의 가장 깊은 겹과, 65번째 겹인 블록 가운데 가장 앞의 자리.
#[derive(Default)]
struct Depths {
    max: usize,
    first_over: Option<isize>,
}

/// 블록이 닫힐 때 겹을 센다. 원래 `close` 보다 먼저 센다 — 각주 정의는 `close` 에서 문서 끝 목록으로 옮겨진다. 받아들인 블록은 모두 닫히고, 다시
/// 고르느라 버린 것은 닫히지 않는다.
struct DepthRecorder {
    inner: Box<dyn BlockParser>,
    seen: Rc<RefCell<Depths>>,
}

impl BlockParser for DepthRecorder {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn trigger(&self) -> Option<&[u8]> {
        self.inner.trigger()
    }

    fn open(&self, parent: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Option<(NodeId, Flags)> {
        self.inner.open(parent, reader, cx)
    }

    fn continue_block(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) -> Flags {
        self.inner.continue_block(node, reader, cx)
    }

    fn close(&self, node: NodeId, reader: &mut SourceReader<'_>, cx: &mut Context) {
        let counted = [NodeKind::BLOCKQUOTE, NodeKind::LIST, CONTAINER.kind(), NodeKind::FOOTNOTE, NodeKind::DEFINITION_LIST];
        let (tree, mut depth, mut at) = (&cx.tree, 0, Some(node));
        while let Some(n) = at {
            depth += usize::from(counted.contains(&tree.kind(n)));
            at = tree.parent(n);
        }
        let mut seen = self.seen.borrow_mut();
        seen.max = seen.max.max(depth);
        // 정의 목록의 겹은 그 안의 정의 설명을 연 줄이다
        let kind = tree.kind(node);
        let opens = kind == NodeKind::DEFINITION_DESCRIPTION || kind != NodeKind::DEFINITION_LIST && counted.contains(&kind);
        if depth == MAX_NESTING_DEPTH + 1 && opens {
            let pos = tree.pos(node);
            seen.first_over = Some(seen.first_over.map_or(pos, |p| p.min(pos)));
        }
        drop(seen);
        self.inner.close(node, reader, cx);
    }

    fn can_interrupt_paragraph(&self) -> bool {
        self.inner.can_interrupt_paragraph()
    }

    fn can_accept_indented_line(&self) -> bool {
        self.inner.can_accept_indented_line()
    }
}

/// 상한 없이 파싱하는 동안 받아들인 컨테이너 블록의 가장 깊은 겹 수와, 65번째 겹을 연 줄(없으면 0)이다(Go 시험의 `realDepth`).
fn real_depth(src: &str) -> (usize, usize) {
    let src = normalize(src.as_bytes());
    let (meta, body, ..) = parse_frontmatter(&src, &[]);
    let seen = Rc::new(RefCell::new(Depths::default()));
    let p = Pass::parse_with(body.into(), &Rc::new(meta), &Default::default(), usize::MAX, |c, _| {
        for name in ["Container", "Blockquote", "List", "Footnote", "DefinitionList", "DefinitionDescription"] {
            assert!(c.wrap_block_parser(name, |inner| Box::new(DepthRecorder { inner, seen: seen.clone() })), "{name}");
        }
    });
    let p = p.unwrap();
    let seen = seen.borrow();
    (seen.max, seen.first_over.map_or(0, |pos| p.st.borrow().lines.line(pos)))
}

fn draw(src: &str, limit: usize) -> RenderResult {
    parse_limit(src.as_bytes(), &Options::default(), limit).unwrap().result
}

/// 판정이 실제 깊이와 같은지 보고, 안전 모드면 그 결과를 돌려준다(Go 시험의 `assertDecision`).
#[track_caller]
fn decision(src: &str) -> Option<RenderResult> {
    let (depth, over_line) = real_depth(src);
    let mut got = draw(src, MAX_NESTING_DEPTH);
    let raw = got.html.starts_with(b"<pre class=\"raw-source\"");
    assert_eq!(raw, depth > MAX_NESTING_DEPTH, "실제 깊이 {depth} 인데 안전 모드 {raw}\n{src:?}");
    if raw {
        let w = got.warnings.last().unwrap();
        assert_eq!((w.code, w.line), (WARN_TOO_COMPLEX, over_line), "{src:?}");
        return Some(got);
    }
    let mut free = draw(src, usize::MAX);
    assert!(std::mem::take(&mut got.html) == std::mem::take(&mut free.html), "상한 없는 렌더와 HTML 이 다름\n{src:?}");
    assert_eq!(format!("{got:?}"), format!("{free:?}"), "{src:?}");
    None
}

/// [`decision`] 에 더해, 안전 모드면 원문에 있는 표식이 결과 글자에 남는지 본다(Go 시험의 `assertFamily`). 안전 모드인지를 돌려준다.
#[track_caller]
fn family<'a>(src: &str, marks: impl IntoIterator<Item = &'a str>) -> bool {
    let Some(r) = decision(src) else { return false };
    let text = rendered_text(&r.html);
    let gone: Vec<_> = marks.into_iter().filter(|m| src.contains(m) && !text.contains(m)).collect();
    assert!(gone.is_empty(), "안전 모드에서 {gone:?} 가 사라짐\n{src:?}");
    true
}

/// 이 판정기가 겹을 세는지 — 컨테이너 종류마다 n 겹을 n 으로 세고, 상한 바로 위의 줄을 짚는다.
#[test]
fn oracle_counts() {
    let list = |n: usize| (0..n).map(|k| format!("{}- 단계\n", "  ".repeat(k))).collect::<String>();
    let defs = |n: usize| (0..n).map(|k| format!("{0}용어\n{0}: 설명\n\n", "  ".repeat(k))).collect::<String>();
    for n in [3, MAX_NESTING_DEPTH, MAX_NESTING_DEPTH + 1, MAX_NESTING_DEPTH + 5] {
        for (src, line_of_65th) in [
            (format!("{} 끝\n", ">".repeat(n)), 1),
            (format!("{}끝\n", "1. ".repeat(n)), 1),
            (list(n), 65),
            (format!("{}안\n{}", ":::box\n".repeat(n), ":::\n".repeat(n)), 65),
            (format!("본문[^a]\n\n{}끝\n", "[^a]: ".repeat(n)), 3),
            (defs(n), 64 * 3 + 2),
        ] {
            let line = if n > MAX_NESTING_DEPTH { line_of_65th } else { 0 };
            assert_eq!(real_depth(&src), (n, line), "{src:?}");
            assert_eq!(decision(&src).is_some(), n > MAX_NESTING_DEPTH);
        }
    }
}

/// 사람이 쓰는 모양의 문서를 짓는다. 줄 머리는 바깥 컨테이너의 이어지는 줄 머리(`cont`)를 지킨다(Go 시험의 `realDocGen`).
struct RealDoc<'a> {
    rng: &'a mut Rng,
    out: String,
    /// 블록 사이 빈 줄을 가끔 뺀다(목록·제목·펜스가 문단에 바로 붙는 문서)
    tight: bool,
}

impl RealDoc<'_> {
    fn new(rng: &mut Rng, tight: bool) -> RealDoc<'_> {
        RealDoc { rng, out: String::new(), tight }
    }

    fn line(&mut self, prefix: &str, s: &str) {
        let prefix = if s.is_empty() { prefix.trim_end_matches(' ') } else { prefix };
        self.out.extend([prefix, s, "\n"]);
    }

    fn words(&mut self) -> String {
        const WORDS: &[&str] =
            &["문서", "보고", "**굵게**", "`코드`", "[링크](#a)", "$x^2$", "값", "2024년", "합계", "다음", "단계를", "확인한다"];
        let n = 2 + self.rng.below(8);
        (0..n).map(|_| self.rng.pick(WORDS)).collect::<Vec<_>>().join(" ")
    }

    /// 블록 n 개. 첫 줄 머리는 `first`, 그 뒤는 `cont`. `d` 는 지금 겹 수다(컨테이너는 4 겹 밑에서만 연다).
    fn blocks(&mut self, n: usize, d: usize, first: &str, cont: &str) {
        for i in 0..n {
            if i > 0 && (!self.tight || !self.rng.one_in(4)) {
                self.line(cont, "");
            }
            self.block(d, if i == 0 { first } else { cont }, cont);
        }
    }

    fn block(&mut self, d: usize, p: &str, cont: &str) {
        match self.rng.below(if d < 4 { 14 } else { 9 }) {
            0 | 1 => {
                let w = self.words();
                self.line(p, &w);
                for _ in 0..self.rng.below(3) {
                    let w = self.words();
                    self.line(cont, &w);
                }
            }
            2 => {
                let head = "#".repeat(1 + self.rng.below(4)) + " " + &self.words();
                self.line(p, &head);
            }
            3 => {
                let open = self.rng.pick(&["```", "```js", "```markdown", "```sh"]);
                self.line(p, open);
                for _ in 0..1 + self.rng.below(6) {
                    if self.rng.one_in(6) {
                        // 콜아웃 문법 예시(여는 줄과 닫는 줄의 짝)
                        [":::note", "예시", ":::"].iter().for_each(|l| self.line(cont, l));
                        continue;
                    }
                    let l =
                        self.rng.pick(&["x := 1", ":::", "> > > 인용 모양", "- - 목록 모양", "    들여쓴 줄", "<div>", "<!--"]);
                    self.line(cont, l);
                }
                self.line(cont, "```");
            }
            4 => {
                self.line(p, "$$");
                self.line(cont, "\\sum_{i=1}^n i");
                self.line(cont, "$$");
            }
            5 => {
                self.line(p, "| 항목 | 값 |");
                self.line(cont, "|---|---:|");
                for _ in 0..1 + self.rng.below(5) {
                    let row = format!("| {} | 12 |", self.words());
                    self.line(cont, &row);
                }
            }
            6 => {
                let open = format!(":::chart{{type={}}}", self.rng.pick(&["bar", "line", "pie"]));
                self.line(p, &open);
                ["| 월 | 매출 |", "|---|---|", "| 1월 | 10 |", ":::"].iter().for_each(|l| self.line(cont, l));
            }
            7 => {
                self.line(p, "용어");
                let def = format!(": {}", self.words());
                self.line(cont, &def);
            }
            8 => {
                let l = self.rng.pick(&["<!-- 메모 -->", "본문[^1] 각주", "---", "[TOC]"]);
                self.line(p, l);
            }
            9 | 10 => {
                let marker = self.rng.pick(&["- ", "1. "]);
                let inner = format!("{cont}{}", " ".repeat(marker.len()));
                for k in 0..1 + self.rng.below(5) {
                    let first = format!("{}{marker}", if k == 0 { p } else { cont });
                    let n = 1 + self.rng.below(3);
                    self.blocks(n, d + 1, &first, &inner);
                }
            }
            11 => {
                let n = 1 + self.rng.below(3);
                self.blocks(n, d + 1, &format!("{p}> "), &format!("{cont}> "));
            }
            _ => {
                let open = self.rng.pick(&[":::note", ":::tip", ":::warning", ":::box{.wide}", ":::details"]);
                self.line(p, open);
                let n = 1 + self.rng.below(3);
                self.blocks(n, d + 1, cont, cont);
                self.line(cont, ":::");
            }
        }
    }
}

/// 얕은 문서는 되풀이해도 보통 렌더다. 무작위 문서는 인용 뒤 공백·탭 들여쓰기 같은 어느 꼴로 바꿔도 판정이 그 꼴의 실제 깊이와 같다(Go 의
/// `TestNestingSyntaxVariants`).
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
            assert!(decision(&unit.repeat(n)).is_none(), "{unit:?} ×{n}");
        }
    }
    let mut rng = Rng(1265);
    let mut raw = 0;
    let docs = cases(40, 400);
    for i in 0..docs {
        let mut g = RealDoc::new(&mut rng, i % 2 == 1);
        let n = 5 + g.rng.below(30);
        g.blocks(n, 0, "", "");
        let mut src = g.out;
        if i % 4 == 0 {
            let deep = rng.pick(&["> ", "- ", "> :::box\n", "  - "]);
            src += &(deep.repeat(60 + rng.below(10)) + "끝\n");
        }
        let tabs = src.split_inclusive('\n').map(|l| l.strip_prefix("    ").map_or(l.to_owned(), |l| format!("\t{l}")));
        let tabs: String = tabs.collect();
        for form in [src.replace("> ", ">"), src.replace("> ", ">\t"), tabs, src.replace("- ", "-\t"), src] {
            raw += usize::from(decision(&form).is_some());
        }
    }
    assert!(raw > docs / 4, "상한을 넘은 문서가 {raw}개뿐");
}

/// 상한 아래의 보통 문서는 크기와 무관하게 보통 렌더다(Go 의 `TestNestingNormalDocsNotFlagged` 가운데 지은 문서. 저장소의 문서는
/// `tests/guides/repo_docs.rs` 가 본다).
#[test]
fn normal_docs() {
    let json = format!("- a\n\n```json\n{}```\n", format!("{}{{\n", " ".repeat(140)).repeat(50));
    for (unit, n) in [
        (":::note\n글\n\n```js\nx\n```\n\n- a\n- b\n:::\n\n", 200),
        (":::tabs\n:::tab\n## 제목\n```\n:::\n```\n:::\n:::tab\n> 인용\n\n:::\n:::\n\n", 100),
        ("1. 단계\n\n   :::note\n   글\n   :::\n\n## 다음\n\n", 100),
        ("> :::note\n> 글\n> :::\n\n", 100),
        (":::note\n```markdown\n:::tip\n안\n:::\n```\n:::\n\n# 절\n\n", 30),
        (&json, 1),
        ("# 제목\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n---\n\n", 200),
        ("2024. 10. 14. 오늘\n", 100),
        ("- :::note\n  안내\n  :::\n\n", 200),
        ("1. 단계\n\n   :::note\n   안내\n\n   ```sh\n   x\n   ```\n   :::\n", 200),
        ("> :::note\n> 안내\n> :::\n>\n", 200),
        ("> - :::tip\n>   안내\n>   :::\n", 200),
        ("  :::note\n  안내\n:::\n\n", 200),
        ("용어\n: :::note\n  안내\n  :::\n\n", 200),
    ] {
        assert!(decision(&unit.repeat(n)).is_none(), "{unit:?} ×{n}: 안전 모드");
    }
}

/// 현실적인 큰 문서도 보통 렌더다 — 목록·인용·콜아웃·표·펜스·차트·수식·정의 목록을 실제 깊이 8 안으로 섞은 문서(Go 의
/// `TestNestingRealisticDocs`).
#[test]
fn realistic_docs() {
    let mut rng = Rng(1264);
    let mut worst = 0;
    // 뒤의 넷은 8만 줄 남짓한 큰 문서다(릴리스 빌드에서만)
    for i in 0..cases(12, 304) {
        let mut g = RealDoc::new(&mut rng, i % 2 == 1);
        if g.rng.one_in(3) {
            g.out += "---\ntitle: 문서\n---\n\n";
        }
        let top = 50 + g.rng.below(400);
        g.blocks(if i < 300 { top } else { 3000 }, 0, "", "");
        let src = g.out;
        let depth = real_depth(&src).0;
        assert!(depth <= 8, "#{i}: 생성기의 실제 깊이 {depth}");
        worst = worst.max(depth);
        assert!(decision(&src).is_none(), "#{i}: 현실적인 문서가 안전 모드");
    }
    assert!(worst >= 4, "가장 깊은 겹이 {worst}");
}

/// 조각을 아무렇게나 이은 문서. 열에 하나는 상한 언저리의 깊은 조각을 섞는다(Go 의 `TestNestingRandomDocs`).
#[test]
fn random_docs() {
    #[rustfmt::skip]
    const ATOMS: &[&str] = &[
        "글 ", "- 항목\n", "1. 번호\n", "> 인용\n", "\n", ":::box\n", ":::\n", ":::note\n안\n:::\n", "| a | b |\n|---|---|\n| 1 | 2 |\n",
        "## 제목\n", "    들여쓴 코드\n", "[링크](#a) ", "$x^2$ ", "$$\n", "```\n", "<div>\n", "</div>\n", "[^1]: 각주\n", "용어\n: 설명\n",
        "  - 안 항목\n", "> > 두 겹\n", "- [ ] 할 일\n", "* 별\n", "+ 더하기\n", "2) 괄호\n", "---\n", "[TOC]\n", "\\\n",
    ];
    let atoms = [ATOMS, TEXT_ATOMS].concat();
    let mut rng = Rng(126);
    let mut raw = 0;
    let docs = cases(1000, 10_000);
    for i in 0..docs {
        let mut src = String::new();
        for _ in 0..1 + rng.below(40) {
            if i % 10 == 9 && rng.one_in(8) {
                let n = MAX_NESTING_DEPTH - 2 + rng.below(5);
                src += &match rng.below(4) {
                    0 => "> ".repeat(n) + "x\n",
                    1 => ":::box\n".repeat(n),
                    2 => "1. ".repeat(n) + "x\n",
                    _ => "> - ".repeat(MAX_NESTING_DEPTH / 2 - 1 + rng.below(3)) + "x\n",
                };
            } else {
                src += rng.pick(&atoms);
            }
        }
        let is_raw = decision(&src).is_some();
        assert!(i % 10 == 9 || !is_raw, "깊은 조각 없는 문서가 안전 모드 {src:?}");
        raw += usize::from(is_raw);
    }
    assert!(raw >= docs / 100, "상한을 넘는 문서가 너무 적음: {raw}");
}

/// 보통 부분 + 상한 근처의 깊은 부분 + 보통 부분. 안전 모드에서도 깊은 부분 앞뒤의 글이 남는다(Go 의 `TestNestingRestUnchanged`).
#[test]
fn rest_unchanged() {
    #[rustfmt::skip]
    const NORMAL: &[&str] = &[
        "글 ", "- 항목\n", "1. 번호\n", "> 인용\n", "\n", "**굵게** ", "`코드` ", ":::box\n안\n:::\n", "| a | b |\n|---|---|\n| 1 | 2 |\n",
        "## 제목\n", "    들여쓴 코드\n", "[링크](#a) ", "$x^2$ ",
    ];
    fn deep(rng: &mut Rng) -> String {
        let n = MAX_NESTING_DEPTH - 3 + rng.below(10);
        match rng.below(6) {
            0 => {
                let p = "> ".repeat(n);
                format!("{p}- A\n{p}- B\n{p}본문")
            }
            1 => rng.join(&["> ", "- ", "* ", "1. ", "2) ", "+ "], n) + "끝\n  이어진 줄",
            2 => format!("{}{}\n{}", ":::box\n".repeat(n), rng.join(NORMAL, 3), ":::\n".repeat(n + rng.below(2))),
            3 => (0..n).map(|k| format!("{}- 단계\n", "  ".repeat(k))).collect(),
            // 넘는 컨테이너를 닫자마자 다시 연다
            4 => {
                let mut b = ":::box\n".repeat(n);
                for _ in 0..1 + rng.below(4) {
                    b.extend([rng.pick(&["IN\n", "- a\n", "> q\n", ""]), ":::\n:::note\n"]);
                }
                b + "안\n" + &":::\n".repeat(n - 1 + rng.below(4))
            }
            _ => {
                let p = "> ".repeat(n / 2);
                format!("{p}:::box\n{p}안\n{p}:::")
            }
        }
    }
    let mut rng = Rng(1167);
    let mut raw = 0;
    let docs = cases(100, 400);
    for _ in 0..docs {
        let part = |rng: &mut Rng| {
            let n = 1 + rng.below(6);
            rng.join(NORMAL, n)
        };
        let (head, deep, tail) = (part(&mut rng), deep(&mut rng), part(&mut rng));
        let src = format!("{head}\n\n앞 경계\n\n{deep}\n\n경계 문단\n\n{tail}\nEND_MARK\n");
        raw += usize::from(family(&src, ["END_MARK", "앞 경계", "경계 문단"]));
    }
    assert!((docs / 4..docs * 3 / 4).contains(&raw), "안전 모드 {raw}개 — 한쪽으로 쏠림");
}

/// 상한 근처에서 `:::` 여는 줄·닫는 줄·본문과 안쪽 블록(HTML·펜스·수식·목록·인용·표)이 엇갈린다. 안전 모드에서도 본문 표식이 남는다(Go 의
/// `TestNestingPhantomFamily`).
#[test]
fn phantom_family() {
    #[rustfmt::skip]
    const TOKS: &[&str] = &[
        ":::box\n", ":::\n", ":::\n", ":::note\n", ":::{.c}\n", "IN\n", "둘째 줄\n", "\n",
        "<script>\n", "</script>\n", "<!--\n", "-->\n", "<?pi\n", "?>\n", "<!DOCTYPE x\n", ">\n", "<![CDATA[\n", "]]>\n", "<div>\n", "</div>\n", "<my-tag>\n",
        "```\n", "```\n:::\n```\n", "~~~\n", "$$\n", "- a\n", "1. n\n", "  - 안\n", "> q\n", "| a | b |\n|---|---|\n", "| 1 | 2 |\n", "    코드\n",
        ">\n", "-\n", "> ```\n", "> # 제목\n", "- ---\n", "> <!--\n",
    ];
    let mut rng = Rng(1261);
    let mut raw = 0;
    let docs = cases(200, 2000);
    for _ in 0..docs {
        let mut src = String::from("앞 문단 HEAD\n\n") + &":::box\n".repeat(MAX_NESTING_DEPTH - 2 + rng.below(6));
        let mut marks = Vec::new();
        for j in 0..3 + rng.below(30) {
            if rng.one_in(4) {
                marks.push(format!("K{j:02}"));
                src.extend([&marks[marks.len() - 1], "\n"]);
            } else {
                src += rng.pick(TOKS);
            }
        }
        src += &":::\n".repeat(MAX_NESTING_DEPTH - 3 + rng.below(10));
        src += "\n경계 문단\n\n- OUT\n\n:::box\n상자 OUT\n:::\n\nEND_MARK\n";
        raw += usize::from(family(&src, marks.iter().map(|m| &**m).chain(["HEAD", "OUT", "END_MARK"])));
    }
    assert!((docs / 4..docs * 39 / 40).contains(&raw), "안전 모드 {raw}개 — 한쪽으로 쏠림");
}

/// 상한 근처의 인용·목록·각주 정의 줄과 그 다음 줄(이어쓰기일 수 있는 줄) — `:::` 없이(Go 의 `TestNestingRefusedLineFamily`).
#[test]
fn refused_line_family() {
    #[rustfmt::skip]
    const RESTS: &[&str] = &[
        "", "글", "```", "~~~", "# 제목", "---", "<!--", "<div>", "    코드", "$$", "| a |", "> 글", "- 글", ">", "-", "1.", "[^b]: 글", "<!-- x -->",
    ];
    const NEXTS: &[&str] = &["OUT", "- OUT", "1. OUT", "> OUT", "# OUT", ":::box", "OUT ```", "```", "| x |\n|---|", "    OUT"];
    let mut rng = Rng(1262);
    let mut raw = 0;
    let docs = cases(600, 3000);
    for _ in 0..docs {
        let p = rng.pick(&["> ", "- ", "1. ", "> - ", "[^a]: "]);
        let mut n = MAX_NESTING_DEPTH - 1 + rng.below(4);
        if p == "> - " {
            n = n / 2 + rng.below(2);
        }
        let mut deep = format!("{}{}\n", p.repeat(n), rng.pick(RESTS));
        if rng.one_in(3) {
            deep += &format!("{}{}\n", p.repeat(n), rng.pick(RESTS));
        }
        let src = format!("앞 문단 HEAD\n\n{deep}{}\n뒤 줄\n\n경계 문단\n\nEND_MARK\n", rng.pick(NEXTS));
        raw += usize::from(family(&src, ["HEAD", "OUT", "END_MARK"]));
    }
    assert!((docs / 6..docs * 5 / 6).contains(&raw), "안전 모드 {raw}개 — 한쪽으로 쏠림");
}
