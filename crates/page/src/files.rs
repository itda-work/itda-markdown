//! 메모리에 둔 파일 묶음(Go 판이 쓰는 `embed.FS`·`fstest.MapFS`). 경로는 뿌리 기준의 슬래시 경로이고 중간 폴더는 저절로 생긴다.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::cat;

/// 묶음 안의 것 하나.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Dir,
    File(Cow<'static, [u8]>),
    /// 보통 파일도 폴더도 아닌 것(링크 등)
    Other,
}

#[derive(Clone, Debug, Default)]
pub struct Files(BTreeMap<Vec<u8>, Entry>);

/// 파일을 읽지 못한 까닭.
#[derive(Debug, PartialEq)]
pub struct ReadError {
    /// 없는 파일이다(`fs.ErrNotExist`)
    pub missing: bool,
    pub message: Vec<u8>,
}

/// `fs.ValidPath` — 뿌리(`.`)이거나, 빈 조각·`.`·`..` 이 없는 UTF-8 슬래시 경로.
pub fn valid_path(p: &[u8]) -> bool {
    std::str::from_utf8(p).is_ok() && (p == b"." || p.split(|&c| c == b'/').all(|s| !matches!(s, b"" | b"." | b"..")))
}

impl Files {
    pub fn insert(&mut self, path: impl Into<Vec<u8>>, entry: Entry) {
        self.0.insert(path.into(), entry);
    }

    /// 바이너리에 끼운 파일들로 만든다.
    pub fn embedded(files: &[(&str, &'static [u8])]) -> Self {
        Self(files.iter().map(|(p, b)| (p.as_bytes().to_vec(), Entry::File(Cow::Borrowed(b)))).collect())
    }

    /// 폴더 `dir`(뿌리는 빈 글)에 든 것 — 이름 순.
    pub fn read_dir(&self, dir: &[u8]) -> BTreeMap<&[u8], &Entry> {
        let prefix = if dir.is_empty() { Vec::new() } else { cat![dir, "/"] };
        let mut out = BTreeMap::new();
        for (p, e) in self.0.range(prefix.clone()..).take_while(|(p, _)| p.starts_with(&prefix)) {
            let rest = &p[prefix.len()..];
            match rest.iter().position(|&c| c == b'/') {
                Some(n) => _ = out.entry(&rest[..n]).or_insert(&Entry::Dir),
                None => _ = out.insert(rest, e),
            }
        }
        out
    }

    pub fn read(&self, path: &[u8]) -> Result<&[u8], ReadError> {
        let fail = |op: &str, missing, why: &str| Err(ReadError { missing, message: cat![op, " ", path, ": ", why] });
        if !valid_path(path) {
            return fail("open", false, "invalid argument");
        }
        match self.0.get(path) {
            Some(Entry::File(b)) => Ok(b),
            Some(_) => fail("read", false, "invalid argument"),
            None if !self.read_dir(path).is_empty() => fail("read", false, "invalid argument"),
            None => fail("open", true, "file does not exist"),
        }
    }

    /// `dir` 아래를 `fs.WalkDir` 의 차례(이름 순, 폴더 먼저 들르고 안으로)로 들른다. 폴더에서 거짓을 돌려주면 그 안으로 들어가지 않는다.
    pub fn walk<E>(&self, dir: &[u8], visit: &mut impl FnMut(&[u8], &Entry) -> Result<bool, E>) -> Result<(), E> {
        for (name, e) in self.read_dir(dir) {
            let p = cat![dir, "/", name];
            if visit(&p, e)? && *e == Entry::Dir {
                self.walk(&p, visit)?;
            }
        }
        Ok(())
    }
}
