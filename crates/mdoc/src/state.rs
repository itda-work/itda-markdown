//! 렌더 한 번의 작업 공간.
//!
//! 파서·변환·렌더러가 경고와 판정을 [`State`] 에 모은다. goldmark 의 파서와 렌더러는 `&self` 로 불리므로 [`Shared`] 로 나눠 쥔다.
//! Go 판이 `state` 에 함께 두던 goldmark 인스턴스·Context·문서 노드는 [`Pass`] 에 있다 — 빌리는 곳이 갈리지 않으면 렌더 중에 다시 빌리게 된다.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use goldmark::ast::NodeId;
use goldmark::extension::{CellAlignMethod, DefinitionList, Footnote, Strikethrough, Table, TaskList};
use goldmark::parser::{Config, Context};
use goldmark::renderer::Error;
use goldmark::{Builder, Extender, Markdown};

use crate::cjk::{CjkEmphasisParser, CjkMarkParser, CjkStrikeParser};
use crate::codehl::CodeHlDirective;
use crate::codesrc::{CodeSrc, IncludeData};
use crate::container::ContainerParser;
use crate::doc::DiagramPic;
use crate::fence::wrap_fence_closer;
use crate::headings::{HeadingInfo, TocItem};
use crate::linkclose::LinkCloserGuard;
use crate::linkify::LinkifyGuard;
use crate::math::{MathBlockParser, MathInlineParser};
use crate::mdoc::{LineIndex, Options, Warning};
use crate::meta::Meta;
use crate::nesting::{MAX_NESTING_DEPTH, wrap_nesting_gates};
use crate::refscope::{RefScopeMarker, RefScopeProbe};
use crate::render::{EditorCodeBlock, HtmlRenderer};
use crate::todos::TodoItem;
use crate::transform::{ImageInfo, LinkInfo};

pub(crate) type Shared = Rc<RefCell<State>>;

pub(crate) struct State {
    pub src: Rc<[u8]>,
    pub lines: Rc<LineIndex>,
    pub meta: Rc<Meta>,
    pub opts: Rc<Options>,

    pub warns: Vec<Warning>,
    pub toc: Vec<TocItem>,
    pub toc_placed: bool,
    /// 남은 할 일(문서 차례) — todos.rs `collect_todos`
    pub todos: Vec<TodoItem>,
    /// 다른 id 가 비키는 id — 할 일 id(todo-k — todos.rs `collect_todos`). 발표자 노트를 그릴 때는 본문이 쓴 id(speaker.rs)
    pub reserved: HashSet<String>,

    pub headings: HashMap<NodeId, HeadingInfo>,
    pub images: HashMap<NodeId, ImageInfo>,
    /// Link·AutoLink
    pub links: HashMap<NodeId, LinkInfo>,
    /// 남긴 인라인 HTML → 정규화한 태그
    pub raw_ok: HashMap<NodeId, &'static str>,
    /// `<br>` 만 있는 HTML 블록 → `<br>` 의 수
    pub br_blocks: HashMap<NodeId, usize>,

    pub editor_tokens: Vec<EditorCodeBlock>,
    /// goldmark 가 소비한 닫는 줄만
    pub fence_closes: HashMap<NodeId, usize>,
    /// 그린(그리려 한) 수식 수 — math.rs `MAX_MATH_PER_DOC`
    pub math_count: usize,
    /// 블록 수식으로 그린 ```` ```math ```` 코드 블록
    pub math_done: HashSet<NodeId>,
    /// 그린 수식의 MathML(MathInline·MathBlock·```` ```math ```` 코드 블록 → 결과). HTML 에는 쓰지 않고 문서 모델(doc.rs)이 내준다
    pub math_out: HashMap<NodeId, String>,
    /// 그린 그림(```` ```mermaid ```` → SVG·캡션). 문서 모델이 내준다
    pub diagram_pics: HashMap<NodeId, DiagramPic>,

    /// 그린(그리려 한) mermaid 그림 수 — `MAX_DIAGRAMS_PER_DOC`
    pub diagram_count: usize,
    /// 그린 SVG 의 합 — `MAX_DIAGRAM_BYTES_PER_DOC`
    pub diagram_bytes: usize,
    /// 합 상한에 닿음(경고는 한 번)
    pub diagram_full: bool,
    /// 그림으로 그린 ```` ```mermaid ```` 코드 블록
    pub diagram_done: HashSet<NodeId>,

    /// 펜스 바로 앞 Deckset 줄 강조 지시어(codehl.rs)
    pub code_hl: HashMap<NodeId, CodeHlDirective>,
    /// 구문 강조에 쓴 코드 바이트의 합(실패한 블록도 센다) — `MAX_HIGHLIGHT_DOC_BYTES`
    pub highlight_bytes: usize,
    /// src 로 불러온 블록(codesrc.rs). 문서 모델이 내준다
    pub src_out: HashMap<NodeId, Rc<CodeSrc>>,
    /// 읽은 src 파일(정리된 상대 경로 → 바이트 또는 오류)
    pub src_files: HashMap<Vec<u8>, IncludeData>,
    /// 읽은 src 파일 바이트의 합
    pub src_bytes: usize,
    /// 오류 칸으로 그린 src 블록
    pub src_box: HashSet<NodeId>,

    /// 글 안 수식 탐색 예산의 남은 양(문단마다) — mathscan.rs
    pub math_budget: HashMap<NodeId, isize>,
    /// 경고한 \text{…} 속 주석 % 의 원문 자리(`text_pct_loss` — 같은 % 를 여러 시도가 지나도 한 번)
    pub text_pct_warned: HashSet<isize>,
    /// 블록마다 읽은 강조·취소선·형광펜 구분자 수 — cjk.rs 의 상한
    pub delims: HashMap<NodeId, usize>,
    /// 블록마다 링크로 닫아 본 ] 의 수 — linkclose.rs
    pub closers: HashMap<NodeId, usize>,

    /// 블록 중첩 상한 — nesting.rs. 시험만 바꾼다(상한 없는 파서로 실제 깊이를 잴 때)
    pub nesting_limit: usize,

    /// 열린 ::: 컨테이너(바깥부터)
    pub containers: Vec<NodeId>,
    /// 연 ::: 컨테이너 전부(연 차례) — speakerexposed.rs
    pub opened: Vec<NodeId>,
    /// 닫는 줄을 안쪽에 넘긴 가장 안쪽 컨테이너·그 줄 — container.rs
    pub passed_by: Option<NodeId>,
    pub passed_line: isize,
    /// 모르는 컨테이너 이름 → 경고에 붙인 말(containernames.rs)
    pub name_hints: HashMap<Vec<u8>, String>,

    /// 발표자 노트(speaker.rs) — 가장 바깥 것만 원문 차례로(container.rs `open`)
    pub speakers: Vec<NodeId>,
    /// 발표자 노트의 글을 그리는 렌더(`render_speakers`)인지
    pub speaker_pass: bool,
    /// 그때 각주 id 앞에 붙이는 글이다(본문 각주 id 와 겹치지 않게 — 본문 렌더는 비어 있다)
    pub footnote_prefix: Vec<u8>,
}

impl State {
    fn new(src: Rc<[u8]>, meta: Rc<Meta>, opts: Rc<Options>) -> Self {
        Self {
            lines: Rc::new(LineIndex::new(&src)),
            src,
            meta,
            opts,
            warns: Vec::new(),
            toc: Vec::new(),
            toc_placed: false,
            todos: Vec::new(),
            reserved: HashSet::new(),
            headings: HashMap::new(),
            images: HashMap::new(),
            links: HashMap::new(),
            raw_ok: HashMap::new(),
            br_blocks: HashMap::new(),
            editor_tokens: Vec::new(),
            fence_closes: HashMap::new(),
            math_count: 0,
            math_done: HashSet::new(),
            math_out: HashMap::new(),
            diagram_pics: HashMap::new(),
            diagram_count: 0,
            diagram_bytes: 0,
            diagram_full: false,
            diagram_done: HashSet::new(),
            code_hl: HashMap::new(),
            highlight_bytes: 0,
            src_out: HashMap::new(),
            src_files: HashMap::new(),
            src_bytes: 0,
            src_box: HashSet::new(),
            math_budget: HashMap::new(),
            text_pct_warned: HashSet::new(),
            delims: HashMap::new(),
            closers: HashMap::new(),
            nesting_limit: MAX_NESTING_DEPTH,
            containers: Vec::new(),
            opened: Vec::new(),
            passed_by: None,
            passed_line: 0,
            name_hints: HashMap::new(),
            speakers: Vec::new(),
            speaker_pass: false,
            footnote_prefix: Vec::new(),
        }
    }

    pub(crate) fn warn(&mut self, line: usize, code: &'static str, msg: impl Into<Vec<u8>>) {
        self.warns.push(Warning::new(line, code, msg));
    }
}

/// 파싱 한 번 — 상태와, 그 상태를 쥔 파서·렌더러, 파싱이 남긴 트리다. 발표자 노트가 있는 문서는 둘을 만든다(mdoc.rs).
pub(crate) struct Pass {
    pub st: Shared,
    pub md: Markdown,
    pub cx: Context,
    pub doc: NodeId,
}

impl Pass {
    /// body 를 파싱한다. 블록 중첩이 limit 을 넘으면 그 겹을 연 줄(1부터)을 돌려준다(nesting.rs).
    pub fn parse(body: Rc<[u8]>, meta: &Rc<Meta>, opts: &Rc<Options>, limit: usize) -> Result<Pass, usize> {
        Self::parse_with(body, meta, opts, limit, |_, _| {})
    }

    /// wrap 이 다 끼운 파서 구성을 마지막으로 고치는 [`Pass::parse`] 다 — 읽기 전용 파싱에 관찰기를 붙인다(footnote_spans.rs).
    pub fn parse_with(
        body: Rc<[u8]>,
        meta: &Rc<Meta>,
        opts: &Rc<Options>,
        limit: usize,
        wrap: impl FnOnce(&mut Config, &Shared),
    ) -> Result<Pass, usize> {
        let mut state = State::new(body, meta.clone(), opts.clone());
        state.nesting_limit = limit;
        let st = Rc::new(RefCell::new(state));
        let md = markdown(&st, wrap);
        let (cx, doc) = crate::nesting::parse_guarded(&md, &st)?;
        Ok(Pass { st, md, cx, doc })
    }

    /// AST 를 문법에 맞게 고친다(transform.rs).
    pub fn transform(&mut self) {
        self.st.borrow_mut().transform(&mut self.cx.tree, self.doc);
    }

    /// 노드 하나를 out 뒤에 그린다.
    pub fn render(&mut self, node: NodeId, out: &mut Vec<u8>) -> Result<(), Error> {
        let src = self.st.borrow().src.clone();
        self.md.renderer.render(out, &src, &mut self.cx.tree, node)
    }
}

/// 모듈의 단위 시험이 쓰는 빈 상태다.
#[cfg(test)]
pub(crate) fn test_state(src: &[u8]) -> Shared {
    Rc::new(RefCell::new(State::new(src.into(), Rc::default(), Rc::default())))
}

struct Mdoc(Shared);

impl Extender for Mdoc {
    fn extend(&self, b: &mut Builder) {
        let st = || self.0.clone();
        // 제목 id·속성은 goldmark 의 것을 쓰지 않고 직접 한다(GitHub 규칙의 id, {-}, 속성의 data-* 제한).
        b.parser.add_block_parser(ContainerParser { st: st() }, 99);
        // fenced 코드(700)보다 앞 — 줄 머리의 $$ 는 코드 표기와 겹치지 않는다
        b.parser.add_block_parser(MathBlockParser { st: st() }, 98);
        // 참조 정의 문단(LinkReference, 100) 바로 앞 — 정의의 출처(노트)를 적는다(refscope.rs)
        b.parser.add_paragraph_transformer(RefScopeMarker, 99);
        b.parser.add_inline_parser(RefScopeProbe { st: st() }, 198); // ] 의 자리를 적는다 — 노트 안 참조 정의의 범위(refscope.rs)
        b.parser.add_inline_parser(LinkCloserGuard { st: st() }, 199); // 링크(200)보다 앞 — linkclose.rs
        // 기본 강조·취소선 파서(500)보다 먼저 돈다 — CJK-friendly 판정(cjk.rs)
        b.parser.add_inline_parser(CjkEmphasisParser { st: st() }, 499);
        b.parser.add_inline_parser(CjkStrikeParser { st: st() }, 499);
        b.parser.add_inline_parser(CjkMarkParser { st: st() }, 499);
        // GFM 자동 링크. extension::Linkify 와 같은 파서·우선순위를 이차 시간을 막는 덮개로 감싼다(linkify.rs)
        b.parser.add_inline_parser(LinkifyGuard::default(), 999);
        // 수식은 코드(`)·링크보다 뒤에 돈다 — 먼저 시작한 것이 이긴다. 강조 구분자보다 앞이라 수식 안의 _·* 는 TeX 다
        b.parser.add_inline_parser(MathInlineParser { st: st() }, 498);
        b.renderer.add_node_renderer(HtmlRenderer::new(st()), 100);
    }
}

/// goldmark 인스턴스는 렌더마다 만든다 — 파서·렌더러가 이 상태를 쥐어야 해서다.
fn markdown(st: &Shared, wrap: impl FnOnce(&mut Config, &Shared)) -> Markdown {
    let prefix = st.clone();
    let footnote = Footnote { id_prefix: Some(Rc::new(move |_, _| prefix.borrow().footnote_prefix.clone())) };
    let mut b = Markdown::builder()
        // 정렬은 style 대신 align 속성으로 낸다 — 결과 HTML 에 style 이 나오는 곳을 width 하나로 좁힌다
        .with(&Table { align: CellAlignMethod::Attribute })
        .with(&Strikethrough)
        .with(&TaskList)
        .with(&DefinitionList)
        .with(&footnote)
        .with(&Mdoc(st.clone()));
    wrap_fence_closer(&mut b.parser, st);
    // 확장이 넣은 것까지 블록 파서에 중첩 상한을 건다(nesting.rs)
    wrap_nesting_gates(&mut b.parser, st);
    wrap(&mut b.parser, st);
    b.build()
}
