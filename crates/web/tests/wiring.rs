//! 부품을 화면에 싣는 자리와 base.css·viewer.css 의 짝을 글로 보는 시험(Go 판 `ask_test.go`·`codecopy_test.go`·`codelines_test.go`·`glossary_test.go`·
//! `lightbox_test.go`·`pager_test.go`·`pager_words_test.go`·`slide_scale_test.go` 의 글 검사). 동작은 `scripts.rs` 가 node 로 돌린다.

use testkit::{assert_has, assert_lacks, assert_order, at, css_rule, re, read, strip_css_comments};

/// 바이너리에 넣은 자원의 글.
fn embedded(name: &str) -> &'static str {
    std::str::from_utf8(web::file(name).unwrap_or_else(|| panic!("{name} 를 넣지 않음"))).unwrap()
}

/// 공유 화면·웹 뷰어가 부품을 share.js 앞에 싣고, 뷰어 번들에도 들어간다.
fn loaded_before_share(part: &str) {
    let tag = format!(r#"<script src="{{{{BASE}}}}/_/{part}"></script>"#);
    assert_order("share.html", embedded("share.html"), &[&tag, r#"<script src="{{BASE}}/_/share.js""#]);
    let tag = format!(r#"<script src="{part}" defer></script>"#);
    assert_order("viewer/index.html", &read("web/viewer/index.html"), &[&tag, r#"<script src="share.js" defer></script>"#]);
    assert_has("build-web.sh", &read("scripts/build-web.sh"), &[&format!("web/{part}")]);
}

/// 섹션 묻기 단추.
#[test]
fn ask() {
    let js = embedded("ask.js");
    let bad = [
        "clipboard",
        "armSlides",
        "codeButtons",
        "itda-asknote",
        "slideText",
        ".style.",
        r#"setAttribute("style""#,
        "eval(",
        "new Function",
        "window.go",
        "window.runtime",
        // 툴팁은 브라우저 기본 title 이다
        "aria-description",
        "pointerover",
        "focusin",
        "data-tip",
    ];
    assert_lacks("ask.js", js, &bad);
    assert_has("ask.js", js, &[r#"root.open(u, "_blank", "noopener")"#]);
    assert_has("share.html", embedded("share.html"), &["/_/ask.js"]);
    let css = embedded("base.css");
    assert_lacks("base.css", css, &[".itda-section-ask::after", ".itda-section-ask[data-tip", "attr(aria-description)"]);
    let want = [
        ".itda-section-ask {\n  float: right;",
        r#".itda-section-ask[data-service="claude"]::before { mask-image: url("data:image/svg+xml,"#,
        r#".itda-section-ask[data-service="chatgpt"]::before { mask-image: url("data:image/svg+xml,"#,
        "@media print {\n  .itda-section-ask { display: none !important; }",
    ];
    assert_has("base.css", css, &want);
    // 상표 아이콘의 출처·표기 파일이 묶음에 든다
    assert_has("LICENSE-ask-icons.txt", embedded("LICENSE-ask-icons.txt"), &["상표"]);
}

/// 코드 복사·터미널에 입력 단추: 싣는 차례, 모양, 조각 표지, 발표·판서에서의 숨김과 제외.
#[test]
fn code_copy() {
    let bad = [
        "fetch(",
        "XMLHttpRequest",
        "sendBeacon",
        r#"setAttribute("style""#,
        "eval(",
        "new Function",
        "localStorage",
        "sessionStorage",
    ];
    assert_lacks("codecopy.js", embedded("codecopy.js"), &bad);
    loaded_before_share("codecopy.js");

    let css = read("web/viewer/viewer.css");
    let want = [
        "@media screen {\n  :where(.page-body, .sn-body, .pr-notes-body) pre { position: relative; }",
        "-webkit-touch-callout: none; -webkit-user-select: none; user-select: none;",
        "@media screen and (hover: none) {\n  button.itda-codecopy { opacity: .8; }",
        ".pr-static button.itda-codecopy, #side-thumbs button.itda-codecopy { display: none; }",
        ".paste-dlg, button.itda-codecopy { display: none !important; }",
        // 길게 누르기 문턱을 넘긴 단추
        "button.itda-codecopy.held { opacity: 1;",
        "button.itda-codedraft { position: absolute; top: 2px; right: 44px;",
        ".pr-static button.itda-codedraft, #side-thumbs button.itda-codedraft { display: none; }",
        ":where(.page-body, .sn-body, .pr-notes-body) pre:hover > button.itda-codedraft,",
        ".pr-notes-body pre button.itda-codedraft { color: #9aa3b0; }",
        ".pr-notes-body pre button.itda-codedraft.copied { color: #8fdfb2; }",
        ".pr-notes-body pre button.itda-codedraft.failed { color: #ff9b9b; }",
        r#"button.itda-codedraft::after { content: ""; position: absolute; inset: -6px; }"#,
        // 인쇄
        "  button.itda-codedraft { display: none !important; }",
    ];
    assert_has("viewer.css", &css, &want);
    // 발표 중에도 단추가 있다
    assert_lacks("viewer.css", &css, &["#present button.itda-codedraft", "body.presenting button.itda-codedraft"]);

    // codecopy.js 의 조각 잇기가 기대는 splitPre 의 표지. 호출 차례 번호에 기대지 않는다
    let pager = read("web/pager.js");
    let want = [
        r#"if (cont) { c.removeAttribute("id"); c.classList.add("cont"); }"#,
        r#"p.setAttribute("data-body-line", String(base + from));"#,
        r#"if (splitOf) { p.setAttribute("data-split-of", splitOf); p.setAttribute("data-split-at", String(splitAt + from)); }"#,
    ];
    assert_has("pager.js", &pager, &want);
    assert_lacks("pager.js", &pager, &["splitPre.seq"]);

    let want = [
        "#present.pr-audience .pr-deck .itda-codecopy { display: none !important; }",
        "#present.pr-black-on .pr-deck .itda-codecopy { display: none !important; }",
        "#present .itda-codecopy-status { position: absolute;",
        "pointer-events: none; box-shadow",
        "#present .itda-codecopy-status[hidden] { display: none; }",
        "#present.pr-audience .pr-deck .itda-codedraft, #present.pr-black-on .pr-deck .itda-codedraft { display: none !important; }",
        // 가장자리 커서 예외
        ".itda-codedraft, .itda-codedraft *,",
    ];
    assert_has("present.css", &read("web/present.css"), &want);
    assert_has("ink.js", &read("web/ink.js"), &[".itda-codecopy, .itda-codedraft,"]);
    let js = read("web/present.js");
    let want = [
        // NOT_STAGE, Z_BLOCKED, 돋보기 사본, 다음 장 미리보기
        r#".pr-zoom-reset, .itda-codecopy, .itda-codedraft, .itda-codetitle";"#,
        r#".pr-lightbox, .itda-codecopy, .itda-codedraft, .itda-codetitle";"#,
        r#".itda-section-ask, .itda-codecopy, .itda-codedraft")) x.remove();"#,
        r#".itda-section-ask, .itda-codecopy, .itda-codedraft";"#,
    ];
    assert_has("present.js", &js, &want);
    assert_lacks("present.js", &js, &[r#"".ink-preview, .itda-codedraft""#]);
}

/// 코드 줄 감싸기: 싣는 차례와 표지 이름의 짝.
#[test]
fn code_lines() {
    let js = embedded("codelines.js");
    let bad = [
        "fetch(",
        "XMLHttpRequest",
        "sendBeacon",
        r#"setAttribute("style""#,
        ".style.",
        "innerHTML",
        "eval(",
        "new Function",
        "localStorage",
        "sessionStorage",
    ];
    assert_lacks("codelines.js", js, &bad);
    assert_has("codelines.js", js, &["root.ItdaCodeLines = { wrap, diffKinds, isDiff };"]);
    loaded_before_share("codelines.js");
    assert_lacks("share.html", embedded("share.html"), &["tablecopy.js·codelines.js"]);
    let want = [
        "pre.has-dm .dm { -webkit-user-select: none; user-select: none; }",
        "pre code.language-console .hl-gp, pre code.language-shell-session .hl-gp { -webkit-user-select: none; user-select: none; }",
    ];
    assert_has("viewer.css", &read("web/viewer/viewer.css"), &want);
    let want = [
        "pre.has-ln .ln::before { content: attr(data-n);",
        "pre.has-hl .ln.hl {",
        "pre.has-dim .ln.dim { opacity: var(--code-dim-opacity); }",
        "pre.has-cols[data-cols] > code {",
        "pre .codetag-todo {",
        "pre .codetag-fixme {",
        "pre .codemark {",
    ];
    assert_has("base.css", &read("web/base.css"), &want);
}

/// 용어사전은 공유 화면이 싣지 않고, CSP 를 지키며 받아 오거나 보내지 않는다.
#[test]
fn glossary() {
    let js = embedded("glossary.js");
    let bad = [
        "fetch(",
        "XMLHttpRequest",
        "sendBeacon",
        "WebSocket",
        "EventSource",
        "innerHTML",
        r#"setAttribute("style""#,
        "eval(",
        "new Function",
        "sessionStorage",
    ];
    assert_lacks("glossary.js", js, &bad);
    let want = [
        r#""https://claude.ai/new?q=""#,
        r#""claude://claude.ai/new?q=""#,
        r#""noopener noreferrer""#,
        r#"PREF_KEY = "itda-glossary-open""#,
    ];
    assert_has("glossary.js", js, &want);
    assert_lacks("share.html", embedded("share.html"), &["glossary"]);
    let want = [
        "#present .itda-term { text-decoration: none;",
        "@media print {\n  .itda-term { text-decoration: none !important;",
        "  .itda-gloss-pop { display: none !important; }",
    ];
    assert_has("glossary.css", embedded("glossary.css"), &want);
}

/// 크게 보기 부품: 싣는 차례(공유 화면은 EXT_HEAD 앞), 표지와 viewer.css 의 짝.
#[test]
fn lightbox() {
    let js = embedded("lightbox.js");
    let bad = ["fetch(", "XMLHttpRequest", "sendBeacon", "innerHTML", "eval(", "new Function", "localStorage", "sessionStorage"];
    assert_lacks("lightbox.js", js, &bad);
    // CAP_GAP 은 viewer.css .lb-cap 의 margin-top 과 같다
    assert_has("lightbox.js", js, &["window.ItdaLightbox = { create, SEL, FILL, TABLE_MAX };", "CAP_GAP = 10"]);
    loaded_before_share("lightbox.js");
    let page = embedded("share.html");
    assert_order("share.html", page, &[r#"<script src="{{BASE}}/_/lightbox.js"></script>"#, "\n{{EXT_HEAD}}"]);
    assert_eq!(page.matches("/_/lightbox.js").count(), 1);
    assert_lacks("share.js", &read("web/share.js"), &["뷰어에는 없다"]);
    let css = read("web/viewer/viewer.css");
    let want = [
        ".lb { position: absolute; inset: 0; z-index: 10;",
        "body > .lb { position: fixed; z-index: 45; outline: none; }",
        ".lb-on > .lb { opacity: 1; visibility: visible;",
        ".lb .lb-img { display: block;",
        ".lb .lb-fig { display: flex;",
        ".lb .lb-cap { box-sizing: border-box; margin-top: 10px;",
        ".lb.lb .lb-page.lb-page { position: relative;",
        ".lb.lb .lb-page.lb-page .lb-shell {",
        ".lb-close { position: fixed; z-index: 46;",
        "@media print { .lb-close, body > .lb { display: none !important; } }",
        ".pr-deck .page.pr-cur .page-body :is(img, table, svg.chart-svg, svg.diagram-svg)",
    ];
    assert_has("viewer.css", &css, &want);
    // 데스크톱 전용 규칙은 옮기지 않는다
    let bad = [r##"[href^="#hyve-syntax:"]"##, "--wails-draggable:", ".lb-btn {", ".lb-btn,"];
    assert_lacks("viewer.css", &css, &bad);
}

/// paginate 는 인라인 style 을 지운 뒤, 나누기 전에 넓은 수식을 줄인다. 쪽 상자 안의 굴림 상자는 두 축 모두 clip 이다.
#[test]
fn fit_math_order() {
    let js = read("web/pager.js");
    let paginate = &js[at(&js, "  function paginate(")..];
    assert_order("paginate", paginate, &["adoptWidths(flow)", "fitQueueMath(queue)", "while (queue.length"]);
    let want = ".page:not(.page-flow) .math-display { overflow: hidden; overflow: clip; }";
    assert_has("base.css", &read("web/base.css"), &[want]);
}

/// 그림 테두리를 두르는 규칙은 하나이고 특이도가 낮다. slides.js 는 장을 꾸민 뒤 그림을 맞춘다.
#[test]
fn image_borders() {
    let css = read("web/base.css");
    let rule = ".page-body :where(figure > img, p.img-link > img, p.img-link > a > img, .page.slide .page-body > p.fit-row > img, .page.slide .page-body > p.fit-row > a > img),\n\
                :where(.page.slide > .slide-panel) img:where(:not(.img-fill, a.yt *)) { border: var(--img-border); border-radius: var(--img-radius); }";
    assert_has("base.css", &css, &[rule]);
    assert_eq!(css.matches("border: var(--img-border)").count(), 1);
    assert_order("slides.js", &read("web/slides.js"), &["decorate(pg, o);\n", "window.ItdaPager.fitImages(pg);"]);
}

/// 그림 여백: 테마 여백을 기본값으로 읽고, 슬라이드 그림의 높이 상한이 실제 위아래 margin 을 뺀다.
#[test]
fn image_box_css() {
    let css = read("web/base.css");
    let want = [
        ".page-body figure { margin: var(--fig-mt, 10pt) var(--fig-mr, 0) var(--fig-mb, 10pt) var(--fig-ml, 0); text-align: center; }",
        ".page.slide .page-body figure { margin: var(--fig-mt, 6pt) var(--fig-mr, 0) var(--fig-mb, 6pt) var(--fig-ml, 0); }",
        ".page-body img.img-pad { box-sizing: border-box; padding: var(--fig-pt, 0) var(--fig-pr, 0) var(--fig-pb, 0) var(--fig-pl, 0); background-color: var(--paper); }",
        ".page-body p.img-link.img-box { margin: var(--fig-mt, 0) var(--fig-mr, 0) var(--fig-mb, var(--paragraph-gap)) var(--fig-ml, 0); }",
        // 문서 보기 가로 배치: sizeRow 가 돌지 않으므로 최대 너비에서 좌우 margin 을 뺀다
        ".page-body p.fit-row img { margin: var(--fig-mt, 0) var(--fig-mr, 0) var(--fig-mb, 0) var(--fig-ml, 0); max-width: calc(100% - var(--fig-ml, 0px) - var(--fig-mr, 0px)); }",
        // 슬라이드 가로 배치는 sizeRow 가 크기를 건다 — max-width: none 이 위 상한을 이긴다
        ".page.slide .page-body > p.fit-row img.img-fit { display: block; width: auto; height: calc(var(--body-h, 200mm) * 0.3); max-width: none;",
        // YouTube 자리표시의 padding: 보이는 상자(링크)에 건다
        ".page-body a.yt.yt-ph.yt-pad { box-sizing: border-box; padding: var(--fig-pt, 0) var(--fig-pr, 0) var(--fig-pb, 0) var(--fig-pl, 0);",
        "background: linear-gradient(#1d1d1f, #1d1d1f) content-box, var(--paper); }",
        ".page-body a.yt.yt-ph.yt-pad::before { left: calc(8px + var(--fig-pl, 0px)); right: calc(8px + var(--fig-pr, 0px)); bottom: calc(8px + var(--fig-pb, 0px)); }",
        ".page.slide .page-body figure.no-cap > img { max-height: calc(var(--body-h, 200mm) - var(--fig-mt, 6pt) - var(--fig-mb, 6pt)); }",
        "max-height: calc(var(--body-h, 200mm) - var(--fig-mt, 6pt) - var(--fig-mb, 6pt)); object-fit: contain; }",
        ".page.slide .page-body figure:not(.no-cap) > img.img-fit { max-height: calc(var(--body-h, 200mm) - 44px - var(--fig-mt, 6pt) - var(--fig-mb, 6pt)); }",
    ];
    assert_has("base.css", &css, &want);
    assert_lacks("base.css", &css, &["200mm) - 16px)"]);
    // .fit 그림의 style 을 통째로 지우면 가로 배치 그림의 여백 변수가 사라진다
    assert_lacks("slides.js", &read("web/slides.js"), &[r#"querySelectorAll("img.img-fit")) im.removeAttribute("style")"#]);
}

/// 짧은 낱말 규칙은 특이도가 0 이고, 쪽·이어보기 단계마다 짝으로 있다.
#[test]
fn table_words_css() {
    let css = strip_css_comments(&read("web/base.css"));
    let want = [
        r#":where(.page-body:not(.flow-view) table[data-words] :is(th, td):not([data-word-break]), .page-body table[data-words="s"] :is(th, td):not([data-word-break])) { overflow-wrap: break-word; }"#,
        r#":where(.page-body:not(.flow-view) table[data-words] [data-word-break], .page-body table[data-words="s"] [data-word-break]) { min-width: 8em; }"#,
        r#":where(.page-body:not(.flow-view) table[data-words] [data-word-break="room"], .page-body table[data-words="s"] [data-word-break="room"]) { min-width: 5em; }"#,
        r#"@container (min-width: 33em) {
  :where(.page-body.flow-view table[data-words="m"] :is(th, td):not([data-word-break])) { overflow-wrap: break-word; }
  :where(.page-body.flow-view table[data-words="m"] [data-word-break]) { min-width: 8em; }
  :where(.page-body.flow-view table[data-words="m"] [data-word-break="room"]) { min-width: 5em; }
  :where(.page-body.flow-view table[data-words="m"] [data-word-nowrap=""]:not([data-word-break])) { white-space: nowrap; }
}"#,
        r#"@container (min-width: 50em) or ((min-width: 47em) and (min-width: 740px)) {
  :where(.page-body.flow-view table[data-words="l"] :is(th, td):not([data-word-break])) { overflow-wrap: break-word; }
  :where(.page-body.flow-view table[data-words="l"] [data-word-break]) { min-width: 8em; }
  :where(.page-body.flow-view table[data-words="l"] [data-word-break="room"]) { min-width: 5em; }
  :where(.page-body.flow-view table[data-words] [data-word-nowrap]:not([data-word-break])) { white-space: nowrap; }
}"#,
        r#":where(.page-body:not(.flow-view) table[data-words] [data-word-nowrap]:not([data-word-break]), .page-body table[data-words="s"] [data-word-nowrap=""]:not([data-word-break])) { white-space: nowrap; }"#,
        ".page-body :is(th, td)[data-word-break] { box-sizing: content-box; }",
    ];
    assert_has("base.css", &css, &want);
    let mut lines = css.lines().map(str::trim).filter(|l| l.contains("data-word"));
    assert_eq!(lines.find(|l| !l.starts_with(":where(") && !l.contains("box-sizing")), None);
}

/// 장 배율은 본문 글자 토큰에만 걸리고, 슬라이드 머리·구역 제목·표지 제목은 문서 배율만 곱한다.
#[test]
fn body_scale_tokens() {
    let css = read("web/base.css");
    let slide = css_rule(&css, ".page.slide");
    for tok in [
        "--text-size",
        "--h1-size",
        "--h2-size",
        "--h3-size",
        "--h4-size",
        "--table-size",
        "--code-size",
        "--lead-size",
        "--caption-size",
    ] {
        let m = re(&format!(r"{tok}:\s*calc\(([^;]*)\);")).captures(slide).unwrap_or_else(|| panic!("{tok} 가 없다"));
        let body = m[1].contains("var(--slide-body-scale, var(--slide-scale))") && m[1].matches("--slide-scale").count() == 1;
        assert!(body, ".page.slide {tok} 가 본문 배율 꼴 하나가 아니다: {}", &m[1]);
    }
    for sel in [".slide-title", ".page-body .ss-title", ".page-body .sc-title"] {
        let r = css_rule(&css, sel);
        assert!(!r.contains("--slide-body-scale") && r.contains("var(--slide-scale)"), "{r}");
    }
    let want = "font-size: calc(var(--code-size) * var(--code-scale, 1))";
    assert_has(".page-body pre", css_rule(&css, ".page-body pre"), &[want]);
}
