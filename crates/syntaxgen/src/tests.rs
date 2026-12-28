//! Go 판 `mdsyntax/mdsyntax_test.go` 가운데 뽑는 쪽의 시험을 옮긴 것이다.

use testkit::{read, repo};

use crate::completions::{Completion, to_json};
use crate::guide::{Guides, SOURCES, TOPICS};
use crate::outputs;

/// 저장소의 단일본은 안내서에서 다시 만든 것과 바이트까지 같다 — 안내서를 고치고 다시 만들기를 잊으면 여기서 실패한다.
#[test]
fn bundle_fresh() {
    let out = outputs(&repo("spec")).unwrap();
    for (name, want) in &out {
        // Windows 체크아웃(autocrlf)에서는 저장소의 글이 CRLF 다
        let got = read(&format!("mdsyntax/{name}")).replace("\r\n", "\n");
        assert!(got == *want, "mdsyntax/{name} 이 안내서와 다름 — just rs-syntax 로 다시 만든다");
    }
    let mut files: Vec<_> = std::fs::read_dir(repo("mdsyntax/topics"))
        .unwrap()
        .map(|e| format!("topics/{}", e.unwrap().file_name().into_string().unwrap()))
        .collect();
    files.push("completions.json".to_owned());
    files.sort();
    let mut want: Vec<_> = out.into_iter().map(|(name, _)| name).collect();
    want.sort();
    assert_eq!(files, want, "모르는 주제 파일");
}

/// 안내서에 `edit` 을 한 것.
fn edited(name: &str, edit: impl Fn(&str) -> String) -> Guides {
    let mut files: Vec<_> = SOURCES.iter().map(|s| (s.to_string(), read(&format!("spec/{s}")))).collect();
    match files.iter_mut().find(|(n, _)| n == name) {
        Some((_, text)) => *text = edit(text),
        None => files.push((name.to_owned(), edit(""))),
    }
    Guides::new(&repo("spec"), files)
}

/// 컨테이너 표에 줄이 더해지면 후보가 따라 늘고 이름·뜻이 표 칸 그대로다.
#[test]
fn completions_follow_guide_table() {
    const END: &str = "<!-- containers:end -->";
    let added = edited("markdown.md", |s| {
        assert!(s.contains(END));
        s.replacen(END, &format!("| `sidebar` | 옆 칸 |\n{END}"), 1)
    });
    let all = added.completions().unwrap();
    let got = all.iter().find(|c| c.name == "sidebar").expect("표에 더한 줄이 후보로 나오지 않음");
    assert_eq!((got.kind, &*got.detail, &*got.topic), ("container", "옆 칸", "core"));
}

/// 표가 다른 안내서로 링크하면 도움말은 그 안내서의 첫 주제다. 주소는 경로로 푼다(`./`·`../`·폴더). 주소 조각이 붙었거나 없는 파일이면 표가 든
/// 주제 그대로다. 주소와 주제는 Go 시험과 함께 읽는 `mdsyntax/testdata/links.tsv` 에 있다.
#[test]
fn linked_guides() {
    let text = read("mdsyntax/testdata/links.tsv");
    let links: Vec<_> = text.lines().map(|l| l.split_once('\t').unwrap()).collect();
    assert!(links.len() > 10);
    let rows: String = links.iter().enumerate().map(|(i, (href, _))| format!("| `link{i}` | [뜻]({href}) |\n")).collect();

    let top = std::env::temp_dir().join(format!("itda-syntaxgen-{}", std::process::id()));
    let spec = top.join("spec");
    std::fs::create_dir_all(spec.join("sub")).unwrap();
    for s in SOURCES {
        const END: &str = "<!-- containers:end -->";
        std::fs::write(spec.join(s), read(&format!("spec/{s}")).replacen(END, &(rows.clone() + END), 1)).unwrap();
    }
    std::fs::write(spec.join("sub/deep.md"), "<!-- syntax:math:begin -->\n").unwrap();
    std::fs::write(top.join("outer.md"), "<!-- syntax:slides:begin -->\r\n").unwrap();
    let all = Guides::read(&spec).and_then(|g| g.completions());
    std::fs::remove_dir_all(&top).unwrap();

    let all = all.unwrap();
    let got = |i: usize| all.iter().find(|c| c.name == format!("link{i}")).unwrap();
    let got: Vec<_> = links.iter().enumerate().map(|(i, (href, _))| (*href, &*got(i).topic)).collect();
    assert_eq!(got, links);
}

/// 표지 꼴이 틀리거나(대문자·꼬리 공백) SOURCES 밖 안내서에 표지가 있으면 조용히 빠지지 않고 오류다.
#[test]
fn build_rejects_stray_markers() {
    assert!(edited("markdown.md", str::to_owned).build().is_ok());
    for (name, extra) in [
        ("markdown.md", "\n<!-- syntax:Core:begin -->\n"),
        ("markdown-extra.md", "\n<!-- syntax:core:begin -->\nx\n<!-- syntax:core:end -->\n"),
        ("slides.md", "\n<!-- syntax:slides:end --> \n"),
        // 아래는 Go 시험에는 없고 규칙만 있던 것
        ("slides.md", "\n<!-- syntax:slides:end -->\n"),
        ("slides.md", "\n<!-- syntax:slides:begin -->\n"),
        ("slides.md", "\n<!-- syntax:slides:begin -->\n<!-- syntax:core:begin -->\n"),
        ("slides.md", "\n<!-- syntax:nope:begin -->\n"),
    ] {
        assert!(edited(name, |s| s.to_owned() + extra).build().is_err(), "{name} 에 {extra:?} 를 더해도 오류가 아님");
    }
}

/// 표를 비우거나 표지를 지우면 후보가 조용히 빠지지 않고 오류다.
#[test]
fn completions_reject_broken_tables() {
    for (what, from, to) in [
        ("표지 없음", "<!-- alerts:begin -->", ""),
        ("닫히지 않음", "<!-- alerts:end -->", ""),
        ("칸이 모자람", "<!-- alerts:end -->", "| `X` | 둘뿐 |\n<!-- alerts:end -->"),
    ] {
        assert!(edited("markdown.md", |s| s.replace(from, to)).completions().is_err(), "{what}");
    }
}

#[test]
fn json_form() {
    let c = Completion {
        kind: "alert",
        name: "a".into(),
        detail: "<b> & \"c\"\\u003c".into(),
        topic: "core".into(),
        ..Default::default()
    };
    let line = r#"{"kind":"alert","name":"a","detail":"<b> & \"c\"\\u003c","topic":"core"}"#;
    assert_eq!(to_json(&[c.clone(), c]), format!("[\n{line},\n{line}\n]\n"));
    assert_eq!(TOPICS.len(), 6);
}
