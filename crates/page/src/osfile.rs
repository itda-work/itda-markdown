//! 운영 체제의 파일 — Go 의 `os` 와 같은 오류 문구, 경로 바이트 바꾸기, 막히지 않는 열기, 폴더 하나에 가둔 파일 연산(`os.Root`).

use std::ffi::OsString;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::cat;
use crate::gopath::{OS, clean};

/// 경로의 바이트. Windows 에서는 UTF-8(짝 없는 서로게이트는 WTF-8)이다.
pub fn path_bytes(p: &Path) -> &[u8] {
    p.as_os_str().as_encoded_bytes()
}

/// 바이트로 경로를 만든다. Windows 에서 UTF-8 이 아닌 바이트는 U+FFFD 가 되어 그 파일은 찾지 못한다.
pub fn os_path(b: &[u8]) -> PathBuf {
    #[cfg(unix)]
    let s: OsString = std::os::unix::ffi::OsStringExt::from_vec(b.to_vec());
    #[cfg(not(unix))]
    let s: OsString = String::from_utf8_lossy(b).into_owned().into();
    s.into()
}

/// 오류의 까닭만 — Go 의 errno 문구다. Unix 는 strerror 의 첫 글자를 소문자로 한 것이다(둘째 글자도 소문자일 때).
pub fn reason(e: &io::Error) -> String {
    let s = e.to_string();
    let s = s.split(" (os error ").next().unwrap_or_default();
    let mut c = s.chars();
    match (c.next(), c.clone().next()) {
        (Some(a), Some(b)) if cfg!(unix) && a.is_ascii_uppercase() && b.is_ascii_lowercase() => {
            format!("{}{}", a.to_ascii_lowercase(), c.as_str())
        }
        _ => s.to_owned(),
    }
}

/// `*fs.PathError` 의 문구.
pub fn path_error(op: &str, p: &[u8], e: &io::Error) -> Vec<u8> {
    cat![op, " ", p, ": ", reason(e)]
}

/// `filepath.Abs`. 오류는 문구다.
#[cfg(not(windows))]
pub fn abs(p: &Path) -> Result<PathBuf, Vec<u8>> {
    let b = path_bytes(p);
    let full = if b.starts_with(b"/") { clean::<OS>(b) } else { crate::gopath::join::<OS>(&getwd()?, b) };
    Ok(os_path(&full))
}

/// `filepath.Abs`. Windows 는 운영 체제가 푼다(`GetFullPathName`).
#[cfg(windows)]
pub fn abs(p: &Path) -> Result<PathBuf, Vec<u8>> {
    let full = std::path::absolute(p).map_err(|e| reason(&e))?;
    Ok(os_path(&clean::<OS>(path_bytes(&full))))
}

/// `os.Getwd` — `PWD` 가 지금 폴더를 가리키면 그 이름을 그대로 쓴다. 링크를 지나 들어온 폴더의 위 폴더(`_metadata.yml` 을 찾는 자리)는
/// 그 이름으로 정해진다. Go 가 아주 긴 경로에서 위 폴더를 하나씩 읽어 이름을 잇는 길은 옮기지 않았다.
#[cfg(not(windows))]
fn getwd() -> Result<Vec<u8>, Vec<u8>> {
    #[cfg(unix)]
    if let Some(pwd) = std::env::var_os("PWD").filter(|d| d.as_encoded_bytes().starts_with(b"/")) {
        use std::os::unix::fs::MetadataExt;
        let dot = fs::metadata(".").map_err(|e| path_error("stat", b".", &e))?;
        if fs::metadata(&pwd).is_ok_and(|d| (d.dev(), d.ino()) == (dot.dev(), dot.ino())) {
            return Ok(pwd.into_encoded_bytes());
        }
    }
    let dir = std::env::current_dir().map_err(|e| cat!["getwd: ", reason(&e)])?;
    Ok(path_bytes(&dir).to_vec())
}

/// 읽기로 열되 FIFO 에서 막히지 않게 한다 — FIFO 를 파일 이름으로 두면 쓰는 쪽이 없을 때 열기가 막힌다. 막지 않고 열어 보통 파일인지 본 뒤
/// 거부한다. 보통 파일의 읽기에는 영향이 없다. Windows 의 이름 있는 파이프는 파일 경로로 열리지 않아 더할 것이 없다. 그 밖의 운영 체제는
/// 실행해 보지 않았다(미검증).
fn read_options(follow: bool) -> OpenOptions {
    let mut o = OpenOptions::new();
    o.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.custom_flags(flags::NONBLOCK | if follow { 0 } else { flags::NOFOLLOW });
    }
    #[cfg(windows)]
    if !follow {
        use std::os::windows::fs::OpenOptionsExt;
        o.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT — 링크를 따라가지 않고 링크 자신을 연다
    }
    #[cfg(not(any(unix, windows)))]
    let _ = follow;
    o
}

#[cfg(unix)]
mod flags {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub const NONBLOCK: i32 = 0x800;
    #[cfg(all(any(target_os = "linux", target_os = "android"), any(target_arch = "arm", target_arch = "aarch64")))]
    pub const NOFOLLOW: i32 = 0x8000;
    #[cfg(all(any(target_os = "linux", target_os = "android"), not(any(target_arch = "arm", target_arch = "aarch64"))))]
    pub const NOFOLLOW: i32 = 0x2_0000;
    // macOS·iOS 와 BSD
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    pub const NONBLOCK: i32 = 0x4;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    pub const NOFOLLOW: i32 = 0x100;
}

/// 읽기로 연다(링크는 따라간다, FIFO 에서 막히지 않는다).
pub fn open(p: &Path) -> io::Result<File> {
    read_options(true).open(p)
}

/// `limit` 바이트까지 읽는다. 더 있으면 `limit + 1` 바이트가 온다.
pub fn read_limit(f: File, limit: u64) -> io::Result<Vec<u8>> {
    let mut b = Vec::new();
    f.take(limit + 1).read_to_end(&mut b)?;
    Ok(b)
}

/// 폴더 하나에 가둔 파일 연산(Go 의 `os.Root`).
///
/// 표준 라이브러리에 폴더 핸들 기준의 열기(openat)가 없어, 받는 경로의 조각마다 링크가 아닌지 보고 연 다음 한 번 더 본다: 뿌리부터
/// 조각마다 링크 아닌 폴더이고, 그 자리의 파일이 연 파일과 같은 것(장치·inode)이어야 한다. 그래서 검사와 열기 사이에 링크로 바꿔치기한
/// 파일은 거부한다. Go 는 뿌리 안을 가리키는 링크로 바뀐 것은 따라가지만 여기서는 그것도 거부한다. Windows 에서는 연 파일의 동일성을 볼
/// 안정된 방법이 표준 라이브러리에 없어 조각 검사까지만 한다.
pub struct Root(PathBuf);

fn changed() -> io::Error {
    io::Error::other("path escapes from parent")
}

impl Root {
    /// 없는 폴더도 오류다. 먼저 열고 폴더인지는 그 뒤에 본다 — 읽을 권한이 없는 파일은 폴더가 아니어서가 아니라 권한으로 거부된다.
    /// (Go 는 FIFO 를 주면 여기서 막힌다. 막히지 않고 폴더가 아니라고 답한다.)
    pub fn open(dir: &Path) -> io::Result<Self> {
        let opened = if cfg!(unix) { open(dir)?.metadata()? } else { fs::metadata(dir)? };
        if !opened.is_dir() {
            return Err(io::Error::other("not a directory"));
        }
        fs::read_dir(dir)?;
        Ok(Self(dir.to_owned()))
    }

    /// 슬래시 상대 경로 `rel` 의 자리. 뿌리 밖을 가리킬 수 있는 꼴은 오류다.
    fn at(&self, rel: &[u8]) -> io::Result<PathBuf> {
        let mut p = self.0.clone();
        for part in rel.split(|&c| c == b'/') {
            if matches!(part, b"" | b"." | b"..") || cfg!(windows) && !windows_name(part) {
                return Err(changed());
            }
            p.push(os_path(part));
        }
        Ok(p)
    }

    /// `rel` 의 위 폴더들이 모두 링크 아닌 폴더이고, 그 자리의 것이 링크가 아닌지 본다.
    fn check(&self, rel: &[u8]) -> io::Result<Metadata> {
        for (i, _) in rel.iter().enumerate().filter(|(_, c)| **c == b'/') {
            if !fs::symlink_metadata(self.at(&rel[..i])?)?.is_dir() {
                return Err(changed());
            }
        }
        let m = fs::symlink_metadata(self.at(rel)?)?;
        if m.is_symlink() { Err(changed()) } else { Ok(m) }
    }

    /// 폴더에 든 것의 이름과 종류 — 이름 순. 뿌리는 빈 글이다.
    pub fn read_dir(&self, rel: &[u8]) -> io::Result<Vec<(Vec<u8>, fs::FileType)>> {
        let dir = if rel.is_empty() {
            self.0.clone()
        } else {
            self.check(rel)?;
            self.at(rel)?
        };
        let mut out = Vec::new();
        for e in fs::read_dir(dir)? {
            let e = e?;
            out.push((e.file_name().as_encoded_bytes().to_vec(), e.file_type()?));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    /// 파일을 읽기로 연다. 링크는 따라가지 않는다.
    pub fn open_file(&self, rel: &[u8]) -> io::Result<File> {
        self.check(rel)?;
        let f = read_options(false).open(self.at(rel)?)?;
        let opened = f.metadata()?;
        let now = self.check(rel)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (opened.dev(), opened.ino()) != (now.dev(), now.ino()) {
                return Err(changed());
            }
        }
        if opened.is_symlink() || opened.file_type() != now.file_type() {
            return Err(changed());
        }
        Ok(f)
    }

    pub fn mkdir(&self, rel: &[u8]) -> io::Result<()> {
        new_dir(&self.at(rel)?)
    }

    /// 없는 파일을 새로 만들어 연다. 있으면(링크여도) 오류다.
    pub fn create_new(&self, rel: &[u8]) -> io::Result<File> {
        let mut o = OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o644);
        o.open(self.at(rel)?)
    }

    /// 파일이나 빈 폴더 하나를 지운다.
    pub fn remove(&self, rel: &[u8]) -> io::Result<()> {
        let p = self.at(rel)?;
        if fs::symlink_metadata(&p)?.is_dir() { fs::remove_dir(p) } else { fs::remove_file(p) }
    }
}

fn new_dir(p: &Path) -> io::Result<()> {
    #[allow(unused_mut)]
    let mut b = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o755);
    b.create(p)
}

/// `os.MkdirAll(p, 0o755)`. 오류는 문구다.
pub fn mkdir_all(p: &Path) -> Result<(), Vec<u8>> {
    match fs::metadata(p) {
        Ok(m) if m.is_dir() => return Ok(()),
        Ok(_) => return Err(cat!["mkdir ", path_bytes(p), ": not a directory"]),
        Err(_) => {}
    }
    if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
        mkdir_all(parent)?;
    }
    match new_dir(p) {
        Err(e) if !fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) => Err(path_error("mkdir", path_bytes(p), &e)),
        _ => Ok(()),
    }
}

/// Windows 에서 폴더 안의 이름 하나로 쓸 수 있는지 — 드라이브·대체 스트림(`:`), 구분자, `?`, 장치 이름(CON·NUL·COM1 등)을 거부한다.
///
/// Go 는 확장자가 붙은 장치 이름(`CON.txt`)을 Windows 에 물어 정하지만(11 부터는 보통 파일이다) 여기서는 늘 거부한다.
fn windows_name(name: &[u8]) -> bool {
    if name.iter().any(|c| matches!(c, b':' | b'\\' | b'/' | b'?' | 0)) {
        return false;
    }
    let base = name.split(|&c| c == b'.').next().unwrap_or_default();
    let base = base.trim_ascii_end().to_ascii_uppercase();
    let device = match base.as_slice() {
        b"CON" | b"PRN" | b"AUX" | b"NUL" | b"CONIN$" | b"CONOUT$" => true,
        [b'C', b'O', b'M', n @ ..] | [b'L', b'P', b'T', n @ ..] => {
            matches!(n, [b'1'..=b'9']) || ["²", "³", "¹"].iter().any(|d| d.as_bytes() == n)
        }
        _ => false,
    };
    !device
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_names() {
        for bad in ["a:b", r"a\b", "nul", "NUL ", "Con.css", "com1", "LPT²", "conin$", "a?"] {
            assert!(!windows_name(bad.as_bytes()), "{bad}");
        }
        for ok in ["theme.css", "console", "com", "com10", "nulx.md", "좋은회사"] {
            assert!(windows_name(ok.as_bytes()), "{ok}");
        }
    }
}
