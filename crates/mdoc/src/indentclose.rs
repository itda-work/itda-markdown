//! 들여쓴 닫는 줄. 닫는 `:::` 는 0~3칸 들여쓰기까지만 닫는 줄이다(container.rs `continue_block` 의 w >= 4) — 파싱 규칙은
//! 그대로 두고, 닫히지 않은 컨테이너가 바로 품은 글 블록(문단·목록의 글·들여쓴 코드)에 4칸 이상 들여쓴 콜론 줄이 있으면
//! 그 줄이 닫으려던 줄로 보고 알린다. 목록 바로 뒤에 빈 줄 없이 `:::` 를 쓰면 포매터(Prettier)가 그 줄을 목록 문단의
//! 이어지는 줄로 보고 들여써서 생긴다. 고칠 내용([`Fix`])은 데이터로만 싣는다 — 파일은 화면이 사용자의 확인을 받아 고친다.

use goldmark::ast::{NodeId, NodeKind, NodeType, Tree, Walk, WalkStatus};
use goldmark::util::indent_width;

use crate::container::is_close_line;
use crate::gotext::{cat, trim_left, trim_space};
use crate::mdoc::{WARN_INDENTED_CLOSE, Warning};
use crate::nodes::container;
use crate::state::State;

/// 경고를 없애는 원문 바꿈 하나다: line 줄의 글이 old 와 같으면 그 줄을 new 로 바꾼다(줄 끝 \n 은 둘 다 넣지 않는다 —
/// new 의 \n 은 줄을 하나 더 넣는다는 뜻이다).
#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    pub line: usize,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

/// 줄(줄 끝 \n 없음)이 4칸 이상 들여쓴 닫는 줄 꼴(`^[ \t]+:{3,}[ \t]*$`, 들여쓰기 너비 4 이상)인지다.
/// 너비는 goldmark 처럼 탭을 다음 4칸 자리까지로 센다 — 탭 하나로 들여쓴 줄도 닫지 못한다.
fn indented_close_line(s: &[u8]) -> bool {
    indent_width(s, 0).0 >= 4 && is_close_line(trim_left(s, b" \t"))
}

impl State {
    /// 1부터 센 l 줄의 글이다(줄 끝 \n 없음). 범위 밖이면 빈 글.
    pub(crate) fn src_line(&self, l: usize) -> &[u8] {
        if l < 1 || l > self.lines.count() {
            return b"";
        }
        &self.src[self.lines.start(l)..self.lines.next(l).map_or(self.src.len(), |n| n - 1)]
    }

    /// 닫히지 않은 컨테이너 n 의 들여쓴 닫는 줄 경고를 낸다(container.rs `close`). 후보가 없으면 거짓 — 그때는
    /// 보통의 unclosed-container 경고를 낸다. 후보는 n 이 바로 품은 글 블록의 줄만 본다: 펜스 코드·수식 블록의 줄은 코드다,
    /// 안쪽 컨테이너 안의 줄은 그 컨테이너가(닫혔으면 아예) 맡는다 — 바꾸면 안쪽이 먼저 닫혀 뜻이 달라진다. 여럿이면 첫 줄 하나만
    /// 낸다(고친 뒤 다시 그리면 남은 것이 다시 드러난다).
    pub(crate) fn indented_close(&mut self, tree: &Tree, n: NodeId) -> bool {
        let Some(line) = self.indented_close_at(tree, n) else { return false };
        // 그 줄 뒤에서 이 컨테이너에 들어간 제목(h1~h6, 안쪽 컨테이너 안 것 포함)
        let mut heads = 0;
        let mut w = Walk::new(n);
        let mut status = WalkStatus::Continue;
        while let Some((c, entering)) = w.next(tree, status) {
            status = WalkStatus::Continue;
            if !entering {
                continue;
            }
            if tree.kind(c) == NodeKind::HEADING {
                heads += usize::from(self.block_line(tree, c) > line);
                status = WalkStatus::SkipChildren;
            } else if tree[c].node_type() != NodeType::Block {
                status = WalkStatus::SkipChildren;
            }
        }
        let until = if tree.is(tree.parent(n), NodeKind::DOCUMENT) { "문서 끝까지" } else { "감싼 블록 끝까지" };
        let label = container(tree, n).map(|c| self.label(c)).unwrap_or_default();
        let open = self.lines.line(tree.pos(n));
        let mut msg = cat![
            format!("{line}줄의 `:::` 가 4칸 이상 들여써져 닫는 줄로 읽히지 않음 — {open}줄의 :::"),
            label,
            format!(" 가 {until} 이어짐")
        ];
        if heads > 0 {
            msg.extend(format!("(뒤 제목 {heads}개가 그 안에 들어감)").into_bytes());
        }
        // 의도한 들여쓴 코드·목록 글도 후보가 되므로 조건부로 안내한다
        let fix = self.indented_close_fix(open, line);
        msg.extend_from_slice(
            if fix.is_some() {
                ". 이 줄로 닫으려던 것이라면 「고치기」로 들여쓰기를 줄이고 앞에 빈 줄을 둔다"
            } else {
                ". 이 줄로 닫으려던 것이라면 들여쓰기를 여는 ::: 와 같은 칸으로 줄이고 앞에 빈 줄을 둔다"
            }
            .as_bytes(),
        );
        self.warns.push(Warning { fix, ..Warning::new(line, WARN_INDENTED_CLOSE, msg) });
        true
    }

    fn indented_close_at(&self, tree: &Tree, n: NodeId) -> Option<usize> {
        let mut w = Walk::new(n);
        let mut status = WalkStatus::Continue;
        while let Some((c, entering)) = w.next(tree, status) {
            status = WalkStatus::Continue;
            if !entering || c == n {
                continue;
            }
            // 줄을 보는 것은 글 블록(문단·목록의 글·들여쓴 코드)뿐이다 — 펜스 코드·수식 블록·HTML 블록의 줄은 보지 않는다
            if matches!(tree.kind(c), NodeKind::PARAGRAPH | NodeKind::TEXT_BLOCK | NodeKind::CODE_BLOCK) {
                let mut lines = tree[c].lines.iter().map(|s| self.lines.line(s.start));
                if let Some(l) = lines.find(|&l| indented_close_line(self.src_line(l))) {
                    return Some(l);
                }
                status = WalkStatus::SkipChildren;
            } else if container(tree, c).is_some() || tree[c].node_type() != NodeType::Block {
                status = WalkStatus::SkipChildren;
            }
        }
        None
    }

    /// line 줄을 open 줄에서 연 컨테이너를 닫는 줄로 바꾸는 Fix 다. 넘친 들여쓰기만 지우고 여는 줄의 앞 공백(부모 목록·각주가
    /// 쓰는 들여쓰기)은 그대로 둔다 — 지우면 닫는 줄이 부모 밖으로 나가 부모가 먼저 끝난다. 안전한 접두를 정할 수 없으면 `None`(경고만):
    /// 여는 줄이 공백 뒤 바로 `:` 로 시작하지 않을 때(인용 `>`·목록 기호 `- :::` 처럼 접두가 글자일 때), 그 줄이 여는 줄의 앞 공백
    /// 그대로로 시작하지 않을 때, 접두 뒤 들여쓰기가 4칸이 안 될 때(그런 줄은 이미 닫는 줄이다 — 다른 까닭으로 못 닫은 것).
    fn indented_close_fix(&self, open: usize, line: usize) -> Option<Fix> {
        let open = self.src_line(open);
        let pre = &open[..open.len() - trim_left(open, b" \t").len()];
        if open.get(pre.len()) != Some(&b':') {
            return None;
        }
        let old = self.src_line(line);
        let rest = old.strip_prefix(pre)?;
        if indent_width(rest, indent_width(pre, 0).0).0 < 4 {
            return None;
        }
        let blank = trim_space(self.src_line(line - 1)).is_empty();
        let new = cat![if blank { "" } else { "\n" }, pre, trim_left(rest, b" \t")];
        Some(Fix { line, old: old.to_vec(), new })
    }
}
