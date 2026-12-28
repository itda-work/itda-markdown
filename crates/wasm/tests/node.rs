//! 만든 wasm 을 node 에서 돌려 네이티브 Rust 판과 견준다. Go 판의 `TestWasmMatchesNative`·`TestViewerLoaderAndSource` 를 옮기고, 표본의
//! 원문과 죽은 뒤의 다음 부름을 더한 것이다. 네이티브는 QuickJS 로, wasm 은 페이지의 Temml 로 수식을 그리므로 두 길이 여기서 묶인다.
//!
//! wasm 을 먼저 만들어야 해서 보통은 건너뛴다. `just rs-wasm-test` 가 만들고 돌린다. node 가 없으면 실패한다.

use std::path::{Path, PathBuf};
use std::process::Command;

use mdoc::{FolderMeta, Options};
use page::{CssMode, Themes, builtin_themes, render_view_opts};
use port_samples::{Value, json, load, text};

fn repo(p: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(p).canonicalize().unwrap_or_else(|e| panic!("{p}: {e}"))
}

fn read(p: &str) -> String {
    std::fs::read_to_string(repo(p)).unwrap()
}

/// 시험마다 새로 만들고 끝나면 지우는 폴더.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("itda-wasm-{name}-{}", std::process::id()));
        std::fs::create_dir(&p).unwrap();
        Dir(p)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn node(args: &[&Path]) {
    let out = Command::new("node").args(args).output().expect("node 가 필요하다");
    assert!(out.status.success(), "node 실행 실패\n{}", String::from_utf8_lossy(&out.stderr));
}

/// 사례를 차례대로 한 인스턴스에서 돌린다.
fn run(built: &str, cases: &[Value]) -> Vec<Value> {
    let dir = Dir::new(&format!("{built}-{}", cases.len()));
    let (input, out) = (dir.0.join("cases.jsonl"), dir.0.join("out.jsonl"));
    std::fs::write(&input, cases.iter().map(|c| format!("{c}\n")).collect::<String>()).unwrap();
    node(&[&repo("crates/wasm/tests/run.cjs"), &repo(&format!("build/{built}")), &input, &out]);
    let out: Vec<Value> =
        std::fs::read_to_string(out).unwrap().lines().map(|l| l.parse().unwrap_or_else(|e| panic!("{e}: {l:.200}"))).collect();
    assert_eq!(out.len(), cases.len());
    out
}

fn out(v: &Value) -> &str {
    v["out"].as_str().unwrap_or_else(|| panic!("글이 아님: {v}"))
}

/// 두 판에서 다를 수밖에 없는 값을 뺀 View JSON: 렌더 시각(`version`), 프로세스에서 테마 묶음을 푼 횟수(`theme_rev`), 글꼴이 있는 테마의
/// 지문(`theme_hash` — wasm 에는 글꼴이 없다, `crates/themes`).
fn comparable(view: &str) -> String {
    let mut v = view.to_owned();
    let mut cut = |key: &str| {
        let at = v.rfind(key).unwrap_or_else(|| panic!("{key} 이 없음: {view}")) + key.len();
        let n = v[at..].find(|c: char| !c.is_ascii_hexdigit()).unwrap();
        v.replace_range(at..at + n, "");
    };
    cut("\"version\":");
    cut("\"theme_rev\":");
    if ["editorial", "hyrule"].iter().any(|t| view.contains(&format!("\"theme\":\"{t}\""))) {
        cut("\"theme_hash\":\"");
    }
    v
}

#[derive(Clone, Default)]
struct Native {
    theme: String,
    allow: bool,
    drop: bool,
    folder: Vec<FolderMeta>,
}

impl Native {
    fn view(&self, ts: &Themes, src: &str) -> String {
        let o = Options { allow_remote_images: self.allow, drop_notes: self.drop, ..Options::default() };
        let mut b = Vec::new();
        render_view_opts(src.as_bytes(), Path::new(""), ts, &self.theme, o, Some(self.folder.clone())).write_json(&mut b);
        String::from_utf8(b).unwrap()
    }

    fn opts(&self) -> Value {
        let folder: Vec<_> = self.folder.iter().map(|f| json!({"rel": f.rel, "yaml": str(&f.yaml), "err": f.err})).collect();
        json!({"theme": self.theme, "allowRemoteImages": self.allow, "dropNotes": self.drop, "folderMeta": folder})
    }
}

fn str(b: &[u8]) -> &str {
    std::str::from_utf8(b).unwrap()
}

/// 다른 첫 자리의 앞뒤.
fn first_diff(want: &str, got: &str) -> Option<String> {
    let n = want.bytes().zip(got.bytes()).position(|(a, b)| a != b).unwrap_or(want.len().min(got.len()));
    let near = |s: &str| String::from_utf8_lossy(&s.as_bytes()[n.saturating_sub(80)..s.len().min(n + 160)]).into_owned();
    (want != got).then(|| format!("\n  네이티브 …{}\n  wasm     …{}", near(want), near(got)))
}

/// 엔진이 문법 오류가 아닌 것을 던졌을 때의 경고. 따로 적어 문장이 바뀌면 이 시험이 알린다.
const INTERNAL: &str = "수식을 그리지 않고 원문 그대로 둠: 수식 엔진 내부 오류(Temml 이 문법 오류가 아닌 예외를 냄)";

/// 사례 하나에서 볼 것.
enum Want {
    /// 네이티브와 같다
    Same(Native),
    /// 네이티브와 같고 HTML 에 이 글이 있다
    Has(Native, &'static str),
    /// 네이티브와 같고 엔진 내부 오류의 경고가 이만큼 있다
    Internal(usize),
    /// 네이티브와 같고 적용한 폴더 파일이 이것이다(가까운 것부터)
    Folder(Native, Value),
    /// View 의 error 칸에 이 글이 있다
    Error(&'static str),
    /// 수식 경고에 이 글이 있고 수식은 그려지지 않았다
    Warn(&'static str),
}

fn folder(rel: &str, yaml: &str, err: &str) -> FolderMeta {
    FolderMeta { rel: rel.to_owned(), yaml: yaml.as_bytes().to_vec(), err: err.to_owned() }
}

/// Go 판 `wasm_test.go` 의 사례 모두.
fn go_cases() -> Vec<(&'static str, Value, Want)> {
    let render = |src: &str| json!({"fn": "render", "args": [src]});
    let with = |src: &str, opts: Value| json!({"fn": "render", "args": [src, opts]});
    let swapped = |src: &str, temml: &str| json!({"fn": "render", "args": [src], "temml": temml});
    let plain = Native::default;
    let themed = |t: &str| Native { theme: t.to_owned(), ..plain() };
    let doc = |name: &str| read(&format!("mdoc/testdata/{name}.md"));
    let (report, math) = (doc("report"), doc("math"));
    let remote = "# 제목\n\n![그림](https://example.com/a.png)\n";
    let near = Native {
        folder: vec![
            folder("../_metadata.yml", "theme: mono\norganization: 잇다\nlist-style: gaejosik\n", ""),
            folder("_metadata.yml", "slides:\n  ratio: \"4:3\"\npaper-size: a5\n", ""),
        ],
        ..plain()
    };
    // 읽지 못한 파일·깨진 YAML·매핑 아님은 그 파일만 건너뛴다. 문서 frontmatter 가 폴더 값을 덮는다
    let broken = Native {
        folder: vec![
            folder("../../_metadata.yml", "", "파일이 너무 큼(64KB 넘음)"),
            folder("../_metadata.yml", "theme: [\n", ""),
            folder("sub/../_metadata.yml", "- a\n", ""),
            folder("_metadata.yml", "theme: mono\nauthor: 홍길동\n", ""),
        ],
        ..plain()
    };
    let (near_opts, broken_opts) =
        (json!({"folderMeta": near.opts()["folderMeta"]}), json!({"folderMeta": broken.opts()["folderMeta"]}));
    let errors = [
        r"모르는 명령 $\foo{x}$",
        r"모르는 정의 $\undefinedthing$",
        r"문법 $\frac{a}$ 와 $\left( x$ 와 $a}$",
        r"환경 $\begin{foo}x\end{foo}$",
        r"블록 전용 $\begin{align}a&=b\end{align}$",
        r"재귀 $\def\a{\a}\a$",
        r"막힘 $\href{https://x.y}{z}$ $\url{https://x.y}$ $\color{red}{x}$ $\includegraphics{a.png}$ $\htmlClass{a}{b}$ $\tag{1}$",
        r"큰 길이 $\rule{100em}{1em}$ $\hspace{50em}$",
        r"누수 $\gdef\leakw{Q}\leakw$ 다음 $\leakw$",
        "",
        "$$",
        r"\begin{aligned} a &= \sum_{i=1}^{n} \mathbb{R}_i \\ b &= \text{한글} \end{aligned}",
        "$$",
        "",
        "```math",
        r"\begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix}",
        "```",
    ]
    .join("\n\n");
    let late = "수식 $y^{17}+\\omega$\n";
    let drawn = || Want::Has(plain(), "<math");
    vec![
        ("report", render(&report), Want::Same(plain())),
        ("charts", render(&doc("charts")), Want::Same(plain())),
        ("diagram", render(&doc("diagram")), Want::Same(plain())),
        ("math", render(&math), drawn()),
        ("gongmun", render(&doc("gongmun")), Want::Same(plain())),
        ("charts-guide", render(&read("spec/samples/charts-guide.md")), Want::Same(plain())),
        ("객체 옵션", with(&report, json!({"theme": "mono"})), Want::Same(themed("mono"))),
        ("JSON 옵션", with(&math, json!(r#"{"theme":"spine"}"#)), Want::Same(themed("spine"))),
        ("원격 그림 허용", with(remote, json!({"allowRemoteImages": true})), Want::Same(Native { allow: true, ..plain() })),
        ("원격 그림 기본", render(remote), Want::Same(plain())),
        (
            "노트 빼기",
            with("---\nslides: true\n---\n\n# 하나\n\n본문 $a+b$\n\n:::notes\n노트 $c^2$\n:::\n", json!({"dropNotes": true})),
            Want::Same(Native { drop: true, ..plain() }),
        ),
        ("모르는 테마", render("---\ntheme: nope\n---\n\n본문\n"), Want::Same(plain())),
        ("폴더 기본값", with("# 제목\n\n본문\n", near_opts), Want::Folder(near, json!(["_metadata.yml", "../_metadata.yml"]))),
        (
            "폴더 기본값, 건너뛰는 파일",
            with("---\ntheme: spine\n---\n\n# 제목\n", json!(broken_opts.to_string())),
            Want::Folder(broken, json!(["_metadata.yml"])),
        ),
        ("폴더 기본값 빈 목록", with("# 제목\n", json!({"folderMeta": []})), Want::Folder(plain(), Value::Null)),
        ("Temml 실행 오류", render("위첨자 없음 $x^$ 와 $\\operatorname{__proto__}$ 와 $y_$\n"), Want::Internal(3)),
        ("수식 오류", render(&errors), drawn()),
        // 엔진이 없거나 틀린 것. 엔진 오류는 기억하지 않아, 되돌린 뒤 같은 원문이 그려진다
        ("temml 없음", swapped(late, "none"), Want::Warn("globalThis.temml 이 없음")),
        ("temml 뒤에 올림", render(late), drawn()),
        ("renderToString 이 함수가 아님", swapped("$q_{1}$\n", "notFunc"), Want::Warn("temml.renderToString 이 함수가 아님")),
        ("글자를 돌려주지 않음", swapped("$q_{2}$\n", "nonString"), Want::Warn("renderToString 이 글자를 돌려주지 않음")),
        ("숫자를 던짐", swapped("$q_{4}$\n", "throwNumber"), Want::Warn(INTERNAL)),
        ("숫자를 던진 뒤", render("$q_{4}$\n"), drawn()),
        ("원형 없는 객체를 던짐", swapped("$q_{5}$\n", "throwBare"), Want::Warn(INTERNAL)),
        ("원형 없는 객체를 던진 뒤", render("$q_{5}$\n"), drawn()),
        ("글자를 던짐", swapped("$q_{3}$\n", "throwString"), Want::Warn(INTERNAL)),
        ("글자를 던진 뒤", render("$q_{3}$\n"), drawn()),
        ("Temml 아닌 Error", swapped("$q_{6}$\n", "throwError"), Want::Warn(INTERNAL)),
        ("Temml 아닌 Error 뒤", render("$q_{6}$\n"), drawn()),
        ("ParseError 꼴", swapped("$q_{7}$\n", "throwParse"), Want::Warn("지원하지 않는 명령 \\zzparse")),
        // Go 판은 이때 JS 예외가 부른 쪽까지 나간다
        ("읽으면 던지는 renderToString", swapped("$q_{8}$\n", "throwGetter"), Want::Warn("temml.renderToString 이 함수가 아님")),
        ("모르는 옵션 키", with("본문\n", json!({"thme": "mono"})), Want::Error("옵션을 읽지 못함")),
        (
            "folderMeta 안의 모르는 키",
            with("본문\n", json!({"folderMeta": [{"rel": "_metadata.yml", "yml": "theme: mono"}]})),
            Want::Error("옵션을 읽지 못함"),
        ),
        ("folderMeta 꼴 틀림", with("본문\n", json!({"folderMeta": "theme: mono"})), Want::Error("옵션을 읽지 못함")),
        ("깨진 JSON 옵션", with("본문\n", json!("{")), Want::Error("옵션을 읽지 못함")),
        ("JSON 뒤 글자", with("본문\n", json!(r#"{"theme":"mono"} 쓰레기"#)), Want::Error("JSON 값 뒤에 글자가 남음")),
        ("숫자 옵션", with("본문\n", json!(5)), Want::Error("옵션은 객체나 JSON 문자열이다")),
        ("글자가 아닌 원문", json!({"fn": "render", "args": [1]}), Want::Error("첫 인자는 원문 문자열이다")),
    ]
}

#[test]
#[ignore = "just rs-wasm-test"]
fn matches_native() {
    let ts = builtin_themes().unwrap();
    let list = go_cases();
    let mut cases: Vec<Value> = list.iter().map(|(_, c, _)| c.clone()).collect();
    let mut css = Vec::new();
    for t in ts.list() {
        let name = str(&t.name);
        for unscoped in [false, true] {
            cases.push(json!({"fn": "themeCSS", "args": [name, {"unscoped": unscoped}]}));
            css.push(json!(str(&ts.get(name).unwrap().style_sheet(CssMode { unscoped, ..CssMode::default() }))));
        }
    }
    cases.push(json!({"fn": "themeCSS", "args": ["nope"]}));
    cases.push(json!({"fn": "themeCSS", "args": ["classic", {"bad": 1}]}));
    css.extend([Value::Null, Value::Null]);
    cases.push(json!({"fn": "themes", "args": []}));
    cases.push(json!({"fn": "version", "args": []}));
    let got = run("web-rs", &cases);

    let mut bad = Vec::new();
    for ((name, c, want), g) in list.iter().zip(&got) {
        let src = c["args"][0].as_str().unwrap_or_default();
        let view: Value = out(g).parse().unwrap();
        let html = view["html"].as_str().unwrap();
        let mut same = |n: &Native| {
            if let Some(d) = first_diff(&comparable(&n.view(&ts, src)), &comparable(out(g))) {
                bad.push(format!("{name}: 네이티브와 다름{d}"));
            }
        };
        match want {
            Want::Same(n) => same(n),
            Want::Has(n, s) => {
                same(n);
                assert!(html.contains(s), "{name}: {s} 가 없음");
            }
            Want::Internal(n) => {
                same(&Native::default());
                assert_eq!(out(g).matches(INTERNAL).count(), *n, "{name}");
            }
            Want::Folder(n, applied) => {
                same(n);
                assert_eq!(&view["folder_meta"], applied, "{name}");
            }
            Want::Error(e) => assert!(view["error"].as_str().unwrap().contains(e), "{name}: {}", view["error"]),
            Want::Warn(w) => {
                let warned = |v: &Value| v["Code"] == "math" && v["Message"].as_str().unwrap().contains(w);
                assert!(view["warnings"].as_array().unwrap().iter().any(warned), "{name}: {}", view["warnings"]);
                assert!(!html.contains("<math"), "{name}: 수식이 그려짐");
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    let rest = &got[list.len()..];
    for ((c, w), g) in cases[list.len()..].iter().zip(&css).zip(rest) {
        assert!(g["out"] == *w, "테마 CSS 가 다름: {c}");
    }
    let mut want = Vec::new();
    gostd::json::list(&mut want, Some(&ts.list()), |b, t| t.write_json(b));
    assert_eq!(out(&rest[css.len()]), str(&want));
    let version = &rest[css.len() + 1]["out"];
    // git 이 없는 곳에서 만들면 commit 은 비어 있다
    assert!(!version["go"].as_str().unwrap().is_empty() && version["commit"].is_string(), "{version}");
}

/// 표본의 원문을 테마와 옵션을 돌려 가며 그린다.
#[test]
#[ignore = "just rs-wasm-test"]
fn samples_match_native() {
    let ts = builtin_themes().unwrap();
    let names: Vec<String> = ts.list().iter().map(|t| str(&t.name).to_owned()).collect();
    let mut srcs: Vec<String> =
        ["mdoc.Render", "page.RenderViewOpts"].iter().flat_map(|f| load(f)).filter_map(|s| text(&s.args[0])).collect();
    srcs.sort();
    srcs.dedup();
    assert!(srcs.len() > 3000, "{}", srcs.len());
    let opts = |i: usize| Native {
        theme: if i.is_multiple_of(2) { String::new() } else { names[i / 2 % names.len()].clone() },
        allow: i.is_multiple_of(5),
        drop: i.is_multiple_of(7),
        folder: if i.is_multiple_of(11) { vec![folder("_metadata.yml", "theme: mono\nslides: true\n", "")] } else { Vec::new() },
    };
    let cases: Vec<Value> = srcs.iter().enumerate().map(|(i, s)| json!({"fn": "render", "args": [s, opts(i).opts()]})).collect();
    let got = run("web-rs", &cases);
    let bad: Vec<String> = srcs
        .iter()
        .zip(&got)
        .enumerate()
        .filter_map(|(i, (src, g))| {
            let d = first_diff(&comparable(&opts(i).view(&ts, src)), &comparable(out(g)))?;
            Some(format!("{:?}{d}", src.chars().take(100).collect::<String>()))
        })
        .collect();
    println!("원문 {}개", srcs.len());
    assert!(bad.is_empty(), "{}개 가운데 {}개가 다름\n{}", srcs.len(), bad.len(), bad[..bad.len().min(10)].join("\n"));
}

/// 깊이 겹친 글이 wasm 의 스택(1MB)을 넘지 않는다. Go 판의 wasm 은 이 가운데 YAML 흐름 목록에서 죽는다(9,000겹에서 확인).
#[test]
#[ignore = "just rs-wasm-test"]
fn deep_input() {
    const N: usize = 20_000;
    let nest = |open: &str, close: &str| format!("{}a{}\n", open.repeat(N), close.repeat(N));
    let srcs = [
        nest(">", ""),
        nest("- ", ""),
        nest("[", "](b)"),
        nest("![", "](b)"),
        nest("[", "]{.x}"),
        nest("*a **b ", " b** a*"),
        nest("$\\frac{1}{", "}$"),
        format!("---\nx: {}---\n\n본문\n", nest("[", "]")),
        format!("---\n{}\n---\n\n본문\n", (0..1500).map(|i| format!("{}a:\n", " ".repeat(i))).collect::<String>()),
        format!("```json\n{}```\n", nest("[", "]")),
        format!("```js\n{}```\n", nest("`${", "}`")),
    ];
    let cases: Vec<Value> = srcs.iter().map(|s| json!({"fn": "render", "args": [s]})).collect();
    let got = run("web-rs", &cases);
    // 네이티브는 넉넉한 스택에서 그린다
    let native = move || srcs.map(|s| comparable(&Native::default().view(&builtin_themes().unwrap(), &s)));
    let want = std::thread::Builder::new().stack_size(256 << 20).spawn(native).unwrap().join().unwrap();
    for (i, (w, g)) in want.iter().zip(&got).enumerate() {
        assert!(first_diff(w, &comparable(out(g))).is_none(), "{i}번째가 다름: {}", first_diff(w, &comparable(out(g))).unwrap());
    }
}

/// 렌더하다 죽으면 그 부름만 Go 판의 꼴로 실패하고, 다음 부름은 새 인스턴스에서 된다. 일부러 죽는 길을 넣은 판으로 본다.
#[test]
#[ignore = "just rs-wasm-test"]
fn recovers_after_panic() {
    let src = "# 제목\n\n본문 $a^2$\n";
    let good = json!({"fn": "render", "args": [src]});
    let mut cases = Vec::new();
    for fail in ["panic", "index", "stack"] {
        for (name, args) in [("render", json!([src])), ("themes", json!([])), ("themeCSS", json!(["classic"]))] {
            cases.push(json!({"fn": name, "args": args, "fail": fail}));
            cases.push(good.clone());
        }
    }
    // 잇달아 죽어도 된다
    for _ in 0..20 {
        cases.push(json!({"fn": "render", "args": [src], "fail": "panic"}));
    }
    cases.push(good);
    let want = comparable(&Native::default().view(&builtin_themes().unwrap(), src));
    for (c, g) in cases.iter().zip(run("web-rs-fail", &cases)) {
        match (c["fail"].as_str(), c["fn"].as_str().unwrap()) {
            (None, _) => assert_eq!(comparable(out(&g)), want),
            (Some(_), "themes") => assert_eq!(out(&g), "[]"),
            (Some(_), "themeCSS") => assert!(g["thrown"].is_null() && g["out"].is_null(), "{g}"),
            (Some(how), _) => {
                let view: Value = out(&g).parse().unwrap();
                let why = view["error"].as_str().unwrap();
                match how {
                    "panic" => assert_eq!(why, "렌더하지 못함: 일부러 냄 7"),
                    "index" => assert!(why.contains("index out of bounds"), "{why}"),
                    _ => assert!(why.starts_with("렌더하지 못함: "), "{why}"),
                }
                assert_eq!((&view["html"], &view["warnings"]), (&json!(""), &json!([])));
            }
        }
    }
    // 배포물은 같은 글을 적어도 죽지 않는다
    let got = run("web-rs", &cases[..2]);
    assert!(got.iter().all(|g| comparable(out(g)) == want));
}

/// 시계가 멈춰 있어도, 그 사이 인스턴스를 새로 만들어도 렌더 시각은 오른다. 받는 쪽처럼 JS 의 수(f64)로 견준다.
#[test]
#[ignore = "just rs-wasm-test"]
fn version_rises_across_instances() {
    let now = 1_800_000_000_000_u64;
    // 본문에 같은 글이 있어도 렌더 시각만 바뀐다
    let src = "# 제목\n\n본문 ,\"theme_rev\":1 \"version\":2\n";
    let good = json!({"fn": "render", "args": [src], "now": now});
    let bad = json!({"fn": "render", "args": [src], "now": now, "fail": "panic"});
    let wrong = json!({"fn": "render", "args": [src, "{"], "now": now});
    let cases = [&good, &good, &good, &bad, &good, &good, &wrong, &bad, &good].map(Value::clone);
    let got = run("web-rs-fail", &cases);
    let views: Vec<Value> = got.iter().map(|g| out(g).parse().unwrap()).collect();
    let (failed, drawn): (Vec<_>, Vec<_>) = views.iter().partition(|v| v["error"].is_string());
    assert_eq!((failed.len(), drawn.len()), (3, 6));
    assert!(failed.iter().all(|v| v["version"] == 0));
    let at: Vec<f64> = drawn.iter().map(|v| v["version"].as_f64().unwrap()).collect();
    assert!(at[0] == now as f64 * 1e6 && at.is_sorted_by(|a, b| a < b), "{at:?}");
    let want = comparable(&Native::default().view(&builtin_themes().unwrap(), src));
    assert!(got.iter().map(|g| comparable(out(g))).zip(&views).all(|(g, v)| v["error"].is_string() || g == want));
}

/// 옵션을 글로 바꾸다 무엇이 던져져도 부른 쪽에는 정해진 꼴로 돌아간다.
#[test]
#[ignore = "just rs-wasm-test"]
fn odd_thrown_values() {
    let list = [("throwBare", "<undefined>"), ("throwMessage", "<undefined>"), ("throwText", "글")];
    let case = |f: &str, mode: &str| json!({"fn": f, "args": ["classic"], "opts": mode});
    let cases: Vec<Value> = list.iter().flat_map(|(mode, _)| [case("render", mode), case("themeCSS", mode)]).collect();
    for ((mode, want), got) in list.iter().zip(run("web-rs", &cases).chunks(2)) {
        let view: Value = out(&got[0]).parse().unwrap_or_else(|e| panic!("{mode}: {e}: {}", got[0]));
        assert_eq!(view["error"], format!("렌더하지 못함: JavaScript error: {want}"), "{mode}");
        assert!(got[1]["thrown"].is_null() && got[1]["out"].is_null(), "{mode}: {}", got[1]);
    }
}

/// 주소를 풀 수 없는 문서의 스크립트 안에서도 인스턴스를 새로 만든다.
#[test]
#[ignore = "just rs-wasm-test"]
fn recovers_inside_srcdoc_script() {
    let cases = [
        json!({"fn": "render", "args": ["본문"], "fail": "panic", "srcdoc": true}),
        json!({"fn": "render", "args": ["본문"], "srcdoc": true}),
        json!({"fn": "themes", "args": [], "srcdoc": true}),
    ];
    let got = run("web-rs-fail", &cases);
    let views: Vec<Value> = got.iter().map(|g| out(g).parse().unwrap()).collect();
    assert_eq!(views[0]["error"], "렌더하지 못함: 일부러 냄 7");
    assert!(views[1]["error"].is_null() && views[1]["html"].as_str().unwrap().contains("본문"), "{}", views[1]);
    assert!(!views[2].as_array().unwrap().is_empty());
}

/// Go 판의 뷰어 시험(`viewer.cjs`)을 고치지 않고 Rust 판의 로더와 wasm 으로 돌린다. 그 시험이 `wasm_exec.js` 를 올리는 자리에 이음매를,
/// `web/viewer/itda-markdown.js` 자리에 Rust 판의 로더를 둔다.
#[test]
#[ignore = "just rs-wasm-test"]
fn viewer() {
    let dir = Dir::new("viewer");
    let (root, built) = (&dir.0, repo("build/web-rs"));
    std::fs::create_dir_all(root.join("web/viewer")).unwrap();
    std::fs::create_dir_all(root.join("mdoc/testdata")).unwrap();
    std::fs::copy(repo("mdoc/testdata/report.md"), root.join("mdoc/testdata/report.md")).unwrap();
    for f in ["share.js", "viewer/viewer.js"] {
        std::fs::copy(repo("web").join(f), root.join("web").join(f)).unwrap();
    }
    std::fs::copy(built.join("itda-markdown-rs.js"), root.join("web/viewer/itda-markdown.js")).unwrap();
    let samples: Vec<Value> = ["mdoc/testdata/report.md", "mdoc/testdata/math.md", "spec/samples/charts-guide.md"]
        .iter()
        .map(|p| json!({"name": p.rsplit('/').next(), "path": repo(p).to_str()}))
        .collect();
    let (list, result) = (root.join("samples.json"), root.join("out.json"));
    std::fs::write(&list, json!(samples).to_string()).unwrap();
    node(&[
        &repo("cmd/itda-markdown-wasm/testdata/viewer.cjs"),
        &built.join("itda-markdown-bindgen.js"),
        &built.join("temml.min.js"),
        &built.join("itda-markdown.wasm"),
        &root.join("web"),
        &list,
        &result,
    ]);
    let got: Value = std::fs::read_to_string(result).unwrap().parse().unwrap();
    let checks = got["checks"].as_array().unwrap();
    assert!(checks.len() >= 30, "검사가 {}개뿐 — viewer.cjs 가 중간에 멈췄다", checks.len());
    let bad: Vec<_> = checks.iter().filter(|c| c["ok"] != true).collect();
    assert!(bad.is_empty(), "{bad:#?}");
    assert_eq!(got["samples"].as_array().unwrap().len(), samples.len());
    for s in got["samples"].as_array().unwrap() {
        assert!(s["view"]["error"].is_null() && s["view"]["html"].as_str().unwrap().len() >= 500, "{}", s["name"]);
    }
}

/// 옵션 글의 오류 문구. 기대값은 Go 판 wasm 이 낸 것이다(`porting/wasmcmp` 가 지어낸 옵션으로 더 견준다).
#[test]
fn option_errors() {
    for (opts, want) in [
        ("", "EOF"),
        ("{", "unexpected EOF"),
        ("[]", "json: cannot unmarshal array into Go value of type main.renderOpts"),
        (r#"{"theme":5}"#, "json: cannot unmarshal number into Go struct field renderOpts.theme of type string"),
        (r#"{"dropNotes":"x"}"#, "json: cannot unmarshal string into Go struct field renderOpts.dropNotes of type bool"),
        (r#"{"thme":1}"#, r#"json: unknown field "thme""#),
        (
            r#"{"folderMeta":{}}"#,
            "json: cannot unmarshal object into Go struct field renderOpts.folderMeta of type []main.folderMetaOpt",
        ),
        ("{} x", "JSON 값 뒤에 글자가 남음"),
    ] {
        let view: Value = wasm::render("본문", Some(opts)).parse().unwrap();
        assert_eq!(view["error"], format!("옵션을 읽지 못함: {want}"), "{opts}");
    }
    assert_eq!(wasm::theme_css("classic", Some("{}")), wasm::theme_css("classic", None));
    assert_eq!(wasm::theme_css("classic", Some(r#"{"bad":1}"#)), None);
}
