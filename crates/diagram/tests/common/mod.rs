//! 시험이 함께 쓰는 것 — 난수, 그린 SVG 를 XML 로 읽기.
#![allow(dead_code)] // 시험 파일마다 쓰는 것이 다르다

use diagram::{Diagram, Error, text_w};
use roxmltree::{Document, Node};

pub type Render = fn(&[u8]) -> Result<Diagram, Error>;

/// 작은 난수(xorshift64*) — 씨가 같으면 늘 같다.
pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    pub fn pick<'a, T: ?Sized>(&mut self, of: &[&'a T]) -> &'a T {
        of[self.below(of.len())]
    }

    /// n 번에 한 번쯤 참.
    pub fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

/// `line` 번 줄에서 `part` 가 든 까닭으로 받지 않는지 본다.
pub fn rejects(render: Render, src: &str, line: usize, part: &str) {
    match render(src.as_bytes()) {
        Ok(_) => panic!("받음: {src:.200}"),
        Err(e) => assert!(e.line == line && e.msg.contains(part), "{line} 줄 「{part}」 를 기대, {e}\n{src:.200}"),
    }
}

pub fn draws(render: Render, src: &str) -> String {
    render(src.as_bytes()).unwrap_or_else(|e| panic!("{e}\n{src:.400}")).svg
}

/// [x0,x1]×[y0,y1].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area(pub f64, pub f64, pub f64, pub f64);

impl Area {
    /// tol 넘게 파고드는지(맞닿음은 겹침이 아니다).
    pub fn overlaps(self, b: Area, tol: f64) -> bool {
        self.0 < b.2 - tol && b.0 < self.2 - tol && self.1 < b.3 - tol && b.1 < self.3 - tol
    }

    pub fn contains(self, b: Area, tol: f64) -> bool {
        b.0 >= self.0 - tol && b.1 >= self.1 - tol && b.2 <= self.2 + tol && b.3 <= self.3 + tol
    }

    /// 점이 테두리에서 떨어진 거리(안이든 밖이든).
    pub fn border_dist(self, (x, y): (f64, f64)) -> f64 {
        if x >= self.0 && x <= self.2 && y >= self.1 && y <= self.3 {
            return (x - self.0).min(self.2 - x).min(y - self.1).min(self.3 - y);
        }
        let dx = (self.0 - x).max(0.0).max(x - self.2);
        let dy = (self.1 - y).max(0.0).max(y - self.3);
        dx.hypot(dy)
    }
}

/// 요소 하나. 글이 아닌 요소의 자리는 그 요소를 담는 상자다.
#[derive(Clone, Debug)]
pub struct El {
    pub tag: String,
    pub class: String,
    pub area: Area,
    /// 경로·선의 점들.
    pub points: Vec<(f64, f64)>,
    /// 글이면 줄마다의 글과 어림 상자.
    pub lines: Vec<(String, Area)>,
}

impl El {
    pub fn is(&self, class: &str) -> bool {
        self.class.split(' ').any(|c| c == class)
    }
}

/// XML 로 읽은 SVG.
pub struct Svg {
    pub w: f64,
    pub h: f64,
    pub aria: String,
    pub title: Option<String>,
    /// 그리는 차례의 요소(g·svg·title·tspan 은 뺀다).
    pub els: Vec<El>,
}

fn num(n: Node, name: &str) -> f64 {
    let v = n.attribute(name).unwrap_or_else(|| panic!("<{}> 에 {name} 이 없음", n.tag_name().name()));
    // 수는 소수 한 자리까지다
    let digits = v.strip_prefix('-').unwrap_or(v);
    let (int, frac) = digits.split_once('.').unwrap_or((digits, "0"));
    let ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    assert!(ok(int) && ok(frac) && frac.len() == 1, "{name}={v:?}");
    v.parse().expect("수")
}

/// 경로의 점들. 원호는 끝점만 넣는다.
fn path_points(d: &str) -> Vec<(f64, f64)> {
    assert!(d.starts_with('M') && d.bytes().all(|b| b.is_ascii_digit() || b"MLCAZ .-".contains(&b)), "경로 {d:?}");
    let mut out = Vec::new();
    // 명령 글자마다 끊는다 — 앞 수에 붙어 있을 수 있다(`83L298.9`)
    let starts: Vec<usize> = d.match_indices(|c: char| c.is_ascii_alphabetic()).map(|(i, _)| i).chain([d.len()]).collect();
    for part in starts.windows(2).map(|w| &d[w[0]..w[1]]) {
        let nums: Vec<f64> =
            part[1..].split_ascii_whitespace().map(|v| v.parse().unwrap_or_else(|_| panic!("경로 {d:?}"))).collect();
        let (size, at) = match &part[..1] {
            "A" => (7, 5),
            "Z" => (1, 0),
            _ => (2, 0),
        };
        assert!(nums.len().is_multiple_of(size) && (part.starts_with('Z') == nums.is_empty()), "경로 {d:?}");
        out.extend(nums.chunks(size).map(|c| (c[at], c[at + 1])));
    }
    out
}

fn bounds(points: &[(f64, f64)]) -> Area {
    points
        .iter()
        .fold(Area(f64::MAX, f64::MAX, f64::MIN, f64::MIN), |a, p| Area(a.0.min(p.0), a.1.min(p.1), a.2.max(p.0), a.3.max(p.1)))
}

/// 글의 줄마다 어림 상자(너비는 `text_w`, 높이는 기준선 위 0.85·아래 0.25).
fn text_lines(n: Node) -> Vec<(String, Area)> {
    let size = if n.has_attribute("font-size") { num(n, "font-size") } else { 14.0 };
    let line = |at: Node| {
        let text: String = at.text().unwrap_or_default().into();
        let (x, y, w) = (num(at, "x"), num(at, "y"), text_w(&text, size));
        let x0 = match n.attribute("text-anchor") {
            Some("middle") => x - w / 2.0,
            Some("end") => x - w,
            _ => x,
        };
        (text, Area(x0, y - size * 0.85, x0 + w, y + size * 0.25))
    };
    let spans: Vec<Node> = n.children().filter(|c| c.is_element()).collect();
    if spans.is_empty() { vec![line(n)] } else { spans.into_iter().map(line).collect() }
}

impl Svg {
    /// SVG 를 읽으며 허용 목록 밖의 요소·속성이 없는지 본다.
    pub fn read(svg: &str) -> Svg {
        const ATTRS: [&str; 22] = [
            "viewBox",
            "width",
            "height",
            "class",
            "role",
            "aria-label",
            "x",
            "y",
            "rx",
            "x1",
            "y1",
            "x2",
            "y2",
            "cx",
            "cy",
            "r",
            "d",
            "text-anchor",
            "font-size",
            "id",
            "aria-labelledby",
            "aria-describedby",
        ];
        let doc = Document::parse(svg).unwrap_or_else(|e| panic!("XML 이 아님 {e}\n{svg}"));
        let root = doc.root_element();
        let size: Vec<f64> = root.attribute("viewBox").expect("viewBox").split(' ').map(|v| v.parse().expect("수")).collect();
        let mut out = Svg {
            w: size[2],
            h: size[3],
            aria: root.attribute("aria-label").unwrap_or_default().into(),
            title: None,
            els: Vec::new(),
        };
        for n in doc.descendants() {
            if n.is_comment() || n.is_pi() {
                panic!("주석·처리 명령\n{svg}");
            }
            if !n.is_element() {
                continue;
            }
            for a in n.attributes() {
                assert!(ATTRS.contains(&a.name()), "허용하지 않은 속성 {}", a.name());
            }
            let tag = n.tag_name().name();
            let mut lines = Vec::new();
            let (area, points) = match tag {
                "svg" | "g" | "tspan" => continue,
                "title" => {
                    out.title = Some(n.text().unwrap_or_default().into());
                    continue;
                }
                "rect" => {
                    let (x, y, w, h) = (num(n, "x"), num(n, "y"), num(n, "width"), num(n, "height"));
                    assert!(w >= 0.0 && h >= 0.0, "{n:?}");
                    (Area(x, y, x + w, y + h), Vec::new())
                }
                "circle" => {
                    let (x, y, r) = (num(n, "cx"), num(n, "cy"), num(n, "r"));
                    (Area(x - r, y - r, x + r, y + r), Vec::new())
                }
                "line" => {
                    let points = vec![(num(n, "x1"), num(n, "y1")), (num(n, "x2"), num(n, "y2"))];
                    (bounds(&points), points)
                }
                "path" => {
                    let points = path_points(n.attribute("d").expect("d"));
                    (bounds(&points), points)
                }
                "text" => {
                    lines = text_lines(n);
                    let corners: Vec<_> = lines.iter().flat_map(|(_, a)| [(a.0, a.1), (a.2, a.3)]).collect();
                    (bounds(&corners), Vec::new())
                }
                _ => panic!("허용하지 않은 요소 {tag}"),
            };
            let class = n.attribute("class").unwrap_or_default().into();
            out.els.push(El { tag: tag.into(), class, area, points, lines });
        }
        out
    }

    pub fn of<'a>(&'a self, class: &'a str) -> impl Iterator<Item = &'a El> {
        self.els.iter().filter(move |e| e.is(class))
    }

    /// 값이 보이는지 — aria-label·`<title>` 은 그대로, 글은 줄을 이어서([`wrapped`]). 줄바꿈이 든 값은 잇단 줄이다.
    pub fn shows(&self, v: &str) -> bool {
        self.aria == v || self.title.as_deref() == Some(v) || self.lines_of(v).is_some() || {
            let want: Vec<&str> = v.split('\n').collect();
            let flat = self.flat();
            want.len() > 1 && flat.windows(want.len()).any(|w| w == want)
        }
    }

    fn flat(&self) -> Vec<&str> {
        self.els.iter().flat_map(|e| e.lines.iter().map(|(t, _)| &**t)).collect()
    }

    /// `v` 를 나눠 담은 줄들 — `<text>` 하나의 줄이거나, 한 줄마다 `<text>` 하나인 종류의 잇단 줄이다.
    pub fn lines_of(&self, v: &str) -> Option<Vec<String>> {
        let own = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect();
        for e in &self.els {
            let lines: Vec<&str> = e.lines.iter().map(|(t, _)| &**t).collect();
            if wrapped(v, &lines) {
                return Some(own(&lines));
            }
        }
        let flat = self.flat();
        (0..flat.len()).find_map(|i| (i + 1..=flat.len()).find(|&j| wrapped(v, &flat[i..j])).map(|j| own(&flat[i..j])))
    }
}

/// 줄들이 값을 보이는 글자 그대로 나눈 것인지 — 줄은 비지 않고 앞뒤·연속 빈칸이 없으며, 줄 경계에서는 빈칸 하나만 빠질 수 있다.
pub fn wrapped(v: &str, lines: &[&str]) -> bool {
    let mut rest = v;
    for (i, l) in lines.iter().enumerate() {
        if l.is_empty() || l.starts_with(' ') || l.ends_with(' ') || l.contains("  ") {
            return false;
        }
        if i > 0 {
            rest = rest.strip_prefix(' ').unwrap_or(rest);
        }
        match rest.strip_prefix(l) {
            Some(r) => rest = r,
            None => return false,
        }
    }
    !lines.is_empty() && rest.is_empty()
}
