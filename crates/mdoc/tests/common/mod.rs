//! 머리말 시험이 함께 쓰는 것. Go 시험의 `render` 자리다 — 머리말 풀이만 불러 본문의 바이트까지 본다.
#![allow(dead_code)] // 시험 파일마다 쓰는 것이 다르다

use mdoc::meta::parse_frontmatter;
use mdoc::{FolderMeta, Meta, MetaField, Warning};

pub struct Rendered {
    pub meta: Meta,
    pub body: Vec<u8>,
    /// 렌더처럼 줄로 안정 정렬한 것.
    pub warnings: Vec<Warning>,
    pub folder: Vec<String>,
}

pub fn fm(rel: &str, yaml: &str) -> FolderMeta {
    FolderMeta { rel: rel.to_owned(), yaml: yaml.into(), err: String::new() }
}

pub fn render_fm(src: &str, folder: &[FolderMeta]) -> Rendered {
    let (meta, body, mut warnings, folder) = parse_frontmatter(src.as_bytes(), folder);
    warnings.sort_by_key(|w| w.line);
    Rendered { meta, body: body.into_owned(), warnings, folder }
}

pub fn render(src: &str) -> Rendered {
    render_fm(src, &[])
}

/// 머리말 `text` 를 둔 문서.
pub fn front(text: &str) -> Rendered {
    render(&format!("---\n{text}\n---\n\n# a\n"))
}

/// 경고의 문구.
pub fn msg(w: &Warning) -> &str {
    std::str::from_utf8(&w.message).expect("UTF-8")
}

impl Rendered {
    /// `i` 번째 경고의 문구.
    pub fn msg(&self, i: usize) -> &str {
        msg(&self.warnings[i])
    }

    pub fn codes(&self) -> Vec<&'static str> {
        self.warnings.iter().map(|w| w.code).collect()
    }

    pub fn font_scale(&self) -> f64 {
        self.meta.slides.as_ref().expect("slides 가 없음").font_scale
    }

    pub fn ratio(&self) -> &str {
        &self.meta.slides.as_ref().expect("slides 가 없음").ratio
    }

    pub fn line_numbers(&self) -> Option<bool> {
        self.meta.code.as_ref().expect("code 가 없음").line_numbers
    }

    pub fn field(&self, key: &str) -> &MetaField {
        self.meta.field(key).unwrap_or_else(|| panic!("{key} 가 없음: {:?}", self.meta.extra))
    }
}
