//! 머리말(frontmatter) 읽기.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use diagram::unicode::lower_eq;
use yaml::{Doc, Kind, Node, marshal, parse_float};

use crate::inherit::{
    FolderMeta, MetaSrc, folder_has_group_map, folder_slides_unused, folder_warn_prefix, is_known_group, mapping_index,
    merge_folder_into, merge_folder_meta, pairs, tidy_meta_node, unregister_src,
};
use crate::liststyle::{LIST_STYLE_WANT, parse_list_style};
use crate::metavalues::{FrontmatterKey, node_value_text, schema_knows};
use crate::schema::{FRONTMATTER_SCHEMA, normalize_alias};
use crate::shared::{
    IMAGE_BOX_WANT, WARN_FRONTMATTER_INVALID, WARN_FRONTMATTER_TYPO, WARN_FRONTMATTER_VALUE, Warning, norm_box_shorthand,
};
use crate::typo::{typo_hint, typo_suggest};

/// 머리말. 아는 키는 필드로, 모르는 키는 `extra` 에 순서대로 둔다. 값은 글자 그대로다 — HTML 로 해석하지 않는다. 화면에 낼 때는 받는 쪽이
/// 이스케이프한다.
#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    /// 머리말 블록이 있었고 읽혔는지.
    pub present: bool,

    pub title: String,
    pub subtitle: String,
    pub author: Vec<String>,
    /// YAML 이 날짜로 읽어도 적힌 글자 그대로 둔다.
    pub date: String,
    pub lang: String,

    pub toc: bool,
    /// 기본 3.
    pub toc_depth: i64,
    pub number_sections: bool,
    /// a4(기본) · a4-landscape.
    pub paper_size: String,

    // 여기부터 Pandoc 에 없는 키
    pub theme: String,
    pub cover: bool,
    pub doc_no: String,
    pub version: String,
    pub classification: String,
    pub organization: String,
    /// 목록 기호 사다리(`liststyle.rs`). "" 이면 테마 기본.
    pub list_style: String,
    /// 그림 여백의 문서 값 — CSS 축약 1~4값을 CSS 길이로 고친 글자(단위 없는 숫자는 px, 공백 하나로 이음). "" 이면 테마 여백 그대로다.
    pub image_margin: String,
    pub image_padding: String,

    /// `slides:`. 있으면 문서 창이 슬라이드 미리보기로 연다.
    pub slides: Option<SlidesMeta>,
    /// `code:`(코드 블록 표시).
    pub code: Option<CodeMeta>,

    /// 모르는 키. 공문의 수신·참조·시행일처럼 테마가 표지·머리글에 쓴다.
    pub extra: Vec<MetaField>,
}

/// 발표 설정. 모두 선택이고, 0 값은 「정하지 않음」 이다(화면이 기본을 쓴다).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlidesMeta {
    /// "16:9"(기본) · "4:3".
    pub ratio: String,
    /// 슬라이드를 여는 제목 단계(1~6). 0 이면 문서에서 정한다.
    pub level: i64,
    /// none(기본) · fade · slide · zoom · push · cover.
    pub transition: String,
    /// 모든 목록을 차례로.
    pub incremental: bool,
    /// 슬라이드 글자 배율(0.6~1.5). 0 이면 기본(0.9 — base.css 의 `--slide-scale`). 1 이면 글자 토큰 그대로(본문 17pt).
    pub font_scale: f64,
    /// 슬라이드 본문 글자 크기(pt, 10~32) — 테마의 `--slide-text-size` 를 대신하고 배율은 그 위에 곱한다. 0 이면 테마 값.
    pub text_size: f64,
}

/// 코드 블록 표시 설정.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeMeta {
    /// 코드 블록 줄 번호. `None` 이면 정하지 않음(기본 켬). `Some(true)` 는 정하지 않음과 같은 결과다.
    pub line_numbers: Option<bool>,
}

/// 모르는 키 하나.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetaField {
    pub key: String,
    /// 글자 값. 목록이면 ", " 로 이은 것, 그 밖의 구조면 YAML 글자다.
    pub value: String,
    /// 값이 글자 목록일 때만 있다.
    pub list: Option<Vec<String>>,
}

impl Default for Meta {
    fn default() -> Meta {
        Meta {
            present: false,
            title: String::new(),
            subtitle: String::new(),
            author: Vec::new(),
            date: String::new(),
            lang: String::new(),
            toc: false,
            toc_depth: 3,
            number_sections: false,
            paper_size: "a4".to_owned(),
            theme: String::new(),
            cover: false,
            doc_no: String::new(),
            version: String::new(),
            classification: String::new(),
            organization: String::new(),
            list_style: String::new(),
            image_margin: String::new(),
            image_padding: String::new(),
            slides: None,
            code: None,
            extra: Vec::new(),
        }
    }
}

/// 머리말을 푼 것.
pub(crate) struct Frontmatter<'a> {
    pub meta: Meta,
    /// 편집 화면용 키별 풀이.
    pub keys: BTreeMap<String, FrontmatterKey>,
    /// 머리말 자리를 빈 줄로 채운 본문 — 줄 번호가 원문과 같아야 data-line·경고가 맞는다.
    pub body: Cow<'a, [u8]>,
    pub warnings: Vec<Warning>,
    /// 적용된 폴더 파일의 문서 기준 상대 경로(가까운 것부터).
    pub applied: Vec<String>,
}

impl Meta {
    /// 모르는 키의 값을 찾는다.
    pub fn field(&self, key: &str) -> Option<&MetaField> {
        self.extra.iter().find(|f| f.key == key)
    }
}

/// 맨 앞의 `---` 블록을 읽고 폴더 기본값(`_metadata.yml`, 먼 폴더부터)을 합친다. 머리말·본문·경고와 적용된 폴더 파일(가까운 것부터)을 준다.
/// 문서의 YAML 이 깨졌거나 키: 값 모양이 아니면 폴더 상속 없이 본문으로 렌더한다(폴더 파일 자체의 오류 경고는 그대로 낸다 — 그 파일을 고쳐야
/// 하니까).
pub fn parse_frontmatter<'a>(src: &'a [u8], folder: &[FolderMeta]) -> (Meta, Cow<'a, [u8]>, Vec<Warning>, Vec<String>) {
    let f = frontmatter_core(src, folder);
    (f.meta, f.body, f.warnings, f.applied)
}

/// 머리말 풀이의 하나뿐인 길이다: 폴더 합치기 → 문서 노드 읽기 → (폴더가 적용된 경우) 정리·slides 판단·합치기 → fill. 렌더
/// (parse_frontmatter)와 편집 화면(resolve_frontmatter)이 함께 부른다 — 별도 재구현이 어긋난 값을 내지 않게. 편집 화면용 키별 풀이도 여기서 낸다 —
/// 출처는 폴더 소스표, 무시는 fill 경고의 `key`, 묶음 억제는 문서의 스칼라 false 로 본다.
pub(crate) fn frontmatter_core<'a>(src: &'a [u8], folder: &[FolderMeta]) -> Frontmatter<'a> {
    let mut y = Doc::default();
    let folder = merge_folder_meta(&mut y, folder);
    let (mut srcs, warnings) = (folder.srcs, folder.warnings);
    let mut out = Frontmatter { meta: Meta::default(), keys: BTreeMap::new(), body: src.into(), warnings, applied: Vec::new() };

    let mut doc_raw = None; // 문서 머리말 매핑 노드(블록이 없으면 없음) — 정리 전 원본
    if let Some((yaml_src, end)) = split_frontmatter(src) {
        let mut give_up = |message| {
            out.warnings.push(Warning { line: 1, code: WARN_FRONTMATTER_INVALID, message, ..Warning::default() });
        };
        match yaml::parse(yaml_src) {
            Ok(doc) => doc_raw = y.append(doc), // 빈 블록(--- 다음 바로 ---)은 정보 없는 머리말이다
            Err(e) => {
                give_up(format!("frontmatter YAML 을 읽지 못해 본문으로 렌더함: {e}"));
                return out;
            }
        }
        if doc_raw.is_some_and(|n| y.nodes[n].kind != Kind::Mapping) {
            give_up("frontmatter 가 키: 값 모양이 아니라 본문으로 렌더함".to_owned());
            return out;
        }
        out.meta.present = true;
        let mut body = vec![b'\n'; src[..end].iter().filter(|&&b| b == b'\n').count()];
        body.extend(&src[end..]);
        out.body = body.into();
    }

    // 적용된 폴더 파일이 없다 — 정리 없이 그대로
    let Some(merged) = folder.node else {
        if let Some(n) = doc_raw {
            out.warnings.extend(out.meta.fill(&y.nodes, n, &srcs));
            collect_keys(&mut out.keys, &y.nodes, n, &srcs, &out.warnings, &[]);
        }
        return out;
    };

    let doc_node = doc_raw.map(|n| tidy_meta_node(&mut y, n, false));

    // 슬라이드로 열지는 정리된 문서 노드의 slides 값 하나로 정한다(정리 뒤에는 키가 하나뿐이다).
    //   없음 → 정하지 않은 것 — 폴더 slides 값은 버린다.
    //   false → 「슬라이드 아님」을 정한 것 — 폴더 slides 값도 통째로 이긴다(문서 값은 그대로 — fill 이 None).
    //   true·null(빈 값) → 슬라이드임만 정한 것 — 폴더 맵이 있으면 하위 설정을 폴더 맵이 채운다(문서의 스칼라를 빼고 폴더 맵을 살린다 —
    //     소스도 폴더로 남아 폴더 파일 경고가 난다). 폴더 맵이 없으면 문서 스칼라 그대로(fill 이 빈 SlidesMeta 를 만든다).
    //   틀린 스칼라(예: slides: 발표)·맵 → 문서 값 그대로(fill 이 경고를 내거나 맵을 폴더 맵 위에 얹는다).
    if let Some((n, v)) = doc_node.and_then(|n| Some((n, doc_group_value(&y.nodes, n, "slides")?))) {
        let set = if v.is_null() { Some(true) } else { scalar_bool(v) };
        match set {
            Some(true) if folder_has_group_map(&y.nodes, merged, "slides") => drop_key(&mut y, n, "slides"),
            Some(false) => drop_key(&mut y, merged, "slides"), // 폴더 하위 값을 억제한다(suppressed_groups 도 참고)
            _ => {}
        }
    } else {
        out.warnings.extend(folder_slides_unused(&y.nodes, merged, &srcs)); // 버리는 폴더 값을 알린다
        drop_key(&mut y, merged, "slides");
    }

    let last = match doc_node {
        Some(n) => {
            unregister_src(&mut srcs, &y.nodes, n);
            merge_folder_into(&mut y, merged, n) // 문서 노드가 마지막에 이긴다
        }
        None => merged,
    };
    let mut warns = out.meta.fill(&y.nodes, last, &srcs);
    let suppressed = doc_node.map(|n| suppressed_groups(&y.nodes, n)).unwrap_or_default();
    collect_keys(&mut out.keys, &y.nodes, last, &srcs, &warns, &suppressed);
    // 경고 계약(inherit.rs 머리): 폴더 값 경고(줄 0)는 최종 값으로 쓰인 폴더 키에서만, 문서 경고는 문서 원본 노드를 폴더 없이 따로 풀어 —
    // 폴더가 없을 때와 같은 경고(앞 값·적은 표기·줄)다. 최종 fill 의 문서 줄 경고는 이 원본 풀이의 부분집합이라 버린다.
    warns.retain(|w| w.line == 0);
    out.warnings.append(&mut warns);
    if let Some(n) = doc_raw {
        out.warnings.extend(Meta::default().fill(&y.nodes, n, &MetaSrc::new()));
    }
    out.applied = folder.applied;
    out.applied.reverse();
    out
}

/// 스칼라의 참·거짓. null 이거나 참·거짓이 아니면 `None`.
fn scalar_bool(v: &Node) -> Option<bool> {
    if v.kind == Kind::Scalar { v.decode_bool().ok().flatten() } else { None }
}

/// 문서가 스칼라 false 로 통째로 정한 묶음(하위 키를 억제 — 폴더 값이 쓰이지 않는다). slides 는 frontmatter_core 의 판단에서, code 는 문서
/// 스칼라가 폴더 맵을 통째로 이기는 합치기 규칙에서 온다.
fn suppressed_groups(nodes: &[Node], doc: usize) -> Vec<&'static str> {
    let off = |g: &&str| doc_group_value(nodes, doc, g).and_then(scalar_bool) == Some(false);
    ["slides", "code"].into_iter().filter(off).collect()
}

/// 매핑 노드의 묶음(slides·code) 값.
fn doc_group_value<'a>(nodes: &'a [Node], n: usize, group: &str) -> Option<&'a Node> {
    let content = &nodes[n].children;
    mapping_index(nodes, content, group).map(|j| &nodes[content[j + 1]])
}

/// 풀이가 끝난 노드에서 편집 화면용 키별 풀이를 채운다. 노드는 fill 한 것과 같은 노드다(폴더가 적용되지 않았으면 정리 전 문서 노드). 무시된
/// 값은 fill 경고의 `key` 로 가려내고, 억제된 묶음의 하위 키는 문서가 정한 것(값 없음)으로 둔다.
fn collect_keys(
    keys: &mut BTreeMap<String, FrontmatterKey>,
    nodes: &[Node],
    n: usize,
    srcs: &MetaSrc,
    warns: &[Warning],
    suppressed: &[&str],
) {
    let ignored: HashSet<&str> =
        warns.iter().filter(|w| !w.key.is_empty() && w.code == WARN_FRONTMATTER_VALUE).map(|w| &w.key[..]).collect();
    let mut set = |path: String, v: usize| {
        let from_rel = srcs.get(&path).cloned().unwrap_or_default();
        let key = FrontmatterKey {
            value: node_value_text(nodes, &nodes[v]),
            applied: !ignored.contains(&path[..]),
            from_doc: from_rel.is_empty(),
            from_rel,
        };
        keys.insert(path, key);
    };
    for &[k, v] in pairs(&nodes[n]) {
        let key = &nodes[k].value;
        if is_known_group(key) {
            // 묶음이 스칼라면 하위 키는 없다. 있으면 정규 키 경로로 적는다(표기는 파일 그대로)
            if nodes[v].kind == Kind::Mapping {
                for &[kk, vv] in pairs(&nodes[v]) {
                    set(format!("{key}.{}", normalize_alias(key, &nodes[kk].value)), vv);
                }
            }
        } else if schema_knows("", key) {
            set(key.clone(), v);
        }
    }
    // 억제된 묶음의 하위 — 문서가 정했다(끔). 값은 없다(적용되는 하위 값이 아니다)
    for k in FRONTMATTER_SCHEMA.iter().filter(|k| suppressed.contains(&k.group) && !k.input.is_empty()) {
        let key = FrontmatterKey { applied: true, from_doc: true, ..FrontmatterKey::default() };
        keys.insert(format!("{}.{}", k.group, k.key), key);
    }
}

/// 매핑에서 키 쌍 하나를 뺀다(정리 뒤에는 키가 하나뿐이다).
fn drop_key(y: &mut Doc, n: usize, key: &str) {
    if let Some(j) = mapping_index(&y.nodes, &y.nodes[n].children, key) {
        y.nodes[n].children.drain(j..j + 2);
    }
}

/// 첫 줄이 `---` 이고 뒤에 `---` 또는 `...` 줄이 있을 때 그 사이의 글과, 닫는 줄 다음의 자리. 닫는 줄이 없으면 머리말이 아니다(문서 첫 줄의
/// 가로줄일 수 있다).
pub fn split_frontmatter(src: &[u8]) -> Option<(&[u8], usize)> {
    let mut lines = src.split_inclusive(|&b| b == b'\n').map(|line| {
        let text = line.strip_suffix(b"\n").unwrap_or(line);
        let blank = text.iter().rev().take_while(|b| matches!(b, b' ' | b'\t')).count();
        (line.len(), &text[..text.len() - blank])
    });
    let (start, first) = lines.next()?;
    if first != b"---" || src[start - 1] != b'\n' {
        return None;
    }
    let mut at = start;
    for (n, text) in lines {
        if matches!(text, b"---" | b"...") {
            return Some((&src[start..at], at + n));
        }
        at += n;
    }
    None
}

/// 값 경고를 모은다. `srcs` 는 폴더 파일에서 온 키의 출처다 — 그 키의 경고는 문서 줄 번호 대신 그 파일의 상대 경로와 줄로 낸다(줄 0). 문서에서
/// 온 키는 문서 줄 번호다.
struct Warns<'a> {
    srcs: &'a MetaSrc,
    list: Vec<Warning>,
}

impl Warns<'_> {
    /// `path` 는 출처를 찾는 키 경로, `at` 은 줄을 말할 노드다.
    fn push(&mut self, code: &'static str, path: &str, key: String, at: &Node, message: String) {
        // 문서의 줄은 머리말 첫 줄(---) 다음부터 센다
        let (line, message) = match folder_warn_prefix(self.srcs, path, at) {
            Some(p) => (0, p + &message),
            None => (at.line + 1, message),
        };
        self.list.push(Warning { line, code, message, key, ..Warning::default() });
    }

    /// 틀린 값. `group` 이 있으면 그 묶음의 하위 키다.
    fn bad(&mut self, group: &str, key: &str, v: &Node, want: &str) {
        let (path, shown) = if group.is_empty() {
            (key.to_owned(), key.to_owned())
        } else {
            (format!("{group}.{}", normalize_alias(group, key)), format!("{group}.{key}"))
        };
        let message = format!("frontmatter {shown}: {want} 이어야 해서 무시함");
        self.push(WARN_FRONTMATTER_VALUE, &path, path.clone(), v, message);
    }

    /// 참·거짓도 매핑도 아닌 묶음.
    fn bad_group(&mut self, group: &str, v: &Node) {
        let message = format!("frontmatter {group}: true 또는 설정 목록이어야 해서 무시함");
        self.push(WARN_FRONTMATTER_VALUE, group, group.to_owned(), v, message);
    }

    /// 묶음 안의 모르는 키. 출처는 적힌 표기로 찾는다.
    fn unknown(&mut self, group: &str, k: &Node, known: &str) {
        let key = &k.value;
        let message = format!("frontmatter {group}.{key} 는 모르는 키라 무시함({known}{})", typo_hint(group, key));
        let canon = format!("{group}.{}", normalize_alias(group, key));
        self.push(WARN_FRONTMATTER_VALUE, &format!("{group}.{key}"), canon, k, message);
    }

    fn text(&mut self, key: &str, v: &Node, dst: &mut String) {
        match scalar(v) {
            Some(s) => *dst = s.to_owned(),
            None => self.bad("", key, v, "글자"),
        }
    }

    fn boolean(&mut self, key: &str, v: &Node, dst: &mut bool) {
        if v.is_null() {
            return;
        }
        match scalar_bool(v) {
            Some(b) => *dst = b,
            None => self.bad("", key, v, "true 또는 false"),
        }
    }
}

impl Meta {
    /// 매핑 노드를 필드로 옮긴다. 형식이 틀린 아는 키는 경고하고 기본값을 둔다.
    fn fill(&mut self, nodes: &[Node], n: usize, srcs: &MetaSrc) -> Vec<Warning> {
        let mut w = Warns { srcs, list: Vec::new() };
        for &[ki, vi] in pairs(&nodes[n]) {
            let (k, v) = (&nodes[ki], &nodes[vi]);
            let key = &k.value[..];
            match key {
                "title" => w.text(key, v, &mut self.title),
                "subtitle" => w.text(key, v, &mut self.subtitle),
                "author" => match authors(nodes, v) {
                    Some(list) => self.author = list,
                    None => w.bad("", key, v, "글자 또는 글자 목록"),
                },
                "date" => w.text(key, v, &mut self.date),
                "lang" => w.text(key, v, &mut self.lang),
                "toc" => w.boolean(key, v, &mut self.toc),
                "toc-depth" => match v.decode_int() {
                    Ok(Some(d @ 1..=6)) => self.toc_depth = d,
                    _ => w.bad("", key, v, "1~6 의 정수"),
                },
                "number-sections" => w.boolean(key, v, &mut self.number_sections),
                "papersize" => {
                    let s = scalar(v).unwrap_or("").trim();
                    match ["a4", "a4-landscape"].into_iter().find(|p| lower_eq(s, p)) {
                        Some(p) => self.paper_size = p.to_owned(),
                        None => w.bad("", key, v, "a4 또는 a4-landscape"),
                    }
                }
                "theme" => w.text(key, v, &mut self.theme),
                "cover" => w.boolean(key, v, &mut self.cover),
                "doc-no" => w.text(key, v, &mut self.doc_no),
                "version" => w.text(key, v, &mut self.version),
                "classification" => w.text(key, v, &mut self.classification),
                "organization" => w.text(key, v, &mut self.organization),
                "list-style" | "image-margin" | "image-padding" if v.is_null() => {}
                "list-style" => match parse_list_style(nodes, v) {
                    Some(s) => self.list_style = s.to_owned(),
                    None => w.bad("", key, v, LIST_STYLE_WANT),
                },
                "image-margin" | "image-padding" => match scalar(v).and_then(|s| norm_box_shorthand(s.as_bytes())) {
                    Some(css) if key == "image-margin" => self.image_margin = css,
                    Some(css) => self.image_padding = css,
                    None => w.bad("", key, v, IMAGE_BOX_WANT),
                },
                "slides" => self.slides = parse_slides(nodes, v, &mut w),
                "code" => self.code = parse_code(nodes, v, &mut w),
                _ => {
                    self.extra.push(extra_field(nodes, key, vi));
                    // 아는 키와 아주 가까운 모르는 키는 오타일 수 있어 알린다 — 값은 위처럼 extra 에 그대로(typo.rs). 그 아는 키가 같은 머리말에
                    // 함께 있어도 낸다(둘 다 적었어도 한쪽은 오타일 수 있다).
                    if let Some(s) = typo_suggest("", key) {
                        let message = format!("frontmatter {key} 는 모르는 키 — {s} 의 오타?");
                        w.push(WARN_FRONTMATTER_TYPO, key, key.to_owned(), k, message);
                    }
                }
            }
        }
        w.list
    }
}

/// 글자 값. null 은 빈 글이다. 스칼라가 아니면 `None`.
pub(crate) fn scalar(v: &Node) -> Option<&str> {
    match v.kind {
        Kind::Scalar if v.is_null() => Some(""),
        Kind::Scalar => Some(&v.value),
        _ => None,
    }
}

/// 글자, 글자 목록, Pandoc 식 `{name: …}` 목록을 받는다.
fn authors(nodes: &[Node], v: &Node) -> Option<Vec<String>> {
    if let Some(s) = scalar(v) {
        return Some(if s.is_empty() { Vec::new() } else { vec![s.to_owned()] });
    }
    if v.kind != Kind::Sequence {
        return None;
    }
    let name = |it: &Node| match it.kind {
        Kind::Mapping => map_value(nodes, it, "name").map(str::to_owned),
        _ => scalar(it).map(str::to_owned),
    };
    v.children.iter().map(|&c| name(&nodes[c])).collect()
}

fn map_value<'a>(nodes: &'a [Node], m: &Node, key: &str) -> Option<&'a str> {
    mapping_index(nodes, &m.children, key).and_then(|j| scalar(&nodes[m.children[j + 1]]))
}

fn extra_field(nodes: &[Node], key: &str, vi: usize) -> MetaField {
    let v = &nodes[vi];
    let key = key.to_owned();
    if let Some(s) = scalar(v) {
        return MetaField { key, value: s.to_owned(), list: None };
    }
    if v.kind == Kind::Sequence
        && let Some(list) = v.children.iter().map(|&c| scalar(&nodes[c]).map(str::to_owned)).collect::<Option<Vec<_>>>()
    {
        return MetaField { key, value: list.join(", "), list: Some(list) };
    }
    // 그 밖의 구조는 테마가 해석할 수 있게 YAML 글자로 넘긴다
    MetaField { key, value: marshal(nodes, vi).trim().to_owned(), list: None }
}

/// 묶음 값의 꼴.
enum Group {
    /// 참·빈 값.
    On,
    /// 거짓.
    Off,
    Map,
    Bad,
}

fn group_shape(v: &Node) -> Group {
    match v.kind {
        Kind::Mapping => Group::Map,
        Kind::Scalar if v.is_null() => Group::On,
        Kind::Scalar => match scalar_bool(v) {
            Some(true) => Group::On,
            Some(false) => Group::Off,
            None => Group::Bad,
        },
        _ => Group::Bad,
    }
}

/// `slides:` 를 읽는다. true(또는 빈 값)·매핑을 받는다. false 면 없는 것과 같다. 틀린 값은 그 키만 버리고 경고한다(나머지 설정은 쓴다).
fn parse_slides(nodes: &[Node], v: &Node, w: &mut Warns) -> Option<SlidesMeta> {
    const G: &str = "slides";
    let mut sm = SlidesMeta::default();
    match group_shape(v) {
        Group::On => return Some(sm),
        Group::Off => return None,
        Group::Bad => {
            w.bad_group(G, v);
            return None;
        }
        Group::Map => {}
    }
    for &[kk, vv] in pairs(v) {
        let (kk, vv) = (&nodes[kk], &nodes[vv]);
        let key = &kk.value[..];
        let s = scalar(vv).unwrap_or("").trim();
        match key {
            "ratio" | "aspect" | "aspectratio" => match parse_ratio(s) {
                Some(r) => sm.ratio = r.to_owned(),
                None => w.bad(G, key, vv, r#""16:9" 또는 "4:3""#),
            },
            // YAML 정수(!!int)만 — 2.9 같은 소수를 잘라 받지 않는다(yaml_int)
            "level" | "slide-level" => match yaml_int(vv) {
                Some(n @ 1..=6) => sm.level = n,
                _ => w.bad(G, key, vv, "1~6 의 정수"),
            },
            "transition" => match ["fade", "slide", "zoom", "push", "cover", "none"].into_iter().find(|t| lower_eq(s, t)) {
                Some(t) => sm.transition = t.to_owned(),
                None => w.bad(G, key, vv, "none·fade·slide·zoom·push·cover"),
            },
            "incremental" => match vv.decode_bool() {
                Ok(b) => sm.incremental = b.unwrap_or(false), // 빈 값은 거짓이다
                Err(_) => w.bad(G, key, vv, "true 또는 false"),
            },
            "font-scale" | "fontscale" | "font_scale" => match vv.decode_float() {
                Ok(Some(f)) if (0.6..=1.5).contains(&f) => sm.font_scale = f,
                _ => w.bad(G, key, vv, "0.6~1.5 의 숫자"),
            },
            "text-size" | "textsize" | "text_size" => match slide_text_size(vv) {
                Some(f) => sm.text_size = f,
                None => w.bad(G, key, vv, "10~32 의 pt 숫자(예: 18 또는 18pt)"),
            },
            _ => w.unknown(G, kk, "ratio·level·transition·incremental·font-scale·text-size"),
        }
    }
    Some(sm)
}

/// `code:` 를 읽는다. true(또는 빈 값)·매핑을 받고, false 는 `line-numbers: false` 와 같다(줄 번호 끔). 틀린 값은 그 키만 버리고 경고한다.
fn parse_code(nodes: &[Node], v: &Node, w: &mut Warns) -> Option<CodeMeta> {
    const G: &str = "code";
    let mut cm = CodeMeta::default();
    match group_shape(v) {
        Group::On => return Some(cm),
        Group::Off => return Some(CodeMeta { line_numbers: Some(false) }),
        Group::Bad => {
            w.bad_group(G, v);
            return None;
        }
        Group::Map => {}
    }
    for &[kk, vv] in pairs(v) {
        let (kk, vv) = (&nodes[kk], &nodes[vv]);
        let key = &kk.value[..];
        match key {
            "line-numbers" | "linenumbers" | "line_numbers" => {
                if vv.is_null() {
                    continue; // 빈 값은 정하지 않음(기본 켬)
                }
                match scalar_bool(vv) {
                    Some(b) => cm.line_numbers = Some(b),
                    None => w.bad(G, key, vv, "true 또는 false"),
                }
            }
            _ => w.unknown(G, kk, "line-numbers"),
        }
    }
    Some(cm)
}

/// YAML 정수 값(!!int)만 읽는다. decode_int 는 2.9 같은 소수를 경고 없이 잘라 받으므로 태그를 먼저 본다 — 따옴표 숫자("2", !!str)도 받지
/// 않는다.
fn yaml_int(n: &Node) -> Option<i64> {
    if n.tag == b"!!int" { n.decode_int().ok().flatten() } else { None }
}

/// 비율 글자를 읽는다(slides.ratio).
fn parse_ratio(s: &str) -> Option<&'static str> {
    match s {
        "16:9" | "16/9" => Some("16:9"),
        "4:3" | "4/3" => Some("4:3"),
        _ => None,
    }
}

/// slides.text-size 값(숫자 또는 "18pt")을 pt 로 읽는다. 10~32 밖이거나 다른 단위·글이면 `None` 이다.
fn slide_text_size(v: &Node) -> Option<f64> {
    if v.kind != Kind::Scalar {
        return None;
    }
    let t = v.value.trim();
    let f = parse_float(t.strip_suffix("pt").unwrap_or(t).trim().as_bytes())?;
    (10.0..=32.0).contains(&f).then_some(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    // 이 입력들에서는 정리한 노드를 읽은 것이 원본을 읽은 것과 줄 번호까지 같다. 정리가 답을 바꾸는 입력(맞는 값 뒤의 틀린 값·null, 모르는
    // 키의 중복)은 두지 않는다 — 폴더가 없으면 정리를 하지 않는다.
    #[test]
    fn tidy_matches_parser() {
        for text in [
            "theme: classic\ntheme: bold\n",
            "toc: true\ntoc: false\ntheme: classic\n",
            "slides: true\nslides: false\n",
            "slides:\n  ratio: \"4:3\"\nslides:\n  font-scale: 1.2\n",
            "slides:\n  font-scale: 1.2\n  font-scale: 0.8\n",
            "slides:\n  font-scale: 1.2\n  fontscale: 0.8\n",
            "slides:\n  font_scale: 0.8\n  font-scale: 1.2\n",
            "code:\n  line-numbers: true\n  line_numbers: false\n",
            "toc: 안녕\ntheme: classic\n",
            "slides:\n",
        ] {
            let mut y = yaml::parse(text).unwrap();
            let tidy = tidy_meta_node(&mut y, 0, false);
            let read = |n| {
                let mut m = Meta::default();
                let warnings = m.fill(&y.nodes, n, &MetaSrc::new());
                (m, warnings)
            };
            assert_eq!(read(0), read(tidy), "{text}");
        }
    }
}
