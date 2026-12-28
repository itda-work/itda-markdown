//! Temml 에 넘기기 전의 검사(Go 판 `check.go`).

use std::borrow::Cow;

use crate::{Code, Error, MAX_DEPTH};

/// 막는 명령과 까닭. Temml 이 알지만 문서에 모양을 적는 것이다. 여기 없는 것이 결과에 모양을 남기면 `sanitize` 가 거부한다.
const BLOCKED: &[(&str, &[&str])] = &[
    (
        "색은 테마가 정한다",
        &[r"\color", r"\textcolor", r"\colorbox", r"\fcolorbox", r"\definecolor", r"\mathcolor", r"\pagecolor", r"\bgcolor"],
    ),
    (
        "글자 크기는 테마가 정한다",
        &[
            r"\tiny",
            r"\scriptsize",
            r"\footnotesize",
            r"\small",
            r"\normalsize",
            r"\large",
            r"\Large",
            r"\LARGE",
            r"\huge",
            r"\Huge",
            r"\fontsize",
            r"\selectfont",
        ],
    ),
    (
        "HTML·주소는 수식에 넣지 않는다",
        &[
            r"\href",
            r"\url",
            r"\includegraphics",
            r"\htmlClass",
            r"\htmlId",
            r"\htmlStyle",
            r"\htmlData",
            r"\class",
            r"\cssId",
            r"\style",
            r"\bbox",
        ],
    ),
    (
        "배치를 직접 정하는 명령은 쓰지 않는다",
        &[
            r"\rule",
            r"\raisebox",
            r"\llap",
            r"\rlap",
            r"\clap",
            r"\mathllap",
            r"\mathrlap",
            r"\mathclap",
            r"\hbox",
            r"\vbox",
            r"\vcenter",
        ],
    ),
    ("식 번호는 붙이지 않는다", &[r"\tag", r"\label", r"\ref", r"\eqref", r"\nonumber", r"\notag"]),
    (
        "매크로 이름을 만드는 명령은 쓰지 않는다",
        &[r"\csname", r"\endcsname", r"\expandafter", r"\string", r"\noexpand", r"\futurelet"],
    ),
];

/// 번호를 붙이는 AMS 환경. 별표 판으로 바꿔 번호 없이 그린다.
const NUMBERED_ENV: &[&str] = &["equation", "align", "gather", "alignat", "multline", "flalign"];

/// 넘길 TeX(번호 환경을 별표 판으로 바꾼 것)를 돌려준다. 길이 상한은 `render` 가 먼저 본다.
pub(crate) fn check(tex: &str) -> Result<Cow<'_, str>, Error> {
    if tex.trim().is_empty() {
        return Err(Error::new(Code::Syntax, "빈 수식"));
    }
    let b = tex.as_bytes();
    let mut out = String::new();
    let mut from = 0; // out 에 아직 적지 않은 원문의 시작
    let (mut depth, mut max_depth) = (0i64, 0i64);
    let mut push = |depth: &mut i64| {
        *depth += 1;
        max_depth = max_depth.max(*depth);
    };
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' => push(&mut depth),
            b'}' => depth -= 1,
            b'%' => {
                // 주석은 줄 끝까지다. 그 안의 명령은 Temml 도 읽지 않는다
                i += b[i..].iter().position(|&c| c == b'\n').unwrap_or(b.len() - i);
                continue;
            }
            b'\\' => {
                let n = control_word(&b[i..]);
                if n == 0 {
                    i += 2; // \ 하나 뒤의 글자(\{ \$ \\ 등)는 명령 이름이 아니다
                    continue;
                }
                let name = &tex[i..i + n];
                if let Some((why, _)) = BLOCKED.iter().find(|(_, names)| names.contains(&name)) {
                    return Err(Error::on(Code::Blocked, format!("쓰지 않는 명령 {name} — {why}"), name));
                }
                match name {
                    r"\left" | r"\begin" => push(&mut depth),
                    r"\right" | r"\end" => depth -= 1,
                    _ => {}
                }
                if name == r"\begin" || name == r"\end" {
                    let (env, m) = env_name(&tex[i + n..]);
                    if env == "CD" {
                        // Temml 이 style 로 배치하는 환경이다
                        let msg = "쓰지 않는 환경 CD — 가환 도표(CD)는 지원하지 않는다";
                        return Err(Error::on(Code::Blocked, msg, env));
                    }
                    if NUMBERED_ENV.contains(&env) {
                        out.push_str(&tex[from..i + n]);
                        out.extend(["{", env, "*}"]);
                        i += n + m;
                        from = i;
                        continue;
                    }
                }
                i += n;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    if max_depth > MAX_DEPTH {
        return Err(Error::new(Code::Limit, format!("수식의 중첩이 {MAX_DEPTH} 단계를 넘음")));
    }
    if from == 0 {
        return Ok(Cow::Borrowed(tex));
    }
    out.push_str(&tex[from..]);
    Ok(Cow::Owned(out))
}

/// `s` 가 `\글자…` 로 시작하면 그 바이트 수(TeX 의 control word — 이름은 ASCII 글자뿐), 아니면 0.
fn control_word(s: &[u8]) -> usize {
    match s[1..].iter().take_while(|c| c.is_ascii_alphabetic()).count() {
        0 => 0,
        n => n + 1,
    }
}

/// `\begin` 뒤의 `{이름}` 과 거기까지의 바이트 수(앞 공백 허용). 없으면 빈 글과 0.
fn env_name(s: &str) -> (&str, usize) {
    let rest = s.trim_start_matches([' ', '\t', '\n']);
    let lead = s.len() - rest.len();
    if !rest.starts_with('{') {
        return ("", 0);
    }
    match rest.find('}') {
        Some(end) => (rest[1..end].trim(), lead + end + 1),
        None => ("", 0),
    }
}
