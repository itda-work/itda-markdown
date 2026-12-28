package main

import (
	"bytes"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"unicode"
)

// 경계 표본이 지금 Go 판의 답과 바이트까지 같다. 다르면 Go 판이 바뀌었거나 표본이 낡은 것이다.
func TestEdges(t *testing.T) {
	t.Parallel()
	touch(t, "../edges/*", "clusters.go")
	if err := run([]string{"check"}); err != nil {
		t.Fatal(err)
	}
}

// touch 는 다른 프로세스가 읽는 파일을 시험도 한 번 읽는다 — 그래야 그 파일만 바뀌었을 때 go test 가 캐시한 통과를 다시 내지 않는다.
func touch(t *testing.T, globs ...string) {
	t.Helper()
	for _, g := range globs {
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
}

// Rust 판의 만든 표가, 생성기를 지금 다시 돌린 것과 바이트까지 같다.
func TestTables(t *testing.T) {
	t.Parallel()
	root, err := repoRoot()
	if err != nil {
		t.Fatal(err)
	}
	for _, c := range []struct{ gen, table string }{
		{"crates/text-width/gen/gen.go", "crates/text-width/src/tables.rs"},
		{"crates/diagram/gen/unicode.go", "crates/diagram/src/unicode/tables.rs"},
		{"crates/diagram/gen/classdiag.go", "crates/diagram/src/classdiag/names.rs"},
	} {
		t.Run(c.table, func(t *testing.T) {
			t.Parallel()
			touch(t, "../../"+c.gen)
			to := filepath.Join(t.TempDir(), "table.rs")
			cmd := exec.Command("go", "run", c.gen, to)
			cmd.Dir = root
			if out, err := cmd.CombinedOutput(); err != nil {
				t.Fatalf("%s: %v\n%s", c.gen, err, out)
			}
			want, err := os.ReadFile(to)
			if err != nil {
				t.Fatal(err)
			}
			got, err := os.ReadFile(filepath.Join(root, c.table))
			if err != nil {
				t.Fatal(err)
			}
			if bytes.Equal(got, want) {
				return
			}
			a, b := bytes.Split(got, []byte("\n")), bytes.Split(want, []byte("\n"))
			i := 0
			for i < min(len(a), len(b))-1 && bytes.Equal(a[i], b[i]) {
				i++
			}
			t.Errorf("%s 의 %d번째 줄이 만든 것과 다름(지금 Go 의 Unicode %s) — `go run %s` 로 다시 만든다\n저장소 %s\n만든 것 %s",
				c.table, i+1, unicode.Version, c.gen, a[i], b[i])
		})
	}
}

// 표본을 견주는 쪽이 다른 줄·빠진 줄·남는 파일을 알아챈다.
func TestCompare(t *testing.T) {
	want := map[string][]byte{"a.jsonl": []byte("1\n2\n")}
	for _, c := range []struct {
		name  string
		files map[string]string
		ok    bool
	}{
		{"같음", map[string]string{"a.jsonl": "1\n2\n"}, true},
		{"다른 줄", map[string]string{"a.jsonl": "1\n3\n"}, false},
		{"빠진 줄", map[string]string{"a.jsonl": "1\n"}, false},
		{"없는 파일", nil, false},
		{"남는 파일", map[string]string{"a.jsonl": "1\n2\n", "b.jsonl": ""}, false},
	} {
		dir := t.TempDir()
		for n, b := range c.files {
			if err := os.WriteFile(filepath.Join(dir, n), []byte(b), 0o600); err != nil {
				t.Fatal(err)
			}
		}
		if err := compare(dir, want); (err == nil) != c.ok {
			t.Errorf("%s: %v", c.name, err)
		}
	}
}
