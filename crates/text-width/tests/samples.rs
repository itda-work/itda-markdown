//! `porting/edges` 의 표본(go-runewidth·uax29 의 답)과 견준다.

use port_samples::{Sample, check, json, text};

fn arg(s: &Sample) -> String {
    text(&s.args[0]).expect("UTF-8")
}

#[test]
fn widths() {
    check("runewidth.StringWidth", |s| json!([text_width::str_width(&arg(s))]));
}

#[test]
fn clusters() {
    check("uax29.Graphemes", |s| json!([text_width::graphemes(&arg(s)).collect::<Vec<_>>()]));
}
