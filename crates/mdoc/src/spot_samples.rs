//! 자리 찾기를 Go 판과 견준다 — 앱이 이 결과로 사용자의 원문을 고치므로 글의 모든 줄에서 본다.
//!
//! 정답은 `porting/samples` 의 표본과, 글마다 모든 줄에서 부른 결과의 지문(`porting/spotgen`)이다.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use port_samples::{Sample, Value, bytes, check, from_bytes, json, load};

use crate::mdoc::normalize;
use crate::samples::check_all;
use crate::{
    InsertSpot, Table, chart_values, escape_cell, insert_fits_at, insert_spot_at, insert_text, note_slot_at, notes_at,
    replace_fits_at, tab_block_at, tab_paste_spot, tab_table, top_block_at,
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

/// 읽은 표의 목록은 비어도 nil 이 아니다.
fn table_value(t: &Table) -> Value {
    let row = |r: &Vec<Vec<u8>>| r.iter().map(|c| from_bytes(c)).collect::<Value>();
    object(&[
        ("Start", json!(t.start)),
        ("End", json!(t.end)),
        ("Header", row(&t.header)),
        ("Align", json!(t.align)),
        ("Rows", t.rows.iter().map(row).collect()),
        ("Caption", from_bytes(&t.caption)),
        ("CaptionPrefix", from_bytes(&t.caption_prefix)),
        ("CaptionStart", json!(t.caption_start)),
        ("CaptionEnd", json!(t.caption_end)),
        ("InChart", t.in_chart.into()),
        ("HeadPrefix", from_bytes(&t.head_prefix)),
        ("Prefix", from_bytes(&t.prefix)),
        ("Notes", json!(t.notes)),
        ("Tabs", t.tabs.into()),
    ])
}

fn spot(s: InsertSpot) -> Value {
    match s {
        Ok(line) => json!([{ "Line": line }, true]),
        Err(kind) => json!([object(&[("Kind", kind.into())]), false]),
    }
}

type Call = fn(&Sample) -> Value;

#[test]
fn matches_samples() {
    each_call(|func, call| check(func, call));
}

/// 저장소 밖 폴더의 표본(상한을 푼 `samplegen make -out`)과 견준다. `just go-all` 이 Go 쪽 정답을 만들고 부른다.
#[test]
#[ignore = "MDOC_SAMPLES_DIR 가 필요"]
fn matches_go_in_dir() {
    let dir = PathBuf::from(std::env::var("MDOC_SAMPLES_DIR").expect("MDOC_SAMPLES_DIR"));
    each_call(|func, call| {
        let lines = std::fs::read_to_string(dir.join(format!("{func}.jsonl"))).unwrap();
        check_all(func, &lines.lines().map(port_samples::parse_line).collect::<Vec<_>>(), call);
    });
}

/// 자리 찾기 함수마다 이름과, 표본의 인자로 불러 표본의 꼴로 적는 것을 `check` 에 넘긴다.
fn each_call(check: impl Fn(&str, Call)) {
    fn arg(s: &Sample, i: usize) -> Vec<u8> {
        bytes(&s.args[i])
    }
    check("mdoc.EscapeCell", |s| {
        let (out, brs, dropped) = escape_cell(&arg(s, 0));
        json!([out, brs, dropped])
    });
    check("mdoc.InsertText", |s| {
        let (pos, text, tail) = insert_text(&arg(s, 0), int(&s.args[1]), &arg(s, 2));
        json!([pos, from_bytes(&text), tail])
    });
    check("mdoc.InsertSpotAt", |s| spot(insert_spot_at(&arg(s, 0), int(&s.args[1]))));
    check("mdoc.InsertFitsAt", |s| spot(insert_fits_at(&arg(s, 0), int(&s.args[1]), &arg(s, 2))));
    check("mdoc.ReplaceFitsAt", |s| json!([replace_fits_at(&arg(s, 0), int(&s.args[1]), int(&s.args[2]), &arg(s, 3))]));
    check("mdoc.TabPasteSpot", |s| json!([tab_paste_spot(&arg(s, 0), &arg(s, 1), int(&s.args[2]), int(&s.args[3]))]));
    check("mdoc.ChartValues", |s| {
        let series = chart_values(&arg(s, 0));
        let one =
            |c: &crate::chart::ChartSeries| object(&[("Col", json!(c.col)), ("Values", json!(c.values)), ("Has", json!(c.has))]);
        json!([series.as_ref().map(|l| l.iter().map(one).collect::<Value>()), series.is_some()])
    });
    check("mdoc.NotesAt", |s| {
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
    });
    check("mdoc.NoteSlotAt", |s| {
        let n = note_slot_at(&arg(s, 0), int(&s.args[1]));
        let ok = n.is_some();
        let n = n.unwrap_or_default();
        json!([object(&[("Line", json!(n.line)), ("PadBefore", n.pad_before.into()), ("PadAfter", n.pad_after.into())]), ok])
    });
    check("mdoc.TabTable", |s| match tab_table(&arg(s, 0)) {
        Ok(t) => json!([table_value(&t), null]),
        Err(e) => json!([{}, { "$error": e.to_string() }]),
    });
    check("mdoc.TabBlockAt", |s| match tab_block_at(&arg(s, 0), int(&s.args[1])) {
        Some(t) => json!([table_value(&t), true]),
        None => json!([{}, false]),
    });
    check("mdoc.TopBlockAt", |s| {
        let Some(t) = top_block_at(&arg(s, 0), int(&s.args[1])) else { return json!([{}, false]) };
        let attrs: Vec<Value> = t.chart_attrs.iter().map(|(k, v)| json!([k, from_bytes(v)])).collect();
        let cells = [
            ("Kind", t.kind.into()),
            ("Start", json!(t.start)),
            ("End", json!(t.end)),
            ("Closed", t.closed.into()),
            ("HasTable", t.table.is_some().into()),
            ("Table", t.table.as_ref().map_or(Value::Null, table_value)),
            ("ChartAttrs", if attrs.is_empty() { Value::Null } else { attrs.into() }),
        ];
        json!([object(&cells), true])
    });
}

// ---- 모든 줄(porting/spotgen)

// 넣어 보는 글. OPEN_BLOCK 은 닫히지 않아 뒤 글을 삼킨다.
const OPEN_BLOCK: &str = "<!-- a -->\n:::chart\n| a |\n|---|\n";
const TABLE_BLOCK: &str =
    "<!-- itda-data {\"v\":1} -->\n| 지점 | 매출(원) |\n| :-- | --: |\n| 강남 | 100 |\n\nTable: 지점 매출 · 판1 기준\n";
const CHART_BLOCK: &str = "<!-- itda-data -->\n:::chart{type=bar}\n\n| a | b |\n|---|--:|\n| x | 1 |\n\n: 캡\n\n:::";

fn fnv64(s: &[u8]) -> String {
    let h = s.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &c| (h ^ u64::from(c)).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}")
}

/// 표의 줄 범위와 글의 지문이다.
fn table_text(t: Option<&Table>) -> String {
    let Some(t) = t else { return "-".to_owned() };
    let mut b = Vec::new();
    let mut add = |cells: Vec<&[u8]>| {
        b.extend(cells.join(&b'\0'));
        b.push(1);
    };
    add(t.align.iter().map(String::as_bytes).collect());
    add(t.notes.iter().map(String::as_bytes).collect());
    add(vec![&t.caption, &t.caption_prefix, &t.head_prefix, &t.prefix]);
    for r in std::iter::once(&t.header).chain(&t.rows) {
        add(r.iter().map(Vec::as_slice).collect());
    }
    format!("{}-{},{}-{},{},{},{}", t.start, t.end, t.caption_start, t.caption_end, t.in_chart, t.tabs, fnv64(&b))
}

fn tab_text(lines: &[&[u8]]) -> String {
    tab_table(&lines.join(&b'\n')).map_or_else(|_| "-".to_owned(), |t| table_text(Some(&t)))
}

/// 0..n 을 threads 개로 나눠 부른 결과다(차례대로).
fn each<T: Send>(n: usize, threads: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mine = || Some(next.fetch_add(1, Ordering::Relaxed)).filter(|&i| i < n);
        std::iter::from_fn(mine).map(|i| (i, f(i))).collect::<Vec<_>>()
    };
    let mut all: Vec<(usize, T)> = if threads < 2 {
        work()
    } else {
        std::thread::scope(|s| {
            let all: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
            all.into_iter().flat_map(|t| t.join().expect("죽은 글이 있음")).collect()
        })
    };
    all.sort_unstable_by_key(|r| r.0);
    all.into_iter().map(|r| r.1).collect()
}

/// 글의 모든 줄과 그 바깥에서 부른 결과다. `porting/spotgen/dump.go` 의 dump 와 같은 글을 낸다. 줄들을 threads 개로 나눠 부른다.
fn dump(src: &[u8], threads: usize) -> String {
    let lf = normalize(src);
    let lines: Vec<&[u8]> = lf.split(|&c| c == b'\n').collect();
    let parts = each(lines.len() + 5, threads, |i| {
        if i == 0 {
            let (cell, brs, dropped) = escape_cell(src);
            format!("cell {} {brs} {dropped}\n", fnv64(cell.as_bytes()))
        } else {
            dump_line(src, &lines, i as isize - 2)
        }
    });
    parts.into_iter().collect()
}

fn dump_line(src: &[u8], lines: &[&[u8]], l: isize) -> String {
    let mut b = String::new();
    macro_rules! p {
        ($($arg:tt)*) => { writeln!(b, $($arg)*).unwrap() };
    }
    let (table, chart) = (TABLE_BLOCK.as_bytes(), CHART_BLOCK.as_bytes());
    if let Some(t) = top_block_at(src, l) {
        let attrs: Vec<u8> = t.chart_attrs.iter().flat_map(|(k, v)| [k.as_bytes(), b"=", v, b"\0"].concat()).collect();
        p!("top {l} {} {}-{} {} {} {}", t.kind, t.start, t.end, t.closed, table_text(t.table.as_ref()), fnv64(&attrs));
    }
    if let Some(t) = tab_block_at(src, l) {
        p!("tabs {l} {}", table_text(Some(&t)));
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
        ("fits-open", insert_fits_at(src, l, OPEN_BLOCK.as_bytes())),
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

    if l < 1 || l >= lines.len() as isize {
        p!("paste {l} {}", tab_paste_spot(src, b"a\tb\nc", l, l + 1));
        return b;
    }
    let rest = &lines[l as usize - 1..];
    let (one, two) = (rest[0], rest[1]);
    p!("tsv {l} {} {}", tab_text(&rest[..2]), tab_text(&rest[..rest.len().min(4)]));
    let paste = |head: &[u8], tail: &[u8]| {
        let last = if tail.is_empty() { l } else { l + 1 };
        tab_paste_spot(src, &[head, b"\n", tail].concat(), l, last)
    };
    p!("paste {l} {} {} {}", paste(one, two), paste(one, b""), paste(&one[one.len() / 2..], &two[..two.len() / 2]));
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

/// 글들을 CPU 수만큼 나눠 견준다 — by_line 이면 글을 하나씩, 그 줄들을 나눈다. 다른 글과 Rust 의 결과를 dir 에 적는다. 빠짐없이
/// 견주므로 Go 가 죽어 정답이 없는 글이 하나라도 있으면 실패한다. at_least 는 글이 덜 읽혔는지 보는 수다.
fn compare(cases: &[Case], by_line: bool, dir: &Path, at_least: usize) {
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let (docs, lines) = if by_line { (1, cpus) } else { (cpus, 1) };
    let got = each(cases.len(), docs, |i| dump(&cases[i].src, lines));
    // Go 가 죽은 글의 지문은 panic 이라 여기 든다
    let bad: Vec<_> = cases.iter().zip(got).filter(|(c, got)| fnv64(got.as_bytes()) != c.want).collect();
    let dead = cases.iter().filter(|c| c.want == "panic").count();
    println!("{}개 가운데 {}개 같음, Go 가 죽어 정답이 없는 것 {dead}개", cases.len(), cases.len() - bad.len());
    let mut names = Vec::new();
    for (i, (c, got)) in bad.into_iter().enumerate() {
        std::fs::write(dir.join(format!("bad-{i}.md")), &c.src).unwrap();
        std::fs::write(dir.join(format!("bad-{i}.rust.txt")), got).unwrap();
        names.push(format!("bad-{i}: {} ({} 바이트)", c.name, c.src.len()));
    }
    assert!(
        names.is_empty(),
        "{}개가 다름(Go 가 죽은 것 {dead}개). {} 의 bad-N.md 로 `go run ./porting/spotgen show` 를 돌려 bad-N.rust.txt 와 견준다\n{}",
        names.len(),
        dir.display(),
        names[..names.len().min(20)].join("\n")
    );
    assert!(cases.len() >= at_least, "견준 글이 {}개뿐", cases.len());
}

fn bad_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn matches_go_on_every_line() {
    compare(&cases(false), false, &bad_dir("mdoc-spot"), 18_000);
}

/// 줄마다 글 전체를 다시 파싱해 오래 걸리는 큰 글. `just spot-check` 가 부른다.
#[test]
#[ignore = "느림 — just spot-check"]
fn matches_go_on_every_line_of_big_docs() {
    compare(&cases(true), true, &bad_dir("mdoc-spot-big"), 60);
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
    assert!(rest.is_empty(), "go.txt 의 줄 수가 in.bin 의 글 수보다 적음");
    compare(&list, false, &dir, 1);
}
