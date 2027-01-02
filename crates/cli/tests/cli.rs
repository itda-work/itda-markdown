//! 만든 실행 파일을 돌려 본다. Go 판의 답(`porting/samples` 의 `cmd/itda-markdown.run`)과 견주고, 표본이 보지 않는 Go 시험
//! (`cmd/itda-markdown/main_test.go`)과 표준 출력이 닫힌 때를 더한다.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use port_samples::{Value, bytes, check, from_bytes, json};

/// 시험마다 새로 만들고 끝나면 지우는 폴더.
struct Dir(PathBuf);

impl Dir {
    fn new(files: &[(&str, &[u8])]) -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("itda-cli-{}-{n}", std::process::id()));
        std::fs::create_dir(&p).unwrap();
        let dir = Dir(p.canonicalize().unwrap());
        for (name, body) in files {
            let p = dir.0.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        dir
    }

    /// 이 폴더에서 돌린다. 폴더 기본값 찾기가 여기서 멈추게 HOME 도 이 폴더다.
    fn command(&self, args: impl IntoIterator<Item = impl Into<OsString>>) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_itda-markdown"));
        c.args(args.into_iter().map(Into::into)).current_dir(&self.0).env_clear();
        c.envs(["HOME", "USERPROFILE", "PWD"].map(|k| (k, &self.0)));
        c
    }

    fn run(&self, args: &[&str]) -> (String, String, i32) {
        let Output { status, stdout, stderr } = self.command(args).output().unwrap();
        (String::from_utf8(stdout).unwrap(), String::from_utf8(stderr).unwrap(), status.code().unwrap())
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn samples() {
    check("cmd/itda-markdown.run", |s| {
        let input = &s.args[0];
        let files: Vec<(&str, Vec<u8>)> =
            input["Files"].as_object().into_iter().flatten().map(|(p, v)| (p.as_str(), bytes(v))).collect();
        let dir = Dir::new(&files.iter().map(|(p, b)| (*p, &b[..])).collect::<Vec<_>>());
        let args = input["Args"].as_array().into_iter().flatten().map(|a| a.as_str().unwrap());
        let out = dir.command(args).output().unwrap();
        let mut got = json!({});
        for (k, v) in [("Stdout", &out.stdout), ("Stderr", &out.stderr)] {
            if !v.is_empty() {
                got[k] = from_bytes(v);
            }
        }
        match out.status.code().unwrap() {
            0 => {}
            code => got["Exit"] = json!(code),
        }
        json!([got, Value::Null])
    });
}

/// 저장소의 문서와 끼워 넣은 테마를 지금 것으로 그린다 — 표본은 뜰 때의 것만 본다(Go 의 `TestRender`·`TestRenderPage`·
/// `TestRenderPageUnknownTheme`).
#[test]
fn render_repo_docs() {
    let report = testkit::read("mdoc/testdata/report.md");
    let guide = testkit::read("spec/samples/charts-guide.md");
    let dir = Dir::new(&[("report.md", report.as_bytes()), ("guide.md", guide.as_bytes())]);
    let (out, _, code) = dir.run(&["render", "report.md"]);
    let want = mdoc::render(report.as_bytes(), &mdoc::Options::default()).unwrap().html;
    assert!(out.as_bytes() == want && code == 0, "render 출력이 mdoc::render 와 다름");

    let (out, _, code) = dir.run(&["render", "-page", "-theme", "mono", "guide.md"]);
    assert_eq!(code, 0);
    let want = [
        "<!doctype html>",
        "<title>차트 안내서 예제</title>",
        "@scope (.page) {",
        "/* 테마 mono",
        r#"<div class="page"><div class="page-body">"#,
        r#"<figure class="chart chart-bar"#,
    ];
    testkit::assert_has("단일 HTML", &out, &want);
    testkit::assert_lacks("단일 HTML", &out, &["<script"]);

    let (out, err, code) = dir.run(&["render", "-page", "-theme", "nope", "report.md"]);
    assert_eq!((out.as_str(), code, err.lines().count()), ("", 2, 1), "{err}");
    let mut themes: Vec<_> = std::fs::read_dir(testkit::repo("themes")).unwrap().map(|e| e.unwrap().path()).collect();
    themes.retain(|p| p.join("theme.json").exists());
    themes.sort();
    let names: Vec<_> = themes.iter().map(|p| p.file_name().unwrap().to_str().unwrap()).collect();
    testkit::assert_has("모르는 테마", &err, &["\"nope\"", &names.join(", ")]);
}

/// 도움말은 저장소의 단일본 그대로다(Go 의 `TestSyntax`).
#[test]
fn syntax_topics() {
    let dir = Dir::new(&[]);
    let (out, _, code) = dir.run(&["syntax"]);
    assert!(code == 0 && out.contains("core\n") && out.ends_with("all\n"), "{out}");
    let (out, _, code) = dir.run(&["syntax", "charts"]);
    assert!(code == 0 && out.contains("주제 charts"), "{out:.200}");
    assert_eq!(out.trim_end(), testkit::read("mdsyntax/topics/charts.md").trim_end());
    assert_eq!(dir.run(&["syntax", "nope"]).2, 2);
}

/// 경고는 심각도와 상관없이 종료 코드 1 이다. 표본에는 error·info 하나만 든 문서가 없다.
#[test]
fn check_lines() {
    let dir = Dir::new(&[]);
    for (src, want) in [
        (":::note\n가\n:::\n", "a.md:1: unknown-container [error] :::note 는 모르는 컨테이너 이름 — notes 의 오타?\n"),
        (":::speakr\n가\n:::\n", "a.md:1: speaker-exposed [error] "),
        ("> [!TODO]\n> 남은 일\n", "a.md:1: todo-left [info] "),
    ] {
        std::fs::write(dir.0.join("a.md"), src).unwrap();
        let (out, err, code) = dir.run(&["check", "a.md"]);
        assert!(out.starts_with(want) && out.lines().count() == 1, "{src:?}: {out}");
        assert_eq!((err.as_str(), code), ("", 1), "{src:?}");
    }
}

/// 뒤 파일에서 오류가 나도 앞 파일의 경고는 이미 나가 있다. 오류 뒤의 파일은 보지 않는다.
#[test]
fn check_stops_at_first_error() {
    let dir = Dir::new(&[("a.md", b":::note\n:::\n"), ("c.md", b":::note\n:::\n")]);
    let (out, err, code) = dir.run(&["check", "a.md", "b.md", "c.md"]);
    assert!(out.starts_with("a.md:1: ") && out.lines().count() == 1, "{out}");
    assert!(err.starts_with("itda-markdown: open b.md: ") && err.lines().count() == 1, "{err}");
    assert_eq!(code, 2);
}

/// 어휘 밖 group 을 가진 테마는 줄 끝에 경고가 붙는다 — 테마는 쓸 수 있는 채로.
#[test]
fn themes_group_warning() {
    let dir = Dir::new(&[
        ("t/fun/theme.json", r#"{"title":"재미","extends":"classic","group":"Vivid"}"#.as_bytes()),
        ("t/good/theme.json", r#"{"title":"좋음","extends":"classic","group":"vivid"}"#.as_bytes()),
    ]);
    let (out, _, code) = dir.run(&["themes", "-themes", "t"]);
    assert!(out.contains("fun\t사용자\t재미\t경고: group \"Vivid\" 는 모르는 묶음"), "{out}");
    assert!(out.contains("good\t사용자\t좋음\n"), "{out}");
    assert_eq!(code, 0);
}

/// 표본에 없는 옵션의 꼴. 기대값은 Go 판을 돌려 얻은 것이다.
#[test]
fn flag_forms() {
    let dir = Dir::new(&[("a.md", "# 가\n".as_bytes()), ("-page", "# 나\n".as_bytes())]);
    let plain = dir.run(&["render", "a.md"]);
    let page = dir.run(&["render", "-page", "a.md"]);
    assert_eq!((plain.2, page.2), (0, 0));
    for (args, want) in [
        (&["render", "--page", "a.md"][..], &page),
        (&["render", "-page=T", "a.md"], &page),
        (&["render", "-page", "-page=0", "a.md"], &plain),
        (&["render", "-theme=", "--themes=", "a.md"], &plain),
        (&["render", "--", "a.md"], &plain),
    ] {
        assert_eq!(&dir.run(args), want, "{args:?}");
    }
    assert!(dir.run(&["render", "--", "-page"]).0.contains("나"));
    for (args, want) in [
        (&["render", "a.md", "-page"][..], "render 는 파일 하나를 받는다"),
        (&["render", "-page=예", "a.md"], "invalid boolean value \"예\" for -page: parse error"),
        (&["render", "-theme"], "flag needs an argument: -theme"),
        (&["render", "---page", "a.md"], "bad flag syntax: ---page"),
        (&["render", "-=x"], "bad flag syntax: -=x"),
        (&["check", "-page"], "flag provided but not defined: -page"),
        (&["render", "-"], "open -: "),
    ] {
        let (out, err, code) = dir.run(args);
        assert_eq!((out.as_str(), code), ("", 2), "{args:?}");
        assert!(err.lines().last().unwrap().starts_with(&format!("itda-markdown: {want}")), "{args:?}: {err}");
    }
}

/// 읽는 쪽이 닫히면 셸이 SIGPIPE 를 적는 값인 종료 코드 141 로 끝난다(Go 판은 신호로 끝난다).
#[cfg(unix)]
#[test]
fn closed_pipe() {
    let dir = Dir::new(&[("a.md", b"")]);
    for args in [&["render", "-page", "a.md"][..], &["help"], &["syntax"], &["themes"]] {
        let (r, w) = std::io::pipe().unwrap();
        drop(r);
        let out = dir.command(args).stdout(w).output().unwrap();
        assert_eq!((out.status.code(), out.stderr.len()), (Some(141), 0), "{args:?}");
    }
}

/// 물려받은 표준 출력·표준 오류가 비차단이어도 끊기지 않는다 — 파이프에 다 담기지 않는 글을 늦게 읽는다.
#[cfg(unix)]
#[test]
fn nonblocking_pipe() {
    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    use std::io::Read;
    let dir = Dir::new(&[("a.md", b"")]);
    let unknown = format!("-{}", "x".repeat(100_000)); // 오류 글에 두 번 실린다
    for (args, to_stderr) in [(["syntax", "all"], false), (["check", &unknown], true)] {
        let plain = dir.command(args).output().unwrap();
        let want = if to_stderr { &plain.stderr } else { &plain.stdout };
        assert!(want.len() > 128 << 10, "{}", want.len());

        let (mut r, w) = std::io::pipe().unwrap();
        fcntl_setfl(&w, fcntl_getfl(&w).unwrap() | OFlags::NONBLOCK).unwrap();
        let mut c = dir.command(args);
        if to_stderr {
            c.stderr(w)
        } else {
            c.stdout(w)
        };
        let mut child = c.spawn().unwrap();
        drop(c); // 쓰는 쪽을 놓아야 읽기가 끝난다
        std::thread::sleep(std::time::Duration::from_millis(100));
        let mut got = Vec::new();
        r.read_to_end(&mut got).unwrap();
        assert_eq!(child.wait().unwrap().code(), plain.status.code(), "{}", args[0]);
        assert!(got == *want, "{}: {} != {}", args[0], got.len(), want.len());
    }
}

/// 읽을 권한이 없는 파일은 문서로 주든 테마 폴더로 주든 까닭이 권한이다.
#[cfg(unix)]
#[test]
fn no_permission() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new(&[("a.md", b""), ("no", b"")]);
    let no = dir.0.join("no");
    std::fs::set_permissions(&no, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&no).is_ok() {
        return; // root 는 권한에 걸리지 않는다
    }
    let fail = |e: &str| (String::new(), format!("itda-markdown: {e}\n"), 2);
    assert_eq!(dir.run(&["check", "no"]), fail("open no: permission denied"));
    assert_eq!(dir.run(&["check", "-themes", "no", "a.md"]), fail("테마 폴더 no: open no: permission denied"));
}

/// UTF-8 이 아닌 파일 이름은 받은 바이트 그대로 오류에 싣는다.
#[cfg(unix)]
#[test]
fn name_is_not_utf8() {
    use std::os::unix::ffi::OsStringExt;
    let dir = Dir::new(&[]);
    let out = dir.command([OsString::from("check"), OsString::from_vec(b"a\xff.md".to_vec())]).output().unwrap();
    assert!(out.stderr.starts_with(b"itda-markdown: open a\xff.md: "), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(2));
}

/// 단일 HTML 에는 pager.js 가 없으므로 너비와 그림 여백이 style 로도 나온다. 꼴이 틀린 값과 글자로 적은 속성은 그대로다.
#[test]
fn page_has_inline_widths() {
    let doc = "![a>b](a.png){width=50 margin=\"3pt 0\"}\n\n:::column{width=40%}\n글 data-w=\"9px\"\n:::\n\n\
               # 제목 {w=\"1px;color:red\" fig-box=\"--fig-mt:1pt;--x:2pt;--fig-pl:5%\"}\n";
    let dir = Dir::new(&[("a.md", doc.as_bytes())]);
    let (out, _, code) = dir.run(&["render", "-page", "a.md"]);
    assert_eq!(code, 0);
    let body = out.split_once("<div class=\"page-body\">").unwrap().1;
    let want = [
        r#"data-w="50px" style="width:50px">"#,
        r#"style="--fig-mt:3pt;--fig-mr:0px;--fig-mb:3pt;--fig-ml:0px">"#,
        r#" style="width:40%">"#,
        r#"style="--fig-mt:1pt">"#,
    ];
    testkit::assert_has("단일 HTML", body, &want);
    assert_eq!(body.matches(" style=").count(), want.len(), "{body}");
    assert!(!dir.run(&["render", "a.md"]).0.contains(" style="));
}
