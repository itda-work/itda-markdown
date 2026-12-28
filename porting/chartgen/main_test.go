package main

import (
	"os"
	"path/filepath"
	"testing"
)

// 차트·KPI 의 정답이 지금 Go 판의 답과 바이트까지 같다. 다르면 Go 판이나 표본이 바뀐 것이다 — `just charts` 로 다시 만든다.
func TestCharts(t *testing.T) {
	// 다른 프로세스가 읽는 파일을 시험도 한 번 읽는다 — 그래야 그 파일만 바뀌었을 때 go test 가 캐시한 통과를 다시 내지 않는다
	for _, g := range []string{"../charts/*", "../samples/*.jsonl", "../../mdoc/*.go", "*"} {
		files, err := filepath.Glob(g)
		if err != nil || len(files) == 0 {
			t.Fatalf("%s: 파일이 없음(%v)", g, err)
		}
		for _, f := range files {
			if _, err := os.ReadFile(f); err != nil {
				t.Fatal(err)
			}
		}
	}
	if err := run([]string{"check"}); err != nil {
		t.Fatal(err)
	}
}
