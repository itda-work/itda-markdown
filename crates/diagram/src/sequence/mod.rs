//! mermaid 순서도(sequenceDiagram)의 부분집합을 SVG 로 그린다. 허용 목록에 적힌 꼴의 줄만 그리고, 나머지는 줄 번호가 있는 오류다.

mod layout;
mod parse;
mod svg;

use crate::{Diagram, Error, TextFn};

/// 참여자 수의 상한.
pub const MAX_ACTORS: usize = 50;
/// 메시지·메모 합계의 상한.
pub const MAX_EVENTS: usize = 500;
/// 묶음(loop·alt·opt·par·critical·break·rect) 수의 상한.
pub const MAX_BLOCKS: usize = 100;
/// 묶음 깊이의 상한.
pub const MAX_DEPTH: usize = 10;
/// 참여자 무리(box) 수의 상한.
pub const MAX_BOXES: usize = 20;
/// autonumber 로 표시하는 수의 자릿수 상한.
pub const MAX_NUM_DIGITS: usize = 6;

/// mermaid 원문 하나를 그린다.
pub fn render(src: &[u8]) -> Result<Diagram, Error> {
    let (c, r) = parse::parse(src)?;
    let svg = svg::draw(&c, &layout::layout(&c, &r.head)?, &r.head);
    Ok(r.head.finish(svg, r.issues))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tip {
    /// 없음(`->`).
    None,
    /// 채운 화살촉(`->>`).
    Filled,
    /// 가위표(`-x`).
    Cross,
    /// 가는 화살촉(`-)`).
    Open,
}

/// 메시지 화살표의 꼴.
#[derive(Clone, Copy, Debug)]
struct Arrow {
    dotted: bool,
    tip: Tip,
    /// 양쪽 화살촉.
    both: bool,
}

/// 참여자.
#[derive(Debug)]
struct Actor {
    /// 참조에 쓰는 이름.
    id: String,
    /// 상자에 적는 이름.
    name: String,
    /// 사람 모양(actor 선언).
    person: bool,
    /// 들어 있는 무리의 차례.
    group: Option<usize>,
    line: usize,
    /// `name` 을 정한 줄.
    name_line: usize,
}

/// 참여자 무리(box).
#[derive(Debug)]
struct Group {
    name: String,
    line: usize,
}

/// 메모의 자리.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Left,
    Right,
    Over,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Block {
    Loop,
    Opt,
    Alt,
    Par,
    Critical,
    Break,
    Rect,
}

impl Block {
    fn name(self) -> &'static str {
        match self {
            Block::Loop => "loop",
            Block::Opt => "opt",
            Block::Alt => "alt",
            Block::Par => "par",
            Block::Critical => "critical",
            Block::Break => "break",
            Block::Rect => "rect",
        }
    }
}

/// 원문의 사건 — 차례가 곧 세로 차례다. 참여자는 차례로 적는다.
#[derive(Debug)]
enum Event {
    Message {
        from: usize,
        to: usize,
        arrow: Arrow,
        text: String,
    },
    Note {
        place: Place,
        actor: usize,
        /// `Note over A,B` 의 둘째 참여자.
        other: Option<usize>,
        text: String,
    },
    Activate(usize),
    Deactivate(usize),
    /// 번호를 켠다. 0 은 적지 않은 것과 같다(세던 값을 잇는다).
    Number {
        start: f64,
        step: f64,
    },
    NumberOff,
    Open {
        block: Block,
        text: String,
    },
    /// else·and·option.
    Section(String),
    End,
}

#[derive(Debug, Default)]
struct Chart {
    actors: Vec<Actor>,
    groups: Vec<Group>,
    /// 사건과 그 줄.
    events: Vec<(Event, usize)>,
}

impl Chart {
    /// 무리에 참여자가 있는지.
    fn has_members(&self, group: usize) -> bool {
        self.actors.iter().any(|a| a.group == Some(group))
    }

    /// SVG 로 나가는 사용자 글자를 하나씩 넘긴다. 출력 글자 필드 목록은 여기 한곳이다.
    fn each_text(&self, f: &mut TextFn) -> Result<(), Error> {
        for a in &self.actors {
            f("참여자 이름", &a.id, a.line)?;
            f("참여자 이름", &a.name, a.name_line)?;
        }
        for g in &self.groups {
            f("box 이름", &g.name, g.line)?;
        }
        for (e, line) in &self.events {
            if let Event::Message { text, .. } | Event::Note { text, .. } | Event::Open { text, .. } | Event::Section(text) = e {
                f("라벨", text, *line)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// policy_test.go TestGateCoversAllText
    #[test]
    fn gate_covers_text() {
        let src = "sequenceDiagram\nbox 값1\nparticipant 값2\nparticipant A as 값3\nend\nA->>A: 값4\nNote over A: 값5\nalt 값6\nelse 값7\nend";
        let (c, _) = super::parse::parse(src.as_bytes()).unwrap();
        crate::testkit::check_gate(super::render, src, |f| c.each_text(f));
    }

    /// judgeanswers_test.go 의 summary 와 같은 글.
    fn read(src: &str) -> Result<(String, crate::reader::Reader), Error> {
        let (c, r) = parse::parse(src.as_bytes())?;
        let id = |i: usize| &*c.actors[i].id;
        let mut b = String::new();
        for a in &c.actors {
            b += &format!(" {}\"{}\"{}", a.id, a.name, if a.person { "(actor)" } else { "" });
            if let Some(g) = a.group {
                b += &format!("@{g}");
            }
        }
        b += " |";
        for g in &c.groups {
            b += &format!(" \"{}\"", g.name);
        }
        b += " |";
        for (e, _) in &c.events {
            b += &match e {
                Event::Message { from, to, arrow, text } => {
                    let tip = match arrow.tip {
                        Tip::None => 'n',
                        Tip::Filled => 'f',
                        Tip::Cross => 'x',
                        Tip::Open => 'o',
                    };
                    let (both, line) = (if arrow.both { "<" } else { "" }, if arrow.dotted { "--" } else { "-" });
                    format!(" {}{both}{line}{tip}{}\"{text}\"", id(*from), id(*to))
                }
                Event::Note { place, actor, other, text } => {
                    format!(" 메모{} {},{}\"{text}\"", *place as u8 + 1, id(*actor), other.map_or("", id))
                }
                Event::Activate(a) => format!(" +{}", id(*a)),
                Event::Deactivate(a) => format!(" -{}", id(*a)),
                Event::Number { start, step } => format!(" 번호 {start} {step}"),
                Event::NumberOff => " 번호 끔".into(),
                Event::Open { block, text } => format!(" {}\"{text}\"{{", block.name()),
                Event::Section(text) => format!(" }}\"{text}\"{{"),
                Event::End => " }".into(),
            };
        }
        b += &format!(" | \"{}\" acc={}/{}", r.head.title.text, r.head.acc_title.text, r.head.acc_descr.text);
        Ok((b, r))
    }

    /// sequence_test.go TestJudgeBoundaryProperties 의 원문
    #[test]
    fn judge_answers() {
        crate::judge::check("sequence", read);
    }

    #[test]
    #[ignore = "JUDGE_DIR 가 필요"]
    fn judge_answers_in_dir() {
        crate::judge::check_all("sequence", read);
    }
}
