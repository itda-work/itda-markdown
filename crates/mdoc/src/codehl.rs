//! 코드 블록 줄 강조: 펜스 info string 에 강조할 줄을 적으면 pre 에 data-hl 속성(정규화한 목록 "1,3-5")을 달고 화면이 그 줄을 띠로
//! 강조한다. 표기는 둘이다 —
//!
//! ```text
//! ```go {1,3-5}   ```go{1,3-5}   ``` {2}   ```go title="a.go" {2-3}   ```go:a.go {2}   (정식 — Docusaurus·VitePress)
//! [.code-highlight: 1, 3-5]  (펜스 바로 앞 문단 — Deckset 호환. all·none 도 받는다)
//! ```
//!
//! 둘 다 있으면 info 가 이긴다. 강조는 속성값일 뿐 코드 글자(복사·검색)에 들어가지 않는다.

use std::ops::Range;

use goldmark::ast::{NodeData, NodeId, NodeKind, Tree};
use goldmark::util::decode_char;

use crate::codedim::code_dim_ranges;
use crate::codemark::code_mark_ranges;
use crate::codetitle::{CodeInfo, code_info_first, code_info_text, src_word, title_matches};
use crate::gotext::{atoi, cat, cut, fields_func, index_byte, last_rune, to_lower, trim_space};
use crate::highlight::MAX_HIGHLIGHT_BLOCK_LINES;
use crate::mdoc::WARN_BAD_ATTRIBUTE;
use crate::state::State;

/// 강조할 수 있는 가장 큰 줄 번호다 — 구문 강조 블록 상한과 같은 값을 쓴다. 이 위 번호와 블록 줄 수 밖 번호는 버린다.
/// 강조 가능한 줄 번호의 상한일 뿐 코드 표시·줄 번호나 입력 처리 비용의 상한이 아니다.
pub(crate) const MAX_CODE_HL_LINE: usize = MAX_HIGHLIGHT_BLOCK_LINES;

/// info string 에서 첫 줄 강조 낱말 {…}(숫자·쉼표·공백·- 만)을 떼어 낸 나머지와 그 안 글자를 돌려준다(없으면 s 그대로).
/// 낱말의 { 앞은 맨 앞·공백·언어 글자(```` ```js{4} ```` 처럼 붙여 쓴 꼴), } 뒤는 공백·끝이어야 한다. 떼어 낸 자리는 공백 하나로 둔다
/// (이웃 글자가 이어 붙지 않게).
///
/// 파일명은 따로 가르지 않는다 — `parse_code_lang_title` 이 파일명으로 고르는 원문 범위(`hl_protected`)를 그대로 보호하고 그 밖에서만
/// 낱말을 찾는다. 그래서 떼어 내도 title·줄임 파일명 글자는 바뀌지 않는다(title="part {2} x.go" {1} 은 파일명 그대로에 1줄 강조).
pub(crate) fn cut_hl_word(s: &[u8]) -> (Vec<u8>, Option<Vec<u8>>) {
    let protected = hl_protected(s);
    for i in memchr::memchr_iter(b'{', s) {
        if !hl_word_before(&s[..i]) {
            continue;
        }
        let j = i + 1 + s[i + 1..].iter().take_while(|c| b"0123456789 \t,-".contains(c)).count();
        if s.get(j) != Some(&b'}') || !hl_word_after(&s[j + 1..]) || in_hl_protected(&protected, &(i..j + 1)) {
            continue;
        }
        return (cat![s[..i], " ", s[j + 1..]], Some(s[i + 1..j].to_vec()));
    }
    (s.to_vec(), None)
}

/// 파일명 가르기(`parse_code_lang_title`)가 파일명으로 읽는 원문 범위들(바이트)이다. 같은 전처리(`code_info_text`)를 거친 같은 글에서
/// 구하고, 앞에서 지운 바이트 수를 더해 원문 좌표로 되돌린다.
///   - title= 매치 전체(앞 공백·title=·따옴표·값). 뒤 title= 값도 파일명 표기이므로 모든 매치를 보호한다.
///   - src= 값·dim= 낱말·mark= 낱말. 그 안의 {…} 는 글자 그대로다.
///   - 첫 낱말에 = 가 없고 : 가 있으면 첫 : 뒤부터 첫 낱말 끝까지(줄임 언어:파일명).
fn hl_protected(s: &[u8]) -> Vec<Range<usize>> {
    let (text, lead) = code_info_text(s);
    let mut out: Vec<_> = title_matches(text).into_iter().map(|m| lead + m.all.start..lead + m.all.end).collect();
    out.extend(src_word(s).map(|(_, rng)| rng));
    out.extend(code_dim_ranges(s));
    out.extend(code_mark_ranges(s));
    let first = code_info_first(text);
    if !first.contains(&b'=')
        && let Some(c) = index_byte(first, b':')
    {
        out.push(lead + c + 1..lead + first.len());
    }
    out
}

fn in_hl_protected(ranges: &[Range<usize>], at: &Range<usize>) -> bool {
    ranges.iter().any(|r| at.start < r.end && r.start < at.end)
}

/// 줄 강조 낱말의 { 앞(before 는 그 앞 원문 전체)이 맨 앞·공백·언어 글자인지 본다.
fn hl_word_before(before: &[u8]) -> bool {
    let (c, _) = last_rune(before);
    before.is_empty() || c.is_whitespace() || c.is_ascii_alphanumeric() || "+#._-".contains(c)
}

/// 줄 강조 낱말의 } 뒤(after 는 그 뒤 원문 전체)가 끝·공백인지 본다.
fn hl_word_after(after: &[u8]) -> bool {
    after.is_empty() || decode_char(after).0.is_whitespace()
}

/// Deckset 지시어 한 줄 [.code-highlight: …] 의 값이다(대소문자 무시). 값에는 ] 가 없다.
pub(crate) fn code_hl_directive_value(line: &[u8]) -> Option<&[u8]> {
    const HEAD: &[u8] = b"[.code-highlight:";
    let (head, rest) = line.split_at_checked(HEAD.len())?;
    let v = rest.strip_suffix(b"]").filter(|v| head.eq_ignore_ascii_case(HEAD) && !v.contains(&b']'))?;
    Some(trim_space(v))
}

/// 줄 강조 지시어 하나(Deckset)다. 값은 all·none·번호 목록 원문이다.
#[derive(Clone, Debug)]
pub(crate) struct CodeHlDirective {
    pub spec: Vec<u8>,
    pub line: usize,
}

pub(crate) fn is_fence(tree: &Tree, n: NodeId) -> bool {
    matches!(tree[n].data, NodeData::FencedCodeBlock { .. })
}

impl State {
    /// 펜스 코드 블록의 줄 강조 목록(정규화한 "1,3-5", 없으면 "")이다 — info 의 {…} 가 펜스 앞 Deckset 지시어보다 이긴다.
    /// 읽지 못한 낱말은 경고하고 버린다. n 은 블록의 내용 줄 수다(src 블록은 불러온 파일의 줄 수).
    pub(crate) fn code_hl(&mut self, tree: &Tree, node: NodeId, info: &CodeInfo, n: usize) -> String {
        if !is_fence(tree, node) {
            return String::new();
        }
        let (out, bad, line) = match (&info.hl, self.code_hl.get(&node)) {
            (Some(spec), _) => {
                let (out, bad) = normalize_hl(spec, n, false);
                (out, bad, self.lines.line(tree.pos(node)))
            }
            (None, Some(d)) => {
                let (out, bad) = normalize_hl(&d.spec, n, true);
                (out, bad, d.line)
            }
            (None, None) => return String::new(),
        };
        if !bad.is_empty() {
            let msg = cat!["코드 줄 강조 ", bad.join(&b' '), " 를 읽지 못해 버림(번호 또는 a-b 범위, a ≤ b)"];
            self.warn(line, WARN_BAD_ATTRIBUTE, msg);
        }
        out
    }

    /// 문단(느슨한 목록·본문의 Paragraph, 촘촘한 목록 항목의 TextBlock)의 모든 줄이 지시어면 첫 지시어 값과 지시어 수를 돌려준다.
    fn hl_directive(&self, tree: &Tree, n: NodeId) -> Option<(Vec<u8>, usize)> {
        if ![NodeKind::PARAGRAPH, NodeKind::TEXT_BLOCK].contains(&tree.kind(n)) {
            return None;
        }
        let lines = &tree[n].lines;
        let mut first = None;
        for seg in lines {
            let v = seg.value(&self.src);
            let spec = code_hl_directive_value(trim_space(&v))?;
            first.get_or_insert_with(|| spec.to_vec());
        }
        Some((first?, lines.len()))
    }

    /// 펜스 바로 앞(같은 부모의 앞 형제)에 이어진 지시어 문단들을 모아 첫 지시어를 그 펜스에 걸고 문단은 모두 지운다. 여러 개(Deckset 의
    /// 단계별 강조)는 첫 것만 쓰고 경고한다. 펜스가 뒤따르지 않는 지시어 문단은 건드리지 않는다(글자로 보인다). 뒤에서 앞으로 걸으며 가장
    /// 앞 문단의 첫 값·지시어 수·지울 문단만 들고 가므로 비용은 문단 수에 선형이다.
    ///
    /// `transform` 이 특수 문단 처리와 알림 처리 사이에서 펜스마다 부른다.
    pub(crate) fn code_hl_directives(&mut self, tree: &mut Tree, fc: NodeId) {
        let mut paras = Vec::new();
        let mut spec = Vec::new();
        let mut total = 0;
        let mut prev = tree.previous_sibling(fc);
        while let Some(p) = prev {
            let Some((first, n)) = self.hl_directive(tree, p) else { break };
            paras.push(p);
            spec = first; // 더 앞 문단의 첫 값이 이긴다
            total += n;
            prev = tree.previous_sibling(p);
        }
        let Some(&top) = paras.last() else { return };
        let line = self.lines.line(tree[top].lines[0].start);
        self.code_hl.insert(fc, CodeHlDirective { spec, line });
        if total > 1 {
            let msg = format!("코드 줄 강조 지시어가 {total}개 — 단계별 강조는 지원하지 않아 첫 지시어만 씀");
            self.warn(line, WARN_BAD_ATTRIBUTE, msg);
        }
        for p in paras {
            tree.detach(p);
        }
    }
}

/// 줄 강조 값을 n 줄 블록에 맞춰 "1,3-5" 꼴로 정규화한다(강조할 줄이 없으면 ""). 쉼표·공백으로 가른 낱말마다 번호 하나(k) 또는
/// 범위(a-b). 거꾸로 범위·0·숫자가 아닌 낱말은 두 번째 값으로 돌려주고 버리며, 블록 줄 수·`MAX_CODE_HL_LINE` 밖 번호는 버린다(범위는
/// 안쪽만 남긴다). directive 면 all(모든 줄)·none(강조 없음)을 받는다.
pub(crate) fn normalize_hl(spec: &[u8], n: usize, directive: bool) -> (String, Vec<&[u8]>) {
    let limit = n.min(MAX_CODE_HL_LINE);
    if limit == 0 {
        return (String::new(), Vec::new());
    }
    if directive {
        match &to_lower(trim_space(spec))[..] {
            b"all" => return (hl_ranges(&full_marks(limit)), Vec::new()),
            b"none" => return (String::new(), Vec::new()),
            _ => {}
        }
    }
    let mut marks = vec![false; limit + 1];
    let mut bad = Vec::new();
    for w in fields_func(spec, |c| matches!(c, ',' | ' ' | '\t')) {
        match hl_range(w) {
            None => bad.push(w),
            Some((a, b)) => (a..=b.min(limit)).for_each(|k| marks[k] = true),
        }
    }
    (hl_ranges(&marks), bad)
}

fn full_marks(limit: usize) -> Vec<bool> {
    (0..=limit).map(|i| i > 0).collect()
}

/// 낱말 k 또는 a-b 를 1 이상 a ≤ b 범위로 읽는다.
pub(crate) fn hl_range(w: &[u8]) -> Option<(usize, usize)> {
    let num = |s: &[u8]| atoi(s).and_then(|n| usize::try_from(n).ok());
    let (x, y) = cut(w, "-").map_or((w, None), |(x, y)| (x, Some(y)));
    let a = num(x).filter(|&a| a >= 1)?;
    let b = match y {
        Some(y) => num(y).filter(|&b| b >= a)?,
        None => a,
    };
    Some((a, b))
}

/// 표시(1부터)를 "1,3-5" 로 묶는다.
pub(crate) fn hl_ranges(marks: &[bool]) -> String {
    let mut parts = Vec::new();
    let mut i = 1;
    while i < marks.len() {
        if marks[i] {
            let from = i;
            while marks.get(i + 1) == Some(&true) {
                i += 1;
            }
            parts.push(if i == from { i.to_string() } else { format!("{from}-{i}") });
        }
        i += 1;
    }
    parts.join(",")
}
