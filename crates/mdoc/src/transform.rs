//! goldmark 가 만든 AST 를 문법에 맞게 고친다.

use goldmark::ast::{NodeData, NodeId, NodeKind, NodeType, Tree};

use crate::gotext::trim_space;
use crate::imagebox::{BoxAt, BoxSides};
use crate::state::State;
use crate::urls::UrlKind;
use crate::youtube::YtVideo;

/// 그림 하나의 판정이다.
#[derive(Clone, Debug, Default)]
pub(crate) struct ImageInfo {
    pub kind: UrlKind,
    pub width: String,
    // 슬라이드 그림 배치: place 는 "" · "fit" · "left" · "right" · "full"(배경), fill 은 .fill(분할 패널·배경을 cover 로),
    // split 은 그림:글 비율(`SPLIT_RATIOS` 의 값, ""이면 1:1). no_alt 는 alt 가 Deckset 배치 키워드였다는 것 — 대체 글 대신 배치 지시라
    // alt 를 비운다.
    pub place: &'static str,
    pub fill: bool,
    pub split: &'static str,
    pub no_alt: bool,
    /// 목적지가 YouTube 동영상 주소인 그림이다(youtube.rs) — 대표 그림 + 링크 블록으로 낸다. 링크 안의 그림은 아니다(사용자 링크가 이긴다).
    pub yt: Option<YtVideo>,
    // 그림 여백(imagebox.rs): 처음엔 이미지 속성의 변, `image_boxes` 뒤에는 문서 값과 합친 변이다. box_at 은 변수를 다는
    // 자리 — 없으면 여백을 내지 않는다.
    pub margin: BoxSides,
    pub padding: BoxSides,
    pub box_at: Option<BoxAt>,
    /// 슬라이드의 분할 패널·배경 자리를 가진 그림이다(`slide_splits` 가 맨 위 블록에 data-slide-panel·data-slide-bg 를 단 것).
    pub slot: bool,
}

/// 링크 하나의 판정이다.
#[derive(Clone, Debug)]
pub(crate) struct LinkInfo {
    pub kind: UrlKind,
    pub href: Vec<u8>,
}

impl State {
    /// 순서가 뜻을 가진다. 아직 비어 있다 — 노드를 그대로 둔다.
    pub(crate) fn transform(&mut self, _tree: &mut Tree, _doc: NodeId) {
        crate::later::todo("변환");
    }

    /// 블록이 시작하는 원문 줄이다. 정의 목록처럼 노드 위치가 첫 자식보다 뒤인 경우가 있어 자식까지 본다.
    pub(crate) fn block_line(&self, tree: &Tree, n: NodeId) -> usize {
        let chain = std::iter::successors(Some(n), |&n| tree.first_child(n));
        let best = chain.take_while(|&c| tree[c].node_type() == NodeType::Block).map(|c| tree.pos(c)).filter(|p| *p >= 0).min();
        self.lines.line(best.unwrap_or(-1))
    }

    pub(crate) fn raw_value(&self, tree: &Tree, n: NodeId) -> Vec<u8> {
        if let NodeData::RawHtml(segs) = &tree[n].data { goldmark::text::lines_value(segs, &self.src) } else { Vec::new() }
    }
}

fn inside(tree: &Tree, n: NodeId, kind: NodeKind) -> bool {
    std::iter::successors(tree.parent(n), |&p| tree.parent(p)).any(|p| tree.kind(p) == kind)
}

/// 그림이 다른 이미지의 alt 안에 있는지다 — 그런 그림은 HTML 에 나가지 않는다(렌더는 바깥 이미지의 자식을 걷지 않고,
/// 바깥 이미지의 alt 를 만들 때도 건너뛴다 — headings.rs `inline_text`).
pub(crate) fn in_image(tree: &Tree, n: NodeId) -> bool {
    inside(tree, n, NodeKind::IMAGE)
}

/// n 의 자식 가운데 빈 글자가 아닌 것이 하나뿐이면 그것이다.
pub(crate) fn sole_child(tree: &Tree, n: NodeId, src: &[u8]) -> Option<NodeId> {
    let blank = |k: NodeId| tree[k].text().is_some_and(|t| trim_space(&t.segment.value(src)).is_empty());
    let mut rest = tree.children(n).filter(|&k| !blank(k));
    rest.next().filter(|_| rest.next().is_none())
}
