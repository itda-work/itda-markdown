//! Go 판 `mdoc` 을 옮긴 것. Go 파일 하나가 같은 이름의 모듈 하나다(`mdoc/chart.go` → `chart.rs`).

mod attrs;
mod block;
pub mod chart;
#[cfg(test)]
mod charthtml_test;
pub mod chartscatter;
pub mod chartsvg;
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
mod footnote_spans;
mod gomath;
pub mod gotext;
mod headings;
mod highlight;
mod imagebox;
mod indentclose;
pub mod inherit;
pub mod kpi;
mod linkclose;
mod linkify;
pub mod liststyle;
mod math;
mod mathscan;
mod mdoc;
pub mod meta;
pub mod metavalues;
mod nesting;
#[cfg(test)]
mod nesting_test;
mod nodes;
mod notes_at;
mod notes_slot;
#[cfg(test)]
mod pandoc_test;
mod pitfall;
mod refscope;
mod render;
mod replace_spot;
#[cfg(test)]
mod samples;
pub mod schema;
pub mod severity;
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
#[cfg(test)]
mod textprop_test;
mod todos;
mod transform;
pub mod typo;
mod urls;
mod wbformat;
mod youtube;

pub use attrs::css_length;
pub use block::{InsertSpot, TopBlock, chart_number, escape_cell, insert_fits_at, insert_spot_at, insert_text, top_block_at};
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
pub use notes_at::{Notes, notes_at};
pub use notes_slot::{NoteSlot, note_slot_at};
pub use render::{EditorCodeBlock, EditorCodeLine, EditorCodeToken, render_toc};
pub use replace_spot::{chart_values, replace_fits_at};
pub use speaker::{MAX_SPEAKER_BYTES_PER_DOC, SpeakerNote};
pub use table::{Table, TableText, TableTooBig, format_cell, format_table, table_at, transpose_table, write_table};
pub use tabtable::{TabTableError, tab_block_at, tab_paste_spot, tab_table};
pub use todos::Todo;
pub use wbformat::{WB_FORMAT_MAX_BYTES, WbFormatError, WbFormatResult, WbSpan, wb_format};
