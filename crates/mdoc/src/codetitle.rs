//! 코드 블록 파일명 머리 띠: 펜스 info string 에 파일명을 적으면 pre 에 data-title 속성을 달고 화면이 코드 위에 머리 띠로 그린다.
//! 표기는 둘 다 받는다 — 정식 title= (Docusaurus·MkDocs) 과 줄임 언어:파일명(Zenn·Qiita).
//!
//! ```text
//! ```yaml title="docker-compose.yml"   → 언어 yaml, 파일명 docker-compose.yml
//! ```yaml:docker-compose.yml           → 언어 yaml, 파일명 docker-compose.yml
//! ```title=".env"                      → 언어 없음(첫 낱말에 = 가 있으면 언어가 없다), 파일명 .env
//! ```:.env                             → 줄임 + 언어 없음
//! ```
//!
//! 언어가 없으면 파일명 확장자·이름으로 강조 언어를 짐작한다 — 짐작한 언어도 강조 허용 목록·상한을 그대로 통과한다. 파일명은 속성값일 뿐
//! 코드 글자(복사·줄 번호·검색)에 들어가지 않는다.

use std::ops::Range;
use std::sync::LazyLock;

use regex::bytes::Regex;

use crate::codedim::code_dim_word;
use crate::codehl::cut_hl_word;
use crate::codemark::{code_mark_ranges, code_mark_values};
use crate::codenonumber::{CODE_NO_NUMBER_WORD, has_code_no_number, has_code_word, skip_space, skip_word};
use crate::codesrc::path_base;
use crate::gotext::{cut, index_byte, runes, to_string, trim_left_space, trim_space};
use crate::highlight::highlight_lexers;
use crate::render::{clean_lang, lang_name};
use crate::slidescale::CODE_FIT_WORD;

/// 머리 띠 파일명의 길이 상한이다(글자 수).
const MAX_CODE_TITLE: usize = 200;

/// info string 을 가른 결과다.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CodeInfo {
    /// 원문 첫 낱말에서 콜론 앞까지만(정규화는 `lang_name` 이 한다)
    pub lang: Vec<u8>,
    /// 머리 띠 파일명(빈 값이면 띠를 그리지 않는다)
    pub title: String,
    /// 줄 강조 낱말 {…} 안 글자(codehl.rs — 정규화 전). 낱말이 있으면 {} 처럼 비어도 `Some` 이다 — 펜스 앞 지시어보다 이긴다
    pub hl: Option<Vec<u8>>,
    /// 코드 파일 불러오기 낱말 src="…" 의 값이다(codesrc.rs). 낱말이 있으면 값이 비어도·따옴표가 닫히지 않아도 `Some` 이다(그 블록은 오류
    /// 칸이 된다)
    pub src: Option<Vec<u8>>,
    /// title 이 없어 머리 띠 파일명을 src 의 마지막 이름으로 채웠는지
    pub title_from_src: bool,
    /// 줄 번호 끄기 낱말 nonumber 가 있었는지(codenonumber.rs)
    pub no_number: bool,
    /// 코드 맞춤 낱말 fit 이 있었는지(slidescale.rs)
    pub fit: bool,
    /// 줄 흐리기 낱말 dim= 의 값(감싼 {} 를 벗긴 것 — 정규화 전). 낱말이 없으면 `None`(codedim.rs)
    pub dim: Option<Vec<u8>>,
    /// 글자 강조 낱말 mark= 의 값들(적은 차례, 정리 전). 낱말이 없으면 비어 있다(codemark.rs)
    pub marks: Vec<Vec<u8>>,
}

impl CodeInfo {
    /// 언어 낱말이 없을 때 짐작한 언어다 — src 파일 이름을 먼저, 못 하면 머리 띠 파일명으로.
    pub(crate) fn guess_lang(&self) -> String {
        let src = self.src.as_ref().filter(|s| !s.is_empty()).map(|s| guess_code_lang(&to_string(path_base(s))));
        src.filter(|l| !l.is_empty()).unwrap_or_else(|| guess_code_lang(&self.title))
    }

    /// 블록의 언어다. 적은 이름에 영문자·숫자·`+-_.#` 이 하나도 없으면(`파이썬:main.py`) 파일명으로 먼저 짐작하고, 짐작하지 못하면 적은 대로 쓴다.
    pub(crate) fn language(&self) -> String {
        let guess = if clean_lang(&self.lang).is_empty() { self.guess_lang() } else { String::new() };
        if guess.is_empty() { lang_name(&self.lang) } else { guess }
    }
}

/// title= 매치 하나다. 좌표는 찾은 글의 것이다.
pub(crate) struct TitleMatch {
    /// 앞 공백부터 값 끝(닫는 따옴표 포함)까지
    pub all: Range<usize>,
    /// 값. 비었으면 빈 범위
    val: Range<usize>,
}

/// title= 낱말의 값을 돌려준다(없으면 빈 글). 값이 빈 따옴표(title="")면 띠 없음과 같다.
fn title_word(s: &[u8]) -> &[u8] {
    title_matches(s).into_iter().next().map_or(b"", |m| &s[m.val])
}

/// s 의 title= 매치들이다. title="…"·title='…'·title=값(공백 없음) 낱말을 찾는다. 낱말 경계(맨 앞 또는 공백)를 요구해 mytitle= 같은
/// 다른 낱말은 잡지 않는다. 값이 따옴표로 시작하면 닫는 따옴표까지가 값이고, 닫는 따옴표가 없으면 값이 없는 것이다.
///
/// mark= 낱말 범위를 같은 길이의 NUL 로 가린 글에서 찾는다 — 원문에서 찾은 뒤 버리면 mark 값 안에서 시작한 매치가 따옴표 짝을 mark
/// 밖까지 먹어(mark='a title="x' title="a.txt") 뒤의 진짜 title= 을 다시 찾지 못한다. NUL 은 `\s` 도 따옴표도 아니라 가린 자리 앞뒤의 낱말
/// 경계는 원문과 같다. `title_word`(첫 매치)와 줄 강조 보호 범위(모든 매치)가 이 같은 목록을 쓴다.
pub(crate) fn title_matches(s: &[u8]) -> Vec<TitleMatch> {
    static TITLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?-u)(?:^|[\t\n\f\r ])title=(?:"([^"\n\r]*)"|'([^'\n\r]*)'|([^\t\n\f\r "']*))"#).expect("정규식")
    });
    let mut masked = s.to_vec();
    for r in code_mark_ranges(s) {
        masked[r].fill(0);
    }
    let found = TITLE.captures_iter(&masked).filter_map(|m| {
        let val = (1..=3).find_map(|i| m.get(i)).map_or(0..0, |v| v.range());
        Some(TitleMatch { all: m.get(0)?.range(), val })
    });
    found.collect()
}

/// 머리 띠 파일명에서 제어 문자를 지우고 `MAX_CODE_TITLE` 글자를 넘지 않게 자른다.
fn sanitize_title(s: &[u8]) -> String {
    runes(s).map(|(_, c, _)| c).filter(|c| !c.is_control()).take(MAX_CODE_TITLE).collect()
}

/// 펜스 info string(여는 펜스 뒤 첫 줄)을 언어와 파일명으로 가른다.
///   - 첫 낱말에 `=` 가 있으면(`title="…"` 꼴) 언어는 없다.
///   - 첫 낱말의 첫 `:` 는 줄임 `언어:파일명` 구분이다. 파일명이 비면 띠 없음(언어는 그대로).
///   - title= 낱말은 첫 낱말이든 나머지든 찾는다. 줄임 파일명과 title= 이 둘 다 있으면 줄임이 이긴다.
///   - 줄 강조 낱말 `{1,3-5}` 는 먼저 떼어 내고 나머지를 위 규칙으로 가른다.
///   - src=·dim=·mark= 낱말은 언어·파일명 가르기와 따로 찾는다. title 이 없으면 src 의 마지막 이름이 파일명이다.
///   - nonumber·fit 낱말도 따로 찾는다. 첫 낱말이 정확히 그 낱말이면 언어가 아니다(언어 없음).
pub(crate) fn parse_code_info(info: &[u8]) -> CodeInfo {
    let (rest, hl) = cut_hl_word(info);
    let mut ci = parse_code_lang_title(&rest);
    ci.hl = hl;
    ci.no_number = has_code_no_number(&rest);
    ci.fit = has_code_word(&rest, CODE_FIT_WORD);
    for (found, word) in [(ci.no_number, CODE_NO_NUMBER_WORD), (ci.fit, CODE_FIT_WORD)] {
        // 언어 자리에 적어도 그 낱말이다 — 언어로 쓰지 않는다(nonumber:a.py 같은 줄임은 낱말이 아니라 그대로)
        if found && ci.lang == word.as_bytes() && code_info_first(code_info_text(&rest).0) == word.as_bytes() {
            ci.lang.clear();
        }
    }
    ci.dim = code_dim_word(&rest).map(<[u8]>::to_vec);
    ci.marks = code_mark_values(&rest);
    if let Some((v, _)) = src_word(&rest) {
        ci.src = Some(v.to_vec());
        // 파일명을 적지 않은 src 블록은 src 의 마지막 이름을 머리 띠에 그린다 — 내려받기 단추가 그 띠에 붙는다
        if ci.title.is_empty() && !v.is_empty() {
            let name = sanitize_title(path_base(v));
            if !matches!(&name[..], "" | "." | "/") {
                ci.title = name;
                ci.title_from_src = true;
            }
        }
    }
    ci
}

/// j 에서 시작하는 낱말 값과 그 끝(닫는 따옴표 포함)이다. 값은 "…"·'…'(공백을 품을 수 있다) 또는 따옴표 없는 글자(공백·따옴표 앞까지)다.
/// 따옴표가 닫히지 않으면 값은 비어 있고 끝은 줄 끝이다.
pub(crate) fn word_value(s: &[u8], j: usize) -> (&[u8], usize) {
    if let Some(&q @ (b'"' | b'\'')) = s.get(j) {
        return match index_byte(&s[j + 1..], q) {
            Some(k) => (&s[j + 1..j + 1 + k], j + 2 + k),
            None => (b"", s.len()),
        };
    }
    let end = runes(&s[j..]).find(|(_, c, _)| c.is_whitespace() || matches!(c, '"' | '\''));
    let end = end.map_or(s.len(), |(n, ..)| j + n);
    (&s[j..end], end)
}

/// info string 에서 첫 src= 낱말의 값과 그 값의 원문 범위(바이트 — 따옴표 포함)를 돌려준다. 맨 앞이나 공백 뒤에서 시작하는 src= 만 보고
/// (mysrc= 는 아니다), 다른 낱말의 따옴표 값 안(title="a src=b")은 낱말이 아니다. 따옴표가 닫히지 않으면 값은 비어 있다(그 블록은 오류 칸이
/// 된다).
pub(crate) fn src_word(s: &[u8]) -> Option<(&[u8], Range<usize>)> {
    let mut i = skip_space(s, 0);
    while i < s.len() {
        if s[i..].starts_with(b"src=") {
            let j = i + "src=".len();
            let (val, end) = word_value(s, j);
            return Some((val, j..end));
        }
        i = skip_space(s, skip_word(s, i)?);
    }
    None
}

/// 줄 강조 낱말을 뗀 info string 을 언어와 파일명으로 가른다.
fn parse_code_lang_title(s: &[u8]) -> CodeInfo {
    let (s, _) = code_info_text(s);
    let first = code_info_first(s);
    let of = |lang: &[u8], title: String| CodeInfo { lang: lang.to_vec(), title, ..CodeInfo::default() };
    if first.contains(&b'=') {
        return of(b"", sanitize_title(title_word(s)));
    }
    let (lang, short) = cut(first, ":").unwrap_or((first, b""));
    let short = sanitize_title(short);
    of(lang, if short.is_empty() { sanitize_title(title_word(s)) } else { short })
}

/// info string 가르기의 전처리다 — 앞뒤 공백을 지운 글과, 앞에서 지운 바이트 수(원문 좌표로 되돌릴 때 더한다).
pub(crate) fn code_info_text(s: &[u8]) -> (&[u8], usize) {
    (trim_space(s), s.len() - trim_left_space(s).len())
}

/// 전처리한 info string 의 첫 낱말(첫 공백 앞까지)이다.
pub(crate) fn code_info_first(s: &[u8]) -> &[u8] {
    let end = runes(s).find(|(_, c, _)| c.is_whitespace()).map_or(s.len(), |(i, ..)| i);
    &s[..end]
}

/// 파일명(확장자·이름)으로 강조 언어를 짐작해 `clean_lang` 을 통과한 이름을 돌려준다. 짐작하지 못하면 빈 글(일반 코드).
pub(crate) fn guess_code_lang(title: &str) -> String {
    let lexer = Some(title).filter(|t| !t.is_empty()).and_then(|t| highlight_lexers().match_filename(t));
    lexer.and_then(|l| l.aliases().first()).map_or_else(String::new, |a| clean_lang(a.as_bytes()))
}
