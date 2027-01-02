//! 제목 id·속성·번호(1.3)와 목차(1.8).

use std::collections::{HashMap, HashSet};

use goldmark::ast::{NodeData, NodeId, NodeKind, Tree, Walk, WalkStatus};

use crate::attrs::{Attrs, parse_attrs};
use crate::gotext::{cat, equal_fold, is_letter, is_mark, is_number, runes, to_lower, trim_space};
use crate::math::MathInline;
use crate::mdoc::{WARN_BAD_ATTRIBUTE, WARN_DUPLICATE_ID};
use crate::nodes::{Container, container};
use crate::render::inline_value;
use crate::state::State;
use crate::todos::{free_id, heading_level};

/// 목차의 제목 하나다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TocItem {
    /// 1~6 (h1~h6)
    pub level: usize,
    /// 본문 제목의 id. 링크는 "#"+id
    pub id: String,
    /// "1.2". 번호를 쓰지 않거나 {-} 인 제목은 빈 글
    pub number: String,
    /// 글자만(꾸밈 없음)
    pub text: Vec<u8>,
    pub children: Vec<TocItem>,
}

/// 제목 하나의 판정.
#[derive(Clone, Debug, Default)]
pub(crate) struct HeadingInfo {
    pub id: String,
    pub classes: Vec<String>,
    pub data: Vec<(String, Vec<u8>)>,
    pub number: String,
    pub text: Vec<u8>,
    pub unnumber: bool,
    pub unlisted: bool,
    /// 노트(:::notes·:::speaker) 안 — 목차·번호·기준 단계에서 빠진다([`in_notes`])
    pub in_notes: bool,
}

/// 제목 끝의 { … } 속성에서 안쪽 글의 범위다. 앞에 공백이 있어야 한다(Pandoc).
/// Go 의 `(?:^|[ \t])\{([^{}]*)\}[ \t]*$` 와 같다.
pub(crate) fn heading_attr(raw: &[u8]) -> Option<std::ops::Range<usize>> {
    let end = raw.iter().rposition(|c| !matches!(c, b' ' | b'\t'))?;
    if raw[end] != b'}' {
        return None;
    }
    let open = raw[..end].iter().rposition(|c| matches!(c, b'{' | b'}'))?;
    let spaced = open == 0 || matches!(raw[open - 1], b' ' | b'\t');
    (raw[open] == b'{' && spaced).then_some(open + 1..end)
}

impl State {
    pub(crate) fn process_headings(&mut self, tree: &mut Tree, hs: &[NodeId], doc: NodeId) {
        // 할 일 id(todo-k)는 먼저 정해져 이긴다(todos.rs `collect_todos`) — 자동 id 는 피해 가고, 직접 적은 id 는 아래 2) 뒤에 비킨다.
        // 비킨 id(할 일 id 에서 「-N」 을 찾는 자동 id·직접 적은 id)는 컨테이너가 이미 쓰는 id(ctr)도 피한다 — 원래 다른 id 였던 제목과
        // 컨테이너가 비키면서 같은 id 가 되지 않게. 할 일 id 와 상관없는 제목 id 는 컨테이너 id 를 보지 않는다.
        let ctr = self.container_ids(tree, doc);
        let none = HashSet::new();
        let mut used = self.reserved.clone();
        let mut infos: Vec<HeadingInfo> = Vec::with_capacity(hs.len());
        let mut yielding: Vec<(usize, usize)> = Vec::new(); // 할 일 id 와 겹친 직접 적은 id — (제목 차례, 줄)
        // 1) 속성을 떼고 글자를 모은다. 직접 적은 id 를 먼저 등록해 자동 id 가 피해 가게 한다.
        for (i, &h) in hs.iter().enumerate() {
            let mut info = HeadingInfo::default();
            let line = self.lines.line(tree.pos(h));
            if let Some(a) = self.strip_heading_attrs(tree, h, line) {
                info.unlisted = a.has("unlisted");
                info.classes = self.drop_heading_notes(a.classes, line);
                info.data = a.data;
                info.unnumber = a.unnumbered;
                if !a.id.is_empty() {
                    if self.reserved.contains(&a.id) {
                        yielding.push((i, line));
                    } else if !used.insert(a.id.clone()) {
                        self.warn(line, WARN_DUPLICATE_ID, format!("제목 id #{} 가 겹침", a.id));
                    }
                    info.id = a.id;
                }
            }
            info.text = plain_text(tree, h, &self.src);
            info.in_notes = in_notes(tree, h);
            infos.push(info);
        }
        self.slide_heading_attrs(tree, doc, hs, &mut infos); // 장 배율 scale=·.fit 값 검사(slidescale.rs)
        // 2) 나머지는 GitHub 규칙으로 id 를 만든다. 겹치면 -1, -2.
        // next 는 base 마다 다음에 볼 번호다 — 그보다 작은 번호는 이미 쓰였고 쓰인 id 는 계속 쓰인 채라 다시 보지 않는다
        // (같은 제목 n 개가 n² 번 찾지 않게).
        // 본문 제목을 모두 매긴 뒤 노트 안 제목을 매긴다 — drop_notes 는 노트를 먼저 빼므로, 본문 제목이 먼저 받아야
        // 노트를 내든 빼든 본문 제목의 자동 id 가 같다. 같은 글자면 노트 안 제목이 -N 을 받는다.
        let mut next: HashMap<String, usize> = HashMap::new();
        for notes in [false, true] {
            for info in infos.iter_mut().filter(|info| info.in_notes == notes && info.id.is_empty()) {
                let mut base = slug(&info.text);
                if base.is_empty() {
                    base = "section".into();
                }
                let mut id = base.clone();
                if used.contains(&id) {
                    let also = if self.reserved.contains(&base) { &ctr } else { &none };
                    let n = next.entry(base.clone()).or_insert(1);
                    loop {
                        id = format!("{base}-{n}");
                        if !used.contains(&id) && !also.contains(&id) {
                            break;
                        }
                        *n += 1;
                    }
                    *n += 1;
                }
                used.insert(id.clone());
                info.id = id;
            }
        }
        // 할 일 id 와 겹친 직접 적은 id 는 모든 자동 id 뒤에 「id-1」… 가운데 빈 것으로 비킨다 — 본문 먼저, 노트 뒤(위와 같은 까닭으로
        // 노트를 내든 빼든 본문 제목 id 가 같게). 바꿨으므로 duplicate-id 경고를 낸다.
        for notes in [false, true] {
            for &(i, line) in yielding.iter().filter(|&&(i, _)| infos[i].in_notes == notes).collect::<Vec<_>>() {
                let id = free_id(&infos[i].id, &mut used, &ctr);
                let old = std::mem::replace(&mut infos[i].id, id.clone());
                self.warn(line, WARN_DUPLICATE_ID, format!("제목 id #{old} 가 할 일 id 와 겹침 — #{id} 로 바꿈"));
            }
        }
        // 3) 번호와 목차는 문서에서 가장 높은 제목 단계를 1로 센다.
        // h1 없이 ## 부터 쓴 문서가 "0.1" 이 되지 않게 하려는 것이다(Pandoc 은 0.1 을 낸다).
        // 노트 안 제목은 drop_notes 와 상관없이 기준 단계·번호·목차 모두에서 뺀다 — 노트를 빼든 내든 목차의
        // 글자·번호·구조·id 가 같다(id 는 위 2) 에서 본문 먼저 받았다 — 노트 안에 직접 적은 {#id} 는 예외로 본문 자동 id 를 비키게 한다).
        // 노트 안 제목도 id 는 받는다(노트 칸에 그려지고 본문 제목과 겹치지 않아야 한다).
        let levels: Vec<usize> = hs.iter().map(|&h| heading_level(tree, h)).collect();
        let top = levels.iter().zip(&infos).filter(|(_, info)| !info.in_notes).map(|(&l, _)| l).min().unwrap_or(7);
        if self.meta.number_sections {
            let mut counters = [0usize; 6];
            for (info, &level) in infos.iter_mut().zip(&levels).filter(|(info, _)| !info.unnumber && !info.in_notes) {
                let d = level - top;
                counters[d] += 1;
                counters[d + 1..].fill(0);
                let parts: Vec<String> = counters[..=d].iter().map(usize::to_string).collect();
                info.number = parts.join(".");
            }
        }
        // 4) 목차 트리. toc-depth 도 같은 기준으로 센다.
        let mut flat = Vec::new();
        for (info, &level) in infos.iter().zip(&levels) {
            if info.unlisted || info.in_notes || (level - top) as i64 >= self.meta.toc_depth {
                continue;
            }
            flat.push(TocItem {
                level,
                id: info.id.clone(),
                number: info.number.clone(),
                text: info.text.clone(),
                children: Vec::new(),
            });
        }
        self.toc = build_tree(flat);
        self.headings.extend(hs.iter().copied().zip(infos));
    }

    /// 제목 class 에서 notes·speaker 를 버린다. 노트는 ::: 컨테이너만이라(transform.rs `notes`) 제목이 화면(slides.js 의 .notes
    /// 선택자)에서 노트로 분류되지 않게, drop_notes 와 상관없이 늘 뺀다. .speaker 의 경고는 노트 밖이면 speaker-exposed 가 이미 냈다
    /// (speakerexposed.rs `exposed_attrs`).
    fn drop_heading_notes(&mut self, classes: Vec<String>, line: usize) -> Vec<String> {
        let mut out = Vec::new();
        for c in classes {
            if c == "notes" {
                self.warn(line, WARN_BAD_ATTRIBUTE, "제목의 .notes 는 쓰지 않습니다 — 슬라이드 노트는 :::notes 로 씁니다");
            } else if equal_fold(c.as_bytes(), "speaker") {
                if self.speaker_pass {
                    self.warn(line, WARN_BAD_ATTRIBUTE, "제목의 .speaker 는 쓰지 않습니다");
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    /// 제목 끝의 {…} 를 읽고 인라인에서 떼어 낸다.
    /// 속성 자리가 글자 노드로만 되어 있을 때만 뗀다(속성 안에 꾸밈이 있으면 속성이 아니다).
    fn strip_heading_attrs(&mut self, tree: &mut Tree, h: NodeId, line: usize) -> Option<Attrs> {
        let seg = *tree[h].lines.last()?;
        let raw = seg.value(&self.src);
        let at = heading_attr(&raw)?;
        let a = match parse_attrs(&raw[at.clone()]) {
            Ok(a) => a,
            Err(e) => {
                self.warn(line, WARN_BAD_ATTRIBUTE, format!("제목 속성을 읽지 못해 글자로 둠: {e}"));
                return None;
            }
        };
        let cut = seg.start + at.start as isize - 1; // '{' 의 위치
        trim_inline_from(tree, h, cut, &self.src).then_some(a)
    }
}

/// 제목의 조상 중 노트 컨테이너가 있는지다 — 노트 안 인용·목록·다른 컨테이너 속 제목도 노트 안이다.
/// 판정은 transform.rs `notes` 와 같은 `is_note` 다(nodes.rs).
pub(crate) fn in_notes(tree: &Tree, h: NodeId) -> bool {
    std::iter::successors(tree.parent(h), |&p| tree.parent(p)).any(|p| container(tree, p).is_some_and(Container::is_note))
}

/// 단계 목록을 트리로 묶는다. 단계를 건너뛴 제목(h1 다음 h3)은 바로 위 제목의 자식이 된다.
fn build_tree(flat: Vec<TocItem>) -> Vec<TocItem> {
    let mut out: Vec<TocItem> = Vec::new();
    // 맨 뒤의 가지에서 단계가 더 낮은(수가 작은) 가장 깊은 제목 밑에 단다. 깊이는 제목 단계 수(6)를 넘지 않는다
    for it in flat {
        let mut at = &mut out;
        while at.last().is_some_and(|last| last.level < it.level) {
            let last = at.len() - 1;
            at = &mut at[last].children;
        }
        at.push(it);
    }
    out
}

/// parent 의 인라인 중 cut 이후를 지우고 남은 끝 공백을 뗀다.
/// cut 뒤에 글자 아닌 노드가 걸리면 아무것도 바꾸지 않고 거짓을 돌려준다.
pub(crate) fn trim_inline_from(tree: &mut Tree, parent: NodeId, cut: isize, src: &[u8]) -> bool {
    let mut c = tree.last_child(parent);
    while let Some(n) = c {
        match tree[n].text() {
            None => return false,
            Some(t) if t.segment.start < cut => break,
            Some(_) => c = tree.previous_sibling(n),
        }
    }
    while let Some(n) = tree.last_child(parent) {
        let Some(t) = tree[n].text_mut() else { break };
        if t.segment.start >= cut {
            tree.remove_child(parent, n);
            continue;
        }
        if t.segment.stop > cut {
            t.segment = t.segment.with_stop(cut);
        }
        t.segment = t.segment.trim_right_space(src);
        break;
    }
    true
}

/// GitHub(github-slugger)과 같은 규칙의 id 다: 소문자, 글자·숫자·_·- 와 공백만 남기고 공백은 - 로.
/// 공백을 몰아 쓰지 않는 것까지 같다("a - b" → "a---b").
fn slug(s: &[u8]) -> String {
    let lower = to_lower(s);
    let keep = |c: char| match c {
        ' ' => Some('-'),
        '-' | '_' => Some(c),
        _ => (is_letter(c) || is_number(c) || is_mark(c)).then_some(c),
    };
    runes(&lower).filter_map(|(_, c, _)| keep(c)).collect()
}

/// 인라인의 글자만 모은다. 코드 글자는 넣고, raw HTML 과 이미지 대체 글은 뺀다(GitHub 의 textContent 와 같게).
pub(crate) fn plain_text(tree: &Tree, n: NodeId, src: &[u8]) -> Vec<u8> {
    inline_text(tree, n, src, false, false)
}

/// 이미지 n 의 대체 글이다. [`plain_text`] 와 같되 설명 안에 든 이미지의 설명도 넣는다(CommonMark).
pub(crate) fn alt_text(tree: &Tree, n: NodeId, src: &[u8]) -> Vec<u8> {
    inline_text(tree, n, src, false, true)
}

/// [`plain_text`] 의 몸이다. first_line 이면 첫 줄바꿈(부드러운·강제)에서 멈춘다 — 할 일 모음의 첫 줄 글(todos.rs).
/// images 이면 안에 든 이미지의 대체 글도 넣는다.
pub(crate) fn inline_text(tree: &Tree, n: NodeId, src: &[u8], first_line: bool, images: bool) -> Vec<u8> {
    let mut b = Vec::new();
    let mut w = Walk::new(n);
    let mut status = WalkStatus::Continue;
    while let Some((c, entering)) = w.next(tree, status) {
        status = WalkStatus::Continue;
        if !entering {
            continue;
        }
        let node = &tree[c];
        match &node.data {
            NodeData::Text(t) => {
                let v = t.segment.value(src);
                if node.raw {
                    b.extend_from_slice(&v);
                } else {
                    b.extend(inline_value(&v));
                }
                if t.soft_line_break || t.hard_line_break {
                    if first_line {
                        break;
                    }
                    b.push(b' ');
                }
            }
            NodeData::String { value, .. } => b.extend_from_slice(value),
            NodeData::AutoLink(a) => {
                b.extend_from_slice(&a.label(src));
                status = WalkStatus::SkipChildren;
            }
            NodeData::RawHtml(_) => status = WalkStatus::SkipChildren,
            NodeData::Link(_) if node.kind() == NodeKind::IMAGE && c != n && !images => status = WalkStatus::SkipChildren,
            _ => {
                if let Some(m) = node.ext::<MathInline>() {
                    b.extend_from_slice(&m.tex);
                }
            }
        }
    }
    cat![trim_space(&b)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attr_range() {
        for (s, want) in [
            ("제목 {#a}", Some("#a")),
            ("제목 {#a} \t", Some("#a")),
            ("{.b}", Some(".b")),
            ("제목{#a}", None),
            ("제목 {#a}\n", None),
            ("제목 {a{b}", None),
            ("제목 {a {b}", Some("b")),
            ("제목 {a}}", None),
            ("", None),
            ("}", None),
        ] {
            assert_eq!(heading_attr(s.as_bytes()).map(|r| &s[r]), want, "{s:?}");
        }
    }

    #[test]
    fn tree_like_go() {
        let flat = [3, 1, 3, 2, 2, 4, 1].map(|level| TocItem { level, ..TocItem::default() }).to_vec();
        fn show(items: &[TocItem]) -> String {
            items.iter().map(|it| format!("{}({})", it.level, show(&it.children))).collect()
        }
        assert_eq!(show(&build_tree(flat)), "3()1(3()2()2(4()))1()");
    }
}
