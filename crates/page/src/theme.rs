//! 테마. 테마는 폴더 하나다 — theme.json(이름·토큰·여백·머리글/바닥글·표지 메타 키) + 선택적 theme.css + assets/.
//! 테마는 스크립트도 HTML 틀도 담지 못한다. 표지·제목 블록·목차·머리글의 구조는 앱이 정하고, 테마는 CSS 로 모양만 바꾼다.
//!
//! 테마는 두 곳에서 온다: 바이너리에 든 내장 테마와 사용자 테마 폴더(자리는 앱이 정한다, `usertheme`). 둘은 같은 로더·같은 검사를 지난다 —
//! 내장 테마도 남이 쓴 테마처럼 토큰 이름·값, 파일 확장자·크기, CSS 의 @import·원격 url()·창 틀을 노리는 선택자를 거부하고, CSS 는 쪽 상자 안에
//! 가둔다(`themecss`). 다른 점은 하나다: 내장 테마가 틀리면 창이 뜨지 않고(시험으로 고정된다), 사용자 테마가 틀리면 그 테마만 이유와 함께
//! "쓸 수 없음" 으로 목록에 남는다 — 테마를 만드는 사람이 고칠 곳을 보아야 하기 때문이다.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};

use gostd::json::{Object, list, string};
use gostd::sha256::Sha256;
use mdoc::gotext::{contains, is_letter, is_number, quote, to_lower};

use crate::cat;
use crate::compat::{CssMode, FAKE_FALSE_SUPPORTS, REL_COLOR_SUPPORTS};
use crate::files::{Entry, Files};
use crate::gopath::{clean, ext};
use crate::themecss::{check_theme_css, reserved_tokens, url_like_func};
use crate::themefile::{SlotsFile, ThemeFile, decode};
use crate::themegroup::{theme_group_names, valid_theme_group};
use crate::usertheme::read_user_themes;

/// extends 를 풀고 검사를 마친 테마다.
#[derive(Clone, Debug, Default)]
pub struct Theme {
    pub name: String,
    pub title: String,
    pub description: String,
    pub aliases: Option<Vec<String>>,
    /// 성격 묶음([`crate::THEME_GROUPS`] 의 name). theme.json 에 없거나 어휘 밖 값이면 빈 글 — 묶음 없음([`Theme::group_warning`])
    pub group: String,
    pub extends: String,
    /// 사용자 테마 폴더에서 왔다
    pub user: bool,
    /// CSS 변수(이름 순). 여백도 `--page-margin-*` 토큰으로 들어 있다.
    pub tokens: Vec<(String, String)>,
    /// 상대 색을 아는 엔진에서만 tokens 를 덮는 값이다(이름 순, @supports 안에 낸다).
    pub derived: Vec<(String, String)>,
    /// 왼쪽·가운데·오른쪽 틀(자리표시자 포함)
    pub header: [String; 3],
    pub footer: [String; 3],
    pub no_cover: bool,
    pub meta: Vec<String>,
    pub labels: BTreeMap<String, String>,
    pub defaults: BTreeMap<String, String>,
    /// 앱 주소(`/_theme/…`). 없으면 빈 글
    pub logo_url: String,
    pub h1_break: bool,
    /// `h1-break: "always"` 다(쪽이 얼마나 찼든 나눈다).
    pub h1_always: bool,
    pub toc_break: bool,
    /// 목록 기호 사다리의 테마 기본이다(정규형, 빈 글이면 보통 목록).
    pub list_style: String,
    /// 물려받은 테마부터 차례로 이은 theme.css 의 규칙이다(쪽 상자 안에 가둘 것). url() 은 `/_theme/<테마>/` 주소다.
    pub css: Vec<u8>,
    /// theme.css 에서 꺼낸 @font-face 규칙이다(@scope 안에 둘 수 없어 따로 낸다).
    pub fonts: Vec<u8>,
    /// "새 문서" 의 시작 글(template.md)이다. 없으면 물려받은 테마의 것. 내장 중립 테마에는 없다.
    pub template: Vec<u8>,
    /// 어휘 밖 group 값의 경고 문장이다.
    pub(crate) group_warn: String,
    /// 이 테마(와 조상)의 assets 를 내줄 때 쓴다: 앱 주소 → 파일.
    pub(crate) files: BTreeMap<Vec<u8>, ThemeAsset>,
    /// 풀린 내용의 지문이다([`theme_hash`]). `rev` 는 프로세스마다 처음부터 세어 재시작을 넘어 견줄 수 없다 — 프로세스를 넘어 같은 테마인지는
    /// 이것으로 안다.
    pub hash: String,
}

/// 테마 파일 하나의 자리.
#[derive(Clone, Debug)]
pub struct ThemeAsset {
    pub(crate) files: Arc<Files>,
    pub(crate) path: Vec<u8>,
}

impl ThemeAsset {
    /// 파일의 내용.
    pub fn read(&self) -> Option<&[u8]> {
        self.files.read(&self.path).ok()
    }

    /// 테마 묶음 뿌리 기준의 경로.
    pub fn path(&self) -> &[u8] {
        &self.path
    }
}

/// 이름으로 찾는 테마 묶음이다.
#[derive(Debug)]
pub struct Themes {
    pub(crate) by_name: BTreeMap<String, Arc<Theme>>,
    pub(crate) alias: BTreeMap<String, String>,
    pub(crate) order: Vec<String>,
    /// 쓸 수 없는 사용자 테마다(이름 → 이유). 목록에는 보이지만 고를 수 없다.
    pub(crate) broken: Broken,
    /// 불러올 때마다 오르는 번호다. 화면이 테마 CSS 를 다시 받을지 이것으로 안다.
    pub rev: i64,
    /// 아는 ::: 컨테이너 이름이다(처음 부를 때 한 번 채운다).
    pub(crate) names: OnceLock<Vec<String>>,
}

/// 쓸 수 없는 테마의 폴더 이름 → 까닭.
pub(crate) type Broken = BTreeMap<Vec<u8>, Vec<u8>>;

/// 화면의 테마 고르기에 보일 것이다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThemeInfo {
    pub name: Vec<u8>,
    pub title: Vec<u8>,
    pub description: String,
    /// "새 문서" 메뉴에 보일지
    pub has_template: bool,
    /// 사용자 테마 폴더의 테마
    pub user: bool,
    pub extends: String,
    /// 성격 묶음. 없거나 어휘 밖이면 비운다
    pub group: String,
    /// 쓸 수 없는 까닭(있으면 고를 수 없다)
    pub error: Vec<u8>,
}

impl ThemeInfo {
    /// Go 판의 JSON 과 같은 바이트로 적는다.
    pub fn write_json(&self, out: &mut Vec<u8>) {
        let mut o = Object::new(out);
        o.string("name", &self.name).string("title", &self.title).string("description", &self.description);
        o.bool("has_template", self.has_template).bool("user", self.user);
        o.string_if("extends", &self.extends).string_if("group", &self.group).string_if("error", &self.error);
        o.end();
    }
}

const MAX_EXTENDS_DEPTH: usize = 4;
const MAX_THEME_JSON: usize = 64 << 10;
const MAX_TEMPLATE: usize = 64 << 10;

/// 테마 이름으로 쓸 수 있는 글자인지다(40자까지).
///
/// 테마 이름 = 폴더 이름. 소문자 영문·숫자·한글 음절·`-`·`_`. 대문자를 받지 않는 것은 대소문자를 가리지 않는 파일 시스템(macOS·Windows)에서
/// "Acme" 와 "acme" 가 한 폴더가 되기 때문이다. 한글은 완성형(가-힣)만 — 풀어쓴 꼴(NFD)은 보기에 같아도 다른 이름이 된다.
pub fn valid_theme_name(n: &[u8]) -> bool {
    let Ok(n) = std::str::from_utf8(n) else { return false };
    let first = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '가'..='힣');
    n.starts_with(first) && n.chars().count() <= 40 && n.chars().all(|c| first(c) || matches!(c, '_' | '-'))
}

fn token_name(n: &str) -> bool {
    let first = |c: u8| matches!(c, b'a'..=b'z' | b'0'..=b'9');
    n.strip_prefix("--")
        .is_some_and(|n| (1..=64).contains(&n.len()) && n.bytes().enumerate().all(|(i, c)| first(c) || i > 0 && c == b'-'))
}

/// 길이 형식(mdoc 의 CSS 길이와 같은 단위).
fn length(v: &str) -> bool {
    let n = v.len() - v.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (int, mut unit) = v.split_at(n);
    if v == "0" {
        return true;
    }
    if let Some(frac) = unit.strip_prefix('.') {
        unit = frac.trim_start_matches(|c: char| c.is_ascii_digit());
        if unit.len() == frac.len() {
            return false;
        }
    }
    !int.is_empty() && matches!(unit, "mm" | "cm" | "in" | "pt" | "pc" | "px" | "em" | "rem")
}

/// 자리표시자·메타 키에 쓰는 글자(글자·숫자·`-`·`_`, 한글 가능).
pub(crate) fn meta_key_char(c: char) -> bool {
    matches!(c, '_' | '-') || is_letter(c) || is_number(c)
}

static THEME_REV: AtomicI64 = AtomicI64::new(0);

/// 읽기만 하고 아직 extends 를 풀지 않은 테마다. `files` 의 맨 위에 `<이름>/` 폴더가 있다.
struct ThemeEntry {
    tf: ThemeFile,
    files: Arc<Files>,
    user: bool,
}

type Entries = BTreeMap<String, ThemeEntry>;

/// `files` 의 맨 위 폴더마다 테마 하나를 읽는다. 하나라도 틀리면 그 이름과 함께 실패한다 — 내장 테마와 시험이 쓴다. 사용자 테마 폴더는
/// 테마마다 따로 실패하는 [`load_theme_set`] 을 쓴다.
pub fn load_themes(files: &Arc<Files>) -> Result<Themes, Vec<u8>> {
    let (entries, broken) = read_theme_dir(files, false);
    if let Some((n, why)) = broken.first_key_value() {
        return Err(cat!["테마 ", n, ": ", why]);
    }
    let mut ts = Themes::new(THEME_REV.fetch_add(1, Ordering::Relaxed) + 1);
    ts.resolve_all(&entries, false)?;
    Ok(ts)
}

/// 내장 테마(`builtin`)와 사용자 테마 폴더(`user_dir`, 비면 없음)를 함께 불러온다. 내장 테마가 틀리면 실패하고, 사용자 테마는 틀린 것만 까닭과
/// 함께 남긴다([`Themes::broken`]). 사용자 테마의 이름이나 별칭이 내장 테마와 겹치면 내장이 이기고 사용자 테마는 "이름이 겹침" 이 된다.
pub fn load_theme_set(builtin: &Arc<Files>, user_dir: &Path) -> Result<Themes, Vec<u8>> {
    let (mut entries, broken) = read_theme_dir(builtin, false);
    if let Some((n, why)) = broken.first_key_value() {
        return Err(cat!["내장 테마 ", n, ": ", why]);
    }
    let mut ts = Themes::new(THEME_REV.fetch_add(1, Ordering::Relaxed) + 1);
    if !user_dir.as_os_str().is_empty() {
        let (files, broken) = read_user_themes(user_dir)?;
        ts.broken = broken;
        // 내장 테마의 이름·별칭 → 내장 테마 이름
        let mut taken: BTreeMap<String, String> = BTreeMap::new();
        for (n, e) in &entries {
            for a in std::iter::once(n).chain(e.tf.aliases.iter()) {
                taken.insert(a.clone(), n.clone());
            }
        }
        let (user, broken) = read_theme_dir(&Arc::new(files), true);
        ts.broken.extend(broken);
        let mut mine = Vec::new();
        for (n, e) in user {
            let why = if let Some(b) = taken.get(&n) {
                format!("이름이 겹침 — 내장 테마 {b} 가 이 이름을 쓴다. 폴더 이름을 바꿔라")
            } else if let Some((a, b)) = e.tf.aliases.iter().find_map(|a| Some((a, taken.get(a)?))) {
                format!("별칭 {} 가 내장 테마 {b} 와 겹침", quote(a.as_bytes()))
            } else {
                mine.push(n.clone());
                entries.insert(n, e);
                continue;
            };
            ts.broken.insert(n.into_bytes(), why.into_bytes());
        }
        // 사용자 테마끼리 별칭이 겹치면 둘 다 고칠 곳이므로 둘 다 뺀다
        let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
        for n in &mine {
            for a in entries[n].tf.aliases.iter() {
                let q = quote(a.as_bytes());
                if let Some(other) = seen.get(a.as_str()) {
                    let clash = |with: &str| format!("별칭 {q} 가 사용자 테마 {with} 와 겹침").into_bytes();
                    ts.broken.insert(n.clone().into_bytes(), clash(other));
                    ts.broken.insert(other.as_bytes().to_vec(), clash(n));
                } else if entries.contains_key(a) && a != n {
                    ts.broken.insert(n.clone().into_bytes(), format!("별칭 {q} 가 테마 이름과 겹침").into_bytes());
                }
                seen.insert(a, n);
            }
        }
        entries.retain(|n, e| !(e.user && ts.broken.contains_key(n.as_bytes())));
    }
    ts.resolve_all(&entries, true)?;
    Ok(ts)
}

/// 맨 위 폴더마다 theme.json 을 읽는다. 폴더 하나의 문제는 따로 남긴다.
fn read_theme_dir(files: &Arc<Files>, user: bool) -> (Entries, Broken) {
    let (mut entries, mut broken) = (Entries::new(), Broken::new());
    for (name, e) in files.read_dir(b"") {
        if *e != Entry::Dir || name.starts_with(b".") {
            continue;
        }
        match (read_theme_file(files, name), std::str::from_utf8(name)) {
            (Ok(tf), Ok(n)) => _ = entries.insert(n.to_owned(), ThemeEntry { tf, files: files.clone(), user }),
            (Err(why), _) => _ = broken.insert(name.to_vec(), why),
            (Ok(_), Err(_)) => {} // 이름 검사가 UTF-8 이 아닌 이름을 거부한다
        }
    }
    (entries, broken)
}

fn read_theme_file(files: &Files, dir: &[u8]) -> Result<ThemeFile, Vec<u8>> {
    if !valid_theme_name(dir) {
        return Err(cat!["폴더 이름 ", quote(dir), " 는 소문자 영문·숫자·한글·-·_ 로 40자까지만 쓴다"]);
    }
    check_theme_files(files, dir)?;
    let b = files.read(&cat![dir, "/theme.json"]).map_err(|e| cat!["theme.json 을 읽지 못함: ", e.message])?;
    if b.len() > MAX_THEME_JSON {
        return Err("theme.json 이 너무 큼(64KB 넘음)".into());
    }
    let mut tf = decode(b).map_err(|e| cat!["theme.json: ", e])?;
    if !tf.name.is_empty() && tf.name.as_bytes() != dir {
        return Err(format!("theme.json 의 name({})이 폴더 이름과 다름", quote(tf.name.as_bytes())).into());
    }
    tf.name = String::from_utf8_lossy(dir).into_owned();
    if !matches!(tf.cover.as_str(), "" | "auto" | "never") {
        return Err(format!(r#"cover 는 "auto" 또는 "never" (받은 값 {})"#, quote(tf.cover.as_bytes())).into());
    }
    for (k, v) in &tf.tokens {
        check_token(k, v)?;
    }
    for (k, v) in &tf.derived {
        check_token(k, v).map_err(|e| format!("derived: {e}"))?;
    }
    if let Some(m) = &tf.margin
        && let Some(v) = [&m.top, &m.right, &m.bottom, &m.left].into_iter().find(|v| !v.is_empty() && !length(v))
    {
        return Err(format!("margin 값 {} 는 길이(예: 20mm)여야 함", quote(v.as_bytes())).into());
    }
    for (k, v) in &tf.defaults {
        check_default(k, v)?;
    }
    if [&tf.title, &tf.description].iter().any(|s| s.len() > 400 || s.contains(['\0', '\r', '\n'])) {
        return Err("title·description 은 한 줄 글자(400바이트까지)".into());
    }
    Ok(tf)
}

/// 테마 폴더에 둘 수 있는 확장자 `ext`(점 포함, 소문자)의 content-type 이다. 스크립트·HTML·실행 파일은 담지 못한다.
pub fn theme_file_type(ext: &[u8]) -> Option<&'static str> {
    Some(match ext {
        b".css" => "text/css; charset=utf-8",
        b".json" => "application/json",
        b".md" => "text/markdown; charset=utf-8",
        b".svg" => "image/svg+xml",
        b".png" => "image/png",
        b".jpg" | b".jpeg" => "image/jpeg",
        b".webp" => "image/webp",
        b".woff2" => "font/woff2",
        _ => return None,
    })
}

// 크기 상한은 테마를 고르는 순간 창이 굳지 않게(사용자 테마는 메모리에 읽어 둔다) 한다. 한글 글꼴 woff2 한 굵기가 1~3MB 다.
pub(crate) const MAX_THEME_FILE: usize = 8 << 20;
pub(crate) const MAX_THEME_TOTAL: usize = 32 << 20;
pub(crate) const MAX_THEME_FILES: usize = 200;

/// 소문자로 바꾼 확장자(점 포함).
pub(crate) fn lower_ext(p: &[u8]) -> Vec<u8> {
    to_lower(ext::<false>(p))
}

/// 테마 폴더 안의 파일을 본다: 허용 확장자, 파일 하나·전체 크기, 파일 수. 숨김 이름은 쓰지 않는다(건너뛴다 — Finder 가 폴더를 열면
/// .DS_Store 를 만든다). 링크·폴더 탈출은 사용자 폴더를 읽을 때 막는다.
fn check_theme_files(files: &Files, dir: &[u8]) -> Result<(), Vec<u8>> {
    let (mut total, mut n) = (0, 0);
    files.walk(dir, &mut |p, e| {
        let rel = &p[dir.len() + 1..];
        if hidden_path(rel) {
            return Ok(false);
        }
        let b = match e {
            Entry::Dir if rel.iter().filter(|&&c| c == b'/').count() > 3 => return Err(cat![rel, ": 폴더가 너무 깊음"]),
            Entry::Dir if std::str::from_utf8(p).is_err() => return Err(cat!["open ", p, ": invalid argument"]),
            Entry::Dir => return Ok(true),
            Entry::Other => return Err(cat![rel, ": 보통 파일이 아님(링크 등)"]),
            Entry::File(b) => b,
        };
        if theme_file_type(&lower_ext(p)).is_none() {
            return Err(cat![rel, ": 테마에 둘 수 없는 파일(css·json·md·svg·png·jpg·webp·woff2 만)"]);
        }
        if b.len() > MAX_THEME_FILE {
            return Err(cat![rel, format!(": 파일이 너무 큼({}MB 넘음)", MAX_THEME_FILE >> 20)]);
        }
        total += b.len();
        n += 1;
        if total > MAX_THEME_TOTAL || n > MAX_THEME_FILES {
            return Err(format!("테마가 너무 큼(파일 {MAX_THEME_FILES}개·{}MB 까지)", MAX_THEME_TOTAL >> 20).into());
        }
        Ok(true)
    })
}

/// 창 틀이 쓰는 토큰의 머리. 토큰은 :root 변수라 호스트 앱 창 틀 CSS(`--ui-*`, Wails 가 읽는 `--wails-draggable` 등)에도 닿는다 — 그 이름을 막아
/// 창 틀 색·끌기 영역을 바꾸지 못하게 한다. 창 틀 CSS 가 쓰는 이름 전부([`reserved_tokens`])도 막는다.
const RESERVED_TOKEN_PREFIXES: [&str; 2] = ["--ui-", "--wails-"];

/// 용지 크기 등 앱이 정하는 토큰.
const RESERVED_TOKEN_NAMES: [&str; 4] = ["--page-w", "--page-h", "--img-max-h", "--body-h"];

/// 토큰 이름과 값을 본다. 값은 CSS 변수에 그대로 들어가므로 선언을 끝내거나(`;` `}` `{`) 바깥을 부르는 것(`url(`·`@`·`\` 이스케이프)을 막는다.
/// 그림은 logo·theme.css 로만 쓴다.
pub(crate) fn check_token(name: &str, value: &str) -> Result<(), String> {
    if !token_name(name) {
        return Err(format!("토큰 이름 {} 는 --소문자-이름 꼴이어야 함", quote(name.as_bytes())));
    }
    if let Some(p) = RESERVED_TOKEN_PREFIXES.iter().find(|p| name.starts_with(**p)) {
        return Err(format!("토큰 {name}: {p}… 는 창 틀이 쓰는 이름이라 테마가 줄 수 없음"));
    }
    if RESERVED_TOKEN_NAMES.contains(&name) || reserved_tokens().contains(name.as_bytes()) {
        return Err(format!("토큰 {name} 는 앱이 정하는 값이라 테마가 줄 수 없음"));
    }
    if value.len() > 200 {
        return Err(format!("토큰 {name} 의 값이 너무 김"));
    }
    let low = to_lower(value.as_bytes());
    if value.contains([';', '{', '}', '<', '>', '\\', '\n', '\r', '\0'])
        || ["url(", "@", "expression(", "/*"].iter().any(|s| contains(&low, s))
        || url_like_func(&low).is_some()
    {
        return Err(format!("토큰 {name} 의 값 {} 에 쓸 수 없는 글자가 있음", quote(value.as_bytes())));
    }
    Ok(())
}

pub(crate) fn check_default(key: &str, value: &str) -> Result<(), String> {
    if !(1..=40).contains(&key.chars().count()) || !key.chars().all(meta_key_char) {
        return Err(format!("defaults 의 키 {} 는 frontmatter 키 꼴이어야 함", quote(key.as_bytes())));
    }
    if value.len() > 200 || value.contains(['\0', '\r', '\n', '{', '}']) {
        return Err(format!("defaults.{key} 의 값은 한 줄 글자(200바이트까지, {{ }} 없이)"));
    }
    Ok(())
}

fn resolve_theme(entries: &Entries, broken: &Broken, name: &str, rev: i64, depth: usize) -> Result<Theme, Vec<u8>> {
    let q = quote(name.as_bytes());
    let Some(e) = entries.get(name) else {
        return Err(match broken.get(name.as_bytes()) {
            Some(why) => cat!["물려받을 테마 ", q, " 를 쓸 수 없음(", why, ")"],
            None => cat!["물려받을 테마 ", q, " 가 없음"],
        });
    };
    if depth > MAX_EXTENDS_DEPTH {
        return Err("extends 가 너무 깊거나 돌고 있음".into());
    }
    let tf = &e.tf;
    let mut t = if tf.extends.is_empty() {
        // 뿌리 테마의 기본값
        Theme {
            header: ["{organization}", "", "{title}"].map(str::to_owned),
            footer: ["", "{page} / {pages}", ""].map(str::to_owned),
            meta: ["doc-no", "version", "date", "author", "classification"].map(str::to_owned).to_vec(),
            ..Theme::default()
        }
    } else {
        if tf.extends == name {
            return Err("자기 자신을 extends 함".into());
        }
        if !e.user && entries.get(&tf.extends).is_some_and(|p| p.user) {
            return Err("내장 테마는 사용자 테마를 물려받지 못함".into());
        }
        // 묶음은 물려받지 않는다 — 바탕 구조와 성격은 다르다(classic 을 물려받은 선명한 브랜드 테마)
        let parent = resolve_theme(entries, broken, &tf.extends, rev, depth + 1)?;
        Theme { group: String::new(), group_warn: String::new(), ..parent }
    };
    let mut tokens: BTreeMap<String, String> = std::mem::take(&mut t.tokens).into_iter().collect();
    let mut derived: BTreeMap<String, String> = std::mem::take(&mut t.derived).into_iter().collect();
    t.name = name.to_owned();
    t.title = if tf.title.is_empty() { name.to_owned() } else { tf.title.clone() };
    t.description = tf.description.clone();
    t.aliases = tf.aliases.get().map(<[_]>::to_vec); // 별칭은 물려받지 않는다(같은 별칭이 두 테마를 가리키게 된다)
    t.extends = tf.extends.clone();
    t.user = e.user;
    if valid_theme_group(&tf.group) {
        t.group = tf.group.clone();
    } else if !tf.group.is_empty() {
        // 거부하지 않는다 — 테마는 쓸 수 있고 묶음만 없다
        let group = quote(tf.group.as_bytes());
        t.group_warn = format!("group {group} 는 모르는 묶음 — 묶음 없음으로 둔다({} 중 하나)", theme_group_names());
    }
    for (k, v) in &tf.tokens {
        tokens.insert(k.clone(), v.clone());
        derived.remove(k); // 정적 값을 직접 준 토큰은 물려받은 식이 덮지 않는다
    }
    for (k, v) in &tf.derived {
        if !tokens.contains_key(k) {
            return Err(cat!["derived ", k, " 에 정적 값이 없음 — 옛 WebKit 에서 쓸 값을 tokens 에 함께 적어라"]);
        }
        derived.insert(k.clone(), v.clone());
    }
    if let Some(m) = &tf.margin {
        for (side, v) in [("top", &m.top), ("right", &m.right), ("bottom", &m.bottom), ("left", &m.left)] {
            if !v.is_empty() {
                tokens.insert(format!("--page-margin-{side}"), v.clone());
            }
        }
    }
    t.tokens = tokens.into_iter().collect();
    t.derived = derived.into_iter().collect();
    apply_slots(&mut t.header, tf.header.as_ref());
    apply_slots(&mut t.footer, tf.footer.as_ref());
    match tf.cover.as_str() {
        "never" => t.no_cover = true,
        "auto" => t.no_cover = false,
        _ => {}
    }
    if let Some(m) = tf.meta.get() {
        t.meta = m.to_vec();
    }
    t.labels.extend(tf.labels.clone());
    t.defaults.extend(tf.defaults.clone());
    if let Some(b) = tf.h1_break {
        (t.h1_break, t.h1_always) = (b.on, b.always);
    }
    if let Some(b) = tf.toc_break {
        t.toc_break = b;
    }
    if let Some(s) = tf.list_style {
        t.list_style = s.to_owned();
    }

    // assets/ 는 /_theme/<이 테마>/assets/… 로 낸다. 물려받은 테마의 것은 그 테마 이름 아래에 이미 있다. 사용자 테마는 고치며 보므로 주소에
    // 판(?v=)을 붙여 창이 옛 그림·글꼴을 붙들지 않게 한다.
    let rev = if e.user { rev } else { 0 };
    _ = e.files.walk::<()>(&cat![name, "/assets"], &mut |p, entry| {
        let rel = &p[name.len() + 1..];
        if *entry != Entry::Dir && !hidden_path(rel) {
            t.files.insert(theme_url(name, rel), ThemeAsset { files: e.files.clone(), path: p.to_vec() });
        }
        Ok(true)
    });
    if !tf.logo.is_empty() {
        let p = theme_rel_path(tf.logo.as_bytes()).map_err(|e| cat!["logo: ", e])?;
        let logo = quote(tf.logo.as_bytes());
        let u = theme_url(name, &p);
        if !t.files.contains_key(&u) {
            return Err(cat!["logo ", logo, " 가 assets 에 없음"]);
        }
        if !is_image_ext(&lower_ext(&p)) {
            return Err(cat!["logo ", logo, " 는 그림(svg·png·jpg·webp)이어야 함"]);
        }
        t.logo_url = String::from_utf8_lossy(&with_rev(u, rev)).into_owned();
    }

    let optional = |file: &str| match e.files.read(&cat![name, "/", file]) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.missing => Ok(None),
        Err(e) => Err(e.message),
    };
    if let Some(b) = optional("template.md")? {
        if b.len() > MAX_TEMPLATE {
            return Err("template.md 가 너무 큼(64KB 넘음)".into());
        }
        t.template = b.to_vec();
    }
    if let Some(b) = optional("theme.css")? {
        let (css, fonts) = check_theme_css(b, name, &t.files, rev).map_err(|e| cat!["theme.css: ", e])?;
        let head = format!("/* ---- {name} ---- */\n");
        t.css.extend(cat![head, css, "\n"]);
        if !fonts.is_empty() {
            t.fonts.extend(cat![head, fonts]);
        }
    }
    Ok(t)
}

fn apply_slots(to: &mut [String; 3], s: Option<&SlotsFile>) {
    let given = s.into_iter().flat_map(|s| &s.0);
    for (to, v) in to.iter_mut().zip(given) {
        if let Some(v) = v {
            to.clone_from(v);
        }
    }
}

/// 테마 파일(`theme` 의 `p`)을 내주는 앱 주소다.
pub fn theme_url(theme: &str, p: &[u8]) -> Vec<u8> {
    cat!["/_theme/", theme, "/", p]
}

pub(crate) fn with_rev(u: Vec<u8>, rev: i64) -> Vec<u8> {
    if rev == 0 { u } else { cat![u, format!("?v={rev}")] }
}

/// `ext` 는 소문자다.
pub(crate) fn is_image_ext(ext: &[u8]) -> bool {
    matches!(ext, b".svg" | b".png" | b".jpg" | b".jpeg" | b".webp")
}

/// 테마 폴더 안의 상대 경로만 받는다(assets/ 아래, 숨김·탈출·스킴 없음).
pub(crate) fn theme_rel_path(p: &[u8]) -> Result<Vec<u8>, String> {
    if p.is_empty() || p[0] == b'/' || p.iter().any(|c| matches!(c, b'\\' | b':' | b'?' | b'#')) {
        return Err(format!("{} 는 테마 폴더 기준 상대 경로여야 함", quote(p)));
    }
    let c = clean::<false>(p);
    if !c.starts_with(b"assets/") || hidden_path(&c) {
        return Err(format!("{} 는 assets/ 아래 파일이어야 함", quote(p)));
    }
    Ok(c)
}

/// 쓰지 않는(건너뛰는) 이름이다: 숨김 이름(.DS_Store·.git), 편집기 백업(`theme.css~`·`#theme.css#`). 테마를 고치며 보는 동안 편집기가 만드는
/// 파일 때문에 테마가 "쓸 수 없음" 이 되지 않게 한다.
pub(crate) fn hidden_path(p: &[u8]) -> bool {
    p.split(|&c| c == b'/')
        .any(|s| s.starts_with(b".") || s.ends_with(b"~") || s.len() > 1 && s.starts_with(b"#") && s.ends_with(b"#"))
}

/// 판 없이 푼 테마의 지문이다(sha256 앞 16자리): 내보낸 값 전부(토큰·틀·CSS·글꼴·template.md)와 assets 의 경로·바이트(조상의 것 포함).
/// 내용이 같으면 프로세스·불러온 차례와 상관없이 같다. 값은 Go 판의 `json.Marshal(Theme)` 과 같은 바이트로 잰다.
fn theme_hash(t: &Theme) -> String {
    let mut h = Sha256::default();
    let mut b = Vec::new();
    t.write_json(&mut b);
    h.write(&b);
    for (u, a) in &t.files {
        h.write(&cat!["\0", u, "\0"]);
        h.write(a.read().unwrap_or_default());
    }
    h.hex()[..16].to_owned()
}

/// Go 의 목록 — 비었으면 nil.
fn filled<T>(v: &[T]) -> Option<&[T]> {
    (!v.is_empty()).then_some(v)
}

impl Theme {
    pub(crate) fn write_json(&self, out: &mut Vec<u8>) {
        let text = |out: &mut Vec<u8>, s: &String| string(out, s.as_bytes());
        let pair = |out: &mut Vec<u8>, (k, v): &(String, String)| list(out, Some(&[k, v]), |out, s| text(out, s));
        let map = |out: &mut Vec<u8>, m: &BTreeMap<String, String>| {
            let mut o = Object::new(out);
            m.iter().for_each(|(k, v)| _ = o.string(k, v));
            o.end();
        };
        let mut o = Object::new(out);
        o.string("Name", &self.name).string("Title", &self.title).string("Description", &self.description);
        o.list("Aliases", self.aliases.as_deref(), text);
        o.string("Group", &self.group).string("Extends", &self.extends).bool("User", self.user);
        o.list("Tokens", filled(&self.tokens), pair).list("Derived", filled(&self.derived), pair);
        o.list("Header", Some(&self.header), text).list("Footer", Some(&self.footer), text);
        o.bool("NoCover", self.no_cover).list("Meta", filled(&self.meta), text);
        map(o.key("Labels"), &self.labels);
        map(o.key("Defaults"), &self.defaults);
        o.string("LogoURL", &self.logo_url).bool("H1Break", self.h1_break).bool("H1Always", self.h1_always);
        o.bool("TOCBreak", self.toc_break).string("ListStyle", &self.list_style);
        o.string("CSS", &self.css).string("Fonts", &self.fonts).string("Template", &self.template);
        o.end();
    }

    /// `/_theme/<이름>/theme.css` 로 낼 CSS 다: 토큰(:root 변수) + 파생 토큰(@supports) + 글꼴 + 테마 CSS.
    ///
    /// 테마 CSS 는 @scope (.page) 안에 둔다 — 선택자가 쪽 상자 안의 요소에만 맞는다(WKWebView 실측: body·.bar·.page 자신을 고르는 규칙이 아무것도
    /// 바꾸지 못했다). 쪽 상자는 contain: paint 라 position: fixed 로도 쪽 밖을 덮지 못하고, 보기 영역은 isolation 으로 확인창·메뉴보다 위로
    /// 올라오지 못한다(base.css·호스트 앱 창 틀 CSS). @scope 는 선택자의 우선순위를 바꾸지 않아 가두기 전과 화면·PDF 가 같다.
    ///
    /// `css` 는 엔진에 맞춘 꼴이다(`compat`): @scope 를 모르는 엔진(옛 WebKit)이면 가두지 않고 낸다. 그 꼴은 내장 테마만 받는다 — 사용자
    /// 테마는 그 엔진에서 아예 쓰지 않는다. 상대 색 판정은 CSS 의 @supports 가 한다.
    pub fn style_sheet(&self, css: CssMode) -> Vec<u8> {
        let decls = |kvs: &[(String, String)]| kvs.iter().map(|(k, v)| format!("  {k}: {v};\n")).collect::<String>();
        let mut b = cat![
            "/* 테마 ",
            self.name,
            " — itda-markdown 이 theme.json·theme.css 에서 만든다 */\n:root {\n",
            decls(&self.tokens),
            "}\n"
        ];
        if !self.derived.is_empty() {
            // 상대 색을 채널 calc() 까지 아는 엔진에서만 덮는다(Safari 18+·Chromium 119+). 모르는 엔진은 위의 정적 값을 쓴다.
            let cond = if css.fake_no_rel_color { FAKE_FALSE_SUPPORTS } else { REL_COLOR_SUPPORTS };
            b.extend(cat!["@supports ", cond, " {\n:root {\n", decls(&self.derived), "}\n}\n"]);
        }
        b.extend_from_slice(&self.fonts);
        if css.unscoped && !self.user {
            b.extend_from_slice(&self.css);
        } else {
            b.extend(cat!["@scope (.page) {\n", self.css, "}\n"]);
        }
        b
    }

    /// `u`(`/_theme/<이름>/…` 주소)가 이 테마의 파일인지다 — 다른 테마의 파일은 거짓이다.
    pub fn has_file(&self, u: &[u8]) -> bool {
        self.files.contains_key(u)
    }
}

impl Themes {
    pub(crate) fn new(rev: i64) -> Self {
        Self {
            by_name: BTreeMap::new(),
            alias: BTreeMap::new(),
            order: Vec::new(),
            broken: Broken::new(),
            rev,
            names: OnceLock::new(),
        }
    }

    /// extends 를 풀어 테마를 만든다. 내장 테마의 오류는 돌려주고, 사용자 테마의 오류는 `broken` 에 남긴다(`keep` 이 거짓이면 모두 오류다).
    /// 사용자 테마가 쓸 수 없는 테마를 물려받으면 그것도 쓸 수 없다.
    fn resolve_all(&mut self, entries: &Entries, keep: bool) -> Result<(), Vec<u8>> {
        let (user, builtin): (Vec<_>, Vec<_>) = entries.iter().partition(|(_, e)| e.user);
        for (n, e) in builtin.into_iter().chain(user) {
            let mut t = match resolve_theme(entries, &self.broken, n, self.rev, 0) {
                Ok(t) => t,
                Err(why) if keep && e.user => {
                    self.broken.insert(n.clone().into_bytes(), why);
                    continue;
                }
                Err(why) => return Err(cat!["테마 ", n, ": ", why]),
            };
            // 지문은 판(?v=)을 뺀 풀이로 만든다 — 사용자 테마의 CSS·로고 주소에 든 판이 지문을 흔들지 않게
            if let Ok(plain) = resolve_theme(entries, &self.broken, n, 0, 0) {
                t.hash = theme_hash(&plain);
            }
            self.order.push(n.clone());
            for a in t.aliases.iter().flatten() {
                self.alias.insert(a.clone(), n.clone());
            }
            self.by_name.insert(n.clone(), Arc::new(t));
        }
        Ok(())
    }

    /// 이름(또는 별칭)으로 테마를 찾는다. 쓸 수 없는 테마는 찾지 못한다([`Themes::broken`] 으로 까닭을 본다).
    pub fn get(&self, name: &str) -> Option<&Arc<Theme>> {
        self.by_name.get(name).or_else(|| self.by_name.get(self.alias.get(name)?))
    }

    /// 쓸 수 없는 사용자 테마의 까닭이다.
    pub fn broken(&self, name: impl AsRef<[u8]>) -> Option<&[u8]> {
        self.broken.get(name.as_ref()).map(Vec::as_slice)
    }

    /// 테마 고르기에 보일 목록이다: 내장(이름 순) → 사용자(이름 순) → 쓸 수 없는 사용자 테마(이름 순).
    pub fn list(&self) -> Vec<ThemeInfo> {
        let usable = self.order.iter().map(|n| {
            let t = &self.by_name[n];
            ThemeInfo {
                name: t.name.clone().into_bytes(),
                title: t.title.clone().into_bytes(),
                description: t.description.clone(),
                has_template: !t.template.is_empty(),
                user: t.user,
                extends: t.extends.clone(),
                group: t.group.clone(),
                error: Vec::new(),
            }
        });
        let broken = self.broken.iter().map(|(n, why)| ThemeInfo {
            name: n.clone(),
            title: n.clone(),
            user: true,
            error: why.clone(),
            ..ThemeInfo::default()
        });
        usable.chain(broken).collect()
    }

    /// 테마 파일 하나를 찾는다. `u` 는 `/_theme/<이름>/assets/…` 주소다(물음표 뒤는 뺀 것).
    pub fn asset(&self, u: &[u8]) -> Option<&ThemeAsset> {
        self.by_name.values().find_map(|t| t.files.get(u))
    }
}
