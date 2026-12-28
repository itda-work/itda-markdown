//! 렌더러 틀. goldmark `renderer/renderer.go` 를 옮겼다. 종류마다의 HTML 은 [`crate::html`] 과 확장에 있다.

use crate::ast::{NodeId, NodeKind, Tree, Walk, WalkStatus};
use crate::parser::Prioritized;

/// 렌더러가 낸 오류. 내장 렌더러는 오류를 내지 않는다.
pub type Error = Box<dyn std::error::Error>;

/// 노드 종류 몇 개를 그린다.
pub trait NodeRenderer {
    fn kinds(&self) -> Vec<NodeKind>;
    /// 노드에 들어갈 때와 나올 때 부른다. 자식을 스스로 그렸으면 들어갈 때 [`WalkStatus::SkipChildren`] 을 낸다(나올 때도 불린다).
    fn render(&self, node: NodeId, entering: bool, cx: &mut RenderContext<'_>) -> Result<WalkStatus, Error>;
}

/// 모든 노드 렌더러가 함께 보는 옵션.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// `<br />` 처럼 닫는다.
    pub xhtml: bool,
    /// 원문 HTML 과 위험한 주소(`javascript:` 등)를 그대로 낸다.
    pub allow_unsafe: bool,
}

/// 렌더러 구성.
#[derive(Default)]
pub struct Config {
    pub node_renderers: Vec<Prioritized<dyn NodeRenderer>>,
    pub options: Options,
}

impl Config {
    /// 같은 종류를 여럿이 그리면 우선순위 수가 작은 것이 그린다.
    pub fn add_node_renderer(&mut self, r: impl NodeRenderer + 'static, priority: i32) {
        self.node_renderers.push(Prioritized::new(Box::new(r), priority));
    }
}

/// 조립한 렌더러. 여러 문서에 다시 쓸 수 있다.
pub struct Renderer {
    renderers: Vec<Box<dyn NodeRenderer>>,
    /// 종류의 번호마다 그릴 렌더러.
    by_kind: Vec<Option<usize>>,
    options: Options,
}

/// 노드 렌더러가 받는 것.
pub struct RenderContext<'a> {
    pub out: &'a mut Vec<u8>,
    pub source: &'a [u8],
    pub tree: &'a mut Tree,
    pub options: Options,
    renderer: &'a Renderer,
}

impl RenderContext<'_> {
    pub fn push(&mut self, s: impl AsRef<[u8]>) {
        self.out.extend_from_slice(s.as_ref());
    }

    /// 다른 노드를 지금 자리에 그린다. 노드 렌더러 안에서 부르므로 깊이만큼 호출 스택을 쓴다.
    pub fn render(&mut self, node: NodeId) -> Result<(), Error> {
        let mut w = Walk::new(node);
        let mut status = WalkStatus::Continue;
        while let Some((n, entering)) = w.next(self.tree, status) {
            status = match self.renderer.by_kind.get(self.tree.kind(n).index()) {
                Some(&Some(r)) => self.renderer.renderers[r].render(n, entering, self)?,
                _ => WalkStatus::Continue,
            };
        }
        Ok(())
    }
}

impl Renderer {
    pub fn new(config: Config) -> Self {
        let mut list = config.node_renderers;
        list.sort_by_key(|p| p.priority);
        let mut by_kind = Vec::new();
        for (i, p) in list.iter().enumerate() {
            for kind in p.value.kinds() {
                if by_kind.len() <= kind.index() {
                    by_kind.resize(kind.index() + 1, None);
                }
                by_kind[kind.index()].get_or_insert(i);
            }
        }
        Self { renderers: list.into_iter().map(|p| p.value).collect(), by_kind, options: config.options }
    }

    /// `node` 와 그 자손을 `out` 뒤에 그린다. 문서의 일부만 그려도 된다.
    ///
    /// 렌더러가 트리를 고칠 수 있다(표의 정렬을 `style` 속성으로 다는 것 등).
    pub fn render(&self, out: &mut Vec<u8>, source: &[u8], tree: &mut Tree, node: NodeId) -> Result<(), Error> {
        RenderContext { out, source, tree, options: self.options, renderer: self }.render(node)
    }
}
