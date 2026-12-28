//! Go 판(chroma)이 낸 결과와 견준다. 정답의 형식은 `porting/lexers/README.md`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use highlight::{Lexer, Token};
use serde_json::Value;

/// 제 언어가 아닌 렉서에 넣는 길이(`porting/rsdata/lex.go` 의 `crossLimit`)
const CROSS_LIMIT: usize = 2048;

struct Input {
    name: String,
    lang: Option<Lexer>,
    text: String,
}

fn read(file: &str) -> String {
    let path = format!("{}/../../porting/lexers/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn inputs() -> Vec<Input> {
    let text = |v: &Value, key: &str| v[key].as_str().unwrap().to_owned();
    let line = |l: &str| {
        let v: Value = serde_json::from_str(l).unwrap();
        let lang = Some(text(&v, "lang")).filter(|l| !l.is_empty());
        Input { name: text(&v, "name"), lang: lang.map(|l| highlight::get(&l).unwrap()), text: text(&v, "text") }
    };
    read("inputs.jsonl").lines().map(line).collect()
}

fn fnv(parts: impl IntoIterator<Item = impl AsRef<[u8]>>) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for b in part.as_ref() {
            h = (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    format!("{:08x}", h as u32)
}

fn token_hash(tokens: &[Token]) -> String {
    fnv(tokens.iter().map(|t| format!("{}\0{}\0", t.kind.0, t.text.as_str())))
}

/// 모든 렉서에 모든 글을 넣는다. 한 언어만 볼 때는 `HIGHLIGHT_LEXER=이름`.
#[test]
fn tokens() {
    let inputs = inputs();
    let answers = read("tokens.tsv");
    let answers: Vec<&str> = answers.lines().collect();
    assert_eq!(answers.len(), highlight::lexers().count());
    let only = std::env::var("HIGHLIGHT_LEXER").ok();
    let next = AtomicUsize::new(0);
    let wrong = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(4));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(line) = answers.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (name, cells) = line.split_once('\t').unwrap();
                    if only.as_ref().is_some_and(|o| o != name) {
                        continue;
                    }
                    let lexer = highlight::get(name).unwrap();
                    let cells: Vec<&str> = cells.split(' ').collect();
                    assert_eq!(cells.len(), inputs.len());
                    for (input, want) in inputs.iter().zip(cells) {
                        let text = if input.lang == Some(lexer) {
                            &input.text
                        } else {
                            &input.text[..input.text.floor_char_boundary(CROSS_LIMIT)]
                        };
                        let got = lexer.tokenise(text.as_bytes());
                        let same = match &got {
                            Ok(tokens) => token_hash(tokens) == want,
                            Err(_) => want == "panic" || want == "endless",
                        };
                        if !same {
                            wrong.lock().unwrap().push(format!("{name}: {} (오류 {:?})", input.name, got.err()));
                        }
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{}개\n{}", wrong.len(), wrong[..wrong.len().min(50)].join("\n"));
}

#[test]
fn names() {
    let inputs = inputs();
    let name = |l: Option<Lexer>| l.map_or("-", |l| l.name()).to_owned();
    let mut wrong = Vec::new();
    for line in read("names.tsv").lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        let input = |i: &str| &inputs[i.parse::<usize>().unwrap()];
        let got = match cells[0] {
            "names" => {
                assert_eq!(highlight::names(), cells[1..]);
                continue;
            }
            "get" => name(highlight::get(cells[1])),
            "match" => name(highlight::match_filename(cells[1])),
            "analyse" => name(highlight::analyse(&input(cells[1]).text)),
            "html" => {
                let i = input(cells[1]);
                let tokens = i.lang.unwrap().tokenise(i.text.as_bytes()).unwrap();
                fnv([highlight::to_html(&tokens, "hl-")])
            }
            other => panic!("모르는 줄 {other}"),
        };
        if got != cells[2] {
            wrong.push(format!("{line} → {got}"));
        }
    }
    assert!(wrong.is_empty(), "{}개\n{}", wrong.len(), wrong.join("\n"));
}
