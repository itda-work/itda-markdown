//! 저장소의 마크다운 문서 모두.

use std::path::{Path, PathBuf};

use mdoc::{WARN_DATE_LIST, WARN_LIST_MARKER, WARN_TILDE_RANGE, WARN_TOO_COMPLEX};

use crate::render;

/// 숨은 폴더와 빌드 산출물(`node_modules`·`target`) 밖의 `.md`.
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let (path, name) = (entry.path(), entry.file_name().into_string().unwrap());
        if entry.file_type().unwrap().is_dir() {
            if !name.starts_with('.') && name != "node_modules" && name != "target" {
                walk(&path, out);
            }
        } else if name.ends_with(".md") {
            out.push(path);
        }
    }
}

/// 문법 함정(`~` 범위·날짜 목록)과 목록 기호의 경고가 없고, 중첩 상한에 걸리지 않는다.
#[test]
fn no_pitfalls() {
    let root = testkit::repo("");
    let mut files = Vec::new();
    walk(&root, &mut files);
    assert!(files.len() >= 20, "문서 {} 개", files.len());
    let mut bad = Vec::new();
    for f in &files {
        let src = String::from_utf8(std::fs::read(f).unwrap()).unwrap();
        for (line, code, message) in render(&src).warnings {
            if [WARN_TILDE_RANGE, WARN_DATE_LIST, WARN_LIST_MARKER, WARN_TOO_COMPLEX].contains(&code) {
                bad.push(format!("{}:{line} {code} {message}", f.strip_prefix(&root).unwrap().display()));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
