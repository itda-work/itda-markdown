//! `porting/edgegen` 이 yaml.v3 으로 낸 표본 — 노드의 모든 칸, 스칼라를 형으로 바꾼 값과 오류, 다시 쓴 글을 견준다.

use port_samples::{Sample, Value, bytes, check, diff, from_bytes, json, load};
use yaml::{Doc, Kind, Node, marshal, parse};

/// 0 값인 칸을 뺀다(표본의 꼴).
fn object(fields: Vec<(&str, Value)>) -> Value {
    let zero = |v: &Value| *v == json!(0) || *v == json!("") || *v == json!([]) || v.is_null();
    Value::Object(fields.into_iter().filter(|(_, v)| !zero(v)).map(|(k, v)| (k.to_owned(), v)).collect())
}

fn error(e: &[u8]) -> Value {
    json!({ "$error": from_bytes(&[b"yaml: ", e].concat()) })
}

fn decoded<T: Into<Value>>(r: Result<Option<T>, Vec<u8>>) -> Value {
    match r {
        Ok(v) => v.map_or(Value::Null, Into::into),
        Err(e) => error(&e),
    }
}

fn float(f: f64) -> Value {
    match f {
        f if f.is_nan() => json!({"$float": "NaN"}),
        f64::INFINITY => json!({"$float": "+Inf"}),
        f64::NEG_INFINITY => json!({"$float": "-Inf"}),
        f => json!(f),
    }
}

fn node(n: &Node) -> Value {
    let kind = match n.kind {
        Kind::Sequence => 2,
        Kind::Mapping => 4,
        Kind::Scalar => 8,
        Kind::Alias => 16,
    };
    let decode = match n.kind {
        Kind::Scalar => {
            json!([decoded(n.decode_bool()), decoded(n.decode_int()), decoded(n.decode_float().map(|f| f.map(float)))])
        }
        _ => Value::Null,
    };
    object(vec![
        ("Kind", json!(kind)),
        ("Style", json!(n.style)),
        ("Tag", from_bytes(&n.tag)),
        ("Value", json!(n.value)),
        ("Anchor", json!(n.anchor)),
        ("Line", json!(n.line)),
        ("Head", json!(n.head_comment)),
        ("LineTail", json!(n.line_comment)),
        ("Foot", json!(n.foot_comment)),
        ("Children", json!(n.children)),
        ("Alias", json!(n.alias)),
        ("Decode", decode),
    ])
}

fn unmarshal(s: &Sample) -> Value {
    match parse(bytes(&s.args[0])) {
        Ok(Doc { nodes }) if nodes.is_empty() => json!([null, "", null]),
        Ok(Doc { nodes }) => json!([nodes.iter().map(node).collect::<Vec<_>>(), marshal(&nodes, 0), null]),
        Err(e) => json!([null, "", error(e.as_bytes())]),
    }
}

#[test]
fn unmarshal_samples() {
    check("yaml.Unmarshal", unmarshal);
}

/// 읽개가 바이트를 거르는 오류 문구가 저마다 표본에 한 번은 나온다. 나머지 문구는 `crates/diagram` 의 `yaml_messages` 가 센다.
#[test]
fn reader_messages() {
    let source = include_str!("../src/lib.rs");
    let start = source.find("fn decode_char").expect("decode_char");
    let body = &source[start..start + source[start..].find("\n}\n").expect("끝")];
    let messages: Vec<&str> =
        body.split("Err(\"").skip(1).chain(body.split("ok_or(\"").skip(1)).map(|m| &m[..m.find('"').unwrap()]).collect();
    assert_eq!(messages.len(), 9, "{messages:?}");
    let list = load("yaml.Unmarshal");
    let outs: Vec<&str> = list.iter().filter_map(|s| s.out[2]["$error"].as_str()).collect();
    let missing: Vec<&&str> = messages.iter().filter(|m| !outs.iter().any(|o| o.ends_with(**m))).collect();
    assert!(missing.is_empty(), "표본에 없는 문구: {missing:?}");
}

/// 여러 글의 노드를 이어도 다시 쓴 글이 같다.
#[test]
fn append_keeps_nodes() {
    let mut all = Doc::default();
    let texts = ["a: &x [1]\nb: *x\n", "# 빈 글\n", "- c # 옆\n- {d: e}\n"];
    let roots: Vec<_> = texts.iter().map(|t| all.append(parse(t).unwrap())).collect();
    assert_eq!(roots[1], None);
    for (t, r) in texts.iter().zip(&roots) {
        if let Some(r) = *r {
            assert_eq!(marshal(&all.nodes, r), marshal(&parse(t).unwrap().nodes, 0));
        }
    }
    let alias = all.nodes.iter().find(|n| n.kind == Kind::Alias).unwrap();
    assert_eq!(all.nodes[alias.alias].anchor, "x");
}

/// 흐름 목록 안 `[키: ]` 의 빈 값의 줄을 `got` 것으로 바꾸고, 바꾼 수를 돌려준다. yaml.v3 이 낡은 토큰을 읽어 줄이 어긋날 수 있는 하나뿐인
/// 자리다(`PORTING.md`). 중괄호로 적은 `[{키: }]` 는 다른 길로 읽으니 그대로 견준다 — 노드에는 둘을 가르는 칸이 없어, 매핑에 앵커나 태그가
/// 있거나 그 줄에 `{` 가 있으면 중괄호로 적은 것으로 본다.
fn forgive_stale_lines(src: &[u8], want: &mut Value, got: &Value) -> usize {
    // UTF-16 등 줄을 가르지 못하는 글은 글 전체를 한 줄로 본다
    let text = std::str::from_utf8(src).ok().map(|t| t.replace("\r\n", "\n"));
    let lines: Option<Vec<&str>> = text.as_ref().map(|t| t.split(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']).collect());
    let braced = |pair: &Value| match &lines {
        Some(l) => l.get(pair["Line"].as_u64().unwrap() as usize - 1).is_none_or(|l| l.contains('{')),
        None => src.contains(&b'{'),
    };
    let mut n = 0;
    for seq in got[0].as_array().into_iter().flatten().filter(|s| s["Kind"] == json!(2)) {
        for pair in seq["Children"].as_array().into_iter().flatten().map(|c| &got[0][c.as_u64().unwrap() as usize]) {
            let Some([_, v]) = pair["Children"].as_array().map(Vec::as_slice).filter(|_| pair["Kind"] == json!(4)) else {
                continue;
            };
            let v = v.as_u64().unwrap() as usize;
            let (empty, line) = (&got[0][v], &got[0][v]["Line"]);
            let flow = u64::from(yaml::style::FLOW);
            if seq["Style"].as_u64().unwrap_or(0) & flow != 0
                && pair["Style"] == json!(flow)
                && pair["Anchor"].is_null()
                && !braced(pair)
                && empty["Tag"] == json!("!!null")
                && [&empty["Value"], &empty["Style"], &empty["Anchor"]].iter().all(|v| v.is_null())
                && let Some(w) = want[0].get_mut(v).and_then(|w| w.get_mut("Line")).filter(|w| *w != line)
            {
                *w = line.clone();
                n += 1;
            }
        }
    }
    n
}

/// 줄 예외는 중괄호 없는 `[키: ]` 의 빈 값에만 든다.
#[test]
fn forgives_only_implicit_pairs() {
    let cases = [
        ("[a: ]", 1),
        ("x: {}\ny:\n- [b, a: ]\n", 1),
        ("{}: 1\r\nk: [a: , b]\r\n", 1),
        ("[{a: }]", 0),
        ("[\n{a: }]", 0),
        ("[&x\n{a: }]", 0),
        ("[!!map\n{a: }]", 0),
        ("[a: ~]", 0),
        ("[a: &x ]", 0),
        ("[a: !!null ]", 0),
        ("[[a, ]]", 0),
        ("- a: \n", 0),
        ("{a: }", 0),
    ];
    for (src, forgiven) in cases {
        let s = Sample { id: String::new(), from: Vec::new(), args: vec![json!(src)], calls: Value::Null, out: Value::Null };
        let got = unmarshal(&s);
        assert!(got[2].is_null(), "{src:?}: {got}");
        // 모든 노드의 줄이 어긋난 답에서 예외가 몇 개를 덮는지 센다
        let mut want = got.clone();
        for n in want[0].as_array_mut().unwrap() {
            n["Line"] = json!(n["Line"].as_u64().unwrap() + 1);
        }
        assert_eq!(forgive_stale_lines(src.as_bytes(), &mut want, &got), forgiven, "{src:?}");
        assert!(diff(&want, &got).is_some(), "{src:?}");
    }
}

/// 지어낸 글 견주기. `just meta-fuzz` 가 Go 쪽 정답을 만들고 부른다.
#[test]
#[ignore = "META_FUZZ_DIR 가 필요"]
fn matches_go_on_fuzz() {
    let dir = std::path::PathBuf::from(std::env::var("META_FUZZ_DIR").expect("META_FUZZ_DIR"));
    let (mut total, mut stale, mut bad) = (0, 0, Vec::new());
    for line in std::fs::read_to_string(dir.join("yaml.Unmarshal.jsonl")).unwrap().lines() {
        let mut v: Value = serde_json_line(line);
        let args = v["args"].as_array().unwrap().clone();
        let mut s = Sample { id: String::new(), from: Vec::new(), args, calls: Value::Null, out: v["out"].take() };
        total += 1;
        let got = unmarshal(&s);
        stale += forgive_stale_lines(&bytes(&s.args[0]), &mut s.out, &got);
        if let Some(d) = diff(&s.out, &got) {
            bad.push(format!("{:?}\n  {d}", String::from_utf8_lossy(&bytes(&s.args[0]))));
        }
    }
    println!("yaml.Unmarshal: {total}개 견줌, {}개 다름(낡은 토큰의 줄 {stale}개는 뺌)", bad.len());
    assert!(bad.is_empty(), "{}", bad[..bad.len().min(10)].join("\n"));
}

fn serde_json_line(line: &str) -> Value {
    line.parse().unwrap()
}
