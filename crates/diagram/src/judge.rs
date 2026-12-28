//! 읽개의 정답(`porting/judge`) 견주기. Go 판의 판정기 시험(`TestJudgeBoundaryProperties`)이 지어낸 원문과, 그 원문에 대한 Go 읽개의
//! 답이다. Go 에서는 원본 문법을 따로 쓴 판정기가 그 답을 본다. 형식은 `porting/judge/README.md` 에 있다.

use std::path::Path;

use port_samples::Value;

use crate::reader::Reader;
use crate::{Error, Issue};

/// 종류마다 읽은 값을 Go 시험의 `summary` 와 같은 글로 적는 함수.
type Read = fn(&str) -> Result<(String, Reader), Error>;

fn issues(v: &Value) -> Vec<Issue> {
    let list = v.as_array().into_iter().flatten();
    list.map(|i| Issue { line: i["Line"].as_u64().unwrap_or(0) as usize, msg: i["Msg"].as_str().unwrap().into() }).collect()
}

fn check_file(path: &Path, read: Read) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (mut taken, mut refused, mut bad) = (0, 0, Vec::new());
    for line in text.lines() {
        let v: Value = line.parse().unwrap();
        let s = |k: &str| v[k].as_str().unwrap_or_default();
        let want = if s("msg").is_empty() {
            taken += 1;
            Ok((s("value").to_owned(), s("caption").to_owned(), issues(&v["issues"])))
        } else {
            refused += 1;
            Err(Error::new(v["line"].as_u64().unwrap_or(0) as usize, s("msg")))
        };
        let got = read(s("src")).map(|(value, r)| (value, r.head.caption.text, r.issues));
        if got != want {
            bad.push(format!("{}\n  정답 {want:?}\n  지금 {got:?}", s("src")));
        }
    }
    println!("{}: 받음 {taken}, 거부 {refused}, 다름 {}", path.display(), bad.len());
    assert!(taken >= 100 && refused >= 100, "{}: 답이 모자람", path.display());
    assert!(bad.is_empty(), "{}개가 다름\n{}", bad.len(), bad[..bad.len().min(5)].join("\n"));
}

pub(crate) fn check(kind: &str, read: Read) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../porting/judge");
    check_file(&dir.join(format!("{kind}.jsonl")), read);
}

/// `just judge-all` 이 `JUDGE_DIR` 에 적은, 고르지 않은 답 모두.
pub(crate) fn check_all(kind: &str, read: Read) {
    let dir = std::env::var("JUDGE_DIR").expect("JUDGE_DIR");
    check_file(&Path::new(&dir).join(format!("{kind}.jsonl")), read);
}
