//! 「화면」과 「원천」의 경계, 웹 뷰어(web/viewer)의 글을 보는 시험(Go 판 `viewer_test.go`·`notes_style_test.go`).

use std::collections::BTreeSet;

use testkit::{assert_has, assert_lacks, assert_order, at, css_rules, cut, node, re, read, strip_css_comments};

/// `//` 주석 줄과 줄 끝의 ` // …` 주석을 뺀다.
fn strip_comments(s: &str) -> String {
    let tail = re(r"\s// .*$");
    let lines = s.split('\n').filter(|l| !l.trim().starts_with("//"));
    lines.map(|l| tail.replace_all(l, "")).collect::<Vec<_>>().join("\n")
}

const SCREEN: &str = "\n  // ---- 화면\n";

/// 화면은 호스트와 직접 잇지 않는다 — 요청·스트림·저장소·서버 주소는 hostSource 안에만 있다.
#[test]
fn screen_has_no_host_io() {
    let src = read("web/share.js");
    assert_order("share.js", &src, &["\n  function hostSource(base, w) {\n", SCREEN]);
    let screen = strip_comments(&src[at(&src, SCREEN)..]);
    let bad = [
        "fetch(",
        "EventSource",
        "view.json",
        "/events",
        "sessionStorage",
        "location.",
        "_/_theme",
        "XMLHttpRequest",
        "WebSocket",
        "sendBeacon",
    ];
    assert_lacks("share.js 화면", &screen, &bad);
    // 화면이 원천을 쓰는 길은 attach 와 applyTheme·stop·start 뿐이다
    assert_eq!(screen.matches("linked.").count(), 3);
    // 탭 제목 두 곳은 원천의 tabTitle 을 넘기고, 제목을 쓰는 곳은 그 둘과 문서를 받기 전뿐이다
    assert_eq!(screen.matches(", app, source.tabTitle);").count(), 2);
    assert_eq!(screen.matches("document.title =").count(), 3);
    // 차례: attach 는 render 정의 앞, start 는 확장 시작·ResizeObserver 뒤의 맨 끝 문장, stop 은 state.ended = true 바로 뒤
    assert_order("화면", &screen, &["source.attach(", "async function render("]);
    let start = at(&screen, "  linked.start();\n})();");
    assert_eq!(screen[start..].trim(), "linked.start();\n})();");
    assert!(at(&screen, "extInit(") < start && screen.rfind("new ResizeObserver(").is_some_and(|i| i < start));
    let ended = cut(&screen, "function showEnded(", "\n  }\n");
    assert_has("showEnded", ended, &["state.ended = true;\n    linked.stop();"]);
}

/// 원천 고르기와 공유 화면의 원천.
#[test]
fn source_pick_and_host() {
    if let Some(n) = node() {
        n.web(&["testdata/share_source.cjs"]).prints("SOURCE OK");
    }
}

/// 뷰어·공유 화면은 share.js 화면이 찾는 자리를 모두 갖는다. 뷰어의 CSP 지시어는 이 목록 그대로다.
#[test]
fn page_matches_screen() {
    let js = read("web/share.js");
    let screen = &js[at(&js, SCREEN)..];
    let find = re(r#"[^.]\$\("([a-z-]+)"\)"#);
    let ids: BTreeSet<_> = find.captures_iter(screen).map(|m| format!("id=\"{}\"", &m[1])).collect();
    assert!(ids.len() >= 15, "{ids:?}");
    let ids: Vec<_> = ids.iter().map(String::as_str).collect();
    let page = read("web/viewer/index.html");
    assert_has("viewer/index.html", &page, &ids);
    assert_has("share.html", &read("web/share.html"), &ids);

    // data-base 가 있으면 share.js 가 공유 서버 원천을 쓴다
    let body = re("<body[^>]*>").find(&page).expect("body").as_str();
    assert!(!body.contains("data-base"), "{body}");
    assert_order("viewer/index.html", &page, &[r#"<script src="viewer.js""#, r#"<script src="share.js""#]);
    let csp = re(r#"http-equiv="Content-Security-Policy" content="([^"]*)""#).captures(&page).expect("meta CSP");
    let got: Vec<_> = csp[1].split(';').map(str::trim).filter(|d| !d.is_empty()).collect();
    let want = [
        "default-src 'none'",
        "script-src 'self' 'wasm-unsafe-eval'",
        "style-src 'self' blob:",
        "img-src data: blob:",
        "font-src 'self'",
        "connect-src 'self'",
        "base-uri 'none'",
        "form-action 'none'",
    ];
    assert_eq!(got, want);
    assert_has("viewer/index.html", &page, &[r#"<meta http-equiv="x-dns-prefetch-control" content="off">"#]);
    assert_lacks("viewer/index.html", &page, &["<style"]);
}

/// 뷰어 스크립트의 요청은 wasm 받기와 견본의 GET 뿐이다. 글자 세기라 「보내지 않음」의 충분한 근거는 아니다.
#[test]
fn no_send() {
    let bad = [
        "XMLHttpRequest",
        "sendBeacon",
        "WebSocket",
        "EventSource",
        "Image(",
        "method:",
        "body:",
        "location",
        "window.open",
        // 탭 제목·브라우저 기록에 문서·폴더 이름을 넣지 않는다
        "history.",
        "document.title",
    ];
    for (f, n) in [("web/viewer/itda-markdown-rs.js", 0), ("web/viewer/viewer.js", 2)] {
        let code = strip_comments(&read(f));
        assert_lacks(f, &code, &bad);
        assert_eq!(code.matches("fetch(").count(), n, "{f}");
    }
    let code = strip_comments(&read("web/viewer/itda-markdown-rs.js"));
    assert_eq!(code.matches("fetchFn(").count(), 1);
}

/// 첫 화면은 뷰어의 한계를 말한다.
#[test]
fn landing_states_limits() {
    let want = ["서버로 보내지 않고", "저절로 바뀌지 않습니다", "연 폴더보다 위 폴더의 설정은 읽지 못합니다"];
    assert_has("viewer/index.html", &read("web/viewer/index.html"), &want);
}

/// 노트 글의 표·코드·인용 서식, 발표 노트 칸의 어두운 색(present.css)을 덮지 않는 것.
#[test]
fn notes_style() {
    let css = read("web/viewer/viewer.css");
    let want = [
        ".sn-body table, .pr-notes-body table { border-collapse: collapse; margin: 0.4em 0 0.8em; font-size: 0.92em; max-width: 100%; display: block; overflow-x: auto; }",
        ".sn-body :is(th, td), .pr-notes-body :is(th, td) { border: 1px solid #d5d9e0;",
        ".sn-body th { background: #eef1f5; font-weight: 600; }",
        ".sn-body pre, .pr-notes-body pre { font-family: var(--font-mono, ui-monospace, monospace);",
        ".sn-body pre code, .pr-notes-body pre code { background: none; padding: 0; font-size: inherit; }",
        ".sn-body code, .pr-notes-body code {",
        ".sn-body blockquote, .pr-notes-body blockquote { margin: 0.4em 0 0.8em; padding: 0.1em 0 0.1em 0.9em; border-left: 3px solid #cfd5dd;",
        ".sn-body hr, .pr-notes-body hr { border: 0; border-top: 1px solid #d5d9e0;",
        ".sn-body ul, .sn-body ol, .pr-notes-body ul, .pr-notes-body ol { padding-left: 1.3em;",
        ".sn-body .box, .pr-notes-body .box {",
        ".sn-body a, .pr-notes-body a { color: #2463d1;",
        // 노트 칸 자체 — 오른쪽 칸은 글만 굴리고, 손잡이·「노트 없음」 칸이 모양을 갖는다
        "#pages.notes-right ~ #notes .slide-note { overflow: hidden; display: flex; flex-direction: column; }",
        "#pages.notes-right ~ #notes .slide-note .sn-body { flex: 1 1 auto; min-height: 0; overflow: auto; }",
        ".slide-note[hidden] { display: none !important; }",
        "#pages.notes-right ~ #notes .sn-grip { display: block; }",
        ".slide-note.sn-empty { background: transparent; border-style: dashed; }",
    ];
    assert_has("viewer.css", &css, &want);
    // 같은 특이도면 뒤에 실리는 present.css 가 이긴다 — 더 센 선택자·!important·th 배경을 쓰면 어두운 바탕에 밝은 칸이 뜬다
    for r in css_rules(&strip_css_comments(&css)).iter().filter(|r| r.sel.contains(".pr-notes-body")) {
        assert!(!r.decls.contains("!important"), "{}", r.sel);
        assert!(!r.sel.split(',').any(|s| s.contains(".pr-notes-body") && s.contains('#')), "{}", r.sel);
    }
    assert!(!re(r"\.pr-notes-body th\s*\{").is_match(&css));
    let want = [
        ".pr-notes-body th { background: #232832; font-weight: 600; }",
        ".pr-notes-body :is(th, td), .pr-notes-body hr { border-color: #39404b; }",
    ];
    assert_has("present.css", &read("web/present.css"), &want);
}

/// 공유 화면·뷰어·발표 화면은 발표자 노트를 받는 길이 없고, 보이는 노트는 슬라이드 노트라고 부른다.
#[test]
fn speaker_notes_stay_in_host() {
    for f in [
        "share.html",
        "share.js",
        "share.css",
        "present.js",
        "present.css",
        "viewer/index.html",
        "viewer/viewer.js",
        "viewer/itda-markdown-rs.js",
        "viewer/viewer.css",
    ] {
        assert_lacks(f, &read(&format!("web/{f}")), &["speaker", "발표자 노트"]);
    }
    assert_has("present.js", &read("web/present.js"), &[r#"el("span", "pr-notes-title", "슬라이드 노트")"#]);
}

/// 번들에는 화면이 부르는 파일이 모두 있다(`scripts/build-web.sh` 가 만든 `build/web/viewer/`).
#[test]
#[ignore = "just web 뒤에 돌린다(CI 의 rust-wasm 잡)"]
fn bundle_has_what_the_page_loads() {
    let dir = testkit::repo("build/web/viewer");
    let page = std::fs::read_to_string(dir.join("index.html")).unwrap();
    let files: Vec<_> = re(r##"(?:src|href)="([^"#]+)""##).captures_iter(&page).map(|c| c[1].to_owned()).collect();
    assert!(files.len() > 10, "{files:?}");
    for f in
        files.iter().map(String::as_str).chain(["itda-markdown.wasm", "LICENSES.txt", "LICENSE-Rust.html", "samples/index.json"])
    {
        assert!(dir.join(f).metadata().is_ok_and(|m| m.len() > 0), "{f}");
    }
}
