//! 마크다운 원문을 문서 HTML 로 바꾼다.
//!
//! 이 크레이트는 창·파일·네트워크를 모른다. 원문을 받아 문서 정보(Meta)·본문 HTML·목차·경고를 돌려주는 순수 함수 하나다.
//! 표지·머리글·목차 자리·테마는 다음 단계(문서 창)의 일이다. 여기서는 뜻만 HTML 로 옮긴다.
//!
//! 보안: raw HTML 은 허용 목록 몇 개 말고는 내보내지 않는다(1.9). 사용자가 적은 속성은 data-* 로만 나간다.
//! style 이 나가는 곳은 길이 형식을 검사한 값뿐이다.

use std::collections::HashSet;
use std::rc::Rc;

use goldmark::ast::{NodeId, NodeKind, Tree};
use goldmark::renderer::Error;

use crate::containernames::drop_exposed_names;
use crate::doc::Doc;
use crate::gotext::{contains, count, replace_all};
use crate::headings::TocItem;
use crate::indentclose::Fix;
use crate::inherit::FolderMeta;
use crate::meta::{Meta, parse_frontmatter, split_frontmatter};
use crate::nesting::{EXPOSED_NOTICE, MAX_NESTING_DEPTH, frontmatter_lines, render_raw, withheld_doc, withheld_raw};
use crate::nodes::{PAGE_BREAK, TOC_NAV, TODOS_NAV, container};
use crate::render::{EditorCodeBlock, fnv32a};
use crate::severity::with_severity;
use crate::speaker::{SpeakerNote, plain_warnings, speaker_like_lines};
use crate::state::Pass;
use crate::todos::{Todo, heading_level};

/// `read_include` 의 꼴. 경로는 원문의 바이트라 UTF-8 이 아닐 수 있다. 오류는 까닭을 담은 것(`IncludeError`)이거나 아무 오류다.
pub type ReadInclude = Rc<dyn Fn(&[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>>>;

/// `include_href` 의 꼴. 경로는 `read_include` 와 같다.
pub type IncludeHref = Rc<dyn Fn(&[u8]) -> Vec<u8>>;

/// 렌더 동작을 바꾸는 값이다. 기본값이 안전한 기본이다.
#[derive(Clone, Default)]
pub struct Options {
    /// 참이면 http(s) 이미지의 src 를 그대로 낸다.
    /// 기본은 거짓이다 — 주소를 data-remote-src 로 옮겨 표시만 남긴다(메일에서 온 문서의 추적 픽셀을 막는다).
    pub allow_remote_images: bool,
    /// 상대 경로 이미지의 src 앞에 붙인다(예: "/_doc/"). 비면 원문 그대로다. data: 이미지에는 붙이지 않는다.
    pub local_image_prefix: String,
    /// 참이면 슬라이드 노트 — `:::notes` 와 `{.notes}` 클래스의 컨테이너 — 의 안에 든 것(중첩 포함)을 결과에서 빼고
    /// 빈 `<div class="notes">` 만 그 자리에 남긴다(맨 위 블록 구조가 호스트와 같다). 노트의 다른 class·id·속성은 이 값과 상관없이
    /// 경고와 함께 버린다(transform.rs `notes`). 빼기는 다른 변환 전에 AST 에서 하므로 노트 안 그림·링크는 경고에 남지 않는다.
    /// 노트에서만 닿는 각주도 빠지고, 공개 본문에서 (각주를 거쳐) 닿는 각주는 남는다(transform.rs `prune_footnotes`).
    pub drop_notes: bool,
    /// 참이면 발표자 노트(`:::speaker`·`{.speaker}` 클래스의 컨테이너 — `.notes` 와 겹치면 발표자 노트다)의 글을
    /// [`RenderResult::speaker`] 에 따로 싣고, 그 안의 경고(원문 조각 없는 문구)와 편집기 토큰을 더한다. 본문 HTML·목차는 이 값과
    /// 상관없이 발표자 노트의 글을 싣지 않는다(speaker.rs). 거짓이면 노트로 적으려던 글이 노트 밖에 놓였을 수 있는
    /// 문서(speaker-exposed — speakerexposed.rs)는 본문 대신 안내([`EXPOSED_NOTICE`])만 낸다. 저자의 화면만 켠다.
    pub speaker: bool,
    /// 문서 위 폴더의 `_metadata.yml` 이다(먼 폴더부터 가까운 순). 이 값을 문서 frontmatter 의 기본값으로 합친다(문서가 이긴다).
    pub folder_meta: Vec<FolderMeta>,
    /// 참이면 수식을 그리지 않는다 — 원문 글자를 이스케이프해 낸다: 글 안 수식은 구분자를 포함한 원문을 `<code>` 에, 블록 수식은
    /// `<pre><code class="language-math">` 에. 그리지 않았다는 경고는 내지 않는다(일부러 끈 것이다).
    /// 수식만 끈다 — ```` ```mermaid ```` 그림·차트·코드 강조는 이 값과 상관없이 돈다.
    pub no_math: bool,
    /// 참이면 게시용 검사를 한다 — 그린 그림 가운데 글 설명이 없는 것마다 경고 figure-no-desc 를 하나 낸다. 렌더 결과(HTML)는 그대로다.
    pub require_figure_desc: bool,
    /// 아는 ::: 컨테이너 이름이다(containernames.rs) — 여기 없는 이름이면 unknown-container 경고를 내고, 가까운
    /// 이름이 있으면 그것을 짚는다. 이름이 여럿 똑같이 가까우면 앞의 것을 짚으므로 문법의 이름을 앞에 둔다. `None` 이면 이 경고를 내지 않는다.
    pub container_names: Option<Vec<String>>,
    /// 코드 블록 src="상대 경로" 의 파일을 읽는다. 받는 값은 문서 폴더 기준의 정리된 상대 경로다. `None` 이면 src 블록마다 오류 칸과 경고다.
    pub read_include: Option<ReadInclude>,
    /// 있으면 불러온 src 블록의 pre 에 data-src-href(원본 바이트 주소)를 단다. 받는 값은 `read_include` 와 같다.
    pub include_href: Option<IncludeHref>,
}

/// 렌더 결과다(Go 판의 `Result`).
#[derive(Clone, Debug, Default)]
pub struct RenderResult {
    /// 편집기 전용 토큰; HTML·TOC 와 별개
    pub editor_tokens: Vec<EditorCodeBlock>,
    pub meta: Meta,
    /// 본문이다. 표지·머리글·바닥글은 넣지 않는다. 발표자 노트는 어떤 Options 로도 빈 `<div class="notes" data-line="N">` 자리만 있다 —
    /// 안쪽 줄을 모두 빈 줄로 바꾼 원문의 HTML 과 같다(speaker.rs `mask_speakers`). 본문을 낼 수 없는 문서면 안내 한 줄뿐이다.
    pub html: Vec<u8>,
    /// 발표자 노트의 글이다(원문 차례, 빈 노트도 넣는다). `Options::speaker` 가 거짓이거나 발표자 노트가 없으면 `None`.
    pub speaker: Option<Vec<SpeakerNote>>,
    /// 발표자 노트의 여는 줄이다(원문 차례, 노트 안에 든 발표자 노트는 바깥 것만). Options 와 상관없이 채운다. 중첩 상한을 넘어
    /// 파싱하지 못한 문서에서는 발표자 노트로 볼 만한 줄이다(`speaker_like_lines`).
    pub speaker_lines: Vec<usize>,
    /// 목차에 들어갈 제목 트리다. toc 설정과 무관하게 늘 채운다(toc-depth·.unlisted 적용, 노트 안 제목 제외).
    pub toc: Vec<TocItem>,
    /// 본문의 `[TOC]` 자리에 목차를 이미 넣었는지다.
    /// 거짓인데 `meta.toc` 가 참이면 목차 자리는 다음 단계가 정한다(`render_toc` 로 그린다).
    pub toc_placed: bool,
    /// 남은 할 일이다(문서 차례) — `:::todos` 가 그리는 것과 같다. 모음 자리가 없는 문서나 발표 문서여도 채우고 id 만 비운다.
    /// 본문을 낼 수 없는 문서면 비어 있다.
    pub todos: Vec<Todo>,
    pub warnings: Vec<Warning>,
    /// 발표에서 슬라이드를 여는 제목 단계다([`slide_level`]). 제목이 없으면 0. frontmatter slides.level 이 있으면 화면이 그것을 쓴다.
    pub slide_level: usize,
    /// 이 문서에 적용된 폴더 `_metadata.yml` 의 문서 기준 상대 경로다(가까운 것부터).
    pub folder_meta: Vec<String>,
}

/// 렌더하면서 버리거나 고친 것 하나다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Warning {
    /// 원문 줄 번호(1부터). 모르면 0
    pub line: usize,
    /// 아래 `WARN_*` 상수
    pub code: &'static str,
    pub message: Vec<u8>,
    /// 심각도다(severity 갈래의 상수). 결과를 내보내는 곳에서 한 번 채운다(`with_severity`).
    pub severity: &'static str,
    /// 이 경고를 없애는 원문 바꿈이다(있을 때만 — indented-close, indentclose.rs).
    pub fix: Option<Fix>,
    /// 경고가 말하는 정규 키 경로다("theme"·"slides.font-scale" — frontmatter 값 경고에만 쓴다). JSON 으로 내지 않는다.
    pub key: String,
}

impl Warning {
    pub fn new(line: usize, code: &'static str, message: impl Into<Vec<u8>>) -> Self {
        Self { line, code, message: message.into(), ..Self::default() }
    }
}

// 경고 코드. 화면은 코드로 묶고, 문장은 사람에게 보여 준다.
/// 렌더하지 않은 HTML
pub const WARN_RAW_HTML: &str = "raw-html";
/// YAML 이 깨져 본문으로 렌더함
pub const WARN_FRONTMATTER_INVALID: &str = "frontmatter-invalid";
/// 아는 키의 값 형식이 틀려 무시함
pub const WARN_FRONTMATTER_VALUE: &str = "frontmatter-value";
/// 아는 키와 아주 가까운 모르는 키 — 오타일 수 있음, 값은 Extra 에 그대로
pub const WARN_FRONTMATTER_TYPO: &str = "frontmatter-typo";
/// 막은 링크·이미지 주소
pub const WARN_UNSAFE_URL: &str = "unsafe-url";
/// 불러오지 않은 원격 이미지
pub const WARN_REMOTE_IMAGE: &str = "remote-image";
/// 알아보지 못한 {…} 속성
pub const WARN_BAD_ATTRIBUTE: &str = "bad-attribute";
/// 문서 끝에서 닫힌 ::: 컨테이너(발표자 노트면 대신 speaker-exposed)
pub const WARN_UNCLOSED_CONTAINER: &str = "unclosed-container";
/// 모르는 ::: 이름(심각도 error) — `Options::container_names` 를 준 렌더에서만. 렌더는 그대로라 안의 글이 보인다(containernames.rs)
pub const WARN_UNKNOWN_CONTAINER: &str = "unknown-container";
/// 발표자 노트로 적은 글이 본문에 나가거나 나갈 수 있음(심각도 error, speakerexposed.rs)
pub const WARN_SPEAKER_EXPOSED: &str = "speaker-exposed";
/// 직접 적은 id 가 겹침
pub const WARN_DUPLICATE_ID: &str = "duplicate-id";
/// 너무 많은 강조·링크 표시를 글자로 둠, 블록 중첩이 너무 깊어 문서 전체를 원문 글자로 보임(nesting.rs),
/// 또는 발표자 노트 HTML 의 합이 커 그 뒤 노트를 원문 글자로 둠(speaker.rs)
pub const WARN_TOO_COMPLEX: &str = "too-complex";
/// 그리지 않은 수식(원문 그대로), 또는 그린 수식에서 TeX 주석(%)이 지운 글
pub const WARN_MATH: &str = "math";
/// 그리지 않은 mermaid 그림(코드 그대로) 또는 그림에서 쓰지 않은 줄(style·click …)
pub const WARN_DIAGRAM: &str = "diagram";
/// 그리지 못한 차트(표 그대로)이거나 차트에서 쓰지 않은 값
pub const WARN_CHART: &str = "chart";
/// 범위로 보이는 단일 ~ 가 취소선이 됨(3~5명 … 10~20명) — 렌더는 그대로
pub const WARN_TILDE_RANGE: &str = "tilde-range";
/// 줄 머리 날짜(2026. 10. 14.)가 번호 목록이 됨 — 렌더는 그대로
pub const WARN_DATE_LIST: &str = "date-list";
/// 목록 항목에 기호(□ ○)·항목 번호(가. (1))를 글자로 적음 — list-style 로
pub const WARN_LIST_MARKER: &str = "list-marker";
/// 닫히지 않은 ::: 안의 4칸 이상 들여쓴 닫는 줄 — 그 컨테이너의 unclosed-container 대신, Fix 를 싣는다(indentclose.rs)
pub const WARN_INDENTED_CLOSE: &str = "indented-close";
/// 폴더 _metadata.yml 의 slides 설정을 문서에 slides: 가 없어 쓰지 않음 — 렌더는 그대로
pub const WARN_FOLDER_SLIDES_UNUSED: &str = "folder-slides-unused";
/// :::kpi 안에 정의 목록과 3열 표가 함께 — 정의 목록이 KPI, 표는 그대로
pub const WARN_KPI_AMBIGUOUS: &str = "kpi-ambiguous";
/// 남은 [!TODO] 알림(노트 안 제외)이 있음 — 개수를 알림, 렌더는 그대로(todos.rs)
pub const WARN_TODO_LEFT: &str = "todo-left";
/// :::todos 안에 글이 있어 모음 대신 보통 상자로 그림(todos.rs)
pub const WARN_TODOS_BODY: &str = "todos-body";
/// 노트 밖 참조가 슬라이드 노트 안의 참조 정의에만 맞아 정의 없는 글자로 둠(refscope.rs)
pub const WARN_NOTE_REF_SCOPE: &str = "note-ref-scope";
/// 그린 그림에 글 설명이 없음 — `Options::require_figure_desc` 를 켠 렌더에서만
pub const WARN_FIGURE_NO_DESC: &str = "figure-no-desc";

// 코드 블록 src= — 불러오지 못한 블록은 그 자리에 오류 칸, 경고 줄은 여는 펜스 줄
/// 문서 경로 없이 렌더해(`Options::read_include` 가 `None`) src 를 확인하지 못함 — 오류 칸
pub const WARN_CODE_SRC_UNCHECKED: &str = "code-src-unchecked";
/// src 파일이 없음·경로가 비었음·읽지 못함·보통 파일이 아님 — 오류 칸
pub const WARN_CODE_SRC_MISSING: &str = "code-src-missing";
/// src 가 문서 폴더 밖(절대 경로·..·주소·역슬래시) — 오류 칸
pub const WARN_CODE_SRC_OUTSIDE: &str = "code-src-outside";
/// src 경로에 숨긴 이름(. 으로 시작) — 오류 칸
pub const WARN_CODE_SRC_HIDDEN: &str = "code-src-hidden";
/// src 경로가 심볼릭 링크를 거침 — 오류 칸
pub const WARN_CODE_SRC_LINK: &str = "code-src-link";
/// src 확장자가 텍스트 코드 파일 목록에 없음 — 오류 칸
pub const WARN_CODE_SRC_EXT: &str = "code-src-ext";
/// src 파일이 256KB(또는 문서 합 4MB)를 넘음 — 오류 칸
pub const WARN_CODE_SRC_TOO_LARGE: &str = "code-src-too-large";
/// src 파일이 UTF-8 글이 아님(NUL 포함) — 오류 칸
pub const WARN_CODE_SRC_NOT_UTF8: &str = "code-src-not-utf8";
/// 문서 위 lecture.yml 의 files: 에 없음(호출자가 판정) — 오류 칸
pub const WARN_CODE_SRC_NOT_ALLOWED: &str = "code-src-not-allowed";
/// 커밋에 없음(묶기 — 호출자가 판정) — 오류 칸
pub const WARN_CODE_SRC_UNCOMMITTED: &str = "code-src-uncommitted";
/// src 와 블록 안 글이 함께(src 를 씀), 또는 mermaid·수식의 src(쓰지 않음) — 렌더는 그대로
pub const WARN_CODE_SRC_IGNORED: &str = "code-src-ignored";
/// src 파일의 줄 끝이 섞여 있음 — 화면은 그대로
pub const WARN_CODE_SRC_EOL: &str = "code-src-eol";

// 코드 블록 글자 강조 mark= — 경고 줄은 여는 펜스 줄, 블록은 그대로 그린다
/// mark= 값이 비었음 — 그 값을 버림
pub const WARN_CODE_MARK_EMPTY: &str = "code-mark-empty";
/// mark= 값 하나가 200글자를 넘음 — 그 값을 버림
pub const WARN_CODE_MARK_TOO_LONG: &str = "code-mark-too-long";
/// 한 블록의 mark= 값이 16개를 넘음 — 뒤의 값을 버림
pub const WARN_CODE_MARK_TOO_MANY: &str = "code-mark-too-many";
/// mark= 값이 블록 코드 글자에 없음 — 오타 알림, 값은 그대로 냄
pub const WARN_CODE_MARK_MISSING: &str = "code-mark-missing";
/// 그림으로 그린 mermaid·수식 블록의 mark= — 쓰지 않음
pub const WARN_CODE_MARK_IGNORED: &str = "code-mark-ignored";

/// 마크다운 원문을 렌더한다. 오류는 내부 렌더 실패뿐이다 — 문법 문제는 `warnings` 로 알린다.
pub fn render(src: &[u8], opts: &Options) -> Result<RenderResult, Error> {
    Ok(parse_limit(src, opts, MAX_NESTING_DEPTH)?.result)
}

/// [`Doc::parse`] 의 몸이다 — 파싱·변환 뒤 HTML 까지 그려 결과를 채우고, 변환된 AST 와 그리며 정한 노드 정보를 함께 쥔다(doc.rs).
/// limit 은 블록 중첩 상한이다(시험은 상한 없이 견준다).
pub(crate) fn parse_limit(src: &[u8], opts: &Options, limit: usize) -> Result<Doc, Error> {
    let src = normalize(src);
    let opts = Rc::new(opts.clone());
    let (meta, body, warns, folder) = parse_frontmatter(&src, &opts.folder_meta);
    let meta = Rc::new(meta);
    let mut body: Rc<[u8]> = body.into();
    // 블록 중첩이 상한을 넘으면 파싱을 멈추고 문서 전체를 원문 글자로 — 멈춘 파싱의 AST·경고는 버린다(nesting.rs)
    let mut parsed = Pass::parse(body.clone(), &meta, &opts, limit);
    let mut full = None; // 발표자 노트의 글이 든 첫 파싱
    let mut speaker_lines = Vec::new();
    let mut exposed = Vec::new();
    let mut leaks = false;
    if let Ok(first) = &parsed {
        let st = first.st.borrow();
        (exposed, leaks) = st.speaker_exposed(&first.cx.tree, first.doc);
        speaker_lines = st.speaker_lines(&first.cx.tree);
        if !st.speakers.is_empty() {
            // 발표자 노트의 글을 지운 원문을 다시 파싱해 본문으로 쓴다 — 여기부터 pass·body 에는 그 글이 없다(speaker.rs)
            body = st.mask_speakers(&first.cx.tree).into();
            drop(st);
            let second = Pass::parse(body.clone(), &meta, &opts, limit);
            full = std::mem::replace(&mut parsed, second).ok();
        }
    }
    let mut pass = match parsed {
        Ok(pass) => pass,
        Err(over) => {
            // 원문 글자에서는 노트를 뺄 수 없다 — 노트를 빼야 하는 렌더(공유)와 발표자 노트가 있을 만한 문서에는 원문 대신 안내만 낸다
            // (nesting.rs `withheld_raw`)
            let speakers = speaker_like_lines(&body);
            let mut d = if opts.drop_notes || !speakers.is_empty() {
                withheld_raw(&meta, warns, over)
            } else {
                let skip = frontmatter_lines(&src, &meta);
                Doc { result: render_raw(&meta, &body, warns, over, skip), body, raw_skip: skip, ..Doc::default() }
            };
            d.result.folder_meta = folder;
            d.result.speaker_lines = speakers;
            d.result.warnings = with_severity(d.result.warnings);
            return Ok(d);
        }
    };
    {
        let mut st = pass.st.borrow_mut();
        let own = std::mem::replace(&mut st.warns, warns);
        st.warns.extend(own);
        st.warns.extend(exposed);
    }
    pass.transform();
    if let Some((_, end)) = split_frontmatter(&src).filter(|_| meta.present) {
        // 본문 파싱에는 빈 줄로 대체되므로 원문 머리말 범위는 여기서 더한다.
        let n = count(&src[..end], "\n") + usize::from(end > 0 && src[end - 1] != b'\n');
        let block = EditorCodeBlock { kind: "front", line: 1, end: n, hash: fnv32a(&src[..end]), ..EditorCodeBlock::default() };
        pass.st.borrow_mut().editor_tokens.push(block);
    }
    let mut html = Vec::new();
    pass.render(pass.doc, &mut html)?;
    let mut speaker = None;
    if let Some(mut full) = full.filter(|_| opts.speaker) {
        speaker = Some(full.render_speakers(&pass)?);
        let (f, mut st) = (full.st.borrow(), pass.st.borrow_mut());
        st.warns.extend(f.speaker_warnings(&full.cx.tree));
        st.editor_tokens.extend(f.speaker_tokens(&full.cx.tree));
    }
    let mut st = pass.st.borrow_mut();
    let mut warnings = std::mem::take(&mut st.warns);
    drop_exposed_names(&mut warnings);
    warnings.sort_by_key(|w| w.line);
    if leaks && !opts.speaker {
        // 발표자 노트로 적으려던 글이 본문에 있을 수 있다 — 본문을 보는 사람은 저자가 아니므로 내지 않는다. 경고는 줄·코드가 그대로 남는다
        plain_warnings(&mut warnings);
        let mut d = withheld_doc(&meta, EXPOSED_NOTICE, warnings);
        d.result.folder_meta = folder;
        d.result.speaker_lines = speaker_lines;
        d.result.warnings = with_severity(d.result.warnings);
        return Ok(d);
    }
    let warnings = with_severity(warnings);
    let result = RenderResult {
        meta: (*meta).clone(),
        editor_tokens: std::mem::take(&mut st.editor_tokens),
        html,
        toc: std::mem::take(&mut st.toc),
        toc_placed: st.toc_placed,
        todos: st.todos.iter().map(|it| it.todo.clone()).collect(),
        warnings,
        slide_level: slide_level(&pass.cx.tree, pass.doc),
        folder_meta: folder,
        speaker,
        speaker_lines,
    };
    drop(st);
    Ok(Doc { result, body, pass: Some(pass), ..Doc::default() })
}

/// BOM 을 떼고 줄 끝을 \n 하나로 맞춘다. 줄 수는 바뀌지 않는다 — data-line 이 원문 줄을 가리켜야 한다.
pub(crate) fn normalize(src: &[u8]) -> Vec<u8> {
    let src = src.strip_prefix(b"\xef\xbb\xbf").unwrap_or(src);
    if !contains(src, "\r") {
        return src.to_vec();
    }
    replace_all(&replace_all(src, "\r\n", "\n"), "\r", "\n")
}

/// 바이트 위치를 줄 번호로 바꾼다. 줄마다의 시작 자리를 지닌다.
pub(crate) struct LineIndex(Vec<usize>);

impl LineIndex {
    pub fn new(src: &[u8]) -> Self {
        let next = src.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i + 1);
        Self(std::iter::once(0).chain(next).collect())
    }

    /// 1부터 센 줄 번호다. 위치를 모르면(음수) 0 이다.
    pub fn line(&self, pos: isize) -> usize {
        if pos < 0 { 0 } else { self.0.partition_point(|&s| s <= pos as usize) }
    }

    /// 줄(1부터)의 시작 자리.
    pub fn start(&self, line: usize) -> usize {
        self.0[line - 1]
    }

    /// 줄(1부터) 다음 줄의 시작 자리. 마지막 줄이면 `None`.
    pub fn next(&self, line: usize) -> Option<usize> {
        self.0.get(line).copied()
    }

    pub fn count(&self) -> usize {
        self.0.len()
    }
}

/// Pandoc 의 슬라이드 단계다: 문서 맨 위 블록 가운데, 바로 다음 블록이 제목·쪽 나눔·가로줄이 아닌 내용인
/// 제목의 가장 높은(숫자가 작은) 단계. 그런 제목이 없으면 가장 높은 제목 단계, 제목이 없으면 0. 발표자 노트는 없는 것으로 보고 그 다음 블록을
/// 본다 — 나만 보는 글이 청중이 보는 장 나눔을 바꾸지 않게. 슬라이드 노트(:::notes)는 내용으로 센다.
pub(crate) fn slide_level(tree: &Tree, doc: NodeId) -> usize {
    let is_speaker = |n: NodeId| container(tree, n).is_some_and(|c| c.speaker);
    let edges = [PAGE_BREAK.kind(), TOC_NAV.kind(), TODOS_NAV.kind(), NodeKind::HEADING, NodeKind::THEMATIC_BREAK];
    let mut all = Vec::new();
    let mut opening = Vec::new();
    for h in tree.children(doc).filter(|&c| tree.kind(c) == NodeKind::HEADING) {
        let level = heading_level(tree, h);
        all.push(level);
        let next = std::iter::successors(tree.next_sibling(h), |&n| tree.next_sibling(n)).find(|&n| !is_speaker(n));
        if next.is_some_and(|n| !edges.contains(&tree.kind(n))) {
            opening.push(level);
        }
    }
    opening.into_iter().min().or(all.into_iter().min()).unwrap_or(0)
}

/// 겹친 것을 뺀 차례 그대로의 목록이다.
pub(crate) fn unique<T, K: std::hash::Hash + Eq>(v: impl IntoIterator<Item = T>, key: impl Fn(&T) -> K) -> Vec<T> {
    let mut seen = HashSet::new();
    v.into_iter().filter(|x| seen.insert(key(x))).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 이 파일의 `WARN_*` 상수 값이다.
    pub(crate) fn warn_codes() -> Vec<&'static str> {
        let consts = include_str!("mdoc.rs").lines().filter_map(|l| l.strip_prefix("pub const WARN_"));
        consts.map(|l| l.split('"').nth(1).unwrap()).collect()
    }

    /// 경고 코드와 `spec/markdown.md` 의 표가 같다. unknown-theme 은 호스트 앱이 테마를 고르며 더한다.
    #[test]
    fn warn_codes_match_guide() {
        let guide = include_str!("../../../spec/markdown.md");
        let table = guide.split("<!-- warn-codes:begin -->").nth(1).unwrap().split("<!-- warn-codes:end -->").next().unwrap();
        let mut want: Vec<_> = table.lines().filter_map(|l| l.strip_prefix("| `")?.split('`').next()).collect();
        let mut got = warn_codes();
        got.push("unknown-theme");
        got.sort_unstable();
        want.sort_unstable();
        assert_eq!(got, want);
    }

    /// `spec/profile.md` 의 상한 표와 상수가 같다.
    #[test]
    fn limits_match_profile() {
        let guide = include_str!("../../../spec/profile.md");
        let table =
            guide.split("<!-- profile-limits:begin -->").nth(1).unwrap().split("<!-- profile-limits:end -->").next().unwrap();
        let got: Vec<usize> = table.lines().filter_map(|l| l.split('|').nth(2)?.trim().parse().ok()).collect();
        assert_eq!(got, [MAX_NESTING_DEPTH, crate::cjk::MAX_DELIMITERS_PER_BLOCK, crate::linkclose::MAX_LINK_CLOSERS_PER_BLOCK]);
    }

    /// 파서 확장·중첩 상한·발표자 노트의 두 번 파싱이 이어져 돈다.
    #[test]
    fn pipeline_runs() {
        let r = render("**\"인용\"**은 ==칠==\n\n:::box\n글 $x$\n:::\n".as_bytes(), &Options::default()).unwrap();
        let html = String::from_utf8(r.html).unwrap();
        assert!(html.contains("<strong>&quot;인용&quot;</strong>은 <mark>칠</mark>"), "{html}");
        assert!(html.contains(r#"<div class="box" data-line="3">"#) && html.contains("<math"), "{html}");

        let deep = format!("{}글\n", "> ".repeat(MAX_NESTING_DEPTH + 1));
        let r = render(deep.as_bytes(), &Options::default()).unwrap();
        assert!(r.html.starts_with(br#"<pre class="raw-source" data-line="1">"#));
        assert_eq!(r.warnings[0].code, WARN_TOO_COMPLEX);

        let src = b":::speaker\nsecret\n:::\n\ntext\n";
        let r = render(src, &Options { speaker: true, ..Options::default() }).unwrap();
        assert!(!contains(&r.html, "secret"));
        assert_eq!(r.speaker.unwrap(), [SpeakerNote { line: 1, html: b"<p>secret</p>\n".to_vec() }]);
    }
}
