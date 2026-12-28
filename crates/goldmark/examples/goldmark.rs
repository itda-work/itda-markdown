//! 파일 하나를 바꾸거나 시간을 잰다. Go 쪽 짝은 `go run ./porting/goldmarkgen show|bench` 다.
//!
//! `cargo run --release -p goldmark --example goldmark -- <mdoc|full|tree> <파일>` · `… bench <파일> <초>`

#[path = "../tests/common/mod.rs"]
mod common;

use std::io::Write as _;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(mode), Some(path)) = (args.first(), args.get(1)) else {
        eprintln!("쓰는 법: <mdoc|full|tree> <파일> | bench <파일> <초>");
        std::process::exit(2);
    };
    let src = std::fs::read(path).expect("파일을 읽지 못함");
    if mode == "bench" {
        let limit = Duration::from_secs_f64(args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1.0));
        let md = common::new_mdoc();
        let (start, mut best, mut n) = (Instant::now(), Duration::MAX, 0);
        while n < 3 || start.elapsed() < limit {
            let t = Instant::now();
            let out = md.convert(&src).expect("변환 실패");
            best = best.min(t.elapsed());
            std::hint::black_box(out);
            n += 1;
        }
        println!("{}", best.as_nanos());
        return;
    }
    let o = common::Pair::new().render(&src);
    let out = match mode.as_str() {
        "mdoc" => o.mdoc,
        "full" => o.full,
        _ => o.tree.into_bytes(),
    };
    std::io::stdout().write_all(&out).expect("출력 실패");
}
