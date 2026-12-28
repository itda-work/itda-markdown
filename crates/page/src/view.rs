//! 문서 조립. mdoc 이 낸 본문 앞에 표지(또는 제목 블록)와 목차를 붙여 "문서 흐름" HTML 하나로 만든다. 쪽 나눔은 화면(pager.js)이 이 흐름을
//! A4 상자에 나눠 담아 한다.
//!
//! 표지·제목 블록·목차의 HTML 구조는 여기서 정한 한 가지다. 테마는 CSS 로 배치만 바꾼다. 메타 값은 모두 글자로 이스케이프한다 — frontmatter 는
//! 메일·웹에서 온 문서에도 있다.

use std::collections::BTreeMap;

use gostd::json::{Object, float, list, string};
use mdoc::liststyle::LIST_PLAIN;
use mdoc::{EditorCodeBlock, Fix, Meta, RenderResult, SpeakerNote, TocItem, Warning, render_toc};

use crate::theme::{Theme, ThemeInfo, meta_key_char};

/// 머리글·바닥글의 한 조각이다. `text` 는 글자 그대로, `field` 는 화면이 채울 자리(page·pages)다. HTML 로 넘기지 않는 것은 frontmatter 값이
/// 머리글에 들어가기 때문이다 — 화면은 textContent 로만 넣는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub text: String,
    pub field: &'static str,
}

/// 왼쪽·가운데·오른쪽 세 자리다. 빈 자리는 JSON 에서 `null` 이다.
pub type Slots = [Vec<Part>; 3];

/// 화면에 넘기는 문서 하나다.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub path: Vec<u8>,
    pub file_name: Vec<u8>,
    /// 창 제목·PDF 기본 이름
    pub title: Vec<u8>,
    pub theme: String,
    /// 문서가 frontmatter 로 고른 테마(없거나 모르면 빈 글)다. 화면에서 테마를 바꿔도 이 값은 그대로다.
    pub doc_theme: String,
    /// `doc_theme` 이 폴더 `_metadata.yml` 에서 왔을 때 그 파일의 문서 기준 상대 경로다(테마 고르기가 「(폴더 설정: …)」 으로 출처를 보인다).
    /// 문서 자신이 theme: 을 정했거나 `doc_theme` 이 비면 빈 글.
    pub doc_theme_from: String,
    pub themes: Vec<ThemeInfo>,
    /// a4 · a4-landscape
    pub paper: String,
    pub lang: String,
    pub html: Vec<u8>,
    /// JSON 에 실을 편집기 토큰. 렌더는 채우지 않는다 — 앱이 필요할 때 `editor_code_blocks` 를 여기로 옮긴다
    pub editor_tokens: Vec<EditorCodeBlock>,
    /// 렌더가 낸 편집기 코드 블록 토큰이다. JSON 에 싣지 않는다
    pub editor_code_blocks: Vec<EditorCodeBlock>,
    pub header: Slots,
    pub footer: Slots,
    /// 발표자 노트(`:::speaker`)의 글이다 — 렌더 옵션 speaker 를 켰을 때만 있다. HTML 에는 어느 옵션으로도 없다.
    pub speaker: Vec<SpeakerNote>,
    /// 발표자 노트의 여는 줄이다(옵션과 상관없이 채운다). JSON 에는 싣지 않는다 — 묶기가 뺀 수를 알릴 때 쓴다.
    pub speaker_lines: Vec<usize>,
    pub h1_break: bool,
    pub h1_always: bool,
    /// 목록 기호 사다리다: "" · "gaejosik" · "gongmun" · "gaejosik gongmun". 화면이 body 의 list-<값> 클래스로 건다. 문서의 list-style, 없으면
    /// 테마의 것(plain 은 빈 글).
    pub list_style: String,
    /// 사이드바용 제목 트리다(toc 설정과 무관하게 늘 채운다). 비면 JSON 에서 `null` 이다.
    pub toc: Vec<TocItem>,
    /// 렌더하지 못했으면(`error`) `None` 이다
    pub warnings: Option<Vec<Warning>>,
    pub remote_images: usize,
    pub remote_allowed: bool,
    /// 다시 렌더할 때마다 오른다(화면이 바뀐 것을 안다)
    pub version: i64,
    /// 테마 묶음의 판이다. 사용자 테마 폴더가 바뀌면 오르고, 화면은 테마 CSS 를 다시 받는다.
    pub theme_rev: i64,
    /// 보이는 테마의 내용 지문이다([`Theme::hash`]). 재시작을 넘어 이어지는 공유 화면이 쓴다 — 문서 창은 `theme_rev` 를 쓴다.
    pub theme_hash: String,
    /// 사용자 테마 폴더가 있는지(회사 테마 만들기·폴더 열기를 보일지)다. 경로는 보내지 않는다.
    pub user_themes: bool,
    /// 테마 CSS 를 가둘 수 있는 엔진인지다(옛 WebKit 이면 거짓 — 회사 테마를 쓰지 않는다).
    pub scope_ok: bool,
    /// 발표 설정이다(frontmatter slides: + 문서에서 정한 슬라이드 단계). 늘 채운다 — 화면은 "문서 | 슬라이드" 를 언제나 바꿀 수 있다.
    pub slides: SlideView,
    /// 이 문서에 적용된 폴더 `_metadata.yml` 의 문서 기준 상대 경로다(가까운 것부터). 화면이 「폴더 설정 적용됨」 표시를 낸다. 경로 없는
    /// 렌더(붙여넣은 원문 등)에는 비어 있다.
    pub folder_meta: Vec<String>,
    /// 코드 블록 표시 설정이다(frontmatter code:). 늘 채운다 — 화면이 줄 번호를 감쌀지 결정한다.
    pub code: CodeView,
    /// 테마 로고의 앱 주소다(슬라이드 아래의 로고). 없으면 빈 글.
    pub logo: String,
    /// 제목 슬라이드에 쓸 문서 정보다(글자 값 — 화면은 textContent 로만 넣는다). 테마의 defaults 를 따른다. 렌더하지 못했으면 `None` 이다.
    pub info: Option<BTreeMap<&'static str, String>>,
    /// 호스트가 게시 강의의 섹션 묻기 단추를 켤 때 채운다(web/ask.js).
    pub ask: Option<AskView>,
    pub error: String,
}

/// 강의 MCP 로 읽을 문서와 새 대화를 열 서비스를 지정한다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AskView {
    pub services: Vec<String>,
    pub course: String,
    pub doc: String,
    /// 강의 MCP 의 HTTPS 주소
    pub mcp: String,
    /// list_documents 의 doc
    pub doc_id: String,
    /// 커넥터 연결 안내 주소
    pub guide: String,
}

/// 화면이 슬라이드를 나눌 때 쓰는 값이다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlideView {
    /// frontmatter 에 slides: 가 있다 — 슬라이드 미리보기로 연다
    pub present: bool,
    /// 16:9 · 4:3
    pub ratio: String,
    /// 슬라이드를 여는 제목 단계(slides.level 또는 문서에서 정한 것). 제목이 없으면 0
    pub level: i64,
    /// none · fade · slide · zoom · push · cover
    pub transition: String,
    /// 모든 목록을 차례로
    pub incremental: bool,
    /// slides.font-scale 이다. 0 이면 화면이 base.css 의 기본(--slide-scale 0.9)을 쓴다
    pub font_scale: f64,
    /// slides.text-size(pt)다. 0 이면 화면이 테마의 --slide-text-size 를 쓴다
    pub text_size: f64,
}

/// 화면이 코드 블록을 어떻게 보이는지다.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CodeView {
    /// 줄 번호(기본 켬 — code.line-numbers: false 면 끔)
    pub line_numbers: bool,
}

/// frontmatter 와 렌더 결과로 발표 설정을 채운다. 빈 값은 기본(16:9·none·문서에서 정한 단계)이다.
pub(crate) fn slide_view(r: &RenderResult) -> SlideView {
    let or = |v: &str, default: &str| if v.is_empty() { default.to_owned() } else { v.to_owned() };
    let level = r.slide_level as i64;
    match &r.meta.slides {
        None => SlideView { ratio: "16:9".into(), level, transition: "none".into(), ..SlideView::default() },
        Some(m) => SlideView {
            present: true,
            ratio: or(&m.ratio, "16:9"),
            level: if m.level > 0 { m.level } else { level },
            transition: or(&m.transition, "none"),
            incremental: m.incremental,
            font_scale: m.font_scale,
            text_size: m.text_size,
        },
    }
}

/// frontmatter 로 코드 블록 표시를 채운다. line-numbers 를 정하지 않았거나 code: 가 없으면 켬이다.
pub(crate) fn code_view(r: &RenderResult) -> CodeView {
    CodeView { line_numbers: r.meta.code.as_ref().and_then(|m| m.line_numbers).unwrap_or(true) }
}

/// 자리표시자·메타 키의 글자 값이다.
fn meta_value(m: &Meta, key: &str) -> Option<String> {
    let joined;
    let v = match key {
        "title" => &m.title,
        "subtitle" => &m.subtitle,
        "author" => {
            joined = m.author.join(", ");
            &joined
        }
        "date" => &m.date,
        "doc-no" => &m.doc_no,
        "version" => &m.version,
        "classification" => &m.classification,
        "organization" => &m.organization,
        "lang" => &m.lang,
        _ => &m.field(key)?.value,
    };
    let v = v.trim();
    (!v.is_empty()).then(|| v.to_owned())
}

/// 문서의 list-style, 없으면 테마의 것이다. plain(보통 목록)은 빈 글로 낸다.
pub(crate) fn list_style(m: &Meta, t: &Theme) -> String {
    let ls = if m.list_style.is_empty() { &t.list_style } else { &m.list_style };
    if ls == LIST_PLAIN { String::new() } else { ls.clone() }
}

/// 표지·머리글이 보이는 메타 값이다 — 문서 frontmatter 의 값, 없으면 테마 defaults 의 값(회사 테마의 organization 등). HTML 말고 다른 출력(docx
/// 등)이 같은 표지를 만들 때도 쓴다.
pub fn themed_value(m: &Meta, t: Option<&Theme>, key: &str) -> Option<String> {
    meta_value(m, key).or_else(|| {
        let v = t?.defaults.get(key)?.trim();
        (!v.is_empty()).then(|| v.to_owned())
    })
}

/// 한국어 문서가 아닌지(lang 이 있고 ko 로 시작하지 않는다).
fn foreign(lang: &str) -> bool {
    !lang.is_empty() && !lang.starts_with("ko")
}

/// 표지 메타 줄의 이름표다 — 테마 labels, 없으면 문서 lang(ko·그 밖)에 따른 기본 이름, 그것도 없으면(공문의 수신 등) 키 그대로.
pub fn meta_label(t: &Theme, lang: &str, key: &str) -> String {
    if let Some(l) = t.labels.get(key) {
        return l.clone();
    }
    let (ko, en) = match key {
        "doc-no" => ("문서번호", "Document No."),
        "version" => ("판", "Version"),
        "date" => ("작성일", "Date"),
        "author" => ("작성자", "Author"),
        "classification" => ("보안 등급", "Classification"),
        "organization" => ("기관", "Organization"),
        "subtitle" => ("부제", "Subtitle"),
        "title" => ("제목", "Title"),
        _ => (key, key),
    };
    if foreign(lang) { en } else { ko }.to_owned()
}

/// `{이름}` 자리표시자로 시작하면 그 이름. 이름은 frontmatter 키 꼴(글자·숫자·`-`·`_`, 40자까지)만 — 그 밖의 `{…}` 는 글자 그대로 둔다.
fn placeholder(s: &str) -> Option<&str> {
    let (name, _) = s.strip_prefix('{')?.split_once('}')?;
    ((1..=40).contains(&name.chars().count()) && name.chars().all(meta_key_char)).then_some(name)
}

/// 메타 값이 들어갈 자리의 표시([`tidy_separators`] 가 글자로 바꾼다).
const META: &str = "meta";

/// 머리글 틀(예: "{organization} · {title}")을 조각으로 나눈다. {page}·{pages} 는 화면이 채운다. 값이 없는 자리표시자는 빈 글자가 되고, 그 때문에
/// 앞뒤에 남는 구분자(" · ")는 지운다 — 조직이 없는 문서의 머리글이 "· 제목" 으로 보이지 않게.
pub(crate) fn parse_slot(tpl: &str, m: &Meta, t: Option<&Theme>) -> Vec<Part> {
    let mut parts = Vec::new();
    let text = |s: &str| Part { text: s.to_owned(), field: "" };
    let (mut last, mut at) = (0, 0);
    let (mut seen, mut filled) = (false, false);
    while let Some(i) = tpl[at..].find('{') {
        at += i;
        let Some(key) = placeholder(&tpl[at..]) else {
            at += 1;
            continue;
        };
        if at > last {
            parts.push(text(&tpl[last..at]));
        }
        parts.push(match key {
            "page" => Part { text: String::new(), field: "page" },
            "pages" => Part { text: String::new(), field: "pages" },
            _ => {
                let v = themed_value(m, t, key);
                seen = true;
                filled |= v.is_some();
                Part { text: v.unwrap_or_default(), field: META }
            }
        });
        at += key.len() + 2;
        last = at;
    }
    if last < tpl.len() {
        parts.push(text(&tpl[last..]));
    }
    // 메타 자리표시자가 있는데 하나도 값이 없으면 자리를 비운다 — "시행 {시행일}" 이 "시행" 만 남지 않게
    if seen && !filled && !parts.iter().any(|p| matches!(p.field, "page" | "pages")) {
        return Vec::new();
    }
    tidy_separators(parts)
}

/// 빈 메타 값 옆의 구분자 글자를 정리하고, 메타 조각을 일반 글자로 바꾼다.
fn tidy_separators(mut parts: Vec<Part>) -> Vec<Part> {
    let separator = |p: Option<&Part>| p.is_some_and(|p| p.field.is_empty() && is_separator(&p.text));
    let mut out: Vec<Part> = Vec::with_capacity(parts.len());
    for i in 0..parts.len() {
        let p = parts[i].clone();
        if p.field != META {
            out.push(p);
        } else if !p.text.is_empty() {
            out.push(Part { text: p.text, field: "" });
        } else if separator(parts.get(i + 1)) {
            // 빈 값: 바로 뒤의 구분자 글자를 하나 지운다(없으면 바로 앞의 것)
            parts[i + 1].text.clear();
        } else if separator(out.last()) {
            out.pop();
        }
    }
    // 빈 글자 조각을 버리고, 전부 공백이면 자리를 비운다
    out.retain(|p| !p.field.is_empty() || !p.text.is_empty());
    if !out.iter().any(|p| !p.field.is_empty() || !p.text.trim().is_empty()) {
        out.clear();
    }
    out
}

fn is_separator(s: &str) -> bool {
    matches!(s.trim(), "·" | "|" | "-" | "–" | "—" | "/" | "," | "" | "•")
}

/// 렌더 결과와 테마로 문서 흐름 HTML 과 머리글·바닥글을 만든다.
pub fn assemble(r: &RenderResult, t: &Theme) -> (Vec<u8>, Slots, Slots) {
    let mut b = Vec::new();
    let m = &r.meta;
    if m.cover && !t.no_cover {
        write_cover(&mut b, m, t);
    } else if !m.title.is_empty() {
        write_title_block(&mut b, m, t);
    }
    if m.toc && !r.toc_placed {
        let toc = render_toc(&r.toc);
        if !toc.is_empty() {
            put(&mut b, "<section class=\"toc-page\">\n");
            write_el(&mut b, r#"<h2 class="toc-title">"#, if foreign(&m.lang) { "Contents" } else { "목차" }, "</h2>\n");
            b.extend(toc);
            put(&mut b, "</section>\n");
            if t.toc_break {
                put(&mut b, "<div class=\"page-break\"></div>\n");
            }
        }
    }
    b.extend_from_slice(&r.html);
    let slots = |tpl: &[String; 3]| tpl.each_ref().map(|s| parse_slot(s, m, Some(t)));
    (b, slots(&t.header), slots(&t.footer))
}

fn put(b: &mut Vec<u8>, s: &str) {
    b.extend_from_slice(s.as_bytes());
}

/// `open`, 이스케이프한 `text`, `end` 를 차례로 쓴다.
fn write_el(b: &mut Vec<u8>, open: &str, text: &str, end: &str) {
    put(b, open);
    for c in text.bytes() {
        match c {
            b'&' => put(b, "&amp;"),
            b'\'' => put(b, "&#39;"),
            b'<' => put(b, "&lt;"),
            b'>' => put(b, "&gt;"),
            b'"' => put(b, "&#34;"),
            c => b.push(c),
        }
    }
    put(b, end);
}

/// 표지 쪽이다. 화면은 .cover 를 한 쪽으로 따로 담고 머리글·바닥글을 붙이지 않는다.
///
/// ```html
/// <section class="cover">
///   <div class="cover-top"><img class="cover-logo"> <div class="cover-org">조직</div> <div class="cover-classification">대외비</div></div>
///   <div class="cover-main"><h1 class="cover-title">제목</h1><p class="cover-subtitle">부제</p></div>
///   <dl class="cover-meta"><div class="meta-row" data-key="doc-no"><dt>문서번호</dt><dd>…</dd></div>…</dl>
///   <div class="cover-bottom"><div class="cover-date">날짜</div><div class="cover-org">조직</div></div>
/// </section>
/// ```
fn write_cover(b: &mut Vec<u8>, m: &Meta, t: &Theme) {
    let value = |b: &mut Vec<u8>, key: &str, open: &str, end: &str| {
        if let Some(v) = themed_value(m, Some(t), key) {
            write_el(b, open, &v, end);
        }
    };
    put(b, "<section class=\"cover\">\n<div class=\"cover-top\">");
    if !t.logo_url.is_empty() {
        write_el(b, r#"<img class="cover-logo" src=""#, &t.logo_url, r#"" alt="">"#);
    }
    value(b, "organization", r#"<div class="cover-org">"#, "</div>");
    value(b, "classification", r#"<div class="cover-classification">"#, "</div>");
    put(b, "</div>\n<div class=\"cover-main\">");
    write_el(b, r#"<h1 class="cover-title">"#, &m.title, "</h1>");
    value(b, "subtitle", r#"<p class="cover-subtitle">"#, "</p>");
    put(b, "</div>\n");
    write_meta_list(b, "cover-meta", m, t);
    put(b, r#"<div class="cover-bottom">"#);
    value(b, "date", r#"<div class="cover-date">"#, "</div>");
    value(b, "organization", r#"<div class="cover-org">"#, "</div>");
    put(b, "</div>\n</section>\n");
}

/// 표지가 없을 때 본문 첫머리의 제목 블록이다(공문의 가운데 정렬 제목·수신·참조 줄).
///
/// ```html
/// <header class="title-block"><img class="title-logo"><div class="title-org">조직</div><h1 class="title">제목</h1>
///   <p class="subtitle">부제</p><dl class="title-meta">…</dl></header>
/// ```
///
/// 로고는 테마에 logo 가 있을 때만 있다(표지 없는 테마의 회사 로고 자리).
fn write_title_block(b: &mut Vec<u8>, m: &Meta, t: &Theme) {
    put(b, r#"<header class="title-block">"#);
    if !t.logo_url.is_empty() {
        write_el(b, r#"<img class="title-logo" src=""#, &t.logo_url, r#"" alt="">"#);
    }
    if let Some(v) = themed_value(m, Some(t), "organization") {
        write_el(b, r#"<div class="title-org">"#, &v, "</div>");
    }
    write_el(b, r#"<h1 class="title">"#, &m.title, "</h1>");
    if let Some(v) = themed_value(m, Some(t), "subtitle") {
        write_el(b, r#"<p class="subtitle">"#, &v, "</p>");
    }
    write_meta_list(b, "title-meta", m, t);
    put(b, "</header>\n");
}

fn write_meta_list(b: &mut Vec<u8>, class: &str, m: &Meta, t: &Theme) {
    let mut rows = Vec::new();
    for key in &t.meta {
        if let Some(v) = themed_value(m, Some(t), key) {
            write_el(&mut rows, r#"<div class="meta-row" data-key=""#, key, r#""><dt>"#);
            write_el(&mut rows, "", &meta_label(t, &m.lang, key), "</dt><dd>");
            write_el(&mut rows, "", &v, "</dd></div>");
        }
    }
    if !rows.is_empty() {
        put(b, &format!(r#"<dl class="{class}">"#));
        b.extend(rows);
        put(b, "</dl>\n");
    }
}

// ---- JSON — Go 판의 json.Marshal(View) 과 같은 바이트

/// Go 의 목록 — 비었으면 nil.
fn filled<T>(v: &[T]) -> Option<&[T]> {
    (!v.is_empty()).then_some(v)
}

fn text(out: &mut Vec<u8>, s: &String) {
    string(out, s.as_bytes());
}

fn write_part(out: &mut Vec<u8>, p: &Part) {
    let mut o = Object::new(out);
    o.string_if("text", &p.text).string_if("field", p.field);
    o.end();
}

fn write_toc(out: &mut Vec<u8>, t: &TocItem) {
    let mut o = Object::new(out);
    o.int("Level", t.level).string("ID", &t.id).string("Number", &t.number).string("Text", &t.text);
    o.list("Children", filled(&t.children), write_toc); // 제목 단계(1~6)만큼만 겹친다
    o.end();
}

fn write_warning(out: &mut Vec<u8>, w: &Warning) {
    let mut o = Object::new(out);
    o.int("Line", w.line).string("Code", w.code).string("Message", &w.message).string("Severity", w.severity);
    if let Some(Fix { line, old, new }) = &w.fix {
        let mut f = Object::new(o.key("Fix"));
        f.int("Line", line).string("Old", old).string("New", new);
        f.end();
    }
    o.end();
}

fn write_editor_block(out: &mut Vec<u8>, b: &EditorCodeBlock) {
    let mut o = Object::new(out);
    o.string_if("kind", b.kind).int("line", b.line).int("end", b.end);
    if b.close != 0 {
        o.int("close", b.close);
    }
    o.int("hash", b.hash);
    o.list("content", filled(&b.content), |out, l| {
        let mut o = Object::new(out);
        o.int("line", l.line).int("col", l.col);
        o.end();
    });
    o.list("tokens", filled(&b.tokens), |out, t| {
        let mut o = Object::new(out);
        o.string("kind", &t.kind).int("length", t.length);
        o.end();
    });
    o.end();
}

fn write_note(out: &mut Vec<u8>, n: &SpeakerNote) {
    let mut o = Object::new(out);
    o.int("line", n.line).string("html", &n.html);
    o.end();
}

impl SlideView {
    fn write_json(&self, out: &mut Vec<u8>) {
        let mut o = Object::new(out);
        o.bool("present", self.present).string("ratio", &self.ratio).int("level", self.level);
        o.string("transition", &self.transition).bool("incremental", self.incremental);
        for (name, v) in [("font_scale", self.font_scale), ("text_size", self.text_size)] {
            if v != 0.0 {
                o.int(name, float(v));
            }
        }
        o.end();
    }
}

impl AskView {
    fn write_json(&self, out: &mut Vec<u8>) {
        let mut o = Object::new(out);
        o.list("services", filled(&self.services), text);
        o.string("course", &self.course).string("doc", &self.doc).string("mcp", &self.mcp).string("doc_id", &self.doc_id);
        o.string_if("guide", &self.guide);
        o.end();
    }
}

impl View {
    /// 화면에 넘길 JSON 을 적는다. 칸 차례와 이스케이프까지 Go 판과 같다.
    pub fn write_json(&self, out: &mut Vec<u8>) {
        let slot = |out: &mut Vec<u8>, s: &Vec<Part>| list(out, filled(s), write_part);
        let mut o = Object::new(out);
        o.string("path", &self.path).string("file_name", &self.file_name).string("title", &self.title);
        o.string("theme", &self.theme).string("doc_theme", &self.doc_theme);
        o.string_if("doc_theme_from", &self.doc_theme_from);
        o.list("themes", Some(&self.themes), |out, t| t.write_json(out));
        o.string("paper", &self.paper).string("lang", &self.lang).string("html", &self.html);
        if !self.editor_tokens.is_empty() {
            o.list("editor_tokens", Some(&self.editor_tokens), write_editor_block);
        }
        o.list("header", Some(&self.header), slot).list("footer", Some(&self.footer), slot);
        if !self.speaker.is_empty() {
            o.list("speaker", Some(&self.speaker), write_note);
        }
        o.bool("h1_break", self.h1_break).bool("h1_always", self.h1_always).string("list_style", &self.list_style);
        o.list("toc", filled(&self.toc), write_toc);
        o.list("warnings", self.warnings.as_deref(), write_warning);
        o.int("remote_images", self.remote_images).bool("remote_allowed", self.remote_allowed);
        o.int("version", self.version).int("theme_rev", self.theme_rev).string("theme_hash", &self.theme_hash);
        o.bool("user_themes", self.user_themes).bool("scope_ok", self.scope_ok);
        self.slides.write_json(o.key("slides"));
        if !self.folder_meta.is_empty() {
            o.list("folder_meta", Some(&self.folder_meta), text);
        }
        let mut code = Object::new(o.key("code"));
        code.bool("line_numbers", self.code.line_numbers);
        code.end();
        o.string("logo", &self.logo);
        match &self.info {
            None => o.key("info").extend(b"null"),
            Some(info) => {
                let mut i = Object::new(o.key("info"));
                info.iter().for_each(|(k, v)| _ = i.string(k, v));
                i.end();
            }
        }
        if let Some(ask) = &self.ask {
            ask.write_json(o.key("ask"));
        }
        o.string_if("error", &self.error);
        o.end();
    }
}
