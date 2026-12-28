//! 엔티티·공백 정책 B 와 출력 관문 도구 — 종류들이 함께 쓴다(설계 `spec/diagrams-design.md` 2장).
//!
//! [`crate::encode_entities`] 가 지킨 표식 가운데 아래가 받는 것만 글자로 한 번 되돌리고, 받지 않는 표식이 든 줄은 경고다. 되돌린 글자는
//! 다시 읽지 않는다.
//!
//! - 이름: quot · amp · lt · gt · apos · num · semi (대소문자 구분)
//! - 숫자: 십진 1~7자리이고 U+0021~U+10FFFF 의 스칼라. Cc·Cf·White_Space·비문자는 뺀다

use crate::re::lazy_re;
use crate::svg::xml_char;
use crate::text::br_tag;
use crate::{Error, MAX_LABEL, clip, odd_space, quote, unicode};

/// 숫자 정책이 기대는 유니코드 표의 판.
pub const ENTITY_UNICODE_VERSION: &str = unicode::VERSION;

lazy_re! {
    // 묶음 1 은 정수 표식의 두 번째 °, 2 는 이름 또는 수
    RE_MARK = r"ﬂ°(°?)(\w+)¶ß";
    // 원본 setAccDescription 의 replace(/\n\s+/g, '\n')
    RE_NL_SPACE = "\n[ \t\n]+";
}

const BLANK: [char; 2] = [' ', '\t'];

/// 숫자 엔티티의 값 `n` 을 받는지.
pub fn entity_num_ok(n: u32) -> bool {
    n >= 0x21
        && char::from_u32(n)
            .is_some_and(|r| !(r.is_control() || r.is_whitespace() || unicode::is_format(r) || unicode::is_noncharacter(r)))
}

/// 표식 하나(`num` 은 정수 표식, `name` 은 그 안의 글)를 글자로 푼다.
fn entity_char(num: bool, name: &str) -> Option<char> {
    if num {
        let n: u32 = name.parse().ok().filter(|_| name.len() <= 7)?;
        return char::from_u32(n).filter(|_| entity_num_ok(n));
    }
    Some(match name {
        "quot" => '"',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "apos" => '\'',
        "num" => '#',
        "semi" => ';',
        _ => return None,
    })
}

/// 글의 엔티티 표식을 정책 B 로 한 번 되돌린다. 받지 않는 표식이 있으면 `Err` 에 그 엔티티(`#…;`)다.
pub fn restore_entities(s: &str) -> Result<String, String> {
    let mut b = String::with_capacity(s.len());
    let mut last = 0;
    if s.contains("ﬂ°") {
        for c in RE_MARK.captures_iter(s) {
            let (all, name) = (c.get_match(), &c[2]);
            let r = entity_char(!c[1].is_empty(), name).ok_or_else(|| format!("#{name};"))?;
            b.push_str(&s[last..all.start()]);
            b.push(r);
            last = all.end();
        }
    }
    b.push_str(&s[last..]);
    Ok(b)
}

/// 정책 B 가 받지 않는 엔티티(`bad` — `#…;`)의 경고 문구.
pub fn entity_problem(what: &str, bad: &str) -> String {
    format!(
        "{what}의 엔티티 {} 는 이 판이 받지 않음 — 이름은 quot·amp·lt·gt·apos·num·semi, 숫자는 공백·제어·서식이 아닌 글자(#169;)만 쓴다(그 밖의 글자는 그대로 — ©, 특수 공백은 쓰지 못 함)",
        clip(bad)
    )
}

/// `v` 에 XML 1.0 이 담지 못하는 글자가 있으면 그 까닭.
pub fn xml_problem(v: &str, what: &str) -> Option<String> {
    let r = v.chars().find(|&c| !xml_char(c))?;
    Some(format!(
        "{what}에 SVG(XML)가 담지 못하는 글자(U+{:04X})가 있음 — 이 판은 그 줄을 그리지 않는다(그 글자를 지운다)",
        r as u32
    ))
}

fn space_problem(what: &str) -> String {
    format!("{what} 안에 연속 빈칸이나 탭이 있음 — 이 판은 글 사이 빈칸을 한 칸씩만 그린다")
}

/// ASCII 밖 공백·서식 문자가 있으면 거부한다. 종류들의 줄 루프가 먼저 막지만 이 파일의 함수들도 스스로 막는다.
fn reject_odd(s: &str, what: &str) -> Result<(), String> {
    match odd_space(s) {
        Some(r) => Err(format!(
            "{what}에 ASCII 밖 공백·서식 문자(U+{:04X})가 있음 — 이 판은 그 줄을 그리지 않는다(일반 빈칸으로 바꿔 쓴다)",
            r as u32
        )),
        None => Ok(()),
    }
}

/// C0(허용한 것 밖)·DEL 이 있으면 거부한다. C1 은 보지 않는다.
fn reject_control(s: &str, what: &str, allowed: &[char]) -> Result<(), String> {
    if s.chars().any(|r| r < ' ' && !allowed.contains(&r) || r == '\x7f') {
        return Err(format!("{what}에 제어 문자가 있음"));
    }
    Ok(())
}

fn reject_long(s: &str, msg: impl Fn() -> String) -> Result<(), String> {
    if s.chars().count() > MAX_LABEL { Err(msg()) } else { Ok(()) }
}

/// 보이는 라벨 하나(엔티티 표식이 든 글)를 정책 B 로 읽는다. `br` 이면 `<br>` 을 줄바꿈으로 받는다. `Err` 는 받지 않는 까닭이다.
pub fn label(s: &str, what: &str, br: bool) -> Result<String, String> {
    let s = s.trim_matches(BLANK);
    reject_control(s, what, &['\t'])?;
    reject_odd(s, what)?;
    if s.contains('\t') || s.contains("  ") {
        return Err(space_problem(what));
    }
    let segs = if br { split_br(s) } else { vec![s] };
    let mut v = String::with_capacity(s.len());
    for (i, seg) in segs.iter().enumerate() {
        if i > 0 {
            v.push('\n');
        }
        v.push_str(&restore_entities(seg.trim_matches(' ')).map_err(|bad| entity_problem(what, &bad))?);
    }
    let v = v.trim_matches('\n');
    if let Some(m) = xml_problem(v, what) {
        return Err(m);
    }
    reject_long(v, || format!("{what}이 {MAX_LABEL} 자를 넘음"))?;
    Ok(v.to_owned())
}

/// 글을 `<br>`(`<br/>`·`<br />`, 대소문자 무시)에서 나눈다.
fn split_br(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut from, mut i) = (0, 0);
    while let Some(k) = s[i..].find('<') {
        i += k;
        match br_tag(&s.as_bytes()[i..]) {
            Some(n) => {
                out.push(&s[from..i]);
                i += n;
                from = i;
            }
            None => i += 1,
        }
    }
    out.push(&s[from..]);
    out
}

/// 한 줄로 그리는 자리의 값 — 줄바꿈(`<br>`)은 빈칸 하나가 된다. 사이가 빈 줄이면 받지 않는다.
pub fn one_line(v: &str, what: &str) -> Result<String, String> {
    reject_odd(v, what)?;
    if v.contains("\n\n") {
        return Err(format!("{what}의 <br> 사이가 비어 있음 — 한 줄로 그리는 자리라 빈칸 둘이 된다"));
    }
    Ok(v.replace('\n', " "))
}

/// 접근성 값의 엔티티 표식만 한 번 되돌린다. 탭·줄바꿈 밖의 제어 문자(C0·DEL·C1)와 맨 `&`·`<`·`>` 는 받지 않는다.
pub fn acc_set(v: &str, kw: &str) -> Result<String, String> {
    reject_odd(v, kw)?;
    for r in v.chars() {
        if r != '\t' && r != '\n' && r.is_control() {
            return Err(format!("{kw}에 제어 문자(U+{:04X})가 있음", r as u32));
        }
        if matches!(r, '&' | '<' | '>') {
            return Err(format!(
                "{kw}에 {} 를 그대로 쓰지 못 함 — 원본은 접근성 값을 HTML 정제에 넘겨 글이 바뀔 수 있다(글자는 엔티티 #amp;·#lt;·#gt; 로)",
                quote(r.encode_utf8(&mut [0; 4]))
            ));
        }
    }
    let s = restore_entities(v).map_err(|bad| entity_problem(kw, &bad))?;
    if let Some(m) = xml_problem(&s, kw) {
        return Err(m);
    }
    reject_long(&s, || format!("{kw} 값이 {MAX_LABEL} 자를 넘음"))?;
    Ok(s)
}

/// `accTitle:`·`accDescr:` 의 값(콜론 뒤 줄 끝까지)을 읽는다. 빈 값은 받지 않는다.
pub fn acc_value(v: &str, kw: &str) -> Result<String, String> {
    let v = v.trim_matches(BLANK);
    if v.is_empty() {
        return Err(format!("{kw} 뒤에 글이 없음"));
    }
    acc_set(v, kw)
}

/// `accDescr { … }` 의 줄을 모은다(선언마다 새 값).
#[derive(Debug, Default)]
pub struct AccBlock {
    lines: Vec<String>,
}

impl AccBlock {
    /// 블록의 한 줄을 더한다. 닫혔으면 원본처럼 다듬은 값이다(빈 블록이면 빈 글 — 부르는 쪽이 앞 설명을 그대로 둔다). `Err` 도 블록의
    /// 끝이다. 엔티티 표식은 값에 그대로다([`acc_set`] 이 되돌린다).
    pub fn add(&mut self, t: &str) -> Result<Option<String>, String> {
        reject_odd(t, "accDescr")?;
        let (before, after) = match t.split_once('}') {
            Some((b, a)) => (b, Some(a)),
            None => (t, None),
        };
        self.lines.push(before.trim_start_matches(BLANK).to_owned());
        let Some(after) = after else { return Ok(None) };
        if !after.trim_matches(BLANK).is_empty() {
            return Err(format!("accDescr {{ … }} 의 닫는 }} 뒤에 글이 있음({}) — 이 판은 }} 를 줄 끝에만 둔다", clip(after)));
        }
        let all = std::mem::take(&mut self.lines).join("\n");
        Ok(Some(RE_NL_SPACE.replace_all(all.trim_matches([' ', '\t', '\n']), "\n").into_owned()))
    }

    /// 새 블록을 연다.
    pub fn reset(&mut self) {
        self.lines.clear();
    }
}

/// frontmatter title(YAML 이 읽은 글)을 캡션 한 줄로 읽는다. title 의 `#…;` 는 엔티티가 아니라 글자 그대로다. XML 이 담지 못하는
/// 글자는 여기서 보지 않고 각 종류의 출력 관문이 알린다.
pub fn caption(raw: &str) -> Result<String, String> {
    let what = "frontmatter title";
    let s = raw.trim_matches([' ', '\t', '\n']);
    reject_control(s, what, &['\t', '\n'])?;
    reject_odd(s, what)?;
    if s.contains('\t') || s.contains("  ") {
        return Err(space_problem(what));
    }
    let segs: Vec<&str> = s.split('\n').flat_map(split_br).map(|seg| seg.trim_matches(' ')).collect();
    let v = one_line(segs.join("\n").trim_matches('\n'), what)?;
    reject_long(&v, || format!("라벨이 {MAX_LABEL} 자를 넘음"))?;
    Ok(v)
}

/// SVG 첫 요소의 aria-label 값 안의 탭·LF·CR 을 문자 참조로 바꾼다 — XML 은 속성값의 리터럴 탭·줄바꿈을 빈칸으로 읽는다.
pub fn aria_refs(svg: String) -> String {
    let key = " aria-label=\"";
    let Some(i) = svg.find(key).map(|i| i + key.len()) else { return svg };
    let j = svg[i..].find('"').map_or(svg.len(), |n| i + n);
    let v = &svg[i..j];
    if !v.contains(['\t', '\n', '\r']) {
        return svg;
    }
    let v = v.replace('\t', "&#9;").replace('\n', "&#10;").replace('\r', "&#13;");
    [&svg[..i], &v, &svg[j..]].concat()
}

/// 출력 관문이 사용자 글 하나마다 부르는 함수 — (경고 문구의 이름, 값, 그 값이 나온 줄).
pub type TextFn<'a> = dyn FnMut(&str, &str, usize) -> Result<(), Error> + 'a;

/// 출력 관문 — `each` 가 넘기는 사용자 글자가 모두 [`crate::xml_chars`] 를 지나도 그대로인지 보고, 아니면 그 줄의 오류다.
pub fn gate(each: impl FnOnce(&mut TextFn) -> Result<(), Error>) -> Result<(), Error> {
    each(&mut |what, v, line| match xml_problem(v, what) {
        Some(msg) => Err(Error::new(line, msg)),
        None => Ok(()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// diagram/policy_test.go TestPolicyOddSpaceDefense
    #[test]
    fn odd_space_defense() {
        for sp in ["\u{a0}", "\u{2003}", "\u{200b}", "\u{feff}", "\u{85}", "\u{3000}"] {
            let long = format!("abc{sp}").repeat(30) + "z";
            for v in [format!("x{sp}y"), long] {
                assert!(label(&v, "라벨", true).is_err(), "{v:?}");
                assert!(one_line(&v, "제목").is_err(), "{v:?}");
                assert!(acc_value(&v, "accTitle").is_err(), "{v:?}");
                assert!(acc_set(&v, "accDescr").is_err(), "{v:?}");
                assert!(caption(&v).is_err(), "{v:?}");
            }
            let mut b = AccBlock::default();
            assert_eq!(b.add("a"), Ok(None));
            assert!(b.add(&format!("{sp}b }}")).is_err());
        }
        assert_eq!(label("x\u{ad}y z", "라벨", true).unwrap(), "x\u{ad}y z");
        assert_eq!(acc_set("a\u{ad}\tb\nc", "accDescr").unwrap(), "a\u{ad}\tb\nc");
        let mut b = AccBlock::default();
        assert_eq!(b.add("a"), Ok(None));
        assert_eq!(b.add("  b }"), Ok(Some("a\nb".into())));
    }

    /// diagram/policy_test.go TestPolicyC1Range
    #[test]
    fn c1_range() {
        for v in ["x\u{80}y", "x\u{9f}y"] {
            assert_eq!(label(v, "라벨", true).unwrap(), v);
            assert_eq!(one_line(v, "제목").unwrap(), v);
            assert_eq!(caption(v).unwrap(), v);
            assert!(acc_set(v, "accTitle").is_err());
        }
        for v in ["x\u{1}y", "x\u{7f}y"] {
            assert!(label(v, "라벨", true).is_err());
            assert!(caption(v).is_err());
        }
    }

    /// state/judge_test.go TestEntityNumericRange — 숫자 정책을 Unicode 17.0.0 자료에서 옮겨 적은 구간과 전 범위에서 견준다.
    #[test]
    fn entity_numeric_range() {
        let format = [
            (0xad, 0xad),
            (0x600, 0x605),
            (0x61c, 0x61c),
            (0x6dd, 0x6dd),
            (0x70f, 0x70f),
            (0x890, 0x891),
            (0x8e2, 0x8e2),
            (0x180e, 0x180e),
            (0x200b, 0x200f),
            (0x202a, 0x202e),
            (0x2060, 0x2064),
            (0x2066, 0x206f),
            (0xfeff, 0xfeff),
            (0xfff9, 0xfffb),
            (0x110bd, 0x110bd),
            (0x110cd, 0x110cd),
            (0x13430, 0x1343f),
            (0x1bca0, 0x1bca3),
            (0x1d173, 0x1d17a),
            (0xe0001, 0xe0001),
            (0xe0020, 0xe007f),
        ];
        let space = [
            (0x9, 0xd),
            (0x20, 0x20),
            (0x85, 0x85),
            (0xa0, 0xa0),
            (0x1680, 0x1680),
            (0x2000, 0x200a),
            (0x2028, 0x2029),
            (0x202f, 0x202f),
            (0x205f, 0x205f),
            (0x3000, 0x3000),
        ];
        let within = |n: u32, ranges: &[(u32, u32)]| ranges.iter().any(|&(a, b)| (a..=b).contains(&n));
        for n in 0..=0x11_0000 {
            let refused = !(0x21..=0x10_FFFF).contains(&n)
                || within(n, &[(0xd800, 0xdfff), (0x7f, 0x9f), (0xfdd0, 0xfdef)])
                || n & 0xfffe == 0xfffe
                || within(n, &format)
                || within(n, &space);
            assert_eq!(entity_num_ok(n), !refused, "U+{n:04X}");
        }
    }

    #[test]
    fn aria() {
        assert_eq!(
            aria_refs("<svg aria-label=\"a\tb\nc\r\"><t x=\"\t\">".into()),
            "<svg aria-label=\"a&#9;b&#10;c&#13;\"><t x=\"\t\">"
        );
        assert_eq!(aria_refs("<svg>\t".into()), "<svg>\t");
    }

    #[test]
    fn gates() {
        let run = |v: &str| gate(|f| f("이름", v, 7));
        assert_eq!(run("a"), Ok(()));
        assert_eq!(run("a\u{FFFE}").unwrap_err().line, 7);
    }
}
