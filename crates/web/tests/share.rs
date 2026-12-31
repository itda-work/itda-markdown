//! 공유 보기 화면(share.html·share.js·share.css)의 시험(Go 판 `share_test.go`·`notes_pop_test.go`·`figtip_test.go`).
//!
//! `web/testdata/share_*.cjs` 를 node 로 돌리고, 가짜 DOM 이 닿지 않는 화면 연결은 소스의 글로 본다. 실제 화면은 보지 않는다.

use testkit::{assert_has, assert_lacks, assert_order, at, cut, cut_with, node, re, read, repo};

/// `web/` 에서 그대로 돌리는 스크립트. 출력이 `want` 와 같아야 한다.
fn prints(script: &str, want: &str) {
    if let Some(n) = node() {
        n.web(&[script]).prints(want);
    }
}

/// share.js 에서 떼어 낸 조각을 환경 변수로 넘겨 돌린다.
fn prints_with(script: &str, parts: &[(&str, &str)], want: &str) {
    if let Some(n) = node() {
        let n = n.web(&[script]).env("SRC_FILE", repo("web/share.js"));
        parts.iter().fold(n, |n, (k, v)| n.env(k, v)).prints(want);
    }
}

fn js() -> String {
    read("web/share.js")
}

/// 훅이 던져도 그리기 길이 이어진다.
#[test]
fn hook_contained() {
    if let Some(n) = node() {
        let src = js();
        let def = cut_with(&src, "  let ext = {};\n", "\n  };\n");
        n.arg("-e").arg(format!("{def}{}", read("web/testdata/share_hook.cjs"))).prints("HOOK OK");
    }
}

/// 정식 이름(Itda*)과 옛 이름(Hyve*)은 같은 객체다. 탭 제목.
#[test]
fn global_names_and_title() {
    prints("testdata/share_names.cjs", "NAMES OK");
}

/// 모듈 글에 앱 이름을 박지 않는다. 탭 제목은 docTitle 로만 만든다.
#[test]
fn no_app_name() {
    let (html, js) = (read("web/share.html"), js());
    assert_lacks("share.html", &html, &["Itda Hyve"]);
    assert_lacks("share.js", &js, &["Itda Hyve"]);
    assert_has("share.html", &html, &[r#"<meta name="application-name" content="{{APP_NAME}}">"#]);
    assert_eq!(js.matches("document.title = docTitle(").count(), 2);
}

/// 따라가기 중 YouTube 정지: 문지기와 화면 배선.
#[test]
fn youtube_follow_gate() {
    let want = [
        r#"const YT = hostPart("YT");"#,
        r#"const YT_EMBED = "https://www.youtube-nocookie.com/embed/";"#,
        r#"referrerPolicy: "strict-origin","#,
        r#"inScope: a => $("viewer").contains(a),"#,
        "    if (ytFollowChanged(i, kind)) ytStop();",
        "    if (state.ended) return;\n    ytStop();",
        "    state.ended = true;\n    linked.stop();\n    ytStop();",
    ];
    assert_has("share.js", &js(), &want);
    assert_has("share.html", &read("web/share.html"), &[r#"<script src="{{BASE}}/_/yt.js"></script>"#]);
    prints("testdata/share_ytgate.cjs", "GATE OK");
}

/// 발표 꼴 따라가기의 화면 연결.
#[test]
fn follower_wiring() {
    let src = js();
    prints_with("testdata/share_follower.cjs", &[("DECL", cut_with(&src, "  const fol = follower({\n", "\n  });\n"))], "FOL OK");
}

/// 폴더 공유의 처음 꼴·상대 링크·목록.
#[test]
fn folder_parts() {
    prints("testdata/share_folder.cjs", "FOLDER OK");
}

/// 연결 복구는 공유 생존과 문서 가용성을 가른다.
#[test]
fn folder_recovery() {
    prints("testdata/share_recovery.cjs", "RECOVERY OK");
}

/// 같은 주소 공유의 잠시 닫힘.
#[test]
fn paused_resume() {
    prints("testdata/share_paused.cjs", "PAUSED OK");
}

/// 잠시 닫힘 띠는 흐름 밖에 떠 있고 문서를 건드리지 않는다. 단추는 키보드로 닿고 알림은 글 칸에만 있다.
#[test]
fn pause_band_parts() {
    let css = read("web/share.css");
    let want = [
        ".pause-band { position: absolute;",
        ".pause-band[hidden] { display: none; }",
        // 띠가 누름을 흘려보내도 단추는 받는다
        ".pause-retry { pointer-events: auto;",
    ];
    assert_has("share.css", &css, &want);
    let src = js();
    let body = cut(&src, "    paused: (st, retry) => {\n", "\n    },\n");
    assert_lacks("paused", body, &["showEnded", r#""pages""#, r#"band.setAttribute("role""#]);
    assert_has("paused", body, &[r#"createElement("button")"#, r#"msg.setAttribute("role", "status")"#]);
}

/// 글꼴을 받은 뒤 나눈다.
#[test]
fn fonts_before_split() {
    let src = js();
    let decl = [
        ("  const fontWait = fontGate(", ";\n"),
        ("  function fontsLate() {", "\n  }\n"),
        ("  async function render(v, sort) {", "\n  }\n"),
        ("  async function draw(sort) {", "\n  }\n"),
    ]
    .map(|(from, to)| cut_with(&src, from, to))
    .concat();
    prints_with("testdata/share_fonts.cjs", &[("DECL", &decl)], "FONTS OK");
}

/// 호스트 꼴 적용(forced 의 수명).
#[test]
fn forced_look() {
    let src = js();
    let want = ["state.look = lookFor(v, window.innerWidth, state.chosen, state.forced);", r#"chosen: "", forced: false,"#];
    assert_has("share.js", &src, &want);
    assert_has("확장 api", cut(&src, "ext = extInit({", "})"), &["setLook"]);
    let parts = [
        ("DECL", cut_with(&src, "  const fol = follower({\n", "\n  });\n")),
        ("SET", cut_with(&src, "  function setLook(name) {\n", "\n  }\n")),
        ("CLICK", cut_with(&src, "b.addEventListener(\"click\", () => {\n      state.chosen = b.dataset.look;", "\n    });")),
    ];
    prints_with("testdata/share_forced.cjs", &parts, "FORCED OK");
}

/// 다시 붙기 간격.
#[test]
fn pause_retry_delay() {
    prints("testdata/share_delay.cjs", "DELAY OK");
}

/// 재시도 경합: 스트림은 늘 하나다.
#[test]
fn pause_retry_race() {
    prints("testdata/share_race.cjs", "RACE OK");
}

/// 슬라이드 이동 굴림. move 를 넘기는 곳은 fol 의 align 하나이고 재정렬은 세 인자로 부른다.
#[test]
fn slide_glide() {
    let src = js();
    assert_eq!(src.matches("scrollToFollow(i, kind, frac, true)").count(), 1);
    assert_eq!(src.matches("scrollToFollow(fol.index, fol.kind, fol.frac)").count(), 2);
    let want = [
        r#"if (act === "scroll") scrollToFollow(i, kind, frac, true);"#,
        "afterResize(fol, applyZoom, scrollToFollow)",
        r#""(prefers-reduced-motion: reduce)""#,
    ];
    assert_has("share.js", &src, &want);
    prints("testdata/share_glide.cjs", "GLIDE OK");
}

/// 노트 칸 너비 끌기와 화면 연결.
#[test]
fn note_width() {
    let src = js();
    let want = [
        "notesLayout(np.mode, state.hasNotes, state.look, viewer.clientWidth, gutter, noteW, NOTE_GAP, NOTE_NARROW)",
        "{ layout, zoom: z, noteW, gap: NOTE_GAP }",
        r#"into: $("notes"), grip: true }"#,
        r#"canGrip: () => state.notesLayout === "right","#,
        r#"if (e.target && e.target.closest && e.target.closest(".sn-grip")) return;"#,
        "bindNoteGrip();",
        // 끌기를 끝낼지: 배치를 정할 때(두 갈래 모두)와 칸을 다시 만들 때 gripDrag.check()
        "state.notesLayout = \"off\";\n      if (gripDrag) gripDrag.check();",
        "state.notesLayout = layout;\n    if (gripDrag) gripDrag.check();",
        "grip: true });\n    if (gripDrag) gripDrag.check();",
        // 상한은 지금 보기 폭으로, 자리는 슬라이드 안의 자리로
        r#"cap: () => { const w = $("viewer").clientWidth; return noteWidthCap(w, gutterOf(w), NOTE_GAP, NOTE_NARROW); },"#,
        "scrollTop += anchorDelta(pg.getBoundingClientRect(), a.frac, viewerMid());",
    ];
    assert_has("share.js", &src, &want);
    // 고정 너비가 남아 있지 않다
    assert_lacks("share.js", &src, &["NOTE_W,", "noteW: NOTE_W"]);
    prints("testdata/share_notew.cjs", "NOTEW OK");
}

/// 노트 「오른쪽」 이 들어가지 않는 너비: 판정·단추 칠하기와 화면 연결.
#[test]
fn notes_right_fit() {
    let src = js();
    let want = [
        // 판정은 notesLayout 안에서도 같은 함수로
        r#"return mode === "right" && !notesRightFits(viewerW, gutter, noteW, gap, narrow) ? "below" : mode;"#,
        // applyZoom 이 배치를 정한 뒤 판정을 재고 칠한다(두 갈래 모두)
        "state.notesRightFits = notesRightFits(viewer.clientWidth, gutter, noteW, NOTE_GAP, NOTE_NARROW);\n    paintNotesSwitch();",
        "layout: \"off\" });\n      paintNotesSwitch();\n      return;",
        // 칠하기: 실제 배치로 켜고, 오른쪽은 disabled·title
        r#"paintNotesButtons(document.querySelectorAll("[data-notes]"), notesSwitchState(np.mode, state.notesLayout, state.notesRightFits));"#,
    ];
    assert_has("share.js", &src, &want);
    assert_lacks("share.js", &src, &["b.dataset.notes === np.mode"]);
    assert_has("viewer.css", &read("web/viewer/viewer.css"), &[".gbtn:disabled", ".gbtn:hover:not(:disabled)"]);
    // 공유 화면은 viewer.css 를 읽지 않는다 — share.css 에 비활성 모양·hover 제외가 있어야 한다
    let want = [
        ".share-view .notes-switch .gbtn:disabled { opacity: .45; cursor: default; }",
        ".share-view .notes-switch .gbtn:disabled:hover { background: var(--ui-panel); }",
    ];
    assert_has("share.css", &read("web/share.css"), &want);
    prints("testdata/share_notesfit.cjs", "NOTESFIT OK");
}

/// 낮은 보기 영역(폰 가로)의 슬라이드 맞춤.
#[test]
fn slide_fit_short_view() {
    let want = "z = slideFit(viewer.clientWidth - side, viewer.clientHeight, sw, sh, gutter, fp.mode).z;";
    assert_has("share.js", &js(), &[want]);
    for f in ["web/share.html", "web/viewer/index.html"] {
        let want = [
            r#"id="fit-switch" role="group" aria-label="슬라이드 맞춤" hidden>"#,
            r#"data-slide-fit="page""#,
            r#"data-slide-fit="width""#,
        ];
        assert_has(f, &read(f), &want);
    }
    prints_with("testdata/share_fit.cjs", &[], "FIT OK");
}

/// 노트 판의 여닫기.
#[test]
fn notes_pop() {
    prints("testdata/share_notespop.cjs", "NOTESPOP OK");
}

/// 노트 판의 자리(share.html)·칠하기와 닫기(share.js)·꼴(share.css). 호스트가 기대는 글도 함께 본다.
#[test]
fn notes_pop_place() {
    let html = read("web/share.html");
    assert!(re(r#"id="notes-switch"[^>]* hidden>"#).is_match(&html));
    assert!(re(r#"id="notes-switch"[^>]*>(?s:.)*data-notes="off""#).is_match(&html));
    let sw = cut(&html, r#"id="notes-switch""#, r#"id="look-switch""#);
    let (bar, pop) = sw.split_at(at(sw, r#"<div class="notes-pop" id="notes-pop" role="group""#));
    assert!(bar.ends_with("\n    "));
    // 막대에 바로 보이는 노트 요소는 「노트」 단추 하나다
    assert_eq!(bar.matches("<button").count(), 1);
    let want = [
        r#"id="notes-btn""#,
        r#"aria-controls="notes-pop" aria-expanded="false""#,
        r#"aria-label="슬라이드 노트""#,
        r##"<use href="#i-notes"/>"##,
        r#"<span class="notes-k">노트</span>"#,
    ];
    assert_has("막대", bar, &want);
    let head = r#"<div class="notes-pop" id="notes-pop" role="group" aria-label="슬라이드 노트 위치·글자 크기" hidden>"#;
    assert!(pop.starts_with(head));
    for want in [
        r#"data-notes="off""#,
        r#"data-notes="right""#,
        r#"data-notes="below""#,
        r#"data-note-font="-1""#,
        r#"data-note-font="1""#,
        r#"id="note-fs-val""#,
    ] {
        assert!(pop.matches(want).count() == 1 && !bar.contains(want), "{want} 가 판 안에 하나만 있지 않음");
    }
    assert_has("share.html", &html, &[r#"<symbol id="i-notes""#, r#"<symbol id="i-chevron-down""#]);
    // 인라인 스크립트·style 속성·인라인 사건 처리기를 쓰지 않는다(CSP)
    for bad in [r"<script(?:\s[^>]*)?>[^<]", r"\sstyle=", r"\son[a-z]+="] {
        assert!(!re(bad).is_match(&html), "share.html 에 {bad}");
    }

    let js = js();
    let want = [
        // 숨기면 판도 닫고, 단추의 켜진 표시는 고른 값이 끔인가로
        "$(\"notes-switch\").hidden = state.ended || state.look !== \"slides\" || !state.hasNotes;\n    if ($(\"notes-switch\").hidden) npop.set(false);\n    if ($(\"notes-btn\")) $(\"notes-btn\").classList.toggle(\"on\", np.mode !== \"off\");",
        // 끝난 공유: 막대를 숨기고 판도 닫는다
        "$(\"notes-switch\").hidden = true;\n    npop.set(false);",
        r#"for (const b of document.querySelectorAll("[data-notes]")) b.addEventListener("click", () => setNotesMode(b.dataset.notes));"#,
        r#"for (const b of document.querySelectorAll("[data-note-font]")) b.addEventListener("click", () => stepNoteFont(Number(b.dataset.noteFont)));"#,
    ];
    assert_has("share.js", &js, &want);
    assert_order("share.js", &js, &["const npop = ", "\n  function paintNotesSwitch()"]);

    let want = [
        ".share-view .notes-switch { position: relative; }",
        ".share-view .notes-pop { position: absolute; top: calc(100% + 6px); right: 0; z-index: 60;",
        "background: var(--ui-panel); border: 1px solid var(--ui-line); border-radius: 10px; box-shadow: var(--ui-shadow);",
        // 좁은 폭: 900px 에서 단추 글자를 숨기고, 600px 에서 「오른쪽」 을 숨긴다
        "@media (max-width: 900px) { /* 좁은 폭(호스트 막대의 문턱과 같다): 단추는 아이콘만 — 이름은 aria-label 「슬라이드 노트」 가 남는다 */\n  .share-view .notes-btn .notes-k { display: none; }",
        "@media (max-width: 600px) {\n  .share-view .notes-switch [data-notes=\"right\"] { display: none; }",
    ];
    assert_has("share.css", &read("web/share.css"), &want);
}

/// 그림 설명·크게 보기는 화면에만 있고, 표지는 render 가 쪽을 바꿔 끼운 뒤에만 단다.
#[test]
fn fig_tips_wiring() {
    let want = "@media print { .fig-tip, .fig-lb-close, body > .fig-lb { display: none !important; } }";
    assert_has("share.css", &read("web/share.css"), &[want]);
    let src = js();
    let render = &src[at(&src, "  async function render(")..];
    assert_order("render", render, &["pagesEl.replaceChildren(frag)", "figs.arm()"]);
    assert_eq!(src.matches("figs.arm()").count(), 1);
}
