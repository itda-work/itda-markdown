//! 머리말 읽기와 폴더 기본값 상속 — Go 의 `inherit_test.go` 와 `syntax_test.go`·`slides_test.go`·`code_test.go`·`imagebox_test.go` 의 머리말
//! 시험을 옮긴 것. 우선순위는 문서 머리말 > 가까운 폴더 > 먼 폴더다.

mod common;

use common::{Rendered, fm, front, msg, render, render_fm};
use mdoc::metavalues::meta_values;
use mdoc::schema::FRONTMATTER_SCHEMA;
use mdoc::severity::{SEVERITY_ERROR, SEVERITY_WARNING};
use mdoc::{CodeMeta, FolderMeta, Meta, Options, SlidesMeta};
use mdoc::{
    WARN_FOLDER_SLIDES_UNUSED, WARN_FRONTMATTER_INVALID, WARN_FRONTMATTER_TYPO, WARN_FRONTMATTER_VALUE, WARN_UNKNOWN_CONTAINER,
};

/// 머리말 `text` 인 문서를 문서 폴더의 `_metadata.yml` 하나(`folder`)와 함께.
fn with(text: &str, folder: &str) -> Rendered {
    render_fm(&format!("---\n{text}\n---\n\n# a\n"), &[fm("_metadata.yml", folder)])
}

/// 먼 폴더와 가까운 폴더.
fn two(src: &str, far: &str, near: &str) -> Rendered {
    render_fm(src, &[fm("../_metadata.yml", far), fm("_metadata.yml", near)])
}

/// 경고가 하나이고 그 줄이 `line`, 문구에 `has` 가 있다.
#[track_caller]
fn one_warning(r: &Rendered, line: usize, has: &str) {
    assert!(r.warnings.len() == 1 && r.warnings[0].line == line && r.msg(0).contains(has), "{:?}", r.warnings);
}

// ---- 폴더 상속

#[test]
fn inherit_slides_merged() {
    let r = with("slides:\n  ratio: \"4:3\"", "slides:\n  font-scale: 0.8\n");
    assert_eq!((r.font_scale(), r.ratio()), (0.8, "4:3"));
}

// 문서에 slides 가 없으면 폴더의 slides 는 버리고 안내 하나로 알린다.
#[test]
fn inherit_slides_needs_own_key() {
    let r = render_fm("# b\n", &[fm("_metadata.yml", "slides:\n  font-scale: 0.8\n")]);
    assert_eq!(r.meta.slides, None);
    assert_eq!(r.codes(), [WARN_FOLDER_SLIDES_UNUSED]);
    assert!(r.warnings[0].line == 0 && r.msg(0).starts_with("_metadata.yml: "), "{:?}", r.warnings);
}

// 폴더 slides 를 버릴 때만 안내한다 — 문서가 slides 를 정했거나 폴더 slides 가 꺼짐·틀린 값이면 내지 않는다. 경로는 slides 를 정한 가장
// 가까운 폴더 파일이다.
#[test]
fn folder_slides_unused_hint() {
    let near = |y| vec![fm("_metadata.yml", y)];
    let both = |far, y| vec![fm("../_metadata.yml", far), fm("_metadata.yml", y)];
    let level = "slides:\n  level: 2\n";
    for (doc, folder, hint) in [
        ("# a\n", near("theme: bold\nslides:\n  ratio: \"16:9\"\n"), true),
        ("---\ntitle: t\n---\n\n# a\n", near("slides: true\n"), true),
        ("# a\n", near("slides:\n"), true),
        ("# a\n", both(level, "x: 1\nslides:\n  font-scale: 0.8\n"), true),
        ("---\nslides: true\n---\n\n# a\n", near(level), false),
        ("---\nslides: false\n---\n\n# a\n", near(level), false),
        ("---\nslides:\n  level: 3\n---\n\n# a\n", near(level), false),
        ("# a\n", near("slides: false\n"), false),
        ("# a\n", near("slides: 발표\n"), false),
        ("# a\n", near("theme: bold\n"), false),
        ("# a\n", both(level, "slides: false\n"), false),
        ("# a\n", both(level, "slides: true\n"), true),
    ] {
        let r = render_fm(doc, &folder);
        let got: Vec<_> = r.warnings.iter().filter(|w| w.code == WARN_FOLDER_SLIDES_UNUSED).collect();
        assert_eq!(got.len(), usize::from(hint), "{doc:?} {folder:?}: {got:?}");
        if hint {
            assert!(got[0].line == 0 && msg(got[0]).starts_with("_metadata.yml: "), "{got:?}");
            assert_eq!(r.meta.slides, None);
        }
    }
}

#[test]
fn inherit_slides_false_overrides_folder() {
    assert_eq!(with("slides: false", "slides:\n  font-scale: 0.8\n").meta.slides, None);
}

#[test]
fn inherit_theme_priority() {
    assert_eq!(two("---\n---\n\n# c\n", "theme: classic\n", "theme: bold\n").meta.theme, "bold");
    assert_eq!(two("---\ntheme: mono\n---\n\n# c\n", "theme: classic\n", "theme: bold\n").meta.theme, "mono");
}

// 문서가 적은 false 는 폴더의 true 를 이긴다(0 값과 「안 정함」 이 섞이지 않는다).
#[test]
fn inherit_explicit_false_wins() {
    assert!(!with("toc: false", "toc: true\n").meta.toc);
    assert!(render_fm("---\n---\n\n# a\n", &[fm("_metadata.yml", "toc: true\n")]).meta.toc);
}

// code 는 매핑끼리 키 단위로, 스칼라는 통째로 바꾼다.
#[test]
fn inherit_code_merge_rules() {
    let folder = "code:\n  line-numbers: false\n";
    assert_eq!(render_fm("---\n---\n\n# a\n", &[fm("_metadata.yml", folder)]).line_numbers(), Some(false));
    assert_eq!(with("code: {}", folder).line_numbers(), Some(false));
    assert_eq!(with("code: true", folder).line_numbers(), None);
}

// 모르는 키도 물려받는다. 목록·매핑 값은 통째로 바뀐다.
#[test]
fn inherit_extra_keys() {
    assert_eq!(render_fm("---\n---\n\n# a\n", &[fm("_metadata.yml", "수신: 감사관실\n")]).field("수신").value, "감사관실");
    assert_eq!(with("수신: 기획실", "수신: 감사관실\n").field("수신").value, "기획실");
    assert_eq!(with("참조: [a, b]", "참조: [x]\n").field("참조").list.as_deref().unwrap(), ["a", "b"]);
    assert_eq!(with("custom:\n  b: 2", "custom:\n  a: 1\n").field("custom").value, "b: 2");
    assert_eq!(render_fm("# a\n", &[fm("_metadata.yml", "custom:\n  a: 1\n")]).field("custom").value, "a: 1");
}

// 깨진 파일은 그 파일만 건너뛰고 경고한다.
#[test]
fn inherit_broken_folder_yaml() {
    let r = two("---\ntheme: classic\n---\n\n# a\n", "toc: [겹침\n", "papersize: a4-landscape\n");
    assert_eq!(r.meta.paper_size, "a4-landscape");
    assert_eq!(r.codes(), [WARN_FRONTMATTER_INVALID]);
    one_warning(&r, 0, "../_metadata.yml: YAML 을 읽지 못해 건너뜀");
}

// 읽지 못한 파일·매핑이 아닌 파일도 같다. 주석만 있는 파일은 조용히 지나간다.
#[test]
fn inherit_unreadable_and_non_mapping() {
    let unreadable =
        FolderMeta {
            rel: "../_metadata.yml".to_owned(), err: "파일이 너무 큼(64KB 넘음)".to_owned(), ..FolderMeta::default()
        };
    let r = render_fm("---\n---\n\n# a\n", &[unreadable, fm("_metadata.yml", "- a\n- b\n"), fm("s/_metadata.yml", "# 주석만\n")]);
    assert_eq!(r.codes(), [WARN_FRONTMATTER_INVALID; 2]);
    assert!(r.warnings.iter().all(|w| w.line == 0));
    assert!(r.msg(0).contains("파일이 너무 큼") && r.msg(1).contains("키: 값 모양"));
    assert!(r.folder.is_empty());
}

// 폴더에서 온 키의 값 경고는 그 파일의 경로·줄로 낸다.
#[test]
fn inherit_folder_value_warning_label() {
    let r = with("slides:\n  font-scale: 1.2", "toc: 안녕\nslides:\n  ratio: \"16:10\"\n");
    assert_eq!(r.codes(), [WARN_FRONTMATTER_VALUE; 2]);
    assert!(r.warnings.iter().all(|w| w.line == 0));
    assert!(r.msg(0).starts_with("_metadata.yml 1줄: frontmatter toc:"), "{:?}", r.warnings);
    assert!(r.msg(1).starts_with("_metadata.yml 3줄: frontmatter slides.ratio:"), "{:?}", r.warnings);
}

// 문서가 이긴 키의 폴더 경고는 나오지 않는다(별칭으로 적었어도).
#[test]
fn inherit_doc_override_drops_folder_warning() {
    let r = with("toc: false\nslides:\n  ratio: \"4:3\"", "toc: 안녕\nslides:\n  ratio: \"16:10\"\n");
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let r = with("slides:\n  font-scale: 1.2", "slides:\n  font_scale: bad\n");
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

// 문서의 YAML 이 깨졌으면 폴더 상속 없이 원문 전체가 본문이다.
#[test]
fn inherit_broken_doc_yaml() {
    let r = with("toc: [겹침", "toc: true\n");
    assert!(!r.meta.toc);
    assert_eq!(r.codes(), [WARN_FRONTMATTER_INVALID]);
    assert!(r.body.starts_with("---\ntoc: [겹침".as_bytes()));
}

// 적용 목록은 적용된 파일만, 가까운 것부터다.
#[test]
fn inherit_folder_list() {
    let folder = [
        fm("../../_metadata.yml", "toc: true\n"),
        fm("../_metadata.yml", "toc: [깨짐\n"),
        fm("_metadata.yml", "theme: classic\n"),
    ];
    assert_eq!(render_fm("# a\n", &folder).folder, ["_metadata.yml", "../../_metadata.yml"]);
}

#[test]
fn inherit_none_unchanged() {
    let r = front("theme: classic\ntoc: true");
    assert!(r.meta.theme == "classic" && r.meta.toc && r.folder.is_empty() && r.warnings.is_empty());
}

// 별칭은 정규 이름으로 견준다 — 어느 층의 표기가 별칭이어도 우선순위는 그대로다.
#[test]
fn inherit_alias_normalized() {
    let doc = "---\nslides:\n  font-scale: 1.2\n---\n\n# a\n";
    assert_eq!(two(doc, "slides:\n  font-scale: 0.8\n", "slides:\n  font_scale: 0.9\n").font_scale(), 1.2);
    assert_eq!(with("slides:\n  fontscale: 1.2", "slides:\n  font-scale: 0.8\n").font_scale(), 1.2);
    assert_eq!(with("slides:\n  font-scale: 1.2", "slides:\n  fontscale: 0.8\n").font_scale(), 1.2);
}

// 폴더 파일의 같은 키는 문서처럼 마지막이 이긴다. 파일을 버리지 않는다.
#[test]
fn inherit_duplicate_folder_last_key_wins() {
    let r = with("theme: mono", "theme: classic\ntheme: bold\n");
    assert!(r.meta.theme == "mono" && r.warnings.is_empty() && r.folder == ["_metadata.yml"], "{:?}", r.warnings);
    assert_eq!(render_fm("# a\n", &[fm("_metadata.yml", "theme: classic\ntheme: bold\n")]).meta.theme, "bold");
    assert_eq!(render_fm("# plain\n", &[fm("_metadata.yml", "slides: false\nslides: true\n")]).meta.slides, None);
    assert_eq!(with("slides: {}", "slides:\n  ratio: \"4:3\"\n  aspect: \"16:9\"\n").ratio(), "16:9");
    // 모르는 키도 하나로 준다
    let r = render_fm("# a\n", &[fm("_metadata.yml", "수신: 감사관실\n수신: 기획실\n")]);
    assert_eq!((r.meta.extra.len(), &r.field("수신").value[..]), (1, "기획실"));
}

// 문서가 slides: true(또는 빈 값)로 슬라이드임만 정했으면 하위 설정은 폴더 매핑이 채운다.
#[test]
fn inherit_slides_true_fills_from_folder() {
    let r = with("slides: true", "slides:\n  font-scale: 0.8\n  ratio: \"4:3\"\n");
    assert_eq!((r.font_scale(), r.ratio()), (0.8, "4:3"));
    assert_eq!(with("slides:", "slides:\n  font-scale: 0.8\n").font_scale(), 0.8);
    let r = with("slides: true", "slides:\n  font-scale: bad\n");
    one_warning(&r, 0, "_metadata.yml 2줄: frontmatter slides.font-scale");
}

// 목록 안 매핑의 중복 키는 건드리지 않는다.
#[test]
fn inherit_sequence_mapping_duplicate_not_disturbed() {
    let r = render_fm("# body\n", &[fm("_metadata.yml", "theme: mono\nauthor:\n  - name: first\n    name: second\n")]);
    assert_eq!((&r.meta.theme[..], &r.meta.author[..]), ("mono", &["first".to_owned()][..]));
    assert!(r.warnings.is_empty() && r.folder == ["_metadata.yml"]);
}

#[test]
fn inherit_slides_last_key_wins() {
    let folder = "slides:\n  font-scale: 0.8\n";
    assert_eq!(with("slides: true\nslides: false", folder).meta.slides, None);
    assert_eq!(with("slides: true\nslides:\n  font-scale: 1.2", folder).font_scale(), 1.2);
}

// 같은 파일의 두 slides 맵은 합치지 않는다 — 폴더가 있든 없든 마지막 맵만 쓴다.
#[test]
fn inherit_doc_duplicate_semantics_stable() {
    let text = "slides:\n  ratio: \"4:3\"\nslides:\n  font-scale: 1.2";
    let folder = with(text, "theme: mono\n");
    assert_eq!((front(text).ratio(), folder.ratio(), &folder.meta.theme[..]), ("", "", "mono"));
}

// 별칭은 slides·code 바로 아래에서만 본다.
#[test]
fn inherit_alias_only_direct_children() {
    let r = with("slides: true", "theme: mono\nslides:\n  custom:\n    aspect: x\n    ratio: y\n");
    assert_eq!(r.meta.theme, "mono");
    one_warning(&r, 0, "slides.custom 는 모르는 키");
}

// 폴더가 적용돼도 문서의 경고는 폴더가 없을 때와 같다 — 같은 키의 앞 값 경고가 남는다.
#[test]
fn tidy_keeps_earlier_duplicate_warnings() {
    for r in [with("toc: 안녕\ntoc: true", "theme: classic\n"), front("toc: 안녕\ntoc: true")] {
        assert!(r.meta.toc);
        one_warning(&r, 2, "toc");
    }
}

#[test]
fn folder_warnings_match_no_folder() {
    for text in [
        "toc: true\ntoc: bad",
        "toc: bad\ntoc: true",
        "slides:\n  font-scale: 1.2\n  font-scale: bad",
        "slides:\n  font_scale: bad",
        "slides:\n  fontscale: 0.1\n  font-scale: 2",
        "slides:\n  aspect: \"5:4\"\n  custom: 1",
        "code:\n  line_numbers: 켬\n  line-numbers: false",
        "code:\n  linenumbers: 켬",
        "slides: 발표\ncode: 켬",
        "수신: 감사관실\n수신: 기획실\ntoc-depth: 9",
        "slides:\n  level: 0\nslides:\n  transition: wipe",
    ] {
        let (none, folder) = (front(text), with(text, "수신: 폴더\n"));
        assert_eq!(folder.folder.len(), 1);
        assert!(!none.warnings.is_empty(), "{text}");
        assert_eq!(none.warnings, folder.warnings, "{text}");
    }
    for text in ["toc: true\ntoc:", "slides: true\nslides: false"] {
        assert!(front(text).warnings.is_empty() && with(text, "수신: 폴더\n").warnings.is_empty(), "{text}");
    }
}

// 폴더 파일의 값 경고는 그 파일에 적힌 표기와 줄로 나고, key 는 정규 경로다.
#[test]
fn folder_warning_keeps_written_alias() {
    let r = with("slides: true", "theme: classic\nslides:\n  font_scale: bad\n");
    one_warning(&r, 0, "_metadata.yml 3줄: frontmatter slides.font_scale:");
    assert_eq!(r.warnings[0].key, "slides.font-scale");
    // 같은 파일 안에서는 마지막 키만 경고한다
    let r = with("slides: true", "slides:\n  font-scale: 0.8\n  font_scale: bad\n");
    one_warning(&r, 0, "_metadata.yml 3줄: frontmatter slides.font_scale:");
    assert_eq!(r.font_scale(), 0.0);
    // 가까운 폴더가 별칭으로 덮으면 가까운 파일의 표기·줄이다
    let doc = "---\nslides: true\n---\n\n# a\n";
    let r = two(doc, "slides:\n  font-scale: 0.8\n", "\nslides:\n  fontscale: 9\n");
    one_warning(&r, 0, "_metadata.yml 3줄: frontmatter slides.fontscale:");
    assert!(!r.msg(0).starts_with("../"));
    one_warning(&with("slides:\n  font_scale: bad", "slides:\n  font-scale: 0.8\n"), 3, "slides.font_scale");
}

// 모르는 하위 키의 경고는 이긴 쪽의 줄이다 — 파일 이름과 줄이 서로 다른 원본에서 섞이지 않는다.
#[test]
fn inherit_unknown_key_warning_lines() {
    one_warning(&with("slides:\n\n\n\n  custom: document", "slides:\n  custom: folder\n"), 6, "slides.custom");
    let doc = "---\nslides: true\n---\n\n# body\n";
    let r = two(doc, "slides:\n  custom: far\n", "slides:\n\n\n\n  custom: near\n");
    one_warning(&r, 0, "_metadata.yml 5줄:");
    let r = with("slides:\n\n\n  font-scale: bad", "slides:\n  font-scale: 0.8\n");
    one_warning(&r, 5, "slides.font-scale");
    assert_eq!(r.body, b"\n\n\n\n\n\n\n# a\n"); // 본문의 줄이 밀리지 않는다
}

// 적용된 폴더 파일이 없으면 정리를 돌리지 않는다.
#[test]
fn no_folder_skips_tidy() {
    let r = front("toc: true\ntoc: bad");
    assert!(r.meta.toc && r.warnings.len() == 1);
    let r = front("toc: true\ntoc:");
    assert!(r.meta.toc && r.warnings.is_empty());
    let r = front("slides:\n  font-scale: 1.2\n  font-scale: bad");
    assert!(r.font_scale() == 1.2 && r.warnings.len() == 1);
    assert_eq!(front("code:\n  line-numbers: false\n  line-numbers:").line_numbers(), Some(false));
    let r = front("수신: 감사관실\n수신: 기획실");
    assert_eq!((r.meta.extra.len(), &r.field("수신").value[..]), (2, "감사관실"));
    one_warning(&front("slides:\n  font_scale: bad"), 3, "slides.font_scale");
}

// ---- 읽기

#[test]
fn frontmatter() {
    let r = render(
        "---
title: 2026년 4분기 사업 계획
subtitle: 영업본부
author: [홍길동, {name: 김철수}]
date: 2026-10-02
lang: ko
toc: true
toc-depth: 2
number-sections: true
papersize: A4-landscape
theme: classic
cover: true
doc-no: 기획-2026-041
version: \"1.2\"
classification: 대외비
organization: 잇다워크
수신: 각 부서장
참조: [재무팀, 법무팀]
시행일: 2026-10-05
결재:
  담당: 홍길동
---

본문
",
    );
    let s = str::to_owned;
    let want = Meta {
        present: true,
        title: s("2026년 4분기 사업 계획"),
        subtitle: s("영업본부"),
        author: vec![s("홍길동"), s("김철수")],
        date: s("2026-10-02"),
        lang: s("ko"),
        toc: true,
        toc_depth: 2,
        number_sections: true,
        paper_size: s("a4-landscape"),
        theme: s("classic"),
        cover: true,
        doc_no: s("기획-2026-041"),
        version: s("1.2"),
        classification: s("대외비"),
        organization: s("잇다워크"),
        extra: r.meta.extra.clone(),
        ..Meta::default()
    };
    assert_eq!(r.meta, want);
    let keys: Vec<&str> = r.meta.extra.iter().map(|f| &f.key[..]).collect();
    assert_eq!(keys, ["수신", "참조", "시행일", "결재"]);
    assert_eq!(r.field("참조").value, "재무팀, 법무팀");
    assert_eq!(r.field("참조").list.as_ref().map(Vec::len), Some(2));
    assert_eq!(r.field("결재").value, "담당: 홍길동");
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    // 머리말 자리를 빈 줄로 채워 본문의 줄이 원문과 같다
    assert_eq!(r.body, ["\n".repeat(23).as_str(), "본문\n"].concat().as_bytes());
}

#[test]
fn frontmatter_defaults_and_errors() {
    let m = render("본문").meta;
    assert!(!m.present && m.toc_depth == 3 && m.paper_size == "a4");
    for src in ["---\ntitle: [닫히지 않음\n---\n\n본문\n", "---\n그냥 글\n---\n"] {
        let r = render(src);
        assert_eq!((r.meta, r.body), (Meta::default(), src.as_bytes().to_vec()));
        assert_eq!(r.warnings.iter().map(|w| w.code).collect::<Vec<_>>(), [WARN_FRONTMATTER_INVALID]);
    }
    let r = render("---\n\n본문\n"); // 닫는 줄이 없으면 머리말이 아니다
    assert!(!r.meta.present && r.warnings.is_empty());
    let r = render("---\ntoc: 네\ntoc-depth: 9\npapersize: letter\ntitle: [a, b]\n---\n");
    assert_eq!(r.meta, Meta { present: true, ..Meta::default() });
    assert_eq!(r.codes(), [WARN_FRONTMATTER_VALUE; 4]);
    assert_eq!(r.warnings.iter().map(|w| w.line).collect::<Vec<_>>(), [2, 3, 4, 5]);
    assert_eq!(front("title: <script>alert(1)</script>").meta.title, "<script>alert(1)</script>");
}

// 렌더가 줄 끝과 BOM 을 고른 다음 머리말을 읽고, 폴더 기본값·심각도까지 결과에 싣는다.
#[test]
fn render_reads_frontmatter() {
    let html = |r: &mdoc::RenderResult| String::from_utf8(r.html.clone()).unwrap();
    let r = mdoc::render("\u{feff}---\r\ntitle: 제목\r\n---\r\n\r\n본문\r\n".as_bytes(), &Options::default()).unwrap();
    assert_eq!(r.meta.title, "제목");
    assert!(html(&r).ends_with(">본문</p>\n") && !html(&r).contains("제목"), "{}", html(&r));

    let opts = Options {
        folder_meta: vec![fm("_metadata.yml", "toc: 안녕\ntheme: bold\n")],
        container_names: Some(vec!["box".to_owned()]),
        ..Options::default()
    };
    let r = mdoc::render("---\nslide: true\n---\n\n:::모름\n글\n:::\n".as_bytes(), &opts).unwrap();
    assert_eq!((&r.meta.theme[..], &r.folder_meta[..]), ("bold", &["_metadata.yml".to_owned()][..]));
    let got: Vec<_> = r.warnings.iter().map(|w| (w.line, w.code, w.severity)).collect();
    let want = [
        (0, WARN_FRONTMATTER_VALUE, SEVERITY_WARNING),
        (2, WARN_FRONTMATTER_TYPO, SEVERITY_WARNING),
        (5, WARN_UNKNOWN_CONTAINER, SEVERITY_ERROR),
    ];
    assert_eq!(got, want);

    // 읽지 못한 머리말은 본문으로 나간다
    let r = mdoc::render("---\ntitle: [닫히지 않음\n---\n\n본문\n".as_bytes(), &Options::default()).unwrap();
    assert!(!r.meta.present && html(&r).contains("title: [닫히지 않음"), "{}", html(&r));
    assert_eq!(r.warnings.iter().map(|w| w.code).collect::<Vec<_>>(), [WARN_FRONTMATTER_INVALID]);
}

#[test]
fn slides_meta() {
    let zero = SlidesMeta::default;
    let ratio = |r: &str| SlidesMeta { ratio: r.to_owned(), ..zero() };
    let transition = |t: &str| SlidesMeta { transition: t.to_owned(), ..zero() };
    let scale = |f| SlidesMeta { font_scale: f, ..zero() };
    let full = SlidesMeta { level: 2, transition: "slide".to_owned(), incremental: true, ..ratio("4:3") };
    for (text, want, warns) in [
        ("", None, 0),
        ("slides: true", Some(zero()), 0),
        ("slides:", Some(zero()), 0),
        ("slides: false", None, 0),
        ("slides:\n  ratio: \"4:3\"\n  level: 2\n  transition: slide\n  incremental: true", Some(full), 0),
        ("slides:\n  ratio: 16/9", Some(ratio("16:9")), 0),
        ("slides:\n  ratio: \"21:9\"\n  level: 9\n  transition: flip\n  incremental: 예\n  theme: dark", Some(zero()), 5),
        ("slides:\n  transition: zoom", Some(transition("zoom")), 0),
        ("slides:\n  transition: push", Some(transition("push")), 0),
        ("slides:\n  transition: cover", Some(transition("cover")), 0),
        ("slides:\n  transition: none", Some(transition("none")), 0),
        ("slides:\n  transition: Zoom", Some(transition("zoom")), 0),
        ("slides:\n  transition: wipe", Some(zero()), 1),
        ("slides: 발표", None, 1),
        // 소수·따옴표 숫자는 정수가 아니다 — 잘라 받지 않는다
        ("slides:\n  level: 2.9", Some(zero()), 1),
        ("slides:\n  slide-level: 6.5", Some(zero()), 1),
        ("slides:\n  level: \"2\"", Some(zero()), 1),
        ("slides: [a, b]", None, 1),
        ("slides:\n  font-scale: 0.8", Some(scale(0.8)), 0),
        ("slides:\n  font-scale: 1", Some(scale(1.0)), 0),
        ("slides:\n  fontscale: 0.6\n  ratio: \"4:3\"", Some(SlidesMeta { font_scale: 0.6, ..ratio("4:3") }), 0),
        ("slides:\n  font_scale: 1.5", Some(scale(1.5)), 0),
        ("slides:\n  font-scale: 2", Some(zero()), 1),
        ("slides:\n  font-scale: 0.59", Some(zero()), 1),
        ("slides:\n  font-scale: 크게", Some(zero()), 1),
        ("slides:\n  font-scale: \"0.8\"", Some(zero()), 1),
        ("slides:\n  font-scale: .nan", Some(zero()), 1),
        ("slides:\n  font-scale: [1]", Some(zero()), 1),
        ("slides:\n  font-scale:", Some(zero()), 1),
    ] {
        let r = front(text);
        assert_eq!(r.meta.slides, want, "{text}");
        assert_eq!(r.warnings.len(), warns, "{text}: {:?}", r.warnings);
    }
}

// 모르는 전환의 경고는 받는 값 여섯을 스키마 열거와 같은 차례로 모두 적는다.
#[test]
fn slides_transition_warning() {
    let r = front("title: t\nslides:\n  transition: flip");
    assert_eq!(r.codes(), [WARN_FRONTMATTER_VALUE]);
    one_warning(&r, 4, "slides.transition: none·fade·slide·zoom·push·cover 이어야");
    let key = FRONTMATTER_SCHEMA.iter().find(|k| k.group == "slides" && k.key == "transition").unwrap();
    assert_eq!(key.values.join("·"), "none·fade·slide·zoom·push·cover");
}

#[test]
fn slides_font_scale_warning() {
    let r = front("title: t\nslides:\n  font-scale: 2\n  size: big");
    assert_eq!(r.codes(), [WARN_FRONTMATTER_VALUE; 2]);
    let m = r.msg(0);
    assert!(r.warnings[0].line == 4 && m.contains("slides.font-scale") && m.contains("0.6~1.5"), "{m}");
    assert!(r.msg(1).contains("incremental·font-scale·text-size)"), "{}", r.msg(1));
}

// pt 숫자 또는 「18pt」, 10~32. 별칭도 받고, 폴더 값은 문서가 이긴다.
#[test]
fn slides_text_size() {
    let size = |r: &Rendered| r.meta.slides.as_ref().unwrap().text_size;
    for (v, want) in [("18", 18.0), ("18pt", 18.0), ("\"16.5pt\"", 16.5), ("10", 10.0), ("32", 32.0)] {
        let r = front(&format!("slides:\n  text-size: {v}"));
        assert!(size(&r) == want && r.warnings.is_empty(), "{v}: {:?}", r.warnings);
    }
    for v in ["9", "33", "18px", "big", "[18]"] {
        let r = front(&format!("title: t\nslides:\n  text-size: {v}"));
        assert!(size(&r) == 0.0 && r.msg(0).contains("10~32"), "{v}");
        one_warning(&r, 4, "slides.text-size");
    }
    for k in ["textsize", "text_size"] {
        let r = front(&format!("slides:\n  {k}: 20"));
        assert!(size(&r) == 20.0 && r.warnings.is_empty(), "{k}");
    }
    let r = with("slides:\n  text-size: 20", "slides:\n  text-size: 15\n  font-scale: 0.8\n");
    assert_eq!((size(&r), r.font_scale()), (20.0, 0.8));
    assert_eq!(size(&with("slides: true", "slides:\n  text-size: 15\n")), 15.0);
}

// 「정하지 않음」(None)과 false 를 가른다.
#[test]
fn code_meta() {
    let set = |line_numbers| Some(CodeMeta { line_numbers });
    for (text, want, warns) in [
        ("", None, 0),
        ("code: true", set(None), 0),
        ("code:", set(None), 0),
        ("code: false", set(Some(false)), 0),
        ("code:\n  line-numbers: false", set(Some(false)), 0),
        ("code: {line-numbers: false}", set(Some(false)), 0),
        ("code:\n  line-numbers: true", set(Some(true)), 0),
        ("code:\n  linenumbers: false", set(Some(false)), 0),
        ("code:\n  line_numbers: false", set(Some(false)), 0),
        ("code:\n  line-numbers: 아니오", set(None), 1),
        ("code:\n  line-numbers: 1", set(None), 1),
        ("code:\n  line-numbers:", set(None), 0),
        ("code:\n  size: big", set(None), 1),
        ("code: 발표", None, 1),
        ("code: [a, b]", None, 1),
    ] {
        let r = front(text);
        assert_eq!(r.meta.code, want, "{text}");
        assert_eq!(r.warnings.len(), warns, "{text}: {:?}", r.warnings);
    }
    let r = front("title: t\ncode:\n  line-numbers: 끔\n  size: big");
    assert_eq!(r.codes(), [WARN_FRONTMATTER_VALUE; 2]);
    let m = r.msg(0);
    assert!(r.warnings[0].line == 4 && m.contains("code.line-numbers") && m.contains("true 또는 false"), "{m}");
    assert!(r.msg(1).contains("line-numbers)"), "{}", r.msg(1));
}

#[test]
fn image_box_frontmatter() {
    let keys = |r: &Rendered| r.warnings.iter().map(|w| (w.code, w.key.clone())).collect::<Vec<_>>();
    let bad = |k: &str| (WARN_FRONTMATTER_VALUE, k.to_owned());
    let r = front("image-margin: 12pt 6\nimage-padding: 0");
    assert_eq!((&r.meta.image_margin[..], &r.meta.image_padding[..]), ("12pt 6px", "0px"));
    let v = meta_values(&r.meta);
    assert_eq!((&v["image-margin"][..], &v["image-padding"][..]), ("12pt 6px", "0px"));
    let r = front("image-margin: 10%\nimage-padding: [1, 2]");
    assert_eq!(keys(&r), [bad("image-margin"), bad("image-padding")]);
    assert_eq!(keys(&front("image-margin: -2pt")), [bad("image-margin")]);
    assert_eq!(render_fm("![](a.png)\n", &[fm("_metadata.yml", "image-padding: 3pt\n")]).meta.image_padding, "3pt");
    assert_eq!(with("image-margin: 1pt", "image-margin: 9pt 9pt\n").meta.image_margin, "1pt");
    // 단위도 키도 대소문자를 가린다
    let r = front("image-margin: 4PT\nImage-Padding: 2pt");
    assert_eq!(keys(&r), [bad("image-margin"), (WARN_FRONTMATTER_TYPO, "Image-Padding".to_owned())]);
    assert!(r.meta.image_margin.is_empty() && r.meta.image_padding.is_empty());
}
