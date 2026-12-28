//! ER·상태도·클래스도의 읽기가 함께 쓰는 부분 — `{ … }` 블록이 있는 문법의 줄 검사, 방향·접근성 문장, 이름의 `_` 규칙.

use crate::layered::Dir;
use crate::reader::{BLANK, Reader, chop_cr, split_word};
use crate::{Error, acc_line, clip, encode_entities, unicode};

/// `accDescr { … }` 안의 글 없는 `%%` 줄을 그리지 않는 까닭(상태도·클래스도).
pub(crate) const BARE_IN_ACC: &str = "accDescr { … } 안의 글 없는 %% 줄 — 원본은 설명 글로 읽는다(이 판은 그리지 않는다)";

/// 줄 안에 방향 낱말이 있는지(ASCII 대소문자 무시).
pub(crate) fn has_direction(t: &str) -> bool {
    t.to_ascii_lowercase().contains("direction")
}

impl Reader {
    /// 줄 하나를 검사한다. 문장이면 그 글(앞뒤 빈칸을 빼고 엔티티를 지킨 것)을 돌려주고, 주석·설정 지시·빈 줄과 `accDescr` 블록의
    /// 줄은 여기서 끝낸다. `inside` 는 `{ … }` 블록 안인지, `bare` 는 글 없는 `%%` 줄을 그리지 않는 까닭(그냥 주석이면 빈 글)이다.
    pub fn strict_line(&mut self, line: &str, inside: bool, bare: &str) -> Result<Option<String>, Error> {
        self.no_control(line)?;
        self.no_odd(line, inside || self.in_acc())?;
        let raw = chop_cr(line).trim_start_matches(BLANK);
        let t = raw.trim_end_matches(BLANK);
        if t.starts_with("%%{") {
            self.note_init(); // 줄 전체가 지시 하나인 것만 여기 온다
            return Ok(None);
        }
        if t.starts_with("%%") {
            return if raw == "%%" && !bare.is_empty() { self.fail(bare) } else { Ok(None) };
        }
        if self.in_acc() {
            self.acc_body(&encode_entities(raw))?; // 블록 글은 줄 끝 빈칸까지 값이다
            return Ok(None);
        }
        Ok(if t.is_empty() { None } else { Some(encode_entities(t).into_owned()) })
    }

    /// 방향 문장. 원본은 이 낱말이 든 줄을 통째로 방향 문장으로 읽어, 정확한 한 줄 밖은 받지 않는다. `fold` 는 대소문자를 가리지
    /// 않는다는 뜻이다. 이 낱말이 없는 줄이면 `None` 이다.
    pub fn direction(&self, t: &str, fold: bool) -> Result<Option<Dir>, Error> {
        if !has_direction(t) {
            return Ok(None);
        }
        let (word, rest) = split_word(t);
        let rest = rest.trim_start_matches(BLANK);
        let name = rest.to_ascii_uppercase();
        let dir = match &*name {
            "TB" => Some(Dir::Tb),
            "BT" => Some(Dir::Bt),
            "LR" => Some(Dir::Lr),
            "RL" => Some(Dir::Rl),
            _ => None,
        };
        let ok = if fold { word.eq_ignore_ascii_case("direction") } else { word == "direction" && rest == name };
        if ok && dir.is_some() {
            return Ok(dir);
        }
        self.fail(format!(
            "direction 낱말이 든 줄은 `direction TB`·`BT`·`LR`·`RL` 한 줄로만 쓴다 — 원본은 이 낱말이 든 줄을 통째로 방향 문장으로 읽는다({})",
            clip(t)
        ))
    }

    /// 접근성 문장(`accTitle:`·`accDescr:`·`accDescr {`)이면 읽고 참이다. `line` 은 원래 줄, `inside` 는 이 문장이 올 수 없는 블록의
    /// 이름(밖이면 빈 글)이다.
    pub fn acc_stmt(&mut self, t: &str, line: &str, fold: bool, inside: &str) -> Result<bool, Error> {
        let low = t.to_ascii_lowercase();
        let (s, title, descr) = if fold { (&*low, "acctitle", "accdescr") } else { (t, "accTitle", "accDescr") };
        let value = t.split_once(':').map_or("", |(_, v)| v);
        let no = |kw: &str| format!("{inside} 안의 {kw} 원본이 읽지 못 한다");
        if let Some((':', _)) = acc_line(s, title) {
            if !inside.is_empty() {
                return self.fail(no("accTitle 은"));
            }
            self.acc_title(value)?;
            return Ok(true);
        }
        let Some((mark, _)) = acc_line(s, descr) else { return Ok(false) };
        if !inside.is_empty() {
            return self.fail(no("accDescr 는"));
        }
        if mark == ':' {
            self.acc_descr(value)?
        } else {
            self.acc_block(line)?
        }
        Ok(true)
    }
}

/// 글자나 숫자(Go `IsLetter`·`IsDigit`·`IsNumber`).
pub(crate) fn alnum(c: char) -> bool {
    unicode::is_letter(c) || unicode::is_number(c)
}

/// `_` 가 모두 글자 사이에 있는지 — 원본은 이름을 마크다운으로 그려 `_…_` 이 기울임이 된다.
pub(crate) fn underscore_ok(s: &str, word: impl Fn(char) -> bool) -> bool {
    let mut prev = None;
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '_' && !(prev.is_some_and(&word) && it.peek().is_some_and(|&n| word(n))) {
            return false;
        }
        prev = Some(c);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn underscores() {
        for (s, ok) in [("a_b", true), ("가_1_½", true), ("_a", false), ("a_", false), ("a__b", false), ("a", true)] {
            assert_eq!(underscore_ok(s, alnum), ok, "{s}");
        }
    }

    #[test]
    fn directions() {
        let r = Reader::default();
        assert_eq!(r.direction("Direction \t lr", true), Ok(Some(Dir::Lr)));
        assert_eq!(r.direction("direction RL", false), Ok(Some(Dir::Rl)));
        assert_eq!(r.direction("a --> b", false), Ok(None));
        for t in ["direction lr", "Direction LR", "direction LR x", "xdirection LR", "direction"] {
            assert!(r.direction(t, false).is_err(), "{t}");
        }
    }
}
