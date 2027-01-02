//! 문서 모델.

use std::rc::Rc;

use goldmark::ast::{NodeData, NodeId, NodeKind, NodeType, Tree};
use goldmark::renderer::Error;

use crate::codesrc::CodeSource;
use crate::codetitle::parse_code_info;
use crate::gotext::{cat, trim_right};
use crate::math::{MathBlock, MathInline, raw_lines};
use crate::mdoc::{Options, RenderResult, parse_limit};
use crate::nesting::{MAX_NESTING_DEPTH, body_lines};
use crate::render::{fence_info, inline_value, lang_name};
use crate::state::Pass;
use crate::urls::{UrlKind, is_data_url};

/// 변환(transform)까지 마친 문서 모델이다. HTML 말고 다른 출력(docx 등)을 만드는 쪽이 문법을
/// 새로 해석하지 않고 `render` 와 같은 판정을 쓰도록, goldmark AST 와 변환·그리기가 노드마다 정한 값(제목 id·번호, 그림·링크 주소
/// 판정, 남긴 인라인 HTML, 그린 수식의 MathML, 그린 mermaid 그림의 SVG)을 내준다. 안에 든 `result` 는 같은 원문·Options 의 `render`
/// 결과와 같다 — `render` 가 이 모델을 만든 뒤 `result` 만 돌려준다(mdoc.rs `parse_limit`).
///
/// 조회 함수의 노드 인자는 이 `Doc` 의 [`Doc::root`] 에서 얻은 노드여야 한다 — 다른 문서의 노드에 대한 결과는 정하지 않는다.
#[derive(Default)]
pub struct Doc {
    pub result: RenderResult,
    /// frontmatter 자리와 발표자 노트의 안쪽 줄(speaker.rs)을 빈 줄로 채운 원문 — AST 의 Segment 가 가리키는 바이트
    pub(crate) body: Rc<[u8]>,
    pub(crate) pass: Option<Pass>,
    // AST 없이 낸 문서(root 가 없음) — raw_skip 은 원문 글자로 보인 문서의 frontmatter 자리 줄 수, withheld 는 본문 대신 낸 안내다(없으면 원문
    // 글자로 보인 것, nesting.rs `render_raw`·`withheld_doc`)
    pub(crate) raw_skip: usize,
    pub(crate) withheld: Option<&'static str>,
}

/// 제목 하나의 판정이다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadingInfo {
    /// 본문 제목의 id(목차·링크의 #조각)
    pub id: String,
    /// number-sections 의 번호("1.2"), 없으면 ""
    pub number: String,
    /// .unlisted — 목차에 넣지 않는다. 노트 안 제목은 이 값과 상관없이 목차에 없다(headings.rs `in_notes`)
    pub unlisted: bool,
}

/// 그림 주소의 판정이다 — HTML 출력이 그 그림을 보이는지와 같은 판정이다(urls.rs 주소 규칙).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageKind {
    /// 문서 폴더 기준 상대 경로(또는 절대 경로 — 받는 쪽이 가린다)
    Local,
    /// data:image/… 주소
    Data,
    /// http(s)·//host — `Options::allow_remote_images` 가 거짓이면 불러오지 않는다
    Remote,
    /// 막은 스킴
    Blocked,
}

/// 그림 하나의 판정이다.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageInfo {
    pub kind: ImageKind,
    /// 원문 주소(이스케이프를 푼 값)
    pub dest: Vec<u8>,
    /// 대체 글(Deckset 배치 지시면 빈 글)
    pub alt: Vec<u8>,
    /// 제목 글(그림 캡션이 되기도 한다 — `Figure::caption`)
    pub title: Vec<u8>,
    /// width 속성(`css_length` 를 통과한 CSS 길이), 없으면 ""
    pub width: String,
}

/// 그린 mermaid 그림이다 — SVG 와 그림이 정한 캡션(없으면 빈 글).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiagramPic {
    pub svg: String,
    pub caption: String,
}

/// 코드 블록의 언어·파일명 띠다(render.rs `code_block` 과 같은 판정).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeInfo {
    pub lang: String,
    pub title: String,
}

impl Doc {
    /// 원문을 `render` 와 같은 길로 파싱·변환·렌더하고 문서 모델을 돌려준다. 오류는 `render` 와 같다.
    /// HTML 만 필요하면 `render` 를 쓴다.
    pub fn parse(src: &[u8], opts: &Options) -> Result<Doc, Error> {
        parse_limit(src, opts, MAX_NESTING_DEPTH)
    }

    /// 변환된 문서 AST 와 그 뿌리다. 블록 중첩 상한을 넘어 원문 글자로 보인 문서와 본문 대신 안내만 낸 문서면 `None` 이다([`Doc::raw_lines`] 를
    /// 쓴다).
    pub fn root(&self) -> Option<(&Tree, NodeId)> {
        self.pass.as_ref().map(|p| (&p.cx.tree, p.doc))
    }

    /// AST 의 Segment 가 가리키는 원문이다(frontmatter 자리와 발표자 노트의 안쪽 줄은 빈 줄 — 인용 안이면 > 만). 본문 대신 안내만 낸 문서면
    /// 비어 있다.
    pub fn source(&self) -> &[u8] {
        &self.body
    }

    /// root 가 없는 문서의 본문 줄이다(frontmatter 자리 줄은 뺀다 — `render_raw` 와 같다). 노트를 빼야 해서 본문을 낼 수 없는 문서면
    /// 안내 한 줄(`WITHHELD_NOTICE`·`EXPOSED_NOTICE`)이다.
    pub fn raw_lines(&self) -> Option<Vec<&[u8]>> {
        if self.pass.is_some() {
            return None;
        }
        if let Some(notice) = self.withheld {
            return Some(vec![notice.as_bytes()]);
        }
        let mut lines = body_lines(&self.body);
        lines.drain(..self.raw_skip.min(lines.len()));
        Some(lines)
    }

    /// 노드가 시작하는 원문 줄(1부터, frontmatter 포함)이다. 모르면 0.
    pub fn line(&self, n: NodeId) -> usize {
        let Some(p) = &self.pass else { return 0 };
        let (st, tree) = (p.st.borrow(), &p.cx.tree);
        if tree[n].node_type() == NodeType::Block {
            let l = st.block_line(tree, n);
            if l > 0 {
                return l;
            }
        }
        let at = std::iter::successors(Some(n), |&n| tree.parent(n))
            .find_map(|n| Some(tree.pos(n)).filter(|p| *p >= 0).or_else(|| tree[n].text().map(|t| t.segment.start)));
        at.map_or(0, |at| st.lines.line(at))
    }

    /// 제목의 id·번호다.
    pub fn heading(&self, h: NodeId) -> HeadingInfo {
        let Some(p) = &self.pass else { return HeadingInfo::default() };
        let st = p.st.borrow();
        let Some(i) = st.headings.get(&h) else { return HeadingInfo::default() };
        HeadingInfo { id: i.id.clone(), number: i.number.clone(), unlisted: i.unlisted }
    }

    /// 그림의 주소 판정·대체 글·너비다. 그림 노드가 아니면 `None`.
    pub fn image(&self, img: NodeId) -> Option<ImageInfo> {
        let p = self.pass.as_ref()?;
        let tree = &p.cx.tree;
        let link = tree[img].link().filter(|_| tree.kind(img) == NodeKind::IMAGE)?;
        let title = link.title.as_ref().map(|t| inline_value(t)).unwrap_or_default();
        let mut out = ImageInfo {
            kind: ImageKind::Blocked,
            dest: inline_value(&link.destination),
            alt: Vec::new(),
            title,
            width: String::new(),
        };
        if let Some(info) = p.st.borrow().images.get(&img) {
            out.kind = match info.kind {
                UrlKind::Remote => ImageKind::Remote,
                UrlKind::Ok if is_data_url(&link.destination) => ImageKind::Data,
                UrlKind::Ok => ImageKind::Local,
                UrlKind::Blocked => ImageKind::Blocked,
            };
            if !info.no_alt {
                out.alt = crate::headings::alt_text(tree, img, &self.body);
            }
            out.width.clone_from(&info.width);
        }
        Some(out)
    }

    /// 링크(Link·AutoLink)의 주소다. 막은 주소면 `None` 이다(글자만 남긴다 — render.rs `link`).
    pub fn link(&self, n: NodeId) -> Option<Vec<u8>> {
        let st = self.pass.as_ref()?.st.borrow();
        st.links.get(&n).filter(|l| l.kind != UrlKind::Blocked).map(|l| l.href.clone())
    }

    /// 남긴 인라인 HTML 의 정규화한 태그다("<br>"·"<sub>"·"</sub>" …). 버린 것이면 `None` 이다.
    pub fn raw_tag(&self, n: NodeId) -> Option<&'static str> {
        self.pass.as_ref()?.st.borrow().raw_ok.get(&n).copied()
    }

    /// `<br>` 만 있는 HTML 블록의 `<br>` 수다. 다른 HTML 블록이면 0.
    pub fn break_block(&self, n: NodeId) -> usize {
        self.pass.as_ref().and_then(|p| p.st.borrow().br_blocks.get(&n).copied()).unwrap_or(0)
    }

    /// 그린 수식의 MathML 이다 — `MathInline`·`MathBlock`·```` ```math ```` 코드 블록. 그리지 못한 수식(원문 글자로 둔 것)이면 `None` 이다.
    pub fn math(&self, n: NodeId) -> Option<String> {
        self.pass.as_ref()?.st.borrow().math_out.get(&n).cloned()
    }

    /// 수식의 원문이다 — `MathInline` 은 구분자를 포함한 원문, `MathBlock` 은 읽은 줄 그대로(구분자 포함), 코드 블록은 줄을 이은 것.
    pub fn math_source(&self, n: NodeId) -> Vec<u8> {
        let Some((tree, _)) = self.root() else { return Vec::new() };
        if let Some(m) = tree.ext::<MathInline>(n) {
            return m.raw.to_vec();
        }
        if let Some(m) = tree.ext::<MathBlock>(n) {
            return trim_right(&m.raw_text(&self.body), b"\n").to_vec();
        }
        raw_lines(tree, n, &self.body)
    }

    /// 그림으로 그린 ```` ```mermaid ```` 코드 블록의 그림이다. 코드 블록으로 둔 것이면 `None` 이다.
    pub fn diagram(&self, fc: NodeId) -> Option<DiagramPic> {
        self.pass.as_ref()?.st.borrow().diagram_pics.get(&fc).cloned()
    }

    /// 펜스 코드 블록의 언어·파일명이다. 들여 쓴 코드 블록 등 다른 노드면 빈 값이다.
    pub fn code(&self, n: NodeId) -> CodeInfo {
        let Some((tree, _)) = self.root().filter(|(t, _)| t.kind(n) == NodeKind::FENCED_CODE_BLOCK) else {
            return CodeInfo::default();
        };
        let mut info = parse_code_info(&fence_info(tree, n, &self.body));
        let cs = self.code_source(n);
        if cs.is_none() && info.title_from_src {
            info.title.clear(); // src 를 쓰지 않은 블록(mermaid·수식)은 src 이름을 파일명으로 쓰지 않는다
        }
        let mut lang = lang_name(&info.lang);
        if lang.is_empty() {
            lang = info.guess_lang();
        }
        if cs.as_ref().is_some_and(|cs| !cs.err.is_empty()) {
            lang.clear(); // 불러오지 못한 블록의 글은 오류 문구다 — 강조하지 않는다
        }
        CodeInfo { lang, title: info.title }
    }

    /// 펜스 코드 블록이 src 로 불러온 블록이면 그 결과다(아니면 `None` — mermaid·수식의 src 는 쓰지 않으므로 아니다).
    pub fn code_source(&self, n: NodeId) -> Option<CodeSource> {
        self.pass.as_ref()?.st.borrow().src_out.get(&n).map(|cs| CodeSource::from(&**cs))
    }

    /// 코드 블록의 글이다(줄 끝 \n 포함, 렌더러가 내는 글 그대로). src 로 불러온 블록은 불러온 글자이고, 불러오지 못한 블록은 오류 칸 문구
    /// 한 줄이다(조용히 빈 블록이 되지 않게 — `code_source` 로 가른다).
    pub fn code_text(&self, n: NodeId) -> Vec<u8> {
        if let Some(cs) = self.code_source(n) {
            return if cs.err.is_empty() { cs.text } else { cat!["코드 파일을 불러오지 못함: ", cs.err, "\n"] };
        }
        self.root().map(|(tree, _)| goldmark::text::lines_value(&tree[n].lines, &self.body)).unwrap_or_default()
    }

    /// 글자 노드(Text·String)의 보이는 글이다 — goldmark HTML 렌더러처럼 백슬래시 이스케이프·엔티티를 푼다(raw 글자는 그대로).
    /// 줄바꿈 표시(`soft_line_break`·`hard_line_break`)는 붙이지 않는다 — 노드에서 읽는다.
    pub fn text(&self, n: NodeId) -> Vec<u8> {
        let Some((tree, _)) = self.root() else { return Vec::new() };
        let node = &tree[n];
        match &node.data {
            NodeData::Text(t) if node.raw => t.segment.value(&self.body).into_owned(),
            NodeData::Text(t) => inline_value(&t.segment.value(&self.body)),
            NodeData::String { value, code } if *code || node.raw => value.clone(),
            NodeData::String { value, .. } => inline_value(value),
            _ => Vec::new(),
        }
    }

    /// 인라인의 글자만 모은 것이다(목차·대체 글과 같은 규칙 — headings.rs `plain_text`).
    pub fn plain_text(&self, n: NodeId) -> Vec<u8> {
        self.root().map(|(tree, _)| crate::headings::plain_text(tree, n, &self.body)).unwrap_or_default()
    }

    /// 알림 종류(note·tip …)의 제목 글이다(문서 lang 에 따른다).
    pub fn alert_title(&self, typ: &str) -> &'static str {
        self.result.meta.alert_title(typ)
    }
}
