//! 폴더 핸들 기준의 [`Root`] — Go 의 `os/root_unix.go` 와 같은 꼴이다.

use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, RawMode, mkdirat, openat, statat, unlinkat};
use rustix::io::{Errno, retry_on_intr};

use super::{Kind, changed, parts, path_bytes, path_error};
use crate::cat;

/// 읽기로 연다. 링크는 따라가고, FIFO 에서 막히지 않는다 — FIFO 를 파일 이름으로 두면 쓰는 쪽이 없을 때 열기가 막힌다. 막지 않고 열어 보통
/// 파일인지 본 뒤 거부한다. 보통 파일의 읽기에는 영향이 없다.
pub fn open(p: &Path) -> io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;
    Ok(retry_on_intr(|| rustix::fs::open(p.as_os_str().as_bytes(), flags, Mode::empty()))?.into())
}

/// 폴더 하나에 가둔 파일 연산(Go 의 `os.Root`).
///
/// 뿌리의 핸들을 쥐고, 받는 경로의 조각마다 앞 폴더의 핸들에서 링크를 따라가지 않고 연다(openat·`O_NOFOLLOW`). 경로 글을 다시 풀지 않으므로
/// 일하는 동안 조각을 링크로 바꿔치기해도 뿌리 밖에 닿지 않는다. Go 는 뿌리 안을 가리키는 링크를 따라가지만 여기서는 그것도 거부한다.
pub struct Root {
    dir: OwnedFd,
    path: PathBuf,
}

/// `dir` 의 `name` 을 연다. 링크면 거부한다.
fn open_at(dir: &OwnedFd, name: &[u8], flags: OFlags) -> io::Result<OwnedFd> {
    let flags = flags | OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    retry_on_intr(|| openat(dir, name, flags, Mode::empty())).map_err(|e| match kind_at(dir, name) {
        Ok(Kind::Link) => changed(), // 링크일 때의 errno 는 운영 체제마다 다르다(ELOOP·ENOTDIR·EMLINK)
        _ => e.into(),
    })
}

fn kind_at(dir: &OwnedFd, name: &[u8]) -> Result<Kind, Errno> {
    let st = retry_on_intr(|| statat(dir, name, AtFlags::SYMLINK_NOFOLLOW))?;
    #[allow(clippy::unnecessary_cast)] // 운영 체제마다 폭이 다르다
    Ok(match FileType::from_raw_mode(st.st_mode as RawMode) {
        FileType::Directory => Kind::Dir,
        FileType::Symlink => Kind::Link,
        FileType::RegularFile => Kind::File,
        _ => Kind::Other,
    })
}

impl Root {
    /// 없는 폴더도 오류다. 먼저 열고 폴더인지는 그 뒤에 본다 — 읽을 권한이 없는 파일은 폴더가 아니어서가 아니라 권한으로 거부된다.
    /// (Go 는 FIFO 를 주면 여기서 막힌다. 막히지 않고 폴더가 아니라고 답한다.)
    pub fn open(dir: &Path) -> io::Result<Self> {
        let f = open(dir)?;
        if !f.metadata()?.is_dir() {
            return Err(io::Error::other("not a directory"));
        }
        Ok(Self { dir: f.into(), path: dir.to_owned() })
    }

    /// `rel` 의 위 폴더를 뿌리부터 조각마다 연 핸들과 마지막 이름.
    fn parent<'a>(&self, rel: &'a [u8]) -> io::Result<(OwnedFd, &'a [u8])> {
        let mut parts = parts(rel)?;
        let name = parts.pop().unwrap_or_default();
        let mut dir = self.dir.try_clone()?;
        for part in parts {
            dir = open_at(&dir, part, OFlags::DIRECTORY)?;
        }
        Ok((dir, name))
    }

    /// 폴더에 든 것의 이름과 종류 — 이름 순. 뿌리는 빈 글이다. 읽는 동안 지워진 것은 뺀다. 오류는 Go 의 문구다.
    pub fn read_dir(&self, rel: &[u8]) -> Result<Vec<(Vec<u8>, Kind)>, Vec<u8>> {
        let shown: &[u8] = if rel.is_empty() { b"." } else { rel };
        let opened = if rel.is_empty() {
            open_at(&self.dir, b".", OFlags::DIRECTORY)
        } else {
            self.parent(rel).and_then(|(dir, name)| open_at(&dir, name, OFlags::DIRECTORY))
        };
        let dir = opened.map_err(|e| path_error("openat", shown, &e))?;
        let root = path_bytes(&self.path);
        let full = cat![root, if root.ends_with(b"/") { "" } else { "/" }, shown];

        let fail = |op, p: &[u8], e: Errno| path_error(op, p, &e.into());
        let listed = dir.try_clone().map_err(|e| path_error("fdopendir", &full, &e))?;
        let listed = Dir::new(listed).map_err(|e| fail("fdopendir", &full, e))?;
        let mut out = Vec::new();
        for e in listed {
            let op = if cfg!(target_vendor = "apple") { "readdir" } else { "readdirent" };
            let e = e.map_err(|e| fail(op, &full, e))?;
            let name = e.file_name().to_bytes();
            if matches!(name, b"." | b"..") {
                continue;
            }
            match kind_at(&dir, name) {
                Ok(kind) => out.push((name.to_vec(), kind)),
                Err(Errno::NOENT) => {}
                Err(e) => return Err(fail("fstatat", &cat![full, "/", name], e)),
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    /// 파일을 읽기로 연다. 링크는 따라가지 않고, FIFO 에서 막히지 않는다.
    pub fn open_file(&self, rel: &[u8]) -> io::Result<File> {
        let (dir, name) = self.parent(rel)?;
        Ok(open_at(&dir, name, OFlags::NONBLOCK)?.into())
    }

    pub fn mkdir(&self, rel: &[u8]) -> io::Result<Made> {
        let (dir, name) = self.parent(rel)?;
        retry_on_intr(|| mkdirat(&dir, name, Mode::from_raw_mode(0o755)))?;
        Ok(Made { dir, name: name.to_vec() })
    }

    /// 없는 파일을 새로 만들어 연다. 있으면(링크여도) 오류다.
    pub fn create_new(&self, rel: &[u8]) -> io::Result<(File, Made)> {
        let (dir, name) = self.parent(rel)?;
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let f = retry_on_intr(|| openat(&dir, name, flags, Mode::from_raw_mode(0o644)))?;
        Ok((f.into(), Made { dir, name: name.to_vec() }))
    }
}

/// 만든 것 하나. 만들 때 쥔 위 폴더의 핸들로 지우므로, 그 사이 위 폴더의 이름이 다른 곳을 가리키게 되어도 그쪽 것을 지우지 않는다.
pub struct Made {
    dir: OwnedFd,
    name: Vec<u8>,
}

impl Made {
    /// 파일이나 빈 폴더 하나를 지운다. 그 이름이 링크로 바뀌었으면 링크만 지운다.
    pub fn remove(&self) -> io::Result<()> {
        let unlink = |flags| retry_on_intr(|| unlinkat(&self.dir, &self.name[..], flags));
        let Err(e) = unlink(AtFlags::empty()) else { return Ok(()) };
        unlink(AtFlags::REMOVEDIR).map_err(|dir| if dir == Errno::NOTDIR { e } else { dir }.into())
    }
}
