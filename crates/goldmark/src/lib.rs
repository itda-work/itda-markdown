//! CommonMark·GFM 파서와 HTML 렌더러. goldmark v1.8.6(Go, MIT)을 옮겼다.
//!
//! 구조와 확장을 끼우는 법은 이 크레이트의 `README.md` 에 있다.
//!
//! ```
//! use goldmark::{Markdown, extension::Strikethrough};
//!
//! let md = Markdown::builder().with(&Strikethrough).build();
//! assert_eq!(md.convert(b"~~a~~ *b*").unwrap(), b"<p><del>a</del> <em>b</em></p>\n");
//! ```

pub mod ast;
pub mod extension;
pub mod html;
pub mod parser;
pub mod renderer;
pub mod store;
pub mod text;
pub mod util;

/// 자동 링크의 정규식([`extension::Linkify`])에 쓰는 크레이트.
pub use regex;

use parser::{Context, Parser};
use renderer::Renderer;
use text::SourceReader;

/// 파서와 렌더러의 구성. 확장은 둘 다 고칠 수 있다.
#[derive(Default)]
pub struct Builder {
    pub parser: parser::Config,
    pub renderer: renderer::Config,
}

/// 확장 묶음.
pub trait Extender {
    fn extend(&self, b: &mut Builder);
}

impl Builder {
    /// 확장을 더한다.
    pub fn with(mut self, e: &dyn Extender) -> Self {
        e.extend(&mut self);
        self
    }

    pub fn build(self) -> Markdown {
        Markdown { parser: Parser::new(self.parser), renderer: Renderer::new(self.renderer) }
    }
}

/// 조립한 파서와 렌더러. 여러 문서에 다시 쓸 수 있다.
pub struct Markdown {
    pub parser: Parser,
    pub renderer: Renderer,
}

impl Markdown {
    /// CommonMark 파서들과 HTML 렌더러(우선순위 1000)가 든 구성.
    pub fn builder() -> Builder {
        let mut b = Builder::default();
        b.renderer.add_node_renderer(html::HtmlRenderer, 1000);
        b
    }

    /// 글을 HTML 로 바꾼다. 트리를 보거나 상태를 주려면 [`Parser::parse`] 와 [`Renderer::render`] 를 따로 부른다.
    pub fn convert(&self, source: &[u8]) -> Result<Vec<u8>, renderer::Error> {
        let mut cx = Context::new();
        let doc = self.parser.parse(&mut SourceReader::new(source), &mut cx)?;
        let mut out = Vec::with_capacity(source.len() * 2);
        self.renderer.render(&mut out, source, &mut cx.tree, doc)?;
        Ok(out)
    }
}
