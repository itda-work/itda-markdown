//! `web/testdata/*.cjs` 를 node 로 돌리는 시험(Go 판 `web/*_test.go`). 무엇을 보는지는 저마다의 cjs 머리 주석에 있다.
//!
//! node 가 없으면 건너뛴다(`ITDA_MARKDOWN_STRICT=1` 이면 실패한다). 실제 레이아웃·그리기·실기 입력은 보지 않는다.

use testkit::{Node, cut, node, read};

/// 스크립트와 인자(모두 `web/` 안의 경로)로 준비한다.
fn script(files: &[&str]) -> Option<Node> {
    Some(node()?.web(files))
}

/// 사례 수까지 못박은 것. 이름·사례 수·스크립트와 인자.
macro_rules! cases {
    ($($test:ident: $name:literal, $n:literal, $files:expr;)*) => {$(
        #[test]
        fn $test() {
            if let Some(n) = script(&$files) {
                n.cases($name, $n);
            }
        }
    )*};
}

/// 사례 수는 0 이 아니기만 하면 되는 것.
macro_rules! done {
    ($($test:ident: $name:literal, $files:expr;)*) => {$(
        #[test]
        fn $test() {
            if let Some(n) = script(&$files) {
                n.done($name);
            }
        }
    )*};
}

// 끝의 "" 는 web 폴더다
cases! {
    ask: "R965 ASK", 58, ["testdata/ask.cjs", "ask.js", "slides.js"];
    code_copy_present: "R160 CODECOPY PRESENT", 83, ["testdata/code_copy_present.cjs", "", "codecopy.js"];
    cover_id: "COVERID", 10, ["testdata/cover_id.cjs", "slides.js"];
    share_fig_tips: "FIGTIP", 120, ["testdata/fig_tips.cjs", "pager.js", "slides.js", "share.js"];
    glossary: "R135 GLOSSARY", 200, ["testdata/glossary.cjs", "glossary.js", "ask.js", "pager.js", "share.js"];
    lightbox: "R174 LIGHTBOX", 59, ["testdata/lightbox.cjs", "lightbox.js"];
    lightbox_present: "R174 LIGHTBOX PRESENT", 41, ["testdata/lightbox_present.cjs", "", "lightbox.js"];
    share_link_off: "LINKOFF", 32, ["testdata/link_off.cjs", "pager.js", "slides.js", "share.js"];
    slide_note_lines: "NOTELINES", 47, ["testdata/note_lines.cjs", "slides.js", "pager.js", "incr.js"];
    pager_code_fit: "CODEFIT", 19, ["testdata/pager_codefit.cjs", "pager.js"];
    pager_words: "WORDS", 9, ["testdata/pager_words.cjs", "pager.js"];
    present_ink: "PRESENT INK", 1042, ["testdata/present_ink.cjs", ""];
    present_zoom: "PRESENT ZOOM", 292, ["testdata/present_zoom.cjs", ""];
    slide_bg_caption: "BGCAP", 6, ["testdata/slide_bg_cap.cjs", "slides.js"];
    slide_body_scale: "SLIDESCALE", 41, ["testdata/slide_scale.cjs", "slides.js", "incr.js"];
    share_toc_fold: "TOCFOLD", 67, ["testdata/toc_fold.cjs", "pager.js", "slides.js", "share.js"];
    share_toc_number: "TOCNUMBER", 22, ["testdata/toc_number.cjs", "pager.js", "slides.js", "share.js"];
    share_toc_reveal: "TOCREVEAL", 47, ["testdata/toc_reveal.cjs", "pager.js", "slides.js", "share.js"];
    whiteboard: "WHITEBOARD", 761, ["testdata/whiteboard.cjs", ""];
}

done! {
    eyebrow_lead_in: "LEADIN", ["testdata/leadin.cjs", "slides.js", "pager.js"];
    eyebrow_paginate: "PAGERLEADIN", ["testdata/pager_leadin.cjs", "pager.js"];
    incr_parts: "INCR", ["testdata/incr.cjs"];
    notes_layout: "NOTES", ["testdata/notes_layout.cjs"];
    pager_fit_images: "PAGER", ["testdata/pager_fitimages.cjs", "pager.js"];
    pager_fit_math: "PAGER", ["testdata/pager_fitmath.cjs", "pager.js"];
    pager_nav_keys: "PAGERNAV", ["testdata/pager_nav.cjs", "pager.js"];
    pager_size_diagrams: "PAGER", ["testdata/pager_diagrams.cjs", "pager.js"];
    paginate_sliced: "PAGERSLICED", ["testdata/pager_sliced.cjs", "pager.js"];
}

/// 쪽 경계. 이 스크립트는 끝줄이 없고 종료 코드로만 알린다.
#[test]
fn pager_page_bands() {
    if let Some(n) = script(&["testdata/pager_bands.cjs"]) {
        n.run();
    }
}

/// pager.js 에서 소스 그대로 떼어 낸 `splitPre`.
fn split_pre(pager: &str) -> &str {
    cut(pager, "  function splitPre(", "\n  // ---- 문단")
}

/// 조각마다 `data-line` 이 그 조각의 첫 원문 줄이다.
#[test]
fn pager_split_pre_lines() {
    if let Some(n) = script(&["testdata/pager_split.cjs"]) {
        n.part(split_pre(&read("web/pager.js"))).done("PAGER");
    }
}

/// 쪽을 넘어 나뉜 번호 목록의 번호가 이어진다.
#[test]
fn pager_split_list_start() {
    if let Some(n) = script(&["testdata/pager_list.cjs"]) {
        n.part(cut(&read("web/pager.js"), "  function splitChildren(", "\n  // ---- 표:")).done("PAGERLIST");
    }
}

/// 한 쪽보다 높은 표 행.
#[test]
fn pager_split_tall_row() {
    if let Some(n) = script(&["testdata/pager_rowsplit.cjs"]) {
        n.part(cut(&read("web/pager.js"), "  const BLOCK_TAGS", "\n  // ---- .fit 그림")).done("PAGERROW");
    }
}

/// 둘째 인자(떼어 낸 splitPre)가 없어도 스크립트가 옆의 pager.js 에서 떼어 끝까지 돈다.
#[test]
fn code_copy() {
    let files = ["testdata/code_copy.cjs", "codecopy.js"];
    let (Some(with), Some(alone)) = (script(&files), script(&files)) else { return };
    with.part(split_pre(&read("web/pager.js"))).cases("R160 CODECOPY", 273);
    alone.cases("R160 CODECOPY", 273);
}

#[test]
fn code_lines() {
    if let Some(n) = script(&["testdata/code_lines.cjs", "codelines.js"]) {
        n.part(split_pre(&read("web/pager.js"))).web(&["share.js"]).cases("R172 CODELINES", 169);
    }
}
