# 무작위 흐름도의 지문

씨를 고정해 지어낸 흐름도 300개의 원문과, 그것을 그린 SVG 의 지문이다. 원문은 지운 Go 판의 시험이 지었다(태그 `go-final` 의
`diagram/flowchart`). 답은 `just record` 가 다시 쓴다(`../README.md`). 견주는 시험은 `crates/diagram/tests/samples.rs` 의 `corpus` 다.

한 줄이 그림 하나다. `src` 는 원문, `svg` 는 SVG 의 FNV-1a 64비트 지문(16진수 16자리)이다.
