//! Go 판(chroma)이 낸 결과와 견준다. 정답의 형식은 `porting/lexers/README.md`.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use highlight::{Lexer, Token};
use port_samples::{recording, rewrite};
use serde_json::Value;

/// 제 언어가 아닌 렉서에 넣는 길이(`porting/rsdata/lex.go` 의 `crossLimit`)
const CROSS_LIMIT: usize = 2048;

struct Input {
    name: String,
    lang: Option<Lexer>,
    text: String,
}

fn path(file: &str) -> String {
    format!("{}/../../porting/lexers/{file}", env!("CARGO_MANIFEST_DIR"))
}

fn read(file: &str) -> String {
    let path = path(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// 줄의 칸 하나를 바꿔 쓴다(줄·칸은 0부터).
fn record(file: &str, sep: &str, cells: Vec<(usize, usize, String)>) {
    let path: std::sync::Arc<Path> = Path::new(&path(file)).into();
    rewrite(cells.into_iter().map(|(i, k, new)| ((path.clone(), i), (k, new))), |line, (k, new)| {
        // tokens.tsv 는 이름 뒤만 빈칸으로 나뉜다
        let (head, rest) = if sep == " " { line.split_once('\t').unwrap() } else { ("", line) };
        let mut f: Vec<&str> = rest.split(sep).collect();
        f[k] = &new;
        let rest = f.join(sep);
        if sep == " " { format!("{head}\t{rest}") } else { rest }
    });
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
    let fresh = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(4));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some((i, line)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, answers.get(i)?))) {
                    let (name, cells) = line.split_once('\t').unwrap();
                    if only.as_ref().is_some_and(|o| o != name) {
                        continue;
                    }
                    let lexer = highlight::get(name).unwrap();
                    let cells: Vec<&str> = cells.split(' ').collect();
                    assert_eq!(cells.len(), inputs.len());
                    for (k, (input, want)) in inputs.iter().zip(cells).enumerate() {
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
                        if let (false, true, Ok(tokens)) = (same, recording(), &got) {
                            fresh.lock().unwrap().push((i, k, token_hash(tokens)));
                        } else if !same {
                            wrong.lock().unwrap().push(format!("{name}: {} (오류 {:?})", input.name, got.err()));
                        }
                    }
                }
            });
        }
    });
    record("tokens.tsv", " ", fresh.into_inner().unwrap());
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{}개\n{}", wrong.len(), wrong[..wrong.len().min(50)].join("\n"));
}

#[test]
fn names() {
    let inputs = inputs();
    let name = |l: Option<Lexer>| l.map_or("-", |l| l.name()).to_owned();
    let (mut wrong, mut fresh) = (Vec::new(), Vec::new());
    for (i, line) in read("names.tsv").lines().enumerate() {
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
        if got != cells[2] && recording() {
            fresh.push((i, 2, got));
        } else if got != cells[2] {
            wrong.push(format!("{line} → {got}"));
        }
    }
    record("names.tsv", "\t", fresh);
    assert!(wrong.is_empty(), "{}개\n{}", wrong.len(), wrong.join("\n"));
}
