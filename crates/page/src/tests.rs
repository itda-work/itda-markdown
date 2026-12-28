//! Go 판 `page/*_test.go` 를 옮긴 것이다. base.css·테마 CSS 의 값만 보는 시험(대비·특이도·토큰 표)은 옮기지 않았다 — 두 판이 같은 파일을
//! 쓰므로 Go 시험이 지킨다. Go 판을 지울 때 함께 옮겨야 한다.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use mdoc::gotext::{contains, index};
use mdoc::{Meta, MetaField, Options, WARN_SPEAKER_EXPOSED, WARN_UNKNOWN_CONTAINER};
use port_samples::Value;

use crate::builtincheck::{ThemeCheck, problems, slide_guard_problems};
use crate::compat::{eval_rel_color, parse_old_webkit};
use crate::containernames::css_class_names;
use crate::samples::{TempDir, files};
use crate::theme::check_token;
use crate::themecss::reserved_tokens;
use crate::usertheme::theme_id_from_name;
use crate::view::parse_slot;
use crate::*;

/// 저장소 안의 파일.
fn repo(p: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(p)
}

fn spec(p: &str) -> String {
    fs::read_to_string(repo("spec").join(p)).unwrap()
}

/// 안내서에서 `<!-- 이름:begin -->` 과 `end` 사이.
fn section<'a>(g: &'a str, name: &str) -> &'a str {
    let (_, rest) = g.split_once(&format!("<!-- {name}:begin -->")).expect(name);
    rest.split_once(&format!("<!-- {name}:end -->")).expect(name).0
}

fn s(b: impl AsRef<[u8]>) -> String {
    String::from_utf8(b.as_ref().to_vec()).unwrap()
}

fn builtins() -> Themes {
    builtin_themes().map_err(s).unwrap()
}

fn load<'a>(all: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Themes, Vec<u8>> {
    load_themes(&files(all))
}

fn with_user(dir: &Path) -> Themes {
    load_theme_set(&builtin(), dir).map_err(s).unwrap()
}

fn tree(all: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new();
    all.iter().for_each(|(p, b)| _ = dir.put(p, b));
    dir
}

fn css(t: &Theme) -> String {
    s(t.style_sheet(CssMode::default()))
}

fn json_of(write: impl Fn(&mut Vec<u8>)) -> String {
    let mut out = Vec::new();
    write(&mut out);
    s(out)
}

fn view(src: &str, path: &str, ts: &Themes, theme: &str) -> View {
    render_view(src.as_bytes(), Path::new(path), "/_doc/", ts, theme, false)
}

fn view_opts(src: &str, ts: &Themes, theme: &str, opts: Options) -> View {
    render_view_opts(src.as_bytes(), Path::new(""), ts, theme, opts, None)
}

fn warnings(v: &View) -> Vec<(&'static str, usize)> {
    v.warnings.iter().flatten().map(|w| (w.code, w.line)).collect()
}

fn check_at(src: &str, path: &Path, ts: Option<&Themes>) -> CheckResult {
    check(src.as_bytes(), path, ts).map_err(s).unwrap()
}

fn check_src(src: &str, ts: &Themes) -> CheckResult {
    check_at(src, Path::new(""), Some(ts))
}

/// 시험 `name` 만 다른 환경 변수로 다시 돌린다. 이미 그렇게 도는 중이면 참이다(환경 변수는 프로세스의 것이라 시험 안에서 바꾸지 않는다).
fn in_child(name: &str, env: &[(&str, &Path)]) -> bool {
    if std::env::var_os("PAGE_TEST_CHILD").is_some() {
        return true;
    }
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", &format!("tests::{name}")]).env("PAGE_TEST_CHILD", "1").envs(env.iter().copied());
    let out = cmd.output().unwrap();
    assert!(out.status.success() && contains(&out.stdout, "1 passed"), "{}", String::from_utf8_lossy(&out.stdout));
    false
}

/// 지어낸 홈 폴더(`HOME`)에서 돌린다. `f` 는 홈과 그 안의 문서 폴더 `x/y` 를 받는다. 사용자의 홈에는 파일을 만들지 않는다.
fn at_home(name: &str, f: impl Fn(&Path, &Path)) {
    if std::env::var_os("PAGE_TEST_CHILD").is_some() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        return f(&home, &home.join("x/y"));
    }
    let tmp = TempDir::new();
    tmp.put("home/x/y/", "");
    in_child(name, &[("HOME", &tmp.path().join("home"))]);
}

fn put_meta(dir: &Path, text: &str) {
    fs::write(dir.join(FOLDER_META_NAME), text).unwrap();
}

// ---- builtin_test.go ----

/// 내장 묶음을 바꾸면 모든 입구가 그 묶음을 쓴다(앱이 자기 테마를 더하는 입구).
#[test]
fn builtin_var() {
    if !in_child("builtin_var", &[]) {
        return;
    }
    set_builtin((*files([("only/theme.json", r#"{"title": "하나"}"#)])).clone());
    let dir = TempDir::new();
    for ts in [builtin_themes(), theme_set(dir.path()), load_check_themes(Path::new("")), load_check_themes(dir.path())] {
        let names: Vec<_> = ts.unwrap().list().into_iter().map(|i| s(i.name)).collect();
        assert_eq!(names, ["only"]);
    }
    assert_eq!(check_at("# a\n", Path::new(""), None).meta.theme, "only");
}

// ---- builtincheck_test.go ----

fn no_problems(kind: ThemeCheck) {
    let bad: Vec<_> = problems(&builtins()).into_iter().filter(|(k, _)| *k == kind || *k == ThemeCheck::Theme).collect();
    assert!(bad.is_empty(), "{:?}", bad.into_iter().map(|(_, m)| s(m)).collect::<Vec<_>>());
}

#[test]
fn builtin_theme_problems_clean() {
    assert_eq!(builtin_theme_problems(&builtins()).into_iter().map(s).collect::<Vec<_>>(), [""; 0]);
}

/// 내장 테마 하나를 한 곳씩 망가뜨리면 그 갈래로 잡는다.
#[test]
fn builtin_theme_problems_catches() {
    type Break = fn(&mut BTreeMap<String, String>);
    fn edit(m: &mut BTreeMap<String, String>, old: &str, new: &str) {
        let f = m.get_mut("classic/theme.json").unwrap();
        assert!(f.contains(old), "{old}");
        *f = f.replacen(old, new, 1);
    }
    let cases: [(&str, Break); 5] = [
        ("--accent-2 의 정적 값 #4d6da3 ≠ 식의 값", |m| {
            edit(m, r##""--accent-2": "#4d6da2""##, r##""--accent-2": "#4d6da3""##);
        }),
        ("tokens 의 --accent-3 에 상대 색 식", |m| {
            edit(m, r##""--accent-3": "#90a7cc""##, r#""--accent-3": "oklch(from var(--accent) l c h)""#);
        }),
        // 감쌀 theme.css 가 없으면 감싼 꼴이 나오지 않는다
        ("@scope 안에 있지 않음", |m| _ = m.remove("classic/theme.css")),
        (".sc-title { font-size: 12pt }", |m| {
            m.get_mut("classic/theme.css").unwrap().push_str("\n.sc-title { font-size: 12pt }\n")
        }),
        (r#"group "fun" 는 모르는 묶음"#, |m| edit(m, r#""group": "basic""#, r#""group": "fun""#)),
    ];
    let classic: BTreeMap<String, String> =
        themes::FILES.iter().filter(|(p, _)| p.starts_with("classic/")).map(|(p, b)| ((*p).to_owned(), s(b))).collect();
    let run = |m: &BTreeMap<String, String>| {
        let ts = load(m.iter().map(|(p, b)| (p.as_str(), b.as_str()))).map_err(s).unwrap();
        builtin_theme_problems(&ts).into_iter().map(s).collect::<Vec<_>>()
    };
    assert_eq!(run(&classic), [""; 0]);
    for (want, break_it) in cases {
        let mut m = classic.clone();
        break_it(&mut m);
        let got = run(&m);
        assert!(got.iter().any(|p| p.starts_with("classic: ") && p.contains(want)), "{want}: {got:?}");
    }
}

// ---- compat_test.go ----

#[test]
fn derived_tokens_match_static() {
    let ts = builtins();
    assert!(ts.by_name.values().map(|t| t.derived.len()).sum::<usize>() >= 8);
    no_problems(ThemeCheck::Derived);
}

/// 정적 값을 준 테마는 바탕의 파생 식을 자기 derived 에 다시 적는다 — 아니면 그 테마를 물려받은 회사 테마의 색이 따라가지 않는다.
#[test]
fn builtin_derived_kept_from_base() {
    let ts = builtins();
    let mut n = 0;
    for t in ts.by_name.values().filter(|t| !t.extends.is_empty()) {
        for kv in &ts.get(&t.extends).unwrap().derived {
            n += 1;
            assert!(t.derived.contains(kv), "{}: {kv:?}", t.name);
        }
    }
    assert!(n > 0);
}

#[test]
fn style_sheet_modes() {
    let ts = with_user(&repo("themes/samples"));
    let classic = ts.get("classic").unwrap();
    let c = css(classic);
    let root = c.find("--accent-2: #4d6da2;").unwrap();
    let sup = c.find("{\n:root {\n  --accent-2: oklch(from").unwrap();
    assert!(root < sup && c[..sup].contains("@supports ") && c[sup..].contains("@scope (.page) {"));
    let fake = s(classic.style_sheet(CssMode { fake_no_rel_color: true, ..CssMode::default() }));
    let condition = |c: &str| c.split_once("@supports ").unwrap().1.split_once(" {").unwrap().0.to_owned();
    assert!(condition(&fake) != condition(&c) && !fake.contains(&condition(&c)));
    let open = s(classic.style_sheet(CssMode { unscoped: true, ..CssMode::default() }));
    assert!(!open.contains("@scope") && open.contains("/* ---- classic ---- */") && open != c);
    // 사용자 테마는 어떤 꼴로도 가두지 않은 CSS 로 내지 않는다
    let acme = ts.get("acme").unwrap();
    assert!(s(acme.style_sheet(CssMode { unscoped: true, ..CssMode::default() })).contains("@scope (.page) {"));
    // 바탕의 정적 값과 파생 식을 함께 물려받는다
    let a = css(acme);
    assert!(a.contains("--accent-soft: #ebf0f9;") && a.contains("--accent-soft: oklch(from var(--accent)"));
}

#[test]
fn derived_rules() {
    assert!(load([("x/theme.json", r#"{"derived":{"--a":"oklch(from var(--accent) l c h)"}}"#)]).is_err());
    assert!(load([("x/theme.json", r#"{"tokens":{"--a":"red"},"derived":{"--a":"url(x)"}}"#)]).is_err());
    let ts = load([
        (
            "p/theme.json",
            r##"{"tokens":{"--accent":"#123456","--soft":"#eeeeee"},"derived":{"--soft":"oklch(from var(--accent) 0.95 c h)"}}"##,
        ),
        ("c/theme.json", r##"{"extends":"p","tokens":{"--soft":"#ffeeee"}}"##),
        ("d/theme.json", r##"{"extends":"p","tokens":{"--accent":"#c8102e"}}"##),
    ])
    .unwrap();
    assert_eq!(["c", "d"].map(|n| ts.get(n).unwrap().derived.len()), [0, 1]);
}

/// `@scope` 를 모르는 엔진: 사용자 테마는 까닭과 함께 쓸 수 없고 내장은 그대로다.
#[test]
fn without_user_themes() {
    let ts = with_user(&repo("themes/samples"));
    let old = ts.without_user(NO_SCOPE_REASON);
    assert!(old.get("acme").is_none() && old.get("에이크미").is_none());
    assert!(contains(old.broken("acme").unwrap(), "WebKit"));
    for n in ["classic", "bold", "mono", "compact", "spine", "클래식"] {
        assert!(old.get(n).is_some(), "{n}");
    }
    assert!(ts.get("acme").is_some());
    let v = view("---\ntheme: acme\n---\n본문\n", "", &old, "");
    let w = v.warnings.unwrap();
    assert!(v.theme == "classic" && w.len() == 1 && contains(&w[0].message, "WebKit"));
}

/// 만든 테마는 바탕의 파생 색을 새 강조색으로 계산한 정적 값을 갖는다 — 옛 엔진에서도 색이 섞이지 않는다.
#[test]
fn created_theme_has_static_derived() {
    let dir = TempDir::new();
    for base in ["classic", "compact", "spine"] {
        let req = NewTheme { name: format!("c-{base}"), base: base.into(), accent: "#c8102e".into(), ..NewTheme::default() };
        let id = create_user_theme(dir.path(), &with_user(dir.path()), &req, None).map_err(s).unwrap();
        let ts = with_user(dir.path());
        let t = ts.get(&id).unwrap();
        let vals: BTreeMap<_, _> = t.tokens.iter().cloned().collect();
        for (k, expr) in &ts.get(base).unwrap().derived {
            let left = t.derived.iter().any(|(d, _)| d == k);
            if expr.contains("var(--accent)") {
                assert!(!left && vals[k] == eval_rel_color(expr, &vals).unwrap(), "{id} {k}");
            } else {
                assert!(left, "{id} {k}");
            }
        }
    }
    let vals = BTreeMap::from([("--accent".to_owned(), "#1d3a6b".to_owned())]);
    assert_eq!(eval_rel_color("oklch(from var(--accent) 0.955 calc(c * 0.14) h)", &vals).unwrap(), "#ebf0f9");
}

#[test]
fn old_webkit_env_only_on_mac() {
    assert_eq!(parse_old_webkit(true, "scope,relcolor"), OldWebKit { no_scope: true, no_rel_color: true });
    assert_eq!(parse_old_webkit(false, "all"), OldWebKit::default());
}

// ---- containernames_test.go ----

#[test]
fn css_class_names_forms() {
    for (css, want) in [
        (".a, p.b > .c:not(.d)::before { color: red }\n.e-f_g .h1{}", "a b c d e-f_g h1"),
        (".page.slide .k-title{}", "page slide k-title"),
        (".배포제한 { }", "배포제한"),
        (".a { margin: .5em 1.5em; width: calc(1.2em + .3em); font: 1em/1.4 x.y }", "a"),
        ("/* .x { } */ .a /* .y */ .b { /* .z{} */ } /* .끝", "a b"),
        (r#".a::before { content: ".x{} .y {" } .b[title=".z"] { content: '.w {' } .c {}"#, "a b c"),
        (r#".a { content: "\".x{" } .b { content: "/*" } .c { content: '*/' }"#, "a b c"),
        ("/* it's .x{} */ .a { } /* ' */ .b { }", "a b"),
        (".a { background: url(img/.x{.y) } .b { background: URL( ../f.z.woff2 ) } .c { src: url(\"a.x{\") }", "a b c"),
        ("@media (min-width: 1.5em) { .a { } @supports (x: .y) { .b { } } }", "a b"),
        ("@import url(a.x.css);\n@scope (.page) { .a { } }", "a"),
        (".a { color: red; .b & { } &.c { margin: .1em; } }", "a b c"),
        ("@keyframes k { 0% { } 12.5% { top: .5em } }", ""),
        (r".a\:b { } .\31 0 { } .c { }", "c"),
        ("body { } a[href$=x] { }", ""),
    ] {
        assert_eq!(css_class_names(css.as_bytes()).join(" "), want, "{css}");
    }
}

/// 테마에만 있는 이름은 어느 테마로 그려도 경고가 없다.
#[test]
fn theme_words_known_in_every_theme() {
    let ts = builtins();
    let base = css_class_names(web::BASE_CSS);
    for w in ["quest", "dialog", "eyebrow"] {
        assert!(!mdoc::CONTAINER_NAMES.contains(&w) && !base.iter().any(|b| b == w), "{w}");
    }
    let src = ":::quest\n가\n:::\n\n:::dialog\n나\n:::\n\n:::eyebrow\n머리표\n:::\n\n## 다\n\n:::zzz\n라\n:::\n";
    for n in &ts.order {
        let v = view_opts(src, &ts, n, Options::default());
        assert_eq!((v.theme.as_str(), warnings(&v)), (n.as_str(), vec![(WARN_UNKNOWN_CONTAINER, 15)]));
    }
}

/// base.css 만 쓰는 이름도 안다.
#[test]
fn base_css_words_known() {
    let ts = builtins();
    assert!(ts.by_name.values().all(|t| !css_class_names(&t.css).iter().any(|n| n == "page-break")));
    assert_eq!(check_src("가\n\n::: {.page-break}\n:::\n\n나\n", &ts).warnings, []);
}

/// 아는 이름 가운데 speaker·notes 와 가까운 다른 이름이 없다 — 있으면 노트 이름의 오타에 경고가 없다.
#[test]
fn known_names_not_near_notes() {
    let near = |name: &str| {
        let opts = Options { container_names: Some(vec!["speaker".into(), "notes".into()]), ..Options::default() };
        let r = mdoc::render(format!(":::{name}\n:::\n").as_bytes(), &opts).unwrap();
        r.warnings.first().is_some_and(|w| w.code == WARN_SPEAKER_EXPOSED || w.message.ends_with(" 의 오타?".as_bytes()))
    };
    for n in ["speakr", "note", "Notes"] {
        assert!(near(n), "{n}");
    }
    for n in builtins().container_names().iter().filter(|n| *n != "speaker" && *n != "notes") {
        assert!(!near(n), "{n}");
    }
}

#[test]
fn container_names_once() {
    let mut ts = builtins();
    let a = ts.container_names().to_vec();
    assert!(a.len() >= 100 && a.iter().zip(mdoc::CONTAINER_NAMES).all(|(a, b)| a == b));
    assert_eq!(a.iter().collect::<BTreeSet<_>>().len(), a.len());
    let first = ts.order[0].clone();
    Arc::make_mut(ts.by_name.get_mut(&first).unwrap()).css.extend(b"\n.later-word { }");
    assert_eq!(ts.container_names(), a);
}

/// 사용자 테마의 이름은 그 테마를 읽어 들인 묶음에서만 안다.
#[test]
fn user_theme_word_known() {
    let src = fs::read_to_string(repo("themes/samples/acme/template.md")).unwrap();
    let with = load_check_themes(&repo("themes/samples")).unwrap();
    for (ts, want) in [(&with, false), (&builtins(), true)] {
        let r = check_src(&src, ts);
        assert_eq!(r.warnings.iter().any(|w| w.code == WARN_UNKNOWN_CONTAINER), want);
    }
    // 이름을 넘기면 이름은 안다 — 테마는 여전히 모른다
    let opts = Options { container_names: Some(with.container_names().to_vec()), ..Options::default() };
    assert_eq!(warnings(&view_opts(&src, &builtins(), "", opts)), [(WARN_UNKNOWN_THEME, 0)]);
}

/// 코드·HTML 주석 안의 `:::이름` 은 보지 않는다. 심각도는 기존 칸의 뒤에 붙는다.
#[test]
fn check_severity() {
    let src = "---\ntheme: 없는테마\n---\n\n:::note\n가\n:::\n\n> [!TODO]\n> 남은 일\n\n```\n:::zzz\n:::\n```\n\n`:::zzz`\n\n<!--\n:::zzz\n-->\n\n    :::zzz\n\n글\n:::zzz\n";
    let r = check_src(src, &builtins());
    let b = json_of(|out| r.write_json(out));
    for want in [
        r#"{"code":"unknown-container","line":5,"message":":::note 는 모르는 컨테이너 이름 — notes 의 오타?","severity":"error"}"#,
        r#"{"code":"todo-left","line":9,"message":""#,
        r#""severity":"info"}"#,
        r#"{"code":"unknown-theme","line":0,"message":"모르는 테마 \"없는테마\" — "#,
        r#""severity":"warning"}"#,
    ] {
        assert!(b.contains(want), "{want}: {b}");
    }
    assert_eq!(r.warnings.len(), 3);
}

#[test]
fn broken_theme_severity() {
    let dir = tree(&[("broken/theme.json", "{")]);
    let r = check_src("---\ntheme: broken\n---\n\n글\n", &load_check_themes(dir.path()).unwrap());
    assert_eq!(r.warnings.iter().map(|w| (w.code, w.severity)).collect::<Vec<_>>(), [(WARN_UNKNOWN_THEME, "warning")]);
}

/// 발표자 노트 안의 모르는 이름도 알리되, 노트의 글(이름 포함)은 결과에 없다.
#[test]
fn check_inside_speaker() {
    let src = ":::speaker\n::::sekret\nsekret\n::::\n:::\n";
    let ts = builtins();
    let r = check_src(src, &ts);
    let message = "발표자 노트 안 — 모르는 컨테이너 이름".into();
    assert_eq!(r.warnings, [CheckWarning { code: WARN_UNKNOWN_CONTAINER, line: 2, message, severity: "error" }]);
    assert!(!json_of(|out| r.write_json(out)).contains("sekret"));
    assert_eq!(warnings(&view_opts(src, &ts, "", Options::default())), []);
}

/// 명세의 글과 예제에는 모르는 이름이 없다. 일부러 틀린 예는 코드 안에만 있다.
#[test]
fn spec_has_no_unknown_container() {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() && !p.ends_with("samples") {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "md") {
                out.push(p);
            }
        }
    }
    let ts = builtins();
    let mut all = Vec::new();
    ["spec", "themes"].iter().for_each(|d| walk(&repo(d), &mut all));
    assert!(all.len() >= 5);
    for p in all {
        let src = fs::read_to_string(&p).unwrap();
        let mut docs = vec![src.clone()];
        let mut lines = src.split('\n');
        while let Some(line) = lines.next() {
            // ```markdown(백틱 셋 이상) 블록의 안
            if let Some(fence) = line.strip_suffix("markdown").filter(|f| f.len() >= 3 && f.bytes().all(|c| c == b'`')) {
                docs.push(lines.by_ref().take_while(|l| *l != fence).collect::<Vec<_>>().join("\n") + "\n");
            }
        }
        // :::confidential 은 회사 테마의 자기 어휘 예다(spec/themes.md 5장)
        for doc in docs.iter().filter(|d| !d.contains(":::confidential")) {
            let bad: Vec<_> = check_src(doc, &ts).warnings.into_iter().filter(|w| w.code == WARN_UNKNOWN_CONTAINER).collect();
            assert_eq!(bad, [], "{}", p.display());
        }
    }
}

// ---- foldermeta_test.go ----

#[test]
fn folder_metas_order() {
    at_home("folder_metas_order", |home, docs| {
        put_meta(&home.join("x"), "theme: classic\n");
        put_meta(docs, "theme: bold\n");
        let got: Vec<_> = find_folder_metas(&docs.join("c.md")).into_iter().map(|m| (m.rel, s(m.yaml))).collect();
        let want = [("../_metadata.yml", "theme: classic\n"), ("_metadata.yml", "theme: bold\n")];
        assert_eq!(got, want.map(|(a, b)| (a.to_owned(), b.to_owned())));
    });
}

/// 홈 폴더의 파일까지 읽고 그 위로는 가지 않는다. 문서가 홈에 바로 있어도 같다.
#[test]
fn folder_metas_stop_at_home() {
    at_home("folder_metas_stop_at_home", |home, docs| {
        put_meta(home.parent().unwrap(), "theme: classic\n");
        put_meta(home, "theme: mono\n");
        put_meta(docs, "theme: bold\n");
        let rels = |p: &Path| find_folder_metas(p).into_iter().map(|m| m.rel).collect::<Vec<_>>();
        assert_eq!(rels(&docs.join("c.md")), ["../../_metadata.yml", "_metadata.yml"]);
        assert_eq!(rels(Path::new("")), [""; 0]);
        assert_eq!(rels(&home.join("a.md")), ["_metadata.yml"]);
        assert_eq!(find_folder_metas(&home.join("a.md"))[0].yaml, b"theme: mono\n");
    });
}

#[test]
fn folder_meta_stops() {
    for (dir, want) in [
        ("/", true),
        ("/Volumes", false),
        ("/Volumes/Backup", true),
        ("/Volumes/Backup/프로젝트", false),
        ("/Users/a/docs", false),
        (r"C:\", true),
        (r"C:\docs", false),
    ] {
        assert_eq!(folder_meta_stop(dir.as_bytes()), want, "{dir}");
    }
}

/// 같은 크기·같은 수정 시각으로 덮어써도 다음 렌더가 새 값을 읽는다(내용 캐시가 없다).
#[test]
fn folder_metas_reread_content() {
    let dir = tree(&[("c.md", "# c\n"), (FOLDER_META_NAME, "theme: classic\n")]);
    let p = dir.path().join(FOLDER_META_NAME);
    let at = fs::metadata(&p).unwrap().modified().unwrap();
    fs::write(&p, "theme: custom\n").unwrap();
    fs::File::options().write(true).open(&p).unwrap().set_modified(at).unwrap();
    assert_eq!(find_folder_metas(&dir.path().join("c.md")).last().unwrap().yaml, b"theme: custom\n");
}

#[test]
fn render_view_folder_meta() {
    at_home("render_view_folder_meta", |home, docs| {
        let ts = builtins();
        let render = |src: &str, p: &Path| render_view(src.as_bytes(), p, "", &ts, "", false);
        put_meta(&home.join("x"), "slides:\n  font-scale: 0.8\n");
        let a = "---\nslides:\n  ratio: \"4:3\"\n---\n\n# a\n";
        let v = render(a, &docs.join("a.md"));
        assert!(v.slides.present && v.slides.ratio == "4:3" && v.slides.font_scale == 0.8, "{:?}", v.slides);
        assert_eq!(v.folder_meta, ["../_metadata.yml"]);
        // slides 없는 문서는 슬라이드로 열리지 않는다
        assert!(!render("# b\n", &docs.join("b.md")).slides.present);
        // 먼 폴더 < 가까운 폴더 < 문서
        put_meta(docs, "theme: bold\n");
        assert_eq!(render("# c\n", &docs.join("c.md")).theme, "bold");
        assert_eq!(render("---\ntheme: mono\n---\n\n# c\n", &docs.join("c.md")).theme, "mono");
        // 경로 없는 렌더(붙여넣은 원문)는 상속이 없다
        let v = render(a, Path::new(""));
        assert!(v.folder_meta.is_empty() && v.slides.present && v.slides.font_scale == 0.0);
    });
}

#[test]
fn check_folder_meta() {
    at_home("check_folder_meta", |home, docs| {
        put_meta(docs, "theme: mono\ntoc: 안녕\n");
        let src = "---\n---\n\n# c\n";
        let r = check_at(src, &docs.join("c.md"), None);
        assert_eq!((r.meta.theme.as_str(), r.warnings.len(), r.warnings[0].line), ("mono", 1, 0));
        assert!(contains(&r.warnings[0].message, "_metadata.yml 2줄"));
        assert_eq!(r.folder_meta, ["_metadata.yml"]);
        let r = check_at(src, Path::new(""), None);
        assert!(r.meta.theme == "classic" && r.warnings.is_empty() && r.folder_meta.is_empty());

        // source_hash 는 원문의 것이고, folder_meta 는 경로가 있을 때만 가까운 것부터 나온다
        put_meta(home, "theme: classic\n");
        put_meta(docs, "toc: true\n");
        let (a, b) = (check_at("# a\n", &docs.join("a.md"), None), check_at("# a\n", Path::new(""), None));
        assert_eq!(a.source_hash, b.source_hash);
        assert_eq!(a.folder_meta, ["_metadata.yml", "../../_metadata.yml"]);
        for (r, want) in [(a, true), (b, false)] {
            let v: Value = json_of(|out| r.write_json(out)).parse().unwrap();
            assert_eq!(v.get("folder_meta").is_some(), want);
        }
    });
}

#[test]
fn folder_meta_stamps() {
    at_home("folder_meta_stamps", |home, docs| {
        let stamp = || s(folder_meta_stamp(&docs.join("c.md")));
        assert_eq!(stamp(), "");
        put_meta(docs, "theme: classic\n");
        let first = stamp();
        assert_ne!(first, "");
        std::thread::sleep(Duration::from_millis(2));
        put_meta(docs, "theme: bold\n");
        assert_ne!(stamp(), first);
        put_meta(&home.join("x"), "toc: true\n");
        let both = stamp();
        assert!(both.contains("/x|") && both.contains("/x/y|"), "{both}");
    });
}

#[test]
fn folder_meta_read_bound() {
    let dir = TempDir::new();
    for n in [MAX_FOLDER_META_BYTES, MAX_FOLDER_META_BYTES + 1] {
        let p = dir.put(FOLDER_META_NAME, "#".repeat(n));
        assert_eq!(read_folder_meta(FOLDER_META_NAME, &p).err.is_empty(), n == MAX_FOLDER_META_BYTES);
    }
    assert_ne!(read_folder_meta("directory", dir.path()).err, "");
}

/// 폴더에서 받은 테마는 그 파일을 출처로 싣고, 문서가 정한 테마는 출처가 없다.
#[test]
fn doc_theme_from() {
    at_home("doc_theme_from", |home, docs| {
        let ts = builtins();
        let doc = docs.join("a.md");
        let got = |src: &str, p: &Path, theme: &str| {
            let v = render_view(src.as_bytes(), p, "", &ts, theme, false);
            [v.theme, v.doc_theme, v.doc_theme_from].join(" ")
        };
        put_meta(&home.join("x"), "theme: bold\n");
        assert_eq!(got("# a\n", &doc, ""), "bold bold ../_metadata.yml");
        put_meta(docs, "theme: mono\n");
        assert_eq!(got("# a\n", &doc, ""), "mono mono _metadata.yml");
        assert_eq!(got("---\ntheme: classic\n---\n\n# a\n", &doc, ""), "classic classic ");
        assert_eq!(got("# a\n", &doc, "classic"), "classic mono _metadata.yml");
        put_meta(docs, "toc: true\n");
        put_meta(&home.join("x"), "toc: true\n");
        assert_eq!(got("# a\n", &doc, ""), "classic  ");
        assert_eq!(got("---\ntheme: classic\n---\n# a\n", Path::new(""), ""), "classic classic ");
    });
}

/// FIFO 를 열 때 쓰는 쪽을 기다리지 않는다.
#[cfg(unix)]
#[test]
fn folder_meta_fifo_open() {
    let dir = TempDir::new();
    let fifo = dir.path().join("fifo");
    assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(read_folder_meta(FOLDER_META_NAME, &fifo).err));
    assert_ne!(rx.recv_timeout(Duration::from_secs(5)).expect("열기가 막힘"), "");
}

// ---- guidethemes_test.go ----

/// 입구 안내서의 테마 표는 내장 테마의 이름·별칭과 같다.
#[test]
fn guide_themes() {
    let g = spec("markdown.md");
    assert!(section(&g, "warn-codes").contains(&format!("| `{WARN_UNKNOWN_THEME}` |")));
    let ts = builtins();
    let mono = &ts.get("mono").unwrap().tokens;
    for k in ["--kpi-up", "--kpi-down"] {
        assert!(mono.contains(&(k.into(), "var(--ink)".into())), "{k}");
    }
    let mut doc = BTreeMap::new();
    for line in section(&g, "themes").lines() {
        let cells: Vec<_> = line.split('|').map(str::trim).collect();
        if let [_, name, aliases, ..] = cells[..]
            && let Some(name) = name.strip_prefix('`').and_then(|n| n.strip_suffix('`'))
        {
            doc.insert(name.to_owned(), aliases.split('·').map(|a| a.trim().to_owned()).collect::<BTreeSet<_>>());
        }
    }
    let have = |t: &Arc<Theme>| (t.name.clone(), t.aliases.iter().flatten().cloned().collect());
    assert_eq!(doc, ts.by_name.values().map(have).collect());
    assert!(pick_theme(&ts, "", "").name == "classic" && g.contains("없으면 `classic` 다"));
}

// ---- liststyle_test.go ----

#[test]
fn list_style_theme_and_doc() {
    let ts = builtins();
    for (name, want) in [("mono", "gaejosik gongmun"), ("classic", ""), ("bold", ""), ("compact", ""), ("spine", "")] {
        assert_eq!(ts.get(name).unwrap().list_style, want, "{name}");
    }
    for (theme, front, want) in [
        ("classic", "", ""),
        ("classic", "list-style: gaejosik", "gaejosik"),
        ("classic", "list-style: [gongmun, gaejosik]", "gaejosik gongmun"),
        ("mono", "", "gaejosik gongmun"),
        ("mono", "list-style: gongmun", "gongmun"),
        ("mono", "list-style: plain", ""),
        // 틀린 값은 경고하고 버린다 — 테마 기본
        ("mono", "list-style: nope", "gaejosik gongmun"),
    ] {
        let v = view(&format!("---\ntheme: {theme}\n{front}\n---\n\n- 항목\n"), "/tmp/a.md", &ts, "");
        assert_eq!(v.list_style, want, "{theme} {front}");
        assert!(json_of(|out| v.write_json(out)).contains(&format!(r#""list_style":"{want}""#)));
    }
    assert_eq!(view("- 항목\n", "/tmp/a.md", &ts, "mono").list_style, "gaejosik gongmun");
}

#[test]
fn list_style_theme_file() {
    let ts = load([
        ("base/theme.json", r#"{"list-style": "gongmun"}"#),
        ("kid/theme.json", r#"{"extends": "base"}"#),
        ("off/theme.json", r#"{"extends": "base", "list-style": "plain"}"#),
        ("both/theme.json", r#"{"list-style": ["gaejosik", "gongmun", "gaejosik"]}"#),
    ])
    .unwrap();
    for (name, want) in [("base", "gongmun"), ("kid", "gongmun"), ("off", "plain"), ("both", "gaejosik gongmun")] {
        assert_eq!(ts.get(name).unwrap().list_style, want, "{name}");
    }
    for bad in [r#""bullets""#, r#"["plain", "gongmun"]"#, "[]", "1"] {
        assert!(load([("x/theme.json", format!(r#"{{"list-style": {bad}}}"#).as_str())]).is_err(), "{bad}");
    }
}

// ---- slides_test.go ----

#[test]
fn slide_views() {
    let ts = builtins();
    let slide = |present, ratio: &str, level, transition: &str| {
        let (ratio, transition) = (ratio.to_owned(), transition.to_owned());
        SlideView { present, ratio, level, transition, ..SlideView::default() }
    };
    for (src, want) in [
        ("# 장\n\n글\n", slide(false, "16:9", 1, "none")),
        ("---\ntitle: t\nslides: true\n---\n\n# 장\n\n## 절\n\n글\n", slide(true, "16:9", 2, "none")),
        (
            "---\nslides:\n  ratio: \"4:3\"\n  level: 1\n  transition: none\n  incremental: true\n---\n\n# 장\n\n## 절\n\n글\n",
            SlideView { incremental: true, ..slide(true, "4:3", 1, "none") },
        ),
        ("글만\n", slide(false, "16:9", 0, "none")),
        ("---\nslides:\n  transition: fade\n---\n\n# 장\n", slide(true, "16:9", 1, "fade")),
        ("---\nslides:\n  transition: slide\n---\n\n# 장\n", slide(true, "16:9", 1, "slide")),
        ("---\nslides:\n  font-scale: 0.8\n---\n\n# 장\n", SlideView { font_scale: 0.8, ..slide(true, "16:9", 1, "none") }),
        // 틀린 값은 0(화면의 기본)
        ("---\nslides:\n  font-scale: 2\n---\n\n# 장\n", slide(true, "16:9", 1, "none")),
    ] {
        assert_eq!(view(src, "", &ts, "").slides, want, "{src}");
    }
    let v = view("---\ntitle: <b>제목</b>\nauthor: 홍길동\ndate: 2026-10-02\n---\n\n글\n", "", &ts, "mono");
    let info = v.info.unwrap();
    assert_eq!([&info["title"], &info["author"], &info["date"]], ["<b>제목</b>", "홍길동", "2026-10-02"]);
}

/// `dashboard:` 는 모르는 키다 — 경고 없이 쪽 문서로 보인다.
#[test]
fn dashboard_unknown_key() {
    let r = check_src("---\ndashboard: {cols: 4}\n---\n\n## 타일 {at=1,1 span=2x1 to=#b}\n\n글\n", &builtins());
    assert!(!r.meta.slides && r.warnings.is_empty());
}

// ---- speaker_test.go ----

/// 노트의 글은 `speaker` 를 켰을 때만 `speaker` 칸에 있고, 여는 줄은 JSON 에 없다.
#[test]
fn render_view_speaker() {
    let src = "# 가\n\n:::speaker\n비밀[^a]\n\n[^a]: 비밀 각주\n:::\n\n끝\n";
    for on in [false, true] {
        let mut v = view_opts(src, &builtins(), "", Options { speaker: on, ..Options::default() });
        assert_eq!((v.error.as_str(), &v.speaker_lines[..]), ("", &[3][..]));
        let b = json_of(|out| v.write_json(out));
        assert_eq!(b.contains(r#""speaker":[{"line":3,"html":""#), on);
        assert_eq!(b.contains("비밀"), on);
        assert_eq!(b.parse::<Value>().unwrap().get("speaker").is_some(), on);
        assert!(!b.to_lowercase().contains("speaker_lines") && !b.contains("SpeakerLines"));
        v.speaker.clear();
        assert!(!json_of(|out| v.write_json(out)).contains("비밀"));
    }
}

/// 사용자 테마가 쓰는 speaker 와 가까운 이름은 그 테마를 읽어 들인 묶음에서는 보통 상자이고, 아니면 노트의 오타다.
#[test]
fn speaker_near_theme_word() {
    let dir = tree(&[("acme/theme.json", r#"{"extends":"classic"}"#), ("acme/theme.css", ".speakers { color: red }\n")]);
    let src = "# 가\n\n:::speakers\n연사 소개\n:::\n";
    for (ts, known) in [(load_check_themes(dir.path()).unwrap(), true), (builtins(), false)] {
        for (drop_notes, speaker) in [(false, false), (true, false), (false, true)] {
            let v = view_opts(src, &ts, "", Options { drop_notes, speaker, ..Options::default() });
            assert_eq!(contains(&v.html, r#"<div class="speakers""#), known || speaker);
            assert_eq!(contains(&v.html, mdoc::EXPOSED_NOTICE), !(known || speaker));
            assert_eq!(warnings(&v), if known { vec![] } else { vec![(WARN_SPEAKER_EXPOSED, 3)] });
        }
        assert_eq!(check_src(src, &ts).warnings.is_empty(), known);
    }
}

/// 본문에 나가는 발표자 노트는 오류이고, 그 렌더에는 본문 대신 안내만 있다.
#[test]
fn speaker_exposed_is_error() {
    let src = "# 가\n\n요점\n:::speaker\n비밀 글\n:::\n\n끝\n";
    let ts = builtins();
    let r = check_src(src, &ts);
    assert_eq!(r.warnings.iter().map(|w| (w.code, w.line, w.severity)).collect::<Vec<_>>(), [(WARN_SPEAKER_EXPOSED, 4, "error")]);
    for drop_notes in [false, true] {
        let v = view_opts(src, &ts, "", Options { drop_notes, ..Options::default() });
        let b = json_of(|out| v.write_json(out));
        assert!(!b.contains("비밀") && !b.contains("요점") && contains(&v.html, mdoc::EXPOSED_NOTICE) && v.toc.is_empty());
        assert_eq!(
            v.warnings.unwrap().iter().map(|w| (w.code, w.severity)).collect::<Vec<_>>(),
            [(WARN_SPEAKER_EXPOSED, "error")]
        );
    }
    let v = view_opts(src, &ts, "", Options { speaker: true, ..Options::default() });
    assert!(contains(&v.html, "비밀 글") && v.toc.len() == 1);
}

// ---- theme_test.go ----

#[test]
fn builtin_themes_shape() {
    let ts = builtins();
    let get = |n: &str| ts.get(n).unwrap().clone();
    let compact = get("컴팩트");
    assert!(compact.name == "compact" && compact.no_cover);
    let spine = get("spine");
    assert!(spine.h1_break && spine.h1_always && !spine.no_cover && spine.header[0] == "{title}");
    assert_eq!(get("모노").name, "mono");
    assert!(get("mono").no_cover && get("mono").footer[0] == "{doc-no}");
    get("bold");
    for t in ts.by_name.values() {
        let slots = [t.header.join("|"), t.footer.join("|")].concat();
        assert!(slots.contains("{page} / {pages}") && css(t).contains("--page-margin-top:"), "{}", t.name);
    }
}

/// 옛 목적 이름과 그 별칭은 받지 않는다.
#[test]
fn builtin_themes_no_legacy_names() {
    let ts = builtins();
    for n in [
        "report",
        "proposal",
        "official",
        "minutes",
        "manual",
        "gongmun",
        "default",
        "보고서",
        "제안서",
        "공문",
        "기안",
        "기안문",
        "회의록",
        "minute",
        "meeting",
        "매뉴얼",
        "절차서",
        "업무매뉴얼",
        "guide",
    ] {
        assert!(ts.get(n).is_none(), "{n}");
    }
    for (name, alias) in [("classic", "클래식"), ("bold", "볼드"), ("mono", "모노"), ("compact", "컴팩트"), ("spine", "책등")]
    {
        let t = ts.get(name).unwrap();
        assert_eq!((t.title.as_str(), t.aliases.clone()), (alias, Some(vec![alias.to_owned()])));
    }
}

#[test]
fn theme_extends() {
    let ts = load([
        (
            "base/theme.json",
            r##"{"title":"기본","tokens":{"--accent":"#111111","--ink":"#222"},"margin":{"top":"20mm"},
            "footer":{"center":"{page} / {pages}","right":"{doc-no}"},"meta":["doc-no","date"]}"##,
        ),
        ("base/theme.css", r#".cover { background: url("assets/bg.png"); }"#),
        ("base/assets/bg.png", "png"),
        (
            "acme/theme.json",
            r##"{"extends":"base","tokens":{"--accent":"#c8102e"},"logo":"assets/logo.svg","footer":{"right":""}}"##,
        ),
        ("acme/theme.css", ".cover-title { color: var(--accent); }"),
        ("acme/assets/logo.svg", "<svg/>"),
        ("acme/assets/.hidden.js", "nope"),
    ])
    .map_err(s)
    .unwrap();
    let acme = ts.get("acme").unwrap();
    let c = css(acme);
    for want in [
        "--accent: #c8102e;",
        "--ink: #222;",
        "--page-margin-top: 20mm;",
        r#"url("/_theme/base/assets/bg.png")"#,
        ".cover-title { color: var(--accent); }",
    ] {
        assert!(c.contains(want), "{want}: {c}");
    }
    // 물려받은 CSS 가 먼저다
    assert!(c.find("---- base").unwrap() < c.find("---- acme").unwrap());
    assert_eq!(acme.footer[1..], ["{page} / {pages}", ""]);
    assert_eq!(acme.logo_url, "/_theme/acme/assets/logo.svg");
    assert!(ts.asset(b"/_theme/acme/assets/.hidden.js").is_none());
    assert_eq!(ts.asset(b"/_theme/base/assets/bg.png").unwrap().read(), Some(&b"png"[..]));
    assert_eq!(acme.meta, ["doc-no", "date"]);
}

#[test]
fn theme_rejects() {
    let css = |c| vec![("x/theme.json", "{}"), ("x/theme.css", c)];
    let json = |j| vec![("x/theme.json", j)];
    for case in [
        css("body{background:url(https://evil.example/p.png)}"),
        css(r#"@import "https://evil.example/a.css";"#),
        css("body{background:url(../y/assets/a.png)}"),
        css("body{background:url(assets/none.png)}"),
        css("body{width:expression(alert(1))}"),
        json(r#"{"tokens":{"--accent":"red; } body { display:none"}}"#),
        json(r#"{"tokens":{"--bg":"url(https://evil.example/p.png)"}}"#),
        json(r#"{"tokens":{"color":"red"}}"#),
        json(r#"{"margin":{"top":"calc(1px+2px)"}}"#),
        json(r#"{"foter":{}}"#),
        json(r#"{"extends":"nope"}"#),
        vec![("x/theme.json", r#"{"extends":"y"}"#), ("y/theme.json", r#"{"extends":"x"}"#)],
        json(r#"{"extends":"x"}"#),
        json(r#"{"name":"y"}"#),
        vec![("X Y/theme.json", "{}")],
        json(r#"{"logo":"../logo.svg"}"#),
        json(r#"{"logo":"assets/logo.svg"}"#),
        json(r#"{"cover":"sometimes"}"#),
        vec![("x/theme.css", "body{}")],
    ] {
        assert!(load(case.clone()).is_err(), "{case:?}");
    }
}

#[test]
fn slide_font_size_scale_guard() {
    assert_eq!(slide_guard_problems(web::BASE_CSS).into_iter().map(s).collect::<Vec<_>>(), [""; 0]);
    no_problems(ThemeCheck::Slide);
}

/// 지문은 내용만 가른다 — 다시 불러 판(`?v=`)이 달라져도 같고, 자기나 조상의 파일 하나만 고쳐도 다르다. 프로세스를 넘어 같은지는 표본(Go 가
/// 낸 지문)이 본다.
#[test]
fn theme_hash_follows_content() {
    let base = [
        ("base/theme.json", r##"{"extends":"classic","tokens":{"--accent":"#112233"}}"##),
        ("base/assets/bg.svg", r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#),
        ("co/theme.json", r#"{"extends":"base","logo":"assets/logo.svg"}"#),
        ("co/theme.css", ".cover-title { color: red; background: url(assets/logo.svg) }"),
        ("co/assets/logo.svg", r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#),
    ];
    let hash = |change: Option<(&str, &str)>| {
        let dir = tree(&base);
        change.iter().for_each(|(p, b)| _ = dir.put(p, b));
        let (a, b) = (with_user(dir.path()), with_user(dir.path()));
        let (ta, tb) = (a.get("co").unwrap(), b.get("co").unwrap());
        assert!(a.rev != b.rev && ta.css != tb.css && ta.hash == tb.hash && !ta.hash.is_empty());
        ta.hash.clone()
    };
    let first = hash(None);
    assert_eq!(hash(None), first);
    for change in [
        ("co/theme.css", ".cover-title { color: blue; background: url(assets/logo.svg) }"),
        ("co/theme.json", r##"{"extends":"base","logo":"assets/logo.svg","tokens":{"--accent":"#c8102e"}}"##),
        ("co/assets/logo.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" width="1"/>"#),
        ("base/theme.json", r##"{"extends":"classic","tokens":{"--accent":"#445566"}}"##),
        ("base/assets/bg.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" width="2"/>"#),
    ] {
        assert_ne!(hash(Some(change)), first, "{}", change.0);
    }
}

#[test]
fn view_theme_hash() {
    let ts = builtins();
    let hashes = ["classic", "compact"].map(|n| {
        let v = view(&format!("---\ntheme: {n}\n---\n# 가\n"), "", &ts, "");
        assert_eq!(v.theme_hash, ts.get(n).unwrap().hash);
        v.theme_hash
    });
    assert!(!hashes[0].is_empty() && hashes[0] != hashes[1]);
}

// ---- themegroup_test.go ----

#[test]
fn builtin_theme_groups() {
    let ts = builtins();
    for (n, group, extends) in [
        ("classic", "basic", None),
        ("bold", "basic", None),
        ("compact", "basic", None),
        ("mono", "basic", None),
        ("spine", "basic", None),
        ("slate", "formal", Some("classic")),
        ("swiss", "formal", Some("bold")),
        ("contrast", "formal", Some("mono")),
        ("verdant", "editorial", Some("spine")),
        ("editorial", "editorial", Some("classic")),
        ("graphite", "formal", Some("classic")),
        ("hyrule", "dark", Some("")),
        ("night", "dark", Some("classic")),
    ] {
        let t = ts.get(n).unwrap();
        assert_eq!((t.group.as_str(), t.group_warning()), (group, ""), "{n}");
        assert!(extends.is_none_or(|e| e == t.extends), "{n}");
    }
}

/// group 은 물려받지 않고, 어휘 밖 값은 거부하지 않고 비운 뒤 경고한다.
#[test]
fn theme_group_load() {
    let ts = load([
        ("base/theme.json", r#"{"group":"basic"}"#),
        ("child/theme.json", r#"{"extends":"base"}"#),
        ("own/theme.json", r#"{"extends":"base","group":"vivid"}"#),
        ("fun/theme.json", r#"{"extends":"base","group":"fun"}"#),
        ("funkid/theme.json", r#"{"extends":"fun"}"#),
        ("empty/theme.json", r#"{"extends":"base","group":""}"#),
        ("caps/theme.json", r#"{"extends":"base","group":"Vivid"}"#),
        ("space/theme.json", r#"{"extends":"base","group":" vivid"}"#),
    ])
    .unwrap();
    for (n, group, warn) in [
        ("base", "basic", false),
        ("child", "", false),
        ("own", "vivid", false),
        ("fun", "", true),
        ("funkid", "", false),
        ("empty", "", false),
        ("caps", "", true),
        ("space", "", true),
    ] {
        let t = ts.get(n).unwrap();
        assert_eq!((t.group.as_str(), !t.group_warning().is_empty()), (group, warn), "{n}");
    }
    assert!(ts.get("fun").unwrap().group_warning().contains(r#""fun""#));

    // 사용자 테마도 쓸 수 없음이 되지 않고, 목록의 JSON 에서 빈 묶음은 칸이 없다
    let dir =
        tree(&[("fun/theme.json", r#"{"extends":"classic","group":"fun"}"#), ("kid/theme.json", r#"{"extends":"classic"}"#)]);
    let ts = with_user(dir.path());
    let (fun, kid) = (ts.get("fun").unwrap(), ts.get("kid").unwrap());
    assert!(fun.group.is_empty() && !fun.group_warning().is_empty() && ts.broken("fun").is_none());
    assert!(kid.group.is_empty() && kid.group_warning().is_empty());
    let info = |n: &str| {
        let list = ts.list();
        let i = list.iter().find(|i| i.name == n.as_bytes()).unwrap();
        json_of(|out| i.write_json(out))
    };
    assert!(!info("fun").contains(r#""group""#) && info("classic").contains(r#""group":"basic""#));
}

/// 안내서의 묶음 표는 코드의 어휘와 값·한글 이름·차례까지 같다.
#[test]
fn theme_group_table_matches_spec() {
    let g = spec("themes.md");
    let rows: Vec<_> = section(&g, "theme-groups")
        .lines()
        .filter_map(|l| {
            let mut cells = l.split('|').skip(1).map(str::trim);
            Some((cells.next()?.strip_prefix('`')?.strip_suffix('`')?, cells.next()?))
        })
        .collect();
    assert_eq!(rows, THEME_GROUPS.map(|g| (g.name, g.title)));
}

// ---- usertheme_test.go ----

/// 잘못된 테마는 조용히 빠지지 않고 까닭과 함께 목록에 남는다.
#[test]
fn user_theme_folder() {
    let dir = tree(&[
        (
            "good/theme.json",
            r##"{"title":"좋은 회사","extends":"classic","tokens":{"--accent":"#c8102e"},"logo":"assets/logo.svg","defaults":{"organization":"좋은회사"}}"##,
        ),
        ("good/theme.css", ".cover-title { color: var(--accent); } .page-body .stamp { border: 1pt solid var(--accent); }"),
        ("good/assets/logo.svg", r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#),
        ("good/.DS_Store", "finder"),
        ("good/assets/.x.js", "nope"),
        ("좋은회사/theme.json", r#"{"extends":"good"}"#),
        ("badjson/theme.json", r#"{"title": "#),
        ("classic/theme.json", "{}"),
        ("alias/theme.json", r#"{"aliases":["클래식"]}"#),
        ("script/theme.json", "{}"),
        ("script/assets/a.js", "alert(1)"),
        ("remote/theme.json", "{}"),
        ("remote/theme.css", ".page-body h1 { background: url(https://evil.example/p.png) }"),
        ("orphan/theme.json", r#"{"extends":"badjson"}"#),
        ("Upper/theme.json", "{}"),
        ("empty/README.md", "theme.json 없음"),
        ("chrome/theme.json", "{}"),
        ("chrome/theme.css", ".bar { display: none } body { display: none }"),
        ("uitoken/theme.json", r#"{"tokens":{"--ui-bg":"red"}}"#),
        ("big/theme.json", "{}"),
        ("big/assets/", ""),
        ("loose-file.md", "맨 위 낱 파일은 테마가 아니다"),
    ]);
    fs::File::create(dir.path().join("big/assets/f.woff2")).unwrap().set_len(64 << 20).unwrap();
    #[cfg_attr(not(unix), expect(unused_mut))]
    let mut want = vec![
        ("badjson", "theme.json"),
        ("classic", "이름이 겹침"),
        ("alias", "별칭"),
        ("script", "둘 수 없는 파일"),
        ("remote", "url("),
        ("orphan", "쓸 수 없음"),
        ("Upper", "폴더 이름"),
        ("empty", "theme.json"),
        ("big", "너무 큼"),
        ("chrome", "창 틀"),
        ("uitoken", "--ui-"),
    ];
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let at = |p: &str| dir.path().join(p);
        dir.put("link/theme.json", "{}");
        dir.put("fifo/theme.json", "{}");
        dir.put("secret.txt", "비밀");
        symlink(at("secret.txt"), at("link/assets.css")).unwrap();
        symlink(at("good"), at("linkdir")).unwrap();
        assert!(Command::new("mkfifo").arg(at("fifo/x.css")).status().unwrap().success());
        want.extend([("link", "링크"), ("linkdir", "링크"), ("fifo", "보통 파일")]);
    }
    let ts = with_user(dir.path());
    let good = ts.get("good").unwrap();
    assert!(good.user && good.title == "좋은 회사" && good.extends == "classic");
    assert!(good.logo_url.starts_with("/_theme/good/assets/logo.svg?v="));
    assert!(ts.asset(b"/_theme/good/assets/.x.js").is_none());
    let logo = || ts.asset(b"/_theme/good/assets/logo.svg").unwrap().read().unwrap();
    assert!(contains(logo(), "<svg"));
    let kid = ts.get("좋은회사").unwrap();
    assert!(kid.defaults["organization"] == "좋은회사" && !kid.logo_url.is_empty());
    assert!(!ts.get("classic").unwrap().user && ts.get("클래식").unwrap().name == "classic");
    for (name, frag) in &want {
        let why = ts.broken(name).map(s).unwrap_or_default();
        assert!(why.contains(frag), "{name}: {why:?}");
        assert!(ts.get(name).is_none() || *name == "classic", "{name}");
    }
    assert!(ts.broken("loose-file.md").is_none());
    // 내장 → 사용자 → 쓸 수 없음
    let list = ts.list();
    let names: Vec<_> = list.iter().map(|i| s(&i.name)).collect();
    let head = "bold classic compact contrast editorial graphite hyrule mono night slate spine swiss verdant good 좋은회사";
    assert_eq!(names[..15].join(" "), head);
    assert_eq!(list.len(), 15 + want.len());
    assert!(list[15..].iter().all(|i| i.user && !i.error.is_empty()));
    assert_eq!(with_user(&dir.path().join("none")).list().len(), 13);
    // 읽어 둔 것을 내준다 — 디스크가 바뀌어도 다시 읽을 때까지 그대로다
    dir.put("good/assets/logo.svg", "바뀜");
    assert!(contains(logo(), "<svg"));
    assert_ne!(user_themes_stamp(dir.path()), user_themes_stamp(&dir.path().join("none")));
}

#[test]
fn user_themes_stamp_changes() {
    let dir = TempDir::new();
    let a = user_themes_stamp(dir.path());
    dir.put("a/theme.json", "{}");
    let b = user_themes_stamp(dir.path());
    dir.put("a/theme.css", ".page-body h1 { color: red }");
    let c = user_themes_stamp(dir.path());
    assert!(a != b && b != c);
    // NTFS 는 하위 폴더의 수정 시각을 조금 늦게 고치므로 잠깐 기다려 가며 본다
    let same = || user_themes_stamp(dir.path()) == user_themes_stamp(dir.path());
    assert!((0..50).any(|_| same() || (std::thread::sleep(Duration::from_millis(10)), false).1));
}

/// 테마 CSS 는 `@scope (.page)` 안에, `@font-face` 는 밖에 있다. 벗어나거나 창 틀을 노리는 것은 거부한다.
#[test]
fn theme_css_confinement() {
    let ts = load([
        ("x/theme.json", r##"{"tokens":{"--accent":"#123456"}}"##),
        ("x/assets/f.woff2", "woff2"),
        (
            "x/theme.css",
            r#"@font-face { font-family: "Acme Sans"; src: url(assets/f.woff2) format("woff2"); font-weight: 400; font-display: block; }
/* 주석 { } 은 무시 */
.page-body h1 { position: fixed; content: "a{b}"; }
@media print { .page-body .stamp { display: none } }
.page-body .box { color: red; &:first-child { color: blue } }"#,
        ),
    ])
    .map_err(s)
    .unwrap();
    let c = css(ts.get("x").unwrap());
    let (outer, inner) = c.split_at(c.find("@scope (.page) {").unwrap());
    assert!(outer.contains("@font-face") && !inner.contains("@font-face") && !c.contains("주석") && c.trim_end().ends_with('}'));
    for want in [
        r#".page-body h1 { position: fixed; content: "a{b}"; }"#,
        "@media print {",
        ".page-body .stamp { display: none }",
        "&:first-child { color: blue }",
    ] {
        assert!(inner.contains(want), "{want}: {inner}");
    }
    assert!(outer.contains(r#"src: url("/_theme/x/assets/f.woff2") format("woff2")"#));
    assert!(outer.contains(":root {\n  --accent: #123456;"));
    assert_eq!(inner.matches('{').count(), inner.matches('}').count());

    for bad in [
        "body { display: none }",
        "html .page-body { color: red }",
        ":root { --accent: red }",
        ":scope { position: fixed }",
        "& .x { color: red }",
        "@page { margin: 0 }",
        "@layer x { .a { color: red } }",
        "@keyframes k { from { opacity: 0 } }",
        r#"@property --x { syntax: "*"; inherits: false; }"#,
        "@namespace svg url(http://www.w3.org/2000/svg);",
        r#".a { background: image-set("https://evil.example/a.png" 1x) }"#,
        r#".a { background: src("https://evil.example/a.png") }"#,
        "@import url(assets/a.css);",
        "@font-face { font-family: A; src: url(assets/f.ttf) }",
        r#"@font-face { font-family: "Pretendard"; src: url(assets/f.woff2) }"#,
        "@font-face { font-family: -apple-system; src: url(assets/f.woff2) }",
        "@font-face { font-family: A; src: url(https://evil.example/f.woff2) }",
        "@media print { @font-face { font-family: A; src: url(assets/f.woff2) } }",
        "@media print { body { display: none } }",
        "@font-face { font-family: A; src: url(assets/f.woff2); unknown-thing: 1 }",
        ".a { color: red",
        ".a { color: red } }",
        ".a",
        ".a { behavior: url(assets/f.woff2) }",
        r#".a { content: "</style>" }"#,
    ] {
        let all = [
            ("x/theme.json", "{}"),
            ("x/theme.css", bad),
            ("x/assets/f.woff2", "w"),
            ("x/assets/f.ttf", "t"),
            ("x/assets/a.css", "a"),
        ];
        assert!(load(all).is_err(), "{bad}");
    }
    let reserved = reserved_tokens().iter().map(s);
    for n in reserved.chain(["--wails-draggable", "--page-w", "--img-max-h", "--body-h"].map(String::from)) {
        assert!(check_token(&n, "red").is_err(), "{n}");
    }
}

/// 막는 이름의 목록은 `themecss` 의 시험이 고정한다.
#[test]
fn doc_font_families_reserved() {
    let css = r#"@font-face { font-family: "Malgun Gothic"; src: url(assets/x.woff2) format("woff2"); }"#;
    let dir = tree(&[("malgun/theme.json", "{}"), ("malgun/theme.css", css), ("malgun/assets/x.woff2", "w")]);
    assert!(s(with_user(dir.path()).broken("malgun").unwrap()).to_lowercase().contains("malgun gothic"));
}

#[test]
fn builtin_themes_are_scoped() {
    no_problems(ThemeCheck::Scope);
}

/// 권한을 줄인 테마 폴더. 성패와 오류 글은 Go 판을 돌려 얻은 것이다(더 많은 꼴은 `just cli-fuzz` 가 견준다).
#[cfg(unix)]
#[test]
fn locked_theme_folder() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tree(&[("d/t0/theme.json", r#"{"extends":"mono"}"#), ("d/t0/assets/a.png", "")]);
    let (root, at) = (dir.path().join("d"), dir.path().display().to_string());
    for (locked, want) in [
        ("d", format!("테마 폴더 {at}/d: openat .: permission denied")),
        ("d/t0", format!("fstatat {at}/d/t0/theme.json: permission denied")),
        ("d/t0/assets", format!("fstatat {at}/d/t0/assets/a.png: permission denied")),
    ] {
        let set = |mode| fs::set_permissions(dir.path().join(locked), fs::Permissions::from_mode(mode)).unwrap();
        set(0o444);
        let root_user = fs::read_dir(dir.path().join(locked).join(".")).is_ok(); // root 는 권한에 걸리지 않는다
        let got = load_theme_set(&builtin(), &root);
        set(0o755);
        if root_user {
            return;
        }
        assert_eq!(s(got.map_or_else(|e| e, |ts| ts.broken("t0").unwrap_or_default().to_vec())), want, "{locked}");
    }
}

#[test]
fn create_user_themes() {
    for (name, want) in
        [("ACME 보고서", "acme-보고서"), (" 잇다워크 ", "잇다워크"), ("a_b-c", "a_b-c"), ("Acme  Co", "acme-co"), ("-x-", "x")]
    {
        assert_eq!(theme_id_from_name(name).as_deref(), Ok(want), "{name}");
    }
    let long = "a".repeat(41);
    for bad in ["", "   ", "../x", "a/b", "a.b", "a:b", r"a\b", "ㅎㅎ", "---", &long, "x\0"] {
        assert!(theme_id_from_name(bad).is_err(), "{bad:?}");
    }

    let parent = TempDir::new();
    let dir = parent.path().join("themes"); // 아직 없다 — 만들 때 생긴다
    let logo = parent.put("logo.svg", r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#);
    let new = |name: &str, base: &str, accent: &str| NewTheme {
        name: name.into(),
        base: base.into(),
        accent: accent.into(),
        ..NewTheme::default()
    };
    let req =
        NewTheme { organization: "에이크미 주식회사".into(), logo: true, ..new("ACME 보고서", "classic", "#C8102E") };
    let id = create_user_theme(&dir, &with_user(&dir), &req, Some(&logo)).map_err(s).unwrap();
    assert_eq!(id, "acme-보고서");
    let ts = with_user(&dir);
    let t = ts.get(&id).unwrap_or_else(|| panic!("{:?}", ts.broken(&id).map(s)));
    assert!(t.title == "ACME 보고서" && t.extends == "classic" && !t.logo_url.is_empty());
    assert_eq!(t.defaults["organization"], "에이크미 주식회사");
    assert!(css(t).contains("--accent: #c8102e;"));
    // 문서에 organization 이 없으면 테마의 것이 표지·머리글에 쓰인다
    let r = mdoc::render("---\ntitle: 시험\ncover: true\n---\n본문\n".as_bytes(), &Options::default()).unwrap();
    let (html, header, _) = assemble(&r, t);
    assert!(contains(&html, r#"<div class="cover-org">에이크미 주식회사</div>"#) && contains(&html, r#"class="cover-logo""#));
    assert_eq!(header[0][0].text, "에이크미 주식회사");

    // 있는 것은 덮어쓰지 않는다 — 디스크에만 있는 폴더도
    let file = dir.join(&id).join("theme.json");
    let before = fs::read(&file).unwrap();
    assert!(create_user_theme(&dir, &ts, &new("acme 보고서", "mono", "#000000"), None).is_err());
    assert_eq!(fs::read(&file).unwrap(), before);
    fs::create_dir(dir.join("race")).unwrap();
    let e = create_user_theme(&dir, &ts, &new("race", "classic", "#000000"), None).unwrap_err();
    assert!(contains(&e, "덮어쓰지"));
    let org = |o: &str| NewTheme { organization: o.into(), ..new("a5", "classic", "#000000") };
    for req in [
        new("classic", "classic", "#000000"),
        new("클래식", "classic", "#000000"),
        new("a1", "nope", "#000000"),
        new("a2", &id, "#000000"),
        new("a3", "classic", "red"),
        new("a4", "classic", "#000000; } body {"),
        org("a\nb"),
        org("{title}"),
        NewTheme { logo: true, ..new("a7", "classic", "#000000") },
        new("../escape", "classic", "#000000"),
    ] {
        assert!(create_user_theme(&dir, &ts, &req, None).is_err(), "{req:?}");
    }
    assert!(create_user_theme(Path::new(""), &ts, &new("z", "classic", "#000000"), None).is_err());
    let made = |p: &Path| {
        let names = fs::read_dir(p).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
        names.collect::<BTreeSet<_>>()
    };
    assert_eq!(made(parent.path()), BTreeSet::from(["logo.svg", "themes"].map(String::from)));
    assert_eq!(made(&dir), BTreeSet::from([id, "race".into()]));

    // 로고: 그림이 아닌 것·너무 큰 것·링크는 받지 않는다
    assert!(read_logo(&logo).is_ok());
    assert!(read_logo(&parent.put("a.txt", "x")).is_err());
    let huge = parent.put("huge.png", "");
    fs::File::options().write(true).open(&huge).unwrap().set_len((2 << 20) + 1).unwrap();
    assert!(contains(&read_logo(&huge).unwrap_err(), "너무 크다"));
    #[cfg(unix)]
    {
        let link = parent.path().join("ln.svg");
        std::os::unix::fs::symlink(&logo, &link).unwrap();
        assert!(read_logo(&link).is_err());
    }
}

/// 견본 회사 테마가 로더를 통과한다 — 안내서의 예가 실제로 돈다.
#[test]
fn sample_company_theme() {
    let ts = with_user(&repo("themes/samples"));
    assert!(ts.list().iter().all(|i| i.error.is_empty()));
    assert!(ts.list().iter().any(|i| i.name == b"acme" && i.has_template));
    let t = ts.get("acme").unwrap();
    assert!(t.extends == "classic" && !t.logo_url.is_empty() && !t.defaults["organization"].is_empty() && t.fonts.is_empty());
    let c = css(t);
    let inner = &c[c.find("@scope (.page) {").unwrap()..];
    // 자기 어휘와, 바탕에서 물려받은 슬라이드 절
    assert!(inner.contains(".confidential {") && inner.contains(".slide-deco::before {"));
    assert!(Arc::ptr_eq(ts.get("에이크미").unwrap(), t));
    let v = view(&s(&t.template), "", &ts, "");
    assert_eq!((v.doc_theme.as_str(), warnings(&v)), ("acme", vec![]));
}

// ---- view_test.go ----

fn render(src: &str, theme: &str) -> View {
    view(src, "/docs/a.md", &builtins(), theme)
}

#[test]
fn assemble_cover_and_toc() {
    let src = "---\ntitle: 사업 계획\nsubtitle: 영업본부\ncover: true\ntoc: true\norganization: 잇다\ndoc-no: A-1\ndate: 2026-10-02\nclassification: 대외비\n---\n\n# 하나\n\n본문\n\n## 둘\n";
    let v = render(src, "classic");
    let mut last = 0;
    for want in [
        r#"<section class="cover">"#,
        r#"<h1 class="cover-title">사업 계획</h1>"#,
        r#"<p class="cover-subtitle">영업본부</p>"#,
        r#"<dl class="cover-meta">"#,
        r#"data-key="doc-no"><dt>문서번호</dt><dd>A-1</dd>"#,
        r#"<section class="toc-page">"#,
        r#"<h2 class="toc-title">목차</h2>"#,
        r#"<nav class="toc""#,
        r#"<div class="page-break"></div>"#,
        r#"<h1 id="하나""#,
    ] {
        let at = index(&v.html, want).unwrap_or_else(|| panic!("{want}: {}", s(&v.html)));
        assert!(at >= last, "{want}");
        last = at;
    }
    assert_eq!([v.theme, v.doc_theme, v.paper], ["classic", "", "a4"]);
}

#[test]
fn assemble_title_block_and_placed_toc() {
    let v = render("---\ntitle: 공지\ntoc: true\n수신: 각 부서장\n참조: 인사팀\n---\n\n[TOC]\n\n# 가\n", "mono");
    let html = s(&v.html);
    assert!(html.contains(
        r#"<header class="title-block"><h1 class="title">공지</h1><dl class="title-meta"><div class="meta-row" data-key="수신"><dt>수신</dt><dd>각 부서장</dd></div><div class="meta-row" data-key="참조"><dt>참조</dt><dd>인사팀</dd></div></dl>"#
    ));
    // [TOC] 로 자리를 정했으면 앞에 또 넣지 않는다
    assert!(html.matches(r#"<nav class="toc""#).count() == 1 && !html.contains("toc-page"));
    let html = s(render("---\ntitle: 공지\ncover: true\n---\n본문\n", "mono").html);
    assert!(!html.contains("cover") && html.contains("title-block"));
    let html = s(render("# 그냥\n", "classic").html);
    assert!(!html.contains("title-block") && !html.contains("cover"));
}

/// 메타 값은 글자다 — 표지·제목 블록·머리글 어디에서도 HTML 로 해석되지 않는다.
#[test]
fn assemble_escapes_meta() {
    let src = r#"---
title: '<img src=x onerror=alert(1)>"&'''
subtitle: '<script>alert(2)</script>'
cover: true
organization: '<b>조직</b>'
doc-no: '"><svg onload=alert(3)>'
수신: '<i>x</i>'
---
본문
"#;
    for theme in ["classic", "mono"] {
        let v = render(src, theme);
        let html = s(&v.html);
        for bad in ["<img src=x", "<script>", "<b>조직", "<svg", "<i>x"] {
            assert!(!html.contains(bad), "{theme} {bad}: {html}");
        }
        assert!(html.contains("&lt;img src=x onerror=alert(1)&gt;&#34;&amp;&#39;"));
        for p in v.header.iter().chain(&v.footer).flatten() {
            assert!(["", "page", "pages"].contains(&p.field));
        }
    }
}

#[test]
fn parse_slots() {
    let m = Meta {
        title: "계획서".into(),
        organization: "잇다".into(),
        doc_no: "A-7".into(),
        extra: vec![MetaField { key: "시행일".into(), value: "2026. 10. 5.".into(), list: None }],
        ..Meta::default()
    };
    for (tpl, want) in [
        ("{organization} · {title}", "잇다 · 계획서"),
        ("{page} / {pages}", "[page] / [pages]"),
        ("- {page} -", "- [page] -"),
        ("시행 {시행일}", "시행 2026. 10. 5."),
        ("{doc-no}", "A-7"),
        // 빈 값 옆 구분자를 지운다
        ("{classification} · {title}", "계획서"),
        ("{title} · {classification}", "계획서"),
        ("시행 {없는키}", ""),
        ("{classification} {page}", "[page]"),
        ("고정 글자", "고정 글자"),
        ("", ""),
        ("{<b>}", "{<b>}"),
    ] {
        let part = |p: &Part| if p.field.is_empty() { p.text.clone() } else { format!("[{}]", p.field) };
        assert_eq!(parse_slot(tpl, &m, None).iter().map(part).collect::<String>(), want, "{tpl}");
    }
}

#[test]
fn render_view_theme_pick() {
    let ts = builtins();
    let mono = "---\ntheme: mono\n---\n본문";
    let names = |v: &View| [v.theme.clone(), v.doc_theme.clone()].join(" ");
    assert_eq!(names(&view(mono, "/a/b.md", &ts, "")), "mono mono");
    assert_eq!(names(&view(mono, "/a/b.md", &ts, "bold")), "bold mono");
    let v = view("---\ntheme: nope\n---\n본문", "/a/b.md", &ts, "");
    assert!(v.theme == "classic" && warnings(&v).iter().any(|w| w.0 == WARN_UNKNOWN_THEME));
    let v = view("![a](https://example.com/a.png) ![b](images/b.png)", "/a/b.md", &ts, "");
    assert_eq!(v.remote_images, 1);
    assert!(contains(&v.html, r#"src="/_doc/images/b.png""#) && !contains(&v.html, r#"<img src="https://"#));
    let v = render_view(b"![a](https://example.com/a.png)", Path::new("/a/b.md"), "/_doc/", &ts, "", true);
    assert!(contains(&v.html, r#"src="https://example.com/a.png""#) && v.remote_images == 0 && v.remote_allowed);
    // 제목이 없으면 파일 이름
    assert_eq!((v.title, v.file_name), (b"b".to_vec(), b"b.md".to_vec()));
    assert_eq!(view("---\npapersize: a4-landscape\n---\n", "/a.md", &ts, "").paper, "a4-landscape");
}

#[test]
fn editor_tokens_only_in_app_render() {
    let v = render("```go\nfmt.Println(\"hello\")\n```\n", "");
    assert_eq!((v.editor_code_blocks.len(), v.editor_tokens.len()), (1, 0));
    assert!(!json_of(|out| v.write_json(out)).contains("editor_tokens"));
}

// ---- figuredesc_test.go ----

/// 게시용 검사(`require_figure_desc`)를 켠 렌더에만 figure-no-desc 가 실린다.
#[test]
fn figure_no_desc() {
    for on in [true, false] {
        let opts = Options { require_figure_desc: on, ..Options::default() };
        let v = view_opts("```mermaid\nflowchart LR\nA --> B\n```\n", &builtins(), "", opts);
        let n = warnings(&v).iter().filter(|w| w.0 == mdoc::WARN_FIGURE_NO_DESC).count();
        assert_eq!(n, usize::from(on));
    }
}

// ---- vocab_test.go ----

/// 회의록·절차 어휘 넷은 표준 어휘다 — 내장 테마 어디서나 경고 없이 제 클래스의 블록으로 나간다.
#[test]
fn standard_vocab_renders_in_every_builtin_theme() {
    let vocab = ["decisions", "actions", "steps", "result"];
    for c in vocab {
        assert!(mdsyntax::completions().iter().any(|i| i.kind == "container" && i.name == c), "{c}");
    }
    let src = "---\ntitle: 어휘 견본\n---\n\n:::decisions\n- 정한 것\n- 정한 것 둘\n:::\n\n:::actions\n| 할 일 | 담당 | 기한 |\n|---|---|---|\n| 보고 | 김 | 10/9 |\n:::\n\n:::steps\n1. 첫째 단계\n\n   :::result\n   보이는 화면\n   :::\n\n2. 둘째 단계\n\n   1. 하위 항목\n:::\n";
    for name in ["classic", "bold", "compact", "mono", "spine", "graphite"] {
        let v = render(src, name);
        assert_eq!((v.theme.as_str(), warnings(&v)), (name, vec![]));
        for c in vocab {
            assert!(contains(&v.html, format!(r#"<div class="{c}""#)), "{name} {c}");
        }
    }
}

#[test]
fn builtin_themes_have_no_template() {
    let ts = builtins();
    assert!(ts.list().iter().all(|i| !i.has_template) && ts.by_name.values().all(|t| t.template.is_empty()));
}

/// 회사 테마를 물려받으면 그 서식도 물려받는다.
#[test]
fn template_inherits_from_company_theme() {
    fn copy(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for e in fs::read_dir(from).unwrap().map(Result::unwrap) {
            let to = to.join(e.file_name());
            if e.path().is_dir() { copy(&e.path(), &to) } else { _ = fs::copy(e.path(), to).unwrap() }
        }
    }
    let dir = tree(&[("child/theme.json", r#"{"extends":"acme"}"#), ("plain/theme.json", r#"{"extends":"classic"}"#)]);
    copy(&repo("themes/samples/acme"), &dir.path().join("acme"));
    let list = with_user(dir.path()).list();
    let user: Vec<_> = list.iter().filter(|i| i.user).map(|i| (s(&i.name), i.has_template, s(&i.error))).collect();
    let want = [("acme", true), ("child", true), ("plain", false)];
    assert_eq!(user, want.map(|(n, t)| (n.to_owned(), t, String::new())));
}
