//! 폴더 핸들이 없는 곳(Windows 등)의 [`Root`] — 표준 라이브러리의 경로 연산만 쓴다.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use super::{Kind, changed, parts, path_bytes, path_error};
use crate::osfile::os_path;

/// 읽기로 연다(링크는 따라간다). Windows 의 이름 있는 파이프는 파일 경로로 열리지 않아 막힐 것이 없다.
pub fn open(p: &Path) -> io::Result<File> {
    File::open(p)
}

/// 폴더 하나에 가둔 파일 연산(Go 의 `os.Root`). **Go 만큼 막지 못한다** — 표준 라이브러리에 폴더 핸들 기준의 열기가 없어 경로 글로 본다.
///
/// 막는 것:
/// - `..`·빈 조각·드라이브·대체 스트림·장치 이름처럼 이름만으로 밖을 가리키는 경로.
/// - 읽기·목록: 부를 때 조각이 이미 링크인 것. 파일은 연 다음 한 번 더 보므로, 그때 링크인 것도.
///
/// 막지 못하는 것(다른 프로세스가 일하는 동안 폴더를 링크로 바꿔치기할 때만):
/// - 읽기: 두 검사 사이에 링크로 바꿨다가 되돌린 것. 연 파일이 그 자리의 파일인지 볼 안정된 방법이 없다.
/// - 목록: 검사와 읽기 사이에 바꾼 것.
/// - 만들기·지우기: 위 폴더가 링크인지 보지 않는다. 밖에 새 파일을 만들거나 밖의 같은 이름을 지울 수 있다.
///
/// Windows 에서 돌려 보지 않았다(미검증).
pub struct Root(PathBuf);

impl Root {
    /// 없는 폴더도 오류다.
    pub fn open(dir: &Path) -> io::Result<Self> {
        if !fs::metadata(dir)?.is_dir() {
            return Err(io::Error::other("not a directory"));
        }
        fs::read_dir(dir)?;
        Ok(Self(dir.to_owned()))
    }

    /// 슬래시 상대 경로 `rel` 의 자리.
    fn at(&self, rel: &[u8]) -> io::Result<PathBuf> {
        let mut p = self.0.clone();
        p.extend(parts(rel)?.into_iter().map(os_path));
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

    /// 폴더에 든 것의 이름과 종류 — 이름 순. 뿌리는 빈 글이다. 오류는 문구다.
    pub fn read_dir(&self, rel: &[u8]) -> Result<Vec<(Vec<u8>, Kind)>, Vec<u8>> {
        let list = || {
            let dir = if rel.is_empty() { self.0.clone() } else { self.check(rel).and_then(|_| self.at(rel))? };
            let mut out = Vec::new();
            for e in fs::read_dir(dir)? {
                let e = e?;
                let t = e.file_type()?;
                let kind = match () {
                    () if t.is_symlink() => Kind::Link,
                    () if t.is_dir() => Kind::Dir,
                    () if t.is_file() => Kind::File,
                    () => Kind::Other,
                };
                out.push((e.file_name().as_encoded_bytes().to_vec(), kind));
            }
            out.sort_by(|a, b| a.0.cmp(&b.0));
            Ok(out)
        };
        list().map_err(|e| {
            if rel.is_empty() { path_error("readdir", path_bytes(&self.0), &e) } else { path_error("openat", rel, &e) }
        })
    }

    /// 파일을 읽기로 연다. 링크는 따라가지 않는다.
    pub fn open_file(&self, rel: &[u8]) -> io::Result<File> {
        self.check(rel)?;
        let mut o = OpenOptions::new();
        o.read(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut o, 0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT — 링크 자신을 연다
        let f = o.open(self.at(rel)?)?;
        let opened = f.metadata()?;
        let now = self.check(rel)?;
        if opened.is_symlink() || opened.file_type() != now.file_type() {
            return Err(changed());
        }
        Ok(f)
    }

    pub fn mkdir(&self, rel: &[u8]) -> io::Result<Made> {
        let p = self.at(rel)?;
        fs::create_dir(&p)?;
        Ok(Made(p))
    }

    /// 없는 파일을 새로 만들어 연다. 있으면(링크여도) 오류다.
    pub fn create_new(&self, rel: &[u8]) -> io::Result<(File, Made)> {
        let p = self.at(rel)?;
        Ok((File::create_new(&p)?, Made(p)))
    }
}

/// 만든 것 하나. 경로로 지운다.
pub struct Made(PathBuf);

impl Made {
    /// 파일이나 빈 폴더 하나를 지운다.
    pub fn remove(&self) -> io::Result<()> {
        if fs::symlink_metadata(&self.0)?.is_dir() { fs::remove_dir(&self.0) } else { fs::remove_file(&self.0) }
    }
}
