package flowchart

import (
	"bytes"
	"encoding/json"
	"fmt"
	"hash/fnv"
	"math/rand"
	"os"
	"path/filepath"
	"testing"
)

// TestCorpusHash 의 그림 300개를 원문과 그린 결과의 지문으로 적은 것이 porting/corpus 의 것과 같다. Rust 판은 Go 의 난수를 다시 내지 않고
// 이 원문을 그려 지문을 견준다(crates/diagram/tests/samples.rs corpus). ITDA_CORPUS=make 면 다시 적는다.
func TestCorpusAnswers(t *testing.T) {
	rng := rand.New(rand.NewSource(2026)) // TestCorpusHash 와 같은 씨와 차례
	var out bytes.Buffer
	enc := json.NewEncoder(&out)
	enc.SetEscapeHTML(false)
	for i := range 300 {
		src := randGraph(rng, 2+rng.Intn(25), rng.Intn(40), i%2 == 0)
		r, err := Render(src)
		if err != nil {
			t.Fatal(err)
		}
		h := fnv.New64a()
		h.Write([]byte(r.SVG))
		if err := enc.Encode(struct {
			Src string `json:"src"`
			SVG string `json:"svg"`
		}{src, fmt.Sprintf("%016x", h.Sum64())}); err != nil {
			t.Fatal(err)
		}
	}
	path := filepath.Join("..", "..", "porting", "corpus", "flowchart.jsonl")
	if os.Getenv("ITDA_CORPUS") == "make" {
		if err := os.WriteFile(path, out.Bytes(), 0o644); err != nil {
			t.Fatal(err)
		}
		return
	}
	want, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(want, out.Bytes()) {
		t.Errorf("%s 가 지금 답과 다름 — just corpus 로 다시 만든다", path)
	}
}
