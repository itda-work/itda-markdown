//! `itda-markdown` 은 Itda Markdown 문서를 HTML 로 그리고(render), 경고를 보고(check), 문법 안내(syntax)와 테마 목록(themes)을 보이는 명령이다.
//!
//! ```text
//! itda-markdown render [-theme NAME] [-themes DIR] [-page] FILE
//! itda-markdown check [-themes DIR] FILE...
//! itda-markdown syntax [TOPIC]
//! itda-markdown themes [-themes DIR]
//! ```
//!
//! Go 판 `cmd/itda-markdown` 을 옮긴 것이다. 인자·파일 이름·글은 UTF-8 이 아닐 수 있어 바이트로 다룬다.

mod flag;
mod stdio;

use std::fs::File;
use std::io::Read;
use std::process::ExitCode;

use gostd::html::escape;
use mdoc::gotext::{fields, quote, to_string};
use mdoc::{Options, css_length, render};
use page::{
    MAX_CHECK_BYTES, Theme, Themes, View, abs, check, find_folder_metas, load_check_themes, os_path, path_error, render_view,
};

use crate::flag::{FlagSet, Value};
use crate::stdio::{stderr, stdout};

/// 읽을 문서의 상한이다([`MAX_CHECK_BYTES`] 와 같은 4MB).
const MAX_FILE_BYTES: usize = MAX_CHECK_BYTES;

const USAGE: &str = "itda-markdown — Itda Markdown 마크다운 문서를 그리고 검사한다.

쓰는 법:
  itda-markdown render [-theme NAME] [-themes DIR] [-page] FILE   HTML 을 stdout 에(-page 면 표지·차례·테마 CSS 까지 든 단일 HTML)
  itda-markdown check [-themes DIR] FILE...                       경고를 \"파일:줄: 코드 [심각도] 메시지\" 로, 하나라도 있으면 종료 코드 1
  itda-markdown syntax [TOPIC]                                    문법 안내 주제 목록, 또는 한 주제의 글(all 이면 모두)
  itda-markdown themes [-themes DIR]                              내장·사용자 테마 목록(쓸 수 없는 테마는 까닭과 함께)
";

/// 끝까지 가지 않은 까닭.
pub enum Stop {
    /// check 가 경고를 하나라도 찾았다(종료 코드 1, 따로 알리지 않는다).
    Warnings,
    /// 하위 명령의 `-h` — 쓰는 법을 이미 보였다(종료 코드 0).
    Help,
    /// 오류의 문구(종료 코드 2).
    Fail(Vec<u8>),
}

impl<T: Into<Vec<u8>>> From<T> for Stop {
    fn from(why: T) -> Self {
        Stop::Fail(why.into())
    }
}

fn main() -> ExitCode {
    let args: Vec<Vec<u8>> = std::env::args_os().skip(1).map(|a| a.into_encoded_bytes()).collect();
    match run(&args) {
        Ok(()) | Err(Stop::Help) => ExitCode::SUCCESS,
        Err(Stop::Warnings) => ExitCode::from(1),
        Err(Stop::Fail(why)) => {
            stderr(&[b"itda-markdown: ", &why[..], b"\n"].concat());
            ExitCode::from(2)
        }
    }
}

fn run(args: &[Vec<u8>]) -> Result<(), Stop> {
    let Some((name, rest)) = args.split_first() else {
        stderr(USAGE.as_bytes());
        return Err("하위 명령이 없음".into());
    };
    match &name[..] {
        b"-h" | b"-help" | b"--help" | b"help" => {
            _ = stdout(USAGE.as_bytes());
            Ok(())
        }
        b"render" => cmd_render(rest),
        b"check" => cmd_check(rest),
        b"syntax" => cmd_syntax(rest),
        b"themes" => cmd_themes(rest),
        _ => {
            stderr(USAGE.as_bytes());
            Err(format!("모르는 하위 명령 {}", quote(name)).into())
        }
    }
}

fn read_doc(p: &[u8]) -> Result<Vec<u8>, Stop> {
    let f = File::open(os_path(p)).map_err(|e| path_error("open", p, &e))?;
    let mut b = Vec::new();
    f.take(MAX_FILE_BYTES as u64 + 1).read_to_end(&mut b).map_err(|e| path_error("read", p, &e))?;
    if b.len() > MAX_FILE_BYTES {
        return Err([p, format!(": 문서가 너무 큼(상한 {} MB)", MAX_FILE_BYTES >> 20).as_bytes()].concat().into());
    }
    Ok(b)
}

fn cmd_render(args: &[Vec<u8>]) -> Result<(), Stop> {
    let text = || Value::Text(Vec::new());
    let mut fs = FlagSet::new(
        "render",
        "문서를 HTML 로 그린다(기본은 본문 조각, -page 면 단일 HTML 문서)",
        vec![
            (
                "page",
                Value::Bool(false),
                "표지·차례를 조립하고 base.css·테마 CSS 를 넣은 단일 HTML 로 낸다(JS 없음 — 쪽 나눔은 뷰어 몫)",
            ),
            ("theme", text(), "-page 에서 쓸 테마(비면 문서의 theme:, 그다음 classic)"),
            ("themes", text(), "함께 읽을 사용자 테마 폴더(-page 가 아니면 그 테마의 ::: 이름만 쓴다)"),
        ],
    );
    let [file] = fs.parse(args)? else {
        fs.usage();
        return Err("render 는 파일 하나를 받는다".into());
    };
    let src = read_doc(file)?;
    let path = abs(&os_path(file))?;
    let ts = load_check_themes(&os_path(fs.text("themes")))?;
    let theme = fs.text("theme");
    if !fs.is_set("page") {
        if !theme.is_empty() {
            stderr("itda-markdown: 조각 출력은 테마를 쓰지 않는다 — -page 와 함께 쓴다\n".as_bytes());
        }
        // 폴더 기본값(_metadata.yml)과 아는 ::: 이름은 -page·check 와 같다 — 테마의 .speakers 상자가 조각에서만 닫히지 않는다
        let opts = Options {
            folder_meta: find_folder_metas(&path),
            container_names: Some(ts.container_names().to_vec()),
            ..Options::default()
        };
        let r = render(&src, &opts).map_err(|e| e.to_string())?;
        return Ok(stdout(&r.html)?);
    }
    // 테마 이름은 늘 UTF-8 이라 아닌 이름은 모르는 테마다
    let Some(theme) = std::str::from_utf8(theme).ok().filter(|t| t.is_empty() || ts.get(t).is_some()) else {
        return Err(unknown_theme(theme, &ts));
    };
    let v = render_view(&src, &path, "", &ts, theme, false);
    if !v.error.is_empty() {
        return Err(v.error.into());
    }
    Ok(stdout(&page_html(&v, ts.get(&v.theme)))?)
}

fn unknown_theme(name: &[u8], ts: &Themes) -> Stop {
    let names: Vec<Vec<u8>> = ts.list().into_iter().filter(|i| i.error.is_empty()).map(|i| i.name).collect();
    [format!("모르는 테마 {} — 쓸 수 있는 테마: ", quote(name)).into_bytes(), names.join(&b", "[..])].concat().into()
}

/// 너비(data-w)와 그림 여백(data-fig-box)을 style 로도 단다. 단일 HTML 에는 이것을 거는 pager.js 가 없다. 사용자가 적은 `{w=…}`·`{fig-box=…}` 도
/// 같은 속성으로 나오므로 pager.js 처럼 꼴이 맞는 값만 쓴다. 렌더 결과의 글과 속성 값에는 날 `<`·`>`·`"` 가 없다.
fn inline_styles(html: &[u8]) -> Vec<u8> {
    let find = |s: &[u8], what: &[u8]| s.windows(what.len()).position(|w| w == what);
    let value = |tag: &[u8], name: &str| {
        let from = find(tag, format!(" {name}=\"").as_bytes())? + name.len() + 3;
        let len = find(&tag[from..], b"\"")?;
        String::from_utf8(tag[from..from + len].to_vec()).ok()
    };
    let fig_var = |d: &str| {
        let (name, v) = d.split_once(':')?;
        let side = name.strip_prefix("--fig-")?;
        let known = matches!(side.as_bytes(), [b'm' | b'p', b't' | b'r' | b'b' | b'l']);
        Some(format!("{name}:{}", css_length(v.as_bytes()).filter(|v| known && !v.ends_with('%'))?))
    };
    let mut out = Vec::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = find(rest, b"<") {
        let Some(len) = find(&rest[start..], b">") else { break };
        let tag = &rest[start..start + len];
        out.extend_from_slice(&rest[..start + len]);
        let width = value(tag, "data-w").and_then(|w| css_length(w.as_bytes())).map(|w| format!("width:{w}"));
        let fig = value(tag, "data-fig-box").unwrap_or_default();
        let style: Vec<String> = width.into_iter().chain(fig.split(';').filter_map(fig_var)).collect();
        if !style.is_empty() {
            out.extend_from_slice(format!(" style=\"{}\"", style.join(";")).as_bytes());
        }
        rest = &rest[start + len..];
    }
    out.extend_from_slice(rest);
    out
}

/// [`View`] 를 단일 HTML 로 감싼다. 테마 CSS 는 @scope (.page) 로 갇히므로 본문을 .page 상자 안에 둔다.
fn page_html(v: &View, t: Option<&std::sync::Arc<Theme>>) -> Vec<u8> {
    let lang = if v.lang.is_empty() { "ko" } else { &v.lang };
    let mut body = format!("paper-{}", v.paper).into_bytes();
    for c in fields(v.list_style.as_bytes()) {
        body.extend([b" list-", c].concat());
    }
    let mut b = Vec::new();
    let mut put = |s: &[u8]| b.extend_from_slice(s);
    put(b"<!doctype html>\n<html lang=\"");
    put(&escape(lang));
    put(b"\">\n<head>\n<meta charset=\"utf-8\">\n<title>");
    put(&escape(&v.title));
    put(b"</title>\n<style>\n");
    put(web::BASE_CSS);
    put(b"\n</style>\n");
    if let Some(t) = t {
        put(b"<style>\n");
        put(&t.style_sheet(page::CssMode::default()));
        put(b"\n</style>\n");
    }
    put(b"</head>\n<body class=\"");
    put(&escape(body));
    put(b"\">\n<div class=\"page\"><div class=\"page-body\">\n");
    put(&inline_styles(&v.html));
    put(b"\n</div></div>\n</body>\n</html>\n");
    b
}

fn cmd_check(args: &[Vec<u8>]) -> Result<(), Stop> {
    let mut fs = FlagSet::new(
        "check",
        "문서의 경고를 \"파일:줄: 코드 [심각도] 메시지\" 로 보인다(심각도는 error·warning·info, 경고가 있으면 종료 코드 1)",
        vec![("themes", Value::Text(Vec::new()), "함께 읽을 사용자 테마 폴더")],
    );
    let files = fs.parse(args)?;
    if files.is_empty() {
        fs.usage();
        return Err("check 는 파일을 하나 이상 받는다".into());
    }
    let ts = load_check_themes(&os_path(fs.text("themes")))?;
    let mut warned = false;
    for p in files {
        let src = read_doc(p)?;
        let path = abs(&os_path(p))?;
        let res = check(&src, &path, Some(&ts)).map_err(|e| [&p[..], b": ", &e].concat())?;
        for w in res.warnings {
            warned = true;
            let at = format!(":{}: {} [{}] ", w.line, w.code, w.severity);
            _ = stdout(&[&p[..], at.as_bytes(), &w.message, b"\n"].concat());
        }
    }
    if warned { Err(Stop::Warnings) } else { Ok(()) }
}

fn cmd_syntax(args: &[Vec<u8>]) -> Result<(), Stop> {
    let mut fs = FlagSet::new("syntax", "문법 안내 — 주제 이름이 없으면 주제 목록", Vec::new());
    match fs.parse(args)? {
        [] => {
            for t in mdsyntax::TOPICS.iter().chain([&mdsyntax::TOPIC_ALL]) {
                _ = stdout(format!("{t}\n").as_bytes());
            }
            Ok(())
        }
        // Go 의 ToLower 는 깨진 바이트마다 U+FFFD 를 둔다
        [topic] => Ok(stdout(mdsyntax::topic(&to_string(topic))?.as_bytes())?),
        _ => {
            fs.usage();
            Err("syntax 는 주제를 하나까지 받는다".into())
        }
    }
}

fn cmd_themes(args: &[Vec<u8>]) -> Result<(), Stop> {
    let mut fs =
        FlagSet::new("themes", "내장·사용자 테마 목록", vec![("themes", Value::Text(Vec::new()), "함께 읽을 사용자 테마 폴더")]);
    if !fs.parse(args)?.is_empty() {
        fs.usage();
        return Err("themes 는 인자를 받지 않는다".into());
    }
    let ts = load_check_themes(&os_path(fs.text("themes")))?;
    for i in ts.list() {
        let kind = if i.user { "\t사용자\t" } else { "\t내장\t" };
        let mut line = [&i.name[..], kind.as_bytes()].concat();
        if i.error.is_empty() {
            line.extend(i.title);
            if !i.description.is_empty() {
                line.extend_from_slice(format!(" — {}", i.description).as_bytes());
            }
            // 어휘 밖 group 은 테마를 막지 않으므로 줄 끝 경고로만 알린다
            let theme = std::str::from_utf8(&i.name).ok().and_then(|n| ts.get(n));
            if let Some(why) = theme.map(|t| t.group_warning()).filter(|w| !w.is_empty()) {
                line.extend_from_slice(format!("\t경고: {why}").as_bytes());
            }
        } else {
            line.extend(["쓸 수 없음: ".as_bytes(), &i.error].concat());
        }
        line.push(b'\n');
        _ = stdout(&line);
    }
    Ok(())
}
