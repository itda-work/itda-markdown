//! 폴더 기본 머리말 `_metadata.yml` 상속. 호스트 앱이 경로를 알아 폴더 위로 파일을 찾아 읽고, 이 크레이트는 받은 YAML 을 문서 머리말과
//! 합친다 — 렌더는 경로를 모르는 순수 함수 그대로다.
//!
//! 구조는 두 단계다:
//!  1. 파일별 정리(tidy_meta_node) — 폴더 파일이 적용될 때만 쓰는 규칙이다(문서도 함께 정리한다). 각 파일에서 같은 키(별칭은 정규 이름으로
//!     견준다)는 마지막 하나만 남긴다 — 값이 틀려도 그 값이 이기고, 그 키는 경고와 함께 무시된다. 별칭 비교는 파서가 보는 수준(최상위,
//!     slides·code 바로 아래)에서만 한다. 키 노드는 사용자가 적은 표기 그대로 둔다(경고가 적은 이름을 말하게). 폴더 파일이 하나도 적용되지
//!     않으면 정리를 돌리지 않는다.
//!  2. 파일 사이 합치기(merge_folder_into) — 정리된 노드를 먼 폴더 → 가까운 폴더 → 문서 순으로 얹는다. slides·code 가 양쪽 다 맵이면 하위 키
//!     단위(정규 이름으로 견준다), 그 밖의 모든 값(모르는 키의 맵 포함)은 통째로 바꾼다.
//!
//! 경고 계약(frontmatter_core):
//!   - 문서 머리말의 경고는 폴더 파일이 있어도 없을 때와 같다: 문서 원본 노드(정리 전)를 따로 풀어 낸다 — 같은 키의 앞 값 경고·적은 별칭
//!     표기·문서 줄이 그대로다. 값은 정리 규칙대로 마지막 키가 이긴다(앞 값이 맞고 뒤 값이 틀리면 폴더 없을 때와 값이 다를 수 있다 — 경고는
//!     같다).
//!   - 폴더 파일의 값 경고는 최종 값으로 쓰인 키만 낸다(줄 0, 문구 앞머리 "<rel> <n>줄: ") — 문서나 가까운 폴더가 덮은 키, 같은 파일 안 앞
//!     값의 경고는 내지 않는다. 키 이름은 그 파일에 적힌 표기다.
//!   - 폴더 파일 자체의 오류(읽기·YAML·모양)는 줄 0, 문구 "<rel>: … 건너뜀" 이다.
//!   - 문서에 slides 키가 없어 폴더의 slides 설정(맵·true·빈 값)을 버리면 안내 경고 하나를 낸다(folder-slides-unused, 줄 0, 문구 앞머리
//!     "<rel>: " — slides 를 정한 가장 가까운 파일).
//!   - 순서: 폴더 파일 오류 → 폴더 slides 안내 → 폴더 값 경고 → 문서 경고(렌더는 줄로 안정 정렬한다 — 줄 0 이 앞).
//!
//! 노드는 글마다의 것을 [`Doc`] 하나에 이어 두고 차례로 가리킨다. 정리·합치기는 자식 목록만 다른 매핑 노드를 뒤에 더하고, 키·값 노드는
//! 나눠 쓴다 — 노드의 줄이 온 파일 그대로여야 경고가 맞는 줄을 말한다.

use std::collections::HashMap;

use yaml::{Doc, Kind, Node};

use crate::schema::normalize_alias;
use crate::shared::{WARN_FOLDER_SLIDES_UNUSED, WARN_FRONTMATTER_INVALID, Warning};

/// 문서 위 폴더의 `_metadata.yml` 하나. 호스트 앱이 읽어 넘긴다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderMeta {
    /// 문서 기준 상대 경로(예: "_metadata.yml", "../_metadata.yml"). 경고 문구·출처 표시에 쓴다.
    pub rel: String,
    /// 파일 원문.
    pub yaml: Vec<u8>,
    /// 파일을 읽지 못한 까닭(크기 상한 초과·권한). 비면 읽은 것이다. 이 파일만 건너뛰고 경고한다.
    pub err: String,
}

/// 최종 노드에서 각 키가 어느 폴더 파일에서 왔는지(정규화된 키 경로 → 상대 경로). 키 경로는 최상위 키("theme")와 slides·code 하위
/// 키("slides.ratio")다. 문서에서 온 키는 여기 없다.
pub(crate) type MetaSrc = HashMap<String, String>;

/// 파일 사이 합치기에서 하위 키 단위로 얹는 맵 키.
pub(crate) fn is_known_group(key: &str) -> bool {
    matches!(key, "slides" | "code")
}

/// 매핑의 (키, 값) 쌍.
pub(crate) fn pairs(n: &Node) -> &[[usize; 2]] {
    n.children.as_chunks::<2>().0
}

/// 매핑 노드에서 같은 키를 마지막 하나로 줄인 사본(폴더 파일이 적용될 때만 쓴다). 목록 안 매핑·더 깊은 곳은 건드리지 않는다(거기엔 별칭도
/// 중복 규칙도 없다). `rename` 이 참이면(편집 화면의 쓰기) 별칭 키를 정규 이름으로 바꾼 사본을 둔다.
pub(crate) fn tidy_meta_node(y: &mut Doc, n: usize, rename: bool) -> usize {
    tidy_level(y, n, "", rename)
}

/// 매핑 하나(`group` "" 은 최상위, "slides"·"code" 는 그 바로 아래)를 줄인다. 최상위의 slides·code 맵 값은 한 단계만 더 내려간다.
fn tidy_level(y: &mut Doc, n: usize, group: &str, rename: bool) -> usize {
    let mut content: Vec<usize> = Vec::with_capacity(y.nodes[n].children.len());
    let mut pos: HashMap<String, usize> = HashMap::new(); // 정규 키 → content 안 (키, 값) 쌍의 자리
    for [mut k, mut v] in pairs(&y.nodes[n]).to_vec() {
        let key = &y.nodes[k];
        let canon = normalize_alias(group, &key.value).to_owned();
        if rename && canon != key.value {
            let renamed = Node { value: canon.clone(), ..key.clone() };
            k = push(y, renamed);
        }
        if group.is_empty() && y.nodes[v].kind == Kind::Mapping && is_known_group(&canon) {
            v = tidy_level(y, v, &canon, rename);
        }
        if let Some(&j) = pos.get(&canon) {
            // 같은 키 — 앞 것을 빼고 이 자리에 마지막 키·값을 둔다
            content[j] = k;
            content[j + 1] = v;
        } else {
            pos.insert(canon, content.len());
            content.extend([k, v]);
        }
    }
    with_content(y, n, content)
}

fn push(y: &mut Doc, n: Node) -> usize {
    y.nodes.push(n);
    y.nodes.len() - 1
}

/// 자식만 다른 사본.
fn with_content(y: &mut Doc, n: usize, children: Vec<usize>) -> usize {
    let old = &mut y.nodes[n];
    let keep = std::mem::take(&mut old.children); // 버릴 목록을 복사하지 않는다
    let copy = Node { children, ..old.clone() };
    old.children = keep;
    push(y, copy)
}

/// 폴더 파일들을 합친 것.
#[derive(Default)]
pub(crate) struct Merged {
    /// 합친 매핑 노드. 적용된 파일이 없으면 `None`.
    pub node: Option<usize>,
    pub srcs: MetaSrc,
    pub warnings: Vec<Warning>,
    /// 적용된 파일의 상대 경로(먼 것부터).
    pub applied: Vec<String>,
}

/// 폴더 파일을 먼 폴더부터 합친다. 읽을 수 없거나(크기·권한) YAML 이 깨졌거나 매핑이 아닌 파일은 그 파일만 건너뛰고 경고한다.
pub(crate) fn merge_folder_meta(y: &mut Doc, folder: &[FolderMeta]) -> Merged {
    let mut m = Merged::default();
    // 뒤(가까운 폴더)가 앞을 덮는다
    for f in folder {
        let mut skip = |message| {
            m.warnings.push(Warning { code: WARN_FRONTMATTER_INVALID, message, ..Warning::default() });
        };
        if !f.err.is_empty() {
            skip(format!("{}: {} — 건너뜀", f.rel, f.err));
            continue;
        }
        let doc = match yaml::parse(&f.yaml) {
            Ok(doc) => doc,
            Err(e) => {
                skip(format!("{}: YAML 을 읽지 못해 건너뜀: {e}", f.rel));
                continue;
            }
        };
        let Some(root) = y.append(doc) else { continue }; // 빈 파일(주석만 포함) — 상속할 것이 없다
        if y.nodes[root].kind != Kind::Mapping {
            skip(format!("{}: 키: 값 모양이 아니라 건너뜀", f.rel));
            continue;
        }
        let n = tidy_meta_node(y, root, false);
        m.node = Some(match m.node {
            Some(base) => merge_folder_into(y, base, n),
            None => n,
        });
        register_src(&mut m.srcs, &y.nodes, n, &f.rel);
        m.applied.push(f.rel.clone());
    }
    m
}

/// 매핑 노드 `base` 에 `over` 를 얹는다(`over` 가 이긴다). slides·code 가 양쪽 다 맵이면 하위 키 단위로 얹고, 그 밖의 모든 값 — 모르는 키의 맵
/// 포함 — 은 `over` 값으로 통째로 바꾼다. 덮을 때는 키·값 노드를 함께 승자 것으로 바꾼다 — 모르는 키 경고는 키 노드의 줄로 나므로, 값만 바꾸면
/// 파일 이름과 줄이 서로 다른 원본에서 섞인다. 입력은 파일별 정리를 마친 노드다.
pub(crate) fn merge_folder_into(y: &mut Doc, base: usize, over: usize) -> usize {
    let mut content = y.nodes[base].children.clone();
    for [k, v] in pairs(&y.nodes[over]).to_vec() {
        let key = &y.nodes[k].value;
        let Some(j) = mapping_index(&y.nodes, &content, key) else {
            content.extend([k, v]);
            continue;
        };
        let old = content[j + 1];
        if is_known_group(key) && y.nodes[v].kind == Kind::Mapping && y.nodes[old].kind == Kind::Mapping {
            let group = key.clone();
            content[j + 1] = merge_group_into(y, old, v, &group);
        } else {
            content[j] = k;
            content[j + 1] = v;
        }
    }
    with_content(y, base, content)
}

/// slides·code 하위를 키 단위로 얹는다(`over` 승 — 키·값 노드 함께, 키는 정규 이름으로 견준다 — 표기는 승자가 적은 그대로다). 하위 값은
/// 맵이어도 통째로 바꾼다.
fn merge_group_into(y: &mut Doc, base: usize, over: usize, group: &str) -> usize {
    let mut content = y.nodes[base].children.clone();
    for &[k, v] in pairs(&y.nodes[over]) {
        let canon = normalize_alias(group, &y.nodes[k].value);
        let same = |p: &[usize; 2]| normalize_alias(group, &y.nodes[p[0]].value) == canon;
        match content.as_chunks::<2>().0.iter().position(same) {
            Some(i) => {
                content[2 * i] = k;
                content[2 * i + 1] = v;
            }
            None => content.extend([k, v]),
        }
    }
    with_content(y, base, content)
}

/// 키가 `key` 인 쌍의 자리(키의 자리).
pub(crate) fn mapping_index(nodes: &[Node], content: &[usize], key: &str) -> Option<usize> {
    content.as_chunks::<2>().0.iter().position(|p| nodes[p[0]].value == key).map(|i| 2 * i)
}

/// 정리된 노드 `n` 의 키 경로 — 경고가 날 수 있는 수준(최상위 키와 slides·code 하위 키)만, 정규 키 경로로.
fn key_paths(nodes: &[Node], n: usize) -> Vec<String> {
    let mut out = Vec::new();
    for &[k, v] in pairs(&nodes[n]) {
        let key = &nodes[k].value;
        out.push(key.clone());
        if nodes[v].kind == Kind::Mapping && is_known_group(key) {
            out.extend(pairs(&nodes[v]).iter().map(|p| format!("{key}.{}", normalize_alias(key, &nodes[p[0]].value))));
        }
    }
    out
}

/// 정리된 노드의 키를 소스 `rel` 로 등록한다. 이미 있는 키는 덮는다(나중에 부른, 가까운 파일이 이긴다).
fn register_src(srcs: &mut MetaSrc, nodes: &[Node], n: usize, rel: &str) {
    srcs.extend(key_paths(nodes, n).into_iter().map(|p| (p, rel.to_owned())));
}

/// 문서(정리를 마친) 노드가 가진 키를 소스표에서 지운다 — 문서가 이긴 키의 경고는 폴더 파일 경로가 아니라 문서 줄로 나와야 한다.
pub(crate) fn unregister_src(srcs: &mut MetaSrc, nodes: &[Node], n: usize) {
    for p in key_paths(nodes, n) {
        srcs.remove(&p);
    }
}

/// 합친 폴더 노드에 묶음(slides) 맵이 있는지(있어야 문서의 true 스칼라를 빼고 폴더 맵으로 채운다).
pub(crate) fn folder_has_group_map(nodes: &[Node], merged: usize, group: &str) -> bool {
    let content = &nodes[merged].children;
    mapping_index(nodes, content, group).is_some_and(|j| nodes[content[j + 1]].kind == Kind::Mapping)
}

/// 문서가 slides 를 정하지 않아 폴더의 slides 설정을 버릴 때 내는 안내 경고. 렌더는 그대로다(슬라이드 여부는 문서 자신의 slides 만 정한다).
/// 폴더의 slides 가 맵이거나 슬라이드를 켜는 값(true·빈 값)일 때만 낸다 — 폴더의 `slides: false`·틀린 스칼라는 버려도 잃는 설정이 없다.
/// 경로는 slides 를 정한 가장 가까운 폴더 파일이다. 줄은 싣지 않는다 — 여러 파일의 slides 맵을 합치면 키 노드는 먼 파일 것이라 줄이 경로와
/// 어긋난다.
pub(crate) fn folder_slides_unused(nodes: &[Node], merged: usize, srcs: &MetaSrc) -> Option<Warning> {
    let content = &nodes[merged].children;
    let v = &nodes[content[mapping_index(nodes, content, "slides")? + 1]];
    let on = v.kind == Kind::Mapping || v.is_null() || v.kind == Kind::Scalar && v.decode_bool() == Ok(Some(true));
    on.then(|| Warning {
        code: WARN_FOLDER_SLIDES_UNUSED,
        message: format!(
            "{}: 폴더의 slides 설정은 문서 frontmatter 에 slides: true 가 있어야 적용됨 — 이 문서는 슬라이드로 열리지 않음",
            srcs.get("slides").map_or("", String::as_str)
        ),
        ..Warning::default()
    })
}

/// 폴더 파일에서 온 키의 경고 앞머리(예: "../_metadata.yml 3줄: "). 문서 줄이 아니므로 경고의 줄은 0 이고, 그 파일의 줄은 문구로 말한다.
pub(crate) fn folder_warn_prefix(srcs: &MetaSrc, path: &str, v: &Node) -> Option<String> {
    srcs.get(path).map(|rel| format!("{rel} {}줄: ", v.line))
}
