//! 시험 전용 — `porting/samples`·`porting/edges` 의 표본을 읽고, 옮긴 함수의 결과와 견준다. 형식은 `porting/samples/README.md` 에 있다.
//! `PORT_SAMPLES_RECORD` 가 있으면 견주는 대신 다른 줄의 답을 지금 결과로 바꿔 쓴다([`settle`], `just record`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine as _;
pub use serde_json::{Map, Value, json};

/// 표본 한 줄.
pub struct Sample {
    pub id: String,
    pub from: Vec<String>,
    pub args: Vec<Value>,
    /// 콜백 이름 → `[{"in":[…],"out":[…]}]`. 콜백이 없으면 `null`.
    pub calls: Value,
    /// 새로 더한 줄이라 답이 아직 없으면 `null`.
    pub out: Value,
    /// 읽어 온 파일과 그 안의 줄(0부터). 지어낸 표본은 빈 경로다.
    pub at: (Arc<Path>, usize),
}

impl Default for Sample {
    fn default() -> Self {
        let at = (Arc::from(Path::new("")), 0);
        Sample { id: String::new(), from: Vec::new(), args: Vec::new(), calls: Value::Null, out: Value::Null, at }
    }
}

/// 표본 묶음의 폴더(`porting/` 아래) — 시험·문서에서 거둔 것과, 경계를 겨눠 만든 것(`porting/edges/README.md`).
const SETS: [&str; 2] = ["samples", "edges"];

/// 저장소에 있는 묶음의 폴더.
fn in_repo(set: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../porting").join(set)
}

/// 묶음을 읽을 폴더. `PORT_SAMPLES_DIR` 가 있으면 `samples` 대신 그 폴더다 — 상한을 풀어 만든 표본을 같은 시험으로 견준다(`just go-all`).
fn folder(set: &str) -> PathBuf {
    match std::env::var_os("PORT_SAMPLES_DIR") {
        Some(dir) if set == SETS[0] => dir.into(),
        _ => in_repo(set),
    }
}

fn read(dir: &Path, name: &str) -> String {
    let p = dir.join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// 폴더에 있는 함수들(`manifest.json` 의 `functions`).
fn functions(dir: &Path) -> Vec<Value> {
    let at = dir.display();
    let mut m: Value = serde_json::from_str(&read(dir, "manifest.json")).unwrap_or_else(|e| panic!("{at}/manifest.json: {e}"));
    let Value::Array(l) = m["functions"].take() else { panic!("{at}/manifest.json: functions 가 목록이 아님") };
    l
}

/// 함수 하나의 표본 모두(예: `diagram/er.Render`) — 묶음마다의 것을 잇는다. 어느 묶음에도 없거나 수가 manifest 와 다르면 panic 한다.
/// 저장소의 묶음에 있는 함수가 대신 읽는 폴더(`PORT_SAMPLES_DIR`)에 없어도 그렇다 — 경계 표본만 견주고 지나가지 않는다.
pub fn load(func: &str) -> Vec<Sample> {
    let find = |dir: &Path| functions(dir).into_iter().find(|f| f["fn"] == func);
    let mut list = Vec::new();
    for set in SETS {
        let dir = folder(set);
        match find(&dir) {
            Some(f) => list.extend(load_file(&dir, &f)),
            None => assert!(find(&in_repo(set)).is_none(), "{}/manifest.json 에 {func} 가 없음", dir.display()),
        }
    }
    assert!(!list.is_empty(), "manifest.json 에 {func} 가 없음");
    list
}

fn load_file(dir: &Path, f: &Value) -> Vec<Sample> {
    let name = f["file"].as_str().expect("file");
    let path: Arc<Path> = dir.join(name).into();
    let one = |(i, l)| Sample { at: (path.clone(), i), ..parse_line(l) };
    let list: Vec<Sample> = read(dir, name).lines().enumerate().map(one).collect();
    let at = dir.display();
    assert!(!list.is_empty(), "{at}/{name}: 표본이 없음");
    // 기록할 때는 줄을 더하거나 뺐을 수 있다 — 수는 `write_counts` 가 맞춘다
    assert!(recording() || Some(list.len() as u64) == f["samples"].as_u64(), "{at}/{name}: 표본 수가 manifest.json 과 다름");
    list
}

/// `.jsonl` 의 한 줄을 읽는다.
pub fn parse_line(line: &str) -> Sample {
    let mut v: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("표본 {line:.80}: {e}"));
    let Value::Array(args) = v["args"].take() else { panic!("args 가 목록이 아님: {line:.80}") };
    Sample {
        id: v["id"].as_str().expect("id").to_owned(),
        from: v["from"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_owned)).collect(),
        args,
        calls: v["calls"].take(),
        out: v["out"].take(),
        ..Sample::default()
    }
}

/// `float64` 값. `$float` 을 푼다.
pub fn float(v: &Value) -> f64 {
    match v["$float"].as_str() {
        Some("NaN") => f64::NAN,
        Some("+Inf") => f64::INFINITY,
        Some("-Inf") => f64::NEG_INFINITY,
        _ => v.as_f64().unwrap_or_else(|| panic!("수가 아님: {v}")),
    }
}

/// 옮긴 함수가 낸 소수를 표본의 꼴로 적는다. 무한대·NaN 은 `$float` 이다.
pub fn from_float(f: f64) -> Value {
    match f {
        _ if f.is_nan() => json!({"$float": "NaN"}),
        f64::INFINITY => json!({"$float": "+Inf"}),
        f64::NEG_INFINITY => json!({"$float": "-Inf"}),
        _ => json!(f),
    }
}

/// `string`·`[]byte` 값의 바이트. `null` 과 빠진 칸은 빈 글이다. `$base64`·`$repeat` 를 푼다.
pub fn bytes(v: &Value) -> Vec<u8> {
    match v {
        Value::Null => Vec::new(),
        Value::String(s) => s.clone().into_bytes(),
        Value::Object(o) => {
            if let Some(b) = o.get("$base64").and_then(Value::as_str) {
                return base64::engine::general_purpose::STANDARD.decode(b).expect("$base64");
            }
            let parts = o.get("$repeat").and_then(Value::as_array).unwrap_or_else(|| panic!("글이 아님: {v}"));
            parts.iter().flat_map(|p| bytes(&p[0]).repeat(p[1].as_u64().expect("횟수") as usize)).collect()
        }
        _ => panic!("글이 아님: {v}"),
    }
}

/// UTF-8 인 글. 아니면 `None`.
pub fn text(v: &Value) -> Option<String> {
    String::from_utf8(bytes(v)).ok()
}

/// 옮긴 함수가 낸 바이트를 표본의 꼴로 적는다.
pub fn from_bytes(b: &[u8]) -> Value {
    match std::str::from_utf8(b) {
        Ok(s) => Value::from(s),
        Err(_) => json!({ "$base64": base64::engine::general_purpose::STANDARD.encode(b) }),
    }
}

/// 다른 첫 자리. 같으면 `None`. 수는 값으로 견준다 — 둘 다 정수면 정수로, 아니면 `f64` 비트로(음의 0 은 0 과 다르다).
pub fn diff(want: &Value, got: &Value) -> Option<String> {
    diff_at("out", want, got)
}

fn diff_at(at: &str, want: &Value, got: &Value) -> Option<String> {
    match (want, got) {
        (Value::Number(a), Value::Number(b)) => {
            let int = |n: &serde_json::Number| n.as_i64().map(i128::from).or(n.as_u64().map(i128::from));
            let same = match (int(a), int(b)) {
                (Some(x), Some(y)) => x == y,
                _ => a.as_f64().map(f64::to_bits) == b.as_f64().map(f64::to_bits),
            };
            (!same).then(|| format!("{at}: 표본 {a}, 결과 {b}"))
        }
        (Value::String(a), Value::String(b)) => (a != b).then(|| {
            let n = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
            let near = |s: &str| String::from_utf8_lossy(&s.as_bytes()[n.saturating_sub(60)..s.len().min(n + 60)]).into_owned();
            format!("{at}: {n}번째 바이트부터 다름\n  표본 {:?}\n  결과 {:?}", near(a), near(b))
        }),
        (Value::Array(a), Value::Array(b)) => a
            .iter()
            .zip(b)
            .enumerate()
            .find_map(|(i, (x, y))| diff_at(&format!("{at}[{i}]"), x, y))
            .or_else(|| (a.len() != b.len()).then(|| format!("{at}: 표본 {}개, 결과 {}개", a.len(), b.len()))),
        (Value::Object(a), Value::Object(b)) => a
            .iter()
            .find_map(|(k, x)| match b.get(k) {
                Some(y) => diff_at(&format!("{at}.{k}"), x, y),
                None => Some(format!("{at}.{k}: 결과에 없음(표본 {x})")),
            })
            .or_else(|| b.iter().find(|(k, _)| !a.contains_key(*k)).map(|(k, y)| format!("{at}.{k}: 표본에 없음(결과 {y})"))),
        _ => (want != got).then(|| format!("{at}: 표본 {want}, 결과 {got}")),
    }
}

/// 답과 다른 것 하나.
pub struct Wrong {
    /// 답이 있는 파일과 줄(0부터).
    pub at: (Arc<Path>, usize),
    /// 바꿔 쓸 답 — `out` 칸의 값. 기록할 수 없으면 `None`(죽었거나 답이 표본 파일에 없는 것).
    pub got: Option<Value>,
    /// 사람에게 보일 글.
    pub text: String,
}

impl Wrong {
    /// 표본의 답과 견주어 다르면 낸다.
    pub fn of(s: &Sample, got: Value) -> Option<Wrong> {
        let d = diff(&s.out, &got)?;
        Some(Wrong { at: s.at.clone(), got: Some(got), text: format!("{} {:?}\n  {d}", s.id, s.from.first()) })
    }
}

/// 답을 다시 쓰는 중인지 — `PORT_SAMPLES_RECORD` 가 비어 있지 않다.
pub fn recording() -> bool {
    std::env::var_os("PORT_SAMPLES_RECORD").is_some_and(|v| !v.is_empty())
}

/// 다른 것이 있으면 실패한다. 기록하는 중이면 그 줄들의 `out` 을 바꿔 쓰고, 바꿔 쓸 수 없는 것만 실패로 남긴다.
pub fn settle(what: &str, total: usize, bad: Vec<Wrong>) {
    println!("{what}: 견준 것 {total}개, 다른 것 {}개", bad.len());
    assert!(total > 0, "{what}: 견준 것이 없음");
    let (write, left): (Vec<Wrong>, Vec<Wrong>) = bad.into_iter().partition(|w| recording() && w.got.is_some());
    rewrite(write.into_iter().map(|w| (w.at, w.got.expect("답"))), |line, got| with_out(line, &got));
    let text: Vec<&str> = left.iter().take(10).map(|w| &w.text[..]).collect();
    assert!(left.is_empty(), "{what}: {total}개 가운데 {}개가 다름\n{}", left.len(), text.join("\n"));
}

/// 줄들을 바꿔 쓴다. `line` 은 옛 줄과 바꿀 것을 받아 새 줄을 낸다. 나머지 줄은 바이트까지 그대로다. 파일은 프로세스 하나에서 한 번에 하나만 쓴다
/// (`cargo test` 는 시험 실행 파일을 차례로 돌린다).
pub fn rewrite<T>(items: impl IntoIterator<Item = ((Arc<Path>, usize), T)>, line: impl Fn(&str, T) -> String) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut files: std::collections::BTreeMap<Arc<Path>, Vec<(usize, T)>> = Default::default();
    for ((path, i), new) in items {
        files.entry(path).or_default().push((i, new));
    }
    for (path, list) in files {
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let n = list.len();
        for (i, new) in list {
            lines[i] = line(&lines[i], new);
        }
        swap(&path, &(lines.join("\n") + "\n"));
        write_counts(&path);
        println!("{}: {n}줄을 바꿔 씀", path.display());
    }
}

/// 파일을 통째로 바꿔 끼운다 — 나란히 도는 다른 시험이 쓰다 만 파일을 읽지 않는다.
fn swap(path: &Path, text: &str) {
    let new = path.with_extension("new");
    std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, path)).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

/// 표본 한 줄의 `out` 을 바꾼다. 없으면 끝에 더한다. `out` 은 줄의 마지막 칸이다(`porting/samples/README.md`).
fn with_out(line: &str, out: &Value) -> String {
    const KEY: &str = ",\"out\":";
    let body = line.trim_end().strip_suffix('}').unwrap_or_else(|| panic!("객체가 아님: {line:.80}"));
    // 콜백의 기록(`calls`)에도 `out` 이 있다 — 뒤가 통째로 값 하나인 자리가 줄의 `out` 이다
    let whole = |i: &usize| serde_json::from_str::<Value>(&body[i + KEY.len()..]).is_ok();
    let head = body.match_indices(KEY).map(|(i, _)| i).find(whole).map_or(body, |i| &body[..i]);
    format!("{head}{KEY}{}}}", to_json(out))
}

/// 표본에 적는 꼴의 JSON — 보이지 않는 글자도 이스케이프한다.
pub fn to_json(v: &Value) -> String {
    v.to_string().replace('\u{7f}', "\\u007f").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

/// 표본 파일의 줄 수와 크기를 `manifest.json` 에 맞춘다. 그 폴더에 없거나 적히지 않은 파일이면 아무것도 하지 않는다.
fn write_counts(path: &Path) {
    let manifest = path.with_file_name("manifest.json");
    let Ok(mut text) = std::fs::read_to_string(&manifest) else { return };
    let name = path.file_name().and_then(|n| n.to_str()).expect("파일 이름");
    let Some(at) = text.find(&format!("\"file\": \"{name}\"")) else { return };
    let body = std::fs::read(path).expect("방금 쓴 파일");
    // 서명 글에도 `}` 가 있다 — 항목은 홀로 선 줄의 `}` 에서 끝난다
    let end = at + text[at..].find("\n    }").expect("함수의 끝");
    let mut entry = text[at..end].to_owned();
    for (key, n) in [("samples", body.iter().filter(|b| **b == b'\n').count()), ("bytes", body.len())] {
        let key = format!("\"{key}\": ");
        let from = entry.find(&key).unwrap_or_else(|| panic!("{name}: {key} 가 없음")) + key.len();
        let to = from + entry[from..].bytes().take_while(u8::is_ascii_digit).count();
        entry.replace_range(from..to, &n.to_string());
    }
    text.replace_range(at..end, &entry);
    swap(&manifest, &text);
}

/// 표본을 모두 돌려 다른 것을 모아 한 번에 보인다. `call` 은 표본의 `out` 과 같은 꼴을 돌려준다.
pub fn check(func: &str, call: impl Fn(&Sample) -> Value) {
    let list = load(func);
    let bad = list.iter().filter_map(|s| Wrong::of(s, call(s))).collect();
    settle(func, list.len(), bad);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_reads() {
        for (set, least) in SETS.iter().zip([10_000, 3_000]) {
            let mut n = 0;
            for f in functions(&folder(set)) {
                for s in load_file(&folder(set), &f) {
                    assert_eq!(diff(&s.out, &s.out), None);
                    n += 1;
                }
            }
            assert!(n > least, "{set}: 표본이 {n}개뿐");
        }
    }

    /// `PORT_SAMPLES_DIR` 의 폴더에 저장소 표본의 함수가 빠짐없이 있다. [`load`] 도 부른 함수마다 보지만 여기서는 빠진 것을 한꺼번에 보인다.
    #[test]
    fn no_function_missing() {
        let names = |dir: &Path| functions(dir).iter().map(|f| f["fn"].as_str().expect("fn").to_owned()).collect::<Vec<_>>();
        let got = names(&folder(SETS[0]));
        let missing: Vec<_> = names(&in_repo(SETS[0])).into_iter().filter(|f| !got.contains(f)).collect();
        assert!(missing.is_empty(), "없는 함수 {missing:?}");
    }

    #[test]
    fn values() {
        assert_eq!(bytes(&json!({"$repeat": [["> ", 2], ["끝", 1]]})), "> > 끝".as_bytes());
        assert_eq!(bytes(&from_bytes(b"a\xff")), b"a\xff");
        assert_eq!(text(&from_bytes(b"\xff")), None);
        assert_eq!(bytes(&Value::Null), b"");
        for f in [0.0, -0.0, 1.5, f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            assert_eq!(float(&from_float(f)).to_bits(), f.to_bits());
        }
    }

    /// 답만 바뀌고 줄의 나머지는 그대로다. 콜백의 기록(`calls`)에 든 `out` 은 건드리지 않는다.
    #[test]
    fn with_out_changes_only_the_answer() {
        for (line, out, want) in [
            (r#"{"id":"a","args":[1],"out":[1e2,null]}"#, json!(["가", null]), r#"{"id":"a","args":[1],"out":["가",null]}"#),
            (r#"{"id":"a","args":[1]}"#, json!([2]), r#"{"id":"a","args":[1],"out":[2]}"#),
            (
                r#"{"id":"a","args":[",\"out\":1}"],"calls":{"F":[{"in":["x"],"out":["y"]}]},"out":[{"HTML":",\"out\":"}]}"#,
                json!([3]),
                r#"{"id":"a","args":[",\"out\":1}"],"calls":{"F":[{"in":["x"],"out":["y"]}]},"out":[3]}"#,
            ),
            (
                r#"{"id":"a","args":[],"calls":{"F":[{"in":["x"],"out":["y"]}]}}"#,
                json!([3]),
                r#"{"id":"a","args":[],"calls":{"F":[{"in":["x"],"out":["y"]}]},"out":[3]}"#,
            ),
            (
                r#"{"fn":"f","args":[],"out":[0]}"#,
                json!(["\u{7f}\u{2028}\n"]),
                r#"{"fn":"f","args":[],"out":["\u007f\u2028\n"]}"#,
            ),
        ] {
            assert_eq!(with_out(line, &out), want);
            assert_eq!(diff(&parse_line_out(want), &out), None);
        }
    }

    fn parse_line_out(line: &str) -> Value {
        serde_json::from_str::<Value>(line).unwrap()["out"].take()
    }

    /// 바꾸지 않은 줄은 바이트까지 그대로이고, `manifest.json` 은 그 파일의 수만 바뀐다.
    #[test]
    fn rewrite_keeps_other_lines_and_counts() {
        let dir = std::env::temp_dir().join(format!("port-samples-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let entry = |f: &str, n, b| {
            format!(
                "    {{\n      \"file\": \"{f}\",\n      \"signature\": \"f() → {{A, B}}\",\n      \"samples\": {n},\n      \"bytes\": {b}\n    }}"
            )
        };
        let manifest =
            |n, b| format!("{{\n  \"functions\": [\n{},\n{}\n  ]\n}}\n", entry("a.jsonl", n, b), entry("b.jsonl", 7, 8));
        std::fs::write(dir.join("manifest.json"), manifest(1, 1)).unwrap();
        let odd = "{ \"id\" : \"x\",\"args\":[1.50],  \"out\":[1e2] }";
        std::fs::write(dir.join("a.jsonl"), format!("{odd}\n{{\"id\":\"y\",\"args\":[]}}\n")).unwrap();
        let path: Arc<Path> = dir.join("a.jsonl").into();
        rewrite([((path.clone(), 1), json!([5]))], |line, out| with_out(line, &out));
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, format!("{odd}\n{{\"id\":\"y\",\"args\":[],\"out\":[5]}}\n"));
        assert_eq!(std::fs::read_to_string(dir.join("manifest.json")).unwrap(), manifest(2, text.len()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn diffs() {
        let p = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        for (a, b, same) in [
            ("1", "1.0", true),
            ("0", "-0", false),
            ("0", "-0.0", false),
            ("9007199254740993", "9007199254740992", false),
            ("0.1", "0.10000000000000002", false),
            (r#"{"a":1,"b":2}"#, r#"{"b":2,"a":1}"#, true),
            (r#"{"a":1}"#, r#"{"a":1,"b":null}"#, false),
            (r#"{"a":1,"b":null}"#, r#"{"a":1}"#, false),
            ("[]", "null", false),
            ("[1]", "[1,2]", false),
            ("[1,2]", "[1]", false),
            (r#""1""#, "1", false),
            (r#""가나""#, r#""가다""#, false),
        ] {
            assert_eq!(diff(&p(a), &p(b)).is_none(), same, "{a} / {b}");
        }
    }
}
