# yaml.v3 과 다른 점

`crates/yaml` 은 `gopkg.in/yaml.v3` v3.0.1 가운데 이 저장소가 쓰는 만큼을 옮긴 것이다. 답은 `porting/edges` 의 `yaml.Unmarshal`(노드·주석·
스칼라 값·다시 쓴 글)과 `diagram.ParseFrontmatter`(오류 글) 표본으로 견준다.

| yaml.v3 | 자리 |
|---|---|
| `readerc.go`·`scannerc.go`·`parserc.go`·`yamlh.go`·`yamlprivateh.go`, `decode.go` 의 `parser` | `src/lib.rs` |
| `resolve.go`, `decode.go` 의 `scalar` 가운데 참·거짓·정수·소수 | `src/resolve.rs` |
| `encode.go` 의 `node`, `emitterc.go` | `src/emit.rs` |

- 노드는 포인터 대신 `Doc::nodes` 의 차례로 가리킨다. 여러 글의 노드는 `Doc::append` 로 하나에 잇는다. 첫 문서만 읽는다.
- 문서 노드가 없다. 그래서 문서 노드에 붙는 머리·꼬리 주석은 버린다.
- 구조체·지도로 풀기와 병합 키(`<<`) 풀기는 없다. 저장소의 Go 판은 `yaml.Node` 만 읽는다. `<<` 도 보통 키로 남는다.
- `Node::decode_bool`·`decode_int`·`decode_float` 은 스칼라에만 뜻이 있다. 별칭을 따라가지 않는다.
- 쓰기는 읽개에서 온 노드를 기본 설정(들여쓰기 4칸, 줄 접기 없음)으로 쓰는 것만 있다. 손으로 지은 노드의 오류 갈래는 없다.
- 흐름 목록 안의 `[키: ]` 처럼 값이 빈 쌍에서 그 빈 값의 줄이 드물게 다르다. yaml.v3 의 `yaml_parser_parse_flow_sequence_entry_mapping_value` 는
  이미 버린 토큰의 포인터로 줄을 읽어, 그 사이 토큰 큐가 당겨지면 뒤 토큰의 줄이 나온다. 큐가 언제 당겨지는지는 Go 가 slice 를 늘리는 크기에
  달려 있어 옮기지 않았고, 여기서는 늘 `:` 의 줄이다. 머리말은 목록 안 노드의 줄을 쓰지 않아 답은 같다. 견주기(`just meta-fuzz`)는 이 줄만 빼고 수를
  센다. 중괄호로 적은 `[{키: }]` 의 줄은 빼지 않고 견준다.
- Go 가 읽기 버퍼 밖을 봐서 panic 할 수 있는 입력에서는 panic 하지 않고 0 바이트로 본다. 그런 입력은 찾지 못했다(미검증).
