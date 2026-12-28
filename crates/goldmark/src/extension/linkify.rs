//! 글에 그냥 적은 주소를 링크로 만든다.

use std::sync::LazyLock;

use regex::bytes::{Regex, RegexBuilder};

use crate::ast::{AutoLink, AutoLinkType, NodeData, NodeId, NodeKind};
use crate::parser::{Context, InlineParser};
use crate::text::{BlockReader, Reader, Segment};
use crate::util;
use crate::{Builder, Extender};

const WWW: &str = r##"^www\.[-a-zA-Z0-9@:%._\+~#=]{1,256}\.[a-z]+(?:[/#?][-a-zA-Z0-9@:%_\+.~#!?&/=\(\);,'">\^{}\[\]`]*)?"##;

const URL: &str = r##"^(?:http|https|ftp)://[-a-zA-Z0-9@:%._\+~#=]{1,256}\.[a-z]+(?::\d+)?(?:[/#?][-a-zA-Z0-9@:%_+.~#$!?&/=\(\);,'">\^{}\[\]`]*)?"##;

static DEFAULT: LazyLock<LinkifyParser> = LazyLock::new(|| LinkifyParser::from_patterns(URL, WWW).expect("정규식"));

/// 정규식은 줄에서 지금 자리부터의 글에 대고, 그 머리에서 맞은 것만 쓴다. `^` 로 시작하게 적는다.
///
/// Go 의 정규식 글을 옮길 때는 [`from_patterns`](Self::from_patterns) 로 만든다. [`Regex::new`] 는 유니코드 모드라
/// `\d` 가 `٣` 같은 숫자도 받아 원본과 달라진다.
#[derive(Clone)]
pub struct LinkifyParser {
    /// `http:`·`https:`·`ftp:` 로 시작하는 글에 댄다.
    pub url: Regex,
    /// `www.` 로 시작하는 글에 댄다.
    pub www: Regex,
}

impl Default for LinkifyParser {
    fn default() -> Self {
        DEFAULT.clone()
    }
}

impl LinkifyParser {
    /// 정규식 글로 만든다. 유니코드 모드를 꺼서 `\d`·`\w`·`\b` 가 Go 처럼 ASCII 만 본다.
    ///
    /// 글자 단위가 바이트이므로 `.` 이나 `[^…]` 는 여러 바이트 글자를 바이트마다 센다(Go 는 글자마다). `\s` 는 Go 와 달리 세로 탭도 받는다.
    /// `(?i)` 는 ASCII 만 접는다(Go 는 `k` 로 `K`(U+212A)를, `s` 로 `ſ` 를 받는다).
    pub fn from_patterns(url: &str, www: &str) -> Result<Self, regex::Error> {
        let compile = |p| RegexBuilder::new(p).unicode(false).build();
        Ok(Self { url: compile(url)?, www: compile(www)? })
    }
}

/// 전자우편 주소의 길이. 도메인에 점이 있어야 하고, 끝의 점은 뺀다.
fn email_length(line: &[u8]) -> Option<usize> {
    if line.first().is_some_and(|&c| util::is_punct(c)) {
        return None;
    }
    let mut n = util::find_email_index(line)?;
    let at = util::index_byte(line, b'@')?;
    if !line[at..n - 1].contains(&b'.') {
        return None;
    }
    if line[n - 1] == b'.' {
        n -= 1;
    }
    (!matches!(line.get(n), Some(b'-' | b'_'))).then_some(n)
}

/// 주소 끝의 문장부호를 뺀 길이.
fn trim_end(line: &[u8], n: usize) -> usize {
    let mut i = n - 1;
    while i > 0 && matches!(line[i], b'?' | b'!' | b'.' | b',' | b':' | b'*' | b'_' | b'~') {
        i -= 1;
    }
    i += 1;
    match line[i - 1] {
        // 짝이 없는 닫는 괄호
        b')' => {
            let count = |c: u8| line[..i].iter().filter(|&&x| x == c).count();
            i -= count(b')').saturating_sub(count(b'('));
        }
        // 엔티티로 보이는 끝
        b';' => {
            let name = line[..i - 1].iter().rev().take_while(|&&c| util::is_alpha_numeric(c)).count();
            let amp = (i - 1).checked_sub(name + 1);
            if name > 0
                && let Some(amp) = amp.filter(|&j| line[j] == b'&')
            {
                i = amp;
            }
        }
        _ => {}
    }
    i
}

impl InlineParser for LinkifyParser {
    fn name(&self) -> &'static str {
        "Linkify"
    }

    fn trigger(&self) -> &[u8] {
        // 공백은 줄 머리에서도 부른다
        b" *_~("
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        if cx.is_in_link_label() {
            return None;
        }
        let (line, segment) = block.peek_line();
        let line = line?;
        let before = usize::from(matches!(line[0], b' ' | b'*' | b'_' | b'~' | b'('));
        let line = &line[before..];

        let head = |re: &Regex| re.find(line).filter(|m| m.start() == 0).map(|m| m.end());
        let mut protocol = None;
        let mut link_type = AutoLinkType::Url;
        let mut n = None;
        if [&b"http:"[..], b"https:", b"ftp:"].iter().any(|p| line.starts_with(p)) {
            n = head(&self.url);
        }
        if n.is_none() && line.starts_with(b"www.") {
            n = head(&self.www);
            protocol = Some("http");
        }
        let n = match n {
            Some(n) => n,
            None => {
                link_type = AutoLinkType::Email;
                email_length(line)?
            }
        };
        if before != 0 {
            cx.tree.merge_or_append_text(parent, segment.with_stop(segment.start + 1));
        }
        let n = trim_end(line, n);
        block.advance((before + n) as isize);
        let start = segment.start + before as isize;
        let link = AutoLink { link_type, protocol, segment: Segment::new(start, start + n as isize) };
        Some(cx.tree.new_inline(NodeKind::AUTO_LINK, NodeData::AutoLink(Box::new(link))))
    }
}

/// 자동 링크 확장. 정규식을 바꾸려면 [`LinkifyParser`] 를 준다.
#[derive(Clone, Default)]
pub struct Linkify(pub LinkifyParser);

impl Extender for Linkify {
    fn extend(&self, b: &mut Builder) {
        b.parser.add_inline_parser(self.0.clone(), 999);
    }
}
