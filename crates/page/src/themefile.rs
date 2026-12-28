//! theme.json 풀기. Go 의 `json.Decoder`(`DisallowUnknownFields`)와 받는 것·오류 문구가 같다.
//!
//! - 칸 이름은 정확히 같은 것이 먼저이고, 없으면 대소문자를 가리지 않는다.
//! - 형이 틀린 값과 모르는 칸은 처음 것만 오류로 내고, 문법 오류가 먼저다(글 전체를 먼저 검사한다).
//! - `null` 은 글·참거짓을 그대로 두고, 목록·맵·선택 칸은 비운다. 같은 칸이 거듭되면 맵과 묶음은 합치고 목록은 앞에서부터 덮는다.

use std::collections::BTreeMap;

use diagram::unicode::{equal_fold, go_quote};
use gostd::json::{Kind, Raw, scan};
use mdoc::gotext::trim_space;
use mdoc::liststyle::normalize_list_style;

use crate::cat;

/// theme.json 이다. 키는 frontmatter 처럼 kebab-case.
#[derive(Debug, Default)]
pub struct ThemeFile {
    pub name: String,
    pub title: String,
    pub description: String,
    pub extends: String,
    pub aliases: List,
    /// 성격 묶음([`crate::THEME_GROUPS`] 의 name 하나). 물려받지 않는다
    pub group: String,
    pub tokens: BTreeMap<String, String>,
    /// 지원하는 엔진에서만 tokens 를 덮는 식이다(상대 색 `oklch(from var(--accent) …)`). 같은 이름의 정적 값이 tokens 에(또는 물려받은
    /// 테마에) 꼭 있어야 한다 — 옛 WebKit(macOS 12~14 의 Safari 17 이하)은 상대 색을 몰라 사용자 정의 속성이 계산 시점에 무효가 되고,
    /// CSS 의 "정적 값 다음 줄에 새 문법" 식 대체가 통하지 않는다.
    pub derived: BTreeMap<String, String>,
    pub margin: Option<Margin>,
    pub header: Option<SlotsFile>,
    pub footer: Option<SlotsFile>,
    /// "auto"(문서의 cover: true 를 따름) 또는 "never"(공문처럼 표지를 쓰지 않고 제목 블록).
    pub cover: String,
    /// 표지·제목 블록의 `<dl>` 에 보일 frontmatter 키다(순서대로). 값이 없는 키는 건너뛴다.
    pub meta: List,
    pub labels: BTreeMap<String, String>,
    pub logo: String,
    /// 문서에 없는 frontmatter 값을 테마가 채운다(회사 테마의 organization 등). 글자로만 쓰인다.
    pub defaults: BTreeMap<String, String>,
    /// h1 앞에서 새 쪽을 연다(문법이 아니라 테마 설정). true 면 쪽이 1/3 도 안 찼을 때는 나누지 않고(거의 빈 쪽이 생기지 않게), "always" 면
    /// 늘 나눈다(매뉴얼처럼 장이 늘 새 쪽에서 시작하는 문서).
    pub h1_break: Option<BreakSetting>,
    /// 목차 뒤에서 새 쪽을 연다.
    pub toc_break: Option<bool>,
    /// 문서가 list-style 을 적지 않았을 때의 목록 기호 사다리다(정규형). frontmatter 와 같은 값: "gaejosik"·"gongmun"·"plain" 또는
    /// ["gaejosik", "gongmun"].
    pub list_style: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BreakSetting {
    pub on: bool,
    pub always: bool,
}

#[derive(Debug, Default)]
pub struct Margin {
    pub top: String,
    pub right: String,
    pub bottom: String,
    pub left: String,
}

/// 머리글·바닥글의 왼쪽·가운데·오른쪽 자리다. `None` 과 빈 글을 가르는 것은 extends 에서 "적지 않음" 과 "비움" 을 가르기 위해서다.
#[derive(Debug, Default)]
pub struct SlotsFile(pub [Option<String>; 3]);

/// 글 목록. Go 의 슬라이스처럼, 줄었다 다시 는 자리에는 옛 값이 남는다(`null` 을 적은 자리가 그 값을 그대로 둔다).
#[derive(Debug, Default)]
pub struct List {
    cells: Vec<String>,
    len: Option<usize>,
}

impl List {
    /// 적지 않았거나 `null` 이면 `None` 이다.
    pub fn get(&self) -> Option<&[String]> {
        self.len.map(|n| &self.cells[..n])
    }

    pub fn iter(&self) -> impl Iterator<Item = &String> {
        self.get().into_iter().flatten()
    }
}

#[derive(Default)]
struct Decoder {
    /// 처음 만난 뜻의 오류
    first: Option<Vec<u8>>,
    /// 지금 값까지의 칸 이름들(JSON Pointer 로 이스케이프한 것)
    path: Vec<String>,
}

/// theme.json 의 내용을 푼다. 오류에는 받은 값이 그대로 들어갈 수 있다.
pub fn decode(b: &[u8]) -> Result<ThemeFile, Vec<u8>> {
    let raw = scan(b)?;
    let (mut d, mut tf) = (Decoder::default(), ThemeFile::default());
    d.object(raw, "page.themeFile", &mut tf, theme_field);
    d.first.map_or(Ok(tf), Err)
}

/// 칸 하나를 푸는 법.
type Field<T> = fn(&mut Decoder, &mut T, Raw);

fn theme_field(name: &str) -> Option<Field<ThemeFile>> {
    Some(match name {
        "name" => |d, t, v| d.string(v, &mut t.name),
        "title" => |d, t, v| d.string(v, &mut t.title),
        "description" => |d, t, v| d.string(v, &mut t.description),
        "extends" => |d, t, v| d.string(v, &mut t.extends),
        "aliases" => |d, t, v| d.list(v, &mut t.aliases),
        "group" => |d, t, v| d.string(v, &mut t.group),
        "tokens" => |d, t, v| d.map(v, &mut t.tokens),
        "derived" => |d, t, v| d.map(v, &mut t.derived),
        "margin" => |d, t, v| d.optional(v, &mut t.margin, |d, v, m| d.object(v, "page.marginFile", m, margin_field)),
        "header" => |d, t, v| d.optional(v, &mut t.header, |d, v, s| d.object(v, "page.slotsFile", s, slot_field)),
        "footer" => |d, t, v| d.optional(v, &mut t.footer, |d, v, s| d.object(v, "page.slotsFile", s, slot_field)),
        "cover" => |d, t, v| d.string(v, &mut t.cover),
        "meta" => |d, t, v| d.list(v, &mut t.meta),
        "labels" => |d, t, v| d.map(v, &mut t.labels),
        "logo" => |d, t, v| d.string(v, &mut t.logo),
        "defaults" => |d, t, v| d.map(v, &mut t.defaults),
        "h1-break" => |d, t, v| d.optional(v, &mut t.h1_break, |d, v, b| d.custom(break_setting(v.bytes()), b)),
        "toc-break" => |d, t, v| {
            d.optional(v, &mut t.toc_break, |d, v, b| match v.kind() {
                Kind::Bool => *b = v.bytes() == b"true",
                k => d.wrong(k, "bool"),
            })
        },
        "list-style" => |d, t, v| d.optional(v, &mut t.list_style, |d, v, s| d.custom(list_style_setting(v), s)),
        _ => return None,
    })
}

const THEME_FIELDS: [&str; 19] = [
    "name",
    "title",
    "description",
    "extends",
    "aliases",
    "group",
    "tokens",
    "derived",
    "margin",
    "header",
    "footer",
    "cover",
    "meta",
    "labels",
    "logo",
    "defaults",
    "h1-break",
    "toc-break",
    "list-style",
];

fn margin_field(name: &str) -> Option<Field<Margin>> {
    Some(match name {
        "top" => |d, m, v| d.string(v, &mut m.top),
        "right" => |d, m, v| d.string(v, &mut m.right),
        "bottom" => |d, m, v| d.string(v, &mut m.bottom),
        "left" => |d, m, v| d.string(v, &mut m.left),
        _ => return None,
    })
}

fn slot_field(name: &str) -> Option<Field<SlotsFile>> {
    Some(match name {
        "left" => |d, s, v| d.optional(v, &mut s.0[0], |d, v, s| d.string(v, s)),
        "center" => |d, s, v| d.optional(v, &mut s.0[1], |d, v, s| d.string(v, s)),
        "right" => |d, s, v| d.optional(v, &mut s.0[2], |d, v, s| d.string(v, s)),
        _ => return None,
    })
}

const SIDE_FIELDS: [&str; 5] = ["top", "right", "bottom", "left", "center"];

/// true·false·"always" 를 받는다.
fn break_setting(data: &[u8]) -> Result<BreakSetting, Vec<u8>> {
    match trim_space(data) {
        b"true" => Ok(BreakSetting { on: true, always: false }),
        b"false" => Ok(BreakSetting::default()),
        b"\"always\"" => Ok(BreakSetting { on: true, always: true }),
        _ => Err(cat!["h1-break 는 true·false·\"always\" (받은 값 ", data, ")"]),
    }
}

/// 글자 하나 또는 글자 목록을 받아 정규형으로 둔다.
fn list_style_setting(v: Raw) -> Result<&'static str, Vec<u8>> {
    let one = |v: Raw| if v.kind() == Kind::Null { Some(String::new()) } else { v.string() };
    let vals: Option<Vec<String>> = match v.kind() {
        Kind::String => Some(v.string().into_iter().collect()),
        Kind::Array => v.elements().into_iter().map(one).collect(),
        _ => None,
    };
    let Some(vals) = vals else {
        let want = r#"list-style 는 "gaejosik"·"gongmun"·"plain" 또는 ["gaejosik", "gongmun"] (받은 값 "#;
        return Err(cat![want, v.bytes(), ")"]);
    };
    let vals: Vec<&str> = vals.iter().map(String::as_str).collect();
    normalize_list_style(&vals).map_err(|e| cat!["list-style: ", e])
}

impl Decoder {
    fn fail(&mut self, e: Vec<u8>) {
        self.first.get_or_insert(e);
    }

    /// 형이 틀린 값.
    fn wrong(&mut self, got: Kind, want: &str) {
        let field = self.path.join(".");
        // 마지막 점 뒤가 모두 숫자면 Go 는 목록의 자리로 보고 `Go struct field ` 를 뺀다 — 이름 자체에 점이 있어도 그렇다
        let last = field.rsplit('.').next().unwrap_or_default();
        let into = if self.path.is_empty() {
            "Go value".to_owned()
        } else if !last.is_empty() && last.bytes().all(|c| c.is_ascii_digit()) {
            format!("themeFile.{field}")
        } else {
            format!("Go struct field themeFile.{field}")
        };
        self.fail(format!("json: cannot unmarshal {} into {into} of type {want}", got.name()).into_bytes());
    }

    fn within(&mut self, name: &str, f: impl FnOnce(&mut Self)) {
        self.path.push(name.replace('~', "~0").replace('/', "~1"));
        f(self);
        self.path.pop();
    }

    fn custom<T>(&mut self, got: Result<T, Vec<u8>>, to: &mut T) {
        match got {
            Ok(v) => *to = v,
            Err(e) => self.fail(e),
        }
    }

    fn string(&mut self, v: Raw, to: &mut String) {
        match (v.string(), v.kind()) {
            (Some(s), _) => *to = s,
            (None, Kind::Null) => {}
            (None, k) => self.wrong(k, "string"),
        }
    }

    fn optional<T: Default>(&mut self, v: Raw, to: &mut Option<T>, f: impl FnOnce(&mut Self, Raw, &mut T)) {
        if v.kind() == Kind::Null {
            *to = None;
        } else {
            f(self, v, to.get_or_insert_default());
        }
    }

    fn list(&mut self, v: Raw, to: &mut List) {
        match v.kind() {
            Kind::Null => *to = List::default(),
            Kind::Array => {
                let all = v.elements();
                if all.is_empty() {
                    to.cells.clear();
                }
                to.cells.resize(to.cells.len().max(all.len()), String::new());
                to.len = Some(all.len());
                for (i, v) in all.into_iter().enumerate() {
                    self.within(&i.to_string(), |d| d.string(v, &mut to.cells[i]));
                }
            }
            k => self.wrong(k, "[]string"),
        }
    }

    fn map(&mut self, v: Raw, to: &mut BTreeMap<String, String>) {
        match v.kind() {
            Kind::Null => to.clear(),
            Kind::Object => {
                for (key, v) in v.members() {
                    let mut s = String::new();
                    self.within(&key, |d| d.string(v, &mut s));
                    to.insert(key, s);
                }
            }
            k => self.wrong(k, "map[string]string"),
        }
    }

    fn object<T>(&mut self, v: Raw, name: &str, to: &mut T, field: fn(&str) -> Option<Field<T>>) {
        match v.kind() {
            Kind::Null => {}
            Kind::Object => {
                for (key, v) in v.members() {
                    let folded = || {
                        let mut all = THEME_FIELDS.iter().chain(&SIDE_FIELDS).filter(|f| equal_fold(&key, f));
                        all.find_map(|f| field(f))
                    };
                    match field(&key).or_else(folded) {
                        Some(f) => self.within(&key, |d| f(d, to, v)),
                        None => self.fail(format!("json: unknown field {}", go_quote(&key)).into_bytes()),
                    }
                }
            }
            k => self.wrong(k, name),
        }
    }
}
