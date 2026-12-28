//! 시험 전용 — `porting/samples`·`porting/edges` 의 표본을 읽고, 옮긴 함수의 결과와 견준다. 형식은 `porting/samples/README.md` 에 있다.

use std::path::{Path, PathBuf};

use base64::Engine as _;
pub use serde_json::{Map, Value, json};

/// 표본 한 줄.
pub struct Sample {
    pub id: String,
    pub from: Vec<String>,
    pub args: Vec<Value>,
    /// 콜백 이름 → `[{"in":[…],"out":[…]}]`. 콜백이 없으면 `null`.
    pub calls: Value,
    pub out: Value,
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
    let list: Vec<Sample> = read(dir, name).lines().map(parse_line).collect();
    let at = dir.display();
    assert!(!list.is_empty(), "{at}/{name}: 표본이 없음");
    assert_eq!(Some(list.len() as u64), f["samples"].as_u64(), "{at}/{name}: 표본 수가 manifest.json 과 다름");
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

/// 표본을 모두 돌려 다른 것을 모아 한 번에 보인다. `call` 은 표본의 `out` 과 같은 꼴을 돌려준다.
pub fn check(func: &str, call: impl Fn(&Sample) -> Value) {
    let list = load(func);
    let bad: Vec<String> =
        list.iter().filter_map(|s| diff(&s.out, &call(s)).map(|d| format!("{} {:?}\n  {d}", s.id, s.from.first()))).collect();
    println!("{func}: 견준 것 {}개, 다른 것 {}개", list.len(), bad.len());
    assert!(bad.is_empty(), "{func}: {}개 가운데 {}개가 다름\n{}", list.len(), bad.len(), bad[..bad.len().min(10)].join("\n"));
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
