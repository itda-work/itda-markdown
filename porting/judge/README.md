# 그림 읽개의 정답

ER·상태도·클래스도·순서도의 Go 시험 `TestJudgeBoundaryProperties` 는 씨를 고정한 무작위 원문을, 원본 문법을 따로 쓴 판정기와 Go 읽개로 견준다.
여기에는 그 원문 가운데 고른 것과 Go 읽개의 답이 있다. Rust 에는 판정기를 옮기지 않았다 — Rust 읽개는 이 답과 견준다.
Go 시험이 만들고, 손으로 고치지 않는다.

- 만들기: `just judge`. Go 읽개나 생성기가 바뀌면 다시 만든다. 낡으면 `TestJudgeBoundaryProperties` 가 실패한다.
- 견주기: Rust 쪽은 `crates/diagram/src/judge.rs`(종류마다 모듈 안 시험 `judge_answers`).
- 고르지 않은 원문까지 견주기: `just judge-all <저장소 밖 폴더>`(77,000개).

한 줄이 원문 하나다.

| 칸 | 뜻 |
|---|---|
| `src` | 원문 |
| `line`·`msg` | 거부한 원문의 줄 번호와 오류 문구 |
| `value` | 받은 원문에서 읽은 값 — Go 시험의 `summary` 가 적는 글. 상태도의 갈래와 합류는 「막대」 로 적고, 클래스도의 가시성 칸은 비운다(글의 첫 글자에 있다) |
| `caption`·`issues` | 받은 원문의 캡션과 경고 |

좌표는 없다. 고르는 규칙은 `diagram/policytest/judge.go` 의 `features` 다 — 받은 원문·거부한 원문마다 엔티티, 낱말, 이웃한 기호 둘, 한글 밖의 글자, 오류 문구의
꼴이 새로 나오면 몇 개까지 고른다. 그리지 않고 읽기만 하는 시험(`TestParseStatements` 등)의 원문은 고르지 않고 모두 싣는다 — 경계 표본
(`porting/edges`)의 `edge:read:` 줄에서 읽는다(`AddReads`).
