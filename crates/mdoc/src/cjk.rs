//! CJK-friendly 강조.
//!
//! CommonMark 는 닫는 ** 앞이 문장부호이고 뒤가 글자면 닫지 않는다. 그래서 `**"인용"**은` · `**결론:**입니다` 가
//! 굵게 되지 않는다. 한국어 문서(특히 AI 가 쓴 문서)에 아주 흔한 모양이라 CommonMark CJK-friendly amendments 를 따른다.
//!
//! - 명세: <https://github.com/tats-u/markdown-cjk-friendly/blob/main/specification.md>
//! - 참조 구현: 같은 저장소의 micromark-extension-cjk-friendly(강조), …-gfm-strikethrough(취소선)
//!
//! 규칙을 새로 만들지 않는다. 바뀐 것은 left/right-flanking 의 정의 둘과 _ 의 "문장부호" 가 "문장부호 시퀀스" 가 된 것뿐이고,
//! CJK 글자가 끼지 않은 입력에서는 goldmark 기본과 결과가 같다.
//! goldmark 의 `scan_delimiter` 는 판정식을 바꿀 수 없어, 같은 일을 하는 파서를 우선순위를 높여 앞에 끼운다.

use goldmark::ast::{NodeData, NodeId, NodeKind, NodeType, Tree};
use goldmark::parser::{Context, Delimiter, DelimiterProcessor, InlineParser};
use goldmark::text::{BlockReader, Reader, Segment};
use goldmark::util::{char_at, is_punct_char, is_space_char};

use crate::cjk_ranges::CJK_RANGES;
use crate::gotext::last_rune;
use crate::mdoc::WARN_TOO_COMPLEX;
use crate::nodes::MARK;
use crate::state::{Shared, State};

/// 앞뒤 글자의 분류. 참조 구현의 classifyCharacter 와 같은 비트다.
#[derive(Clone, Copy, PartialEq)]
struct CharClass(u8);

const SPACE: u8 = 1;
const PUNCT: u8 = 1 << 1;
const CJK: u8 = 1 << 2;
/// Ideographic Variation Selector U+E0100–U+E01EF
const IVS: u8 = 1 << 3;
/// Non-emoji General-use Variation Selector U+FE00–U+FE0E
const SVS: u8 = 1 << 4;

impl CharClass {
    fn any(self, bits: u8) -> bool {
        self.0 & bits != 0
    }

    fn non_cjk_punct(self) -> bool {
        self.any(PUNCT) && !self.any(CJK)
    }
}

fn is_cjk(c: char) -> bool {
    let c = u32::from(c);
    let i = CJK_RANGES.partition_point(|&(_, hi)| hi < c);
    CJK_RANGES.get(i).is_some_and(|&(lo, _)| lo <= c)
}

/// 글자 하나를 분류한다. 공백·문장부호 판정은 goldmark 와 같은 함수를 쓴다 — CJK 가 아닌 입력에서 결과가 같아야 한다.
fn classify(c: char) -> CharClass {
    CharClass(match c {
        _ if is_space_char(c) => SPACE,
        '\u{fe00}'..='\u{fe0e}' => SVS,
        '\u{e0100}'..='\u{e01ef}' => IVS,
        _ => (if is_cjk(c) { CJK } else { 0 }) | (if is_punct_char(c) { PUNCT } else { 0 }),
    })
}

/// CJK ambiguous punctuation sequence: ‘ ’ “ ” + U+FE01 (StandardizedVariants.txt 의 fullwidth form)
fn is_cjk_ambiguous_punct(base: char, vs: char) -> bool {
    vs == '\u{fe01}' && matches!(base, '‘' | '’' | '“' | '”')
}

/// 구분자 앞 글자의 분류다. 앞 글자가 이체자 선택자(SVS)면 그 앞 글자를 본다
/// (참조 구현의 classifyPrecedingCharacter).
fn preceding_class(block: &BlockReader<'_>, before: char) -> CharClass {
    let c = classify(before);
    if c.0 != SVS {
        return c;
    }
    let end = block.position().1.start - before.len_utf8() as isize;
    let src = block.source();
    if end <= 0 || end > src.len() as isize {
        return c;
    }
    let (two, _) = last_rune(&src[..end as usize]);
    let tc = classify(two);
    if tc.any(SPACE) {
        c
    } else if is_cjk_ambiguous_punct(two, before) {
        CharClass(CJK | PUNCT)
    } else {
        CharClass(tc.0 & !IVS)
    }
}

/// CJK-friendly 명세 6.2 의 두 정의다.
///
/// - left : (1) 뒤가 공백 아님, (2a) 뒤가 non-CJK 문장부호 아님 또는
///   (2b) 앞이 공백·non-CJK 문장부호 시퀀스·CJK 시퀀스·IVS
/// - right: (1) 앞이 공백 아님, (2a) 앞이 non-CJK 문장부호 시퀀스 아님 또는
///   (2b) 뒤가 공백·non-CJK 문장부호·CJK 글자
fn flanking(before: CharClass, after: CharClass) -> (bool, bool) {
    let left =
        !after.any(SPACE) && (!after.non_cjk_punct() || before.any(SPACE) || before.non_cjk_punct() || before.any(CJK | IVS));
    let right = !before.any(SPACE) && (!before.non_cjk_punct() || after.any(SPACE) || after.non_cjk_punct() || after.any(CJK));
    (left, right)
}

/// goldmark 의 `scan_delimiter` 와 같은 일을 하되 판정만 CJK-friendly 로 한다. 줄과 그 자리도 함께 준다.
fn scan_delimiter<'a>(
    block: &mut BlockReader<'a>,
    processor: &'static dyn DelimiterProcessor,
) -> Option<(Delimiter, std::borrow::Cow<'a, [u8]>, Segment)> {
    let (line, segment) = block.peek_line();
    let line = line?;
    let c = *line.first()?;
    if !processor.is_delimiter(c) {
        return None;
    }
    let n = line.iter().take_while(|&&x| x == c).count();
    let after = classify(if n < line.len() { char_at(&line, n) } else { ' ' });
    let before = block.preceding_character();
    let before = preceding_class(block, before);
    let (left, right) = flanking(before, after);
    let (can_open, can_close) = if c == b'_' {
        // _ 는 단어 안에서 열고 닫지 않는다. "문장부호" 가 "문장부호 시퀀스" 가 된 것만 다르다
        (left && (!right || before.any(SPACE | PUNCT)), right && (!left || after.any(SPACE | PUNCT)))
    } else {
        (left, right)
    };
    Some((Delimiter::new(can_open, can_close, n, c, processor), line, segment))
}

/// 구분자를 넣는다. 블록의 상한을 넘었으면 글자로 읽는다.
fn push(
    st: &Shared,
    parent: NodeId,
    block: &mut BlockReader<'_>,
    segment: Segment,
    mut d: Delimiter,
    cx: &mut Context,
) -> NodeId {
    let segment = segment.with_stop(segment.start + d.original_length as isize);
    block.advance(d.original_length as isize);
    if st.borrow_mut().too_many_delims(parent, segment) {
        return cx.tree.new_text(segment);
    }
    d.segment = segment;
    cx.push_delimiter(d)
}

// ---- * _ 강조

struct EmphasisProcessor;

impl DelimiterProcessor for EmphasisProcessor {
    fn is_delimiter(&self, c: u8) -> bool {
        matches!(c, b'*' | b'_')
    }

    fn can_open_closer(&self, opener: &Delimiter, closer: &Delimiter) -> bool {
        opener.char == closer.char
    }

    fn on_match(&self, consumes: usize, tree: &mut Tree) -> NodeId {
        tree.new_inline(NodeKind::EMPHASIS, NodeData::Emphasis { level: consumes })
    }
}

pub(crate) struct CjkEmphasisParser {
    pub st: Shared,
}

impl InlineParser for CjkEmphasisParser {
    fn name(&self) -> &'static str {
        "CjkEmphasis"
    }

    fn trigger(&self) -> &[u8] {
        b"*_"
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let (d, _, segment) = scan_delimiter(block, &EmphasisProcessor)?;
        Some(push(&self.st, parent, block, segment, d, cx))
    }
}

// ---- ~~ 취소선 (GFM). goldmark 처럼 ~ 한두 개만, 앞이 ~ 이면 받지 않는다.

struct StrikeProcessor;

impl DelimiterProcessor for StrikeProcessor {
    fn is_delimiter(&self, c: u8) -> bool {
        c == b'~'
    }

    fn can_open_closer(&self, opener: &Delimiter, closer: &Delimiter) -> bool {
        opener.char == closer.char
    }

    fn on_match(&self, _consumes: usize, tree: &mut Tree) -> NodeId {
        tree.new_inline(NodeKind::STRIKETHROUGH, NodeData::None)
    }
}

pub(crate) struct CjkStrikeParser {
    pub st: Shared,
}

impl InlineParser for CjkStrikeParser {
    fn name(&self) -> &'static str {
        "CjkStrike"
    }

    fn trigger(&self) -> &[u8] {
        b"~"
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let before = block.preceding_character();
        let (d, _, segment) = scan_delimiter(block, &StrikeProcessor)?;
        if d.original_length > 2 || before == '~' {
            // 취소선이 될 수 없는 ~ 묶음(셋 이상, 또는 ~ 바로 뒤)은 묶음 통째로 글자다. None 을 돌려주면 goldmark 가 다음 ~ 에서
            // 같은 묶음을 다시 읽어(기본 취소선 파서도) 긴 묶음 하나가 길이의 제곱이 된다
            block.advance(d.original_length as isize);
            return Some(cx.tree.new_text(segment.with_stop(segment.start + d.original_length as isize)));
        }
        Some(push(&self.st, parent, block, segment, d, cx))
    }
}

// ---- == 형광펜 (Pandoc mark 확장의 부분집합). 짝 맞추기는 취소선과 같은 CJK-friendly 판정이다.
// 좁힌 것: = 는 정확히 둘만 구분자다. 여는 == 바로 앞이나 닫는 == 바로 뒤가 ASCII 영문자·숫자면 열지·닫지 못한다
// (x==1 이고 y==2 · a==b==c 같은 비교식이 칠해지지 않게. 영문 낱말 안 일부는 raw <mark> 로 쓴다).

struct MarkProcessor;

impl DelimiterProcessor for MarkProcessor {
    fn is_delimiter(&self, c: u8) -> bool {
        c == b'='
    }

    fn can_open_closer(&self, opener: &Delimiter, closer: &Delimiter) -> bool {
        opener.char == closer.char
    }

    fn on_match(&self, _consumes: usize, tree: &mut Tree) -> NodeId {
        tree.new_ext(&MARK, NodeType::Inline, false, ())
    }
}

pub(crate) struct CjkMarkParser {
    pub st: Shared,
}

impl InlineParser for CjkMarkParser {
    fn name(&self) -> &'static str {
        "CjkMark"
    }

    fn trigger(&self) -> &[u8] {
        b"="
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let before = block.preceding_character();
        if before == '=' {
            // 묶음의 둘째 = 부터(또는 \= 바로 뒤)는 보지 않는다. 묶음 머리에서 이미 판정했다 — 다시 읽지 않아 긴 묶음도 선형이다
            return None;
        }
        let (mut d, line, segment) = scan_delimiter(block, &MarkProcessor)?;
        // 형광펜이 될 수 없는 = 묶음(하나·셋 이상, 열지도 닫지도 못하는 ==)은 None 으로 글자에 둔다. 취소선처럼 글자 노드를 돌려주면
        // goldmark 가 그 뒤를 낱말 머리로 보고 자동 링크를 건다(`{poster=https://…}` 의 주소가 링크가 된다)
        if d.original_length != 2 {
            return None;
        }
        d.can_open &= !before.is_ascii_alphanumeric();
        d.can_close &= !line.get(2).is_some_and(u8::is_ascii_alphanumeric);
        if !d.can_open && !d.can_close {
            return None; // 구분자로 쌓지 않는다(상한에도 세지 않는다)
        }
        Some(push(&self.st, parent, block, segment, d, cx))
    }
}

// ---- 구분자 수 상한

/// 문단(블록) 하나에서 강조·취소선·형광펜 구분자로 읽는 *·_·~·= 의 묶음 수 상한이다. 넘는 것은 글자로 둔다(경고 한 번).
/// goldmark 의 구분자 처리는 서로 짝이 될 수 없는 구분자가 번갈아 쌓이면(`_a*_a*…`) 구분자 수의 제곱에 비례한다.
/// 사람이 쓰는 문단은 구분자가 수십 개다.
pub const MAX_DELIMITERS_PER_BLOCK: usize = 1000;

impl State {
    /// 구분자 하나를 세고, 이 블록의 구분자가 상한을 넘었는지 돌려준다.
    fn too_many_delims(&mut self, parent: NodeId, segment: Segment) -> bool {
        let n = self.delims.entry(parent).or_default();
        *n += 1;
        let n = *n;
        if n == MAX_DELIMITERS_PER_BLOCK + 1 {
            let line = self.lines.line(segment.start);
            let msg = format!("강조 표시(* _ ~ =)가 {MAX_DELIMITERS_PER_BLOCK} 개를 넘어 이 문단의 뒤의 것은 글자로 둠");
            self.warn(line, WARN_TOO_COMPLEX, msg);
        }
        n > MAX_DELIMITERS_PER_BLOCK
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cjk_chars() {
        for c in "가힣ㄱᄀ字あア。「～（〰㊗\u{20000}\u{1f202}".chars() {
            assert!(is_cjk(c), "{c:?}");
        }
        for c in "a\"(%‘·😀⌚\u{1f37a}".chars() {
            assert!(!is_cjk(c), "{c:?}");
        }
    }

    /// 앞 글자·표시·뒤 글자에서 닫을 수 있는지·열 수 있는지의 표다.
    #[test]
    fn flanking_table() {
        for (out, marker, inner, end, start) in [
            (' ', '*', ' ', false, false),
            (' ', '*', '"', false, true),
            (' ', '*', 'a', false, true),
            (' ', '*', '～', false, true),
            (' ', '*', '字', false, true),
            (' ', '_', ' ', false, false),
            (' ', '_', '"', false, true),
            (' ', '_', 'a', false, true),
            (' ', '_', '～', false, true),
            (' ', '_', '字', false, true),
            ('"', '*', '"', true, true),
            ('"', '*', 'a', false, true),
            ('"', '*', '字', true, true),
            ('～', '*', 'a', true, true),
            ('"', '_', '"', true, true),
            ('"', '_', 'a', false, true),
            ('"', '_', '字', false, true),
            ('～', '_', 'a', false, true),
            ('a', '*', 'a', true, true),
            ('a', '_', 'a', false, false),
        ] {
            let (before, after) = (classify(out), classify(inner));
            let (left, right) = flanking(before, after);
            let got = if marker == '_' {
                (right && (!left || after.any(SPACE | PUNCT)), left && (!right || before.any(SPACE | PUNCT)))
            } else {
                (right, left)
            };
            assert_eq!(got, (end, start), "{out:?} {marker} {inner:?}");
        }
    }

    /// 강조·취소선 파서만 더한 goldmark 다.
    fn markdown(strike: bool) -> goldmark::Markdown {
        struct Cjk(Shared, bool);
        impl goldmark::Extender for Cjk {
            fn extend(&self, b: &mut goldmark::Builder) {
                b.parser.add_inline_parser(CjkEmphasisParser { st: self.0.clone() }, 499);
                if self.1 {
                    b.parser.add_inline_parser(CjkStrikeParser { st: self.0.clone() }, 499);
                }
            }
        }
        let st = crate::state::test_state(b"");
        let mut b = goldmark::Markdown::builder();
        b.renderer.options.allow_unsafe = true;
        if strike {
            b = b.with(&goldmark::extension::Strikethrough);
        }
        b.with(&Cjk(st, strike)).build()
    }

    /// CJK 없는 CommonMark 예제는 goldmark 기본과 결과가 같다.
    #[test]
    fn commonmark_spec_unchanged() {
        let examples: Vec<serde_json::Value> = serde_json::from_str(include_str!("../../goldmark/testdata/spec.json")).unwrap();
        let mut plain = goldmark::Markdown::builder();
        plain.renderer.options.allow_unsafe = true;
        let (plain, cjk) = (plain.build(), markdown(false));
        let mut emphasis = 0;
        for e in &examples {
            let src = e["markdown"].as_str().unwrap();
            if src.chars().any(|c| classify(c).any(CJK | IVS | SVS)) {
                continue;
            }
            emphasis += usize::from(e["section"] == "Emphasis and strong emphasis");
            let (a, b) = (plain.convert(src.as_bytes()).unwrap(), cjk.convert(src.as_bytes()).unwrap());
            assert_eq!(String::from_utf8_lossy(&a), String::from_utf8_lossy(&b), "예제 {} {src:?}", e["example"]);
        }
        assert_eq!(emphasis, 132);
    }

    /// goldmark 의 취소선 예제가 그대로 통과한다.
    #[test]
    fn goldmark_strikethrough_cases() {
        const PART: &str = "//- - - - - - - - -//\n";
        const END: &str = "//= = = = = = = = = = = = = = = = = = = = = = = =//";
        let md = markdown(true);
        let mut total = 0;
        for case in include_str!("../../goldmark/testdata/strikethrough.txt").split(END) {
            let mut parts = case.split(PART);
            let (Some(_), Some(src), Some(want)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let got = md.convert(src.trim_end_matches('\n').as_bytes()).unwrap();
            assert_eq!(String::from_utf8_lossy(&got).trim(), want.trim(), "{src:?}");
            total += 1;
        }
        assert_eq!(total, 5);
    }
}
