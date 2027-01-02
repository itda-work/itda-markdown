//! goldmark 기본 렌더러 위에 덮어 쓰는 부분이다.
//! 보안에 걸리는 노드(raw HTML·링크·이미지·제목 속성·코드 언어)는 모두 여기서 그린다.

use std::borrow::Cow;

use goldmark::ast::{ExtKind, NodeData, NodeId, NodeKind, Tree, WalkStatus};
use goldmark::html::{AttributeFilter, GLOBAL_ATTRIBUTES, render_attributes};
use goldmark::renderer::{Error, NodeRenderer, RenderContext};
use goldmark::text::lines_value;
use goldmark::util::{escape_html, resolve_entity_names, resolve_numeric_references, unescape_punctuations, url_escape};
use highlight::Token;

use crate::chart::CHART;
use crate::codecols::parse_code_cols;
use crate::codesrc::{is_drawn, src_error_box};
use crate::codetitle::parse_code_info;
use crate::diagramsize::parse_diagram_size;
use crate::gotext::{cat, runes, to_lower};
use crate::headings::{TocItem, alt_text};
use crate::highlight::{
    MAX_HIGHLIGHT_BLOCK_BYTES, MAX_HIGHLIGHT_BLOCK_LINES, MAX_HIGHLIGHT_DOC_BYTES, editor_token_kind, highlight_language,
    highlight_lexers, highlight_tokens,
};
use crate::imagebox::{BoxAt, figure_image};
use crate::kpi::{KPI_ITEM, KPI_LIST};
use crate::math::{math_div, raw_lines};
use crate::mdoc::{LineIndex, WARN_BAD_ATTRIBUTE, WARN_CODE_SRC_IGNORED, WARN_DIAGRAM};
use crate::meta::Meta;
use crate::nodes::{
    ALERT, ALERT_HEADING, Alert, CONTAINER, FIGURE, FIGURE_CAPTION, Figure, MARK, MATH_BLOCK, MATH_INLINE, PAGE_BREAK, PAUSE,
    TABLE_CAPTION, TOC_NAV, TODOS_NAV, alert_heading, container,
};
use crate::slidescale::parse_code_scale;
use crate::state::{Shared, State};
use crate::todos::heading_level;
use crate::transform::ImageInfo;
use crate::urls::{UrlKind, is_data_url};
use crate::youtube::YtVideo;

type Func = fn(&HtmlRenderer, NodeId, bool, &mut RenderContext<'_>) -> WalkStatus;

pub(crate) struct HtmlRenderer {
    pub st: Shared,
    funcs: Vec<(NodeKind, Func)>,
}

impl HtmlRenderer {
    pub fn new(st: Shared) -> Self {
        let ext: [(&ExtKind, Func); 15] = [
            (&CONTAINER, Self::container),
            (&ALERT, Self::alert),
            (&ALERT_HEADING, Self::alert_heading),
            (&FIGURE, Self::figure),
            (&FIGURE_CAPTION, Self::figure_caption),
            (&PAGE_BREAK, |r, n, entering, cx| r.empty_div("page-break", n, entering, cx)),
            (&TOC_NAV, Self::toc_nav),
            (&TODOS_NAV, Self::todos_nav),
            (&TABLE_CAPTION, Self::table_caption),
            (&PAUSE, |r, n, entering, cx| r.empty_div("pause", n, entering, cx)),
            (&MATH_INLINE, Self::math_inline),
            (&MATH_BLOCK, Self::math_block),
            (&CHART, Self::chart),
            (&KPI_LIST, Self::kpi_list),
            (&KPI_ITEM, Self::kpi_item),
        ];
        let mut funcs: Vec<(NodeKind, Func)> = vec![
            (NodeKind::HEADING, Self::heading),
            (NodeKind::FENCED_CODE_BLOCK, Self::code_block),
            (NodeKind::CODE_BLOCK, Self::code_block),
            (NodeKind::HTML_BLOCK, Self::html_block),
            (NodeKind::RAW_HTML, Self::raw_html),
            (NodeKind::LINK, Self::link),
            (NodeKind::AUTO_LINK, Self::auto_link),
            (NodeKind::IMAGE, Self::image),
            (NodeKind::FOOTNOTE_LIST, Self::footnote_list),
            (MARK.kind(), Self::mark),
        ];
        funcs.extend(ext.map(|(k, f)| (k.kind(), f)));
        funcs.sort_by_key(|(k, _)| *k);
        Self { st, funcs }
    }
}

impl NodeRenderer for HtmlRenderer {
    fn kinds(&self) -> Vec<NodeKind> {
        self.funcs.iter().map(|(k, _)| *k).collect()
    }

    fn render(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> Result<WalkStatus, Error> {
        let kind = cx.tree.kind(node);
        Ok(match self.funcs.binary_search_by_key(&kind, |(k, _)| *k) {
            Ok(i) => self.funcs[i].1(self, node, entering, cx),
            Err(_) => WalkStatus::Continue,
        })
    }
}

/// 이스케이프한 속성 하나를 쓴다.
pub(crate) fn attr(out: &mut Vec<u8>, name: &str, value: impl AsRef<[u8]>) {
    out.push(b' ');
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(b"=\"");
    out.extend_from_slice(&escape_html(value.as_ref()));
    out.push(b'"');
}

static NO_ATTRIBUTES: AttributeFilter = AttributeFilter::new(&[]);

/// 노드에 붙인 data-* (data-line) 를 쓴다. 이 크레이트가 붙인 것만 있다.
pub(crate) fn data_attrs(cx: &mut RenderContext<'_>, n: NodeId) {
    render_attributes(cx.out, &cx.tree[n], &NO_ATTRIBUTES);
}

/// 사용자가 적은 key=value 를 data-key 로 쓴다. line 은 쓰지 않는다 — data-line 은 렌더러가 계산한
/// 원문 줄(`data_attrs`)만이다. 사용자 {line=…} 이 그 자리를 가로채면 목차 이동·편집기에서 이 줄로 같은 기능이 다른 줄을
/// 가리킨다. 원문 줄이 없는 요소(중첩 제목 등)에도 내지 않는다. 키는 `parse_attrs` 가 소문자로
/// 바꿔 두므로 LINE·Line 도 여기서 걸린다. 파싱한 line 값(차트의 line="계열")은 그대로 남는다.
pub(crate) fn user_data(out: &mut Vec<u8>, data: &[(String, Vec<u8>)]) {
    for (k, v) in data.iter().filter(|(k, _)| k != "line") {
        attr(out, &format!("data-{k}"), v);
    }
}

/// `language-…` 에 쓰는 언어 이름이다. CommonMark 대로 백슬래시 이스케이프와 엔티티를 푼다. 풀어서 나온 공백과 제어 글자는 뺀다 —
/// class 가 둘로 갈라진다. 기호를 떼면 색칠하는 언어가 되는 이름(`{python}`·`diff,`)은 그 언어로 쓴다 — 화면도 이 이름으로 diff 표지 등을 단다
/// (`patch` 는 색칠하지 않지만 표지는 단다 — `web/codelines.js` `isDiff`).
pub(crate) fn lang_name(b: &[u8]) -> String {
    let clean = clean_lang(b);
    let lower = highlight::go_lower(&clean);
    if highlight_language(&lower) || lower == "patch" {
        return clean;
    }
    String::from_utf8_lossy(&inline_value(b)).chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect()
}

/// 언어 이름에서 글자·숫자·+-_.# 만 남긴다.
pub(crate) fn clean_lang(b: &[u8]) -> String {
    let keep = |c: &u8| c.is_ascii_alphanumeric() || b"+-_.#".contains(c);
    b.iter().filter(|c| keep(c)).map(|&c| c as char).collect()
}

/// 알림 제목. GitHub 은 영어 고정이고, 여기서는 lang 에 따른다. lang 이 없으면 한국어다(이 앱의 기본 독자).
const ALERT_TITLES: [(&str, &str, &str); 7] = [
    ("note", "참고", "Note"),
    ("tip", "팁", "Tip"),
    ("important", "중요", "Important"),
    ("warning", "주의", "Warning"),
    ("caution", "경고", "Caution"),
    ("todo", "할 일", "Todo"),
    ("question", "질문", "Question"),
];

/// 제목 줄에서 종류 이름과 제목 사이에 넣는 글자다(「참고 · 제목」).
pub const ALERT_HEADING_SEP: &str = " · ";

impl Meta {
    /// 문서 lang 이 한국어(또는 없음)인지다 — 알림 제목·할 일 모음의 빈 줄 글이 따른다.
    pub(crate) fn korean(&self) -> bool {
        let lang = to_lower(self.lang.as_bytes());
        lang.is_empty() || lang == b"ko" || lang.starts_with(b"ko-")
    }

    /// 알림 종류(note·tip …)의 제목 글이다.
    pub(crate) fn alert_title(&self, typ: &str) -> &'static str {
        let found = ALERT_TITLES.iter().find(|(t, ..)| *t == typ);
        found.map_or("", |(_, ko, en)| if self.korean() { ko } else { en })
    }
}

impl ImageInfo {
    /// 슬라이드 그림 배치의 class 다 — img-fit·img-left·img-right, 그리고 img-fill. 문서(A4·이어보기)에는 이 class 의
    /// 규칙이 없어 보통 그림이다(base.css 는 .page.slide 안에서만 고른다). 너비(data-w)는 width 에서만 나온다.
    fn classes(&self) -> String {
        match (self.place, self.fill) {
            ("", _) => String::new(),
            (place, true) => format!("img-{place} img-fill"),
            (place, false) => format!("img-{place}"),
        }
    }
}

/// YouTube 블록의 대표 그림을 불러오지 않아 링크가 자리표시(yt-ph)를 그리는지다 — poster 가 없고 원격 그림을 끈 문서.
fn yt_placeholder(st: &State, info: &ImageInfo) -> bool {
    !st.opts.allow_remote_images && info.yt.as_ref().is_some_and(|yt| yt.poster.is_empty())
}

/// YouTube 블록(youtube.rs)의 여는 링크다: `<a class="yt" href="정규화한 watch 주소" data-yt-id data-yt-start>`. 대표 그림이
/// 불러오지 않는 원격 그림이면 class 에 yt-ph(자리표시 — base.css 가 ▶·글자·주소를 그린다)를 더한다. 배치 class·data-split·width 는
/// 안의 img 에 보통 그림과 똑같이 단다. 스크립트·iframe 은 내지 않는다 — 플레이어는 화면 JS 몫이다.
///
/// 자리표시는 안의 img 를 그리지 않고 링크가 상자를 그리므로, 배치 class 가 없는 그림의 width 를 링크에도 같은 값으로 단다(data-w 는
/// width 에서만 — 슬라이드 배치 그림(.fit·.left·.right)은 원래 width 를 쓰지 않는다).
///
/// 그림 안 여백을 정한 자리표시는 class yt-pad 를 더한다 — 보이는 상자가 링크라 base.css 가 링크에 padding·종이색을 건다
/// (안의 img 에는 img-pad 를 달지 않는다 — `image`).
fn yt_open(out: &mut Vec<u8>, info: &ImageInfo, v: &YtVideo, ph: bool) {
    let pad = info.box_at.is_some() && info.padding.set();
    out.extend_from_slice(match (ph, pad) {
        (false, _) => br#"<a class="yt""#,
        (true, false) => br#"<a class="yt yt-ph""#,
        (true, true) => br#"<a class="yt yt-ph yt-pad""#,
    });
    attr(out, "href", v.watch_url());
    attr(out, "data-yt-id", &v.id);
    if v.start > 0 {
        attr(out, "data-yt-start", v.start.to_string());
    }
    if ph && !info.width.is_empty() && info.place.is_empty() {
        attr(out, "data-w", &info.width); // css_length 를 통과한 숫자+단위뿐이다
    }
    out.push(b'>');
}

/// 그림 주소의 src. 로컬 그림에는 local_image_prefix 를 붙인다(data: 는 그대로).
fn image_src(out: &mut Vec<u8>, dest: &[u8], prefix: &str) {
    out.extend_from_slice(br#" src=""#);
    if !prefix.is_empty() && !is_data_url(dest) {
        out.extend_from_slice(&escape_html(prefix.as_bytes()));
    }
    out.extend_from_slice(&escape_html(&url_escape(dest, true)));
    out.push(b'"');
}

/// YouTube 블록 대표 그림의 src 다: poster= 가 있으면 로컬 그림 규칙, 없으면 원격 그림을
/// 켠 문서에서만 i.ytimg.com 대표 그림, 끈 문서에서는 data-remote-src(불러오지 않음)다.
fn yt_poster(out: &mut Vec<u8>, st: &State, v: &YtVideo) {
    if !v.poster.is_empty() {
        image_src(out, &v.poster, &st.opts.local_image_prefix);
    } else if st.opts.allow_remote_images {
        attr(out, "src", v.thumb_url());
    } else {
        attr(out, "data-remote-src", v.thumb_url());
    }
}

impl HtmlRenderer {
    fn heading(&self, n: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        let level = heading_level(cx.tree, n);
        if !entering {
            cx.push(format!("</h{level}>\n"));
            return WalkStatus::Continue;
        }
        cx.push(format!("<h{level}"));
        let st = self.st.borrow();
        let info = st.headings.get(&n);
        if let Some(info) = info {
            attr(cx.out, "id", &info.id);
            if !info.classes.is_empty() {
                attr(cx.out, "class", info.classes.join(" "));
            }
            user_data(cx.out, &info.data);
        }
        data_attrs(cx, n);
        cx.push(">");
        if let Some(info) = info.filter(|info| !info.number.is_empty()) {
            cx.push(format!(r#"<span class="header-section-number">{}</span> "#, info.number));
        }
        WalkStatus::Continue
    }

    /// `<pre><code class="language-…">` 다. ```` ```math ````·```` ```mermaid ```` 는 수식·그림이 된다.
    fn code_block(&self, n: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        let mut st = self.st.borrow_mut();
        if !entering {
            // 그림·수식·오류 칸으로 그린 블록은 들어갈 때 끝냈다
            if !st.math_done.contains(&n) && !st.diagram_done.contains(&n) && !st.src_box.contains(&n) {
                cx.push("</code></pre>\n");
            }
            return WalkStatus::Continue;
        }
        let fence = matches!(cx.tree[n].data, NodeData::FencedCodeBlock { .. });
        let raw_info = fence_info(cx.tree, n, cx.source);
        let line = st.lines.line(cx.tree.pos(n));
        let mut info = parse_code_info(&raw_info); // 언어 낱말과 파일명 등 나머지 표기(codetitle.rs)
        let block_index = st.editor_tokens.len();
        if fence {
            // 그림·수식·강조 상한과 무관하게 파서가 받아들인 모든 펜스를 기록한다.
            let close = st.fence_closes.get(&n).copied().unwrap_or_default();
            let block = editor_code_location(cx.tree, n, cx.source, &st.lines, close);
            st.editor_tokens.push(block);
        }
        // 그림·수식은 src 를 쓰지 않는다 — 블록 안 글로 그리고(그리지 못해 코드로 남아도 블록 안 글) 경고한다
        if is_drawn(&info) && info.src.take().is_some() {
            st.warn(line, WARN_CODE_SRC_IGNORED, cat![info.lang, " 블록은 src 를 쓰지 않음 — 블록 안 글로 그림"]);
            if std::mem::take(&mut info.title_from_src) {
                info.title.clear();
            }
        }
        if fence && info.lang == b"math" {
            // ```math 는 GitHub 처럼 블록 수식이다. 그리지 못하면 보통의 코드 블록으로 둔다(원문이 보인다)
            if let Some(out) = st.math(&raw_lines(cx.tree, n, cx.source), true, line) {
                st.math_done.insert(n);
                st.code_mark_ignored(cx.tree, n, &info); // 그림이 된 수식은 글자 강조를 쓰지 않는다
                math_div(cx, n, &out);
                st.math_out.insert(n, out);
                return WalkStatus::SkipChildren;
            }
        }
        if fence && info.lang == b"mermaid" {
            // ```mermaid 는 그림이다(diagram.rs). 그리지 못하면 보통의 코드 블록으로 둔다(원문이 보인다)
            if let Some(out) = st.diagram(cx.tree, n, cx.source) {
                st.diagram_done.insert(n);
                st.code_mark_ignored(cx.tree, n, &info);
                cx.push(r#"<figure class="diagram""#);
                data_attrs(cx, n);
                // 그림 자리: 펜스 줄 ratio·width·height — 그림이 성공했을 때만 값과 경고를 낸다(diagramsize.rs)
                let (sz, warns) = parse_diagram_size(&raw_info);
                sz.attrs(cx.out);
                for msg in warns {
                    st.warn(line, WARN_DIAGRAM, msg);
                }
                cx.push(cat![">\n", out, "\n</figure>\n"]);
                return WalkStatus::SkipChildren;
            }
        }
        // src= 블록(codesrc.rs): 파일 내용을 코드 글자로 쓴다. 불러오지 못하면 그 자리에 오류 칸을 그린다(조용히 빠지지 않는다)
        let cs = info.src.as_ref().map(|src| st.code_source(cx.tree, n, src));
        if let Some(cs) = &cs
            && let Some((msg, code)) = &cs.err
        {
            st.src_box.insert(n);
            src_error_box(cx, n, &cs.src, msg, code);
            return WalkStatus::SkipChildren;
        }
        // 언어가 없으면 src 파일 이름·파일명 띠의 확장자·이름으로 짐작한다. 짐작한 언어도 아래 강조 허용 목록·상한을 그대로 통과한다.
        let lang = info.language();
        let n_lines = cs.as_ref().map_or(cx.tree[n].lines.len(), |cs| cs.n);
        let text = match &cs {
            Some(cs) => Cow::Borrowed(&cs.text[..]),
            None => Cow::Owned(lines_value(&cx.tree[n].lines, cx.source)),
        };
        cx.push("<pre");
        data_attrs(cx, n);
        if !info.title.is_empty() {
            attr(cx.out, "data-title", &info.title); // 머리 띠 파일명 — 화면(base.css ::before)이 그리는 표식이다
        }
        if let Some(cs) = &cs {
            cs.attrs(cx.out); // 내려받기 표시(data-src-*) — 화면이 원본 바이트를 되살린다
        }
        if fence {
            // 단 나누기: 펜스 줄 cols=2|3 — 화면(codelines.js·base.css)이 N단으로 흘린다(codecols.rs)
            let (cols, cols_warn) = parse_code_cols(&raw_info);
            if cols != 0 {
                attr(cx.out, "data-cols", cols.to_string());
            }
            // 코드 배율: 펜스 줄 scale=0.55~1.5 — 화면(pager.js)이 그 블록의 --code-scale 을 건다(slidescale.rs)
            let (scale, scale_warn) = parse_code_scale(&raw_info);
            if let Some(v) = scale {
                attr(cx.out, "data-scale", v);
            }
            for msg in cols_warn.into_iter().chain(scale_warn) {
                st.warn(line, WARN_BAD_ATTRIBUTE, msg);
            }
        }
        if info.fit {
            attr(cx.out, "data-fit", "on");
        }
        if info.no_number {
            attr(cx.out, "data-ln", "off"); // 이 블록만 줄 번호 끄기(codenonumber.rs)
        }
        let hl = st.code_hl(cx.tree, n, &info, n_lines);
        if !hl.is_empty() {
            attr(cx.out, "data-hl", &hl); // 줄 강조(codehl.rs)
        }
        let dim = st.code_dim(cx.tree, n, &info, n_lines, &hl);
        if !dim.is_empty() {
            attr(cx.out, "data-dim", dim); // 줄 흐리기(codedim.rs)
        }
        let marks = st.code_marks(cx.tree, n, &info, &text);
        if !marks.is_empty() {
            attr(cx.out, "data-mark", marks); // 글자 강조(codemark.rs)
        }
        cx.push("><code");
        if !lang.is_empty() {
            attr(cx.out, "class", format!("language-{lang}"));
        }
        cx.push(">");
        let tokens = if fence { st.highlight_code(&lang, &text, n_lines) } else { None };
        match tokens {
            Some(tokens) => {
                // 편집기 색 토큰은 원문 펜스 안 글자에 대응한다 — 불러온 글자(src)는 원문에 없으므로 주지 않는다
                if cs.is_none()
                    && let Some(mapped) = editor_raw_tokens(cx.tree, n, cx.source, &st.lines, &tokens)
                {
                    st.editor_tokens[block_index].tokens = mapped;
                }
                cx.push(highlight::to_html(&tokens, "hl-"));
            }
            None => cx.push(escape_html(&text)),
        }
        WalkStatus::Continue
    }

    /// 변환에서 걸러지고 남은 것(`<br>` 만 있는 블록)만 쓴다. 나머지는 이미 지웠지만 혹시 남아도 쓰지 않는다.
    fn html_block(&self, n: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if let Some(&count) = self.st.borrow().br_blocks.get(&n).filter(|_| entering) {
            cx.push("<br>".repeat(count));
            cx.push("\n");
        }
        WalkStatus::SkipChildren
    }

    fn raw_html(&self, n: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if let Some(v) = self.st.borrow().raw_ok.get(&n).filter(|_| entering) {
            cx.push(v);
        }
        WalkStatus::SkipChildren
    }

    /// 막은 주소면 `<a>` 없이 글자만 쓴다.
    fn link(&self, n: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        let st = self.st.borrow();
        let info = st.links.get(&n);
        if info.is_some_and(|l| l.kind == UrlKind::Blocked) {
            return WalkStatus::Continue;
        }
        if !entering {
            cx.push("</a>");
            return WalkStatus::Continue;
        }
        let href = info.map_or(&b""[..], |l| &l.href);
        cx.push(cat![r#"<a href=""#, escape_html(&url_escape(href, true)), "\""]);
        if let Some(title) = cx.tree[n].link().and_then(|l| l.title.as_ref()) {
            attr(cx.out, "title", inline_value(title));
        }
        cx.push(">");
        WalkStatus::Continue
    }

    fn auto_link(&self, n: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        let NodeData::AutoLink(a) = &cx.tree[n].data else { return WalkStatus::Continue };
        if !entering {
            return WalkStatus::Continue;
        }
        let label = a.label(cx.source);
        let label = escape_html(&label);
        let st = self.st.borrow();
        let info = st.links.get(&n);
        if info.is_some_and(|l| l.kind == UrlKind::Blocked) {
            cx.out.extend_from_slice(&label);
            return WalkStatus::SkipChildren;
        }
        let href = info.map_or(&b""[..], |l| &l.href);
        cx.out.extend(cat![r#"<a href=""#, escape_html(&url_escape(href, false)), "\">", label, "</a>"]);
        WalkStatus::SkipChildren
    }

    /// 원격 주소를 기본으로 data-remote-src 로 옮기고, 막은 주소는 src 없이 쓴다.
    fn image(&self, n: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if !entering {
            return WalkStatus::Continue;
        }
        let st = self.st.borrow();
        let blocked = ImageInfo { kind: UrlKind::Blocked, ..ImageInfo::default() };
        let info = st.images.get(&n).unwrap_or(&blocked);
        let Some(img) = cx.tree[n].link() else { return WalkStatus::SkipChildren };
        let ph = yt_placeholder(&st, info);
        if let Some(yt) = &info.yt {
            yt_open(cx.out, info, yt, ph);
        }
        cx.out.extend_from_slice(b"<img");
        match (&info.yt, info.kind) {
            (Some(yt), _) => yt_poster(cx.out, &st, yt),
            (None, UrlKind::Ok) => image_src(cx.out, &img.destination, &st.opts.local_image_prefix),
            (None, UrlKind::Remote) if st.opts.allow_remote_images => image_src(cx.out, &img.destination, ""),
            (None, UrlKind::Remote) => {
                let dest = url_escape(&img.destination, true);
                attr(cx.out, "data-remote-src", dest);
            }
            (None, UrlKind::Blocked) => {}
        }
        // Deckset 배치 지시는 대체 글이 아니다
        let alt = if info.no_alt { Vec::new() } else { alt_text(cx.tree, n, cx.source) };
        attr(cx.out, "alt", alt);
        let mut cls = info.classes();
        if info.box_at.is_some() && info.padding.set() && !ph {
            // 그림 안 여백 — base.css 가 padding·종이색·border-box 를 건다. YouTube 자리표시는 img 가 숨고 링크가 상자를
            // 그리므로 링크 쪽(yt-pad, yt_open)에 건다
            cls = if cls.is_empty() { "img-pad".into() } else { cls + " img-pad" };
        }
        if !cls.is_empty() {
            attr(cx.out, "class", cls);
        }
        if !info.split.is_empty() {
            attr(cx.out, "data-split", info.split);
        }
        let in_figure = cx.tree.is(cx.tree.parent(n), FIGURE.kind());
        if let Some(title) = img.title.as_ref().filter(|_| !in_figure) {
            attr(cx.out, "title", inline_value(title));
        }
        // css_length·box_length 를 통과한 숫자+단위뿐이다. 가로 배치 그림은 여백 변수를 img 에 단다(단독 그림은 figure 에 — imagebox.rs)
        if !info.width.is_empty() {
            attr(cx.out, "data-w", &info.width);
        }
        if info.box_at == Some(BoxAt::Row) {
            attr(cx.out, "data-fig-box", info.box_vars());
        }
        cx.push(if info.yt.is_some() { "></a>" } else { ">" });
        WalkStatus::SkipChildren
    }

    fn container(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if !entering {
            cx.push("</div>\n");
            return WalkStatus::Continue;
        }
        let Some(n) = container(cx.tree, node) else { return WalkStatus::Continue };
        cx.out.extend_from_slice(b"<div");
        let classes = n.classes();
        if !classes.is_empty() {
            attr(cx.out, "class", classes.join(&b' '));
        }
        if !n.attrs.id.is_empty() {
            attr(cx.out, "id", &n.attrs.id);
        }
        if !n.width.is_empty() {
            attr(cx.out, "data-w", &n.width); // 사용자가 적은 w= 보다 앞에 둔다 — 같은 속성이 둘이면 앞의 것이 이긴다
        }
        user_data(cx.out, &n.attrs.data); // 차트의 line="계열" 이 표로 남을 때도 data-line 은 원문 줄 하나다
        data_attrs(cx, node);
        cx.push(">\n");
        WalkStatus::Continue
    }

    /// goldmark 각주 목록과 같게 그리되, 비었으면(drop_notes 가 노트 전용 각주를 다 뺀 자리 — transform.rs
    /// `prune_footnotes`) 가로줄·목록 없이 빈 div 만 그린다.
    fn footnote_list(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        let empty = !cx.tree.has_children(node);
        if !entering {
            cx.push(if empty { "</div>\n" } else { "</ol>\n</div>\n" });
            return WalkStatus::Continue;
        }
        cx.push(r#"<div class="footnotes" role="doc-endnotes""#);
        render_attributes(cx.out, &cx.tree[node], &GLOBAL_ATTRIBUTES);
        cx.push(">");
        if !empty {
            cx.push("\n<hr>\n<ol");
            // 각주 번호도 본문 순서 목록처럼 자릿수 class 를 단다(transform.rs `ol_digits` 와 같은 규칙, 각주는 1 부터 차례다).
            // 각주 수가 아홉 이하면 class 가 없어 모양이 그대로다. 들여쓰기는 base.css .footnotes ol.ol-dN
            let n = cx.tree.children(node).filter(|&c| cx.tree.kind(c) == NodeKind::FOOTNOTE).count();
            let digits = n.to_string().len();
            if digits >= 2 {
                attr(cx.out, "class", format!("ol-d{}", digits.min(9)));
            }
            cx.push(">\n");
        }
        WalkStatus::Continue
    }

    fn alert(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if !entering {
            cx.push("</div>\n");
            return WalkStatus::Continue;
        }
        let typ = cx.tree.ext::<Alert>(node).map_or("", |a| a.alert_type);
        cx.push(format!(r#"<div class="markdown-alert markdown-alert-{typ}""#));
        let st = self.st.borrow();
        let id = st.todo_id(node);
        if !id.is_empty() {
            attr(cx.out, "id", id); // 할 일 모음이 가리키는 자리(todos.rs)
        }
        data_attrs(cx, node);
        cx.push(">\n");
        if alert_heading(cx.tree, node).is_none() {
            // 제목이 있으면 제목 줄은 alert_heading 이 쓴다
            cx.push(cat![r#"<p class="markdown-alert-title">"#, st.meta.alert_title(typ), "</p>\n"]);
        }
        WalkStatus::Continue
    }

    /// 제목이 있는 알림의 제목 줄이다:
    /// `<p class="markdown-alert-title">참고 · <span class="markdown-alert-heading">제목</span></p>`. 종류 이름은 지우지 않는다 —
    /// 종류를 색과 이름으로만 가르므로 이름이 없으면 흑백 인쇄·단색 테마에서 참고와 경고가 같아 보인다.
    fn alert_heading(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if !entering {
            cx.push("</span></p>\n");
            return WalkStatus::Continue;
        }
        let typ = cx.tree.parent(node).and_then(|p| cx.tree.ext::<Alert>(p)).map_or("", |a| a.alert_type);
        let title = self.st.borrow().meta.alert_title(typ);
        cx.push(cat![
            r#"<p class="markdown-alert-title">"#,
            title,
            ALERT_HEADING_SEP,
            r#"<span class="markdown-alert-heading">"#
        ]);
        WalkStatus::Continue
    }

    fn figure(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if entering {
            cx.push("<figure");
            data_attrs(cx, node);
            let st = self.st.borrow();
            // 그림 여백(imagebox.rs) — 정한 변만 CSS 변수로. 값은 box_length 를 통과한 숫자+단위뿐이다
            let info = figure_image(cx.tree, node).and_then(|img| st.images.get(&img));
            if let Some(info) = info.filter(|info| info.box_at == Some(BoxAt::Figure)) {
                attr(cx.out, "data-fig-box", info.box_vars());
            }
            cx.push(">\n");
            return WalkStatus::Continue;
        }
        let caption = cx.tree.ext::<Figure>(node).map(|f| f.caption.as_slice()).unwrap_or_default();
        if !caption.is_empty() && !has_child(cx.tree, node, FIGURE_CAPTION.kind()) {
            // Figure: 문단 캡션이 있으면 그쪽만 낸다(figure_caption 이 이미 그렸다)
            cx.out.extend(cat!["\n<figcaption>", escape_html(caption), "</figcaption>"]);
        }
        cx.push("\n</figure>\n");
        WalkStatus::Continue
    }

    /// Figure: 문단 캡션이다. 자식 인라인을 살려 그리는 것은 `table_caption` 과 같다.
    /// 여는 쪽에서 줄을 바꾼다(이미지와 같은 줄이 되지 않게) — 닫는 쪽의 줄바꿈은 `figure` 가 낸다.
    fn figure_caption(&self, _: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        cx.push(if entering { "\n<figcaption>" } else { "</figcaption>" });
        WalkStatus::Continue
    }

    /// 쪽 나눔과 멈춤.
    fn empty_div(&self, class: &str, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if entering {
            cx.push(format!(r#"<div class="{class}""#));
            data_attrs(cx, node);
            cx.push("></div>\n");
        }
        WalkStatus::SkipChildren
    }

    /// 형광펜 ==글== 이다 — raw `<mark>` 를 남긴 것과 같은 태그다(속성 없음).
    fn mark(&self, _: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        cx.push(if entering { "<mark>" } else { "</mark>" });
        WalkStatus::Continue
    }

    fn toc_nav(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        if entering {
            let mut attrs = Vec::new();
            if let Some(v) = cx.tree[node].attribute(b"data-line").and_then(|v| v.as_bytes()) {
                attr(&mut attrs, "data-line", v);
            }
            cx.push(toc_html(&self.st.borrow().toc, &attrs));
        }
        WalkStatus::SkipChildren
    }

    fn table_caption(&self, _: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> WalkStatus {
        cx.push(if entering { "<caption>" } else { "</caption>\n" });
        WalkStatus::Continue
    }
}

impl State {
    /// 코드 글자를 색칠할 토큰이다. 모르는 언어·상한(블록 줄 수·바이트·시간, 문서 바이트 합)을 넘은 블록·렉서가 실패한 블록이면 `None` — 색 없이
    /// 그린다. 색칠이 실패해도 렉서가 한 일은 문서 상한에 센다.
    fn highlight_code(&mut self, lang: &str, text: &[u8], lines: usize) -> Option<Vec<Token>> {
        if matches!(lang, "" | "math" | "mermaid")
            || lang.len() > 64
            || !highlight_language(&highlight::go_lower(lang))
            || lines > MAX_HIGHLIGHT_BLOCK_LINES
            || self.highlight_bytes >= MAX_HIGHLIGHT_DOC_BYTES
            || text.len() > MAX_HIGHLIGHT_BLOCK_BYTES
            || text.len() > MAX_HIGHLIGHT_DOC_BYTES - self.highlight_bytes
        {
            return None;
        }
        let lexer = highlight_lexers().get(lang)?;
        self.highlight_bytes += text.len();
        highlight_tokens(lexer, text)
    }
}

/// 자식 가운데 그 종류가 있는지다.
pub(crate) fn has_child(tree: &Tree, n: NodeId, kind: NodeKind) -> bool {
    tree.children(n).any(|c| tree.kind(c) == kind)
}

/// 펜스의 info string 원문(여는 줄에서 펜스 표시를 뺀 나머지)이다. info 가 없거나 펜스가 아니면 빈 글.
/// goldmark 의 `language` 는 첫 낱말만 주기 때문에 파일명 표기까지 보려면 info 전체가 필요하다.
pub(crate) fn fence_info(tree: &Tree, fc: NodeId, src: &[u8]) -> Vec<u8> {
    match &tree[fc].data {
        NodeData::FencedCodeBlock { info: Some(seg) } => seg.value(src).into_owned(),
        _ => Vec::new(),
    }
}

/// 목차를 `<nav class="toc" role="doc-toc">` 로 그린다. `[TOC]` 가 없는 문서의 목차를
/// 다음 단계가 표지 뒤 같은 자리에 넣을 때 쓴다. 비어 있으면 빈 글이다.
pub fn render_toc(items: &[TocItem]) -> Vec<u8> {
    toc_html(items, b"")
}

fn toc_html(items: &[TocItem], extra: &[u8]) -> Vec<u8> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut b = cat![r#"<nav class="toc" role="doc-toc""#, extra, ">\n"];
    write_toc_list(&mut b, items);
    b.extend_from_slice(b"</nav>\n");
    b
}

fn write_toc_list(b: &mut Vec<u8>, items: &[TocItem]) {
    b.extend_from_slice(b"<ul>\n");
    for it in items {
        // id 는 slug 나 검사한 글자뿐이다. 한글을 퍼센트 인코딩하지 않아야 원문에서 읽힌다
        b.extend(cat![r##"<li><a href="#"##, escape_html(it.id.as_bytes()), "\">"]);
        if !it.number.is_empty() {
            b.extend(cat![r#"<span class="toc-section-number">"#, it.number, "</span> "]);
        }
        b.extend(cat![escape_html(&it.text), "</a>"]);
        if !it.children.is_empty() {
            b.push(b'\n');
            write_toc_list(b, &it.children);
        }
        b.extend_from_slice(b"</li>\n");
    }
    b.extend_from_slice(b"</ul>\n");
}

/// title 처럼 goldmark 가 원문 그대로 둔 값에서 백슬래시 이스케이프와 엔티티를 푼다
/// (기본 렌더러의 `Writer.Write` 와 같은 처리). 이스케이프는 쓰는 쪽이 한다.
pub(crate) fn inline_value(b: &[u8]) -> Vec<u8> {
    let b = unescape_punctuations(b);
    let b = resolve_numeric_references(&b);
    resolve_entity_names(&b).into_owned()
}

/// 원문 줄 범위와 펜스 내용에 대응한다. 길이와 열은 JS 문자열(UTF-16) 단위다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorCodeBlock {
    /// "front" 또는 "fence"; 들여 쓴 코드 블록은 상자가 아니다
    pub kind: &'static str,
    pub line: usize,
    pub end: usize,
    /// 닫는 줄. 없으면 0
    pub close: usize,
    /// 여는 줄부터 end 줄까지의 원문 해시(FNV-1a)
    pub hash: u32,
    pub content: Vec<EditorCodeLine>,
    pub tokens: Vec<EditorCodeToken>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorCodeLine {
    pub line: usize,
    pub col: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditorCodeToken {
    pub kind: String,
    pub length: usize,
}

/// Go `hash/fnv.New32a`.
pub(crate) fn fnv32a(b: &[u8]) -> u32 {
    b.iter().fold(0x811c_9dc5, |h: u32, &c| (h ^ u32::from(c)).wrapping_mul(0x0100_0193))
}

fn editor_code_location(tree: &Tree, fc: NodeId, src: &[u8], starts: &LineIndex, close_line: usize) -> EditorCodeBlock {
    let line = starts.line(tree.pos(fc));
    let mut block = EditorCodeBlock { kind: "fence", line, end: line, ..EditorCodeBlock::default() };
    for seg in &tree[fc].lines {
        let n = starts.line(seg.start);
        let head = starts.start(n);
        let mut start = seg.start as usize;
        if seg.padding > 0 && start > head && src[start - 1] == b'\t' {
            start -= 1; // goldmark 가 탭 일부를 가상 공백으로 바꾼 자리
        }
        let col = runes(&src[head..start]).map(|(_, c, _)| c.len_utf16()).sum();
        block.content.push(EditorCodeLine { line: n, col });
        block.end = n;
    }
    if close_line > 0 {
        block.close = close_line;
        block.end = close_line;
    }
    let stop = if block.end < starts.count() { starts.start(block.end + 1) } else { src.len() };
    block.hash = fnv32a(&src[starts.start(line)..stop]);
    block
}

/// goldmark 의 가상 코드 글자를 편집기 원문 글자에 대응시킨다. 일부만 소비된 탭의 가상 공백은 원문 탭 한 글자에 대응하고 글 끝의 가상
/// 개행은 버린다. 대응이 불분명하면 `None` — 색 토큰을 주지 않아 표시층이 기본 코드색으로 그리게 한다.
fn editor_raw_tokens(tree: &Tree, fc: NodeId, src: &[u8], starts: &LineIndex, tokens: &[Token]) -> Option<Vec<EditorCodeToken>> {
    let utf16 = |s: &[u8]| -> usize { runes(s).map(|(_, c, _)| c.len_utf16()).sum() };
    // UTF-16 글자마다의 종류
    let mut kinds = Vec::new();
    for t in tokens {
        kinds.resize(kinds.len() + utf16(t.text.as_bytes()), editor_token_kind(t.kind));
    }
    let mut mapped: Vec<(Option<&str>, usize)> = Vec::new();
    let mut add = |kind| match mapped.last_mut() {
        Some((k, n)) if *k == kind => *n += 1,
        _ => mapped.push((kind, 1)),
    };
    let mut at = 0;
    for seg in &tree[fc].lines {
        let virtual_len = utf16(&seg.value(src));
        let line = starts.line(seg.start);
        if at + virtual_len > kinds.len() || line < 1 {
            return None;
        }
        let end = starts.next(line).unwrap_or(src.len());
        let (from, stop, padding) = (seg.start as usize, seg.stop as usize, seg.padding as usize);
        let mut start = from;
        if padding > 0 {
            if start <= starts.start(line) || src[start - 1] != b'\t' || padding > virtual_len {
                return None;
            }
            start -= 1;
            add(kinds[at]);
        }
        // 조각은 보통 원문 줄 끝까지다. 다르면 원문 나머지에 토큰을 안전하게 대응할 수 없다.
        let at_eof = seg.force_newline && stop == src.len();
        if stop > end || start > stop || stop != end && !at_eof {
            return None;
        }
        let (mut vpos, vend) = (at + padding, at + virtual_len);
        for (_, c, _) in runes(&src[from..stop]) {
            let next = vpos + c.len_utf16();
            if next > vend {
                return None;
            }
            kinds[vpos..next].iter().for_each(|&k| add(k));
            vpos = next;
        }
        if vpos != vend && !(seg.force_newline && vpos + 1 == vend && end == src.len()) {
            return None;
        }
        at = vend;
    }
    let token = |(kind, length): (Option<&str>, usize)| EditorCodeToken {
        kind: kind.map_or_else(String::new, |k| format!("hl-{k}")),
        length,
    };
    (at == kinds.len()).then(|| mapped.into_iter().map(token).collect())
}
