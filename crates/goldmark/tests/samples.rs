//! Go 판 goldmark 와 견준다. 정답은 `porting/goldmarkgen` 이 만든다.

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use common::Pair;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn report(bad: &[String], total: usize) {
    assert!(total > 0, "견준 것이 없음");
    assert!(bad.is_empty(), "{total}개 가운데 {}개가 다름:\n{}", bad.len(), bad[..bad.len().min(20)].join("\n"));
}

/// Go 가 적은 지문 셋과 견주어 어긋난 칸(mdoc HTML·full HTML·트리)과 Go 가 죽은 칸의 수를 낸다.
///
/// Go 가 죽은 칸은 견줄 정답이 없어 Rust 가 죽지 않는지만 본다.
fn compare(pair: &Pair, src: &[u8], want: &str) -> (Vec<String>, usize) {
    let want: Vec<&str> = want.split('\t').collect();
    assert_eq!(want.len(), 3, "지문은 셋이다: {want:?}");
    let (mut bad, mut go_panics) = (Vec::new(), 0);
    for ((name, want), got) in ["mdoc", "full", "tree"].iter().zip(want).zip(pair.cells(src)) {
        go_panics += usize::from(want == "panic");
        match got {
            None => bad.push(format!("{name} 에서 죽음")),
            Some(got) if want != "panic" && got != want => bad.push((*name).to_owned()),
            Some(_) => {}
        }
    }
    (bad, go_panics)
}

#[test]
fn matches_go_on_samples() {
    let mut inputs = HashMap::new();
    for f in ["mdoc.Render", "mdoc.Parse"] {
        for s in port_samples::load(f) {
            inputs.insert(format!("{f}/{}", s.id), port_samples::bytes(&s.args[0]));
        }
    }
    let path = root().join("porting/goldmarkgen/samples.tsv");
    let tsv = std::fs::read_to_string(&path).unwrap();
    let pair = Pair::new();
    let mut bad = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut lines: Vec<String> = Vec::new();
    for line in tsv.lines() {
        let (name, rest) = line.split_once('\t').unwrap();
        let (want, src) = if name.starts_with("file:") || name.starts_with("edge:") {
            let (want, b64) = rest.rsplit_once('\t').unwrap();
            (want, base64::engine::general_purpose::STANDARD.decode(b64).unwrap())
        } else if port_samples::recording() && !inputs.contains_key(name) {
            continue; // 표본에서 뺀 글
        } else {
            (rest, inputs[name].clone())
        };
        let (what, go_panics) = compare(&pair, &src, want);
        let tail = &rest[want.len()..];
        lines.push(if what.is_empty() { line.to_owned() } else { format!("{name}\t{}{tail}", answer(&pair, &src, want)) });
        if !what.is_empty() {
            bad.push(format!("{name}: {}", what.join(",")));
        }
        // 표본에서 Go 가 죽는 것은 아는 하나뿐이다(README 「원본과 다른 점」)
        assert_eq!(go_panics, usize::from(name == "edge:heading-id-number"), "{name}: Go 가 죽은 칸");
        seen.insert(src);
    }
    // 표본이 늘었는데 지문을 만들지 않은 입력
    let mut names: Vec<_> = inputs.keys().collect();
    names.sort();
    for name in names {
        if seen.insert(inputs[name].clone()) {
            lines.push(format!("{name}\t{}", answer(&pair, &inputs[name], "")));
            bad.push(format!("{name}: samples.tsv 에 없음"));
        }
    }
    if port_samples::recording() {
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        println!("{}: {}줄을 바꾸거나 더함", path.display(), bad.len());
        return;
    }
    report(&bad, seen.len());
}

/// 지금 결과의 지문 셋. Go 가 죽은 칸(`panic`)은 그대로 둔다. Rust 가 죽으면 기록하지 않고 실패한다.
fn answer(pair: &Pair, src: &[u8], want: &str) -> String {
    let want: Vec<&str> = want.split('\t').collect();
    let cells = pair.cells(src).into_iter().enumerate();
    let cell = |(i, c): (usize, Option<String>)| match want.get(i) {
        Some(&"panic") => "panic".to_owned(),
        _ => c.expect("죽은 글은 기록하지 않는다"),
    };
    cells.map(cell).collect::<Vec<_>>().join("\t")
}

/// 고친 글 견주기. `just goldmark-fuzz` 가 Go 쪽 정답을 만들고 부른다.
#[test]
#[ignore = "GOLDMARK_FUZZ_DIR 가 필요"]
fn matches_go_on_fuzz() {
    let dir = PathBuf::from(std::env::var("GOLDMARK_FUZZ_DIR").expect("GOLDMARK_FUZZ_DIR"));
    let docs = std::fs::read(dir.join("in.bin")).unwrap();
    let want = std::fs::read_to_string(dir.join("go.txt")).unwrap();
    let pair = Pair::new();
    let mut rest = &docs[..];
    let (mut bad, mut total, mut go_panics) = (Vec::new(), 0, 0);
    for want in want.lines() {
        let (n, tail) = rest.split_first_chunk::<4>().unwrap();
        let (src, tail) = tail.split_at(u32::from_le_bytes(*n) as usize);
        rest = tail;
        total += 1;
        let (what, dead) = compare(&pair, src, want);
        go_panics += dead;
        if dead > 0 {
            std::fs::write(dir.join(format!("go-panic-{total}.md")), src).unwrap();
        }
        if !what.is_empty() {
            let p = dir.join(format!("bad-{total}.md"));
            std::fs::write(&p, src).unwrap();
            bad.push(format!("{} ({} 바이트): {}", p.display(), src.len(), what.join(",")));
        }
    }
    println!("{total}개 견줌, Go 가 죽어 견주지 못한 칸 {go_panics}개(입력마다 세 칸)");
    report(&bad, total);
}
