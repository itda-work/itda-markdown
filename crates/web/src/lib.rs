//! 쪽 모델 자원(Go 판 `web` 을 옮긴 것) — 문서 기본 모양(base.css)·쪽 나눔(pager.js)·슬라이드(slides.js)·보기 전용 공유 화면(share.*)·
//! 글꼴(fonts/), 슬라이드 발표 화면(present.*)과 판서(ink.js·inkshape.js), 화이트보드 표면(whiteboard.*·wbcore.js), 강의 MCP 섹션 묻기
//! 단추(ask.js), 코드 복사·줄 감싸기·크게 보기(codecopy.js·codelines.js·lightbox.js), 게시 강의 화면의 용어사전(glossary.*).
//!
//! 파일은 저장소의 `web/` 에 하나만 두고 Go 판과 함께 쓴다.

macro_rules! files {
    ($($path:literal),* $(,)?) => {
        /// 자원을 뿌리에 둔 파일들이다(경로, 내용). 경로는 `base.css`·`fonts/pretendard-regular.woff2` 꼴이고 바이트 순이다.
        pub static FILES: &[(&str, &[u8])] = &[$(($path, include_bytes!(concat!("../../../web/", $path)))),*];
    };
}

files![
    "LICENSE-Lucide.txt",
    "LICENSE-ask-icons.txt",
    "ask.js",
    "base.css",
    "codecopy.js",
    "codelines.js",
    "fonts/OFL-Pretendard.txt",
    "fonts/README.md",
    "fonts/pretendard-bold.woff2",
    "fonts/pretendard-regular.woff2",
    "fonts/pretendard-semibold.woff2",
    "glossary.css",
    "glossary.js",
    "incr.js",
    "ink.js",
    "inkshape.js",
    "lightbox.js",
    "pager.js",
    "present.css",
    "present.js",
    "share.css",
    "share.html",
    "share.js",
    "slides.js",
    "wbcore.js",
    "whiteboard.css",
    "whiteboard.js",
];

/// base.css 하나다. [`FILES`] 를 쓰지 않는 쪽(page 의 예약 글꼴 모으기)이 글꼴 묶음까지 바이너리에 끌어오지 않게 따로 둔다.
pub static BASE_CSS: &[u8] = include_bytes!("../../../web/base.css");

/// 파일 하나의 내용이다.
pub fn file(path: &str) -> Option<&'static [u8]> {
    FILES.binary_search_by(|(p, _)| (*p).cmp(path)).ok().map(|i| FILES[i].1)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// 넣은 목록이 Go 판의 `//go:embed` 줄과 같다 — 한쪽만 고치면 실패한다. Go 처럼 폴더 이름은 그 안의 파일 모두다.
    #[test]
    fn same_files_as_go() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
        let go = std::fs::read_to_string(dir.join("web.go")).unwrap();
        let line = go.lines().find_map(|l| l.strip_prefix("//go:embed ")).expect("//go:embed");
        let mut want = Vec::new();
        for name in line.split_whitespace() {
            if dir.join(name).is_dir() {
                for e in std::fs::read_dir(dir.join(name)).unwrap() {
                    let file = e.unwrap().file_name().into_string().unwrap();
                    // embed 는 폴더 안의 숨은 파일을 넣지 않는다
                    if !file.starts_with(['.', '_']) {
                        want.push(format!("{name}/{file}"));
                    }
                }
            } else {
                want.push(name.to_owned());
            }
        }
        want.sort();
        assert_eq!(FILES.iter().map(|(p, _)| *p).collect::<Vec<_>>(), want);
        assert_eq!(file("base.css"), Some(BASE_CSS));
        assert_eq!(file("none"), None);
    }
}
