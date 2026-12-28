//! 운영 체제의 파일 — Go 의 `os` 와 같은 오류 문구, 경로 바이트 바꾸기, 막히지 않는 열기, 폴더 하나에 가둔 파일 연산(`os.Root`).

#[cfg(not(unix))]
mod other;
#[cfg(unix)]
mod unix;

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[cfg(not(unix))]
pub use other::{Made, Root, open};
#[cfg(unix)]
pub use unix::{Made, Root, open};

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

/// `limit` 바이트까지 읽는다. 더 있으면 `limit + 1` 바이트가 온다.
pub fn read_limit(f: File, limit: u64) -> io::Result<Vec<u8>> {
    let mut b = Vec::new();
    f.take(limit + 1).read_to_end(&mut b)?;
    Ok(b)
}

/// 폴더에 든 것의 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dir,
    Link,
    File,
    /// FIFO·소켓·장치
    Other,
}

/// 뿌리 밖을 가리키거나 링크인 것.
fn changed() -> io::Error {
    io::Error::other("path escapes from parent")
}

/// [`Root`] 에 주는 슬래시 상대 경로의 조각. 뿌리 밖을 가리킬 수 있는 꼴은 오류다.
fn parts(rel: &[u8]) -> io::Result<Vec<&[u8]>> {
    let parts: Vec<_> = rel.split(|&c| c == b'/').collect();
    let bad = |p: &&[u8]| matches!(*p, b"" | b"." | b"..") || cfg!(windows) && !windows_name(p);
    if parts.iter().any(bad) { Err(changed()) } else { Ok(parts) }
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

    /// 뿌리 `root` 와 바깥 폴더 `out`. 두 곳에 같은 이름의 파일이 있다.
    #[cfg(unix)]
    fn root_and_outside() -> (crate::samples::TempDir, Root) {
        let dir = crate::samples::TempDir::new();
        for p in ["root/acme/assets/logo.png", "root/acme/theme.json"] {
            dir.put(p, "안");
        }
        for p in ["out/assets/logo.png", "out/theme.json"] {
            dir.put(p, "밖");
        }
        let root = Root::open(&dir.path().join("root")).unwrap();
        (dir, root)
    }

    /// `p` 아래의 이름과 내용(링크는 가리키는 곳).
    #[cfg(unix)]
    fn listing(p: &Path) -> Vec<(PathBuf, String)> {
        let mut out = Vec::new();
        for e in fs::read_dir(p).unwrap() {
            let p = e.unwrap().path();
            let m = fs::symlink_metadata(&p).unwrap();
            let what = match m.is_symlink() {
                true => format!("→ {}", fs::read_link(&p).unwrap().display()),
                false if m.is_dir() => "폴더".into(),
                false => fs::read_to_string(&p).unwrap(),
            };
            out.push((p.clone(), what));
            if m.is_dir() {
                out.extend(listing(&p));
            }
        }
        out.sort();
        out
    }

    #[cfg(unix)]
    fn refused<T>(r: io::Result<T>) {
        assert_eq!(r.err().expect("거부하지 않음").to_string(), changed().to_string());
    }

    /// 위 폴더나 그 자리의 것이 이미 링크면 읽기·목록·만들기를 거부한다 — 뿌리 안을 가리키는 링크도.
    #[cfg(unix)]
    #[test]
    fn root_refuses_links() {
        use std::os::unix::fs::symlink;
        let (dir, root) = root_and_outside();
        let at = |p: &str| dir.path().join(p);
        for (name, to) in [("abs", at("out")), ("rel", "../out".into()), ("inside", "acme".into())] {
            symlink(to, at("root").join(name)).unwrap();
            symlink(at("root").join(name).join("theme.json"), at("root/acme").join(name)).unwrap();
        }
        let before = listing(dir.path());
        for name in ["abs", "rel", "inside"] {
            let below = |p: &str| [name, p].concat().into_bytes();
            refused(root.open_file(&below("/theme.json")));
            refused(root.open_file(&below("/assets/logo.png")));
            refused(root.open_file(&cat!["acme/", name]));
            refused(root.mkdir(&below("/new")));
            refused(root.mkdir(&below("/assets/new")));
            refused(root.create_new(&below("/new.json")));
            refused(root.create_new(&below("/assets/new.json")));
            for p in [name.to_owned(), format!("{name}/assets")] {
                let e = root.read_dir(p.as_bytes()).unwrap_err();
                assert_eq!(String::from_utf8(e).unwrap(), format!("openat {p}: path escapes from parent"));
            }
            // 그 자리에 링크가 있으면 새로 만들지 못한다
            for r in [root.mkdir(name.as_bytes()).err(), root.create_new(&cat!["acme/", name]).err()] {
                assert_eq!(r.unwrap().kind(), io::ErrorKind::AlreadyExists);
            }
        }
        for p in ["../out/theme.json", "acme/../../out/theme.json", "/etc/hosts", "acme//theme.json", ".", ""] {
            refused(root.open_file(p.as_bytes()));
            refused(root.create_new(p.as_bytes()));
            refused(root.mkdir(p.as_bytes()));
        }
        assert_eq!(listing(dir.path()), before);
    }

    /// 뿌리를 연 뒤 그 이름이 링크로 바뀌어도 연 폴더에서 일한다.
    #[cfg(unix)]
    #[test]
    fn root_keeps_its_folder() {
        let (dir, root) = root_and_outside();
        let at = |p: &str| dir.path().join(p);
        fs::rename(at("root"), at("moved")).unwrap();
        std::os::unix::fs::symlink(at("out"), at("root")).unwrap();
        let before = listing(&at("out"));
        let names: Vec<_> = root.read_dir(b"").unwrap().into_iter().map(|(n, k)| (String::from_utf8(n).unwrap(), k)).collect();
        assert_eq!(names, [("acme".to_owned(), Kind::Dir)]);
        root.mkdir(b"new").unwrap();
        assert!(at("moved/new").is_dir());
        assert_eq!(listing(&at("out")), before);
    }

    /// 폴더를 만든 뒤 파일을 쓰기 전에 그 폴더를 바깥의 링크로 바꿔치기한다. 바깥에 쓰지도, 되돌리며 지우지도 않는다.
    #[cfg(unix)]
    #[test]
    fn swapped_before_write() {
        let (dir, root) = root_and_outside();
        let at = |p: &str| dir.path().join(p);
        for logo in [None, Some((b"logo".to_vec(), "assets/logo.png".to_owned()))] {
            let folder = root.mkdir(b"new").unwrap();
            fs::rename(at("root/new"), at("moved")).unwrap();
            std::os::unix::fs::symlink(at("out"), at("root/new")).unwrap();
            let before = listing(&at("out"));
            let e = crate::usertheme::write_theme(&root, "new", &folder, logo.as_ref(), b"{}").unwrap_err();
            let want = if logo.is_some() { "mkdirat new/assets" } else { "openat new/theme.json" };
            assert_eq!(String::from_utf8(e).unwrap(), format!("{want}: path escapes from parent"));
            assert_eq!(listing(&at("out")), before);
            assert!(listing(&at("moved")).is_empty() && !at("root/new").is_symlink());
            fs::remove_dir(at("moved")).unwrap();
        }
    }

    /// 파일까지 만든 뒤 바꿔치기한다. 되돌리는 지우기는 만든 것을 지우고, 바깥의 같은 이름은 그대로 둔다.
    #[cfg(unix)]
    #[test]
    fn swapped_before_remove() {
        let (dir, root) = root_and_outside();
        let at = |p: &str| dir.path().join(p);
        let mut made = vec![root.mkdir(b"new").unwrap(), root.mkdir(b"new/assets").unwrap()];
        made.extend(["new/assets/logo.png", "new/theme.json"].map(|p| root.create_new(p.as_bytes()).unwrap().1));
        fs::rename(at("root/new"), at("moved")).unwrap();
        std::os::unix::fs::symlink(at("out"), at("root/new")).unwrap();
        let before = listing(&at("out"));
        made.iter().rev().for_each(|m| m.remove().unwrap());
        assert_eq!(listing(&at("out")), before);
        assert!(listing(&at("moved")).is_empty() && !at("root/new").is_symlink());
        assert_eq!(made[2].remove().unwrap_err().kind(), io::ErrorKind::NotFound);
    }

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
