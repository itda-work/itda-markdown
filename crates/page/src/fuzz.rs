//! `porting/pagegen` 이 지어낸 입력으로 Go 판과 견준다(`just page-fuzz`). 디스크의 폴더는 Go 판이 읽은 바로 그 폴더를 읽는다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use mdoc::Options;
use port_samples::{Value, bytes, json};
use regex::bytes::Regex;

use crate::osfile::{os_path, path_bytes};
use crate::samples::{big_stack, todo};
use crate::*;

fn b64(v: &Value) -> Vec<u8> {
    bytes(&json!({ "$base64": v }))
}

fn mask_rev(s: &[u8]) -> Vec<u8> {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u)\?v=[0-9]+").unwrap());
    RE.replace_all(s, &b"?v=REV"[..]).into_owned()
}

fn dump(ts: Result<Themes, Vec<u8>>) -> Vec<u8> {
    let ts = match ts {
        Ok(ts) => ts,
        Err(e) => return cat!["오류: ", e],
    };
    let list = ts.list();
    let mut b = Vec::new();
    gostd::json::list(&mut b, Some(&list), |out, i| i.write_json(out));
    b.extend(cat!["\n", ts.container_names().join(" "), "\n"]);
    for i in list.iter().filter(|i| i.error.is_empty()) {
        let t = ts.get(std::str::from_utf8(&i.name).unwrap()).unwrap();
        b.extend(cat![i.name, " ", t.hash, " ", t.group_warning(), "\n"]);
        if i.user || list.len() < 5 {
            t.write_json(&mut b);
            b.push(b'\n');
            b.extend(t.style_sheet(CssMode { unscoped: true, ..CssMode::default() }));
            b.extend(t.style_sheet(CssMode { fake_no_rel_color: true, ..CssMode::default() }));
        }
    }
    if list.len() < 5 {
        b.extend(cat![builtin_theme_problems(&ts).join(&b'\n'), "\n"]);
    }
    let w = ts.without_user("왜");
    b.extend(format!("{} {}\n", w.list().len(), w.container_names() == ts.container_names()).bytes());
    mask_rev(&b)
}

fn themes(a: &[Vec<u8>]) -> Vec<u8> {
    let mut files = Files::default();
    for kv in a.chunks(2) {
        files.insert(kv[0].clone(), Entry::File(kv[1].clone().into()));
    }
    dump(load_themes(&files.into()))
}

fn path(a: &[Vec<u8>]) -> Vec<u8> {
    use crate::gopath::{base, clean, dir, ext, join, rel};
    let (a, b) = (&a[0], &a[1]);
    let rel = rel::<false>(a, b).unwrap_or_else(|| "오류".into());
    [clean::<false>(a), dir::<false>(a), base::<false>(a).to_vec(), ext::<false>(a).to_vec(), join::<false>(a, b), rel].join(&0)
}

fn meta(a: &[Vec<u8>], ts: &Themes) -> Vec<u8> {
    let doc = os_path(&a[0]);
    let mut b = Vec::new();
    for m in find_folder_metas(&doc) {
        let head: String = String::from_utf8_lossy(&m.yaml).chars().take(40).collect();
        b.extend(format!("{}|{}|{head}|{}\n", m.rel, m.yaml.len(), m.err).bytes());
    }
    let home = home_dir_for(&os_path(&gopath::dir::<{ gopath::OS }>(&a[0]))).unwrap_or_default();
    b.extend(cat![folder_meta_stamp(&doc), "\n", path_bytes(&home), "\n"]);
    for p in &a[1..] {
        let m = read_meta_file(&os_path(p));
        #[cfg(unix)]
        let mode = m.metadata.as_ref().map_or(0, |m| std::os::unix::fs::MetadataExt::mode(m) & 0o777);
        #[cfg(not(unix))]
        let mode = 0;
        b.extend(format!("{}|{mode:o}|{}|{}\n", m.b.len(), m.missing, m.err).bytes());
    }
    let v = render_view("글\n".as_bytes(), &doc, "", ts, "", false);
    View { version: 0, theme_rev: 0, ..v }.write_json(&mut b);
    b
}

/// 만든 폴더의 파일을 이름 순으로 적는다.
fn tree(at: &Path, rel: &str, out: &mut Vec<u8>) {
    let m = std::fs::symlink_metadata(at).unwrap();
    out.extend(format!("{rel} {}\n", usertheme::mode_string(&m)).bytes());
    if m.is_dir() {
        let mut names: Vec<_> = std::fs::read_dir(at).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names.iter().for_each(|n| tree(&at.join(n), &format!("{rel}/{n}"), out));
    } else {
        out.extend(std::fs::read(at).unwrap());
    }
}

fn create(a: &[Vec<u8>], ts: &Themes) -> Vec<u8> {
    let text = |i: usize| String::from_utf8(a[i].clone()).unwrap();
    let dir = os_path(&a[0]);
    let req = NewTheme { name: text(1), base: text(2), accent: text(3), organization: text(4), logo: !a[5].is_empty() };
    match create_user_theme(&dir, ts, &req, Some(&os_path(&a[6]))) {
        Err(e) => cat!["|", e, "\n"],
        Ok(id) => {
            let mut b = cat![id, "|<nil>\n"];
            tree(&dir.join(&id), "", &mut b);
            std::fs::remove_dir_all(dir.join(&id)).unwrap();
            b
        }
    }
}

fn view(a: &[Vec<u8>], ts: &Themes) -> Vec<u8> {
    let flag = |c: u8| a[3].contains(&c);
    let opts = || Options {
        allow_remote_images: flag(b'r'),
        speaker: flag(b's'),
        drop_notes: flag(b'd'),
        require_figure_desc: flag(b'f'),
        local_image_prefix: if flag(b'i') { "/_doc/".into() } else { String::new() },
        ..Options::default()
    };
    let path = os_path(&a[1]);
    let mut v = render_view_opts(&a[0], &path, ts, std::str::from_utf8(&a[2]).unwrap(), opts(), None);
    (v.version, v.theme_rev) = (0, 0);
    if flag(b't') {
        v.editor_tokens = std::mem::take(&mut v.editor_code_blocks);
        let ask =
            AskView { services: vec!["claude".into()], course: "강의".into(), doc_id: "a<b".into(), ..AskView::default() };
        v.ask = Some(ask);
    }
    let mut b = Vec::new();
    v.write_json(&mut b);
    b.push(b'\n');
    check_opts(&a[0], &path, Some(ts), opts(), None).unwrap().write_json(&mut b);
    b
}

fn compare(dir: &Path) {
    let ts = builtin_themes().unwrap();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut bad: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in std::fs::read_to_string(dir.join("cases.jsonl")).unwrap().lines() {
        let v: Value = line.parse().unwrap();
        let kind = v["kind"].as_str().unwrap();
        let a: Vec<Vec<u8>> = v["in"].as_array().unwrap().iter().map(b64).collect();
        let want = b64(&v["out"]);
        let got = match kind {
            "themes" => themes(&a),
            "path" => path(&a),
            "name" => format!("{} {}", valid_theme_name(&a[0]), folder_meta_stop(&a[1])).into_bytes(),
            "set" => {
                let (target, all) = (os_path(&a[0]), os_path(&a[1]));
                let stamps = format!("\n{} {}", user_themes_stamp(&target), user_themes_stamp(&all));
                cat![dump(theme_set(&target)), stamps]
            }
            "meta" => meta(&a, &ts),
            "create" => create(&a, &ts),
            "view" if !todo(&a[0]).is_empty() => {
                *counts.entry("view(아직)".into()).or_default() += 1;
                continue;
            }
            "view" => view(&a, &ts),
            _ => panic!("모르는 갈래 {kind}"),
        };
        *counts.entry(kind.into()).or_default() += 1;
        if got != want {
            let n = got.iter().zip(&want).take_while(|(a, b)| a == b).count();
            let near = |s: &[u8]| String::from_utf8_lossy(&s[n.saturating_sub(80)..s.len().min(n + 160)]).into_owned();
            let ins: Vec<_> = a.iter().map(|s| String::from_utf8_lossy(&s[..s.len().min(400)])).collect();
            bad.entry(kind.into()).or_default().push(format!("입력 {ins:?}\n  Go   {:?}\n  Rust {:?}", near(&want), near(&got)));
        }
    }
    println!("견준 수: {counts:?}");
    for (kind, all) in &bad {
        println!("== {kind}: {}개가 다름\n{}", all.len(), all[..all.len().min(6)].join("\n"));
    }
    assert!(bad.is_empty());
}

/// 홈 폴더에서 멈추는 것까지 보려고, 지어낸 폴더 안의 홈으로 `HOME` 을 바꿔 자신을 다시 띄운다.
#[test]
#[ignore = "PAGE_FUZZ_DIR 가 필요"]
fn matches_go_on_fuzz() {
    let dir = PathBuf::from(std::env::var("PAGE_FUZZ_DIR").expect("PAGE_FUZZ_DIR")).canonicalize().unwrap().join("page");
    let home = dir.join("trees/home");
    if std::env::var_os("HOME").is_some_and(|h| h == home) {
        return big_stack(|| compare(&dir));
    }
    let mut again = std::process::Command::new(std::env::current_exe().unwrap());
    let done = again.args(["matches_go_on_fuzz", "--ignored", "--nocapture"]).env("HOME", home).status().unwrap();
    assert!(done.success());
}
