//! 머리말 키의 스키마 표. 파서(`meta.rs` 의 fill·parse_slides·parse_code)가 받는 키·별칭의 정본을 한 곳에 둔다 — 시험(`tests/schema.rs`)이 이
//! 표와 파서의 갈래를 양방향으로 맞춘다. 편집 화면과 MCP 도구가 같은 표를 쓴다.
//!
//! 키 변경 규칙(AGENTS.md 「명세 변경 절차」): 추가는 자유(옛 판은 모르는 키로 둔다). 이름을 바꾸면 옛 이름을 `aliases` 에 넣어 계속 받는다.
//! 폐기하는 키는 읽되 경고를 낸다. 같은 키의 뜻은 바꾸지 않는다 — 새 키를 만든다.

use crate::liststyle::{LIST_GAEJOSIK, LIST_GONGMUN, LIST_PLAIN};

/// 머리말 키 하나의 스키마. 값 문장은 모두 한국어다. 빈 글·빈 목록·0 은 「없음」 이고, JSON 으로 낼 때 그 칸을 뺀다(`key`·`kind`·`desc` 밖).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MetaKey {
    /// 정본 키 이름(kebab-case).
    pub key: &'static str,
    /// 묶음 키: ""(최상위) · "slides" · "code".
    pub group: &'static str,
    /// 값의 종류(예: "글자", "참·거짓", "정수", "매핑 또는 참·거짓").
    pub kind: &'static str,
    /// 값의 범위·후보(예: "1~6", "a4·a4-landscape"). 종류가 범위를 다 말하면 비었다.
    pub range: &'static str,
    /// 정하지 않았을 때의 값("없음" 포함).
    pub default: &'static str,
    /// 이 키가 무엇을 정하는지 한 줄.
    pub desc: &'static str,
    /// 옛 이름·다른 표기. 파서는 이 이름들도 받는다.
    pub aliases: &'static [&'static str],

    /// 편집 화면이 컨트롤을 고르는 말: text · bool · int · number · enum · theme · list-style. 빈 키는 화면에 줄이 없다: author(글자 목록·
    /// `- name: …` 매핑이라 한 줄 컨트롤이 맞지 않음), slides·code 최상위(하위 키로만 다룬다).
    pub input: &'static str,
    /// enum·list-style 의 후보(파서가 받는 정규 표기). theme 은 화면이 테마 목록으로 채운다.
    pub values: &'static [&'static str],
    /// int·number 의 범위(0 은 제한 없음 — 지금 키는 모두 양수 범위다).
    pub min: f64,
    pub max: f64,
    /// number 칸의 조절 단위(0 이면 기본).
    pub step: f64,
    /// 문서마다 다른 값(제목·부제·날짜·문서 번호·판) — 화면이 「문서마다 다른 값」 묶음에 접어 둔다.
    pub per_doc: bool,
}

const NONE: MetaKey = MetaKey {
    key: "",
    group: "",
    kind: "",
    range: "",
    default: "",
    desc: "",
    aliases: &[],
    input: "",
    values: &[],
    min: 0.0,
    max: 0.0,
    step: 0.0,
    per_doc: false,
};

const TEXT: MetaKey = MetaKey { kind: "글자", default: "없음", input: "text", ..NONE };
const DOC_TEXT: MetaKey = MetaKey { per_doc: true, ..TEXT };
const BOOL: MetaKey = MetaKey { kind: "참·거짓", default: "false", input: "bool", ..NONE };
const LENGTHS: MetaKey =
    MetaKey {
        kind: "길이 1~4개(CSS 축약)", range: "숫자 + mm·cm·in·pt·pc·px·em·rem·ch(단위 없으면 px), % ·음수 제외", ..TEXT
    };
const SLIDES: MetaKey = MetaKey { group: "slides", ..NONE };

/// 아는 머리말 키 전부(최상위 → slides 하위 → code 하위 순서).
pub static FRONTMATTER_SCHEMA: [MetaKey; 27] = [
    MetaKey { key: "title", desc: "문서 제목(표지·머리글)", ..DOC_TEXT },
    MetaKey { key: "subtitle", desc: "부제", ..DOC_TEXT },
    MetaKey {
        key: "author", kind: "글자 또는 글자 목록(`- name: …` 꼴도)", default: "없음", desc: "쓴 사람", ..NONE
    },
    MetaKey { key: "date", desc: "날짜 — 적은 글자 그대로 보인다", ..DOC_TEXT },
    MetaKey { key: "lang", default: "없음(한국어)", desc: "알림 제목의 언어(ko·en …)", ..TEXT },
    MetaKey { key: "toc", desc: "목차를 넣는다", ..BOOL },
    MetaKey {
        key: "toc-depth",
        kind: "정수",
        range: "1~6",
        default: "3",
        desc: "목차에 넣는 제목 단계",
        input: "int",
        min: 1.0,
        max: 6.0,
        ..NONE
    },
    MetaKey { key: "number-sections", desc: "제목 번호 1. / 1.1 / 1.1.1", ..BOOL },
    MetaKey {
        key: "papersize",
        kind: "열거",
        range: "a4·a4-landscape",
        default: "a4",
        desc: "종이 크기",
        input: "enum",
        values: &["a4", "a4-landscape"],
        ..NONE
    },
    MetaKey { key: "theme", kind: "테마 이름 또는 별칭", default: "classic", desc: "테마", input: "theme", ..NONE },
    MetaKey { key: "cover", default: "테마가 정함", desc: "표지 쪽", ..BOOL },
    MetaKey { key: "doc-no", desc: "문서 번호(표지·머리글)", ..DOC_TEXT },
    MetaKey { key: "version", kind: "글자(따옴표 권장)", desc: "판", ..DOC_TEXT },
    MetaKey { key: "classification", desc: "보안 등급(예: 대외비)", ..TEXT },
    MetaKey { key: "organization", default: "테마가 정함", desc: "조직 이름", ..TEXT },
    MetaKey {
        key: "list-style",
        kind: "열거 또는 목록",
        range: "gaejosik·gongmun·plain·[gaejosik, gongmun]",
        default: "테마가 정함",
        desc: "목록 기호 사다리",
        input: "list-style",
        values: &[LIST_GAEJOSIK, LIST_GONGMUN, "gaejosik gongmun", LIST_PLAIN],
        ..NONE
    },
    MetaKey {
        key: "image-margin",
        default: "테마 여백(문서 10pt 0, 슬라이드 6pt 0)",
        desc: "그림 바깥 여백 — 그림 속성 margin 이 변 단위로 앞선다",
        ..LENGTHS
    },
    MetaKey {
        key: "image-padding",
        default: "0",
        desc: "그림 테두리 안 여백(종이색) — 그림 속성 padding 이 변 단위로 앞선다",
        ..LENGTHS
    },
    MetaKey {
        key: "slides",
        kind: "매핑 또는 참·거짓",
        default: "없음",
        desc: "발표 자료 — 슬라이드로 여는지는 문서의 이 키만 정한다",
        ..NONE
    },
    MetaKey { key: "code", kind: "매핑 또는 참·거짓", default: "줄 번호 켬", desc: "코드 블록 표시", ..NONE },
    MetaKey {
        key: "ratio",
        kind: "열거",
        range: r#""16:9"·"4:3"(16/9 꼴도 받음)"#,
        default: "16:9",
        desc: "화면 비율",
        aliases: &["aspect", "aspectratio"],
        input: "enum",
        values: &["16:9", "4:3"],
        ..SLIDES
    },
    MetaKey {
        key: "level",
        kind: "정수",
        range: "1~6",
        default: "문서 구조에서 정함",
        desc: "슬라이드를 여는 제목 단계",
        aliases: &["slide-level"],
        input: "int",
        min: 1.0,
        max: 6.0,
        ..SLIDES
    },
    MetaKey {
        key: "transition",
        kind: "열거",
        range: "none·fade·slide·zoom·push·cover",
        default: "none",
        desc: "장면 전환",
        input: "enum",
        values: &["none", "fade", "slide", "zoom", "push", "cover"],
        ..SLIDES
    },
    MetaKey { key: "incremental", group: "slides", desc: "모든 목록을 차례로 나타낸다", ..BOOL },
    MetaKey {
        key: "font-scale",
        kind: "숫자",
        range: "0.6~1.5",
        default: "0.9",
        desc: "슬라이드 글자 배율",
        aliases: &["fontscale", "font_scale"],
        input: "number",
        min: 0.6,
        max: 1.5,
        step: 0.05,
        ..SLIDES
    },
    MetaKey {
        key: "text-size",
        kind: "숫자(pt)",
        range: "10~32",
        default: "테마 값(기본 17)",
        desc: "슬라이드 본문 글자 크기",
        aliases: &["textsize", "text_size"],
        input: "number",
        min: 10.0,
        max: 32.0,
        step: 0.5,
        ..SLIDES
    },
    MetaKey {
        key: "line-numbers",
        group: "code",
        default: "true(켬)",
        desc: "코드 블록 줄 번호",
        aliases: &["linenumbers", "line_numbers"],
        ..BOOL
    },
];

/// 묶음의 키·별칭 전부(정렬 아님 — 표 순서).
pub fn schema_names(group: &str) -> Vec<&'static str> {
    let keys = FRONTMATTER_SCHEMA.iter().filter(|k| k.group == group);
    keys.flat_map(|k| std::iter::once(k.key).chain(k.aliases.iter().copied())).collect()
}

/// 키를 묶음 경로(`group` "slides"|"code"|"")의 정규 이름으로 바꾼다. 별칭이 아니면 그대로(최상위 키에는 별칭이 없다). 폴더 상속의
/// 합치기·출처 등록은 이것으로 키를 정규 이름으로 바꾸고 본다 — 별칭끼리 다른 키로 어긋나 폴더 값이 문서를 이기는 일이 없게.
pub fn normalize_alias<'a>(group: &str, key: &'a str) -> &'a str {
    FRONTMATTER_SCHEMA.iter().find(|k| k.group == group && k.aliases.contains(&key)).map_or(key, |k| k.key)
}
