//! 자리 찾기를 Go 판과 견준다 — 앱이 이 결과로 사용자의 원문을 고치므로 글의 모든 줄에서 본다.
//!
//! 정답은 `porting/samples` 의 표본과, 글마다 모든 줄에서 부른 결과의 지문(`porting/spotgen`)이다. 아직 옮기지 않은 길(머리말)에 닿은
//! 글은 견주지 않고 센다.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use port_samples::{Sample, Value, bytes, diff, from_bytes, json, load};

use crate::later::take_todo;
use crate::mdoc::normalize;
use crate::{
    InsertSpot, escape_cell, insert_fits_at, insert_spot_at, insert_text, note_slot_at, notes_at, replace_fits_at,
    tab_paste_spot, top_block_at,
};

// ---- 표본(porting/samples)

fn int(v: &Value) -> isize {
    v.as_i64().expect("정수") as isize
}

/// Go 의 구조체 꼴 — 0 값인 칸은 뺀다.
fn object(cells: &[(&str, Value)]) -> Value {
    let zero = |v: &Value| matches!(v, Value::Null | Value::Bool(false)) || v == &json!(0) || v == &json!("");
    Value::Object(cells.iter().filter(|(_, v)| !zero(v)).map(|(k, v)| ((*k).to_owned(), v.clone())).collect())
}

fn spot(s: InsertSpot) -> Value {
    match s {
        Ok(line) => json!([{ "Line": line }, true]),
        Err(kind) => json!([object(&[("Kind", kind.into())]), false]),
    }
}

/// 표본마다 call 의 결과를 견준다. fix 는 아직 없는 칸을 표본에서 뺀다. 결과는 견준 수와 아직인 수다.
fn check(func: &str, fix: impl Fn(&mut Value), call: impl Fn(&Sample) -> Value) -> (usize, usize) {
    let (mut same, mut later, mut bad) = (0, 0, Vec::new());
    for mut s in load(func) {
        take_todo();
        let got = call(&s);
        if !take_todo().is_empty() {
            later += 1;
            continue;
        }
        fix(&mut s.out);
        match diff(&s.out, &got) {
            None => same += 1,
            Some(d) => bad.push(format!("{} {:?}\n  {d}", s.id, s.from.first())),
        }
    }
    println!("{func}: {same}개 같음, 아직 {later}개");
    assert!(bad.is_empty(), "{func}: {}개가 다름\n{}", bad.len(), bad[..bad.len().min(10)].join("\n"));
    (same, later)
}

#[test]
fn matches_samples() {
    let arg = |s: &Sample, i: usize| bytes(&s.args[i]);
    let none = |_: &mut Value| {};
    let mut total = (0, 0);
    let mut add = |n: (usize, usize)| total = (total.0 + n.0, total.1 + n.1);
    add(check("mdoc.EscapeCell", none, |s| {
        let (out, brs, dropped) = escape_cell(&arg(s, 0));
        json!([out, brs, dropped])
    }));
    add(check("mdoc.InsertText", none, |s| {
        let (pos, text, tail) = insert_text(&arg(s, 0), int(&s.args[1]), &arg(s, 2));
        json!([pos, from_bytes(&text), tail])
    }));
    add(check("mdoc.InsertSpotAt", none, |s| spot(insert_spot_at(&arg(s, 0), int(&s.args[1])))));
    add(check("mdoc.InsertFitsAt", none, |s| spot(insert_fits_at(&arg(s, 0), int(&s.args[1]), &arg(s, 2)))));
    add(check("mdoc.ReplaceFitsAt", none, |s| {
        json!([replace_fits_at(&arg(s, 0), int(&s.args[1]), int(&s.args[2]), &arg(s, 3))])
    }));
    add(check("mdoc.TabPasteSpot", none, |s| json!([tab_paste_spot(&arg(s, 0), &arg(s, 1), int(&s.args[2]), int(&s.args[3]))])));
    add(check("mdoc.NotesAt", none, |s| {
        let n = notes_at(&arg(s, 0), int(&s.args[1]));
        let ok = n.is_some();
        let n = n.unwrap_or_default();
        let cells = [
            ("Open", json!(n.open)),
            ("Close", json!(n.close)),
            ("InnerStart", json!(n.inner_start)),
            ("InnerEnd", json!(n.inner_end)),
            ("Inner", from_bytes(&n.inner)),
        ];
        json!([object(&cells), ok])
    }));
    add(check("mdoc.NoteSlotAt", none, |s| {
        let n = note_slot_at(&arg(s, 0), int(&s.args[1]));
        let ok = n.is_some();
        let n = n.unwrap_or_default();
        json!([object(&[("Line", json!(n.line)), ("PadBefore", n.pad_before.into()), ("PadAfter", n.pad_after.into())]), ok])
    }));
    // 표의 글(Table)은 table.rs 가 온 뒤에 견준다
    let without_table = |out: &mut Value| {
        out[0].as_object_mut().expect("객체").remove("Table");
    };
    add(check("mdoc.TopBlockAt", without_table, |s| {
        let Some(t) = top_block_at(&arg(s, 0), int(&s.args[1])) else { return json!([{}, false]) };
        let attrs: Vec<Value> = t.chart_attrs.iter().map(|(k, v)| json!([k, from_bytes(v)])).collect();
        let cells = [
            ("Kind", t.kind.into()),
            ("Start", json!(t.start)),
            ("End", json!(t.end)),
            ("Closed", t.closed.into()),
            ("HasTable", t.has_table.into()),
            ("ChartAttrs", if attrs.is_empty() { Value::Null } else { attrs.into() }),
        ];
        json!([object(&cells), true])
    }));
    println!("모두 {}개 같음, 아직 {}개", total.0, total.1);
}

// ---- 모든 줄(porting/spotgen)

const TABLE_BLOCK: &str =
    "<!-- itda-data {\"v\":1} -->\n| 지점 | 매출(원) |\n| :-- | --: |\n| 강남 | 100 |\n\nTable: 지점 매출 · 판1 기준\n";
const CHART_BLOCK: &str = "<!-- itda-data -->\n:::chart{type=bar}\n\n| a | b |\n|---|--:|\n| x | 1 |\n\n: 캡\n\n:::";

fn fnv64(s: &[u8]) -> String {
    let h = s.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &c| (h ^ u64::from(c)).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}")
}

/// 글의 모든 줄과 그 바깥에서 부른 결과다. `porting/spotgen/dump.go` 의 dump 와 같은 글을 낸다.
fn dump(src: &[u8]) -> String {
    let mut b = String::new();
    macro_rules! p {
        ($($arg:tt)*) => { writeln!(b, $($arg)*).unwrap() };
    }
    let lf = normalize(src);
    let lines: Vec<&[u8]> = lf.split(|&c| c == b'\n').collect();
    let count = lines.len() as isize;
    let (table, chart) = (TABLE_BLOCK.as_bytes(), CHART_BLOCK.as_bytes());

    let (cell, brs, dropped) = escape_cell(src);
    p!("cell {} {brs} {dropped}", fnv64(cell.as_bytes()));
    for l in -1..=count + 2 {
        if let Some(t) = top_block_at(src, l) {
            let attrs: Vec<u8> = t.chart_attrs.iter().flat_map(|(k, v)| [k.as_bytes(), b"=", v, b"\0"].concat()).collect();
            p!("top {l} {} {}-{} {} {} {}", t.kind, t.start, t.end, t.closed, t.has_table, fnv64(&attrs));
        }
        if let Some(n) = notes_at(src, l) {
            p!("notes {l} {}-{} {}-{} {}", n.open, n.close, n.inner_start, n.inner_end, fnv64(&n.inner));
        }
        if let Some(s) = note_slot_at(src, l) {
            p!("slot {l} {} {} {}", s.line, s.pad_before, s.pad_after);
        }
        for (what, s) in [
            ("insert", insert_spot_at(src, l)),
            ("fits-table", insert_fits_at(src, l, table)),
            ("fits-chart", insert_fits_at(src, l, chart)),
        ] {
            match s {
                Ok(line) => p!("{what} {l} {line}"),
                Err(kind) => p!("{what} {l} {kind:?}"),
            }
        }
        let (pos, text, tail) = insert_text(src, l, table);
        p!("text {l} {pos} {} {tail}", fnv64(&text));

        let to = top_block_at(src, l + 1).map_or(0, |t| t.end as isize).max(l + 1);
        let bare = table.strip_suffix(b"\n").unwrap();
        let replace = |to, block| replace_fits_at(src, l, to, block);
        p!("replace {l}-{to} {} {} {}", replace(to, bare), replace(to, chart), replace(to + 1, bare));

        if l < 1 || l >= count {
            p!("paste {l} {}", tab_paste_spot(src, b"a\tb\nc", l, l + 1));
            continue;
        }
        let (one, two) = (lines[l as usize - 1], lines[l as usize]);
        let paste = |head: &[u8], tail: &[u8]| {
            let last = if tail.is_empty() { l } else { l + 1 };
            tab_paste_spot(src, &[head, b"\n", tail].concat(), l, last)
        };
        p!("paste {l} {} {} {}", paste(one, two), paste(one, b""), paste(&one[one.len() / 2..], &two[..two.len() / 2]));
    }
    b
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 견줄 글 하나 — 이름, 글, Go 가 낸 지문.
struct Case {
    name: String,
    src: Vec<u8>,
    want: String,
}

/// `porting/spotgen/main.go` 의 variants 와 같다.
fn variants(src: &[u8]) -> [(&'static str, Vec<u8>); 4] {
    let lf = crate::gotext::replace_all(src, "\r\n", "\n");
    let cut = src.iter().rposition(|c| !matches!(c, b'\r' | b'\n')).map_or(0, |i| i + 1);
    [
        ("그대로", src.to_vec()),
        ("CRLF", crate::gotext::replace_all(&lf, "\n", "\r\n")),
        ("끝 줄바꿈 없음", src[..cut].to_vec()),
        ("머리말", [b"---\ntitle: t\n---\n", src].concat()),
    ]
}

/// samples.tsv 의 글들. big 이면 큰 글만, 아니면 나머지와 그 변형이다.
fn cases(big: bool) -> Vec<Case> {
    let mut inputs = HashMap::new();
    let funcs = [
        "Render",
        "Parse",
        "InsertSpotAt",
        "InsertFitsAt",
        "NotesAt",
        "NoteSlotAt",
        "ReplaceFitsAt",
        "TopBlockAt",
        "TableAt",
        "TabBlockAt",
        "TabPasteSpot",
    ];
    for f in funcs {
        for s in load(&format!("mdoc.{f}")) {
            inputs.insert(format!("mdoc.{f}/{}", s.id), bytes(&s.args[0]));
        }
    }
    let tsv = std::fs::read_to_string(root().join("porting/spotgen/samples.tsv")).unwrap();
    let mut out = Vec::new();
    for line in tsv.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let src = match f.get(5) {
            Some(b64) => bytes(&json!({ "$base64": b64 })),
            None => inputs[f[0]].clone(),
        };
        if (f[2] == "-") != big {
            continue;
        }
        for ((what, src), want) in variants(&src).into_iter().zip(&f[1..5]).filter(|(_, want)| **want != "-") {
            out.push(Case { name: format!("{} {what}", f[0]), src, want: (*want).to_owned() });
        }
    }
    out
}

/// 글들을 CPU 수만큼 나눠 견준다. 다른 글과 두 판의 결과를 볼 수 있게 dir 에 적는다. at_least 는 견줬어야 하는 글의 수다.
fn compare(cases: &[Case], dir: &Path, at_least: usize) {
    let next = AtomicUsize::new(0);
    let work = || {
        let (mut same, mut later, mut dead, mut bad) = (0, 0, 0, Vec::new());
        while let Some(c) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
            take_todo();
            let got = dump(&c.src);
            if !take_todo().is_empty() {
                later += 1;
            } else if c.want == "panic" {
                dead += 1; // Go 가 죽어 정답이 없다 — 여기까지 왔으면 Rust 는 죽지 않았다
            } else if fnv64(got.as_bytes()) == c.want {
                same += 1;
            } else {
                bad.push((c, got));
            }
        }
        (same, later, dead, bad)
    };
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let results: Vec<_> = std::thread::scope(|s| {
        let all: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        all.into_iter().map(|t| t.join().expect("죽은 글이 있음")).collect()
    });
    let (mut same, mut later, mut dead, mut bad) = (0, 0, 0, Vec::new());
    for r in results {
        (same, later, dead) = (same + r.0, later + r.1, dead + r.2);
        bad.extend(r.3);
    }
    println!("{}개 가운데 {same}개 같음, 아직(머리말) {later}개, Go 가 죽어 견주지 못한 것 {dead}개", cases.len());
    let mut names = Vec::new();
    for (i, (c, got)) in bad.into_iter().enumerate() {
        std::fs::write(dir.join(format!("bad-{i}.md")), &c.src).unwrap();
        std::fs::write(dir.join(format!("bad-{i}.rust.txt")), got).unwrap();
        names.push(format!("bad-{i}: {} ({} 바이트)", c.name, c.src.len()));
    }
    assert!(
        names.is_empty(),
        "{}개가 다름. {} 의 bad-N.md 로 `go run ./porting/spotgen show` 를 돌려 bad-N.rust.txt 와 견준다\n{}",
        names.len(),
        dir.display(),
        names[..names.len().min(20)].join("\n")
    );
    assert!(same >= at_least, "견준 글이 {same}개뿐");
}

fn bad_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn matches_go_on_every_line() {
    compare(&cases(false), &bad_dir("mdoc-spot"), 10_000);
}

/// 줄마다 글 전체를 다시 파싱해 오래 걸리는 큰 글. `just spot-check` 가 부른다.
#[test]
#[ignore = "느림 — just spot-check"]
fn matches_go_on_every_line_of_big_docs() {
    compare(&cases(true), &bad_dir("mdoc-spot-big"), 10);
}

/// 고친 글 견주기. `just spot-fuzz` 가 Go 쪽 정답을 만들고 부른다.
#[test]
#[ignore = "SPOT_FUZZ_DIR 가 필요"]
fn matches_go_on_fuzz() {
    let dir = PathBuf::from(std::env::var("SPOT_FUZZ_DIR").expect("SPOT_FUZZ_DIR"));
    let docs = std::fs::read(dir.join("in.bin")).unwrap();
    let want = std::fs::read_to_string(dir.join("go.txt")).unwrap();
    let mut rest = &docs[..];
    let mut list = Vec::new();
    for (i, want) in want.lines().enumerate() {
        let (n, tail) = rest.split_first_chunk::<4>().unwrap();
        let (src, tail) = tail.split_at(u32::from_le_bytes(*n) as usize);
        rest = tail;
        list.push(Case { name: format!("fuzz {i}"), src: src.to_vec(), want: want.to_owned() });
    }
    compare(&list, &dir, list.len() / 2);
}
