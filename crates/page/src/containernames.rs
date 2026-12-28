//! 아는 `:::` 컨테이너 이름. 문법의 이름, 문서 기본 모양(web/base.css), 테마 묶음의 모든 테마 CSS 가 선택자로 쓰는 class 를 합친 것이다. 문서가
//! 고른 테마의 것만 보지 않는다 — 테마를 바꿔 볼 때마다 경고가 달라지지 않게. 검사는 mdoc 이 한다(`mdoc::containernames`).

use std::collections::HashSet;
use std::sync::LazyLock;

use mdoc::gotext::{runes, to_string, trim_space};
use regex::bytes::Regex;

use crate::theme::{Themes, meta_key_char};
use crate::themecss::re;

impl Themes {
    /// 이 묶음에서 아는 이름이다(문법의 이름이 앞). 호스트 앱이 그리는 테마 묶음과 다른 묶음의 이름으로 검사할 때
    /// `mdoc::Options::container_names` 로 넘긴다. 묶음마다 처음 부를 때 한 번만 뽑는다.
    pub fn container_names(&self) -> &[String] {
        self.names.get_or_init(|| {
            let grammar = mdoc::CONTAINER_NAMES.iter().map(|n| (*n).to_owned());
            let themes = self.order.iter().flat_map(|n| css_class_names(&self.by_name[n].css));
            let mut seen = HashSet::new();
            grammar.chain(BASE_CLASS_NAMES.iter().cloned()).chain(themes).filter(|n| seen.insert(n.clone())).collect()
        })
    }
}

/// base.css 의 class 이름이다 — 바이너리에 든 파일이라 테마 묶음을 다시 읽어도 다시 뽑지 않는다.
static BASE_CLASS_NAMES: LazyLock<Vec<String>> = LazyLock::new(|| css_class_names(web::BASE_CSS));

/// 점이 class 가 아닌 자리: 주석·글자열·따옴표 없는 url(…). 왼쪽부터 먼저 만난 것이 이긴다(글자열 안의 `/*` 는 글자다).
static CSS_OPAQUE: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?is-u)/\*.*?(?:\*/|\z)|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|url\([^)"']*\)"#));

/// css 의 규칙이 선택자로 쓰는 class 이름이다(나온 차례, 겹칠 수 있다). 이스케이프(`\`)를 쓴 이름은 뺀다 — `:::` 이름에 쓸 수 없는 글자가 든
/// 것이다.
pub(crate) fn css_class_names(css: &[u8]) -> Vec<String> {
    let css = CSS_OPAQUE.replace_all(css, &b" "[..]);
    let mut out = Vec::new();
    // 규칙의 머리: { 바로 앞, 그 앞의 { } ; 다음부터. 선언(값에 0.5em 이 있다)은 ; 나 } 로 끝나 걸리지 않는다. 안쪽 규칙(@media·CSS 중첩)도 걸린다
    for pre in css.split_inclusive(|c| matches!(c, b'{' | b'}' | b';')) {
        // @media 등의 조건은 건너뛴다 — 안의 규칙은 따로 걸린다
        if !pre.ends_with(b"{") || trim_space(pre).starts_with(b"@") {
            continue;
        }
        let mut rest = pre;
        while let Some(dot) = rest.iter().position(|&c| c == b'.') {
            rest = &rest[dot + 1..];
            let (name, after) = rest.split_at(class_len(rest));
            rest = after;
            // 12.5% { (@keyframes) 는 class 가 아니다
            if !name.is_empty() && !name.contains(&b'\\') && !name[0].is_ascii_digit() {
                out.push(to_string(name));
            }
        }
    }
    out
}

/// 맨 앞의 class 이름의 길이 — 글자·숫자·`_`·`-` 와 이스케이프(`\` 와 줄바꿈 아닌 글자 하나).
fn class_len(s: &[u8]) -> usize {
    let mut escaped = false;
    for (i, c, _) in runes(s) {
        if escaped {
            if c == '\n' {
                return i - 1;
            }
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if !meta_key_char(c) {
            return i;
        }
    }
    s.len() - usize::from(escaped)
}
