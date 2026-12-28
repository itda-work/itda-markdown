//! 그림(1.10). ```` ```mermaid ```` 코드 블록을 인라인 SVG 로 그린다 — 종류(frontmatter·주석·빈 줄을 건너뛴 첫 낱말)로
//! 갈라 크레이트 `diagram` 의 종류별 모듈이 그린다([`render_diagram`]).
//! 다른 뷰어(GitHub 등)에서는 mermaid 코드 블록 그대로라 같은 원문이 그림이 된다.
//! 그리지 못하면(다른 그림 종류·미지원 문법·상한) 보통의 코드 블록으로 두고 줄 번호 경고를 남긴다(원문이 보인다).
//! 모양을 문서에 적는 줄(style·classDef·%%{init}%% …)과 click 은 쓰지 않고 그림은 그린다 — 종류마다 첫 줄에 경고 한 번(frontmatter 설정은 키마다).

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::sync::{Arc, LazyLock, Mutex};

use diagram::{Diagram, Error, classdiag, er, flowchart, gantt, sequence, state, timeline};
use goldmark::ast::{NodeId, Tree};
use goldmark::text::lines_value;
use goldmark::util::escape_html;

use crate::doc::DiagramPic;
use crate::gotext::{cat, equal_fold};
use crate::mdoc::{WARN_DIAGRAM, WARN_FIGURE_NO_DESC};
use crate::state::State;

// 문서 하나의 상한. 넘는 그림은 코드 블록으로 둔다(경고 한 번). 그림 하나의 상한은 diagram::flowchart 에 있다.
/// 그림 수
pub const MAX_DIAGRAMS_PER_DOC: usize = 50;
/// 그린 SVG 의 합(바이트)
pub const MAX_DIAGRAM_BYTES_PER_DOC: usize = 4 << 20;

type Out = Arc<Result<Diagram, Error>>;

/// 그림 원문 → 결과다. 같은 입력은 같은 출력이라 문서 사이에 나눠도 상태가 새지 않는다 —
/// 편집 중 다시 렌더할 때 바뀐 그림만 배치한다. 개수·바이트 상한을 넘으면 오래 쓰지 않은 것부터 버린다.
static DIAGRAM_CACHE: LazyLock<Mutex<Lru<Vec<u8>, Out>>> = LazyLock::new(|| Mutex::new(Lru::new(512, 16 << 20)));

impl State {
    /// ```` ```mermaid ```` 블록 하나를 그린다. 그리지 못하면 경고를 남기고 `None` 이다(부르는 쪽이 코드 블록으로 쓴다).
    pub(crate) fn diagram(&mut self, tree: &Tree, fc: NodeId, src: &[u8]) -> Option<Vec<u8>> {
        let fence = self.lines.line(tree.pos(fc));
        self.diagram_count += 1;
        if self.diagram_full {
            return None;
        }
        if self.diagram_count > MAX_DIAGRAMS_PER_DOC {
            if self.diagram_count == MAX_DIAGRAMS_PER_DOC + 1 {
                let msg = format!("그림이 {MAX_DIAGRAMS_PER_DOC} 개를 넘어 뒤의 mermaid 블록은 코드로 둠");
                self.warn(fence, WARN_DIAGRAM, msg);
            }
            return None;
        }
        // 원문 줄 → 문서 줄. 인용·목록 안의 블록도 줄마다 위치에서 센다. 그림의 줄은 1부터, 0 = 모름
        let doc_line: Vec<usize> = tree[fc].lines.iter().map(|seg| self.lines.line(seg.start)).collect();
        let at = |l: usize| l.checked_sub(1).and_then(|i| doc_line.get(i)).copied().unwrap_or(fence);
        let out = cached_diagram(lines_value(&tree[fc].lines, src));
        let res = match &*out {
            Ok(res) => res,
            Err(e) => {
                self.warn(at(e.line), WARN_DIAGRAM, cat!["mermaid 그림을 그리지 않고 원문 그대로 둠: ", e.msg]);
                return None;
            }
        };
        self.diagram_bytes += res.svg.len();
        if self.diagram_bytes > MAX_DIAGRAM_BYTES_PER_DOC {
            self.diagram_full = true;
            let mb = MAX_DIAGRAM_BYTES_PER_DOC >> 20;
            self.warn(fence, WARN_DIAGRAM, format!("그림의 합이 {mb}MB 를 넘어 이 뒤의 mermaid 블록은 코드로 둠"));
            return None;
        }
        for is in &res.issues {
            self.warn(at(is.line), WARN_DIAGRAM, cat!["mermaid 그림: ", is.msg]);
        }
        if self.opts.require_figure_desc && res.descr.is_empty() {
            // 게시용 검사 — 그린 그림만 본다. 결과 기억(DIAGRAM_CACHE)에는 옵션과 무관한 결과만 두고 경고는 여기서 낸다
            self.warn(fence, WARN_FIGURE_NO_DESC, "mermaid 그림에 설명이 없음 — accDescr: 설명 을 적는다");
        }
        self.diagram_pics.insert(fc, DiagramPic { svg: res.svg.clone(), caption: res.caption.clone() });
        let mut w = cat![res.svg];
        if !res.caption.is_empty() {
            w.extend(cat!["\n<figcaption>", escape_html(res.caption.as_bytes()), "</figcaption>"]);
        }
        Some(w)
    }
}

fn cached_diagram(text: Vec<u8>) -> Out {
    let lock = || DIAGRAM_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(out) = lock().get(&text) {
        return out;
    }
    // 그리는 동안은 잠그지 않는다
    let out: Out = Arc::new(render_diagram(&text));
    let size = text.len() + (*out).as_ref().map_or(0, |d| d.svg.len());
    lock().put(text, out.clone(), size);
    out
}

/// 그림 종류로 갈라 그린다. timeline·sequence 의 머리 낱말은 원본 lexer 처럼 대소문자를 가리지 않는다(흐름도·gantt·erDiagram 은 가린다).
/// 상태도(stateDiagram·stateDiagram-v2)와 클래스도(classDiagram·classDiagram-v2)는 원본 detector 처럼 앞머리만 보고,
/// 머리가 정확히 그 둘이 아니면 그 모듈이 거부한다. 나머지(흐름도와 그리지 않는 종류의 경고)는 flowchart 가 맡는다.
fn render_diagram(src: &[u8]) -> Result<Diagram, Error> {
    let kind = diagram::kind(src);
    if kind == b"gantt" {
        gantt::render(src)
    } else if equal_fold(kind, "timeline") {
        timeline::render(src)
    } else if equal_fold(kind, "sequenceDiagram") {
        sequence::render(src)
    } else if kind == b"erDiagram" {
        er::render(src)
    } else if kind.starts_with(b"stateDiagram") {
        state::render(src)
    } else if kind.starts_with(b"classDiagram") {
        classdiag::render(src)
    } else {
        flowchart::render(src)
    }
}

// ---- 결과 기억(LRU)

struct Lru<K, V> {
    max: usize,
    max_bytes: usize,
    bytes: usize,
    clock: u64,
    m: HashMap<K, (V, usize, u64)>,
    /// 마지막으로 쓴 때 → 열쇠
    used: BTreeMap<u64, K>,
}

impl<K: Hash + Eq + Clone, V: Clone> Lru<K, V> {
    fn new(max: usize, max_bytes: usize) -> Self {
        Self { max, max_bytes, bytes: 0, clock: 0, m: HashMap::new(), used: BTreeMap::new() }
    }

    fn get(&mut self, k: &K) -> Option<V> {
        let (v, _, at) = self.m.get_mut(k)?;
        self.clock += 1;
        if let Some(key) = self.used.remove(at) {
            self.used.insert(self.clock, key);
        }
        *at = self.clock;
        Some(v.clone())
    }

    fn put(&mut self, k: K, v: V, size: usize) {
        if size > self.max_bytes / 8 || self.get(&k).is_some() {
            return; // 너무 큰 것은 기억하지 않는다
        }
        self.clock += 1;
        self.used.insert(self.clock, k.clone());
        self.m.insert(k, (v, size, self.clock));
        self.bytes += size;
        while self.m.len() > self.max || self.bytes > self.max_bytes {
            let Some((_, k)) = self.used.pop_first() else { return };
            if let Some((_, size, _)) = self.m.remove(&k) {
                self.bytes -= size;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_drops_the_oldest() {
        let mut c = Lru::new(2, 80);
        c.put("a", 1, 1);
        c.put("b", 2, 1);
        assert_eq!(c.get(&"a"), Some(1));
        c.put("c", 3, 1);
        assert_eq!((c.get(&"a"), c.get(&"b"), c.get(&"c")), (Some(1), None, Some(3)));
        c.put("big", 4, 11);
        assert_eq!((c.get(&"big"), c.bytes), (None, 2));
    }

    /// 결과 기억이 있든 비었든 같은 결과를 내고, 기억에서 꺼낸 그림의 경고도 다시 낸다(Go 의 `TestDiagramTextAndCache`).
    #[test]
    fn same_with_or_without_cache() {
        let draw = |src: &str| {
            let r = crate::render(format!("```mermaid\n{src}\n```").as_bytes(), &Default::default()).unwrap();
            (String::from_utf8(r.html).unwrap(), r.warnings)
        };
        let src = "flowchart TD\n  A[\"매출 & 비용 <합계>\"] -->|\"승인 '예'\"| B{검토}\n  subgraph 본사 영업팀\n    B\n  end";
        let first = draw(src).0;
        for s in ["매출 &amp; 비용 &lt;합계&gt;", "승인 &#39;예&#39;", ">검토<", ">본사 영업팀<"] {
            assert!(first.contains(s), "{s} 가 없음\n{first}");
        }
        *DIAGRAM_CACHE.lock().unwrap() = Lru::new(512, 16 << 20);
        assert_eq!([draw(src).0, draw(src).0], [&*first, &*first]);

        for _ in 0..2 {
            let warnings = draw("graph TD\nA-->B\nstyle A fill:red").1;
            assert_eq!(warnings.iter().map(|w| w.line).collect::<Vec<_>>(), [4]);
        }
        // 그리지 못하던 그림을 고치면 그린다
        assert!(!draw("graph TD\nA --o B").0.contains("<svg"));
        let (html, warnings) = draw("graph TD\nA --> B");
        assert!(html.contains("<svg") && warnings.is_empty(), "{html}\n{warnings:?}");
    }
}
