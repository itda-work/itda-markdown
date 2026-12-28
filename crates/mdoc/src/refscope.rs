//! 노트 안 참조 정의의 범위.
//!
//! goldmark 은 링크·그림 참조 정의(`[이름]: 주소 "제목"`)를 블록 파싱 중 문단이 닫힐 때 문서 전역에 넣고, 인라인 파싱 때 `]` 에서
//! 찾는다. 그래서 :::notes 안의 정의가 노트 밖 참조에 쓰여 그 제목이 본문 그림 캡션·링크 title 로 옮겨 가고, 파싱 뒤에 노트 자식을 지우는
//! drop_notes 로는 이미 풀린 글을 지우지 못한다.
//!
//! 그래서 찾는 곳을 갈아 끼워([`ScopedReferences`]) 정의마다 출처 — 그 정의 문단의 가장 가까운 노트 컨테이너(없으면 문서) — 를 남기고, 참조를
//! 찾을 때 참조 자리에서 보이는 정의만 쓴다. 노트 안 정의는 그 노트(안쪽 노트 포함) 안의 참조에만 보이고, 노트 밖 정의는 어디서나 보인다.
//! 이름이 같은 정의가 여럿이면 보이는 것 가운데 먼저 적은 것이다. 노트 밖 참조가 노트 안 정의에만 맞으면
//! 정의가 없을 때처럼 글자로 두고 경고(note-ref-scope)한다. 노트를 싣든 빼든 같은 판정이다.

use std::collections::{HashMap, HashSet};

use goldmark::ast::{NodeId, Tree};
use goldmark::parser::{Context, InlineParser, ParagraphTransformer, Reference, References};
use goldmark::text::{BlockReader, Reader, SourceReader};

use crate::gotext::cat;
use crate::mdoc::WARN_NOTE_REF_SCOPE;
use crate::nodes::{Container, container};
use crate::state::Shared;

/// 파싱 하나의 정의와 지금 자리다. `Context::store` 에 있다.
#[derive(Default)]
struct RefScope {
    /// 정규 키 → 적은 차례의 정의와 출처. 출처가 `None` 이면 문서(어디서나 보인다)
    defs: HashMap<Vec<u8>, Vec<(Reference, Option<NodeId>)>>,
    /// 지금 정의를 읽는 문단의 가장 가까운 노트다([`RefScopeMarker`] 가 LinkReference 변환기 바로 앞에서 정한다)
    def_scope: Option<NodeId>,
    /// 지금 인라인 파싱 중인 `]` 의 블록과 줄이다([`RefScopeProbe`] 가 링크 파서 바로 앞에서 정한다)
    use_node: Option<NodeId>,
    use_line: usize,
    warned: HashSet<(usize, Vec<u8>)>,
}

/// 참조 정의에 출처를 다는 [`References`] 다(nesting.rs `parse_guarded` 가 파싱마다 새로 만든다).
pub(crate) struct ScopedReferences {
    pub st: Shared,
}

impl References for ScopedReferences {
    fn add(&self, key: Vec<u8>, reference: Reference, cx: &mut Context) {
        let scope = cx.store.entry::<RefScope>();
        scope.defs.entry(key).or_default().push((reference, scope.def_scope));
    }

    /// 지금 참조 자리(`use_node`)에서 보이는 정의 가운데 먼저 적은 것이다.
    fn find(&self, key: &[u8], cx: &mut Context) -> Option<Reference> {
        let scope = cx.store.entry::<RefScope>();
        let list = scope.defs.get(key)?;
        let visible = |d: &Option<NodeId>| d.is_none_or(|d| ancestors(&cx.tree, scope.use_node).any(|n| n == d));
        if let Some((r, _)) = list.iter().find(|(_, d)| visible(d)) {
            return Some(r.clone());
        }
        if scope.warned.insert((scope.use_line, key.to_vec())) {
            let msg = cat![
                "참조 [",
                list[0].0.label,
                "] 의 정의가 슬라이드 노트 안에만 있어 쓰지 않음 — 노트 안 정의는 그 노트 안에서만 씁니다(본문에서 쓰려면 정의를 노트 밖에)"
            ];
            self.st.borrow_mut().warn(scope.use_line, WARN_NOTE_REF_SCOPE, msg);
        }
        None
    }
}

/// n 과 그 조상들.
fn ancestors(tree: &Tree, n: Option<NodeId>) -> impl Iterator<Item = NodeId> + '_ {
    std::iter::successors(n, |&n| tree.parent(n))
}

/// LinkReference 변환기(100) 바로 앞에서 그 문단의 노트를 적어 두는 문단 변환기다. 문단은 바꾸지 않는다.
/// 노트 판정은 transform.rs `notes`·headings.rs `in_notes` 와 같은 `is_note` 다 — 파싱 중이라 이름이 아직 정리되기 전이어도 같다.
pub(crate) struct RefScopeMarker;

impl ParagraphTransformer for RefScopeMarker {
    fn name(&self) -> &'static str {
        "RefScopeMarker"
    }

    fn transform(&self, node: NodeId, _reader: &mut SourceReader<'_>, cx: &mut Context) {
        let is_note = |&n: &NodeId| container(&cx.tree, n).is_some_and(Container::is_note);
        let scope = ancestors(&cx.tree, Some(node)).find(is_note);
        cx.store.entry::<RefScope>().def_scope = scope;
    }
}

/// 링크 파서(200)·`LinkCloserGuard`(199)보다 앞에서 `]` 의 블록과 줄을 적어 두는 인라인 파서다. 아무것도 읽지 않는다.
pub(crate) struct RefScopeProbe {
    pub st: Shared,
}

impl InlineParser for RefScopeProbe {
    fn name(&self) -> &'static str {
        "RefScopeProbe"
    }

    fn trigger(&self) -> &[u8] {
        b"]"
    }

    fn parse(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        let scope = cx.store.entry::<RefScope>();
        scope.use_node = Some(parent);
        scope.use_line = self.st.borrow().lines.line(block.peek_line().1.start);
        None
    }
}
