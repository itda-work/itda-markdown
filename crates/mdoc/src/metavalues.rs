//! 편집 화면이 쓰는 값 뽑기 — 폼이 보여 주는 값·출처·검사는 모두 렌더와 같은 풀이(정리·합치기·fill) 그대로다. 별도의 상속 계산을 두지 않는다.

use std::collections::BTreeMap;

use yaml::{Doc, Kind, Node};

use crate::inherit::{FolderMeta, tidy_meta_node};
use crate::meta::{Meta, frontmatter_core};
use crate::schema::{FRONTMATTER_SCHEMA, normalize_alias};
use crate::severity::with_severity;
use crate::shared::Warning;

/// 합쳐진 [`Meta`] 를 정규 키 경로 → 값 글자로 낸다. 문서·폴더 어디에서도 정하지 않아 기본값으로 남은 키는 빠진다. 참·거짓 키는 거짓이
/// 기본이라 「정함」 과 구분이 없어 참일 때만 내고, toc-depth·papersize 처럼 기본값과 같은 값은 정하지 않은 것으로 뺀다(`Meta` 는 명시와
/// 기본을 구분하지 않는다). code.line-numbers 는 정하지 않음이 따로 있어 false 도 「정한 값」 으로 낸다.
pub fn meta_values(m: &Meta) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut put = |k: &str, v: String| {
        if !v.is_empty() {
            out.insert(k.to_owned(), v);
        }
    };
    let on = |b: bool| if b { "true".to_owned() } else { String::new() };
    put("title", m.title.clone());
    put("subtitle", m.subtitle.clone());
    put("date", m.date.clone());
    put("lang", m.lang.clone());
    put("toc", on(m.toc));
    if m.toc_depth != 3 {
        put("toc-depth", m.toc_depth.to_string());
    }
    put("number-sections", on(m.number_sections));
    put("theme", m.theme.clone());
    put("cover", on(m.cover));
    put("doc-no", m.doc_no.clone());
    put("version", m.version.clone());
    put("classification", m.classification.clone());
    put("organization", m.organization.clone());
    put("list-style", m.list_style.clone());
    put("image-margin", m.image_margin.clone());
    put("image-padding", m.image_padding.clone());
    if let Some(s) = &m.slides {
        put("slides.ratio", s.ratio.clone());
        if s.level > 0 {
            put("slides.level", s.level.to_string());
        }
        put("slides.transition", s.transition.clone());
        put("slides.incremental", on(s.incremental));
        if s.font_scale > 0.0 {
            put("slides.font-scale", format_g(s.font_scale));
        }
        if s.text_size > 0.0 {
            put("slides.text-size", format_g(s.text_size));
        }
    }
    if let Some(b) = m.code.as_ref().and_then(|c| c.line_numbers) {
        put("code.line-numbers", b.to_string());
    }
    // 이 둘은 빈 글이어도 낸다
    if !m.author.is_empty() {
        out.insert("author".to_owned(), m.author.join(", "));
    }
    if m.paper_size != "a4" {
        out.insert("papersize".to_owned(), m.paper_size.clone());
    }
    out
}

/// Go `strconv.FormatFloat(f, 'g', -1, 64)` — 0 보다 큰 수.
fn format_g(f: f64) -> String {
    if f.is_infinite() {
        return "+Inf".to_owned();
    }
    let s = format!("{f:e}");
    let Some((digits, exp)) = s.split_once('e') else { return s };
    let exp: i32 = exp.parse().unwrap_or(0);
    // 지수가 -4 보다 작거나 6 이상이면 지수로 적는다
    if (-4..6).contains(&exp) {
        return f.to_string();
    }
    format!("{digits}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
}

/// 파일별 정리(같은 키는 마지막 승)를 마치고 별칭 키를 정규 이름으로 바꾼 매핑 노드 사본을 `y` 에 더하고 그 차례를 돌려준다. 편집 화면의
/// 쓰기가 렌더와 같은 정리 규칙으로 고치기 시작하게 한다(원본 노드는 바뀌지 않는다). 렌더는 이름을 바꾸지 않는다(경고가 적힌 표기로).
pub fn tidy_folder_meta_node(y: &mut Doc, n: usize) -> usize {
    tidy_meta_node(y, n, true)
}

/// 편집 화면이 보는 풀이 결과의 키별 풀이.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrontmatterKey {
    /// 출처 노드의 원문 값 글자(스칼라·목록은 이은 글자). 무시 여부와 무관하게 그 출처가 적은 것이다 — 폼 표시와 저장 검사의 왕복 비교에
    /// 쓴다. 출처가 없으면 "".
    pub value: String,
    /// 그 값을 그대로 반영했는가. 범위 밖·틀린 꼴로 무시되었으면 거짓.
    pub applied: bool,
    /// 문서 머리말이 이 키를 정했다(묶음 스칼라 억제로 하위를 정한 것도 포함).
    pub from_doc: bool,
    /// 이 키가 든 폴더 파일의 문서 기준 상대 경로(문서가 이긴 키는 빈 글).
    pub from_rel: String,
}

/// 문서와 폴더 파일을 렌더와 한 길(frontmatter_core)로 풀어 키별 결과를 낸다(폼의 「적용될 값·출처」 와 저장 전 검사가 이 하나를 쓴다).
/// 돌려주는 것: 합친 [`Meta`], 키별 풀이(아는 키 경로만), 경고. 슬라이드 판단 규칙(문서 자신의 slides 값이 정한다)도 렌더와 같다 — 문서가
/// slides 를 정하지 않았으면 폴더 slides 하위 전체가 억제되고, `slides: false` 면 통째로 이기고, true 면 하위를 폴더 맵이 채운다.
/// `code: false` 도 같이 하위를 억제한다.
pub fn resolve_frontmatter(src: &[u8], folder: &[FolderMeta]) -> (Meta, BTreeMap<String, FrontmatterKey>, Vec<Warning>) {
    let r = frontmatter_core(src, folder);
    (r.meta, r.keys, with_severity(r.warnings))
}

/// 스칼라(빈 값 null 은 제외)·목록(요소를 공백으로 이은 글자)의 값.
pub(crate) fn node_value_text(nodes: &[Node], v: &Node) -> String {
    match v.kind {
        Kind::Scalar if !v.is_null() => v.value.clone(),
        Kind::Sequence if v.children.iter().all(|&c| nodes[c].kind == Kind::Scalar) => {
            v.children.iter().map(|&c| &nodes[c].value[..]).collect::<Vec<_>>().join(" ")
        }
        _ => String::new(),
    }
}

/// 키를 묶음 경로(`group` ""·"slides"·"code")의 정규 이름으로 바꾼다(별칭이 아니면 그대로). 편집 화면이 파일의 옛 표기를 정본 이름으로
/// 다루기 위해 쓴다.
pub fn normalize_alias_key<'a>(group: &str, key: &'a str) -> &'a str {
    normalize_alias(group, key)
}

/// `group` 안의 정본 키(또는 그 별칭)가 스키마 표에 있는지.
pub(crate) fn schema_knows(group: &str, key: &str) -> bool {
    FRONTMATTER_SCHEMA.iter().any(|k| k.group == group && (k.key == key || k.aliases.contains(&key)))
}
