//! 차트(1.11). `:::chart{type=… unit=… labels=off table=below ref=… ref-label=… line=… axis2=… unit2=…}` 안의 GFM 표를 인라인 SVG 로 그린다.
//! 데이터는 표 그대로다 — 다른 뷰어에서는 표로 보인다. 첫 열은 항목, 나머지 열은 계열(머리 행이 계열 이름).
//! 산점도·버블(scatter·bubble)만 표 꼴이 라벨 | x | y [| 크기] 다(`chartscatter`).
//! 표 캡션(Table: …)이 차트 캡션이 된다.
//!
//! 그리기(`chartsvg`)는 스크립트·이벤트 속성·style 없이 허용 목록의 SVG 요소·속성만 쓴다. 색·선은 클래스(s1…s8)이고
//! 값은 테마 토큰(--chart-1…)이 준다. 글자는 문서 글꼴이라 PDF 에서 선택·검색된다.
//!
//! [`chart`] 는 문서 트리를 모른다. `State::chart` 가 트리에서 입력([`Block`])을 꺼내 부르고, 컨테이너를 차트 노드로 바꾼다.

use std::sync::LazyLock;

use goldmark::ast::{ExtKind, NodeId, NodeKind, NodeType, Tree, Walk, WalkStatus};
use regex::Regex;

use crate::chartscatter::{CHART_MAX_BUBBLES, CHART_MAX_POINTS, ChartScatter, read_scatter};
use crate::gomath;
pub use crate::gotext::quote;
use crate::gotext::{clip_runes, equal_fold, fields, to_lower, trim_space};
use crate::headings::plain_text;
use crate::mdoc::{WARN_CHART, WARN_FIGURE_NO_DESC, Warning};
use crate::nodes::{TABLE_CAPTION, container};
use crate::state::State;

/// 그린 차트. 자료는 [`Chart`], 자식은 그림 뒤에 그대로 내는 블록(table=below 의 표, 설명 문단 등)이다.
pub static CHART: ExtKind = ExtKind::new("Chart");

/// 표의 칸 하나.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    /// 칸의 글자(Go `plainText`). 공백은 [`cell_text`] 가 접는다.
    pub text: Vec<u8>,
    /// 칸 안 첫 글자의 원문 줄(Go `nodeLine`). 모르면 0 — 그때는 컨테이너의 줄을 쓴다.
    pub line: usize,
}

/// `:::chart` 바로 안의 첫 표.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// 표 캡션의 글자(Go `plainText`). 없으면 빈 글.
    pub caption: Vec<u8>,
    pub header: Vec<Cell>,
    pub rows: Vec<Vec<Cell>>,
}

/// `:::chart` 컨테이너 하나에서 꺼낸 입력.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    /// 여는 줄(1부터).
    pub line: usize,
    pub id: String,
    pub classes: Vec<String>,
    /// key=value, 적힌 순서. 키는 소문자.
    pub data: Vec<(String, Vec<u8>)>,
    pub table: Option<Table>,
}

/// `:::chart` 를 읽은 결과다. 렌더러가 SVG 로 그린다.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    /// bar · hbar · stacked · line · area · pie · donut · scatter · bubble
    pub chart_type: &'static str,
    pub unit: Vec<u8>,
    /// 값 표시(labels=off 면 거짓)
    pub labels: bool,
    /// 표도 함께 보인다(table=below)
    pub table_below: bool,
    pub id: String,
    pub classes: Vec<String>,
    pub cats: Vec<Vec<u8>>,
    pub series: Vec<ChartSeries>,
    pub caption: Vec<u8>,
    /// 값을 적을 소수 자리(표에 적힌 자리 중 가장 긴 것, 3 까지 — 0 으로 보일 값만 더 길게, `val_text`)
    pub decimals: usize,
    pub reference: Option<ChartRef>,
    /// 선으로 그릴 계열(line="계열 이름", bar 에서만 — 나머지는 묶은 막대)
    pub line: Option<usize>,
    /// 보조 축(axis2="계열 이름" unit2="%", bar·line 에서만): 그 계열을 오른쪽 축으로 그린다. 단위·소수 자리·% 추론은 축마다다 —
    /// `unit`·`decimals` 는 왼쪽 축(나머지 계열), `unit2`·`decimals2` 는 오른쪽 축. bar 에서는 그 계열이 선이다(`line` 과 같다).
    pub axis2: Option<usize>,
    pub unit2: Vec<u8>,
    pub decimals2: usize,
    /// 산점도·버블(type=scatter·bubble)의 점 — 이 두 종류는 `cats`·`series` 를 쓰지 않는다
    pub scatter: Option<ChartScatter>,
}

/// 기준선(ref=40 ref-label="목표"). 값 축의 값 하나에 점선을 긋고 라벨을 단다. 축 범위에 들어간다.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartRef {
    pub value: f64,
    /// ref 에 적힌 소수 자리(3 까지) — 값 글자보다 길면 이 자리로 적는다
    pub decimals: usize,
    pub label: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartSeries {
    pub name: Vec<u8>,
    /// 이 계열을 읽은 표의 열(0 부터 — 0 은 항목 열). 그림에는 쓰지 않는다(ChartValues 가 원본 열과 맞추는 데 쓴다)
    pub col: usize,
    pub values: Vec<f64>,
    /// 빈 칸이면 거짓
    pub has: Vec<bool>,
}

// 상한. 넘으면 자르고 경고한다 — 색은 테마 토큰 8개이고, 그보다 많은 계열은 색으로 가릴 수 없다.
pub const CHART_MAX_SERIES: usize = 8;
pub const CHART_MAX_CATS: usize = 60;
pub const CHART_MAX_HBAR: usize = 30;
/// 넘으면 앞의 7개 + "기타"
pub const CHART_MAX_SLICES: usize = 8;

/// 받는 종류를 정한 차례로.
const CHART_TYPES: [&str; 9] = ["bar", "hbar", "stacked", "line", "area", "pie", "donut", "scatter", "bubble"];
/// 받는 속성(#id·.class 말고) — 경고에 적는다.
pub const CHART_ATTR_LIST: &str = "type·unit·labels·table·ref·ref-label·line·axis2·unit2";

/// 받는 종류를 정한 차례로 돌려준다(문서 창의 "CSV 를 표로" 대화상자가 차트로 감쌀 종류를 고르는 데 쓴다).
pub fn chart_type_names() -> &'static [&'static str] {
    &CHART_TYPES
}

/// 그 종류가 그리는 행(항목·점)의 상한이다. 넘는 행은 그리지 않고 경고한다(표 데이터는 문서에 남는다). 모르는 종류는 0 이다.
pub fn chart_row_limit(typ: &[u8]) -> usize {
    match chart_type(typ) {
        None => 0,
        Some("hbar") => CHART_MAX_HBAR,
        Some("scatter") => CHART_MAX_POINTS,
        Some("bubble") => CHART_MAX_BUBBLES,
        Some(_) => CHART_MAX_CATS,
    }
}

fn chart_type(v: &[u8]) -> Option<&'static str> {
    CHART_TYPES.into_iter().find(|t| lower_is(v, t))
}

impl Chart {
    /// 계열 si 의 값 축: 0 왼쪽(주 축), 1 오른쪽(보조 축).
    pub(crate) fn axis(&self, si: usize) -> usize {
        usize::from(self.axis2 == Some(si))
    }

    /// 축 ax 의 단위와 소수 자리.
    pub(crate) fn unit_of(&self, ax: usize) -> (&[u8], usize) {
        if ax == 1 { (&self.unit2, self.decimals2) } else { (&self.unit, self.decimals) }
    }

    pub(crate) fn is_pie(&self) -> bool {
        matches!(self.chart_type, "pie" | "donut")
    }
}

/// 차트 하나를 읽는 동안의 경고.
pub(crate) struct Warns {
    line: usize,
    list: Vec<Warning>,
}

impl Warns {
    pub(crate) fn add(&mut self, message: impl Into<Vec<u8>>) {
        self.at(self.line, message);
    }

    fn at(&mut self, line: usize, message: impl Into<Vec<u8>>) {
        self.list.push(Warning::new(line, WARN_CHART, message));
    }

    /// 칸의 줄에 적는다. 줄을 모르는 칸이면 컨테이너의 줄이다.
    pub(crate) fn bad_value(&mut self, cell: &Cell, raw: &[u8]) {
        let line = if cell.line == 0 { self.line } else { cell.line };
        self.at(line, format!("차트 값 {} 를 숫자로 읽지 못해 빈 값으로 둠", quote_clip(raw)));
    }
}

/// `:::chart` 컨테이너를 읽는다. 표가 없거나 계열이 없으면 `None` 이고 경고한다(안의 내용이 그대로 나간다).
/// `require_figure_desc` 는 게시용 검사(`Options.RequireFigureDesc`)다 — 그린 차트만 본다.
pub fn chart(b: &Block, require_figure_desc: bool) -> (Option<Chart>, Vec<Warning>) {
    let mut w = Warns { line: b.line, list: Vec::new() };
    let ch = read_chart(b, &mut w);
    if require_figure_desc && ch.as_ref().is_some_and(|ch| ch.caption.is_empty()) {
        let message = "차트에 캡션이 없음 — 표 다음 문단을 「: 캡션」 으로 적는다";
        w.list.push(Warning::new(b.line, WARN_FIGURE_NO_DESC, message));
    }
    (ch, w.list)
}

/// 이름으로 계열을 가리키는 속성과 기준선 속성. 적지 않았으면 `None`.
#[derive(Default)]
struct Refs {
    reference: Option<Vec<u8>>,
    label: Option<Vec<u8>>,
    line: Option<Vec<u8>>,
    axis2: Option<Vec<u8>>,
}

fn read_chart(b: &Block, w: &mut Warns) -> Option<Chart> {
    let Some(tbl) = &b.table else {
        w.add(":::chart 안에 표가 없어 차트를 그리지 않음");
        return None;
    };
    // 모르는 type 은 그리지 않고 표를 그대로 둔다 — 새 판의 종류를 옛 판이 막대로 잘못 그리지 않게.
    // 다른 속성은 그 종류의 것일 수 있어 따로 경고하지 않는다.
    for (k, v) in &b.data {
        let v = trim_space(v);
        if k == "type" && chart_type(v).is_none() {
            w.add(format!(
                "차트 type {} 를 몰라 차트를 그리지 않고 표로 둠(이 판이 아는 종류: {})",
                quote(v),
                CHART_TYPES.join("·")
            ));
            return None;
        }
    }
    let mut ch = Chart {
        chart_type: "bar",
        unit: Vec::new(),
        labels: true,
        table_below: false,
        id: b.id.clone(),
        classes: b.classes.iter().filter(|c| *c != "chart").cloned().collect(),
        cats: Vec::new(),
        series: Vec::new(),
        caption: trim_space(&tbl.caption).to_vec(),
        decimals: 0,
        reference: None,
        line: None,
        axis2: None,
        unit2: Vec::new(),
        decimals2: 0,
        scatter: None,
    };
    let mut refs = Refs::default();
    let mut has_unit2 = false;
    for (k, v) in &b.data {
        let v = trim_space(v);
        match k.as_str() {
            "type" => ch.chart_type = chart_type(v).unwrap_or(ch.chart_type), // 모르는 종류는 위에서 돌려보냈다
            "ref" => refs.reference = Some(v.to_vec()),
            "ref-label" => refs.label = Some(cell_text(v)),
            "line" => refs.line = Some(cell_text(v)),
            "axis2" => refs.axis2 = Some(cell_text(v)),
            "unit" => ch.unit = v.to_vec(),
            "unit2" => (ch.unit2, has_unit2) = (v.to_vec(), true),
            "labels" => ch.labels = !is_off(v),
            "table" => ch.table_below = equal_fold(v, "below") || equal_fold(v, "on"),
            _ => w.add(format!("차트 속성 {k} 는 쓰지 않음({CHART_ATTR_LIST} 만 — 색·글꼴은 테마가 정한다)")),
        }
    }

    let header: Vec<Vec<u8>> = tbl.header.iter().map(|c| cell_text(&c.text)).collect();
    let mut rows = &tbl.rows[..];
    if header.len() < 2 || rows.is_empty() {
        w.add(":::chart 의 표에 계열(둘째 열부터)이나 행이 없어 차트를 그리지 않음");
        return None;
    }
    if let Some(name) = &refs.line {
        read_line(&mut ch, w, name, &header)?; // 선 계열을 정하지 못하면 표 그대로 — 엉뚱한 계열을 선으로 그리지 않게
    }
    if let Some(name) = &refs.axis2 {
        // 오른쪽 축 계열을 정하지 못하면 표 그대로 — 엉뚱한 계열을 다른 눈금으로 읽히지 않게
        read_axis2(&mut ch, w, name, &header)?;
    }
    if has_unit2 && ch.axis2.is_none() {
        w.add("unit2 는 axis2(보조 축)와 함께 써야 해 무시함");
        ch.unit2.clear();
    }
    if matches!(ch.chart_type, "scatter" | "bubble") {
        // 산점도·버블은 표 꼴(라벨 | x | y [| 크기])이 달라 따로 읽는다 — 계열·항목 상한도 따로다
        read_scatter(&mut ch, w, &header, rows)?;
        read_ref(&mut ch, w, &refs);
        return Some(ch);
    }
    let mut nser = header.len() - 1;
    if nser > CHART_MAX_SERIES {
        w.add(format!("계열이 {nser} 개라 앞의 {CHART_MAX_SERIES} 개만 그림(색으로 가릴 수 있는 수)"));
        nser = CHART_MAX_SERIES;
    }
    if ch.is_pie() {
        nser = 1; // 원 차트는 첫 계열만 쓴다
    }
    let max_cats = if ch.chart_type == "hbar" { CHART_MAX_HBAR } else { CHART_MAX_CATS };
    if rows.len() > max_cats {
        w.add(format!("항목이 {} 개라 앞의 {max_cats} 개만 그림", rows.len()));
        rows = &rows[..max_cats];
    }
    ch.series = (1..=nser).map(|col| ChartSeries { name: header[col].clone(), col, ..Default::default() }).collect();
    let mut units = [Units::default(), Units::default()];
    let attr_unit = [ch.unit.clone(), ch.unit2.clone()];
    for row in rows {
        ch.cats.push(row.first().map(|c| cell_text(&c.text)).unwrap_or_default());
        for si in 0..nser {
            let ax = ch.axis(si);
            let cell = row.get(si + 1);
            let raw = cell.map(|c| cell_text(&c.text)).unwrap_or_default();
            let num = match parse_chart_number(&raw, &attr_unit[ax]) {
                Parsed::Number(n) => {
                    let d = if ax == 1 { &mut ch.decimals2 } else { &mut ch.decimals };
                    *d = (*d).max(n.decimals.min(3));
                    units[ax].count(n.percent, &raw);
                    Some(n.value)
                }
                Parsed::Empty => None,
                Parsed::Bad => {
                    if let Some(cell) = cell {
                        w.bad_value(cell, &raw);
                    }
                    None
                }
            };
            let s = &mut ch.series[si];
            s.values.push(num.unwrap_or(0.0));
            s.has.push(num.is_some());
        }
    }
    unit_mix(&mut ch, w, &units);
    if ch.is_pie() {
        pie_values(&mut ch, w);
    }
    if !ch.series.iter().any(|s| s.has.contains(&true)) {
        w.add(":::chart 의 표에 읽을 수 있는 숫자가 없어 차트를 그리지 않음");
        return None;
    }
    if let Some(si) = ch.axis2
        && !ch.series[si].has.contains(&true)
    {
        // 오른쪽 축에 그릴 숫자가 없다 — 빈 눈금을 세우지 않는다(bar 면 그 계열은 그대로 빈 선이다)
        w.add(format!("axis2 {} 계열에 읽을 수 있는 숫자가 없어 오른쪽 축 없이 그림", quote_clip(&ch.series[si].name)));
        ch.axis2 = None;
        ch.unit2.clear();
    }
    read_ref(&mut ch, w, &refs);
    Some(ch)
}

/// 혼합 차트(막대 + 선, line="계열 이름")의 선 계열을 정한다. bar 에서만 받고, 계열은 이름으로 가리킨다 —
/// 공백을 하나로 줄인 이름이 계열 머리 칸 하나와 정확히(대소문자까지) 같아야 한다. 숫자 이름을 열 번호로 읽지 않는다.
/// 못 정하면(다른 종류·빈 이름·없는 이름·같은 이름 여럿·계열 상한 밖·막대가 남지 않음) 경고하고 `None` — 차트 없이 표 그대로다.
fn read_line(ch: &mut Chart, w: &mut Warns, name: &[u8], header: &[Vec<u8>]) -> Option<()> {
    if ch.chart_type != "bar" {
        w.add(format!("line(막대 + 선)은 bar 에만 써 차트를 그리지 않고 표로 둠(type={})", ch.chart_type));
        return None;
    }
    let si = series_by_name(w, "line", "선으로 그릴", name, header)?;
    if header.len() == 2 {
        w.add(format!("line {} 말고 막대로 그릴 계열이 없어 차트를 그리지 않고 표로 둠(선만이면 type=line)", quote_clip(name)));
        return None;
    }
    ch.line = Some(si);
    Some(())
}

/// 속성 attr(line·axis2)이 이름으로 가리키는 계열(0 부터). 공백을 하나로 줄인 이름이 계열 머리 칸 하나와
/// 정확히(대소문자까지) 같아야 한다 — 숫자 이름을 열 번호로 읽지 않는다. 못 정하면(빈 이름·없는 이름·같은 이름 여럿·첫 열·
/// 계열 상한 밖) 경고하고 `None` 이다.
fn series_by_name(w: &mut Warns, attr: &str, purpose: &str, name: &[u8], header: &[Vec<u8>]) -> Option<usize> {
    if name.is_empty() {
        w.add(format!("{attr} 의 계열 이름이 비어 차트를 그리지 않고 표로 둠"));
        return None;
    }
    let hit: Vec<usize> = (1..header.len()).filter(|&i| header[i] == name).map(|i| i - 1).collect();
    let q = quote_clip(name);
    w.add(match hit[..] {
        [] if header[0] == name => {
            format!("{attr} {q} 는 첫 열(항목)이라 {purpose} 수 없어 차트를 그리지 않고 표로 둠")
        }
        [] => format!("{attr} {q} 와 같은 이름의 계열이 없어 차트를 그리지 않고 표로 둠"),
        [si] if si >= CHART_MAX_SERIES => {
            format!("{attr} {q} 는 {} 번째 계열이라 상한({CHART_MAX_SERIES}) 밖이어서 차트를 그리지 않고 표로 둠", si + 1)
        }
        [si] => return Some(si),
        _ => format!("{attr} {q} 와 같은 이름의 계열이 {} 개라 차트를 그리지 않고 표로 둠", hit.len()),
    });
    None
}

/// 보조 축(axis2="계열 이름")의 계열을 정한다. bar·line 에서만 받는다 — bar 에서는 그 계열을 선으로 그린다(막대를 두 눈금에
/// 나눠 그리면 높이를 견주게 된다). line 이 함께 있으면 같은 계열이어야 한다(선은 하나). 왼쪽 축에 계열이 남지 않으면 받지 않는다.
/// 못 정하면 경고하고 `None` — 차트 없이 표 그대로다(line 과 같은 원칙).
fn read_axis2(ch: &mut Chart, w: &mut Warns, name: &[u8], header: &[Vec<u8>]) -> Option<()> {
    if !matches!(ch.chart_type, "bar" | "line") {
        w.add(format!("axis2(보조 축)는 bar·line 에만 써 차트를 그리지 않고 표로 둠(type={})", ch.chart_type));
        return None;
    }
    let si = series_by_name(w, "axis2", "오른쪽 축에 그릴", name, header)?;
    if header.len() == 2 {
        w.add(format!("axis2 {} 말고 왼쪽 축에 그릴 계열이 없어 차트를 그리지 않고 표로 둠", quote_clip(name)));
        return None;
    }
    if let Some(line) = ch.line
        && line != si
    {
        w.add(format!(
            "axis2 {} 와 line {} 가 다른 계열이라 차트를 그리지 않고 표로 둠(bar 의 오른쪽 축 계열은 선이고, 선은 하나)",
            quote_clip(name),
            quote_clip(&header[line + 1])
        ));
        return None;
    }
    ch.axis2 = Some(si);
    if ch.chart_type == "bar" {
        ch.line = Some(si);
    }
    Some(())
}

/// 축(산점도는 열) 하나에서 % 로 적은 칸과 % 없이 적은 칸의 수와 첫 칸(경고에 적는다).
#[derive(Default)]
pub(crate) struct Units {
    pub(crate) pct: usize,
    pub(crate) plain: usize,
    pub(crate) pct_ex: Vec<u8>,
    pub(crate) plain_ex: Vec<u8>,
}

impl Units {
    pub(crate) fn count(&mut self, percent: bool, raw: &[u8]) {
        let (n, ex) = if percent { (&mut self.pct, &mut self.pct_ex) } else { (&mut self.plain, &mut self.plain_ex) };
        *n += 1;
        if ex.is_empty() {
            *ex = raw.to_vec();
        }
    }
}

/// 축마다 % 추론과 단위 혼합 경고다. unit 이 없고 읽은 값이 모두 % 면 그 축의 단위는 % 다. % 를 붙인 칸과 붙이지 않은 칸이
/// 섞이면(unit 이 없을 때), 또는 unit 이 % 아닌 단위인데 % 를 붙인 칸이 있으면 경고한다 — 값은 % 를 떼고 같은 눈금에 그린다.
fn unit_mix(ch: &mut Chart, w: &mut Warns, units: &[Units; 2]) {
    let two = ch.axis2.is_some();
    for (ax, u) in units.iter().enumerate().take(if two { 2 } else { 1 }) {
        let (unit, name) = if ax == 1 { (&mut ch.unit2, "unit2") } else { (&mut ch.unit, "unit") };
        let place = if two { ["왼쪽 축의 ", "오른쪽 축의 "][ax] } else { "" };
        if u.pct == 0 {
            continue;
        }
        if !unit.is_empty() {
            w.add(format!(
                "{name}={} 인데 {place}값에 % 를 붙인 칸({})이 있어 % 를 떼고 그림",
                quote_clip(unit),
                quote_clip(&u.pct_ex)
            ));
        } else if u.plain == 0 {
            *unit = b"%".to_vec();
        } else {
            w.add(format!(
                "{place}값에 % 를 붙인 칸({})과 붙이지 않은 칸({})이 섞여 단위 없이 그림(% 를 모두 붙이거나 {name} 로 단위를 적는다)",
                quote_clip(&u.pct_ex),
                quote_clip(&u.plain_ex)
            ));
        }
    }
}

/// 기준선 속성을 읽는다. 읽지 못하면 경고하고 기준선 없이 그린다(차트는 그대로).
fn read_ref(ch: &mut Chart, w: &mut Warns, refs: &Refs) {
    let Some(raw) = &refs.reference else {
        if refs.label.is_some() {
            w.add("ref-label 은 ref(기준선 값)와 함께 써야 해 무시함");
        }
        return;
    };
    if ch.is_pie() {
        w.add("원·도넛에는 기준선(ref)을 긋지 않음");
        return;
    }
    if ch.scatter.is_some() {
        // 값 축이 둘(x·y)이라 어느 축의 값인지 정해지지 않는다
        w.add("산점도·버블에는 기준선(ref)을 긋지 않음");
        return;
    }
    if ch.axis2.is_some() {
        // 기준선 라벨의 자리(그림 영역 오른쪽 밖)를 오른쪽 축 눈금이 쓴다. 어느 축의 값인지도 헷갈린다
        w.add("보조 축(axis2)이 있는 차트에는 기준선(ref)을 긋지 않음");
        return;
    }
    match parse_chart_number(raw, &ch.unit) {
        Parsed::Number(n) => {
            let label = refs.label.clone().unwrap_or_default();
            ch.reference = Some(ChartRef { value: n.value, decimals: n.decimals.min(3), label });
        }
        Parsed::Empty => w.add("기준선 ref 의 값이 비어 긋지 않음"),
        Parsed::Bad => w.add(format!("기준선 ref {} 를 숫자로 읽지 못해 긋지 않음", quote_clip(raw))),
    }
}

/// 원 차트의 값을 고른다: 음수·0 은 그리지 않고(경고), 조각이 많으면 앞의 7개 + 기타.
fn pie_values(ch: &mut Chart, w: &mut Warns) {
    let s = &mut ch.series[0];
    for (i, &v) in s.values.iter().enumerate() {
        if s.has[i] && v < 0.0 {
            w.add(format!("원 차트는 음수를 그리지 못해 {} 를 뺌", quote_clip(&ch.cats[i])));
            s.has[i] = false;
        }
    }
    let idx: Vec<usize> = (0..s.values.len()).filter(|&i| s.has[i] && s.values[i] > 0.0).collect();
    if idx.len() <= CHART_MAX_SLICES {
        return;
    }
    let keep = CHART_MAX_SLICES - 1;
    w.add(format!("원 차트 조각이 {} 개라 앞의 {keep} 개 말고는 \"기타\" 로 묶음", idx.len()));
    let mut cats: Vec<Vec<u8>> = idx[..keep].iter().map(|&i| ch.cats[i].clone()).collect();
    let mut values: Vec<f64> = idx[..keep].iter().map(|&i| s.values[i]).collect();
    cats.push("기타".into());
    values.push(idx[keep..].iter().fold(0.0, |sum, &i| sum + s.values[i]));
    s.has = vec![true; values.len()];
    s.values = values;
    ch.cats = cats;
}

fn is_off(v: &[u8]) -> bool {
    ["off", "false", "no", "none", "0"].iter().any(|t| lower_is(v, t))
}

/// 칸에서 읽은 숫자.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Number {
    pub value: f64,
    /// 적힌 소수 자리
    pub decimals: usize,
    /// 끝에 % 가 붙었는지
    pub percent: bool,
}

/// 칸 글자를 읽은 결과.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Parsed {
    Number(Number),
    /// 빈 값(빈 칸·"-"·"—") — 경고하지 않는다.
    Empty,
    /// 숫자로 읽지 못한 글.
    Bad,
}

/// 숫자 꼴: 1,234.5 · -3 · 12% · +4.5 · −2(유니코드 빼기). 천 단위 쉼표는 세 자리마다만.
static CHART_NUM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([+\-−]?)((?:[0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)(?:\.[0-9]+)?|\.[0-9]+)$").expect("고정한 식"));

/// 칸 글자를 숫자로 읽는다. 빈 칸·"-"·"—" 는 빈 값이다(경고 없음).
/// 단위가 적혀 있으면(unit="억 원" 인데 칸이 "38.2억 원") 떼고 읽는다.
pub fn parse_chart_number(s: &[u8], unit: &[u8]) -> Parsed {
    let mut s = trim_space(s);
    if ["", "-", "—", "–", "·", "n/a", "na"].iter().any(|t| lower_is(s, t)) {
        return Parsed::Empty;
    }
    let unit = trim_space(unit);
    if !unit.is_empty() {
        s = s.strip_suffix(unit).map_or(s, trim_space);
    }
    let mut percent = false;
    if let Some(t) = s.strip_suffix(b"%") {
        percent = true;
        s = trim_space(t);
    }
    let Some(m) = std::str::from_utf8(s).ok().and_then(|s| CHART_NUM_RE.captures(s)) else {
        return Parsed::Bad;
    };
    let num = m[2].replace(',', "");
    let Ok(mut value) = num.parse::<f64>() else { return Parsed::Bad };
    if !value.is_finite() || value > 1e15 {
        return Parsed::Bad;
    }
    if matches!(&m[1], "-" | "−") {
        value = -value;
    }
    let decimals = num.find('.').map_or(0, |i| num.len() - i - 1);
    Parsed::Number(Number { value, decimals, percent })
}

// ---- 글자

/// Go `strings.ToLower(s) == t`.
fn lower_is(s: &[u8], t: &str) -> bool {
    to_lower(s) == t.as_bytes()
}

/// 공백을 하나로 줄인 글 — Go `strings.Join(strings.Fields(s), " ")`.
pub fn cell_text(s: &[u8]) -> Vec<u8> {
    fields(s).join(&b' ')
}

/// 경고에 담을 글을 한 줄 40자로 줄인다.
pub fn clip(s: &[u8]) -> Vec<u8> {
    let s = cell_text(s);
    match clip_runes(&s, 40) {
        Some(head) => format!("{head}…").into_bytes(),
        None => s,
    }
}

pub(crate) fn quote_clip(s: &[u8]) -> String {
    quote(&clip(s))
}

/// Go `math.Max` 로 접은 가장 큰 값(0 부터).
pub(crate) fn max_of(it: impl IntoIterator<Item = f64>) -> f64 {
    it.into_iter().fold(0.0, gomath::max)
}

// ---- 문서 트리

impl State {
    /// `:::chart` 컨테이너를 차트 노드로 바꾼다. 표가 없거나 계열이 없으면 그대로 두고 경고한다(안의 내용이 그대로 나간다).
    /// 표 캡션을 옮긴 뒤에 부른다 — 캡션이 차트 캡션이 된다.
    pub(crate) fn chart(&mut self, tree: &mut Tree, c: NodeId) {
        let Some(ct) = container(tree, c) else { return };
        let tbl = tree.children(c).find(|&n| tree.kind(n) == NodeKind::TABLE);
        let block = Block {
            line: self.lines.line(tree.pos(c)),
            id: ct.attrs.id.clone(),
            classes: ct.attrs.classes.clone(),
            data: ct.attrs.data.clone(),
            table: tbl.map(|t| self.chart_table(tree, t)),
        };
        let (ch, warns) = chart(&block, self.opts.require_figure_desc);
        self.warns.extend(warns);
        if let (Some(ch), Some(tbl)) = (ch, tbl) {
            place_chart(tree, c, ch, tbl);
        }
    }

    fn chart_table(&self, tree: &Tree, t: NodeId) -> Table {
        let cell = |n| Cell { text: plain_text(tree, n, &self.src), line: self.node_line(tree, n) };
        let mut out = Table::default();
        for n in tree.children(t) {
            match tree.kind(n) {
                NodeKind::TABLE_HEADER => out.header = cells(tree, n).map(cell).collect(),
                NodeKind::TABLE_ROW => out.rows.push(cells(tree, n).map(cell).collect()),
                k if k == TABLE_CAPTION.kind() => out.caption = plain_text(tree, n, &self.src),
                _ => {}
            }
        }
        out
    }

    /// 노드 안 첫 글자의 원문 줄이다. 글자가 없으면 0 이다.
    fn node_line(&self, tree: &Tree, n: NodeId) -> usize {
        let mut walk = Walk::new(n);
        while let Some((n, _)) = walk.next(tree, WalkStatus::Continue) {
            if let Some(t) = tree[n].text() {
                return self.lines.line(t.segment.start);
            }
        }
        0
    }
}

/// 컨테이너 자리를 차트로 바꾼다. 표도 보일 때는 표(캡션 뺀)를 자식으로 남겨 그림 뒤에 낸다.
fn place_chart(tree: &mut Tree, c: NodeId, ch: Chart, tbl: NodeId) {
    let Some(parent) = tree.parent(c) else { return };
    let below = ch.table_below;
    let node = tree.new_ext(&CHART, NodeType::Block, false, ch);
    tree.set_pos(node, tree.pos(c));
    if below && let Some(cp) = tree.first_child(tbl).filter(|&n| tree.kind(n) == TABLE_CAPTION.kind()) {
        tree.remove_child(tbl, cp);
    }
    for n in tree.children(c).collect::<Vec<_>>() {
        if n != tbl || below {
            tree.append_child(node, n); // 표 말고 든 것(설명 문단 등)은 그림 뒤에 그대로 낸다
        }
    }
    tree.replace_child(parent, c, node);
}

/// 표의 행에 든 칸들.
pub(crate) fn cells(tree: &Tree, row: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    tree.children(row).filter(|&n| tree.kind(n) == NodeKind::TABLE_CELL)
}
