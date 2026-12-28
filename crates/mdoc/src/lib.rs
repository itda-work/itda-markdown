//! Go 판 `mdoc` 을 옮긴 것. Go 파일 하나가 같은 이름의 모듈 하나다(`mdoc/chart.go` → `chart.rs`).
//!
//! 아직 옮기지 않은 갈래의 자리는 `later.rs` 에 모아 두었다.
// 부르는 쪽(변환·코드 블록·자리 찾기)이 다 들어올 때까지만 둔다.
#![allow(dead_code)]

mod attrs;
mod cjk;
mod cjk_ranges;
#[cfg(test)]
mod codecases;
mod codecols;
mod codedim;
mod codehl;
mod codemark;
mod codenonumber;
mod codesrc;
mod codetitle;
mod container;
mod containernames;
mod diagram;
mod diagramsize;
mod doc;
mod fence;
mod gotext;
mod headings;
mod highlight;
mod imagebox;
mod indentclose;
pub mod inherit;
mod later;
mod linkclose;
mod linkify;
pub mod liststyle;
mod math;
mod mathscan;
mod mdoc;
pub mod meta;
pub mod metavalues;
mod nesting;
mod nodes;
mod pitfall;
mod refscope;
mod render;
#[cfg(test)]
mod samples;
pub mod schema;
pub mod severity;
mod slidescale;
mod speaker;
mod speakerexposed;
mod state;
mod table;
mod tables;
mod tablewords;
mod todos;
mod transform;
pub mod typo;
mod urls;
mod wbformat;
mod youtube;

pub use codesrc::{
    CODE_SRC_EXTS, CodeSource, IncludeError, IncludeKind, MAX_INCLUDE_BYTES, check_include_path, code_src_error_code,
    code_src_paths,
};
pub use containernames::CONTAINER_NAMES;
pub use doc::{CodeInfo, DiagramPic, Doc, HeadingInfo, ImageInfo, ImageKind};
pub use headings::TocItem;
pub use indentclose::Fix;
pub use inherit::FolderMeta;
pub use mdoc::*;
pub use meta::{CodeMeta, Meta, MetaField, SlidesMeta};
pub use nesting::{EXPOSED_NOTICE, MAX_NESTING_DEPTH, WITHHELD_NOTICE};
pub use render::{EditorCodeBlock, EditorCodeLine, EditorCodeToken, render_toc};
pub use speaker::{MAX_SPEAKER_BYTES_PER_DOC, SpeakerNote};
pub use table::{Table, TableText, TableTooBig, format_cell, format_table, table_at, transpose_table, write_table};
pub use wbformat::{WB_FORMAT_MAX_BYTES, WbFormatError, WbFormatResult, WbSpan, wb_format};
