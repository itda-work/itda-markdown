//! 머리말의 모르는 키가 아는 키(정본·별칭)의 오타인지 짐작한다. 가까우면 최상위는 frontmatter-typo 경고를 새로 내고, slides.·code. 묶음
//! 안은 frontmatter-value 문구에 「X 의 오타?」 를 덧붙인다 — 값은 Extra 에 남고(최상위) 렌더는 그대로다.
//!
//! 가까움은 오탐을 줄이는 쪽으로 좁게 잡는다:
//! - 비교 전 정규화: 소문자, `_`·`-` 제거. 정규화 뒤 같으면 가깝다(Toc_Depth → toc-depth).
//! - 정규화한 이름끼리 편집 거리(인접 전치 포함): 짧은 쪽 길이 3 이하면 0(정규화 일치만), 4~7 이면 1 이하, 8 이상이면 2 이하.
//! - 후보가 여럿이면 거리가 가장 작은 것, 같으면 스키마 표 순서의 첫 것. 제안은 정본 키 이름이다.
//! - ASCII 아닌 글자가 든 키(수신·참조 같은 테마 자유 키)는 비교하지 않는다.

use crate::schema::{normalize_alias, schema_names};

/// 묶음 `group`(""·"slides"·"code")의 모르는 키와 가까운 아는 키의 정본 이름.
pub fn typo_suggest(group: &str, key: &str) -> Option<String> {
    typo_suggest_in(&schema_names(group), |name| normalize_alias(group, name).to_owned(), key)
}

/// `names`(정본·별칭) 가운데 `key` 와 가까운 이름의 정본(`canon`).
pub fn typo_suggest_in(names: &[impl AsRef<str>], canon: impl Fn(&str) -> String, key: &str) -> Option<String> {
    if !key.is_ascii() {
        return None;
    }
    let nk = typo_norm(key);
    if nk.is_empty() {
        return None;
    }
    let mut best: Option<(&str, usize)> = None;
    for name in names.iter().map(AsRef::as_ref) {
        let nn = typo_norm(name);
        let limit = typo_limit(nk.len().min(nn.len()));
        if nk.len().abs_diff(nn.len()) > limit {
            continue; // 거리는 길이 차 이상 — 긴 키에 표를 만들지 않는다
        }
        let d = osa_distance(nk.as_bytes(), nn.as_bytes());
        if d <= limit && best.is_none_or(|(_, b)| d < b) {
            best = Some((name, d));
        }
    }
    best.map(|(name, _)| canon(name))
}

/// 비교용 이름(소문자, `_`·`-` 제거). 소문자는 Go 처럼 글자 하나에 하나다.
fn typo_norm(s: &str) -> String {
    let lower = |c: char| if c == 'İ' { 'i' } else { c.to_lowercase().next().unwrap_or(c) };
    s.chars().map(lower).filter(|c| !matches!(c, '_' | '-')).collect()
}

/// 짧은 쪽 길이 `n` 에서 받는 가장 큰 편집 거리.
fn typo_limit(n: usize) -> usize {
    match n {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// 두 글의 편집 거리(삽입·삭제·바꿈·인접 전치 각 1 — optimal string alignment).
pub fn osa_distance(a: &[u8], b: &[u8]) -> usize {
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, v) in d[0].iter_mut().enumerate() {
        *v = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// 묶음 안 모르는 키 경고 문구에 넣는 덧말(가까운 키가 없으면 빈 글).
pub fn typo_hint(group: &str, key: &str) -> String {
    typo_suggest(group, key).map_or(String::new(), |s| format!(" — {s} 의 오타?"))
}
