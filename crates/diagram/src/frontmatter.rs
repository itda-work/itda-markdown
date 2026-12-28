//! frontmatter(`--- … ---`)와 접근성 문장(accTitle·accDescr) 읽기.

use crate::yaml::{self, Kind};
use crate::{Error, MAX_LABEL, decode_label};

/// 원문 맨 앞의 frontmatter.
#[derive(Debug, PartialEq)]
pub enum Split {
    /// 첫 줄이 `---` 가 아니다.
    None,
    /// `---` 이 닫히지 않았다.
    Unclosed,
    /// 그 사이의 글과 본문이 시작하는 줄의 차례.
    Found(String, usize),
}

/// 줄들의 맨 앞이 `--- … ---` 이면 그 사이와 본문을 가른다.
pub fn split_frontmatter(lines: &[&str]) -> Split {
    if lines.first().is_none_or(|l| l.trim() != "---") {
        return Split::None;
    }
    match lines[1..].iter().position(|l| l.trim() == "---") {
        Some(i) => Split::Found(lines[1..=i].join("\n"), i + 2),
        None => Split::Unclosed,
    }
}

/// frontmatter 의 title 밖 최상위 키 하나. `line` 은 frontmatter 안의 줄(1부터).
#[derive(Clone, Debug, PartialEq)]
pub struct FmKey {
    pub key: String,
    pub line: usize,
}

/// 읽은 frontmatter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frontmatter {
    /// [`decode_label`] 을 지난 title. 길이 검사에만 쓴다.
    pub title: String,
    /// 글인 title 이 있었다.
    pub has_title: bool,
    /// YAML 이 읽은 title 그대로. 캡션은 이것을 [`crate::caption`] 으로 읽는다.
    pub raw: String,
    /// title 키의 줄(frontmatter 안, 1부터).
    pub title_line: usize,
    pub others: Vec<FmKey>,
}

/// frontmatter 를 YAML 로 읽는다. 오류의 줄은 frontmatter 안의 줄(1부터)이다.
pub fn parse_frontmatter(src: &str) -> Result<Frontmatter, Error> {
    let doc = yaml::parse(src).map_err(|e| Error::new(0, format!("frontmatter YAML 을 읽지 못함({e})")))?;
    let mut fm = Frontmatter::default();
    let Some(m) = doc.nodes.first() else { return Ok(fm) }; // 비었거나 주석만
    if m.kind != Kind::Mapping {
        return Err(Error::new(m.line, "frontmatter 가 키: 값 꼴(YAML 매핑)이 아님"));
    }
    for &[k, v] in m.children.as_chunks::<2>().0 {
        let (k, mut v) = (&doc.nodes[k], &doc.nodes[v]);
        if k.value != "title" {
            fm.others.push(FmKey { key: k.value.clone(), line: k.line });
            continue;
        }
        if v.kind == Kind::Alias {
            v = &doc.nodes[v.alias];
        }
        if v.kind != Kind::Scalar {
            return Err(Error::new(k.line, "frontmatter 의 title 이 글이 아님"));
        }
        if v.null {
            continue;
        }
        let t = decode_label(&v.value);
        if t.chars().count() > MAX_LABEL {
            return Err(Error::new(k.line, format!("라벨이 {MAX_LABEL} 자를 넘음")));
        }
        fm.title = t.replace('\n', " ");
        fm.has_title = true;
        fm.raw = v.value.clone();
        fm.title_line = k.line;
    }
    Ok(fm)
}

/// `accTitle: 글`·`accDescr { …` 꼴을 본다. 표시(`:` 나 `{`)와 그 뒤의 글이다.
pub fn acc_line<'a>(s: &'a str, kw: &str) -> Option<(char, &'a str)> {
    let r = s.strip_prefix(kw)?.trim_start_matches([' ', '\t']);
    let mark = r.chars().next().filter(|c| matches!(c, ':' | '{'))?;
    Some((mark, r[1..].trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits() {
        assert_eq!(split_frontmatter(&["a"]), Split::None);
        assert_eq!(split_frontmatter(&[]), Split::None);
        assert_eq!(split_frontmatter(&["--- ", "a"]), Split::Unclosed);
        assert_eq!(split_frontmatter(&["---", "---\r", "x"]), Split::Found(String::new(), 2));
        assert_eq!(split_frontmatter(&["---", "a", "b", "---"]), Split::Found("a\nb".into(), 4));
    }
}
