//! 코드 블록 하나만 줄 번호 끄기: 펜스 줄에 따옴표 없는 낱말 nonumber 를 적으면 그 블록에 줄 번호를 달지 않는다.
//!
//! ```text
//! ```text nonumber
//! ```bash title="run.sh" nonumber
//! ```
//!
//! 여기서는 pre 에 data-ln="off" 속성만 낸다(render.rs `code_block`). 번호를 빼는 것은 화면이다. 다른 뷰어는 이 낱말을 무시한다.
//!
//! 값 없는 낱말이라 정확히 nonumber 인 낱말만 받는다(nonumbers·nonumber=1·mynonumber 는 아니다 — 경고도 없다). 다른 속성의 따옴표 값
//! 안(title="a nonumber")은 낱말이 아니다. 첫 낱말(언어 자리)이 nonumber 면 언어 없음 + 번호 끔으로 본다(`parse_code_info`).

use goldmark::util::decode_char;

use crate::gotext::index_byte;

/// 펜스 낱말 이름이다.
pub(crate) const CODE_NO_NUMBER_WORD: &str = "nonumber";

/// info string(줄 강조 {…} 를 뗀 나머지)에 nonumber 낱말이 있는지 본다.
pub(crate) fn has_code_no_number(info: &[u8]) -> bool {
    has_code_word(info, CODE_NO_NUMBER_WORD)
}

/// info string 에 값 없는 낱말 word 가 정확히 있는지 본다. `fence_attr_words` 는 접두 일치 후보를 다음 공백까지만 읽어
/// nonumbers="a nonumber b" 처럼 접두가 같은 낱말의 따옴표 값을 쪼갠다 — 값 없는 낱말에는 그 규칙이 맞지 않아 따로 훑는다.
pub(crate) fn has_code_word(info: &[u8], word: &str) -> bool {
    let mut i = 0;
    loop {
        i = skip_space(info, i);
        if i >= info.len() {
            return false;
        }
        let start = i;
        let Some(end) = skip_word(info, i) else { return false };
        if &info[start..end] == word.as_bytes() {
            return true;
        }
        i = end;
    }
}

/// i 부터 공백(`unicode.IsSpace`)을 지난 자리.
pub(crate) fn skip_space(s: &[u8], mut i: usize) -> usize {
    while i < s.len() {
        let (c, n) = decode_char(&s[i..]);
        if !c.is_whitespace() {
            break;
        }
        i += n;
    }
    i
}

/// i 에서 시작하는 낱말의 끝(다음 공백 또는 줄 끝)이다. 낱말 안의 따옴표 구간("…"·'…')은 공백을 품은 채 한 덩어리다. 따옴표가 닫히지
/// 않으면 줄 끝까지가 그 낱말의 값이라 뒤에는 낱말이 없다 — `None` 이다.
pub(crate) fn skip_word(s: &[u8], mut i: usize) -> Option<usize> {
    while i < s.len() {
        if matches!(s[i], b'"' | b'\'') {
            i += index_byte(&s[i + 1..], s[i])? + 2;
            continue;
        }
        let (c, n) = decode_char(&s[i..]);
        if c.is_whitespace() {
            break;
        }
        i += n;
    }
    Some(i)
}
