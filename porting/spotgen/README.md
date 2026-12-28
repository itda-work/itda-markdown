# 자리 찾기 표본

편집기가 원문을 고칠 자리를 정하는 함수(`mdoc` 의 `InsertSpotAt`·`InsertFitsAt`·`InsertText`·`ReplaceFitsAt`·`TabPasteSpot`·`TabBlockAt`·`TabTable`·`TopBlockAt`·`NotesAt`·`NoteSlotAt`·`EscapeCell`)를 글의 모든 줄에서 불러, Go 판의 결과로 `crates/mdoc` 를 견준다. 손으로 고치는 것은 `.go` 와 이 글뿐이고 `samples.tsv` 는 도구가 만든다.

```sh
just spot-samples            # samples.tsv 를 다시 만든다
just spot-check              # 큰 글까지 두 판을 samples.tsv 와 견준다
just spot-fuzz 7 20000 /tmp/f    # 씨 7 로 고친 글 2만 개를 만들어 두 판을 견준다(폴더는 저장소 밖, 미리 만든다)
```

큰 글을 뺀 나머지는 `go test ./porting/spotgen` 과 `just rs-test`(`crates/mdoc/src/spot_samples.rs`)가 견준다.

## samples.tsv

입력은 `porting/samples` 의 표본 가운데 글을 받는 함수(`main.go` 의 `inputFuncs`)의 글과 `edges.go` 의 경계 글이다. 같은 글은 한 번만 적는다. 한 줄이 입력 하나이고 칸은 탭으로 나눈다.

| 칸 | 내용 |
|---|---|
| 1 | `mdoc.<함수>/<id>`(표본의 id) 또는 `edge:<번호>` |
| 2 | 글 그대로의 지문 |
| 3 | 줄 끝을 모두 CRLF 로 바꾼 글의 지문 |
| 4 | 끝의 줄바꿈을 모두 뗀 글의 지문 |
| 5 | 머리말(`title: t`)을 앞에 붙인 글의 지문 |
| 6 | `edge:` 줄만: 글(base64) |

지문은 `dump.go` 의 `dump` 가 낸 글의 FNV-1a 64 다. -1 번 줄부터 줄 수 + 2 번 줄까지 함수를 부른 결과를 한 줄에 하나씩 적은 것이고, `spot_samples.rs` 의 `dump` 가 같은 글을 낸다. Go 가 죽은 글은 `panic` 이고, 정답이 없으므로 Rust 쪽 시험은 그런 글이 하나라도 있으면 실패한다.

줄 수와 바이트 수의 곱이 10만을 넘는 큰 글은 3~5 칸이 `-` 이고, `just spot-check` 만 견준다. 줄마다 글 전체를 다시 파싱해 오래 걸린다.

다른 글이 나오면 Rust 쪽 시험이 그 글과 결과를 임시 폴더에 적고 자리를 알린다. Go 의 결과는 이렇게 본다.

```sh
go run ./porting/spotgen show 글.md
```
