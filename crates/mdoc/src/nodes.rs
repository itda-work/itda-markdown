//! 이 크레이트가 더하는 노드. 모두 렌더러(render.rs)가 그린다.
//!
//! 종류는 `static` 의 [`ExtKind`], 자료는 [`Tree::ext`] 로 꺼내는 타입이다. 자료가 없는 종류는 `()` 를 단다.

use goldmark::ast::{ExtKind, NodeId, NodeType, Tree};

use crate::attrs::Attrs;
use crate::speaker::LineCut;
use crate::state::State;

pub static CONTAINER: ExtKind = ExtKind::new("Container");
pub static ALERT: ExtKind = ExtKind::new("Alert");
/// 알림 표시와 같은 줄에 적은 제목이다(> [!NOTE] 제목). Alert 의 첫 자식이고, 자식은 그 줄의 인라인이다(서식이 산다).
/// 제목이 없는 알림에는 이 노드가 없다. 종류 이름(참고·팁 …)은 여기 들지 않는다 — 렌더가 붙인다.
pub static ALERT_HEADING: ExtKind = ExtKind::new("AlertHeading");
pub static FIGURE: ExtKind = ExtKind::new("Figure");
/// 그림 바로 다음의 Figure: 문단이다(1.7). 그림의 마지막 자식으로 옮겨 `<figcaption>` 이 된다 —
/// 인라인 서식을 살리는 것은 TableCaption 과 같은 꼴이다.
pub static FIGURE_CAPTION: ExtKind = ExtKind::new("FigureCaption");
/// 쪽 나눔이다(1.4). 세 가지 표기가 모두 이것이 된다.
pub static PAGE_BREAK: ExtKind = ExtKind::new("PageBreak");
/// `[TOC]` 자리다(1.8). 그릴 때 목차를 채운다.
pub static TOC_NAV: ExtKind = ExtKind::new("TOCNav");
/// 빈 `:::todos` 자리다(todos.rs). 그릴 때 남은 할 일 모음을 채운다.
pub static TODOS_NAV: ExtKind = ExtKind::new("TodosNav");
/// 표 바로 다음의 Table: 문단이다(1.7). 표의 첫 자식으로 옮겨 `<caption>` 이 된다.
pub static TABLE_CAPTION: ExtKind = ExtKind::new("TableCaption");
/// 한 줄 문단 ". . ." 이다(1.12, Pandoc 의 멈춤). 발표에서는 그 자리에서 멈추고(다음 누름에 뒤가 나타난다),
/// 문서(A4)에서는 사라진다(화면이 쪽 나눔 전에 뺀다 — 숨김 클래스만으로는 쪽 맨 위 여백 규칙이 어긋난다).
pub static PAUSE: ExtKind = ExtKind::new("Pause");
/// 형광펜 ==글== 이다(인라인, cjk.rs). raw `<mark>글</mark>` 과 같은 `<mark>…</mark>` 로 그린다. 자식은 감싼 인라인이다.
/// raw `<mark>` 는 이 노드가 아니라 짝 맞춘 RawHTML 둘로 남는다([`Doc::raw_tag`](crate::doc::Doc::raw_tag)).
pub static MARK: ExtKind = ExtKind::new("Mark");
/// 글 안 수식(인라인, [`MathInline`](crate::math::MathInline)).
pub static MATH_INLINE: ExtKind = ExtKind::new("MathInline");
/// 블록 수식([`MathBlock`](crate::math::MathBlock)).
pub static MATH_BLOCK: ExtKind = ExtKind::new("MathBlock");

/// 자료가 없는 우리 블록을 만든다.
pub(crate) fn new_plain(tree: &mut Tree, kind: &ExtKind) -> NodeId {
    tree.new_ext(kind, NodeType::Block, false, ())
}

/// `:::` 로 연 블록이다(1.5). 안은 보통의 마크다운이다.
#[derive(Debug, Default)]
pub struct Container {
    pub name: Vec<u8>,
    pub attrs: Attrs,
    /// column 의 width — 길이 형식을 통과한 CSS 값
    pub width: String,
    /// 닫는 줄로 닫혔는지다. 거짓이면 문서(또는 바깥 블록) 끝에서 닫힌 것이다.
    pub(crate) closed: bool,
    /// 넘긴 닫는 줄을 표시로 받아(container.rs `open`) 다음 줄에서 닫힌다는 것이다.
    pub(crate) close_next: bool,
    /// 닫는 줄의 원문 줄(1부터)이다. 닫는 줄로 닫히지 않았으면 0.
    pub(crate) end_line: usize,
    /// 발표자 노트(`:::speaker`·`{.speaker}`)인지다. 여는 줄에서 정하고(container.rs `open`), 노트 정리(transform.rs `notes`)가
    /// 이름을 notes 로 바꾼 뒤에도 남는다. `inner_end`·`cuts` 는 발표자 노트만 채운다 — 안쪽 끝 줄과 `continue_block` 이 받은
    /// 줄마다의 자리(speaker.rs).
    pub(crate) speaker: bool,
    pub(crate) inner_end: usize,
    pub(crate) cuts: Vec<LineCut>,
}

impl Container {
    /// 컨테이너 div 에 붙는 class — 이름, 그다음 속성의 class. 렌더와 노트 판정이 같은 값을 쓴다.
    pub fn classes(&self) -> Vec<&[u8]> {
        let name = (!self.name.is_empty()).then_some(self.name.as_slice());
        name.into_iter().chain(self.attrs.classes.iter().map(String::as_bytes)).collect()
    }

    /// 노트인지다 — 슬라이드 노트(class notes)와 발표자 노트(class speaker). 노트 판정은 모두 이 함수로 한다.
    /// 둘이 겹치면 발표자 노트다(speaker 칸).
    pub fn is_note(&self) -> bool {
        self.speaker || self.name == b"notes" || self.attrs.has("notes")
    }
}

/// `n` 이 컨테이너면 그 자료.
pub(crate) fn container(tree: &Tree, n: NodeId) -> Option<&Container> {
    tree.ext(n)
}

impl State {
    /// 컨테이너 n 을 경고 문구에 쓰는 이름이다. 발표자 노트의 여는 줄에 적은 다른 이름과, 노트의 이름을 잘못 적은 것
    /// (:::speaker첫말 — `missed_speaker`)은 옮기지 않는다.
    pub(crate) fn label(&self, n: &Container) -> Vec<u8> {
        if n.speaker {
            return b"speaker".to_vec();
        }
        if n.name.is_empty() || self.missed_speaker(n) {
            return "{…}".into();
        }
        n.name.clone()
    }
}

/// GFM 알림 > [!NOTE] 이다(1.6). 원래 blockquote 의 자식을 그대로 가진다 — 표시 줄에 제목이 있으면 그 앞에
/// AlertHeading 하나가 온다.
#[derive(Debug)]
pub struct Alert {
    /// note · tip · important · warning · caution · todo · question
    pub alert_type: &'static str,
}

/// 알림의 제목 노드다.
pub fn alert_heading(tree: &Tree, alert: NodeId) -> Option<NodeId> {
    tree.first_child(alert).filter(|&c| tree.kind(c) == ALERT_HEADING.kind())
}

/// 이미지 하나만 있는 문단이다(1.7). 자식은 원래 문단의 인라인이고, 그림 바로 다음의
/// Figure: 문단이 FigureCaption 자식으로 옮겨 온다.
#[derive(Debug, Default)]
pub struct Figure {
    /// 이미지 title. FigureCaption 자식이 없을 때만 figcaption 이 된다
    pub caption: Vec<u8>,
}
