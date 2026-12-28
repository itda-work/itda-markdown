//! 멤버 하나를 원본 `ClassMember.parseMember` 대로 읽는다. 받는 꼴(이 밖은 오류다):
//!
//! ```text
//! 속성    [가시성] 글 [분류자]                 — 가시성 + - # ~ 는 첫 글자, 분류자 $ * 는 끝 글자, 괄호 없음
//! 메서드  [가시성] 이름(인자)[ 반환형][분류자] — ( ) 한 쌍, 분류자는 ) 바로 뒤 또는 끝 글자(하나만)
//! 글자    글자·숫자·_(글자 사이)·빈칸(한 칸씩)·, . - = ? /, 몸 안이면 :, 엔티티 #…;, 제네릭 ~
//! ```

use super::Classifier;
use super::generic;
use super::parse::word;
use crate::re::lazy_re;
use crate::strict::{alnum, underscore_ok};
use crate::{clip, label, quote};

/// 멤버 글 안의 엔티티 표식 하나를 대신하는 자리표(사사로운 쓰임 글자).
pub(super) const ENTITY: char = '\u{E000}';

const WHAT: &str = "멤버";

lazy_re! {
    MARK = r"ﬂ°°?\w+¶ß";
    // 줄 머리가 마크다운 번호 목록이 되는 글
    pub(super) NUMBERED = r"^\d{1,9}[.)](?: |$)";
}

/// 읽은 멤버 — 그릴 글, 분류자, 메서드인지.
pub(super) struct Read {
    pub text: String,
    pub classifier: Classifier,
    pub method: bool,
}

fn classifier(c: char) -> Classifier {
    if c == '$' { Classifier::Static } else { Classifier::Abstract }
}

/// 끝의 분류자를 뗀다.
fn split_classifier(r: &[char]) -> (&[char], Classifier) {
    match r {
        [rest @ .., c @ ('$' | '*')] => (rest, classifier(*c)),
        _ => (r, Classifier::Plain),
    }
}

/// 원본의 「Preserve one space only」 — 앞 빈칸은 하나만 남긴다.
fn keep_one_space(s: &str) -> String {
    let t = s.trim_matches(' ');
    if s.starts_with(' ') { format!(" {t}") } else { t.to_owned() }
}

/// 멤버 글 `s`(비어 있지 않다)를 읽는다. `body` 는 클래스 몸 안의 줄인지다.
pub(super) fn read(s: &str, body: bool) -> Result<Read, String> {
    if s.contains(ENTITY) {
        return Err(format!("{WHAT}에 U+E000 글자가 있음 — 이 판은 그 줄을 그리지 않는다"));
    }
    if s.contains('\t') || s.contains("  ") {
        return Err(format!("{WHAT} 안에 연속 빈칸이나 탭이 있음 — 이 판은 글 사이 빈칸을 한 칸씩만 그린다"));
    }
    let flat = MARK.replace_all(s, ENTITY.to_string());
    let r: Vec<char> = flat.chars().collect();
    let (mut opens, mut closes, mut classifiers) = (0, 0, 0);
    for (i, &c) in r.iter().enumerate() {
        match c {
            ' ' | ',' | '.' | '-' | '=' | '?' | '/' | '_' | '~' | ENTITY => {}
            ':' if body => {}
            ':' => return Err(format!("{WHAT}에 : 를 쓰지 못 함")),
            '(' => opens += 1,
            ')' => closes += 1,
            '+' | '#' if i == 0 => {}
            '+' | '#' => {
                return Err(format!(
                    "{WHAT}의 {} 는 첫 글자(가시성)로만 쓴다 — 마크다운이 이 글자를 서식으로 그릴 수 있다(글자는 엔티티 #35; 꼴로)",
                    quote(&c.to_string())
                ));
            }
            '$' | '*' => classifiers += 1,
            _ if alnum(c) => {}
            _ => {
                return Err(format!(
                    "{WHAT}에 {} 를 쓰지 못 함 — 원본은 멤버를 마크다운·HTML 로 그리거나 다른 토큰으로 읽는다(글자는 엔티티 #35; 꼴로)",
                    quote(&c.to_string())
                ));
            }
        }
    }
    if !underscore_ok(&flat, word) {
        return Err(format!("{WHAT}의 _ 가 글자 사이가 아님 — 원본은 마크다운으로 그려 기울임이 될 수 있다"));
    }
    let start = usize::from(matches!(r[0], '+' | '-' | '#' | '~'));
    let method = closes > 0;
    let (shown, classifier) = if method {
        if opens != 1 || closes != 1 {
            return Err(one_pair(s));
        }
        method_text(s, &r, start)?
    } else {
        if opens > 0 {
            return Err(format!("속성에 ( 를 쓰지 못 함 — 메서드는 `이름(인자)` 꼴({})", clip(s)));
        }
        let (name, c) = split_classifier(&r[start..]);
        if classifiers > 1 || classifiers == 1 && c == Classifier::Plain {
            return Err(format!("분류자 $·* 는 속성의 끝 글자 하나로만 쓴다({})", clip(s)));
        }
        let name: String = name.iter().collect();
        if name.trim_matches(' ').is_empty() {
            return Err(format!("속성 이름이 비어 있음({})", clip(s)));
        }
        (generic::text(&keep_one_space(&name)).ok_or_else(|| generic_problem(s))?, c)
    };
    if classifiers > 1 {
        return Err(format!("분류자 $·* 는 하나만 쓴다({})", clip(s)));
    }
    // 가시성이 없으면 표시 글의 머리가 마크다운 서식이 될 수 있다
    if start == 0 && (r[0] == '=' || NUMBERED.is_match(&flat)) {
        return Err(format!("{WHAT}이 = 나 「수.」로 시작함 — 원본은 마크다운 목록·구분선으로 그린다"));
    }
    // 자리표를 차례대로 표식으로 되돌린다
    let mut marks = MARK.find_iter(s);
    let mut out: String = r[..start].iter().collect();
    for c in shown.chars() {
        if c == ENTITY
            && let Some(m) = marks.next()
        {
            out.push_str(m.as_str());
        } else {
            out.push(c);
        }
    }
    Ok(Read { text: label(&out, WHAT, false)?, classifier, method })
}

fn one_pair(s: &str) -> String {
    format!("메서드는 `이름(인자)` 괄호 한 쌍만 쓴다({})", clip(s))
}

/// 메서드의 표시 글(가시성 뒤)과 분류자. `(` 와 `)` 는 하나씩 있다.
fn method_text(s: &str, r: &[char], start: usize) -> Result<(String, Classifier), String> {
    let at = |c: char| r.iter().position(|&x| x == c).unwrap_or(0);
    let (open, close) = (at('('), at(')'));
    if close < open {
        return Err(one_pair(s));
    }
    let name: String = r[start..open].iter().collect();
    if name.trim_matches(' ').is_empty() {
        return Err(format!("메서드 이름이 비어 있음({})", clip(s)));
    }
    let (ret, c) = match &r[close + 1..] {
        [] => (&[][..], Classifier::Plain),
        [c @ ('$' | '*')] => (&[][..], classifier(*c)),
        [' ', rest @ ..] if !rest.is_empty() => {
            let (ret, c) = split_classifier(rest);
            if matches!(ret, [] | [' ', ..] | [.., ' ']) {
                return Err(format!(
                    "메서드 반환형의 꼴이 다름 — `이름(인자) 반환형`(분류자 $·* 는 반환형 바로 뒤)({})",
                    clip(s)
                ));
            }
            if ret[0] == ':' {
                return Err(format!(
                    "메서드 반환형 앞에 : 를 쓰지 못 함 — 원본은 「 : : 반환형」으로 그린다(`foo() int` 꼴로)({})",
                    clip(s)
                ));
            }
            if ret.iter().any(|c| matches!(c, '$' | '*')) {
                return Err(format!("분류자 $·* 는 하나만, ) 바로 뒤나 끝에 쓴다({})", clip(s)));
            }
            (ret, c)
        }
        _ => return Err(format!("메서드의 ) 뒤는 빈칸 + 반환형이나 분류자 $·* 만 쓴다({})", clip(s))),
    };
    if r[..close].iter().any(|c| matches!(c, '$' | '*')) {
        return Err(format!("분류자 $·* 는 ) 바로 뒤나 끝에만 쓴다({})", clip(s)));
    }
    let params: String = r[open + 1..close].iter().collect();
    let ret: String = ret.iter().collect();
    let shown = || {
        let mut out = format!("{}({})", generic::text(&keep_one_space(&name))?, generic::text(params.trim_matches(' '))?);
        if !ret.is_empty() {
            out.push_str(" : ");
            out.push_str(&generic::text(&ret)?);
        }
        Some(out)
    };
    Ok((shown().ok_or_else(|| generic_problem(s))?, c))
}

fn generic_problem(s: &str) -> String {
    format!(
        "멤버의 제네릭 ~…~ 꼴을 받지 않음 — 이름 글자 바로 뒤에서 ~ 로 열고, 닫는 ~ 뒤는 빈칸·쉼표·~·끝이며, 짝이 맞고 원본 parseGenericTypes 가 같은 짝으로 읽는 꼴만 그린다(`List~int~`·`Map~K, V~`·`Array~Array~T~~`)({})",
        clip(s)
    )
}
