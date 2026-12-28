//! 수식 구분자 찾기(1.10). 규칙은 이 파일 하나에 있다 — 글 안 수식(`$…$`·`$$…$$`)과 줄 머리 블록(`$$` 줄)이 같은 [`TexScanner`] 를 쓴다.
//!
//! `TexScanner` 의 상태는 셋뿐이다: `\text{…}` 의 괄호 깊이(text), TeX 주석 안인지(comment), 그리고 글자를 짝으로 먹는 이스케이프.
//! 글자 하나(또는 짝)를 읽으면 그 뜻을 [`TexTok`] 하나로 돌려준다:
//!
//! ```text
//! 읽은 것                  상태 바꿈                         뜻(text = 0)       뜻(text > 0)
//! \ + 글자 하나             \text{ 면 text = 1(주석 밖일 때만)   글자               글자
//! % (이스케이프 아님)        comment = 참(줄 끝까지)              글자               글자
//! { · }                    text 안이고 주석 밖이면 깊이 ±1      글자               글자
//! 공백·탭·줄바꿈             —                                 공백               글자
//! $                        —                                 구분자 후보         글자
//! ```
//!
//! 주석은 명령·괄호의 뜻만 없앤다: 주석 안의 `\text{` 는 깊이를 바꾸지 않고, 이미 열린 `\text{…}` 안이면 주석 안의 `$` 도 글자다.
//! `\text` 밖에서는 주석 안의 `$` 도 구분자 후보다 — Pandoc 은 TeX 주석을 모르고 `$` 로 닫는다(주석은 Temml 이 읽는다).
//! 그 밖의 Pandoc 규칙(여는 `$` 뒤·닫는 `$` 앞 공백, 닫는 `$` 뒤 숫자, `\text{…}` 안의 `$`)은 파서가 이 뜻을 보고 정한다.
//!
//! 읽기는 [`MathCursor`] 하나가 한다: 줄 넘김과 전진이 모두 `next` 를 지나고, 지난 바이트는 모두 `read` 에 더해진다 —
//! 실패한 시도의 비용(예산)을 빠뜨리는 길이 구조상 없다.

use std::borrow::Cow;

use goldmark::ast::{NodeId, Tree};
use goldmark::parser::Context;
use goldmark::text::{BlockReader, Reader, Segment};

use crate::gotext::{cat, trim_space};
use crate::math::{MathInlineParser, clip_lost};
use crate::mdoc::WARN_MATH;
use crate::state::State;

pub(crate) fn is_space_byte(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TexTok {
    /// 수식 글자
    Char,
    /// \text 밖의 공백 — "공백 바로 뒤의 $ 는 닫지 못한다"
    Space,
    /// \text 밖의 이스케이프하지 않은 $ — 구분자 후보
    Dollar,
}

#[derive(Debug, Default)]
pub(crate) struct TexScanner {
    /// \text{ 안의 { 깊이. 0 이면 수식 안
    pub text: usize,
    /// % 주석 안(줄 끝까지)
    pub comment: bool,
    /// 지금 열린 \text{…} 안에서 짝 없는 } 를 처음 가린 주석 % 의 줄 안 자리다(그 \text 가 닫히면 지운다).
    /// 주석이 아니었으면 \text 의 깊이를 줄였을 } 가 주석 안에 있으면 \text 가 열린 채로 남고, 그 안의 $ 는 글자라 수식이 닫히지
    /// 않을 수 있다. 표의 상태 바꿈에는 들지 않는다 — 기록만 한다.
    pub text_pct: Option<usize>,
    /// 지금 주석을 연 % 의 줄 안 자리(후보 — 그 주석이 } 를 가리면 text_pct 가 된다)
    pct_cand: usize,
    /// 그 주석 안에서 짝이 맞는 } 를 기다리는 { 의 수 — 이것이 0 일 때의 } 만 \text 의 } 를 가린다
    pct_hidden: usize,
}

impl TexScanner {
    /// 줄이 바뀔 때 부른다 — 주석은 줄 끝에서 끝난다.
    pub fn newline(&mut self) {
        self.comment = false;
    }

    /// line[i] 에서 글자 하나(이스케이프면 짝)를 읽고 다음 자리와 뜻을 돌려준다. 위 표가 전부다.
    pub fn step(&mut self, line: &[u8], i: usize) -> (usize, TexTok) {
        let c = line[i];
        if c == b'\\' {
            if !self.comment && self.text == 0 && line[i + 1..].starts_with(b"text{") {
                self.text = 1;
                return (i + 6, TexTok::Char);
            }
            return ((i + 2).min(line.len()), TexTok::Char);
        }
        if c == b'%' && !self.comment {
            self.comment = true;
            // 주석은 이 % 로만 시작하므로 줄이 바뀔 때 따로 지우지 않아도 된다
            (self.pct_cand, self.pct_hidden) = (i, 0);
            return (i + 1, TexTok::Char);
        }
        if self.text > 0 {
            match (self.comment, c) {
                // 기록만 — text·comment 는 그대로
                (true, b'{') => self.pct_hidden += 1,
                (true, b'}') if self.pct_hidden > 0 => self.pct_hidden -= 1,
                (true, b'}') => {
                    self.text_pct.get_or_insert(self.pct_cand);
                }
                (false, b'{') => self.text += 1,
                (false, b'}') => {
                    self.text -= 1;
                    if self.text == 0 {
                        self.text_pct = None; // 그 \text 가 닫혔다 — 그 안의 % 는 이제 까닭이 아니다(기록만, 판정은 그대로)
                    }
                }
                _ => {}
            }
            return (i + 1, TexTok::Char);
        }
        let tok = match c {
            c if is_space_byte(c) => TexTok::Space,
            b'$' => TexTok::Dollar,
            _ => TexTok::Char,
        };
        (i + 1, tok)
    }
}

/// 글 안 수식 하나를 찾는 동안 문단의 줄을 읽는다. 모든 전진이 `take` 를 지나 `read` 가 실제로 읽은 바이트다.
struct MathCursor<'r, 'a> {
    block: &'r mut BlockReader<'a>,
    line: Cow<'a, [u8]>,
    seg: Segment,
    /// line 안의 자리
    i: usize,
    read: usize,
    sc: TexScanner,
    /// sc.text_pct 의 % 의 원문 자리와 그 줄의 나머지다(sc.text_pct 가 있을 때만 — 그 % 와 가린 } 는 같은 줄).
    pct: (isize, Vec<u8>),
}

impl MathCursor<'_, '_> {
    /// n 바이트를 지난다(같은 줄 안).
    fn take(&mut self, n: usize) {
        self.i += n;
        self.read += n;
    }

    /// 토큰 하나를 읽어 `tex` 에 붙일 자리와 함께 낸다. 줄이 끝나면 다음 줄로 넘어가고, 문단이 끝나면 `None`.
    fn next(&mut self) -> Option<(TexTok, std::ops::Range<usize>)> {
        while self.i >= self.line.len() {
            self.block.advance_line();
            let (line, seg) = self.block.peek_line();
            (self.line, self.seg) = (line?, seg);
            self.i = 0;
            self.sc.newline();
        }
        let had = self.sc.text_pct.is_some();
        let (n, tok) = self.sc.step(&self.line, self.i);
        if let Some(at) = self.sc.text_pct.filter(|_| !had) {
            self.pct = (self.seg.start + at as isize, self.line[at..].to_vec());
        }
        let from = self.i;
        self.take(n - from);
        Some((tok, from..n))
    }

    /// 다음 바이트를 읽지 않고 본다(같은 줄 안만 — 닫는 $$ 의 둘째 $, 닫는 $ 뒤의 숫자).
    fn peek(&self) -> Option<u8> {
        self.line.get(self.i).copied()
    }
}

// 탐색 예산. 닫히지 않는 $ 는 문단 끝까지 읽고 실패한다 — $ 가 많은 문단에서 매번 그러면 이차 시간이다.
// 실패한 시도가 읽은 바이트(MathCursor.read — 공백도, 줄 넘김도)를 문단마다 모아 예산(64KB + 문단 길이의 4배)을 넘으면
// 그 문단의 뒤의 $ 는 글자로 둔다(경고 한 번). 시도 하나도 남은 예산을 넘으면 그 자리에서 멈춘다(긴 공백 한가운데라도).
// 시도를 수식 길이 상한(4000바이트)에서 끊지는 않는다 — 닫힌 긴 수식은 수식 노드가 되어 그릴 때 원문 + 길이 경고다.
// 성공한 시도는 읽은 글을 소비하므로 세지 않는다 — 모두 합해 문단 길이에 비례한다.
const MATH_SCAN_BASE: isize = 64 << 10;
const MATH_SCAN_PER_BYTE: isize = 4;

impl State {
    fn math_budget(&mut self, tree: &Tree, parent: NodeId) -> isize {
        *self.math_budget.entry(parent).or_insert_with(|| {
            let n: isize = tree[parent].lines.iter().map(Segment::len).sum();
            MATH_SCAN_BASE + MATH_SCAN_PER_BYTE * n
        })
    }

    fn math_spend(&mut self, parent: NodeId, n: usize, line: usize) {
        let rem = self.math_budget.get(&parent).copied().unwrap_or_default();
        let left = rem - n as isize;
        if rem > 0 && left <= 0 {
            self.warn(line, WARN_MATH, "닫히지 않은 $ 가 너무 많아 이 문단의 뒤의 $ 는 수식으로 읽지 않고 글자로 둠");
        }
        self.math_budget.insert(parent, left);
    }

    /// 열린 \text{…} 안의 주석 % 때문에 수식이 닫히지 않아 $ 를 글자로 둘 때 경고한다. 주석이 닫는 } 를 가리면
    /// \text 가 열린 채로 남고 그 안의 $ 는 글자라 닫는 $ 를 찾지 못한다 — 그대로면 「닫히지 않은 $ 는 경고 없이 글자」(금액 규칙)에
    /// 묻혀 아무 말 없이 수식이 사라진다. at 은 % 의 원문 자리(같은 % 를 여러 시도가 지나도 한 번만), rest 는 그 줄의 % 부터다.
    fn text_pct_loss(&mut self, at: isize, rest: &[u8]) {
        if !self.text_pct_warned.insert(at) {
            return;
        }
        let msg = cat![
            "\\text{…} 안의 「",
            clip_lost(rest),
            "」(% 부터 줄 끝)는 TeX 주석이라 닫는 } 를 가려 수식으로 읽지 않고 글자로 둠 — 퍼센트 기호면 \\%"
        ];
        self.warn(self.lines.line(at), WARN_MATH, msg);
    }
}

impl MathInlineParser {
    pub(crate) fn scan(&self, parent: NodeId, block: &mut BlockReader<'_>, cx: &mut Context) -> Option<NodeId> {
        // 앞 글자가 $ 여도 연다 — Pandoc 은 실패한 $ 다음 자리에서 다시 본다($x$$y$ 는 수식 둘, $$}1$ 은 $ + 수식).
        let (line, seg) = block.peek_line();
        let line = line?;
        let display = line.get(1) == Some(&b'$');
        if !display && line.get(1).is_none_or(|&c| is_space_byte(c)) {
            return None; // 여는 $ 뒤가 공백이면 수식이 아니다
        }
        let rem = self.st.borrow_mut().math_budget(&cx.tree, parent);
        if rem <= 0 {
            return None;
        }
        let (saved_line, saved_pos) = block.position();
        let start = seg.start;
        let mut c = MathCursor { block, line, seg, i: 0, read: 0, sc: TexScanner::default(), pct: (0, Vec::new()) };
        c.take(if display { 2 } else { 1 });

        let mut tex = Vec::new();
        let mut after_space = false;
        // 닫혔으면 참. 거짓이면 수식이 아니다
        let mut closed = false;
        while c.read as isize <= rem {
            let Some((tok, at)) = c.next() else { break };
            if tok == TexTok::Dollar {
                if display {
                    if c.peek() == Some(b'$') {
                        if trim_space(&tex).is_empty() {
                            break;
                        }
                        c.take(1);
                        closed = true;
                        break;
                    }
                } else {
                    // 공백 바로 뒤의 $ 는 닫지 못한다 — Pandoc 은 그 자리에서 수식이 아니라고 본다
                    // 닫는 $ 뒤의 숫자 — "$5 와 $6" 의 앞 $ 는 수식이 아니다
                    closed = !after_space && !c.peek().is_some_and(|c| c.is_ascii_digit());
                    break;
                }
            }
            after_space = tok == TexTok::Space;
            tex.extend_from_slice(&c.line[at]);
        }
        if closed {
            let (i, stop) = (c.i as isize, c.seg.start + c.i as isize);
            block.advance(i);
            return Some(self.node(parent, block.source(), (start, stop), &tex, display, cx));
        }
        let (read, pct) = (c.read, c.sc.text_pct.map(|_| c.pct));
        let mut st = self.st.borrow_mut();
        if let Some((at, rest)) = pct {
            // 그 \text 가 닫혔으면 step 이 지웠다 — % 가 까닭이 아니다
            st.text_pct_loss(at, &rest);
        }
        let line = st.lines.line(start);
        st.math_spend(parent, read, line);
        block.set_position(saved_line, saved_pos);
        None
    }
}
