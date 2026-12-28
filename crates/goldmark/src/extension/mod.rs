//! 확장. goldmark `extension/` 가운데 mdoc 이 쓰는 것을 옮겼다.

mod definition_list;
mod footnote;
mod linkify;
mod strikethrough;
mod table;
mod task_list;

pub use definition_list::{DefinitionDescriptionParser, DefinitionList, DefinitionListParser};
pub use footnote::{Footnote, FootnoteBlockParser, FootnoteParser, IdPrefix};
pub use linkify::{Linkify, LinkifyParser};
pub use strikethrough::{Strikethrough, StrikethroughParser};
pub use table::{CellAlignMethod, Table, TableTransformer};
pub use task_list::{TaskCheckBoxParser, TaskList};

use crate::{Builder, Extender};

/// 자동 링크·표·취소선·할 일(goldmark 의 `extension.GFM`).
pub struct Gfm;

impl Extender for Gfm {
    fn extend(&self, b: &mut Builder) {
        Linkify::default().extend(b);
        Table::default().extend(b);
        Strikethrough.extend(b);
        TaskList.extend(b);
    }
}
