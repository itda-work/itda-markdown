//! Go 판 `mdoc` 을 옮긴 것. Go 파일 하나가 같은 이름의 모듈 하나다(`mdoc/chart.go` → `chart.rs`).
//!
//! 아직 옮기지 않은 갈래의 자리는 `later.rs` 에 모아 두었다.
// 부르는 쪽(변환·코드 블록·자리 찾기)이 다 들어올 때까지만 둔다.
#![allow(dead_code)]

mod attrs;
mod block;
mod cjk;
mod cjk_ranges;
mod container;
mod containernames;
mod diagram;
mod diagramsize;
mod doc;
mod fence;
mod footnote_spans;
mod gotext;
mod headings;
mod imagebox;
mod indentclose;
mod later;
mod linkclose;
mod linkify;
mod math;
mod mathscan;
mod mdoc;
mod nesting;
mod nodes;
mod notes_at;
mod notes_slot;
mod pitfall;
mod refscope;
mod render;
mod replace_spot;
#[cfg(test)]
mod samples;
mod slidescale;
mod speaker;
mod speakerexposed;
#[cfg(test)]
mod spot_samples;
mod state;
mod table;
mod tables;
mod tablewords;
mod tabtable;
mod todos;
mod transform;
mod urls;
mod youtube;

pub use block::{InsertSpot, TopBlock, escape_cell, insert_fits_at, insert_spot_at, insert_text, top_block_at};
pub use containernames::CONTAINER_NAMES;
pub use doc::{CodeInfo, DiagramPic, Doc, HeadingInfo, ImageInfo, ImageKind};
pub use headings::TocItem;
pub use indentclose::Fix;
pub use later::{CodeMeta, FolderMeta, Meta, MetaField, SlidesMeta};
pub use mdoc::*;
pub use nesting::{EXPOSED_NOTICE, MAX_NESTING_DEPTH, WITHHELD_NOTICE};
pub use notes_at::{Notes, notes_at};
pub use notes_slot::{NoteSlot, note_slot_at};
pub use render::{EditorCodeBlock, EditorCodeLine, EditorCodeToken, render_toc};
pub use replace_spot::replace_fits_at;
pub use speaker::{MAX_SPEAKER_BYTES_PER_DOC, SpeakerNote};
pub use table::{Table, TableText, TableTooBig, format_cell, format_table, table_at, transpose_table, write_table};
pub use tabtable::{TabTableError, tab_block_at, tab_paste_spot, tab_table};
