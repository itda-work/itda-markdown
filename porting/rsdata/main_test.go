package main

import (
	"os"
	"testing"
)

// 적어 둔 표가 지금 Go 와 chroma 에서 뽑은 것과 같다. 다르면 just rs-data 를 다시 돌린다.
func TestDataIsFresh(t *testing.T) {
	for path, want := range map[string]string{
		"../../crates/texmath/src/tables.rs":   xmlTables(),
		"../../crates/highlight/src/rules.txt": chromaRules(),
	} {
		got, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if string(got) != want {
			t.Errorf("%s 가 낡았다 — just rs-data", path)
		}
	}
}

// 견줄 글이 지금 견본·표본에서 모은 것과 같다. 다르면 just rs-lexers 를 다시 돌린다.
func TestInputsAreFresh(t *testing.T) {
	want, err := lexInputs("../samples")
	if err != nil {
		t.Fatal(err)
	}
	got, err := readInputs("../lexers/inputs.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	if len(got) != len(want) {
		t.Fatalf("글 수 %d, 지금은 %d — just rs-lexers", len(got), len(want))
	}
	for i := range got {
		if got[i] != want[i] {
			t.Fatalf("%d 째 글이 다르다(%s) — just rs-lexers", i, want[i].Name)
		}
	}
}
