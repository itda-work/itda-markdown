//! 한국어 업무 문서의 문법 함정. 표준(CommonMark·GFM)대로의 파싱이라 결과는 바꾸지 않고 경고만 낸다 —
//! 다른 뷰어(GitHub 등)와 결과가 같아야 한다(1.1). 판정은 goldmark 가 실제로 만든 노드로 해서 코드·수식·HTML·
//! 이스케이프는 저절로 빠진다. 표 칸에는 목록이 없어 date-list 만 빠지고, tilde-range 는 칸 안에서도 실제 취소선이라 경고한다.
//!
//! - tilde-range: 06시~22시 → 06시~다음 날 01시 — 단일 ~ 둘이 짝이 되어 사이가 취소선
//! - date-list  : 2026. 10. 14.(수) — 줄 머리 날짜가 "2026 번 목록 안 10 번 목록"
//! - list-marker: - ○ 내용, 1. 가. 내용 — 항목 기호를 글자로 적음(기호는 list-style 로 테마가 그린다)

use goldmark::ast::{List, NodeId, NodeKind, Tree, Walk, WalkStatus};
use goldmark::util::decode_char;

use crate::gotext::{cat, index_byte, is_hangul, last_rune};
use crate::mdoc::{WARN_DATE_LIST, WARN_LIST_MARKER, WARN_TILDE_RANGE};
use crate::state::State;

impl State {
    /// 변환의 마지막에 돈다 — 다른 변환이 버린 노드에는 경고하지 않는다.
    pub(crate) fn pitfalls(&mut self, tree: &Tree, doc: NodeId) {
        let mut w = Walk::new(doc);
        while let Some((n, entering)) = w.next(tree, WalkStatus::Continue) {
            if !entering {
                continue;
            }
            match tree.kind(n) {
                NodeKind::STRIKETHROUGH => self.tilde_range(tree, n),
                NodeKind::LIST => {
                    self.date_list(tree, n);
                    self.list_marker(tree, n);
                }
                _ => {}
            }
        }
    }

    /// ~ 하나로 연 취소선의 여는 ~ 가 숫자·한글 사이(낱말 안 — 3~5명, 06시~22시)면 경고한다.
    /// 한글 낱말 사이에 일부러 쓴 단일 ~ 취소선에도 경고한다(알려진 오탐) — 그래서 "범위 표기면" 으로 조건을 단다.
    fn tilde_range(&mut self, tree: &Tree, n: NodeId) {
        let at = tree.pos(n); // 여는 구분자 묶음의 첫 바이트
        let src = &self.src;
        if at <= 0 || at as usize + 1 >= src.len() {
            return;
        }
        let pos = at as usize;
        if src[pos] != b'~' || src[pos + 1] == b'~' || src[pos - 1] == b'~' {
            return;
        }
        let range_char = |c: char| c.is_ascii_digit() || is_hangul(c);
        if range_char(last_rune(&src[..pos]).0) && range_char(decode_char(&src[pos + 1..]).0) {
            let msg = "~ 하나로 감싼 사이가 취소선이 됨 — 범위 표기(3~5명)면 \\~ 로 적는다";
            self.warn(self.lines.line(at), WARN_TILDE_RANGE, msg);
        }
    }

    /// 시작 번호 1900~2099 인 `.` 순서 목록의 첫 항목이 시작 번호 1~12 인 `.` 순서 목록으로 바로 시작하면 경고한다
    /// (공문 날짜 2026. 10. 14. 가 만드는 "연 목록 안 월 목록"). `)` 는 같은 중첩을 만들지만 날짜 표기가 아니다.
    /// 날짜가 아닌 "큰 번호 안 작은 번호" 중첩에도 경고한다(알려진 오탐) — 그래서 "날짜면" 으로 조건을 단다.
    fn date_list(&mut self, tree: &Tree, year: NodeId) {
        let numbered = |l: &&List| l.is_ordered() && l.marker == b'.';
        let Some(y) = tree[year].list().filter(numbered).map(|l| l.start).filter(|s| (1900..=2099).contains(s)) else { return };
        let first = tree.first_child(year).and_then(|item| tree.first_child(item));
        let month = first.and_then(|n| tree[n].list()).filter(numbered).map(|l| l.start);
        let Some(m) = month.filter(|s| (1..=12).contains(s)) else { return };
        let msg = format!("줄 머리의 {y}. {m}. 가 번호 목록이 됨 — 날짜면 {y}\\. 로 적는다");
        self.warn(self.block_line(tree, year), WARN_DATE_LIST, msg);
    }

    /// 목록 항목 문단의 줄 머리가 글자로 적은 항목 기호(□ ○ ● ▸ …)나 항목 번호(가. 가) (가) (1))면
    /// 그 목록에 한 번(첫 자리의 줄) 경고한다. 기호를 알아보고 점을 숨기지는 않는다 — 결과는 그대로다.
    /// 줄 머리는 항목 문단의 첫 줄과, 기호·가나다 번호에 한해 이어 붙은 줄(게으른 이어쓰기 — `2. 본문` 아래 `가. 내용`)이다.
    /// 이어 붙은 줄의 (1)·(2) 는 문장 안 열거로도 흔해서 보지 않는다. 원문자(① ㉮)는 "③ 뒤" 처럼 단계를 가리키는 글로 흔해
    /// 어디서도 보지 않는다. 판정은 줄 머리의 글자 노드로 하므로 코드·수식·강조 안이나 이스케이프(`\(1)`·`가\.`)는 빠진다.
    /// ※ 보충은 목록 단계가 아니라 경고하지 않는다.
    fn list_marker(&mut self, tree: &Tree, list: NodeId) {
        for item in tree.children(list) {
            for (i, c) in tree.children(item).enumerate() {
                if !matches!(tree.kind(c), NodeKind::PARAGRAPH | NodeKind::TEXT_BLOCK) {
                    continue;
                }
                for (k, inline) in tree.children(c).enumerate() {
                    let Some(t) = tree[inline].text().filter(|_| at_line_start(tree, inline)) else { continue };
                    let pos = t.segment.start as usize;
                    if pos > 0 && self.src[pos - 1] == b'\\' {
                        continue;
                    }
                    // 원문 줄로 본다 — 글자 노드는 빈칸에서 나뉘기도 한다(ㅇ 뒤 빈칸). 이스케이프(가\.)는 원문에 남아 걸리지 않는다
                    let line = &self.src[pos..];
                    let line = &line[..index_byte(line, b'\n').unwrap_or(line.len())];
                    let Some((mark, kind)) = leading_marker(line) else { continue };
                    if kind == MarkerKind::Paren && (i, k) != (0, 0) {
                        continue; // 항목의 첫 문단 첫 줄에서만
                    }
                    let msg = if kind == MarkerKind::Symbol {
                        cat![
                            "목록 항목이 글자 기호 ",
                            mark,
                            " 로 시작함 — 기호를 빼고 frontmatter list-style: gaejosik 로(단계별 기호는 테마가 그린다)"
                        ]
                    } else {
                        cat![
                            "목록 항목이 항목 번호 ",
                            mark,
                            " 로 시작함 — 번호를 빼고 순서 목록(1.)을 단계별로 들여 쓰고 frontmatter list-style: gongmun 으로"
                        ]
                    };
                    self.warn(self.lines.line(pos as isize), WARN_LIST_MARKER, msg);
                    return;
                }
            }
        }
    }
}

/// 글 안 노드가 문단의 줄 머리인지다: 첫 노드이거나 앞 노드가 줄바꿈으로 끝난 글자다.
fn at_line_start(tree: &Tree, n: NodeId) -> bool {
    match tree.previous_sibling(n) {
        None => true,
        Some(p) => tree[p].text().is_some_and(|t| t.soft_line_break || t.hard_line_break),
    }
}

/// 개조식에서 항목 기호로 쓰는 글자다. ㅇ(○ 대신 흔히 쓰는 자모)은 뒤에 빈칸이 있을 때만 본다.
/// ※ 는 보충 문단 표지라 넣지 않는다. - * + 는 그 자체로 목록 표지라 문단 머리에 오지 않는다.
const MARKER_SYMBOLS: &str = "□■◻◼▢○●◦◎◇◆▪▫▸▹▶▷►•∙·";

/// 공문 항목 번호의 한글 차례다(가~하, 넘으면 거~허 — 행정업무운영 편람). base.css 의 itda-ganada-* 와 같다.
const GANADA: &str = "가나다라마바사아자차카타파하거너더러머버서어저처커터퍼허";

#[derive(Clone, Copy, Debug, PartialEq)]
enum MarkerKind {
    /// □ ○ …
    Symbol,
    /// 가. 가) (가)
    Ganada,
    /// (1) — 항목 첫 줄에서만
    Paren,
}

/// 줄 머리의 항목 기호·번호와 그 꼴을 돌려준다. 번호 꼴은 뒤에 빈칸이 있어야 한다 — "가.나다" 같은
/// 글을 잡지 않는다. 괄호 숫자는 두 자리까지(사다리의 (1)…(99)).
fn leading_marker(b: &[u8]) -> Option<(&[u8], MarkerKind)> {
    if b.is_empty() {
        return None;
    }
    let (c, n) = decode_char(b);
    let spaced = |k: usize| b.get(k).is_none_or(|c| matches!(c, b' ' | b'\t'));
    if MARKER_SYMBOLS.contains(c) || c == 'ㅇ' && n < b.len() && spaced(n) {
        return Some((&b[..n], MarkerKind::Symbol));
    }
    if GANADA.contains(c) {
        return (matches!(b.get(n), Some(b'.' | b')')) && spaced(n + 1)).then(|| (&b[..n + 1], MarkerKind::Ganada));
    }
    if c != '(' || b.len() == n {
        return None;
    }
    let (c, m) = decode_char(&b[n..]);
    let mut k = n + m;
    let kind = if c.is_ascii_digit() {
        k += usize::from(b.get(k).is_some_and(u8::is_ascii_digit));
        MarkerKind::Paren
    } else if GANADA.contains(c) {
        MarkerKind::Ganada
    } else {
        return None;
    };
    (b.get(k) == Some(&b')') && spaced(k + 1)).then(|| (&b[..k + 1], kind))
}
