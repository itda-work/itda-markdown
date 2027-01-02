//! 그림 여백 margin·padding.
//!
//! 그림 단위는 이미지 속성 margin·padding 과 그 변 키(-x·-y·-top·-right·-bottom·-left), 문서 단위는 frontmatter
//! image-margin·image-padding(CSS 축약 1~4값)이다. 값은 6장 길이 꼴(`css_length`)에서 % 를 뺀 것 — CSS 의 세로 % 가 너비 기준이라
//! 뜻이 어긋난다. 음수는 길이 꼴이 받지 않는다. 우선순위는 그림의 한 변 > 그림의 -x·-y > 그림의 축약 > 문서 값(변 단위로 합친다),
//! 정하지 않은 변은 테마 여백 그대로다(base.css 의 var() 기본값).
//!
//! 출력(render.rs): 단독 그림(figure — YouTube 그림 블록 포함)은 `<figure data-fig-box="--fig-mt:…">` 에, 링크 단 그림 한 줄은
//! `<p class="img-link img-box" data-fig-box="--fig-mt:…">` 에(`image_boxes` 가 문단 속성으로 단다), 가로 배치(p.fit-row)의 그림은
//! `<img data-fig-box="--fig-mt:…">` 에 정한 변만 CSS 변수로 단다(m·p + t·r·b·l). padding 을 정한 그림의 img 에는 class img-pad 를 더한다 —
//! base.css 가 그 img 의 padding 을 변수로 두고 종이색(--paper)을 깔며 box-sizing: border-box 로 둔다(테두리는 padding 바깥).

use goldmark::ast::{NodeId, NodeKind, Tree, Walk, WalkStatus};

use crate::attrs::{Attrs, css_length};
use crate::gotext::{fields, quote, trim_space};
use crate::mdoc::WARN_BAD_ATTRIBUTE;
use crate::nodes::FIGURE;
use crate::slidescale::clip_value;
use crate::state::State;
use crate::transform::{ImageInfo, in_image, sole_child};

/// 위·오른쪽·아래·왼쪽 차례의 CSS 길이다. 빈 글은 정하지 않은 변이다.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BoxSides(pub [String; 4]);

impl BoxSides {
    pub fn set(&self) -> bool {
        self.0.iter().any(|v| !v.is_empty())
    }

    /// 이 값 위에 top 의 정한 변을 덮어 쓴 값이다.
    pub fn over(&self, top: &BoxSides) -> BoxSides {
        BoxSides(std::array::from_fn(|i| if top.0[i].is_empty() { self.0[i].clone() } else { top.0[i].clone() }))
    }
}

/// 여백 값 하나를 CSS 길이로 바꾼다 — 6장 길이 꼴에서 % 를 뺀 것(단위 없는 숫자는 px).
fn box_length(v: &[u8]) -> Option<String> {
    if trim_space(v).ends_with(b"%") { None } else { css_length(v) }
}

fn box_lengths(v: &[u8]) -> Option<Vec<String>> {
    let f = fields(v);
    if f.is_empty() || f.len() > 4 {
        return None;
    }
    f.into_iter().map(box_length).collect()
}

/// CSS 축약 1~4값(공백으로 가름)을 네 변으로 편다 — 차례와 빠진 변 채우기는 CSS 와 같다.
pub(crate) fn parse_box_shorthand(v: &[u8]) -> Option<BoxSides> {
    let vals = box_lengths(v)?;
    let at = match vals.len() {
        1 => [0, 0, 0, 0],
        2 => [0, 1, 0, 1],
        3 => [0, 1, 2, 1],
        _ => [0, 1, 2, 3],
    };
    Some(BoxSides(at.map(|i| vals[i].clone())))
}

/// frontmatter image-margin·image-padding 이 틀렸을 때 경고에 적는 바라는 꼴이다.
pub const IMAGE_BOX_WANT: &str = "길이 1~4개(숫자 + mm·cm·in·pt·pc·px·em·rem·ch, 단위 없으면 px — % ·음수 제외, 공백으로 가름)";

/// 축약 글자를 값마다 CSS 길이로 고쳐 공백 하나로 이은 것이다(`Meta::image_margin`·`image_padding`).
pub fn norm_box_shorthand(v: &[u8]) -> Option<String> {
    Some(box_lengths(v)?.join(" "))
}

/// 갈래 이름 뒤에 붙는 변 키다 — 빈 글은 축약.
const BOX_KEY_SUFFIXES: [&str; 7] = ["", "-x", "-y", "-top", "-right", "-bottom", "-left"];

/// key 가 그림 여백 속성 키인지다.
pub(crate) fn is_box_key(key: &str) -> bool {
    ["margin", "padding"].iter().any(|p| key.strip_prefix(p).is_some_and(|s| BOX_KEY_SUFFIXES.contains(&s)))
}

/// 그림 여백이 놓이는 자리.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BoxAt {
    /// 단독 그림 — figure 에 변수를 단다
    Figure,
    /// 가로 배치 그림 — img 에 변수를 단다
    Row,
    /// 링크 단 그림 한 줄(p.img-link) — 그 문단에 변수와 class img-box 를 단다
    Link(NodeId),
}

impl State {
    /// 이미지 속성의 prop(margin·padding) 키들을 읽어 네 변으로 합친다. 같은 키가 둘 이상이면 앞의 것만 본다(scale= 과 같다).
    /// 값이 틀리면(% ·음수·틀린 꼴) 경고하고 그 키만 버린다. 우선순위는 적은 차례와 무관하게 한 변 > -x·-y > 축약이다.
    pub(crate) fn image_box_attrs(&mut self, line: usize, a: &Attrs, prop: &str) -> BoxSides {
        let mut seen: Vec<&str> = Vec::new();
        let [mut short, mut axis, mut side] = [const { BoxSides([const { String::new() }; 4]) }; 3];
        for (key, val) in &a.data {
            let Some(suffix) = key.strip_prefix(prop) else { continue };
            if !is_box_key(key) || seen.contains(&key.as_str()) {
                continue;
            }
            seen.push(key);
            let bad = |want: &str| format!("이미지 {key} {} 는 {want}가 아니라 버림", quote(&clip_value(val)));
            if suffix.is_empty() {
                match parse_box_shorthand(val) {
                    Some(b) => short = b,
                    None => {
                        let want = "길이 1~4개(숫자 + mm·cm·in·pt·pc·px·em·rem·ch, % ·음수 제외 — 여럿이면 따옴표)";
                        self.warn(line, WARN_BAD_ATTRIBUTE, bad(want));
                    }
                }
                continue;
            }
            let Some(css) = box_length(val) else {
                self.warn(line, WARN_BAD_ATTRIBUTE, bad("길이(숫자 + mm·cm·in·pt·pc·px·em·rem·ch, % ·음수 제외)"));
                continue;
            };
            match suffix {
                "-x" => (axis.0[1], axis.0[3]) = (css.clone(), css),
                "-y" => (axis.0[0], axis.0[2]) = (css.clone(), css),
                "-top" => side.0[0] = css,
                "-right" => side.0[1] = css,
                "-bottom" => side.0[2] = css,
                _ => side.0[3] = css,
            }
        }
        short.over(&axis).over(&side)
    }

    /// 그림마다 여백이 놓일 자리를 정하고 문서 값(frontmatter image-margin·image-padding)과 변 단위로 합친다.
    /// 그림 배치 판정(`slide_splits` — 패널·배경 후보가 제자리 .fit 으로 바뀐 뒤)과 가로 배치 판정(`fit_row`)·링크 단 그림 판정(`img_link`)
    /// 뒤에 부른다.
    ///   - 단독 그림(Figure 의 이미지 — YouTube 그림 블록 포함)·링크 단 그림 한 줄(p.img-link)·가로 배치(p.fit-row 의 그림, 그림 하나만
    ///     감싼 링크 포함)만 받는다. 글과 섞인 그림은 대상이 아니라 그림 속성을 경고하고 버린다. 문서 값은 그런 그림에 경고 없이 닿지 않는다.
    ///   - 분할·배경 그림(.left·.right·.full)도 문서 보기(A4·이어보기)에서는 보통 그림이라 받는다. 슬라이드의 패널·배경 자리를 가진
    ///     그림(slot)은 화면이 그 블록을 .page-body 밖(.slide-panel·.slide-bg)으로 옮겨 base.css 의 여백 규칙이 닿지 않는다 — 슬라이드
    ///     문서(frontmatter slides:)에서 그림 속성으로 여백을 적었으면 슬라이드에서는 쓰지 않는다고 경고한다(출력은 그대로 둔다).
    pub(crate) fn image_boxes(&mut self, tree: &mut Tree, doc: NodeId) {
        let doc_m = parse_box_shorthand(self.meta.image_margin.as_bytes()).unwrap_or_default();
        let doc_p = parse_box_shorthand(self.meta.image_padding.as_bytes()).unwrap_or_default();
        let slides = self.meta.slides.is_some();
        let mut w = Walk::new(doc);
        let mut status = WalkStatus::Continue;
        while let Some((n, entering)) = w.next(tree, status) {
            status = WalkStatus::Continue;
            if !entering || tree.kind(n) != NodeKind::IMAGE {
                continue;
            }
            status = WalkStatus::SkipChildren;
            let at = self.box_place(tree, n);
            let line = self.lines.line(tree.pos(n));
            if in_image(tree, n) {
                continue;
            }
            let Some(info) = self.images.get_mut(&n) else { continue };
            let own = info.margin.set() || info.padding.set();
            let slot = info.slot;
            match at {
                None => (info.margin, info.padding) = Default::default(),
                Some(at) => {
                    (info.margin, info.padding) = (doc_m.over(&info.margin), doc_p.over(&info.padding));
                    if info.margin.set() || info.padding.set() {
                        info.box_at = Some(at);
                        if let BoxAt::Link(p) = at {
                            // 링크 단 그림 한 줄: 문단이 그림의 상자다. class img-box 는 base.css 가 문단 여백을 변수로 바꾸는 표지(키 없는 img-link 는 지금 그대로)
                            tree[p].set_attribute(&b"class"[..], "img-link img-box");
                            tree[p].set_attribute(&b"data-fig-box"[..], info.box_vars());
                        }
                    }
                }
            }
            if at.is_none() && own {
                self.warn(
                    line,
                    WARN_BAD_ATTRIBUTE,
                    "그림 margin·padding 은 그림 하나뿐인 줄(단독 그림·링크 단 그림)과 가로 배치 그림에만 — 글과 섞인 그림이라 버림",
                );
            } else if slot && own && slides {
                self.warn(
                    line,
                    WARN_BAD_ATTRIBUTE,
                    "슬라이드의 분할 패널·배경 자리(.left·.right·.full)에서는 margin·padding 을 쓰지 않음 — 문서 보기에서만 씀",
                );
            }
        }
    }

    /// 그림 여백이 놓일 자리다.
    fn box_place(&self, tree: &Tree, img: NodeId) -> Option<BoxAt> {
        let mut par = tree.parent(img)?;
        if tree.kind(par) == FIGURE.kind() {
            return Some(BoxAt::Figure);
        }
        if tree.kind(par) == NodeKind::LINK && sole_child(tree, par, &self.src) == Some(img) {
            par = tree.parent(par)?;
        }
        if tree.kind(par) != NodeKind::PARAGRAPH {
            return None;
        }
        match tree[par].attribute(b"class")?.as_bytes()? {
            b"fit-row" => Some(BoxAt::Row),
            b"img-link" => Some(BoxAt::Link(par)),
            _ => None,
        }
    }
}

impl ImageInfo {
    /// 정한 변만 CSS 변수로 적은 data-fig-box 값이다. 화면(pager.js)이 CSSOM 으로 건다(--fig-mt·--fig-mr·--fig-mb·--fig-ml·--fig-pt·…). 값은 `box_length` 를 통과한 숫자+단위뿐이다.
    pub(crate) fn box_vars(&self) -> String {
        let vars = |b: &BoxSides, c: char| -> Vec<String> {
            let set = b.0.iter().zip(['t', 'r', 'b', 'l']).filter(|(v, _)| !v.is_empty());
            set.map(|(v, side)| format!("--fig-{c}{side}:{v}")).collect()
        };
        [vars(&self.margin, 'm'), vars(&self.padding, 'p')].concat().join(";")
    }
}

/// 그림(Figure)의 이미지다 — 캡션을 뺀 자식 가운데 첫 이미지.
pub(crate) fn figure_image(tree: &Tree, f: NodeId) -> Option<NodeId> {
    tree.children(f).find(|&c| tree.kind(c) == NodeKind::IMAGE)
}
