//! 발표 화면·판서·화이트보드의 CSS 와 소스의 글을 보는 시험(Go 판 `present_test.go`·`whiteboard_test.go`). 동작은 `scripts.rs` 가 node 로 돌린다.
//!
//! 가짜 DOM 은 CSS 를 그리지 않아 규칙의 글을 본다. 실제 그리기는 보지 않는다.

use std::collections::BTreeMap;

use testkit::{assert_has, assert_lacks, at, css_rule, css_rules, cut, re, read, strip_css_comments};

/// 바이너리에 넣은 자원의 글.
fn embedded(name: &str) -> &'static str {
    std::str::from_utf8(web::file(name).unwrap_or_else(|| panic!("{name} 를 넣지 않음"))).unwrap()
}

fn css() -> &'static str {
    embedded("present.css")
}

/// 집어 확대·돋보기.
#[test]
fn zoom_css() {
    let want = [
        "#present .pr-stage { touch-action: none; }",
        "#present.pr-zoom-on:not(.pr-grid-on, .lb-on, .pr-black-on) .pr-zoom-reset { display: block; }",
        "#present.pr-zoom-on .pr-edge { display: none; }",
        ".pr-loupe-deck [data-step].pr-pending { visibility: hidden; opacity: 0; }",
        ".pr-loupe-deck li[data-step].pr-pending { visibility: inherit; opacity: 0.3; }",
        // 확대 중 덱의 링크·플레이어·틀은 누르기를 받지 않는다. 노트 칸의 링크는 그대로다
        "#present.pr-zoom-on .pr-deck :is(a, .yt-play, iframe) { pointer-events: none; }",
        // 자리표시자의 display 가 UA 의 [hidden] 을 이기므로 다시 건다
        ".pr-loupe-media[hidden] { display: none; }",
    ];
    assert_has("present.css", css(), &want);
    assert_has(".pr-zoom-reset", css_rule(css(), ".pr-zoom-reset"), &["display: none;"]);
    let want = ["overflow: hidden;", "border-radius: 50%;", "pointer-events: none;"];
    assert_has(".pr-loupe", css_rule(css(), ".pr-loupe"), &want);
}

/// 터치 기기의 판서 막대 표적은 44px 이상이다. 넓힌 표적은 미디어 묶음 안에만 있다.
#[test]
fn ink_bar_touch_target_css() {
    let css = css();
    let head = "@media (hover: none) {\n";
    let want = [
        ".pr-ink-bar button { height: 44px; min-width: 44px; }",
        ".pr-ink-bar .pr-ink-w { width: 44px; }",
        ".pr-ink-bar .pr-ink-sw { position: relative; min-width: 0; margin: 12px; }",
        r#".pr-ink-bar .pr-ink-sw::after { content: ""; position: absolute; inset: -12px; }"#,
    ];
    assert_has("@media (hover: none)", cut(css, head, "\n}\n"), &want);
    // 색 표본 그림은 20px 그대로 — 표적 = 20 + 여백 12 × 2 = 44
    assert_has("present.css", css, &[".pr-ink-bar .pr-ink-sw { width: 20px; height: 20px;"]);
    assert_eq!(css.matches("inset: -12px;").count(), 1);
    assert!(at(css, "inset: -12px;") > at(css, head));
}

/// 공백을 접은 css 에서 선택자 전체가 `sel` 인 첫 규칙의 몸통. 더 긴 선택자의 끝부분과 헷갈리지 않게 앞 글자를 본다.
fn rule_body<'a>(css: &'a str, sel: &str) -> &'a str {
    let head = format!("{sel} {{");
    let whole = |i: usize| {
        let pre = css[..i].trim_end_matches(' ');
        pre.is_empty() || pre.ends_with(['}', '{']) || pre.ends_with("*/")
    };
    let i = css.match_indices(&head).map(|(i, _)| i).find(|&i| whole(i)).unwrap_or_else(|| panic!("{sel} 규칙이 없다"));
    let body = &css[i + head.len()..];
    &body[..at(body, "}")]
}

/// 판서 막대의 자리: 무대 위 가운데, 터치에서는 한 줄 + 가로 굴림.
#[test]
fn ink_bar_placement_css() {
    let css = css().split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    let bar = rule_body(&css, ".pr-ink-bar");
    let want = [
        "position: absolute;",
        "top: 12px;",
        "left: var(--ink-l);",
        "right: var(--ink-r);",
        "width: fit-content;",
        "max-width: calc(100% - var(--ink-l) - var(--ink-r));",
        "box-sizing: border-box;",
        "margin: 0 auto;",
        "flex-direction: column;",
    ];
    assert_has(".pr-ink-bar", bar, &want);
    // left: 50% + translateX 면 줄바꿈 너비가 화면 절반이 된다
    assert_lacks(".pr-ink-bar", bar, &["translateX", "left: 50%"]);
    for (sel, want) in [
        ("#present.pr-toc-on.pr-toc-dock .pr-ink-bar", "--ink-l: calc(var(--pr-toc-w, 22%) + 12px);"),
        ("#present.pr-notes-on.pr-dock .pr-ink-bar", "--ink-r: calc(var(--pr-notes-w, 34%) + 12px);"),
        ("#present.pr-hint-on .pr-ink-bar", "--ink-r: 46px;"),
    ] {
        assert_has(sel, rule_body(&css, sel), &[want]);
    }
    let touch = &css[at(&css, "@media (hover: none) {")..];
    let want = ["flex-wrap: nowrap;", "justify-content: flex-start;", "overflow-x: auto;", "touch-action: pan-x;"];
    assert_has("터치 .pr-ink-row", rule_body(touch, ".pr-ink-row"), &want);
    assert_has("터치 .pr-ink-row > *", rule_body(touch, ".pr-ink-row > *"), &["flex-shrink: 0;"]);
}

const APP_NAMES: &str = r"window\.go\b|window\.runtime\b|(?i-u:hyve)|(?i-u:wails)";

#[track_caller]
fn assert_no_match(name: &str, src: &str, pattern: &str) {
    if let Some(m) = re(pattern).find(src) {
        panic!("{name} 에 {:?}", m.as_str());
    }
}

/// 특정 앱의 창 API·이름을 부르지 않는다 — 창 틀은 호스트 훅으로만 만난다.
#[test]
fn ink_embedded() {
    for name in ["present.js", "ink.js", "inkshape.js", "present.css"] {
        assert_no_match(name, embedded(name), APP_NAMES);
    }
    assert_has("present.js", embedded("present.js"), &["window.ItdaPresent = {"]);
}

/// 장 넘김 전환: 값마다 규칙이 있고, transform·opacity 만 움직이며, 나가는 장은 OUT_MS 안에 끝난다.
#[test]
fn transitions_css() {
    let (css, js) = (css(), embedded("present.js"));
    let m = re(r"const TRANSITIONS = \[([^\]]*)\], OUT_MS = (\d+);").captures(js).expect("TRANSITIONS");
    let names: Vec<_> = m[1].split(',').map(|q| q.trim().trim_matches('"')).collect();
    // mdoc 스키마(slides.transition)와 같은 값·차례다
    assert_eq!(names, ["none", "fade", "slide", "zoom", "push", "cover"]);
    let out_ms: f64 = m[2].parse().unwrap();
    assert_has("present.js", js, &["}, OUT_MS));"]);
    for n in &names[1..] {
        let rule = |r: &str| format!(".t-{n} .pr-deck .page.{r} {{");
        assert_has(n, css, &[&rule("pr-in")]);
        if ["slide", "zoom", "push"].contains(n) {
            assert_has(n, css, &[&rule("pr-in.pr-back"), &rule("pr-out"), &rule("pr-out.pr-back")]);
        }
    }
    // cover: 앞으로는 새 장이 덮고, 뒤로는 옛 장을 위 층에 올려 걷어낸다
    let want = [
        ".t-cover .pr-deck .page.pr-in.pr-back { animation: none; }",
        ".t-cover .pr-deck .page.pr-out.pr-back { z-index: 3; animation: pr-cover-out-back ",
        ".t-push .pr-deck, .t-cover .pr-deck { overflow: hidden; }",
    ];
    assert_has("present.css", css, &want);
    // 동작 줄이기: 움직임을 끄고 나가는 장을 곧바로 숨긴다. 이 숨김은 pr-out 의 visible 을 이긴다
    let reduce = re(r"(?s)@media \(prefers-reduced-motion: reduce\) \{(.*?)\n\}").captures(css).expect("prefers-reduced-motion");
    let want = [
        "#present *, #present .page { animation: none !important; transition: none !important; }",
        "#present .pr-deck .page.pr-out { visibility: hidden !important; }",
    ];
    assert_has("동작 줄이기", &reduce[1], &want);
    assert_no_match("present.css", css, r"\.pr-out[^{]*\{[^}]*visibility: visible !important");

    let prop = re(r"([a-z-]+)\s*:");
    let frames = re(r"@keyframes (pr-(?:fade|slide|zoom|push|cover)[\w-]*) \{(.*)\}\n");
    let mut seen = 0;
    for k in frames.captures_iter(css) {
        seen += 1;
        for p in prop.captures_iter(&k[2]) {
            assert!(["transform", "opacity"].contains(&&p[1]), "@keyframes {} 가 {} 를 움직인다", &k[1], &p[1]);
        }
    }
    assert!(seen >= 14, "전환 keyframes {seen} 개");

    let out =
        re(r"\.t-(\w+) \.pr-deck \.page\.pr-out(?:\.pr-back)? \{[^}]*animation: [\w-]+ ([\d.]+)s[^;]*?(?: ([\d.]+)s)? both;");
    let mut seen = 0;
    for o in out.captures_iter(css) {
        seen += 1;
        let sec = |i: usize| o.get(i).map_or(0.0, |m| m.as_str().parse::<f64>().unwrap());
        assert!((sec(2) + sec(3)) * 1000.0 <= out_ms, "OUT_MS 를 넘는다: {}", &o[0]);
    }
    // fade·slide·zoom·push 의 pr-out 과 cover 의 pr-out.pr-back
    assert!(seen >= 5, "나가는 장 규칙 {seen} 개");
}

/// 다음 장 미리보기의 카운터는 base.css 에서 장을 넘어 이어지는 카운터와 짝이 맞는다.
#[test]
fn counters_css() {
    let css = embedded("base.css");
    let reset = re(r"(?m)^\.pages \{ counter-reset: ([^;]+); \}").captures(css).expect(".pages 의 counter-reset");
    let inc = re(r"(?m)^([^{}\n]+)::before \{[^}]*counter-increment: (\w+)");
    let inc: BTreeMap<_, _> = inc.captures_iter(css).map(|m| (m[2].to_owned(), m[1].trim().to_owned())).collect();
    let decl = re(r"const NEXT_COUNTERS = \[(.*)\];").captures(embedded("present.js")).expect("NEXT_COUNTERS");
    let pair = re(r#"\["(\w+)", "([^"]+)"\]"#);
    let got: BTreeMap<_, _> = pair.captures_iter(&decl[1]).map(|m| (m[1].to_owned(), m[2].to_owned())).collect();
    let want: BTreeMap<_, _> = reset[1]
        .split_ascii_whitespace()
        .map(|n| (n.to_owned(), inc.get(n).unwrap_or_else(|| panic!("{n} 의 증가 규칙이 없다")).clone()))
        .collect();
    assert_eq!(got, want);
}

/// 이어보기 본문은 `.pages` 와 같은 카운터를 다시 연다.
#[test]
fn flow_counters_css() {
    let css = read("web/base.css");
    let names = |sel: &str| {
        let r = re(&format!(r"(?m)^{} \{{(?:[^}}]*;)? counter-reset: ([^;}}]+);", sel.replace('.', r"\.")));
        r.captures(&css).unwrap_or_else(|| panic!("{sel} 에 counter-reset 이 없다"))[1].to_owned()
    };
    assert_eq!(names(".page.page-flow > .page-body"), names(".pages"));
}

/// 겹침 층은 발표 숨김에서 빠지고 #present 위에 놓인다.
#[test]
fn overlay_css() {
    let want = [
        "body.presenting > :not(#present):not([data-pr-overlay]) { visibility: hidden !important; }",
        "body.presenting > [data-pr-overlay] { z-index: 101; }",
        "body.presenting.pr-overlay-hidden [data-pr-overlay], body.presenting.pr-overlay-hidden [data-pr-overlay] * { visibility: hidden !important; }",
        "#present.pr-idle [data-pr-overlay] { cursor: auto; }",
        "#present { position: fixed; inset: 0; z-index: 100;",
        // 청중 열기는 커서 깨우기가 없어 늘 숨기고, 겹침 층은 되살린다
        "#present.pr-audience { cursor: none; }",
        "#present.pr-audience [data-pr-overlay] { cursor: auto; }",
        "#present .itda-section-ask, #present.pr-audience .pr-deck .itda-codecopy { display: none !important; }",
    ];
    assert_has("present.css", css(), &want);
    assert_lacks("present.css", css(), &["body.presenting > :not(#present) {"]);
}

/// 가장자리 넘김의 표시는 present.js 의 판정 폭과 같고 누르기를 받지 않는다.
#[test]
fn edge_css() {
    let (css, js) = (css(), embedded("present.js"));
    let m = re(r"const EDGE_FRAC = ([0-9.]+), EDGE_MIN = (\d+), EDGE_MAX = (\d+);").captures(js).expect("EDGE_FRAC");
    let percent = (m[1].parse::<f64>().unwrap() * 10000.0).round() / 100.0;
    let want = [
        &format!("width: clamp({}px, {percent}%, {}px)", &m[2], &m[3]),
        ".pr-edge-prev { left: 0; }",
        ".pr-edge-next { right: 0; }",
        "#present.pr-idle .pr-edge { opacity: 0; cursor: none; }",
        "#present:is(.pr-ink-on, .pr-black-on, .lb-on, .pr-grid-on) .pr-edge { display: none; }",
        // 덱 위 층이라 누르기를 받으면 띠 안의 단추·링크를 덮는다
        "justify-content: center;\n  pointer-events: none;",
        "#present.pr-edge-at-prev:not(.pr-idle) .pr-edge-prev, #present.pr-edge-at-next:not(.pr-idle) .pr-edge-next { opacity: 0.4; }",
        "#present:is(.pr-edge-at-prev, .pr-edge-at-next):not(.pr-idle, .pr-ink-on, .pr-black-on, .lb-on, .pr-grid-on, .pr-zoom-on) .pr-stage\n  :not(.itda-codecopy, .itda-codecopy *, .itda-codedraft, .itda-codedraft *, .itda-codetitle, .itda-codetitle *) { cursor: default; }",
    ];
    assert_has("present.css", css, &want);
    let bad =
        [".pr-edge:hover", "pr-edge-next { pointer-events", "pr-edge-prev { pointer-events", ".pr-edge { pointer-events: auto"];
    assert_lacks("present.css", css, &bad);
    assert_has("present.js", js, &[r#"root.addEventListener("mousemove", edgeHover);"#]);
}

/// 노트·목차 닫기 단추: 좁은 칸에서 머리가 접히고, 왼쪽 몰기는 고정 단추에만 걸린다.
#[test]
fn panel_close_css() {
    let want = [
        ".pr-notes-head { display: flex; flex-wrap: wrap;",
        ".pr-toc-head { flex: none; display: flex; flex-wrap: wrap;",
        r#".pr-close::after { content: ""; position: absolute; inset: -10px -8px; }"#,
        ".pr-toc-head .pr-toc-dock-btn { margin-right: auto; }",
    ];
    assert_has("present.css", css(), &want);
    assert_lacks("present.css", css(), &[".pr-toc-head button { margin-right: auto;"]);
}

/// 노트 표지 점.
#[test]
fn note_hint_css() {
    let css = css();
    let want = [
        "position: absolute;",
        "top: 12px;",
        "right: 12px;",
        "opacity: 0;",
        "transform: scale(0.4);",
        "visibility: hidden;",
        "pointer-events: none;",
        "transition: opacity",
    ];
    assert_has(".pr-note-hint", css_rule(css, ".pr-note-hint"), &want);
    let want = ["width: 9px;", "height: 9px;", "background: #4b86f5;", "box-shadow: 0 0 6px 1px rgba(75, 134, 245"];
    assert_has(".pr-note-hint::before", css_rule(css, ".pr-note-hint::before"), &want);
    let want = ["opacity: 1;", "visibility: visible;", "pointer-events: auto;", "animation: pr-hint-breathe"];
    assert_has(".pr-note-hint.on", css_rule(css, ".pr-note-hint.on"), &want);
    let want = [
        // 검은 화면에서는 전환 없이 곧바로 숨는다
        "\n#present.pr-black-on .pr-note-hint { transition: none; }",
        "@keyframes pr-hint-breathe {",
    ];
    assert_has("present.css", css, &want);
    let reduce = r"@media \(prefers-reduced-motion: reduce\) \{\s*#present \*, #present \.page \{ animation: none !important; transition: none !important; \}";
    assert!(re(reduce).is_match(css), "동작 줄이기 규칙이 표지 점의 숨쉬기를 끄지 않는다");
    // 커서 숨김에서도 점은 보인다
    let hidden = r"(?m)^[^\n{/]*pr-idle[^\n{]*\.pr-note-hint[^\n{]*\{[^}]*(opacity: 0|display: none|visibility: hidden)";
    assert_no_match("present.css", css, hidden);
}

/// 화이트보드 자원은 특정 앱을 부르지 않고, 네트워크·CSP 에서 막히는 길을 쓰지 않는다. 브라우저 저장소는 themeStore 한 곳뿐이다.
#[test]
fn whiteboard_embedded() {
    for name in ["wbcore.js", "whiteboard.js", "whiteboard.css"] {
        assert_no_match(name, embedded(name), APP_NAMES);
    }
    for name in ["wbcore.js", "whiteboard.js"] {
        let src = embedded(name);
        assert_no_match(
            name,
            src,
            r"\bfetch\s*\(|XMLHttpRequest|WebSocket|EventSource|sendBeacon|navigator\.serviceWorker|\bimport\s*\(|indexedDB|sessionStorage",
        );
        assert_no_match(
            name,
            src,
            r#"setAttribute\(\s*["']style["']|style\s*=\s*["']|\.innerHTML\s*=|\.outerHTML|insertAdjacentHTML|setAttribute\(\s*["']on[a-z]+["']"#,
        );
        // 그림은 바이트 → Blob → createImageBitmap 으로만 디코드한다
        assert_no_match(name, src, r#"createObjectURL|new\s+Image\s*\(|createElement\(\s*["']img["']"#);
    }
    let (js, core) = (embedded("whiteboard.js"), embedded("wbcore.js"));
    assert_eq!(js.matches("localStorage").count(), 1);
    let want = ["const ls = window.localStorage;", "window.ItdaWhiteboard = {", "window.ItdaWhiteboardHost", "data-pr-overlay"];
    assert_has("whiteboard.js", js, &want);
    assert_lacks("wbcore.js", core, &["localStorage"]);
    assert_has("wbcore.js", core, &["root.ItdaWbCore = m"]);
}

/// whiteboard.css 의 규칙은 모두 `.itda-wb` 아래다. @규칙은 쓰지 않는다.
#[test]
fn whiteboard_css_scoped() {
    let css = strip_css_comments(embedded("whiteboard.css"));
    assert_lacks("whiteboard.css", &css, &["@"]);
    let rules = css_rules(&css);
    assert!(rules.len() >= 20, "규칙이 너무 적다: {}", rules.len());
    let bad: Vec<_> = rules.iter().flat_map(|r| r.sel.split(',')).filter(|s| !s.trim().starts_with(".itda-wb")).collect();
    assert!(bad.is_empty(), "{bad:?}");
}
