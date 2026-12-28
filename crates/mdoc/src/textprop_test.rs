//! 무작위 글로 보는 성질 — 원문 글자가 사라지지 않는다(Go 의 `textprop_test.go`), 수식은 원문을 지키고 그리지 못하면 경고한다(Go 의
//! `mathprop_test.go`). 표본과 견주는 시험이 아니라서, 결과를 일부러 바꾸고 표본을 다시 만들어도 이 성질은 그대로 본다.
//!
//! 조각과 섞는 비율은 Go 시험과 같고 난수는 다르다(씨는 고정). 글은 Go 시험의 것이 아니다. 개발 빌드는 글의 수를 줄인다([`cases`]).

use goldmark::ast::{NodeId, NodeKind, Tree, Walk, WalkStatus};
use testkit::{Rng, cases};

use crate::cjk::MAX_DELIMITERS_PER_BLOCK;
use crate::linkclose::MAX_LINK_CLOSERS_PER_BLOCK;
use crate::math::MathInline;
use crate::mdoc::{Options, RenderResult, WARN_MATH, normalize, render};
use crate::nesting::MAX_NESTING_DEPTH;
use crate::nodes::MATH_BLOCK;
use crate::state::Pass;

#[path = "../tests/common/safe.rs"]
mod safe;

fn draw(src: &str) -> RenderResult {
    render(src.as_bytes(), &Options::default()).unwrap()
}

/// 결과의 본문 글자와 모든 속성 값이다(엔티티는 풀지 않는다 — 표식은 영문과 숫자다). 요소 사이는 띄운다 — 표식이 이웃 글자와 붙지 않게.
/// 수식(`<math>`) 안은 붙인다 — `<mi>K</mi><mn>03</mn>` 는 `K03` 이다.
pub(crate) fn rendered_text(html: &[u8]) -> String {
    let html = std::str::from_utf8(html).unwrap();
    let (mut out, mut rest, mut in_math) = (String::new(), html, false);
    while let Some((text, tail)) = rest.split_once('<') {
        out += text;
        // 속성 값은 큰따옴표로만 묶는다. 짝수째 조각은 따옴표 밖이라, 거기서 처음 나온 > 가 태그의 끝이다
        let mut quoted = false;
        let end = tail.bytes().position(|c| {
            quoted ^= c == b'"';
            c == b'>' && !quoted
        });
        let (tag, after) = tail.split_at(end.unwrap_or_else(|| panic!("닫히지 않은 태그 {tail:.80}")));
        rest = &after[1..];
        in_math |= tag.starts_with("math");
        if !in_math {
            out.push(' ');
        }
        for value in tag.split('"').skip(1).step_by(2) {
            out.extend([" ", value, " "]);
        }
        in_math &= tag != "/math";
    }
    out + rest
}

/// 글 `got` 에 없는 표식이다. 표식은 길이가 같아 하나가 다른 것의 부분이 되지 않는다.
fn missing<'a>(got: &str, marks: &'a [String]) -> Vec<&'a str> {
    marks.iter().filter(|m| !got.contains(*m)).map(|m| &**m).collect()
}

/// Go 시험의 `textAtoms`. 본문에 남을 의무가 없는 문법은 뺐다 — 표의 넘치는 칸, 펜스 여는 줄의 둘째 낱말, 쓰이지 않은 링크 정의, 링크 주소,
/// HTML·머리말·각주·작업 목록, TeX 주석(까닭은 `mdoc/textprop_test.go` 머리말).
#[rustfmt::skip]
pub(crate) const TEXT_ATOMS: &[&str] = &[
    "*", "**", "_", "x~", "x~~", "x`", "> ", "- ", "1. ", "#", "## ", "\n", "\n\n", "    ", "| ", " | ", "[", "]", "!",
    "\\", "$", "$$", "\\text{", "{", "}", "&", "\n:::box\n", "\n:::\n", "\n```\n", "=", "\n---\n", " ", "가", ". . .",
];

/// 고유한 표식 낱말(K00, K01, …)을 마크다운·수식 문법 조각과 섞어 렌더하면 결과의 글자에 모든 표식이 남는다. 강조 구분자·링크 닫기·수식·중첩의
/// 상한에 걸리는 큰 조각도 가끔 섞는다. 보는 것은 「표식이 남는다」 뿐이다 — 글자 전체의 차례나 구조는 보지 않는다(Go 의
/// `TestTextPreserved`).
#[test]
fn text_preserved() {
    let heavy = [
        "> ".repeat(MAX_NESTING_DEPTH + 3),
        ":::box\n".repeat(MAX_NESTING_DEPTH + 2),
        "1. ".repeat(MAX_NESTING_DEPTH + 2),
        format!("x {}", "~".repeat(503)),
        "*a_".repeat(MAX_DELIMITERS_PER_BLOCK / 2 + 10),
        "[a]".repeat(MAX_LINK_CLOSERS_PER_BLOCK + 10),
        "$\\text{".repeat(50),
    ];
    let mut rng = Rng(1166);
    let (mut marked, mut limited) = (0, 0);
    let docs = cases(600, 3000);
    for i in 0..docs {
        let (mut src, mut marks) = (String::from("시작 "), Vec::new());
        for j in 0..1 + rng.below(30) {
            match rng.below(10) {
                0..4 => {
                    marks.push(format!("K{j:02}"));
                    src += &marks[marks.len() - 1];
                }
                4 if rng.one_in(8) => src += &heavy[rng.below(heavy.len())],
                _ => src += rng.pick(TEXT_ATOMS),
            }
        }
        let r = draw(&src);
        let got = rendered_text(&r.html);
        let miss = missing(&got, &marks);
        assert!(miss.is_empty(), "#{i} 표식 {miss:?} 가 결과에 없음\n원문 {src:?}\n글자 {got:?}");
        marked += marks.len();
        limited += usize::from(r.warnings.iter().any(|w| w.code == crate::mdoc::WARN_TOO_COMPLEX));
    }
    assert!(marked > docs * 10 / 3 && limited > docs / 30, "표식 {marked}개, 상한에 걸린 글 {limited}개 — 본 것이 거의 없다");
}

/// 판정 자체의 시험이다 — 결과 글자에서 표식 하나를 지우면 그 표식을 찾아낸다(Go 의 `TestTextPreservedOracle`).
#[test]
fn text_preserved_oracle() {
    let marks = ["K01", "K02", "K03", "K06", "K08", "K09", "K11", "K14", "K16"].map(String::from);
    let got = rendered_text(&draw("시작 *K01K02K03- . . .K06가K08K09}K11**&K14\n:::box\nK16").html);
    assert_eq!(missing(&got, &marks), [""; 0], "{got:?}");
    for m in &marks {
        assert_eq!(missing(&got.replacen(m.as_str(), "", 1), &marks), [m]);
    }
    assert_eq!(rendered_text(b"<p a=\"x>K01\">K<em>02</em></p><math><mi>K</mi><mn>03</mn></math>b"), "  x>K01 K 02  K03b");
}

/// 수식 구분자 찾기에 걸리는 것과 마크다운 글자를 섞은 조각이다(Go 시험의 `mathAtoms`).
#[rustfmt::skip]
const MATH_ATOMS: &[&str] = &[
    "$", "$$", "\\$", "\\\\", "\\text{", "{", "}", "%", "\\%", " ", "  ", "\n", "x", "1", "+", "*", "_", "|", "`",
    "\\frac{a}{b}", "가", "\\foo", "\\color{red}", "\t", "#", ">", "-", "a@b.c", "www.", "~",
];

fn in_table_cell(tree: &Tree, n: NodeId) -> bool {
    std::iter::successors(Some(n), |&n| tree.parent(n)).any(|n| tree.kind(n) == NodeKind::TABLE_CELL)
}

fn fold(s: &str) -> String {
    s.split([' ', '\t', '\n', '\r', '\x0c']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// 무작위 글마다(Go 의 `TestMathPropRawAndWarnings`):
///   - 수식 노드의 원문은 원문의 차례대로의 조각이고 구분자로 열고 닫으며, 읽은 TeX 는 그 안쪽이다.
///   - 그린 수식(`<math>`)과 그리지 못한 수식(`.math-error`)을 더한 수가 수식 노드의 수다.
///   - 그리지 못한 수식마다 경고가 하나고, 경고의 줄은 원문 안이다.
///   - 다시 그리면 바이트까지 같고 결과는 안전하다.
#[test]
fn math_raw_and_warnings() {
    let mut rng = Rng(1164);
    let (mut drawn, mut failed) = (0, 0);
    let docs = cases(600, 3000);
    for i in 0..docs {
        let n = 1 + rng.below(40);
        let src = rng.join(MATH_ATOMS, n);
        let what = format!("#{i} {src:?}");
        let r = draw(&src);
        assert!(draw(&src).html == r.html, "{what}: 다시 그린 결과가 다름");
        let html = std::str::from_utf8(&r.html).unwrap();
        safe::assert_safe(&what, html);

        let p =
            Pass::parse(normalize(src.as_bytes()).into(), &Default::default(), &Default::default(), MAX_NESTING_DEPTH).unwrap();
        let (tree, mut walk, mut rest, mut nodes) = (&p.cx.tree, Walk::new(p.doc), &*src, 0);
        while let Some((n, entering)) = walk.next(tree, WalkStatus::Continue) {
            if !entering {
                continue;
            }
            nodes += usize::from(tree.kind(n) == MATH_BLOCK.kind());
            let Some(m) = tree.ext::<MathInline>(n) else { continue };
            nodes += 1;
            if in_table_cell(tree, n) {
                continue; // 표 칸은 \| 를 | 로 바꾼다
            }
            let (raw, tex) = (std::str::from_utf8(&m.raw).unwrap(), std::str::from_utf8(&m.tex).unwrap());
            let at = rest.find(raw).unwrap_or_else(|| panic!("{what}: 수식 {raw:?} 가 원문의 차례대로의 조각이 아님"));
            rest = &rest[at + raw.len()..];
            let mark = if m.display { "$$" } else { "$" };
            let inner = raw.strip_prefix(mark).and_then(|s| s.strip_suffix(mark));
            // 문단의 이어진 줄은 줄머리 공백을 떼므로 공백을 접어 견준다
            assert_eq!(inner.map(fold), Some(fold(tex)), "{what}: 구분자·TeX 가 맞지 않음 {raw:?}");
        }
        let (maths, errors) = (html.matches("<math").count(), html.matches("class=\"math-error\"").count());
        assert_eq!(maths + errors, nodes, "{what}: <math> {maths} · math-error {errors} · 수식 노드 {nodes}\n{html}");

        let lines = src.matches('\n').count() + 1;
        let warns: Vec<_> = r.warnings.iter().filter(|w| w.code == WARN_MATH).collect();
        assert!(warns.iter().all(|w| (1..=lines).contains(&w.line)), "{what}: 경고의 줄이 원문 밖 {warns:?}");
        let told = |w: &str| w.starts_with("수식을 그리지 않고") || w.starts_with("닫는 $$ 가 없어");
        let told = warns.iter().filter(|w| told(std::str::from_utf8(&w.message).unwrap())).count();
        assert_eq!(told, errors, "{what}: math-error 의 수와 경고의 수가 다름 {warns:?}");
        drawn += maths;
        failed += errors;
    }
    let least = cases(docs / 15, docs / 10);
    assert!(drawn > least && failed > least, "그린 수식 {drawn}개, 그리지 못한 수식 {failed}개 — 본 것이 거의 없다");
}
