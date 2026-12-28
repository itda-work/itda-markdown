//! 깊거나 긴 입력에서 스택이 넘치지 않고, 원본이 선형인 데서 제곱으로 느려지지 않는지 본다.
//!
//! 시험 스레드의 스택은 256KB 로 줄인다. 시간 한도는 최적화하지 않은 빌드와 바쁜 기계에서도 넉넉한 값이라, 제곱이 되면 걸리고
//! 상수 배의 느려짐은 걸리지 않는다. Go 와 견준 값은 `porting/goldmarkgen/README.md` 의 방법으로 잰다.

mod common;

use std::time::{Duration, Instant};

fn run(name: &str, src: String) {
    let name = name.to_owned();
    std::thread::Builder::new()
        .stack_size(256 << 10)
        .spawn(move || {
            let t = Instant::now();
            let pair = common::Pair::new();
            let o = pair.render(src.as_bytes());
            assert!(!o.mdoc.is_empty() && !o.full.is_empty(), "{name}: 빈 결과");
            println!("{name}: {:?}", t.elapsed());
            assert!(t.elapsed() < Duration::from_secs(20), "{name}: {:?}", t.elapsed());
        })
        .unwrap()
        .join()
        .unwrap();
}

/// 트리의 깊이만큼 재귀하면 넘치는 입력. 원본도 깊이의 제곱이 걸리므로 수천 겹까지만 본다.
#[test]
fn deep_nesting() {
    let n = 3000;
    run("인용", format!("{}a", ">".repeat(n)));
    run("목록", format!("{}a", "- ".repeat(n)));
    run("강조", format!("{}a{}", "*a **a ".repeat(n), "b** b*".repeat(n)));
    run("그림", format!("{}a{}", "![".repeat(n), "](b)".repeat(n)));
    run("각주", format!("[^1]\n\n{}a", "[^1]: ".repeat(n)));
}

/// 원본의 성능 시험(extra_test.go)과 같은 입력.
#[test]
fn unclosed_inlines() {
    let n = 50_000;
    run("[[[…]]]", "[".repeat(n) + &"]".repeat(n));
    run("<?", format!("a {}", "<?".repeat(n)));
    run("CDATA", "a <![CDATA[".repeat(n));
    run("선언", "a <!A ".repeat(n));
    run("주석", "a <!-- ".repeat(n));
}

#[test]
fn long_runs() {
    let n = 100_000;
    run("*", "*".repeat(n));
    run("_", "_".repeat(n));
    run("`", "`".repeat(n));
    run("[", "[".repeat(n));
    run("![", "![".repeat(n));
    run("\\", "\\".repeat(n));
    run("&", "&".repeat(n));
    run("#", "#".repeat(n));
    run("문단 줄", "a\n".repeat(n));
    run("빈 줄", "a\n\n".repeat(n / 2));
    run("* a", "* a\n".repeat(n / 4));
    run("표", format!("|a|\n|-|\n{}", "|b|\n".repeat(n / 4)));
    run("참조", (0..n / 10).map(|i| format!("[a{i}]: /u\n[a{i}]\n\n")).collect());
}

/// 짧은 정의 하나를 많이 참조해도 주소를 참조마다 베끼지 않는다.
#[test]
fn shared_reference() {
    let url = "u".repeat(50_000);
    let src = format!("[a]: /{url}\n\n{}", "[a] ".repeat(200));
    let md = common::new_mdoc();
    let mut cx = goldmark::parser::Context::new();
    let doc = md.parser.parse(&mut goldmark::text::SourceReader::new(src.as_bytes()), &mut cx).unwrap();
    let p = cx.tree.last_child(doc).unwrap();
    let links: Vec<_> = cx.tree.children(p).filter_map(|c| cx.tree[c].link()).collect();
    assert_eq!(links.len(), 200);
    assert!(links.iter().all(|l| std::sync::Arc::ptr_eq(&l.destination, &links[0].destination)));
}
