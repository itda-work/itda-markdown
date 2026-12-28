//! 흐름도 읽기(Mermaid flowchart 의 부분집합). 원문을 한 번 훑는다 — 닫는 표지를 찾다 실패하면 그 자리에서 오류라 같은 글자를 두 번
//! 읽지 않는다.
//!
//! ```text
//! 머리 줄      flowchart|graph [TD|TB|BT|LR|RL]
//! 문장 구분    줄바꿈 또는 ;(따옴표·괄호·|…| 밖)
//! 노드         id, id[글] (글) ([글]) [[글]] [(글)] ((글)) {글} {{글}} [/글/] [\글\] [/글\] [\글/]
//! 화살표       --> --- -.-> -.- ==> === ~~~, 길게(---> ----), 양쪽 <--> <-.-> <==>,
//!              글: -->|글|  -- 글 -->  -. 글 .->  == 글 ==>
//! 잇기         A --> B --> C,  A & B --> C & D
//! subgraph     subgraph id [제목] … end, subgraph 제목 … end. 묶음 밖에서 이름을 화살표 끝으로 쓰면 묶음 상자다
//! 접근성       accTitle: 글, accDescr: 글, accDescr { … }
//! 쓰지 않음    style classDef class linkStyle click direction :::클래스 (경고 — 그림은 그린다)
//! ```

use std::collections::{HashMap, HashSet};

use super::{Cluster, Edge, Graph, Link, MAX_EDGES, MAX_LENGTH, MAX_NODES, MAX_SUBGRAPHS, Node, Shape, Stroke};
use crate::layered::Dir;
use crate::unicode::{is_digit, is_letter, to_valid};
use crate::{
    AccBlock, Error, Issue, MAX_LABEL, Split, acc_line, acc_set, acc_value, caption, clip, directive_problem, encode_entities,
    entity_tokens, gate, has_marker, label, odd_space, one_line, parse_frontmatter, quote, split_frontmatter, style_cut,
};

/// 다른 mermaid 그림 종류(머리 낱말) — 이 판은 그리지 않는다.
const OTHER_KINDS: [&str; 25] = [
    "journey",
    "pie",
    "quadrantChart",
    "requirementDiagram",
    "gitGraph",
    "C4Context",
    "C4Container",
    "C4Component",
    "C4Dynamic",
    "C4Deployment",
    "mindmap",
    "sankey",
    "sankey-beta",
    "xychart",
    "xychart-beta",
    "block",
    "block-beta",
    "packet",
    "packet-beta",
    "kanban",
    "architecture-beta",
    "radar-beta",
    "treemap-beta",
    "zenuml",
    "flowchart-elk",
];

const BLANK: [char; 2] = [' ', '\t'];

/// 화살표 끝 — 노드 또는 subgraph.
#[derive(Clone, Copy, Debug)]
enum End {
    Node(usize),
    Cluster(usize),
}

struct RawEdge {
    from: End,
    to: End,
    link: Link,
    line: usize,
}

#[derive(Default)]
struct Parser {
    g: Graph,
    edges: Vec<RawEdge>,
    issues: Vec<Issue>,
    /// 지금 읽는 줄(1부터).
    line: usize,
    /// 열린 subgraph.
    cur: Option<usize>,
    header: bool,
    /// `accDescr { … }` 를 연 줄.
    acc_open: Option<usize>,
    acc: AccBlock,
    /// 지금 줄에서 라벨 글이 지킨 엔티티 토큰 수 — 줄 전체의 토큰 수와 견준다.
    label_tokens: usize,
    by_id: HashMap<String, usize>,
    clusters: HashMap<String, usize>,
    /// 한 번만 알릴 경고.
    said: HashSet<String>,
}

pub(super) fn parse(src: &[u8]) -> Result<(Graph, Vec<Issue>), Error> {
    let mut p = Parser::default();
    p.read(&to_valid(src))?;
    gate(|f| p.g.each_text(f))?; // 출력 관문 — 본문 오류가 먼저다
    Ok((p.g, p.issues))
}

fn split_at_blank(s: &str) -> (&str, &str) {
    s.split_at(s.find(BLANK).unwrap_or(s.len()))
}

/// 한 줄을 `;` 로 나눈다(따옴표·괄호·`|…|` 안의 `;` 는 글자).
fn split_statements(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quoted, mut pipe, mut from) = (0usize, false, false, 0);
    for (i, c) in s.bytes().enumerate() {
        match c {
            b'"' => quoted = !quoted,
            _ if quoted => {}
            b'[' | b'(' | b'{' => depth += 1,
            b']' | b')' | b'}' => depth = depth.saturating_sub(1),
            b'|' if depth == 0 => pipe = !pipe,
            b';' if depth == 0 && !pipe => {
                out.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[from..]);
    out
}

/// 줄의 문장이 모두 쓰지 않는 문장인지.
fn ignored_line(stmts: &[&str]) -> bool {
    let mut words = stmts.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).map(|s| split_at_blank(s).0).peekable();
    words.peek().is_some() && words.all(|w| matches!(w, "style" | "classDef" | "class" | "linkStyle" | "click" | "direction"))
}

fn unquote(s: &str) -> &str {
    s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s)
}

fn skip_space(s: &str, i: usize) -> usize {
    s.len() - s[i..].trim_start_matches(BLANK).len()
}

/// `c` 가 이어진 끝.
fn run(s: &str, c: u8, i: usize) -> usize {
    i + s.as_bytes()[i..].iter().take_while(|&&b| b == c).count()
}

/// 노드 이름의 끝: 글자·숫자·`_`, 그리고 글자 사이의 `-` `.`.
fn read_id(s: &str, from: usize) -> usize {
    let id = |c: char| c == '_' || is_letter(c) || is_digit(c);
    let mut it = s[from..].char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if !(id(c) || matches!(c, '-' | '.') && it.peek().is_some_and(|&(_, n)| id(n))) {
            return from + i;
        }
    }
    s.len()
}

/// 여는 표지, 닫는 표지, 모양. 긴 여는 표지부터. `[/`·`[\` 는 닫는 표지로 모양이 갈린다.
const SHAPES: [(&str, &str, Result<Shape, &str>); 12] = [
    ("(((", ")))", Err("겹원 노드((((글))))는 아직 그리지 않음")),
    ("((", "))", Ok(Shape::Circle)),
    ("([", "])", Ok(Shape::Stadium)),
    ("[(", ")]", Ok(Shape::Cylinder)),
    ("[[", "]]", Ok(Shape::Subroutine)),
    ("{{", "}}", Ok(Shape::Hexagon)),
    ("[/", "", Ok(Shape::Lean)),
    ("[\\", "", Ok(Shape::LeanAlt)),
    ("(", ")", Ok(Shape::Round)),
    ("[", "]", Ok(Shape::Rect)),
    ("{", "}", Ok(Shape::Diamond)),
    (">", "]", Err("깃발 노드(>글])는 아직 그리지 않음")),
];

const MARKDOWN: &str = "마크다운 글자(\"`…`\")는 아직 그리지 않음";

impl Parser {
    fn fail<T>(&self, msg: impl Into<String>) -> Result<T, Error> {
        Err(Error::new(self.line, msg))
    }

    /// 까닭 글을 지금 줄의 오류로.
    fn at<T>(&self, r: Result<T, String>) -> Result<T, Error> {
        r.or_else(|m| self.fail(m))
    }

    fn note(&mut self, key: &str, msg: impl Into<String>) {
        if self.said.insert(key.to_owned()) {
            self.issues.push(Issue { line: self.line, msg: msg.into() });
        }
    }

    fn read(&mut self, src: &str) -> Result<(), Error> {
        let lines: Vec<&str> = src.split('\n').collect();
        let start = match split_frontmatter(&lines) {
            Split::None => 0,
            Split::Unclosed => return Err(Error::new(1, "frontmatter(---)가 닫히지 않음")),
            Split::Found(fm, body) => {
                self.frontmatter(&fm)?;
                body
            }
        };
        for (i, line) in lines.iter().enumerate().skip(start) {
            self.line = i + 1;
            self.read_line(line)?;
        }
        if let Some(line) = self.acc_open {
            return Err(Error::new(line, "accDescr { 가 닫히지 않음"));
        }
        if !self.header {
            return Err(Error::new(0, "mermaid 그림이 비어 있음"));
        }
        if let Some(c) = self.cur {
            let c = &self.g.clusters[c];
            return Err(Error::new(c.line, format!("subgraph {} 가 end 로 닫히지 않음", quote(&c.id))));
        }
        self.resolve_clusters()?;
        if self.g.nodes.is_empty() {
            return self.fail("그릴 노드가 없음");
        }
        for (i, c) in self.g.clusters.iter().enumerate() {
            if !self.g.nodes.iter().any(|n| n.cluster == Some(i)) {
                self.issues.push(Issue { line: c.line, msg: format!("빈 subgraph {} 는 그리지 않음", quote(&c.title)) });
            }
        }
        Ok(())
    }

    fn read_line(&mut self, line: &str) -> Result<(), Error> {
        let t = line.trim();
        let raw = line.strip_suffix('\r').unwrap_or(line);
        // 원본 전처리·lexer 와 뜻이 갈리는 글자는 줄째 그리지 않는다
        if raw.contains(['\r', '\x0c', '\x0b']) {
            return self.fail("줄 안에 CR·FF·VT 글자가 있음 — 이 판은 그 줄을 그리지 않는다");
        }
        if let Some(r) = odd_space(line) {
            return self.fail(format!(
                "ASCII 밖 공백·서식 문자(U+{:04X})가 있음 — 이 판은 그 줄을 그리지 않는다(일반 빈칸으로 바꿔 쓴다)",
                r as u32
            ));
        }
        // 라벨의 표식이 모두 이 판이 만든 것이게 한다
        if has_marker(t) {
            return self.fail(
                "본문 줄에 Mermaid 내부 표식 문자(ﬂ°·¶ß)가 있음 — 이 판은 그 줄을 그리지 않는다(엔티티 표기 #…; 는 그대로 쓸 수 있다)",
            );
        }
        let msg = directive_problem(t, self.acc_open.is_some());
        if !msg.is_empty() {
            return self.fail(msg);
        }
        // 줄 머리 %% 주석 — 원본 전처리가 accDescr { … } 블록 안에서도 먼저 지운다
        if t.starts_with("%%") {
            if t.starts_with("%%{") {
                self.note("init", "설정 지시(%%{…}%%)는 쓰지 않음 — 색·글꼴은 테마가 정한다");
            } else if raw.trim_start_matches(BLANK) == "%%" {
                return self
                    .fail("글 없는 %% 줄 — 원본 전처리가 주석으로 지우지 않는 줄이라 이 판은 그리지 않는다(%% 뒤에 글을 둔다)");
            }
            return Ok(());
        }
        if self.acc_open.is_some() {
            return self.acc_body(raw.trim_start_matches(BLANK)); // 블록 글은 줄 끝 빈칸까지 값이다
        }
        if t.is_empty() {
            return Ok(());
        }
        // 접근성 글은 줄 끝까지다 — 글 안의 ; 와 엔티티 #35; 로 나누지 않는다
        let acc = acc_line(t, "accTitle").or_else(|| acc_line(t, "accDescr")).is_some();
        let stmts = if acc { vec![t] } else { split_statements(t) };
        // 라벨 글만 전처리해도 원본의 줄 전체 전처리와 같은 줄만 그린다
        let drawn = !acc && !(self.header && ignored_line(&stmts));
        if drawn && style_cut(t) {
            return self.fail("style…:…#…; 꼴이 든 줄 — 원본 전처리는 줄 끝 ; 를 자르고 엔티티를 지켜 이 판(라벨 글만 전처리)과 뜻이 갈린다(style·classDef 는 그 줄 하나로 따로 쓴다)");
        }
        self.label_tokens = 0;
        for st in stmts.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            self.statement(st, raw)?;
            if self.acc_open.is_some() {
                break; // accDescr { 뒤의 글은 다음 줄부터
            }
        }
        if drawn && entity_tokens(t) != self.label_tokens {
            return self.fail("엔티티 #…; 가 라벨 글 밖에 있거나 라벨 경계에 걸쳐 있음 — 원본은 줄 전체를 전처리해 이 판과 뜻이 갈린다(엔티티는 라벨 글 안에만 쓴다)");
        }
        Ok(())
    }

    /// 글인 title 은 캡션, 나머지 키는 쓰지 않는다(키마다 경고).
    fn frontmatter(&mut self, src: &str) -> Result<(), Error> {
        let fm = parse_frontmatter(src).map_err(|e| Error::new(e.line + 1, e.msg))?;
        for k in &fm.others {
            self.line = k.line + 1;
            let msg = format!("frontmatter 의 설정({})은 쓰지 않음 — 색·글꼴은 테마가 정한다", clip(&k.key));
            self.note(&format!("fm:{}", k.key), msg);
        }
        if fm.has_title {
            self.line = fm.title_line + 1;
            self.g.title = self.at(caption(&fm.raw))?;
            self.g.title_line = self.line;
        }
        Ok(())
    }

    /// subgraph 를 끝으로 쓴 화살표를 정리한다. 묶음은 상자 하나처럼 잇는다.
    ///
    /// 1. 묶음을 선언하기 전에 그 이름을 화살표 끝으로 쓴 노드는 묶음 끝으로 바꾸고 노드에서 뺀다. 모양·글을 붙였거나 다른 묶음 안에 든
    ///    노드면 오류다.
    /// 2. 빈 묶음·자기 묶음으로 가는 화살표·묶음과 그 안의 노드를 잇는 화살표는 오류다.
    /// 3. 대표 노드: 들어오는 끝은 묶음 안에서 들어오는 화살표가 없는 첫 구성원, 나가는 끝은 나가는 화살표가 없는 첫 구성원(없으면 첫
    ///    구성원).
    fn resolve_clusters(&mut self) -> Result<(), Error> {
        let mut map = Vec::with_capacity(self.g.nodes.len());
        let mut nodes = Vec::with_capacity(self.g.nodes.len());
        for n in std::mem::take(&mut self.g.nodes) {
            if let Some(&c) = self.clusters.get(&n.id) {
                if n.shaped || n.cluster.is_some() {
                    return Err(Error::new(
                        n.line,
                        format!(
                            "subgraph {} 와 같은 이름의 노드(모양·글을 붙였거나 묶음 안에 둔 것)는 그리지 않음 — 묶음으로 잇는 화살표는 묶음 이름만 쓴다",
                            quote(&n.id)
                        ),
                    ));
                }
                map.push(End::Cluster(c));
            } else {
                map.push(End::Node(nodes.len()));
                nodes.push(n);
            }
        }
        let mapped = |e: End| if let End::Node(v) = e { map[v] } else { e };
        for e in &mut self.edges {
            (e.from, e.to) = (mapped(e.from), mapped(e.to));
        }
        let mut members = vec![Vec::new(); self.g.clusters.len()];
        for (i, n) in nodes.iter().enumerate() {
            if let Some(c) = n.cluster {
                members[c].push(i);
            }
        }
        // 묶음 안의 화살표가 있는 노드(들어옴·나감)
        let (mut has_in, mut has_out) = (vec![false; nodes.len()], vec![false; nodes.len()]);
        for e in &self.edges {
            if let (End::Node(a), End::Node(b)) = (e.from, e.to)
                && a != b
                && nodes[a].cluster.is_some()
                && nodes[a].cluster == nodes[b].cluster
            {
                (has_out[a], has_in[b]) = (true, true);
            }
        }
        let pick = |c: usize, skip: &[bool]| members[c].iter().copied().find(|&v| !skip[v]).unwrap_or(members[c][0]);
        let name = |c: usize| quote(&self.g.clusters[c].id);
        let mut edges = Vec::with_capacity(self.edges.len());
        for e in std::mem::take(&mut self.edges) {
            let fail = |msg: String| Err(Error::new(e.line, msg));
            for end in [e.from, e.to] {
                if let End::Cluster(c) = end
                    && members[c].is_empty()
                {
                    return fail(format!("빈 subgraph {} 로 잇는 화살표는 그리지 않음", name(c)));
                }
            }
            match (e.from, e.to) {
                (End::Cluster(a), End::Cluster(b)) if a == b => {
                    return fail(format!("subgraph {} 에서 자기 자신으로 가는 화살표는 아직 그리지 않음", name(a)));
                }
                (End::Cluster(c), End::Node(v)) | (End::Node(v), End::Cluster(c)) if nodes[v].cluster == Some(c) => {
                    let id = quote(&nodes[v].id);
                    return fail(format!("subgraph {} 와 그 안의 노드 {id} 를 잇는 화살표는 아직 그리지 않음", name(c)));
                }
                _ => {}
            }
            let resolve = |end: End, skip: &[bool]| match end {
                End::Node(v) => (v, None),
                End::Cluster(c) => (pick(c, skip), Some(c)),
            };
            let (from, from_cluster) = resolve(e.from, &has_out);
            let (to, to_cluster) = resolve(e.to, &has_in);
            edges.push(Edge { from, to, from_cluster, to_cluster, link: e.link, line: e.line });
        }
        self.g.nodes = nodes;
        self.g.edges = edges;
        Ok(())
    }

    fn statement(&mut self, s: &str, raw: &str) -> Result<(), Error> {
        if !self.header {
            return self.header_line(s);
        }
        let (w, rest) = split_at_blank(s);
        let rest = rest.trim();
        match w {
            "subgraph" => return self.subgraph(rest),
            "end" => {
                if !rest.is_empty() {
                    return self.fail(format!("end 뒤에 글이 있음({})", quote(&clip(rest))));
                }
                return match self.cur.take() {
                    Some(_) => Ok(()),
                    None => self.fail("닫을 subgraph 가 없는 end"),
                };
            }
            "direction" => {
                self.note(w, "subgraph 의 direction 은 쓰지 않음 — 그림 전체의 방향으로 그린다");
                return Ok(());
            }
            "style" | "classDef" | "class" | "linkStyle" => {
                self.note(w, format!("{w} 줄은 쓰지 않음 — 색·선은 테마가 정한다"));
                return Ok(());
            }
            "click" => {
                self.note(w, "click 줄(링크·스크립트)은 쓰지 않음");
                return Ok(());
            }
            _ => {}
        }
        // 접근성 — 원본은 원문 전체를 엔티티 전처리하므로 값의 #…; 를 표식으로 지켜 둔 뒤 정책대로 되돌린다
        if let Some((':', v)) = acc_line(s, "accTitle") {
            self.g.acc_title = self.at(acc_value(&encode_entities(v), "accTitle"))?;
            self.g.acc_title_line = self.line;
            return Ok(());
        }
        match acc_line(s, "accDescr") {
            Some((':', v)) => {
                self.g.acc_descr = self.at(acc_value(&encode_entities(v), "accDescr"))?;
                self.g.acc_descr_line = self.line;
                Ok(())
            }
            Some((_, v)) => {
                self.acc.reset();
                self.acc_open = Some(self.line);
                // 줄 머리면 { 뒤 글을 원래 줄에서 줄 끝 빈칸까지 자른다
                let head = acc_line(raw.trim(), "accDescr").and_then(|_| raw.split_once('{'));
                self.acc_body(head.map_or(v, |(_, rest)| rest))
            }
            None => self.chain(s),
        }
    }

    fn header_line(&mut self, s: &str) -> Result<(), Error> {
        let f: Vec<&str> = s.split_whitespace().collect();
        if !matches!(f[0], "graph" | "flowchart") {
            if OTHER_KINDS.contains(&f[0]) {
                return self.fail(format!("mermaid 의 {} 그림은 아직 그리지 않음(flowchart·graph 만)", f[0]));
            }
            let head = quote(&clip(f[0]));
            return self.fail(format!("mermaid 그림 종류를 알 수 없음 — 첫 줄이 flowchart·graph 가 아님({head})"));
        }
        self.header = true;
        self.g.dir = match f[1..] {
            [] | ["TD" | "TB"] => Dir::Tb,
            ["BT"] => Dir::Bt,
            ["LR"] => Dir::Lr,
            ["RL"] => Dir::Rl,
            [d] => return self.fail(format!("방향 {} 를 모름(TD·TB·BT·LR·RL)", quote(&clip(d)))),
            _ => return self.fail("머리 줄 뒤에 글이 있음 — 줄을 바꾸거나 ; 로 나눈다"),
        };
        Ok(())
    }

    fn subgraph(&mut self, rest: &str) -> Result<(), Error> {
        if self.cur.is_some() {
            return self.fail("subgraph 안의 subgraph 는 아직 그리지 않음");
        }
        let n = self.g.clusters.len();
        if n >= MAX_SUBGRAPHS {
            return self.fail(format!("subgraph 가 {MAX_SUBGRAPHS} 개를 넘음"));
        }
        let (id, title) = if rest.is_empty() {
            (format!("subgraph-{}", n + 1), "")
        } else if let Some((id, title)) = rest.strip_suffix(']').and_then(|r| r.split_once('[')) {
            let title = unquote(title.trim());
            let id = id.trim();
            (if id.is_empty() { title } else { id }.to_owned(), title)
        } else {
            (unquote(rest).to_owned(), unquote(rest))
        };
        if title.starts_with('`') {
            return self.fail(MARKDOWN);
        }
        let t = self.text(title)?;
        if self.clusters.contains_key(&id) {
            return self.fail(format!("subgraph id {} 가 겹침", quote(&clip(&id))));
        }
        self.clusters.insert(id.clone(), n);
        self.cur = Some(n);
        let title = self.at(one_line(&t, "라벨"))?;
        self.g.clusters.push(Cluster { id, title, line: self.line });
        Ok(())
    }

    // ---- 노드·화살표

    fn chain(&mut self, s: &str) -> Result<(), Error> {
        let mut pos = 0;
        let mut prev = self.group(s, &mut pos)?;
        loop {
            pos = skip_space(s, pos);
            if pos >= s.len() {
                return Ok(());
            }
            let link = self.link(s, &mut pos)?;
            let next = self.group(s, &mut pos)?;
            for &from in &prev {
                for &to in &next {
                    if self.edges.len() >= MAX_EDGES {
                        return self.fail(format!("화살표가 {MAX_EDGES} 개를 넘음"));
                    }
                    self.edges.push(RawEdge { from, to, link: link.clone(), line: self.line });
                }
            }
            prev = next;
        }
    }

    /// 노드(또는 묶음) 하나 또는 `&` 로 묶은 것들.
    fn group(&mut self, s: &str, pos: &mut usize) -> Result<Vec<End>, Error> {
        let mut out = Vec::new();
        loop {
            *pos = skip_space(s, *pos);
            out.push(self.node_ref(s, pos)?);
            let j = skip_space(s, *pos);
            if !s[j..].starts_with('&') {
                return Ok(out);
            }
            *pos = j + 1;
        }
    }

    fn node_ref(&mut self, s: &str, pos: &mut usize) -> Result<End, Error> {
        let start = *pos;
        let stop = read_id(s, start);
        let (id, rest) = (&s[start..stop], &s[stop..]);
        if id.is_empty() {
            return self.fail(format!("노드 이름이 와야 할 자리({})", quote(&clip(rest))));
        }
        if matches!(id, "end" | "subgraph") {
            return self.fail(format!("{id} 는 노드 이름으로 쓸 수 없음"));
        }
        *pos = stop;
        if let Some(&c) = self.clusters.get(id) {
            // 묶음 이름 — 화살표 끝이 묶음 상자다
            let name = quote(&clip(id));
            if self.cur.is_some() {
                return self.fail(format!(
                    "subgraph 안에서 subgraph {name} 를 쓰는 것(묶음 중첩·묶음 안에서 묶음으로 잇기)은 아직 그리지 않음"
                ));
            }
            if rest.starts_with(['[', '(', '{', '>', '@', ':']) {
                return self.fail(format!("subgraph 이름 {name} 에 노드 모양·글·클래스를 붙인 것은 그리지 않음"));
            }
            return Ok(End::Cluster(c));
        }
        if rest.starts_with("@{") {
            return self.fail("노드 모양 문법 @{…}는 아직 그리지 않음");
        }
        let shape = match SHAPES.iter().find(|(open, ..)| rest.starts_with(open)) {
            Some((.., Err(bad))) => return self.fail(*bad),
            Some((open, close, Ok(shape))) => Some(self.shape_text(s, pos, open, close, *shape)?),
            None => None,
        };
        if s[*pos..].starts_with(":::") {
            *pos = read_id(s, *pos + 3);
            self.note(":::", "노드 클래스(:::…)는 쓰지 않음 — 색·선은 테마가 정한다");
        }
        Ok(End::Node(self.node(id, shape)?))
    }

    /// 여는 표지 뒤의 글과 닫는 표지를 읽는다.
    fn shape_text(&mut self, s: &str, pos: &mut usize, open: &str, close: &str, shape: Shape) -> Result<(String, Shape), Error> {
        let mut i = *pos + open.len();
        let slant = close.is_empty();
        let closes = if slant { vec!["/]", "\\]"] } else { vec![close] }; // [/ … /]·\]  [\ … \]·/]
        let rest = &s[i..];
        if rest.starts_with("\"`") {
            return self.fail(MARKDOWN);
        }
        let raw;
        if let Some(quoted) = rest.strip_prefix('"') {
            let Some(q) = quoted.find('"') else { return self.fail("따옴표가 닫히지 않음") };
            raw = &quoted[..q];
            i = skip_space(s, i + q + 2);
            if !closes.iter().any(|c| s[i..].starts_with(c)) {
                return self.fail(format!("라벨 뒤에 {} 가 와야 함", closes.join(" 또는 ")));
            }
        } else {
            let Some(at) = closes.iter().filter_map(|c| rest.find(c)).min() else {
                return self.fail(format!("{open} 로 연 라벨이 닫히지 않음"));
            };
            raw = &rest[..at];
            i += at;
        }
        let shape = match (shape, slant && s[i..].starts_with('/')) {
            (Shape::Lean, false) => Shape::Trap,
            (Shape::LeanAlt, true) => Shape::TrapAlt,
            _ => shape,
        };
        *pos = i + if slant { 2 } else { close.len() };
        Ok((self.text(raw.trim())?, shape))
    }

    /// id 의 노드를 찾거나 만든다. 모양·글을 적었으면 덮어쓴다(나중 정의가 이긴다).
    fn node(&mut self, id: &str, shape: Option<(String, Shape)>) -> Result<usize, Error> {
        let i = match self.by_id.get(id) {
            Some(&i) => i,
            None => {
                let i = self.g.nodes.len();
                if i >= MAX_NODES {
                    return self.fail(format!("노드가 {MAX_NODES} 개를 넘음"));
                }
                if id.chars().count() > MAX_LABEL {
                    return self.fail(format!("노드 이름이 {MAX_LABEL} 자를 넘음"));
                }
                self.by_id.insert(id.to_owned(), i);
                self.g.nodes.push(Node {
                    id: id.to_owned(),
                    label: id.to_owned(),
                    shape: Shape::Rect,
                    cluster: None,
                    line: self.line,
                    label_line: self.line,
                    shaped: false,
                });
                i
            }
        };
        let n = &mut self.g.nodes[i];
        if let Some((label, shape)) = shape {
            (n.label, n.shape, n.label_line, n.shaped) = (label, shape, self.line, true);
        }
        n.cluster = n.cluster.or(self.cur); // 처음 들어간 subgraph 가 이긴다
        Ok(i)
    }

    /// 화살표 하나와 그 글(`-->|글|`, `-- 글 -->`)을 읽는다.
    fn link(&mut self, s: &str, pos: &mut usize) -> Result<Link, Error> {
        const OX: &str = "끝이 o·x 인 화살표(--o·--x)는 아직 그리지 않음";
        let at = |i: usize| s.as_bytes().get(i).copied().unwrap_or(0);
        let blank = |i: usize| matches!(at(i), b' ' | b'\t');
        let bad = || Err(Error::new(self.line, format!("화살표가 와야 할 자리({})", quote(&clip(&s[*pos..])))));
        let mut i = *pos;
        let mut e = Link { label: String::new(), stroke: Stroke::Normal, arrow: false, both: false, length: 1 };
        let mut text = "";
        if at(i) == b'<' {
            e.both = true;
            i += 1;
        }
        let c = at(i);
        let j = if i < s.len() { run(s, c, i) } else { i };
        let n = j - i;
        if c == b'-' && n == 1 && at(j) == b'.' {
            // -.-> -..-> -.- 또는 -. 글 .->
            e.stroke = Stroke::Dotted;
            let k = run(s, b'.', j);
            if at(k) == b'-' {
                e.length = k - j;
                i = k + 1;
            } else if k - j == 1 && blank(k) {
                let Some(end) = s[k..].find(".-") else { return self.fail("화살표 글(-. 글 .->)이 닫히지 않음") };
                text = s[k..k + end].trim();
                let m = run(s, b'.', k + end);
                e.length = m - (k + end);
                i = run(s, b'-', m);
            } else {
                return bad();
            }
            if at(i) == b'>' {
                e.arrow = true;
                i += 1;
            }
        } else if matches!(c, b'-' | b'=') && n >= 2 {
            if c == b'=' {
                e.stroke = Stroke::Thick;
            }
            match at(j) {
                b'>' => (e.arrow, e.length, i) = (true, n - 1, j + 1),
                b'o' | b'x' => return self.fail(OX),
                _ if n >= 3 => (e.length, i) = (n - 2, j),
                b' ' | b'\t' => {
                    // -- 글 -->  == 글 ==>
                    let two = if c == b'-' { "--" } else { "==" };
                    let open = || Err(Error::new(self.line, format!("화살표 글({two} 글 {two}>)이 닫히지 않음")));
                    let Some(end) = s[j..].find(two) else { return open() };
                    text = s[j..j + end].trim();
                    let k = run(s, c, j + end);
                    let m = k - (j + end);
                    match at(k) {
                        b'>' => (e.arrow, e.length, i) = (true, m - 1, k + 1),
                        b'o' | b'x' => return self.fail(OX),
                        _ if m >= 3 => (e.length, i) = (m - 2, k),
                        _ => return open(),
                    }
                }
                _ => return bad(),
            }
        } else if c == b'~' && n >= 3 {
            (e.stroke, e.length, i) = (Stroke::Invisible, n - 2, j);
        } else {
            return bad();
        }
        if e.both && !e.arrow {
            return bad();
        }
        e.length = e.length.clamp(1, MAX_LENGTH);
        let j = skip_space(s, i);
        if at(j) == b'|' {
            let Some(end) = s[j + 1..].find('|') else { return self.fail("화살표 글 |…| 이 닫히지 않음") };
            if !text.is_empty() {
                return self.fail("화살표 글이 둘(-- 글 --> 와 |글|)");
            }
            text = s[j + 1..j + 1 + end].trim();
            i = j + end + 2;
        }
        if text.starts_with("\"`") {
            return self.fail(MARKDOWN);
        }
        e.label = self.text(unquote(text))?;
        *pos = i;
        Ok(e)
    }

    // ---- 글

    /// 라벨 글을 정책 B 로 읽는다. 흐름도는 줄 단위 엔티티 전처리를 하지 않으므로 라벨 글에 먼저 씌운다.
    fn text(&mut self, s: &str) -> Result<String, Error> {
        self.label_tokens += entity_tokens(s);
        self.at(label(&encode_entities(s), "라벨", true))
    }

    /// `accDescr { … }` 의 한 줄. 빈 블록은 앞 설명을 그대로 둔다.
    fn acc_body(&mut self, t: &str) -> Result<(), Error> {
        let added = self.acc.add(&encode_entities(t));
        let Some(v) = self.at(added)? else { return Ok(()) };
        self.acc_open = None;
        if !v.is_empty() {
            self.g.acc_descr = self.at(acc_set(&v, "accDescr"))?;
            self.g.acc_descr_line = self.line;
        }
        Ok(())
    }
}
