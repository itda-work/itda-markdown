//! `:::` 컨테이너의 이름 검사. 모르는 이름도 `<div class="이름">` 으로 나가 안의 글이 그대로 보이므로, 노트 이름의 오타
//! (:::note)는 감추려던 글을 본문에 낸다. 그래서 unknown-container 의 심각도는 error 다. 발표자 노트의 오타(:::speakr)는 이 검사가 아니라
//! speaker-exposed 가 알리고 본문을 닫는다(speakerexposed.rs) — 아는 이름을 받지 않은 렌더에서도 그렇다.
//!
//! 이 크레이트는 테마를 모른다. 아는 이름은 부르는 쪽이 `Options::container_names` 로 넘긴다.

use std::collections::HashSet;

use crate::gotext::cat;
use crate::later::typo_suggest_in;
use crate::mdoc::{WARN_SPEAKER_EXPOSED, WARN_UNKNOWN_CONTAINER, Warning};
use crate::nodes::Container;
use crate::state::State;

/// 문법의 `:::` 컨테이너 이름이다 — 안내서의 컨테이너 표(spec/markdown.md 6장)와 같은 차례.
pub const CONTAINER_NAMES: [&str; 20] = [
    "center",
    "right",
    "columns",
    "column",
    "box",
    "lead",
    "keep",
    "signature",
    "approval",
    "chart",
    "kpi",
    "incremental",
    "nonincremental",
    "notes",
    "speaker",
    "decisions",
    "actions",
    "steps",
    "result",
    "todos",
];

/// 한 문서에서 가까운 이름을 찾아 보는 모르는 이름의 수다. 이름 하나를 아는 이름 수백 개와 견주므로 서로 다른 모르는 이름이 끝없이
/// 이어지는 글에서 렌더가 느려지지 않게 한다. 넘는 이름은 경고만 내고 짚지 않는다.
const MAX_NAME_HINTS: usize = 100;

impl State {
    /// 여는 줄 line 의 컨테이너 n 이 아는 이름인지 본다(container.rs `open`). 이름이 있으면 이름만, 이름 없이 {.a .b} 만 있으면
    /// 그 class 를 모두 본다. 파서가 연 컨테이너만 지나므로 코드·HTML 주석 안의 ::: 는 보지 않는다. 발표자 노트의 여는 줄(이름을 잘못
    /// 적은 것 포함)이면 문구에 이름을 옮기지 않는다.
    pub(crate) fn check_container_name(&mut self, n: &Container, line: usize) {
        let opts = self.opts.clone();
        let Some(known) = &opts.container_names else { return };
        let (open, end, names) = if n.name.is_empty() {
            ("::: {.", "}", n.attrs.classes.iter().map(String::as_bytes).collect())
        } else {
            (":::", "", vec![n.name.as_slice()])
        };
        let quiet = n.speaker || self.missed_speaker(n);
        for name in names {
            if known.iter().any(|k| k.as_bytes() == name) {
                continue;
            }
            let msg = if quiet {
                cat!["발표자 노트의 여는 줄에 모르는 컨테이너 이름이 있음 — speaker 만 적는다"]
            } else {
                cat![open, name, end, " 는 모르는 컨테이너 이름 — ", self.container_name_hint(known, name)]
            };
            self.warn(line, WARN_UNKNOWN_CONTAINER, msg);
        }
    }

    /// 모르는 이름 name 의 경고에 붙일 말이다 — 가까운 이름이 있으면 그 이름.
    fn container_name_hint(&mut self, known: &[String], name: &[u8]) -> String {
        if let Some(hint) = self.name_hints.get(name) {
            return hint.clone();
        }
        let mut hint = String::from("문법에도 테마에도 없어 모양 없는 상자로 그림");
        if self.name_hints.len() >= MAX_NAME_HINTS {
            return hint;
        }
        if let Some(s) = std::str::from_utf8(name).ok().and_then(|n| typo_suggest_in(known, str::to_owned, n)) {
            hint = format!("{s} 의 오타?");
        }
        self.name_hints.insert(name.to_vec(), hint.clone());
        hint
    }
}

/// speaker-exposed 가 난 줄의 unknown-container 를 뺀다 — 같은 줄을 두 번 알리지 않는다.
pub(crate) fn drop_exposed_names(ws: &mut Vec<Warning>) {
    let exposed: HashSet<usize> = ws.iter().filter(|w| w.code == WARN_SPEAKER_EXPOSED).map(|w| w.line).collect();
    ws.retain(|w| w.code != WARN_UNKNOWN_CONTAINER || !exposed.contains(&w.line));
}
