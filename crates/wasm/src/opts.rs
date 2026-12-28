//! 옵션의 JSON 글을 읽는다. Go 의 `json.Decoder`(`DisallowUnknownFields`)와 받는 것·오류 문구가 같다.
//!
//! - 모르는 칸은 오류다. 칸 이름은 대소문자를 가리지 않는다.
//! - 같은 칸이 거듭되면 뒤가 이긴다. `folderMeta` 는 Go 의 슬라이스처럼 앞에서부터 자리마다 덮고, 적지 않은 칸에는 앞의 값이 남는다.
//! - 형이 틀린 값과 모르는 칸은 처음 것만 오류로 내고, 문법 오류가 먼저다.
//! - `null` 은 글·참거짓·묶음을 그대로 둔다.

use diagram::unicode::{equal_fold, go_quote};
use gostd::json::{Kind, Raw, scan};
use mdoc::FolderMeta;

#[derive(Default)]
pub struct RenderOpts {
    pub theme: String,
    pub allow_remote_images: bool,
    pub drop_notes: bool,
    pub folder_meta: Option<Vec<FolderMeta>>,
}

#[derive(Default)]
pub struct CssOpts {
    /// `@scope` 를 모르는 엔진(옛 WebKit): 내장 테마를 가두지 않고 낸다
    pub unscoped: bool,
}

/// 칸 하나를 푸는 법.
type Field<T> = fn(&mut Reader, &mut T, Raw);

/// JSON 객체를 받는 묶음.
pub trait Object: Default + 'static {
    /// Go 판의 형 이름(오류 문구에 나온다).
    const NAME: &str;
    const FIELDS: &[(&str, Field<Self>)];
}

impl Object for RenderOpts {
    const NAME: &str = "renderOpts";
    const FIELDS: &[(&str, Field<Self>)] = &[
        ("theme", |r, o, v| r.string(v, &mut o.theme)),
        ("allowRemoteImages", |r, o, v| r.bool(v, &mut o.allow_remote_images)),
        ("dropNotes", |r, o, v| r.bool(v, &mut o.drop_notes)),
        ("folderMeta", |r, o, v| r.list(v, &mut o.folder_meta)),
    ];
}

impl Object for FolderMeta {
    const NAME: &str = "folderMetaOpt";
    const FIELDS: &[(&str, Field<Self>)] = &[
        ("rel", |r, f, v| r.string(v, &mut f.rel)),
        ("yaml", |r, f, v| {
            let mut yaml = String::new();
            r.string(v, &mut yaml);
            if v.kind() == Kind::String {
                f.yaml = yaml.into_bytes();
            }
        }),
        ("err", |r, f, v| r.string(v, &mut f.err)),
    ];
}

impl Object for CssOpts {
    const NAME: &str = "cssOpts";
    const FIELDS: &[(&str, Field<Self>)] = &[("unscoped", |r, o, v| r.bool(v, &mut o.unscoped))];
}

/// 옵션 글을 읽는다. 없으면 기본값이다.
pub fn read<T: Object>(opts: Option<&str>) -> Result<T, String> {
    let mut to = T::default();
    let Some(opts) = opts else { return Ok(to) };
    let raw = scan(opts.as_bytes()).map_err(|e| format!("옵션을 읽지 못함: {e}"))?;
    let mut r = Reader { root: T::NAME, first: None, path: Vec::new() };
    r.object(raw, &mut to);
    if let Some(e) = r.first {
        return Err(format!("옵션을 읽지 못함: {e}"));
    }
    let blank = |c: char| matches!(c, ' ' | '\t' | '\r' | '\n');
    if !opts.trim_start_matches(blank)[raw.bytes().len()..].trim_start_matches(blank).is_empty() {
        return Err("옵션을 읽지 못함: JSON 값 뒤에 글자가 남음".to_owned());
    }
    Ok(to)
}

pub struct Reader {
    /// 맨 바깥 형의 이름
    root: &'static str,
    /// 처음 만난 뜻의 오류
    first: Option<String>,
    /// 지금 값까지의 칸 이름과 목록의 자리
    path: Vec<String>,
}

impl Reader {
    /// 형이 틀린 값.
    fn wrong(&mut self, got: Kind, want: &str) {
        let into = match self.path.last() {
            None => "Go value".to_owned(),
            // 마지막이 목록의 자리면 Go 는 `Go struct field ` 를 뺀다
            Some(last) if last.bytes().all(|c| c.is_ascii_digit()) => format!("{}.{}", self.root, self.path.join(".")),
            Some(_) => format!("Go struct field {}.{}", self.root, self.path.join(".")),
        };
        self.first.get_or_insert_with(|| format!("json: cannot unmarshal {} into {into} of type {want}", got.name()));
    }

    fn within(&mut self, name: String, f: impl FnOnce(&mut Self)) {
        self.path.push(name);
        f(self);
        self.path.pop();
    }

    fn string(&mut self, v: Raw, to: &mut String) {
        match (v.string(), v.kind()) {
            (Some(s), _) => *to = s,
            (None, Kind::Null) => {}
            (None, k) => self.wrong(k, "string"),
        }
    }

    fn bool(&mut self, v: Raw, to: &mut bool) {
        match v.kind() {
            Kind::Bool => *to = v.bytes() == b"true",
            Kind::Null => {}
            k => self.wrong(k, "bool"),
        }
    }

    fn list<T: Object>(&mut self, v: Raw, to: &mut Option<Vec<T>>) {
        match v.kind() {
            Kind::Null => *to = None,
            Kind::Array => {
                let all = v.elements();
                let cells = to.get_or_insert_default();
                cells.resize_with(all.len(), T::default);
                for (i, v) in all.into_iter().enumerate() {
                    self.within(i.to_string(), |r| r.object(v, &mut cells[i]));
                }
            }
            k => self.wrong(k, &format!("[]main.{}", T::NAME)),
        }
    }

    fn object<T: Object>(&mut self, v: Raw, to: &mut T) {
        match v.kind() {
            Kind::Null => {}
            Kind::Object => {
                for (key, v) in v.members() {
                    let known = |same: fn(&str, &str) -> bool| T::FIELDS.iter().find(|(name, _)| same(&key, name));
                    match known(|a, b| a == b).or_else(|| known(equal_fold)) {
                        Some((_, f)) => self.within(key, |r| f(r, to, v)),
                        None => _ = self.first.get_or_insert_with(|| format!("json: unknown field {}", go_quote(&key))),
                    }
                }
            }
            k => self.wrong(k, &format!("main.{}", T::NAME)),
        }
    }
}
