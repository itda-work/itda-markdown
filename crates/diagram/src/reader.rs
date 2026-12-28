//! 그림 종류의 읽기가 함께 쓰는 부분 — 원문 상한, frontmatter, 줄마다 하는 검사, 줄 번호가 있는 오류·경고, 제목과 접근성 글.

use std::borrow::Cow;
use std::collections::HashSet;

use regex::Regex;

use crate::unicode::to_valid;
use crate::{
    AccBlock, Diagram, Error, Issue, MAX_SOURCE, Split, TextFn, acc_set, acc_value, caption, clip, directive_problem,
    encode_entities, has_marker, label, odd_space, parse_frontmatter, split_frontmatter,
};

/// 줄 안의 빈칸.
pub(crate) const BLANK: [char; 2] = [' ', '\t'];

/// 원문에서 읽은 글과 그 글이 나온 줄.
#[derive(Debug, Default)]
pub(crate) struct Text {
    pub text: String,
    pub line: usize,
}

/// 어느 종류나 갖는 글.
#[derive(Debug, Default)]
pub(crate) struct Head {
    /// frontmatter 의 title — 그림 캡션.
    pub caption: Text,
    /// title 줄 — 그림 안 위쪽 제목.
    pub title: Text,
    /// 그림의 접근성 이름.
    pub acc_title: Text,
    /// 그림 설명.
    pub acc_descr: Text,
}

impl Head {
    /// 출력 관문에 글을 넘긴다.
    pub fn each_text(&self, f: &mut TextFn) -> Result<(), Error> {
        f("frontmatter title", &self.caption.text, self.caption.line)?;
        f("제목", &self.title.text, self.title.line)?;
        f("accTitle", &self.acc_title.text, self.acc_title.line)?;
        f("accDescr", &self.acc_descr.text, self.acc_descr.line)
    }

    /// 그림의 접근성 이름 — accTitle, 캡션, 제목, 종류 이름의 차례로 있는 것.
    pub fn label<'a>(&'a self, kind: &'a str) -> &'a str {
        [&self.acc_title, &self.caption, &self.title].into_iter().map(|t| &*t.text).find(|t| !t.is_empty()).unwrap_or(kind)
    }

    pub fn finish(self, svg: String, issues: Vec<Issue>) -> Diagram {
        Diagram { svg, caption: self.caption.text, descr: self.acc_descr.text, issues }
    }
}

/// 원문의 크기를 보고 UTF-8 로 읽는다.
pub(crate) fn source(src: &[u8]) -> Result<Cow<'_, str>, Error> {
    if src.len() > MAX_SOURCE {
        return Err(Error::new(0, format!("그림 원문이 {}KB 를 넘음", MAX_SOURCE >> 10)));
    }
    Ok(to_valid(src))
}

/// 줄 끝의 CR 하나를 뺀다.
pub(crate) fn chop_cr(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

/// 첫 낱말과 나머지(빈칸부터).
pub(crate) fn split_word(s: &str) -> (&str, &str) {
    s.split_at(s.find(BLANK).unwrap_or(s.len()))
}

/// 식을 `hay` 에 맞추고 앞의 묶음 `N` 개를 같은 자리의 `t` 에서 자른다(두 글은 길이가 같다).
fn slices<'a, const N: usize>(re: &Regex, hay: &str, t: &'a str) -> Option<[Option<&'a str>; N]> {
    let m = re.captures(hay)?;
    Some(std::array::from_fn(|i| m.get(i + 1).map(|g| &t[g.range()])))
}

/// 식에 맞으면 앞의 묶음 `N` 개. 맞지 않은 묶음은 `None` 이다.
pub(crate) fn groups<'a, const N: usize>(re: &Regex, t: &'a str) -> Option<[Option<&'a str>; N]> {
    slices(re, t, t)
}

/// 한 줄 — 앞뒤 공백을 지운 원래 글과, 길이가 같은 ASCII 소문자 글. 지시자는 소문자 글에 맞추고 값은 원래 글에서 자른다.
pub(crate) struct Line<'a> {
    pub t: &'a str,
    pub low: String,
}

impl<'a> Line<'a> {
    pub fn new(t: &'a str) -> Line<'a> {
        Line { t, low: t.to_ascii_lowercase() }
    }

    pub fn groups<const N: usize>(&self, re: &Regex) -> Option<[Option<&'a str>; N]> {
        slices(re, &self.low, self.t)
    }

    /// [`Line::groups`] 와 같고, 맞지 않은 묶음은 빈 글이다.
    pub fn get<const N: usize>(&self, re: &Regex) -> Option<[&'a str; N]> {
        Some(self.groups(re)?.map(Option::unwrap_or_default))
    }
}

#[derive(Default)]
pub(crate) struct Reader {
    /// 지금 읽는 줄(1부터).
    pub line: usize,
    pub issues: Vec<Issue>,
    pub head: Head,
    /// `accDescr { … }` 를 연 줄.
    acc_open: Option<usize>,
    acc: AccBlock,
    /// 한 번만 알릴 경고.
    said: HashSet<String>,
}

impl Reader {
    /// 지금 줄의 오류.
    pub fn fail<T>(&self, msg: impl Into<String>) -> Result<T, Error> {
        Err(Error::new(self.line, msg))
    }

    /// 까닭 글을 지금 줄의 오류로.
    pub fn at<T>(&self, r: Result<T, String>) -> Result<T, Error> {
        r.or_else(|m| self.fail(m))
    }

    /// 지금 줄의 경고. `key` 마다 한 번만 알린다.
    pub fn note(&mut self, key: &str, msg: impl Into<String>) {
        if self.said.insert(key.to_owned()) {
            self.issues.push(Issue { line: self.line, msg: msg.into() });
        }
    }

    pub fn note_init(&mut self) {
        self.note("init", "설정 지시(%%{…}%%)는 쓰지 않음 — 색·글꼴은 테마가 정한다");
    }

    /// frontmatter 를 읽고 본문이 시작하는 줄의 차례를 돌려준다. 글인 title 은 캡션이고 나머지 키는 쓰지 않는다(키마다 경고).
    pub fn frontmatter(&mut self, lines: &[&str]) -> Result<usize, Error> {
        let (src, body) = match split_frontmatter(lines) {
            Split::None => return Ok(0),
            Split::Unclosed => return Err(Error::new(1, "frontmatter(---)가 닫히지 않음")),
            Split::Found(src, body) => (src, body),
        };
        let fm = parse_frontmatter(&src).map_err(|e| Error::new(e.line + 1, e.msg))?;
        for k in &fm.others {
            self.line = k.line + 1;
            let msg = format!("frontmatter 의 설정({})은 쓰지 않음 — 색·글꼴은 테마가 정한다", clip(&k.key));
            self.note(&format!("fm:{}", k.key), msg);
        }
        if fm.has_title {
            self.line = fm.title_line + 1;
            self.head.caption = Text { text: self.at(caption(&fm.raw))?, line: self.line };
        }
        Ok(body)
    }

    /// 줄 안에 CR·FF·VT 가 있으면 오류다.
    pub fn no_control(&self, line: &str) -> Result<(), Error> {
        if chop_cr(line).contains(['\r', '\x0c', '\x0b']) {
            return self.fail("줄 안에 CR·FF·VT 글자가 있음 — 이 판은 그 줄을 그리지 않는다");
        }
        Ok(())
    }

    /// 원본의 전처리·lexer 와 뜻이 갈리는 글자가 있는 줄은 줄째 그리지 않는다. `inside` 는 여러 줄에 걸친 블록 안인지다.
    pub fn no_odd(&self, line: &str, inside: bool) -> Result<(), Error> {
        if let Some(r) = odd_space(line) {
            return self.fail(format!(
                "ASCII 밖 공백·서식 문자(U+{:04X})가 있음 — 이 판은 그 줄을 그리지 않는다(일반 빈칸으로 바꿔 쓴다)",
                r as u32
            ));
        }
        // 라벨의 표식이 모두 이 판이 만든 것이게 한다
        if has_marker(line) {
            return self.fail(
                "본문 줄에 Mermaid 내부 표식 문자(ﬂ°·¶ß)가 있음 — 이 판은 그 줄을 그리지 않는다(엔티티 표기 #…; 는 그대로 쓸 수 있다)",
            );
        }
        match directive_problem(line.trim(), inside) {
            "" => Ok(()),
            msg => self.fail(msg),
        }
    }

    /// 주석 줄(`%%`)인지 — sequence·gantt·timeline 의 규칙.
    pub fn comment(&mut self, line: &str) -> Result<bool, Error> {
        let t = line.trim();
        if t.starts_with("%%{") {
            self.note_init();
        } else if self.in_acc() && chop_cr(line).trim_start_matches(BLANK) == "%%" {
            return self.fail(
                "accDescr 블록 안의 글 없는 %% 줄 — 원본은 설명 글로 넣는 줄이라 이 판은 그리지 않는다(%% 뒤에 글을 둔다)",
            );
        }
        Ok(t.starts_with("%%"))
    }

    /// 라벨 글(엔티티는 부르는 쪽이 표식으로 지켜 둔 것).
    pub fn label(&self, s: &str) -> Result<String, Error> {
        self.at(label(s, "라벨", true))
    }

    /// 지금 줄에서 나온 글.
    pub fn text(&self, text: String) -> Text {
        Text { text, line: self.line }
    }

    // ---- 접근성 글. 선언이 여럿이면 마지막이 이긴다

    /// `accTitle: 글`.
    pub fn acc_title(&mut self, v: &str) -> Result<(), Error> {
        self.head.acc_title = self.text(self.at(acc_value(v, "accTitle"))?);
        Ok(())
    }

    /// `accDescr: 글`.
    pub fn acc_descr(&mut self, v: &str) -> Result<(), Error> {
        self.head.acc_descr = self.text(self.at(acc_value(v, "accDescr"))?);
        Ok(())
    }

    /// `accDescr {` 를 연다. `rest` 는 `{` 뒤의 글(줄 끝 빈칸까지)이다.
    pub fn acc_start(&mut self, rest: &str) -> Result<(), Error> {
        self.acc.reset();
        self.acc_open = Some(self.line);
        self.acc_body(rest)
    }

    /// `accDescr {` 를 연 줄 — `{` 뒤를 원래 줄에서 자른다.
    pub fn acc_block(&mut self, line: &str) -> Result<(), Error> {
        let raw = encode_entities(chop_cr(line));
        self.acc_start(raw.split_once('{').map_or("", |(_, rest)| rest))
    }

    pub fn in_acc(&self) -> bool {
        self.acc_open.is_some()
    }

    /// `accDescr { … }` 의 한 줄. 빈 블록은 앞 설명을 그대로 둔다.
    pub fn acc_body(&mut self, t: &str) -> Result<(), Error> {
        let added = self.acc.add(t);
        let Some(v) = self.at(added)? else { return Ok(()) };
        self.acc_open = None;
        if !v.is_empty() {
            self.head.acc_descr = self.text(self.at(acc_set(&v, "accDescr"))?);
        }
        Ok(())
    }

    /// 원문이 끝났을 때 — 블록이 열려 있으면 오류다.
    pub fn acc_end(&self) -> Result<(), Error> {
        match self.acc_open {
            Some(line) => Err(Error::new(line, "accDescr { 가 닫히지 않음")),
            None => Ok(()),
        }
    }
}

/// 원문이 끝났는데 머리 줄이 없었으면 오류다.
pub(crate) fn need_header(seen: bool) -> Result<(), Error> {
    if seen { Ok(()) } else { Err(Error::new(0, "mermaid 그림이 비어 있음")) }
}
