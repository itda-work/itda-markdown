//! Go 의 `path`·`path/filepath` 가운데 쓰는 것. 경로는 바이트다(이름이 UTF-8 이 아닐 수 있다).
//!
//! `WIN` 이 참이면 Windows 의 규칙이다. 두 규칙을 모두 컴파일해, 시험은 어느 운영 체제에서나 둘 다 본다. 슬래시 경로(`path`)는 `WIN` 이 거짓인
//! 것과 같다.

/// 지금 운영 체제의 규칙.
pub const OS: bool = cfg!(windows);

pub fn is_sep<const WIN: bool>(c: u8) -> bool {
    c == b'/' || WIN && c == b'\\'
}

fn sep<const WIN: bool>() -> u8 {
    if WIN { b'\\' } else { b'/' }
}

/// 첫 구분자에서 자른다.
fn cut<const WIN: bool>(p: &[u8]) -> (&[u8], Option<&[u8]>) {
    match p.iter().position(|&c| is_sep::<WIN>(c)) {
        Some(i) => (&p[..i], Some(&p[i + 1..])),
        None => (p, None),
    }
}

/// `prefix` 로 시작하는지 — 대소문자와 구분자의 종류를 가리지 않고, 더 길면 다음 글자가 구분자여야 한다.
fn has_prefix_fold(s: &[u8], prefix: &[u8]) -> bool {
    let same = |(&p, &c): (&u8, &u8)| if is_sep::<true>(p) { is_sep::<true>(c) } else { p.eq_ignore_ascii_case(&c) };
    s.len() >= prefix.len() && prefix.iter().zip(s).all(same) && s.get(prefix.len()).is_none_or(|&c| is_sep::<true>(c))
}

/// 앞에 붙은 볼륨 이름(`C:`·`\\서버\공유`)의 길이. Windows 밖에서는 0 이다.
fn volume_len<const WIN: bool>(p: &[u8]) -> usize {
    if !WIN {
        return 0;
    }
    // `..` 이 든 볼륨 이름은 볼륨이 아니다
    let valid = |n: usize| if p[..n].split(|&c| is_sep::<true>(c)).any(|part| part == b"..") { 0 } else { n };
    let unc = |from: usize| {
        let seps = p.iter().enumerate().skip(from).filter(|&(_, &c)| is_sep::<true>(c));
        seps.map(|(i, _)| i).nth(1).unwrap_or(p.len())
    };
    if p.get(1) == Some(&b':') {
        return 2;
    }
    if !p.first().is_some_and(|&c| is_sep::<true>(c)) {
        return 0;
    }
    if [&br"\\."[..], br"\\?", br"\??"].iter().any(|d| has_prefix_fold(p, d)) {
        if p.len() == 3 {
            return 3;
        }
        if has_prefix_fold(&p[4..], b"UNC") {
            return valid(unc(8));
        }
        return match cut::<true>(&p[4..]) {
            (_, Some(rest)) => valid(p.len() - rest.len() - 1),
            _ => valid(p.len()),
        };
    }
    if p.get(1).is_some_and(|&c| is_sep::<true>(c)) { valid(unc(2)) } else { 0 }
}

fn from_slash<const WIN: bool>(mut p: Vec<u8>) -> Vec<u8> {
    if WIN {
        p.iter_mut().filter(|c| **c == b'/').for_each(|c| *c = b'\\');
    }
    p
}

/// `filepath.ToSlash`.
pub fn to_slash<const WIN: bool>(mut p: Vec<u8>) -> Vec<u8> {
    if WIN {
        p.iter_mut().filter(|c| **c == b'\\').for_each(|c| *c = b'/');
    }
    p
}

pub fn clean<const WIN: bool>(whole: &[u8]) -> Vec<u8> {
    let (vol, p) = whole.split_at(volume_len::<WIN>(whole));
    if p.is_empty() {
        if vol.len() > 1 && is_sep::<WIN>(vol[0]) && is_sep::<WIN>(vol[1]) {
            return from_slash::<WIN>(whole.to_vec());
        }
        return [whole, b"."].concat();
    }
    let rooted = is_sep::<WIN>(p[0]);
    let mut out = LazyBuf { path: p, buf: None, w: 0 };
    let mut dotdot = 0;
    if rooted {
        out.append(&[sep::<WIN>()]);
        dotdot = 1;
    }
    for part in p.split(|&c| is_sep::<WIN>(c)) {
        match part {
            b"" | b"." => {}
            b".." if out.w > dotdot => {
                out.w -= 1;
                while out.w > dotdot && !is_sep::<WIN>(out.at(out.w)) {
                    out.w -= 1;
                }
            }
            b".." if rooted => {}
            _ => {
                if out.w != usize::from(rooted) {
                    out.append(&[sep::<WIN>()]);
                }
                out.append(part);
                if part == b".." {
                    dotdot = out.w;
                }
            }
        }
    }
    if out.w == 0 {
        out.append(b".");
    }
    let mut done = out.buf.as_ref().map_or(p, |b| b)[..out.w].to_vec();
    // 상대 경로가 드라이브나 뿌리 경로로 바뀌지 않게 한다. Go 는 원문과 갈라진 때에만, 버퍼에 남은 지난 글까지 본다
    if let (true, true, Some(buf)) = (WIN, vol.is_empty(), &out.buf) {
        if cut::<WIN>(buf).0.contains(&b':') {
            done.splice(..0, *br".\");
        } else if is_sep::<WIN>(buf[0]) && buf[1..].starts_with(b"??") {
            done.splice(..0, *br"\.");
        }
    }
    from_slash::<WIN>([vol, &done].concat())
}

/// 원문과 같은 동안에는 버퍼를 만들지 않는 글(Go 의 `lazybuf`).
struct LazyBuf<'a> {
    path: &'a [u8],
    buf: Option<Vec<u8>>,
    w: usize,
}

impl LazyBuf<'_> {
    fn at(&self, i: usize) -> u8 {
        self.buf.as_deref().unwrap_or(self.path)[i]
    }

    fn append(&mut self, s: &[u8]) {
        for &c in s {
            if self.buf.is_none() && self.path.get(self.w) != Some(&c) {
                let mut b = vec![0; self.path.len()];
                b[..self.w].copy_from_slice(&self.path[..self.w]);
                self.buf = Some(b);
            }
            if let Some(b) = &mut self.buf {
                b[self.w] = c;
            }
            self.w += 1;
        }
    }
}

/// 마지막 조각의 확장자(점 포함). 없으면 빈 글.
pub fn ext<const WIN: bool>(p: &[u8]) -> &[u8] {
    match p.iter().rposition(|&c| c == b'.' || is_sep::<WIN>(c)) {
        Some(i) if p[i] == b'.' => &p[i..],
        _ => b"",
    }
}

pub fn base<const WIN: bool>(p: &[u8]) -> &[u8] {
    if p.is_empty() {
        return b".";
    }
    let p = &p[..p.iter().rposition(|&c| !is_sep::<WIN>(c)).map_or(0, |i| i + 1)];
    let p = &p[volume_len::<WIN>(p)..];
    match p.rsplit(|&c| is_sep::<WIN>(c)).next() {
        Some(b"") | None if WIN => br"\",
        Some(b"") | None => b"/",
        Some(last) => last,
    }
}

pub fn dir<const WIN: bool>(p: &[u8]) -> Vec<u8> {
    let (vol, rest) = p.split_at(volume_len::<WIN>(p));
    let n = rest.iter().rposition(|&c| is_sep::<WIN>(c)).map_or(0, |i| i + 1);
    let dir = clean::<WIN>(&rest[..n]);
    let vol = from_slash::<WIN>(vol.to_vec());
    if dir == b"." && vol.len() > 2 {
        return vol;
    }
    [vol, dir].concat()
}

/// `filepath.Join(a, b)`. 빈 조각은 뺀다.
pub fn join<const WIN: bool>(a: &[u8], b: &[u8]) -> Vec<u8> {
    match (a, b) {
        (b"", b"") => Vec::new(),
        (b"", one) => clean::<WIN>(one),
        // Windows 에서는 뒤 조각이 비어도 구분자를 붙인다(`\\서버\공유` 가 `\\서버\공유\` 로 된다)
        (one, b"") if !WIN => clean::<WIN>(one),
        // 구분자로 끝나면 뒤 조각의 앞 구분자를 뗀다 — UNC 경로(`\\…`)나 `\??\` 가 생기지 않게 한다
        (a, b) if WIN && a.last().is_some_and(|&c| is_sep::<WIN>(c)) => {
            let b = &b[b.iter().position(|&c| !is_sep::<WIN>(c)).unwrap_or(b.len())..];
            let device = a.len() == 1 && b.starts_with(b"??") && b.get(2).is_none_or(|&c| is_sep::<WIN>(c));
            clean::<WIN>(&[a, if device { br".\" } else { b"" }, b].concat())
        }
        // `C:` 뒤에는 구분자를 넣지 않는다(그 드라이브의 지금 폴더)
        (a, b) if WIN && a.last() == Some(&b':') => clean::<WIN>(&[a, b].concat()),
        (a, b) => clean::<WIN>(&[a, &[sep::<WIN>()], b].concat()),
    }
}

/// `filepath.Rel`. 만들지 못하면 `None`.
pub fn rel<const WIN: bool>(base_path: &[u8], target: &[u8]) -> Option<Vec<u8>> {
    let same = |a: &[u8], b: &[u8]| {
        use mdoc::gotext::to_string;
        if WIN { diagram::unicode::equal_fold(&to_string(a), &to_string(b)) } else { a == b }
    };
    let (base_vol, target_vol) = (volume_len::<WIN>(base_path), volume_len::<WIN>(target));
    let (base, target_clean) = (clean::<WIN>(base_path), clean::<WIN>(target));
    if same(&target_clean, &base) {
        return Some(b".".to_vec());
    }
    let mut from = &base[base_vol.min(base.len())..];
    let to = &target_clean[target_vol.min(target_clean.len())..];
    if from == b"." {
        from = b"";
    } else if from.is_empty() && base_vol > 2 {
        from = br"\";
    }
    let s = sep::<WIN>();
    let vol = |p: &[u8], n: usize| from_slash::<WIN>(p[..n].to_vec());
    if from.starts_with(&[s]) != to.starts_with(&[s]) || !same(&vol(base_path, base_vol), &vol(target, target_vol)) {
        return None;
    }
    let end = |p: &[u8], at: usize| p[at..].iter().position(|&c| c == s).map_or(p.len(), |i| at + i);
    let (mut b0, mut t0) = (0, 0);
    let (mut bi, mut ti);
    loop {
        (bi, ti) = (end(from, b0), end(to, t0));
        // 같은 경로는 위에서 끝났으므로 둘이 함께 다하는 일은 없다 — 있어도 돌지 않게 멈춘다
        if !same(&to[t0..ti], &from[b0..bi]) || (bi, ti) == (from.len(), to.len()) {
            break;
        }
        (b0, t0) = ((bi + 1).min(from.len()), (ti + 1).min(to.len()));
    }
    if &from[b0..bi] == b".." {
        return None;
    }
    if b0 == from.len() {
        return Some(to[t0..].to_vec());
    }
    let ups = 1 + from[b0..].iter().filter(|&&c| c == s).count();
    let mut out = vec![&b".."[..]; ups].join(&s);
    if t0 != to.len() {
        out.push(s);
        out.extend_from_slice(&to[t0..]);
    }
    Some(clean::<WIN>(&out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(b: impl AsRef<[u8]>) -> String {
        String::from_utf8(b.as_ref().to_vec()).unwrap()
    }

    /// 기대값은 Go 의 `path/filepath/path_test.go` 에 있는 것이다.
    #[test]
    fn unix_paths() {
        for (p, want) in [
            ("", "."),
            ("abc/def", "abc/def"),
            ("../../abc", "../../abc"),
            ("/", "/"),
            ("abc//def//ghi", "abc/def/ghi"),
            ("abc/./../def", "def"),
            ("abc/def/../../..", ".."),
            ("/abc/def/../../..", "/"),
            ("abc/../../././../def", "../../def"),
        ] {
            assert_eq!(text(clean::<false>(p.as_bytes())), want, "{p}");
        }
        for (p, want_dir, want_base) in
            [("", ".", "."), (".", ".", "."), ("/foo", "/", "foo"), ("x/", "x", "x"), ("a/b.x", "a", "b.x"), ("////", "/", "/")]
        {
            assert_eq!(text(dir::<false>(p.as_bytes())), want_dir, "{p}");
            assert_eq!(text(base::<false>(p.as_bytes())), want_base, "{p}");
        }
        for (p, want) in [("path.go", ".go"), ("a.dir/b", ""), ("a.dir/", ""), ("a.b.c", ".c"), ("", "")] {
            assert_eq!(text(ext::<false>(p.as_bytes())), want, "{p}");
        }
        for (b, t, want) in [
            ("a/b", "a/b", Some(".")),
            ("a/b/.", "a/b", Some(".")),
            ("ab/cd", "ab/cde", Some("../cde")),
            ("ab/cd", "ab/c", Some("../c")),
            ("a/b", "a/b/c/d", Some("c/d")),
            ("a/b/c", "a/c/d", Some("../../c/d")),
            ("a/b/c/d", "a/b", Some("../..")),
            ("../../a/b", "../../a/b/c/d", Some("c/d")),
            (".", "a/b", Some("a/b")),
            ("a/b", ".", Some("../..")),
            ("/", "/a", Some("a")),
            ("/a/b", "/", Some("../..")),
            ("/ab/cd", "/ab", Some("..")),
            ("..", ".", None),
            ("..", "a", None),
            ("../..", "..", None),
            ("a", "/a", None),
            ("/a", "a", None),
        ] {
            assert_eq!(rel::<false>(b.as_bytes(), t.as_bytes()).map(text).as_deref(), want, "{b} {t}");
        }
    }

    /// 기대값은 Go 의 Windows 구현을 따로 돌려 낸 것이다.
    #[test]
    fn windows_joins() {
        for (a, b, want) in [
            (r"\", r"??\a", r"\.\??\a"),
            (r"C:\", r"\a", r"C:\a"),
            (r"C:", r"a", r"C:a"),
            (r"C:", r"\a", r"C:\a"),
            (r"\\host\share", "", r"\\host\share\"),
            (r"a\", r"\\b", r"a\b"),
            ("", "a", "a"),
        ] {
            assert_eq!(text(join::<true>(a.as_bytes(), b.as_bytes())), want, "{a} {b}");
        }
        // 버퍼에 남은 `ab:` 때문에 `.\` 가 붙는다
        assert_eq!(text(clean::<true>(b"x/../ab:/../c")), r".\c");
        assert_eq!(text(dir::<true>(b"//host/share")), r"\\host\share");
        assert_eq!(rel::<true>(br"C:\K\s", r"c:\K\ſ\a".as_bytes()).map(text).as_deref(), Some("a"));
        assert_eq!(rel::<true>(b"//host/share", br"\\host\share\a").map(text).as_deref(), Some("a"));
    }

    #[test]
    fn windows_paths() {
        for (p, want) in [
            (r"c:", r"c:."),
            (r"c:\", r"c:\"),
            (r"c:abc\..\..\.\.\..\def", r"c:..\..\def"),
            (r"c:\abc\def\..\..", r"c:\"),
            (r"c:/abc/def", r"c:\abc\def"),
            (r"//host/share/foo/../baz", r"\\host\share\baz"),
            (r"\\a\b\..\c", r"\\a\b\c"),
            (r".\c:", r".\c:"),
            (r"a/../c:/a", r".\c:\a"),
            (r"\a\..\??\a", r"\.\??\a"),
        ] {
            assert_eq!(text(clean::<true>(p.as_bytes())), want, "{p}");
        }
        for (p, want) in [(r"c:\", r"\"), (r"c:.", "."), (r"c:\a\b", "b"), (r"c:a\b", "b"), (r"\\host\share\a", "a")] {
            assert_eq!(text(base::<true>(p.as_bytes())), want, "{p}");
        }
        for (p, want) in [(r"c:\", r"c:\"), (r"c:\a\b", r"c:\a"), (r"c:a\b", r"c:a"), (r"\\host\share", r"\\host\share")] {
            assert_eq!(text(dir::<true>(p.as_bytes())), want, "{p}");
        }
        for (b, t, want) in [
            (r"C:a\b\c", r"C:a/b/d", Some(r"..\d")),
            (r"C:\", r"D:\", None),
            (r"C:\Projects", r"c:\projects\src", Some("src")),
            (r"C:\Projects\a\..", r"c:\projects", Some(".")),
            (r"\\host\share", r"\\host\share\file.txt", Some("file.txt")),
        ] {
            assert_eq!(rel::<true>(b.as_bytes(), t.as_bytes()).map(text).as_deref(), want, "{b} {t}");
        }
    }
}
