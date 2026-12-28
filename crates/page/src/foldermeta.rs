//! 폴더 기본 frontmatter `_metadata.yml` 찾기·읽기. 경로를 아는 쪽(호스트 앱)이 파일을 찾아 읽어 `mdoc::Options::folder_meta` 로 넘긴다 —
//! `mdoc::render` 는 경로를 모르는 순수 함수다.

use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mdoc::FolderMeta;

use crate::cat;
use crate::gopath::{OS, dir, is_sep, join, rel, to_slash};
use crate::osfile::{open, os_path, path_bytes, read_limit};

/// 폴더 기본 frontmatter 파일 이름이다(Quarto 관례).
pub const FOLDER_META_NAME: &str = "_metadata.yml";
/// 폴더 파일 하나의 크기 상한이다. 넘으면 그 파일을 건너뛰고 경고한다.
pub const MAX_FOLDER_META_BYTES: usize = 64 << 10;
/// 문서 폴더에서 위로 올라가는 단계 상한이다(순환·이상한 트리 대비).
pub const MAX_FOLDER_META_DEPTH: usize = 64;

/// 이 폴더 위로는 더 올라가지 않는 경계인지다: macOS 의 마운트 볼륨 루트 `/Volumes/<디스크>`(그 폴더의 파일은 읽고 멈춘다)와 Windows 드라이브
/// 루트(예: `C:\` — 어느 플랫폼에서 실행해도 글자로 판정해 시험이 돌게). 그 밖은 경로 루트뿐이다(홈 멈춤은 [`home_dir_for`] 가 따로 본다).
pub fn folder_meta_stop(dir: &[u8]) -> bool {
    match dir {
        [drive, b':', b'\\' | b'/'] if drive.is_ascii_alphabetic() => true,
        b"/" => true,
        _ => dir.strip_prefix(b"/Volumes/").is_some_and(|rest| !rest.is_empty() && !rest.contains(&b'/')),
    }
}

/// 탐색을 멈출 홈 폴더다. 문서 폴더가 홈 아래(홈 자체 포함)면 홈을 돌려주고, 홈을 못 찾거나 문서가 홈 밖이면 `None`(그때는 볼륨·경로 루트·깊이
/// 상한까지만 간다 — 홈 밖 문서도 상속은 쓴다).
pub fn home_dir_for(dir: &Path) -> Option<PathBuf> {
    // Go 의 os.UserHomeDir 처럼 환경변수만 본다
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).filter(|h| !h.is_empty())?;
    under_home(home.as_encoded_bytes(), path_bytes(dir)).then(|| home.into())
}

/// `dir` 이 `home` 이거나 그 아래인지.
pub(crate) fn under_home(home: &[u8], dir: &[u8]) -> bool {
    dir == home || rel::<OS>(home, dir).is_some_and(|r| !(r.starts_with(b"..") && r.get(2).is_none_or(|&c| is_sep::<OS>(c))))
}

/// 문서 폴더부터 위로 폴더를 올라가며 `_metadata.yml` 이 있는 폴더를 가까운 것부터 돌려준다. 홈 폴더(그 파일까지 읽고), 볼륨·경로 루트, 깊이
/// 상한에서 멈춘다. 찾기와 감시(stamp)가 같은 목록을 쓴다 — 새로 생긴 파일도 감시가 잡는다.
fn folder_meta_dirs(doc_dir: Vec<u8>) -> Vec<Vec<u8>> {
    let mut dirs = Vec::new();
    let home = home_dir_for(&os_path(&doc_dir));
    let mut cur = doc_dir;
    for depth in 0.. {
        if fs::metadata(meta_path(&cur)).is_ok_and(|m| m.is_file()) {
            dirs.push(cur.clone());
        }
        let parent = dir::<OS>(&cur);
        // 홈(파일을 본 뒤)·볼륨 루트·상한·경로 루트에서 멈춘다
        if home.as_deref().is_some_and(|h| path_bytes(h) == cur)
            || folder_meta_stop(&cur)
            || depth >= MAX_FOLDER_META_DEPTH
            || parent == cur
        {
            break;
        }
        cur = parent;
    }
    dirs
}

fn meta_path(dir: &[u8]) -> PathBuf {
    os_path(&join::<OS>(dir, FOLDER_META_NAME.as_bytes()))
}

/// 문서에 적용할 폴더 파일을 먼 폴더 → 가까운 폴더 순으로 돌려준다(mdoc 이 가까운 것을 나중에 얹는다). `doc_path` 가 비면(붙여넣은 원문 등) 빈
/// 목록이다. 읽지 못한 파일(크기 상한 초과·권한)은 YAML 을 비우고 `err` 에 까닭을 싣는다 — 그 파일만 건너뛰고 경고하는 규칙(`mdoc::inherit`)에
/// 맞춘다. 렌더마다 다시 읽는다(파일이 작고 몇 개뿐이라 캐시하지 않는다 — 같은 크기·같은 수정 시각으로 덮어쓴 변경을 캐시가 숨기지 않게. 감시의
/// 판정 한계는 문서 자신의 감시와 같다).
pub(crate) fn find_folder_metas(doc_path: &Path) -> Vec<FolderMeta> {
    if doc_path.as_os_str().is_empty() {
        return Vec::new();
    }
    let doc_dir = dir::<OS>(path_bytes(doc_path));
    let read = |d: &Vec<u8>| {
        let p = join::<OS>(d, FOLDER_META_NAME.as_bytes());
        let rel = to_slash::<OS>(rel::<OS>(&doc_dir, &p).unwrap_or_else(|| p.clone()));
        read_folder_meta(&String::from_utf8_lossy(&rel), &os_path(&p))
    };
    folder_meta_dirs(doc_dir.clone()).iter().rev().map(read).collect()
}

/// 파일 하나를 연 다음 상한 안에서 읽는다([`read_meta_file`]).
pub fn read_folder_meta(rel: &str, p: &Path) -> FolderMeta {
    let r = read_meta_file(p);
    FolderMeta { rel: rel.to_owned(), yaml: r.b, err: r.err.to_owned() }
}

/// 폴더 파일 하나를 연 파일에서 읽은 것이다. 내용(`b`)과 권한(`metadata`)은 같은 열린 파일에서 얻는다 — 저장이 기존 권한으로 놓을 때 내용과 다른
/// 순간의 권한을 쓰지 않게.
#[derive(Debug, Default)]
pub struct MetaFileRead {
    pub b: Vec<u8>,
    /// 읽었을 때만 있다
    pub metadata: Option<Metadata>,
    /// 열 때 없었다(`err` 도 있다)
    pub missing: bool,
    /// 읽지 못한 까닭(화면 문구). 비면 `b`·`metadata` 가 있다
    pub err: &'static str,
}

/// 파일을 연 다음 상한 안에서 읽는다(열린 파일이 정규 파일인지 보고 한도까지만 — Stat 뒤 커지거나 교체된 파일을 무한정 읽지 않게). 열기는
/// 비차단이다 — 탐색 뒤 FIFO 로 교체된 파일에서 열기가 붙잡히지 않게([`open`]).
pub fn read_meta_file(p: &Path) -> MetaFileRead {
    let fail = |missing, err| MetaFileRead { missing, err, ..MetaFileRead::default() };
    let file = match open(p) {
        Ok(f) => f,
        Err(e) => return fail(e.kind() == std::io::ErrorKind::NotFound, "읽지 못함"),
    };
    let Some(m) = file.metadata().ok().filter(Metadata::is_file) else {
        return fail(false, "정규 파일이 아님");
    };
    match read_limit(file, MAX_FOLDER_META_BYTES as u64) {
        Err(_) => fail(false, "읽지 못함"),
        Ok(b) if b.len() > MAX_FOLDER_META_BYTES => fail(false, "파일이 너무 큼(64KB 넘음)"),
        Ok(b) => MetaFileRead { b, metadata: Some(m), missing: false, err: "" },
    }
}

/// 문서에 적용될 폴더 파일들의 상태(폴더·수정 시각·크기)를 한 글자로 묶는다. 앱의 감시가 「폴더 파일이 바뀌었는가」 를 잰다 — 문서 자신의 감시와
/// 같은 방식이라 같은 한계가 있다(같은 크기·같은 수정 시각으로 덮어쓴 변경은 못 본다). `doc_path` 가 비면 빈 글이다.
pub fn folder_meta_stamp(doc_path: &Path) -> Vec<u8> {
    let mut b = Vec::new();
    if doc_path.as_os_str().is_empty() {
        return b;
    }
    for d in folder_meta_dirs(dir::<OS>(path_bytes(doc_path))) {
        if let Ok(m) = fs::metadata(meta_path(&d)) {
            b.extend(cat![to_slash::<OS>(d), format!("|{}|{};", mod_nanos(&m), m.len())]);
        }
    }
    b
}

/// 1970 년부터의 나노초. 앞선 시각은 음수다.
pub(crate) fn nanos(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i64,
        Err(e) => -(e.duration().as_nanos() as i64),
    }
}

/// 수정 시각(1970 년부터의 나노초).
pub(crate) fn mod_nanos(m: &Metadata) -> i64 {
    m.modified().map_or(0, nanos)
}
