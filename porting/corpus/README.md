# 무작위 흐름도의 지문

Go 시험 `TestCorpusHash`(`diagram/flowchart`)는 씨를 고정한 무작위 흐름도 300개를 그려 해시 하나로 견준다. Rust 의 난수는 Go 와 달라서,
여기에 그 원문 300개와 Go 판이 그린 SVG 의 지문을 두고 Rust 판이 같은 원문을 그려 견준다. Go 시험이 만들고, 손으로 고치지 않는다.

- 만들기: `just corpus`. 낡으면 `TestCorpusAnswers` 가 실패한다.
- 견주기: Rust 쪽은 `crates/diagram/tests/samples.rs` 의 `corpus`.

한 줄이 그림 하나다. `src` 는 원문, `svg` 는 SVG 의 FNV-1a 64비트 지문(16진수 16자리)이다.
