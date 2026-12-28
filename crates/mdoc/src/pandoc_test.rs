//! 글 안 수식의 자리를 Pandoc 과 견준다(Go 의 `TestMathPropPandoc`). pandoc 이 있을 때만 돌고, 없으면 `ITDA_MARKDOWN_STRICT=1` 이어도
//! 건너뛴다(Go 와 같다).

use std::io::Write;
use std::process::{Command, Stdio};

use goldmark::ast::{NodeId, Tree, Walk, WalkStatus};
use serde_json::Value;

use crate::math::MathInline;
use crate::nesting::MAX_NESTING_DEPTH;
use crate::state::Pass;

/// 공백을 하나로 접는다. Pandoc 은 수식 안 줄바꿈을 그대로 둔다.
fn fold(tex: &str) -> String {
    testkit::re(r"\s+").replace_all(tex, " ").into_owned()
}

/// 수식을 아무렇게나 섞은 문단들이다.
///
/// 줄바꿈 뒤에는 늘 글자를 둔다 — 줄머리의 `+`·`1.` 이 문단을 끊는 규칙은 CommonMark 와 Pandoc 이 다르다. 백틱은 넣지 않는다 — 짝 없는 백틱을 읽는
/// 규칙이 다르다. 둘 다 수식과 무관하다.
///
/// `$$` 뒤에 `\$$` 가 오는 문단은 뺀다. Pandoc 은 `\` 뒤의 `$$` 로도 `$$` 수식을 닫지만 우리는 `\$` 를 글자로 읽어 닫지 않는다. Go 판도 우리와
/// 같다 — Go 시험의 2,000개에는 그래서 갈리는 문단이 없을 뿐, 난수의 씨를 바꾸면 나온다.
fn paragraphs(n: usize) -> Vec<String> {
    const ATOMS: [&str; 14] = ["$", r"\$", r"\\", " ", "  ", "\nx", "x", "y", "1", "+", "가", "{", "}", r"\frac{a}{b}"];
    const TEXTS: [&str; 5] = ["a", "a $ b", "a $x$ b", "가 나", "{b}"];
    let mut seed = 1165_u64;
    let mut below = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut one = || {
        let mut p = String::new();
        for _ in 0..=below(16) {
            if below(8) == 0 {
                p.extend([r"\text{", TEXTS[below(TEXTS.len())], "}"]);
            } else {
                p += ATOMS[below(ATOMS.len())];
            }
        }
        let p = p.trim();
        let lead = if p.is_empty() || p.starts_with(|c: char| c == '{' || c.is_ascii_digit()) { "앞 " } else { "" };
        format!("P {lead}{p}")
    };
    let differs = testkit::re(r"(?s)\$\$.*\\\$\$");
    std::iter::repeat_with(&mut one).filter(|p| !differs.is_match(p)).take(n).collect()
}

/// Pandoc JSON 의 블록 하나에 든 InlineMath 의 글.
fn pandoc_math(v: &Value) -> Vec<String> {
    match v {
        Value::Object(o) if o.get("t").is_some_and(|t| t == "Math") => {
            let inline = o["c"][0]["t"] == "InlineMath";
            inline.then(|| fold(o["c"][1].as_str().unwrap())).into_iter().collect()
        }
        Value::Object(o) => o.values().flat_map(pandoc_math).collect(),
        Value::Array(a) => a.iter().flat_map(pandoc_math).collect(),
        _ => Vec::new(),
    }
}

/// 블록 하나에 든 `$…$` 의 글.
fn our_math(tree: &Tree, block: NodeId) -> Vec<String> {
    let (mut walk, mut out) = (Walk::new(block), Vec::new());
    while let Some((n, entering)) = walk.next(tree, WalkStatus::Continue) {
        if let Some(m) = tree.ext::<MathInline>(n).filter(|m| entering && !m.display) {
            out.push(fold(std::str::from_utf8(&m.tex).unwrap()));
        }
    }
    out
}

#[test]
fn inline_math_like_pandoc() {
    let mut cmd = Command::new("pandoc");
    cmd.args(["-f", "markdown-raw_tex-smart+tex_math_dollars", "-t", "json"]).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut pandoc = match cmd.spawn() {
        Ok(p) => p,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return eprintln!("pandoc 이 없어 건너뜀"),
        Err(e) => panic!("pandoc: {e}"),
    };
    let paras = paragraphs(2000);
    let src = paras.join("\n\n") + "\n";
    pandoc.stdin.take().unwrap().write_all(src.as_bytes()).unwrap();
    let out = pandoc.wait_with_output().unwrap();
    assert!(out.status.success());
    let json: Value = serde_json::from_slice(&out.stdout).unwrap();
    let want: Vec<_> = json["blocks"].as_array().unwrap().iter().map(pandoc_math).collect();

    let p = Pass::parse(src.as_bytes().into(), &Default::default(), &Default::default(), MAX_NESTING_DEPTH).unwrap();
    let tree = &p.cx.tree;
    let got: Vec<_> = tree.children(p.doc).map(|b| our_math(tree, b)).collect();

    assert_eq!((want.len(), got.len()), (paras.len(), paras.len()), "문단 수(pandoc, mdoc)");
    let bad: Vec<_> = (0..paras.len()).filter(|&i| want[i] != got[i]).collect();
    for &i in bad.iter().take(5) {
        eprintln!("문단 {:?}\n pandoc {:?}\n mdoc   {:?}", paras[i], want[i], got[i]);
    }
    assert!(bad.is_empty(), "pandoc 과 다른 문단 {} / {}", bad.len(), paras.len());
    let math = got.iter().flatten().count();
    assert!(math > 200, "수식이 {math}개뿐 — 견준 것이 거의 없다");
}
