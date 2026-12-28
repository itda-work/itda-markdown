//! 렌더 시간과 스택을 잰다. 속도의 Go 쪽 짝은 `go run ./porting/samplegen bench <파일> <초>` 다.
//!
//! `cargo run --release -p mdoc --example measure -- bench <파일> <초>` · `… stack`
//!
//! 스택은 글마다 크기를 정한 스레드에서 렌더하는 자신을 다시 띄워, 넘치지 않는 가장 작은 크기를 둘로 나눠 찾는다. 넘치면 프로세스가 죽는다.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use mdoc::chart::{CHART_MAX_CATS, CHART_MAX_SERIES, chart_type_names};
use mdoc::{Options, render};

/// 차트 종류마다 하나씩, 항목 cats 개·계열 series 개의 표로 그린다. head 는 줄마다 앞에 붙는다.
fn charts(head: &str, cats: usize, series: usize) -> String {
    let row = |f: &dyn Fn(usize) -> String| format!("{head}| {} |\n", (0..=series).map(f).collect::<Vec<_>>().join(" | "));
    let rows: String =
        (0..cats).map(|i| row(&|k| if k == 0 { format!("항목{i}") } else { format!("{}", (i * 7 + k * 3) % 50 + 1) })).collect();
    let table = row(&|k| format!("열{k}")) + &row(&|_| "---".to_owned()) + &rows;
    chart_type_names().iter().map(|t| format!("{head}:::chart {{type={t}}}\n{table}{head}:::\n{head}\n")).collect()
}

/// 색칠하는 모든 언어의 짧은 코드 블록. 언어마다 정규식을 처음 짓는다.
fn languages() -> String {
    let code = "# a\n<b c=\"d\">{e: [1, 2.5]}</b>\nif x == 'y' { return \"z\" } // 글\n";
    let name = |l: highlight::Lexer| l.aliases().first().copied().unwrap_or(l.name()).to_owned();
    highlight::lexers().map(|l| format!("```{}\n{code}```\n\n", name(l))).collect()
}

/// 상한까지 겹친 글들.
fn docs() -> Vec<(&'static str, String)> {
    let indented = |n: usize, item: &str, step: usize| -> String {
        (0..n)
            .map(|k| format!("{}{}\n", " ".repeat(k * step), item.replace('\n', &format!("\n{}", " ".repeat(k * step)))))
            .collect()
    };
    let deep = "> ".repeat(63);
    let inline = "*a **b ".repeat(250) + &"c** d* ".repeat(250); // 구분자 1000개가 상한이라 500겹
    let math = "\\frac{1}{".repeat(31) + "2" + &"}".repeat(31);
    let loops = "loop 되풀이\n".repeat(10) + "A->>B: 글\n" + &"end\n".repeat(10);
    let chain: String = (0..149).map(|i| format!("n{i} --> n{}\n", i + 1)).collect();
    let states: String = (0..199).map(|i| format!("s{i} --> s{}\n", i + 1)).collect();
    let fence = |body: String| format!("```mermaid\n{body}```\n");
    vec![
        ("보통 글", "# 제목\n\n글 **굵게** `코드` [링크](a.md)\n\n- 항목\n".into()),
        ("인용 64겹", "> ".repeat(64) + "글\n"),
        ("목록 64겹", "- ".repeat(64) + "글\n"),
        ("들여쓴 목록 64겹", indented(64, "- 단계", 2)),
        ("인용·목록 64겹", "> - ".repeat(32) + "글\n"),
        ("::: 64겹", ":::box\n".repeat(64) + "글\n" + &":::\n".repeat(64)),
        ("발표자 노트 안 ::: 63겹", ":::speaker\n".to_owned() + &":::box\n".repeat(63) + "글\n" + &":::\n".repeat(64)),
        ("알림 64겹", (1..=64).map(|k| format!("{}[!NOTE]\n", "> ".repeat(k))).collect::<String>() + &"> ".repeat(64) + "글\n"),
        ("정의 목록 64겹", indented(64, "용어\n: 설명\n", 2)),
        ("상한을 넘은 인용(원문 글자)", "> ".repeat(20_000) + "글\n"),
        ("강조 500겹", inline.clone()),
        ("그림 설명 199겹", "![".repeat(199) + "글" + &"](a.png)".repeat(199)),
        ("링크 표시 199겹", "[".repeat(199) + "글" + &"](a.md)".repeat(199)),
        ("인용 63겹 안 목록·강조 500겹", format!("{deep}- {inline}\n")),
        ("인용 63겹 안 목록·그림 199겹", format!("{deep}- {}글{}\n", "![".repeat(199), "](a.png)".repeat(199))),
        ("인용 63겹 안 수식 31겹", format!("{deep}${math}$\n")),
        ("인용 63겹 안 표의 강조", format!("{deep}| a |\n{deep}|---|\n{deep}| {inline} |\n")),
        ("시퀀스 묶음 10겹", fence(format!("sequenceDiagram\n{loops}"))),
        ("순서도 노드 150개 사슬", fence(format!("flowchart TD\n{chain}"))),
        ("상태도 상태 200개 사슬", fence(format!("stateDiagram-v2\n{states}"))),
        ("머리말 흐름 목록 100겹", format!("---\nx: {}{}\n---\n글\n", "[".repeat(100), "]".repeat(100))),
        ("머리말 흐름 목록 1000겹", format!("---\nx: {}{}\n---\n글\n", "[".repeat(1000), "]".repeat(1000))),
        ("머리말 흐름 목록 9990겹", format!("---\nx: {}{}\n---\n글\n", "[".repeat(9990), "]".repeat(9990))),
        ("머리말 블록 목록 9990겹", format!("---\nx:\n  {}1\n---\n글\n", "- ".repeat(9990))),
        ("모든 종류의 차트", charts("", 4, 3)),
        ("항목·계열이 상한인 차트", charts("", CHART_MAX_CATS, CHART_MAX_SERIES)),
        ("인용 62겹 안 차트", charts(&"> ".repeat(62), 4, 3)),
        ("KPI 정의 목록 200개", format!(":::kpi\n{}:::\n", "매출\n: 12억 원\n: ▲ 3%\n\n".repeat(200))),
        ("모든 언어의 코드", languages()),
        ("괄호 30000겹 JSON", format!("```json\n{}{}\n```\n", "[".repeat(30_000), "]".repeat(30_000))),
        ("괄호 30000겹 Go", format!("```go\nvar x = {}1{}\n```\n", "(".repeat(30_000), ")".repeat(30_000))),
        ("글자열 하나가 60KB 인 Python", format!("```python\nx = \"\"\"{}\"\"\"\n```\n", "가나 \\n ".repeat(6000))),
        ("요소 5000겹 HTML", format!("```html\n{}{}\n```\n", "<b>".repeat(5000), "</b>".repeat(5000))),
        ("코드가 든 markdown 코드", format!("````markdown\n{}````\n", "```go\nfunc f() {}\n```\n\n".repeat(200))),
        ("인용 63겹 안 코드", format!("{deep}```go\n{}{deep}```\n", format!("{deep}func f() {{}}\n").repeat(200))),
    ]
}

/// 글 하나를 스택 kb 의 스레드에서 렌더하고 결과의 크기를 적는다. warm 이면 큰 스택의 스레드에서 먼저 한 번 그린다(처음 부를 때만 하는 정규식
/// 짓기가 재는 데서 빠진다. 그림·수식은 기억한 결과를 쓰게 된다).
fn child(i: usize, kb: usize, warm: bool) {
    let src = docs().swap_remove(i).1;
    let on = |kb: usize| {
        let src = src.clone();
        let run = move || render(src.as_bytes(), &Options { speaker: true, ..Options::default() }).expect("렌더 실패");
        std::thread::Builder::new().stack_size(kb << 10).spawn(run).unwrap().join().unwrap()
    };
    if warm {
        on(256 << 10);
    }
    let r = on(kb);
    println!("{}바이트 경고 {}", r.html.len(), r.warnings.len());
}

fn stack() {
    let me = std::env::current_exe().unwrap();
    let ok = |i: usize, kb: usize, warm: bool| {
        let args = ["child".to_owned(), i.to_string(), kb.to_string(), warm.to_string()];
        let out = Command::new(&me).args(args).stderr(Stdio::null()).output().unwrap();
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    println!("| 글 | 처음 부를 때(KB) | 다시 부를 때(KB) | 1MB | 2MB | 8MB | 결과 |\n|---|---:|---:|---|---|---|---|");
    for (i, (name, _)) in docs().iter().enumerate() {
        const MOST: usize = 256 << 10;
        let Some(out) = ok(i, MOST, false) else {
            println!("| {name} | {MOST} 넘음 | | 안 됨 | 안 됨 | 안 됨 | |");
            continue;
        };
        let need = |warm: bool| {
            let (mut lo, mut hi) = (0, MOST); // lo 는 넘치고 hi 는 된다
            while hi - lo > 16 {
                let mid = (lo + hi) / 2;
                if ok(i, mid, warm).is_some() { hi = mid } else { lo = mid }
            }
            hi
        };
        let fits = |mb: usize| if ok(i, mb << 10, false).is_some() { "됨" } else { "안 됨" };
        println!("| {name} | {} | {} | {} | {} | {} | {out} |", need(false), need(true), fits(1), fits(2), fits(8));
    }
}

fn bench(path: &str, secs: f64) {
    let src = std::fs::read(path).expect("파일을 읽지 못함");
    let (start, mut first, mut best, mut n) = (Instant::now(), None, Duration::MAX, 0);
    while n < 3 || start.elapsed().as_secs_f64() < secs {
        let t = Instant::now();
        std::hint::black_box(render(&src, &Options::default()).expect("렌더 실패"));
        first.get_or_insert(t.elapsed());
        best = best.min(t.elapsed());
        n += 1;
    }
    println!("{} {}", first.unwrap().as_nanos(), best.as_nanos());
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["bench", path, secs] => bench(path, secs.parse().expect("초")),
        ["stack"] => stack(),
        ["child", i, kb, warm] => child(i.parse().unwrap(), kb.parse().unwrap(), warm == "true"),
        _ => {
            eprintln!("쓰는 법: bench <파일> <초> | stack");
            std::process::exit(2);
        }
    }
}
