//! 내장 테마 묶음(Go 판 `themes` 를 옮긴 것). 파일은 저장소의 `themes/` 에 하나만 두고 Go 판과 함께 쓴다.

macro_rules! themes {
    ($($name:literal),* ; $($asset:literal),*) => {
        /// 내장 테마 폴더를 뿌리에 둔 파일들이다(경로, 내용). 경로는 `classic/theme.json` 꼴이다.
        ///
        /// 브라우저(wasm) 판은 테마의 theme.json·theme.css 만 담는다. 웹 뷰어는 테마 CSS 를 blob: 문서로 걸어 `/_theme/…` 글꼴 주소가 풀리지
        /// 않으므로 넣어도 쓰지 못한다. 글꼴의 자리([`FONT_SLOTS`])는 0 바이트로 둔다 — page 는 `url(assets/…)` 가 가리키는 파일이 없으면 테마를
        /// 쓸 수 없다고 보므로, 자리를 두어 테마 CSS 를 네이티브와 같은 바이트로 유지한다. 그래서 그 판에서 editorial·hyrule 의 지문은 네이티브와
        /// 다르다.
        pub static FILES: &[(&str, &[u8])] = &[
            $(
                (concat!($name, "/theme.css"), include_bytes!(concat!("../../../themes/", $name, "/theme.css"))),
                (concat!($name, "/theme.json"), include_bytes!(concat!("../../../themes/", $name, "/theme.json"))),
            )*
            $(
                #[cfg(not(target_family = "wasm"))]
                ($asset, include_bytes!(concat!("../../../themes/", $asset))),
            )*
            #[cfg(target_family = "wasm")]
            (FONT_SLOTS[0], b""),
            #[cfg(target_family = "wasm")]
            (FONT_SLOTS[1], b""),
        ];
    };
}

themes![
    "bold", "classic", "compact", "contrast", "editorial", "graphite", "hyrule", "mono", "night", "slate", "spine", "swiss", "verdant";
    "editorial/assets/OFL-NotoSerifKR.md",
    "editorial/assets/README.md",
    "editorial/assets/noto-serif-kr-bold.woff2",
    "hyrule/assets/OFL-NotoSerifKR.md",
    "hyrule/assets/README.md",
    "hyrule/assets/noto-serif-kr-bold.woff2"
];

/// 내장 테마 theme.css 의 `@font-face` 가 가리키는 자리다.
pub const FONT_SLOTS: [&str; 2] = ["editorial/assets/noto-serif-kr-bold.woff2", "hyrule/assets/noto-serif-kr-bold.woff2"];

#[cfg(test)]
mod tests {
    use std::path::Path;

    use regex::Regex;

    use super::*;

    fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let e = e.unwrap();
            let name = e.file_name().into_string().unwrap();
            let rel = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if e.file_type().unwrap().is_dir() {
                walk(&e.path(), &rel, out);
            } else if !name.starts_with(['.', '_']) {
                out.push(rel);
            }
        }
    }

    /// 넣은 목록이 Go 판의 `//go:embed` 폴더 안 파일과 같다 — 테마·글꼴을 더하고 표를 잊으면 실패한다.
    #[test]
    fn same_files_as_go() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
        let go = std::fs::read_to_string(dir.join("themes.go")).unwrap();
        let line = go.lines().find_map(|l| l.strip_prefix("//go:embed ")).expect("//go:embed");
        let mut want = Vec::new();
        line.split_whitespace().for_each(|name| walk(&dir.join(name), name, &mut want));
        want.sort();
        let mut got: Vec<_> = FILES.iter().map(|(p, _)| *p).collect();
        got.sort();
        assert_eq!(got, want);
        let mut fonts: Vec<_> = got.into_iter().filter(|p| p.ends_with(".woff2")).collect();
        fonts.sort();
        assert_eq!(fonts, FONT_SLOTS, "wasm 판이 비워 둘 자리");
        // Go 의 js 판이 비워 두는 자리와도 같다
        let js = std::fs::read_to_string(dir.join("themes_js.go")).unwrap();
        let slots = FONT_SLOTS.map(|p| format!("{p:?}")).join(", ");
        assert!(js.contains(&format!("var fontSlots = []string{{{slots}}}")));
    }

    /// 내장 테마 woff2 의 머리 표식(flavor)이 TrueType 인지 본다. CFF(OTF 기반)는 macOS PDF 에서 글자층이 비어 검색·복사가 깨진다. 머리의 4~8
    /// 바이트가 원래 글꼴의 sfnt 판이다. 머리만 본다 — 압축 본문의 유효성은 묶지 않는다.
    #[test]
    fn woff2_is_truetype() {
        let fonts: Vec<_> = FILES.iter().filter(|(p, _)| p.to_ascii_lowercase().ends_with(".woff2")).collect();
        assert!(!fonts.is_empty());
        for (p, b) in fonts {
            assert_eq!(b.get(..4), Some(&b"wOF2"[..]), "{p}: woff2 가 아님");
            assert_eq!(b.get(4..8), Some(&[0, 1, 0, 0][..]), "{p}: TrueType 윤곽이어야 함");
        }
    }

    /// 내장 테마는 그림 테두리 규칙을 따로 두지 않는다 — base.css 한 규칙이 테마의 `--img-border`·`--img-radius` 로 모두 그린다. 선택자에 img
    /// 타입이 적힌 규칙만 본다(CSS 를 해석하지 않는 회귀 방지 시험).
    #[test]
    fn no_image_border_rule() {
        let rule = Regex::new(r"([^{}]*)\{([^{}]*)\}").unwrap();
        let comment = Regex::new(r"(?s)/\*.*?\*/").unwrap();
        let img = Regex::new(r"(^|[ \t\r\n\f,>+~(])img(?-u:\b)").unwrap();
        let border = Regex::new(r"(^|[; \t\r\n\f])(border|padding)(-[a-z-]+)?[ \t\r\n\f]*:").unwrap();
        let sheets: Vec<_> = FILES.iter().filter(|(p, _)| p.ends_with("/theme.css")).collect();
        assert!(!sheets.is_empty());
        for (p, b) in sheets {
            let css = comment.replace_all(std::str::from_utf8(b).unwrap(), "").into_owned();
            for m in rule.captures_iter(&css) {
                assert!(!(img.is_match(&m[1]) && border.is_match(&m[2])), "{p}: 그림 규칙이 테두리·여백을 직접 적음: {}", &m[0]);
            }
        }
    }
}
