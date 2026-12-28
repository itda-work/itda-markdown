//! goldmark 의 자동 링크(linkify) 파서를 감싸 이차 시간을 막는다.
//!
//! linkify 는 공백·* · _ · ~ · ( 마다 불려 그 뒤를 이메일로 읽어 본다(`find_email_index`) — 이메일 앞부분에 쓰이는 글자의
//! 줄을 끝까지 읽고 @ 와 도메인을 찾는다. `a_b_c_…` 처럼 그 글자만으로 된 긴 줄에서는 _ 마다 같은 줄을 끝까지 다시 읽는다.
//!
//! 같은 줄 안의 뒤 자리에서 읽어도 이메일의 뒷부분(@·도메인)은 같으므로 결과가 같다. 그래서 줄 하나에서 이메일이 되지 않았으면
//! 그 줄의 [시작, 끝) 을 기억하고, 그 안의 뒤 자리에서 불리면 다시 읽지 않고 넘긴다. URL 접두사(http:·https:·ftp:·www.)로
//! 시작하는 자리는 URL 만 따로 본다 — 원래 파서에 넘기는 것과 같은 정규식으로 맞으면 원래 파서에 넘기고(링크가 된다),
//! 맞지 않으면 원래 파서도 이어서 이메일을 읽다 같은 자리에서 실패하므로 넘긴다. 결과는 원래 파서와 같아야 한다 — 아래 시험이
//! 무작위 글로 둘을 견준다(Go 의 `TestLinkifyGuardSame`).

use std::cell::Cell;

use goldmark::ast::NodeId;
use goldmark::extension::LinkifyParser;
use goldmark::parser::{Context, InlineParser};
use goldmark::text::{BlockReader, Reader};
use goldmark::util::is_punct;

use crate::gotext::index;

/// 정규식은 `LinkifyParser` 의 기본(goldmark extension/linkify.go 의 것)이다 — 덮개와 파서가 같은 정규식을 쓴다.
#[derive(Default)]
pub(crate) struct LinkifyGuard {
    inner: LinkifyParser,
    /// 이메일이 되지 않은 글자 줄(원문의 절대 위치)
    run: Cell<Option<(isize, isize)>>,
}

/// 맞는지만 보면 되므로 앞 300바이트만 본다: 맞으려면 접두사(8 이하)·도메인 글자 256 이하·"." 과 글자 하나가
/// 그 안에 있어야 하고, 뒤의 포트·경로는 선택이라 맞음 여부를 바꾸지 않는다.
const URL_PROBE: usize = 300;

impl LinkifyGuard {
    /// 원래 파서가 이 자리를 URL 링크로 읽는지다(정규식이 0 에서 맞음 — 둘 다 ^ 로 묶였다).
    fn url_at(&self, rest: &[u8]) -> bool {
        let probe = &rest[..rest.len().min(URL_PROBE)];
        if [&b"http:"[..], b"https:", b"ftp:"].iter().any(|p| rest.starts_with(p)) {
            return index(probe, "://").is_some_and(|k| dot_letter(&probe[k + 3..])) && self.inner.url.is_match(probe);
        }
        rest.starts_with(b"www.") && dot_letter(&probe[4..]) && self.inner.www.is_match(probe)
    }
}

/// 두 정규식이 맞기 위해 꼭 있어야 하는 것(도메인 글자 하나 뒤의 "." + 소문자)이 b 에 있는지다.
/// 정규식을 돌리기 전의 싼 거름 — 없으면 정규식도 맞지 않는다(www.1_ 반복에서 자리마다 정규식을 돌리지 않게).
fn dot_letter(b: &[u8]) -> bool {
    b.iter().skip(1).zip(b.iter().skip(2)).any(|(&a, &c)| a == b'.' && c.is_ascii_lowercase())
}

/// goldmark util 의 이메일 앞부분 글자 표와 같다: 영문·숫자와 !#$%&'*+-./=?^_`{|}~
fn email_local(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"!#$%&'*+-./=?^_`{|}~".contains(&c)
}

impl InlineParser for LinkifyGuard {
    fn name(&self) -> &'static str {
        "LinkifyGuard"
    }

    fn trigger(&self) -> &[u8] {
        self.inner.trigger()
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let (line, seg) = block.peek_line();
        let Some(line) = line.filter(|l| !l.is_empty()) else { return self.inner.parse(parent, block, cx) };
        let skip = usize::from(matches!(line[0], b' ' | b'*' | b'_' | b'~' | b'('));
        let (start, rest) = (seg.start + skip as isize, &line[skip..]);
        if self.run.get().is_some_and(|(from, stop)| start > from && start < stop) {
            // 이미 이메일이 되지 않은 줄의 뒤 자리 — URL 이 아니면 원래 파서도 None 이다(이메일 판정은 줄 끝이 같아 같다)
            return if self.url_at(rest) { self.inner.parse(parent, block, cx) } else { None };
        }
        let n = self.inner.parse(parent, block, cx);
        // 원래 파서가 이메일을 읽어 보고 실패한 때만 기억한다. 첫 글자가 문장부호이거나(-a_b@x.com 의 뒤 _ 에서는 이메일이 된다)
        // 링크 글 안이면 이메일을 읽지 않고 None 이라 같은 줄의 뒤 자리에 대해 아무것도 알 수 없다
        if n.is_none() && !cx.is_in_link_label() && rest.first().is_some_and(|&c| !is_punct(c)) {
            let i = rest.iter().take_while(|&&c| email_local(c)).count();
            if i > 0 {
                self.run.set(Some((start, start + i as isize)));
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use goldmark::extension::Linkify;
    use goldmark::{Builder, Extender, Markdown};
    use testkit::Rng;

    use super::*;

    struct Guarded;

    impl Extender for Guarded {
        fn extend(&self, b: &mut Builder) {
            b.parser.add_inline_parser(LinkifyGuard::default(), 999);
        }
    }

    /// 덮개를 씌운 파서의 결과가 원래 파서와 같다 — 이메일·URL·문장부호를 섞은 무작위 글 2만 개. 조각은 Go 의 `TestLinkifyGuardSame` 과
    /// 같고 난수는 다르다(씨는 고정). 덮개는 문서 하나에 쓰는 것이라 글마다 새로 만든다.
    #[test]
    fn same_as_unguarded() {
        #[rustfmt::skip]
        const ATOMS: &[&str] = &[
            "a", "b", "1", "_", "*", "~", "(", ")", "-", ".", "@", " ", "x.com", "example.org", "http://e.com/a", "www.e.com", "https:", "ftp://f.io",
            "!", "+", "%", "\n", "[", "](u)", "가", "www.", "www.1", "http://", "ftp:", "http://1", ".c", ":", "/", "#", "?", "=", "`", "\\", "\t", "|",
        ];
        let plain = Markdown::builder().with(&Linkify::default()).build();
        let same = |src: &str| {
            let want = plain.convert(src.as_bytes()).unwrap();
            let got = Markdown::builder().with(&Guarded).build().convert(src.as_bytes()).unwrap();
            assert_eq!(String::from_utf8_lossy(&got), String::from_utf8_lossy(&want), "{src:?}");
            want.windows(3).any(|w| w == b"<a ")
        };
        let mut rng = Rng(116);
        let mut links = 0;
        for _ in 0..20_000 {
            let n = 1 + rng.below(24);
            links += usize::from(same(&rng.join(ATOMS, n)));
        }
        assert!(links > 2000, "링크가 있는 글이 {links}개뿐");
        // 긴 줄 뒤의 이메일, 문장부호로 시작하는 줄 안의 이메일, URL. 렌더도 같은 링크를 낸다
        for (src, href) in [
            ("a_b_c_d_x@example.com 끝", "mailto:"),
            ("_-a_b@x.com", "mailto:"),
            ("a_b_c www.e.com/x", "http"),
            ("a_b_http://e.com", "http"),
            ("(a_b@c.org)", "mailto:"),
            ("~~a_b@c.org~~", "mailto:"),
        ] {
            assert!(same(src), "{src:?}");
            let html = String::from_utf8(crate::render(src.as_bytes(), &Default::default()).unwrap().html).unwrap();
            let want = String::from_utf8(plain.convert(src.as_bytes()).unwrap()).unwrap();
            for kind in ["mailto:", "http"] {
                let has = |html: &str| html.contains(&format!("href=\"{kind}"));
                assert_eq!((has(&html), has(&want)), (kind == href, kind == href), "{src:?} {kind}");
            }
        }
    }
}
