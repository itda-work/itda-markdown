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

/// 어긋난 지문의 이름(mdoc HTML·full HTML·트리).
fn differing(want: &str, got: &str) -> String {
    let names = ["mdoc", "full", "tree"];
    names
        .iter()
        .zip(want.split('\t').zip(got.split('\t')))
        .filter(|(_, (w, g))| w != g)
        .map(|(n, _)| *n)
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
fn matches_go_on_samples() {
    let mut inputs = HashMap::new();
    for f in ["mdoc.Render", "mdoc.Parse"] {
        for s in port_samples::load(f) {
            inputs.insert(format!("{f}/{}", s.id), port_samples::bytes(&s.args[0]));
        }
    }
    let tsv = std::fs::read_to_string(root().join("porting/goldmarkgen/samples.tsv")).unwrap();
    let pair = Pair::new();
    let mut bad = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in tsv.lines() {
        let (name, rest) = line.split_once('\t').unwrap();
        let (want, src) = match name.strip_prefix("file:") {
            Some(_) => {
                let (want, b64) = rest.rsplit_once('\t').unwrap();
                (want, base64::engine::general_purpose::STANDARD.decode(b64).unwrap())
            }
            None => (rest, inputs[name].clone()),
        };
        let got = pair.line(&src);
        if got != want {
            bad.push(format!("{name}: {}", differing(want, &got)));
        }
        seen.insert(src);
    }
    // 표본이 늘었는데 지문을 만들지 않은 입력
    for (name, src) in &inputs {
        if !seen.contains(src) {
            bad.push(format!("{name}: samples.tsv 에 없음"));
        }
    }
    report(&bad, seen.len());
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
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pair.line(src)));
        if want == "panic" {
            go_panics += 1; // Go 가 죽는 입력은 견줄 정답이 없다
            if got.is_err() {
                continue;
            }
            std::fs::write(dir.join(format!("go-panic-{total}.md")), src).unwrap();
            continue;
        }
        let what = match &got {
            Ok(g) if g == want => continue,
            Ok(g) => differing(want, g),
            Err(_) => "panic".to_owned(),
        };
        let p = dir.join(format!("bad-{total}.md"));
        std::fs::write(&p, src).unwrap();
        bad.push(format!("{} ({} 바이트): {what}", p.display(), src.len()));
    }
    println!("{total}개 견줌, Go 가 죽은 입력 {go_panics}개");
    report(&bad, total);
}
