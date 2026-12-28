//! 사용자 테마 폴더(`<폴더>/<이름>/`). 폴더 자리는 이 크레이트를 쓰는 앱이 정해 넘긴다 — 여기는 앱 설정을 모른다(설정·시크릿에 닿지 않는다는
//! 불변식).
//!
//! 테마 파일은 남이 만든 파일이다. 읽을 때:
//!
//! - 테마 폴더 안의 링크는 따라가지 않는다(테마 폴더 자체가 링크여도 그 테마는 쓰지 않는다). 테마 폴더 묶음(themes/)이 링크인 것은 받는다 — 팀이
//!   공유 폴더를 걸어 두는 쓰임이 있고, 그것은 사용자가 고른 것이다.
//! - 보통 파일만, 허용 확장자·크기 안에서, [`Root`] 안에서 연다(`..` 로 벗어나지 못한다).
//! - 다 읽어 메모리에 둔다. 화면이 그림·글꼴을 달라고 할 때 디스크를 다시 보지 않는다 — 고른 뒤 파일을 링크로 바꿔 폴더 밖 파일을 내주게 하는 길이
//!   없다. 폴더가 바뀌면 앱의 감시가 통째로 다시 읽는다.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs::{self, Metadata};
use std::io::{self, Write};
use std::path::Path;

use gostd::json::{Object, indent};
use mdoc::gotext::{quote, to_lower};

use crate::cat;
use crate::compat::{eval_rel_color, is_accent};
use crate::files::{Entry, Files, valid_path};
use crate::foldermeta::mod_nanos;
use crate::gopath::{OS, ext, join};
use crate::osfile::{Root, mkdir_all, open, os_path, path_bytes, path_error, read_limit};
use crate::theme::{
    Broken, MAX_THEME_FILE, MAX_THEME_FILES, MAX_THEME_TOTAL, Themes, check_default, hidden_path, lower_ext, theme_file_type,
    valid_theme_name,
};

/// `dir` 의 테마 폴더들을 메모리로 읽는다. 폴더 하나의 문제는 따로(폴더 이름 → 까닭) 남긴다. `dir` 이 없으면 빈 묶음이다(처음 쓰는 사람).
pub(crate) fn read_user_themes(dir: &Path) -> Result<(Files, Broken), Vec<u8>> {
    let (mut files, mut broken) = (Files::default(), Broken::new());
    let fail = |e: Vec<u8>| cat!["테마 폴더 ", path_bytes(dir), ": ", e];
    let root = match Root::open(dir) {
        Ok(r) => r,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((files, broken)),
        Err(e) => return Err(fail(path_error("open", path_bytes(dir), &e))),
    };
    for (name, kind) in root.read_dir(b"").map_err(|e| fail(path_error("readdir", path_bytes(dir), &e)))? {
        if name.starts_with(b".") {
            continue;
        }
        if kind.is_symlink() {
            broken.insert(name, "링크인 테마 폴더는 쓰지 않는다 — 테마 폴더 안에 실제 폴더로 둬라".into());
            continue;
        }
        if !kind.is_dir() {
            continue; // 맨 위의 낱 파일(메모 등)은 테마가 아니다
        }
        let mut tree = Tree::default();
        match tree.read(&root, &name, b"") {
            Err(why) => _ = broken.insert(name, why),
            Ok(()) => {
                files.insert(name, Entry::Dir); // 빈 폴더도 "theme.json 없음" 으로 보이게
                for (p, b) in tree.files {
                    files.insert(p, Entry::File(Cow::Owned(b)));
                }
            }
        }
    }
    Ok((files, broken))
}

/// 테마 폴더 하나에서 읽은 파일(슬래시 경로 → 내용).
#[derive(Default)]
struct Tree {
    files: BTreeMap<Vec<u8>, Vec<u8>>,
    total: usize,
}

impl Tree {
    /// `p` 폴더에 든 것을 이름 순으로 읽는다. `rel` 은 테마 폴더 기준의 경로다. 네 겹에서 멈추므로 재귀가 깊지 않다.
    fn read(&mut self, root: &Root, p: &[u8], rel: &[u8]) -> Result<(), Vec<u8>> {
        if !valid_path(p) {
            let op = if rel.is_empty() { "stat" } else { "readdir" };
            return Err(cat![op, " ", p, ": invalid argument"]);
        }
        for (name, kind) in root.read_dir(p).map_err(|e| path_error("openat", p, &e))? {
            let p = cat![p, "/", name];
            let rel = if rel.is_empty() { name } else { cat![rel, "/", name] };
            if hidden_path(&rel) {
                continue;
            }
            if kind.is_symlink() {
                return Err(cat![rel, ": 링크는 따라가지 않는다 — 실제 파일을 둬라"]);
            }
            if kind.is_dir() {
                if rel.iter().filter(|&&c| c == b'/').count() > 3 {
                    return Err(cat![rel, ": 폴더가 너무 깊음"]);
                }
                self.read(root, &p, &rel)?;
                continue;
            }
            if !kind.is_file() {
                return Err(cat![rel, ": 보통 파일이 아님"]);
            }
            if theme_file_type(&lower_ext(&p)).is_none() {
                return Err(cat![rel, ": 테마에 둘 수 없는 파일(css·json·md·svg·png·jpg·webp·woff2 만)"]);
            }
            if self.files.len() >= MAX_THEME_FILES {
                return Err(format!("파일이 너무 많음({MAX_THEME_FILES}개까지)").into());
            }
            let b = read_root_file(root, &p, MAX_THEME_FILE).map_err(|e| cat![rel, ": ", e])?;
            self.total += b.len();
            if self.total > MAX_THEME_TOTAL {
                return Err(format!("테마가 너무 큼({}MB 까지)", MAX_THEME_TOTAL >> 20).into());
            }
            self.files.insert(p, b);
        }
        Ok(())
    }
}

/// `root` 안의 보통 파일 하나를 `limit` 바이트까지 읽는다. FIFO 로 막히지 않게 비차단으로 연다.
fn read_root_file(root: &Root, p: &[u8], limit: usize) -> Result<Vec<u8>, Vec<u8>> {
    let f = root.open_file(p).map_err(|e| path_error("openat", p, &e))?;
    let m = f.metadata().map_err(|e| path_error("stat", p, &e))?;
    if !m.is_file() {
        return Err("보통 파일이 아님".into());
    }
    let too_big = || format!("파일이 너무 큼({}MB 넘음)", limit >> 20).into_bytes();
    if m.len() > limit as u64 {
        return Err(too_big());
    }
    let b = read_limit(f, limit as u64).map_err(|e| path_error("read", p, &e))?;
    if b.len() > limit { Err(too_big()) } else { Ok(b) }
}

/// 테마 폴더의 지문이다(이름·크기·수정 시각·종류). 바뀌면 다시 읽는다. 파일 알림 없이(새 의존성 없음) 1초마다 본다 — 테마 폴더는 작아서(파일 수십
/// 개) 훑는 값이 싸다. 너무 크면 앞부분만 본다.
pub fn user_themes_stamp(dir: &Path) -> String {
    let (mut h, mut n) = (0xcbf2_9ce4_8422_2325_u64, 0);
    let mut write = |b: Vec<u8>| h = b.iter().fold(h, |h, &c| (h ^ u64::from(c)).wrapping_mul(0x100_0000_01b3)); // FNV-1a
    // 들를 것. 폴더를 만나면 그 안의 것을 거꾸로 쌓아 이름 순으로 들른다
    let mut todo = vec![path_bytes(dir).to_vec()];
    while let Some(p) = todo.pop() {
        let Ok(m) = fs::symlink_metadata(os_path(&p)) else {
            if p == path_bytes(dir) {
                write(cat!["err:", p, "|"]);
            } else {
                n += 1; // 목록을 읽은 뒤 지워진 파일
            }
            continue;
        };
        n += 1;
        if n > 5000 {
            break;
        }
        write(cat![p, format!("|{}|{}|{}\n", m.len(), mod_nanos(&m), mode_string(&m))]);
        if !m.is_dir() {
            continue;
        }
        let names = fs::read_dir(os_path(&p)).and_then(|all| all.map(|e| Ok(e?.file_name())).collect::<io::Result<Vec<_>>>());
        let Ok(names) = names else {
            write(cat!["err:", p, "|"]);
            continue;
        };
        let mut names: Vec<Vec<u8>> = names.iter().map(|n| n.as_encoded_bytes().to_vec()).collect();
        names.sort_by(|a, b| b.cmp(a));
        todo.extend(names.iter().map(|name| join::<OS>(&p, name)));
    }
    format!("{n}:{h:x}")
}

/// Go 의 `fs.FileMode` 글(`-rw-r--r--`·`drwxr-xr-x`).
pub(crate) fn mode_string(m: &Metadata) -> String {
    let mut s = String::new();
    #[cfg(unix)]
    let perm = {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let (t, mode) = (m.file_type(), m.mode());
        let kinds = [
            (t.is_dir(), 'd'),
            (t.is_symlink(), 'L'),
            (t.is_block_device() || t.is_char_device(), 'D'),
            (t.is_fifo(), 'p'),
            (t.is_socket(), 'S'),
            (mode & 0o4000 != 0, 'u'),
            (mode & 0o2000 != 0, 'g'),
            (t.is_char_device(), 'c'),
            (mode & 0o1000 != 0, 't'),
        ];
        s.extend(kinds.iter().filter(|(on, _)| *on).map(|(_, c)| c));
        mode
    };
    #[cfg(not(unix))]
    let perm = {
        s.extend(m.is_dir().then_some('d').or(m.is_symlink().then_some('L')));
        (if m.permissions().readonly() { 0o444 } else { 0o666 }) | if m.is_dir() { 0o111 } else { 0 }
    };
    if s.is_empty() {
        s.push('-');
    }
    s.extend("rwxrwxrwx".chars().enumerate().map(|(i, c)| if perm & (1 << (8 - i)) != 0 { c } else { '-' }));
    s
}

// ---- 회사 테마 만들기(화면의 "회사 테마 만들기")

/// 화면의 "회사 테마 만들기" 에서 받은 값이다. 경로는 없다 — 폴더 이름은 `name` 에서 만들고, 로고는 앱이 띄운 대화상자에서 고른 파일만 쓴다(JS 는
/// 경로를 정하지 못한다).
#[derive(Clone, Debug, Default)]
pub struct NewTheme {
    /// 테마 이름(화면에 보이는 이름. 폴더·theme: 이름은 여기서 만든다)
    pub name: String,
    /// 바탕 테마(내장 중 하나)
    pub base: String,
    /// 강조색 #rrggbb
    pub accent: String,
    /// 조직 이름(선택) — 문서에 organization 이 없을 때 표지·머리글에 쓴다
    pub organization: String,
    /// 고른 로고를 넣을지
    pub logo: bool,
}

/// 화면에 적은 이름에서 폴더 이름(= 문서의 theme: 값)을 만든다: 앞뒤 공백을 떼고, 영문 대문자는 소문자로, 공백은 - 로. 그 밖의 글자(/ . : 등)는
/// 고치지 않고 거부한다 — 몰래 지우면 다른 이름이 된다.
pub(crate) fn theme_id_from_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("테마 이름을 적어라".into());
    }
    let mut id = String::new();
    let mut dash = false;
    for c in name.chars() {
        let space = c.is_whitespace();
        match c {
            _ if space && dash => {}
            _ if space => id.push('-'),
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '가'..='힣' => id.push(c.to_ascii_lowercase()),
            _ => {
                let c = quote(c.to_string().as_bytes());
                return Err(format!("테마 이름에 {c} 는 쓸 수 없다 — 글자(영문·한글)·숫자·-·_ 만"));
            }
        }
        dash = space;
    }
    let id = id.trim_matches(['-', '_']);
    if !valid_theme_name(id.as_bytes()) {
        let name = quote(name.as_bytes());
        return Err(format!("테마 이름 {name} 는 글자 또는 숫자로 시작하고 40자를 넘지 않아야 한다"));
    }
    Ok(id.to_owned())
}

const MAX_LOGO: usize = 2 << 20;

/// `dir`(사용자 테마 폴더) 안에 새 테마 폴더를 만든다. 있는 폴더는 덮어쓰지 않는다(이름이 같으면 실패). 쓰는 곳은 `dir` 안뿐이다([`Root`]). 만든
/// 테마의 이름을 돌려준다.
pub fn create_user_theme(dir: &Path, ts: &Themes, req: &NewTheme, logo_path: Option<&Path>) -> Result<String, Vec<u8>> {
    if dir.as_os_str().is_empty() {
        return Err("사용자 테마 폴더가 정해지지 않았다".into());
    }
    let id = theme_id_from_name(&req.name)?;
    let q = quote(id.as_bytes());
    if let Some(t) = ts.get(&id) {
        return Err(format!("이름 {q} 는 이미 테마 {} 가 쓴다 — 다른 이름을 지어라", t.title).into());
    }
    if ts.broken(&id).is_some() {
        let why = "폴더가 이미 있다(지금은 쓸 수 없는 테마) — 다른 이름을 짓거나 그 폴더를 고쳐라";
        return Err(format!("테마 폴더에 {q} {why}").into());
    }
    let Some(base) = ts.get(&req.base).filter(|b| !b.user) else {
        return Err(format!("바탕 테마 {} 는 내장 테마여야 한다", quote(req.base.as_bytes())).into());
    };
    if !is_accent(&req.accent) {
        return Err(format!("강조색 {} 는 #rrggbb 꼴이어야 한다", quote(req.accent.as_bytes())).into());
    }
    let org = req.organization.trim();
    if !org.is_empty() {
        if org.chars().count() > 60 {
            return Err("조직 이름은 60자까지".into());
        }
        if check_default("organization", org).is_err() {
            return Err("조직 이름: 한 줄 글자로, { } 없이".into());
        }
    }
    let accent = req.accent.to_ascii_lowercase();
    let mut tokens = BTreeMap::from([("--accent".to_owned(), accent.clone())]);
    // 바탕 테마의 파생 색(옅은 면·제목 번호 등)을 새 강조색으로 미리 계산해 정적 값으로 적는다. 상대 색을 모르는 옛 WebKit 에서도 바탕의 남색 등이
    // 섞이지 않고, 지원하는 엔진에서는 같은 값이다(정적 값을 준 토큰은 물려받은 식이 덮지 않는다).
    let mut vals: BTreeMap<String, String> = base.tokens.iter().cloned().collect();
    vals.insert("--accent".to_owned(), accent);
    // 다른 색(매뉴얼의 --highlight)에서 나온 것은 바탕 그대로
    for (k, expr) in base.derived.iter().filter(|(_, e)| e.contains("var(--accent)")) {
        if let Ok(v) = eval_rel_color(expr, &vals) {
            tokens.insert(k.clone(), v);
        }
    }
    let logo = if req.logo {
        let Some(p) = logo_path.filter(|p| !p.as_os_str().is_empty()) else {
            return Err("로고 파일을 먼저 골라라".into());
        };
        let (b, ext) = read_logo(p)?;
        Some((b, format!("assets/logo{ext}")))
    } else {
        None
    };
    let js = theme_json(
        &req.name.split_whitespace().collect::<Vec<_>>().join(" "),
        &format!("회사 테마 — 바탕 {}", base.title), // 조사가 바탕 이름에 따라 바뀌지 않게
        &base.name,
        &tokens,
        logo.as_ref().map_or("", |(_, name)| name),
        org,
    );

    mkdir_all(dir)?;
    let root = Root::open(dir).map_err(|e| path_error("open", path_bytes(dir), &e))?;
    if let Err(e) = root.mkdir(id.as_bytes()) {
        if e.kind() == io::ErrorKind::AlreadyExists {
            return Err(format!("테마 폴더에 {q} 가 이미 있다 — 덮어쓰지 않는다").into());
        }
        return Err(path_error("mkdirat", id.as_bytes(), &e));
    }
    let mut made = Vec::new();
    let written = write_theme(&root, &id, logo.as_ref(), &js, &mut made);
    if let Err(e) = written {
        // 만든 것을 거꾸로 지운다. 로고를 쓴 뒤 theme.json 에서 실패하면 assets 가 남아 폴더도 남는다(Go 판과 같다)
        for p in made.iter().rev() {
            _ = root.remove(p);
        }
        _ = root.remove(id.as_bytes());
        if e.in_logo {
            _ = root.remove(&cat![id, "/assets"]);
        }
        return Err(e.message);
    }
    Ok(id)
}

/// 테마 파일을 쓰다 난 오류.
struct WriteError {
    message: Vec<u8>,
    in_logo: bool,
}

fn write_theme(
    root: &Root,
    id: &str,
    logo: Option<&(Vec<u8>, String)>,
    js: &[u8],
    made: &mut Vec<Vec<u8>>,
) -> Result<(), WriteError> {
    let mut write = |rel: &str, b: &[u8]| {
        let p = cat![id, "/", rel];
        let mut f = root.create_new(&p).map_err(|e| path_error("openat", &p, &e))?;
        made.push(p.clone());
        f.write_all(b).map_err(|e| path_error("write", &p, &e))
    };
    if let Some((b, name)) = logo {
        let assets = cat![id, "/assets"];
        root.mkdir(&assets).map_err(|e| WriteError { message: path_error("mkdirat", &assets, &e), in_logo: false })?;
        write(name, b).map_err(|message| WriteError { message, in_logo: true })?;
    }
    write("theme.json", js).map_err(|message| WriteError { message, in_logo: false })
}

/// 만든 theme.json 이다(칸 차례가 곧 파일의 키 차례).
fn theme_json(
    title: &str,
    description: &str,
    extends: &str,
    tokens: &BTreeMap<String, String>,
    logo: &str,
    org: &str,
) -> Vec<u8> {
    let mut js = Vec::new();
    let mut o = Object::new(&mut js);
    o.string("title", title).string("description", description).string("extends", extends);
    let mut t = Object::new(o.key("tokens"));
    tokens.iter().for_each(|(k, v)| _ = t.string(k, v));
    t.end();
    o.string_if("logo", logo);
    if !org.is_empty() {
        let mut d = Object::new(o.key("defaults"));
        d.string("organization", org);
        d.end();
    }
    o.end();
    let mut js = indent(&js);
    js.push(b'\n');
    js
}

/// 대화상자에서 고른 로고를 읽는다: 그림 확장자, 링크가 아닌 보통 파일, 2MB 까지. 내용과 확장자(점 포함)를 준다.
pub fn read_logo(p: &Path) -> Result<(Vec<u8>, &'static str), Vec<u8>> {
    let path = path_bytes(p);
    let ext = match to_lower(ext::<OS>(path)).as_slice() {
        b".svg" => ".svg",
        b".png" => ".png",
        b".jpg" | b".jpeg" => ".jpg",
        b".webp" => ".webp",
        _ => return Err("로고는 svg·png·jpg·webp 파일이어야 한다".into()),
    };
    let too_big = || format!("로고가 너무 크다({}MB 까지)", MAX_LOGO >> 20).into_bytes();
    let m = fs::symlink_metadata(p).map_err(|e| path_error("lstat", path, &e))?;
    if !m.is_file() {
        return Err("로고가 보통 파일이 아니다(링크 등)".into());
    }
    if m.len() > MAX_LOGO as u64 {
        return Err(too_big());
    }
    let f = open(p).map_err(|e| path_error("open", path, &e))?;
    let b = read_limit(f, MAX_LOGO as u64).map_err(|e| path_error("read", path, &e))?;
    if b.len() > MAX_LOGO { Err(too_big()) } else { Ok((b, ext)) }
}
