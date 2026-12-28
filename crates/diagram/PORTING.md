# Go `diagram/` 과의 대응

Go 판을 교체할 때까지 두는 문서다. 출력(SVG·캡션·설명·경고·오류)은 Go 와 같다 — `tests/samples.rs` 가 `porting/samples`(시험·문서에서 거둔 입력)와
`porting/edges`(경계를 겨눈 입력)의 표본과 견준다. 만든 표(`src/unicode/tables.rs`·`src/classdiag/names.rs`)는 `go test ./porting/edgegen` 이
생성기(`gen/`)를 다시 돌려 견준다.

## 다르게 둔 것

- 공개 함수의 글은 UTF-8(`&str`)이다. 그림 원문만 바이트로 받고, Go 처럼 잘못된 바이트의 묶음을 U+FFFD 하나로 바꾼 뒤 읽는다
  (`unicode::to_valid`). 그래서 「UTF-8 이 아닌 글」 을 받은 공통 함수의 Go 답(예: `XMLProblem` 의 글자 번호 없는 문구)은 없다.
- (값, 까닭) 두 글을 돌려주던 함수(`Label`·`Caption`·`AccValue` …)는 `Result` 다. 문구는 같다.
- `wrap_label` 에 음수 너비를 주면 글자마다 나눈다. Go 는 panic 한다. 그림은 음수 너비를 주지 않는다.
- 정규식은 `regex` 크레이트이고 글자 범주는 Go 와 같은 판의 표로 바꿔 넣는다(`src/re.rs`).

## Go 시험

처리는 셋이다. 옮김 = 뜻이 같은 Rust 시험이 있다. 표본 = `tests/samples.rs` 가 그 시험이 부른 `Render`·`Layout` 의 답을 견준다.
옮기지 않음 = 까닭을 적는다. 「빠짐」 은 `porting/samples/tests.tsv` 에서 상한을 넘어 고르지 않은 `Render`·`Layout` 입력의 수(고르지 않음/전체)다.
공통 함수(`Label`·`EncodeEntities` …)는 시험마다 60개까지만 골랐다 — 수는 `tests.tsv` 에 있다.

Rust 시험의 자리: 파일 이름만 적은 것은 `tests/`, `src/` 로 시작하면 모듈 안이다.

### 공통과 배치

| Go 시험 | 처리 | Rust 시험·빠짐·까닭 |
|---|---|---|
| `policy_test.go` TestPolicyOddSpaceDefense | 옮김 | `src/policy.rs` odd_space_defense |
| 〃 TestPolicyC1Range | 옮김 | `src/policy.rs` c1_range |
| `c1observe_test.go` TestC1ObserveTable | 옮기지 않음 | Go 시험의 표와 명세의 표를 견주는 시험이라 그리는 코드를 보지 않는다 |
| `layered` TestRandomProperties | 옮김 | `layered.rs` random_properties. 빠짐 465/474 |
| 〃 TestExtremes | 옮김 | `layered.rs` extremes. 빠짐 32/40 |
| 〃 TestCustomClip | 옮김 | `layered.rs` custom_clip. 빠짐 36/40 |
| 〃 TestMaxPoints | 옮김 | `layered.rs` max_points. 빠짐 1/3 |
| 〃 TestTime | 일부 옮김 | 점 상한 바로 밑의 입력만 `layered.rs` max_points 에. 시간은 재지 않는다. 빠짐 7/8 |
| 〃 TestLabelSize | 옮김 | `layered.rs` parts, 표본 |
| 〃 TestClipRect·TestBasis | 표본 | 빠짐 없음 |

### 종류마다 같은 이름의 시험

| Go 시험 | 처리 | Rust 시험·까닭 |
|---|---|---|
| TestEntityPolicyTable | 옮김 | `policy.rs` entities·raw_fragments |
| TestAriaLabelTab | 옮김 | `policy.rs` aria_tabs |
| TestWrapOutput | 옮김 | `policy.rs` wraps |
| TestC1Policy | 옮김 | `policy.rs` c1_controls |
| TestOddSpacePolicy(상태도에는 없음) | 옮김 | `policy.rs` odd_spaces |
| TestGateCoversAllText | 옮김 | 종류마다 모듈 안 gate_covers_text |
| TestLimits | 옮김 | `limits.rs` flowcharts·timelines·sequences·ers·states·classes·gantts, 원문 크기는 source_size |
| TestLayoutProperties | 옮김 | 흐름도·ER·상태도·클래스도는 모듈 안 layout_properties, 타임라인·순서도·간트는 `layout.rs`(아래 「줄인 것」) |
| TestDeterminism·TestDeterministic | 표본 | 시험 도구(`tests/common` draws)도 그릴 때마다 두 번 그려 견준다. 여러 고루틴에서 그리기는 옮기지 않았다. 빠짐: 클래스도 28/30, ER 55/60, 흐름도 27/30, 상태도 50/60, 나머지 없음 |
| TestParseStatements | 표본 | 빠짐: 순서도 72/109, 타임라인 14/60, 간트 9/38, 나머지 없음 |
| TestIgnoredLines·TestParseIgnored·TestDirectiveLines·TestCommentLines | 표본 | 빠짐 없음 |
| TestReviewR1 … TestReviewR6 | 표본 | 빠짐 없음 |
| TestClassCollisions | 표본 | SVG 는 표본이 견준다. `web/*.css` 의 선택자와 겹치는지는 옮기지 않았다 — CSS 는 이 크레이트에 없다 |
| TestJudgeBoundaryProperties(순서도·ER·상태도·클래스도) | 옮기지 않음 | 원본 문법을 따로 쓴 판정기와 Go 파서를 견주는 시험이다. 표본에는 공통 함수의 입력만 있고 `Render` 의 입력은 없다. 아래 「한 번 견준 것」 이 이 시험의 원문도 그려 견주었다 |

### 한 종류에만 있는 시험

| Go 시험 | 처리 | Rust 시험·빠짐·까닭 |
|---|---|---|
| 흐름도 TestSyntaxEdges·TestSyntaxShapes·TestSyntaxStructure | 옮김 | `src/flowchart/tests.rs` syntax_edges·syntax_shapes·syntax_structure |
| 흐름도 TestUnsupported·TestClusterEdges·TestFrontmatterYAML·TestXMLChars·TestC1Reproduction | 표본 | 빠짐 없음 |
| 흐름도 TestRoundClip | 옮김 | `src/flowchart/layout.rs` round_clip |
| 흐름도 TestSelfLoops | 옮김 | `src/flowchart/tests.rs` self_loops |
| 흐름도 TestBounded | 옮김 | `limits.rs` flowcharts_bounded. 시간은 재지 않는다. 빠짐 9/12 |
| 흐름도 TestSVGAllowlist | 옮김 | `policy.rs` escapes, 허용 목록은 시험 도구가 SVG 를 읽을 때마다 본다. 빠짐 95/101 |
| 흐름도 TestRandomXMLValid | 옮김 | `layout.rs` risky_characters(일곱 종류). 빠짐 2926/3000 |
| 흐름도 FuzzRender | 옮김 | `layout.rs` mutated_sources(일곱 종류, 씨를 고정한 무작위). 빠짐 16/34 |
| 흐름도 TestCorpusHash | 표본 | 무작위 원문 300개의 해시 하나를 고정하는 시험이다. 해시는 옮기지 않았다. 빠짐 294/300 |
| 흐름도·간트 TestPreprocessBoundary, 간트 TestAxisFormatHashSemicolon | 옮김 | `policy.rs` preprocess_boundary |
| 순서도 TestHashBoundary, 타임라인 TestHashBoundaryProperties | 옮김 | `policy.rs` hash_boundary. 빠짐 332/381, 320/394 |
| 간트 TestInclusiveEnd·TestAfterUntil·TestMilestone | 옮김 | `src/gantt/mod.rs` inclusive_end·after_until·milestone_middle |
| 간트 TestExtremeDates | 옮김 | `layout.rs` gantt_extreme_dates(아래 「줄인 것」). 빠짐 573/587 |
| 간트 TestParseUnsupported·TestSVGShape·TestExcludes·TestTickLadder | 표본 | 빠짐 없음 |
| ER·상태도·클래스도 TestSVGEscapeAndElements | 옮김 | `policy.rs` escapes |
| 상태도 TestEntityNumericRange | 옮김 | `src/policy.rs` entity_numeric_range |
| 상태도 TestCaptionOutput·TestCaptionPolicy | 옮김 | `policy.rs` captions |
| 상태도 TestAccAndWrapSVG | 표본 | 빠짐 없음 |
| 상태도 TestGateMatchesFieldChecks, 클래스도 TestGateLines | 옮기지 않음 | 읽은 구조의 글자를 바꿔 끼워 관문의 줄 번호를 본다. Rust 는 어느 글이 관문을 지나는지만 본다(gate_covers_text) |
| 클래스도 TestBoxShape·TestEmptySTR | 표본 | 빠짐 없음 |
| 클래스도 TestGenericTitleOutput | 표본 | 빠짐 없음 |

### 줄인 것

- 순서도 TestLayoutProperties: 배치 구조체를 보는 「활성 막대의 참여자·조건 글의 제 묶음」 은 옮기지 않았다. Rust 시험은 SVG 만 본다.
- 간트 TestExtremeDates: 「눈금이 간격 경계에 선다」 는 옮기지 않았다. 눈금 값은 TestTickLadder 의 표본이 견준다.
- 시간 상한은 어느 시험에서도 재지 않는다.

### 한 번 견준 것

저장소에 넣지 않은, 되풀이되지 않는 견주기다(옮길 때 한 번 돌렸다).

- 종류마다의 Go 시험이 읽개에 넘긴 원문 87,734개(TestJudgeBoundaryProperties 의 원문을 포함)를 두 판의 `Render` 로 그려
  SVG·캡션·설명·경고·오류를 견주었다. 다른 것이 없었다. 원문 크기 상한을 넘는 입력은 읽개에 닿지 않아 여기에 없다.
- `samplegen make -max 1000000 -bytes 1000000000` 의 그림 함수 표본 20,163개도 모두 같았다. 여기서도 빠진 `Render`·`Layout` 입력은 TestTime 의
  하나이고, 공통 함수는 시험마다 60개까지다.

## YAML

`src/yaml.rs` 는 yaml.v3 v3.0.1 의 읽개·훑개·파서와 노드 만들기를 옮긴 것이다. 그림의 frontmatter 가 쓰는 만큼만 있다.

- 오류 문구는 저마다 `porting/edges` 의 표본에 한 번은 나온다(`tests/samples.rs` 의 `yaml_messages` 가 센다). 입력으로 닿지 않는 문구와 까닭은
  그 시험의 `UNREACHED` 에 있다.
- 첫 문서의 노드(종류·값·`!!null` 인지·줄·자식·별칭)만 만든다. 구조체·지도로 풀기, 수·날짜·불 태그 풀이, 병합 키(`<<`), 쓰기는 없다.
- 주석은 버린다. 다만 주석의 자리가 오류의 줄 번호를 바꾸므로 읽는 차례는 그대로다.
- 입력은 UTF-8 이다. UTF-16 과 잘못된 UTF-8 을 읽는 갈래는 없다(그림은 frontmatter 를 읽기 전에 UTF-8 로 바꾼다).
- Go 가 읽기 버퍼 밖을 봐서 panic 할 수 있는 입력에서는 panic 하지 않고 0 바이트로 본다. 그런 입력은 찾지 못했다(미검증).
