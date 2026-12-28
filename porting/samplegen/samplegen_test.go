package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"math"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/itda-work/itda-markdown/mdoc"
	"github.com/itda-work/itda-markdown/page"
	"github.com/itda-work/itda-markdown/porting/rec"
)

func TestMain(m *testing.M) {
	code := m.Run()
	for _, f := range cleanups {
		f()
	}
	os.Exit(code)
}

// 표본의 입력으로 지금 Go 판을 다시 불러 결과가 같은지 본다. Go 판을 고쳐 여기가 실패하면 고친 것을 커밋하고 표본을 다시 만든다(just samples <커밋>).
//
// 곱셈·덧셈을 합치는 기계(arm64 등, fma.go)에서는 이 프로세스에서 수만 빼고 견준 다음, 합치지 않게 다시 컴파일한 도구로 바이트까지 견준다.
// go test -overlay 로 돌릴 때는 ITDA_MARKDOWN_TEST_OVERLAY 도 줘야 그 도구가 바꿔 끼운 소스로 돈다.
func TestSamples(t *testing.T) {
	shown := 0
	n, failed, err := checkSet("../samples", fused(), func(s string) {
		if shown++; shown <= 20 {
			t.Error(s)
		}
	})
	if err != nil {
		t.Fatal(err)
	}
	if failed > 0 {
		t.Errorf("표본 %d개 가운데 %d개가 다름", n, failed)
	}
	if n < 10_000 {
		t.Errorf("표본이 %d개뿐", n)
	}
	if fused() {
		cmd, err := unfusedCommand("check")
		if err != nil {
			t.Fatal(err)
		}
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("합치지 않는 판: %v\n%s", err, out[max(0, len(out)-20_000):])
		}
	}
}

// 입력을 모두 싣기로 한 시험(fullTests)에 표본에서 빠진 입력이 없다.
func TestFullTests(t *testing.T) {
	_, samples, err := readSet("../samples")
	if err != nil {
		t.Fatal(err)
	}
	b, err := os.ReadFile("../samples/tests.tsv")
	if err != nil {
		t.Fatal(err)
	}
	for _, s := range checkFull(samples, string(b)) {
		t.Error(s)
	}
	// 검사가 살아 있는지 — 표본 한 줄을 빼면 그 시험들이 걸린다
	const name = "mdoc/security_test.go:FuzzRender"
	i := slices.IndexFunc(samples, func(s *sample) bool { return slices.Contains(s.From, name) })
	if i < 0 {
		t.Fatalf("%s 의 표본이 없음", name)
	}
	if bad := checkFull(slices.Delete(samples, i, i+1), string(b)); !slices.ContainsFunc(bad, func(s string) bool { return strings.HasPrefix(s, name+": ") }) {
		t.Errorf("표본 한 줄을 뺐는데 %s 이 걸리지 않음: %q", name, bad)
	}
}

// 상한 표본은 상한에서는 경고가 없고 바로 뒤에서는 있다 — 상한이 옮겨지면 여기서 먼저 드러난다.
func TestLimitSamples(t *testing.T) {
	_, samples, err := readSet("../samples")
	if err != nil {
		t.Fatal(err)
	}
	warned := map[string][2]int{} // 이름 → 경고 없음·있음의 수
	for _, s := range samples {
		for _, f := range s.From {
			name, ok := strings.CutPrefix(f, "limit:")
			if !ok {
				continue
			}
			w := warned[name]
			if out := string(s.Out[0]) + string(s.Out[1]); strings.Contains(out, `"Code":"`) {
				w[1]++
			} else {
				w[0]++
			}
			warned[name] = w
		}
	}
	for _, name := range []string{"nesting-quote", "nesting-ordered", "nesting-container", "nesting-mixed", "delimiters", "link-closers", "math-count", "diagram-count", "math-bytes", "math-depth", "chart-points"} {
		if warned[name] != [2]int{1, 1} {
			t.Errorf("%s: 경고 없는 표본·있는 표본 %v, 기대 1·1", name, warned[name])
		}
	}
}

// 적은 값을 되돌리면 같은 값이다 — UTF-8 이 아닌 바이트, nil 과 빈 목록, 콜백의 오류까지.
func TestRoundTrip(t *testing.T) {
	opts := mdoc.Options{LocalImagePrefix: "\xff\x00\u2028\"\\", FolderMeta: []mdoc.FolderMeta{}, ContainerNames: nil,
		ReadInclude: func(rel string) ([]byte, error) {
			switch rel {
			case "a.go":
				return []byte("x\xfe\n"), nil
			case "b.go":
				return nil, &mdoc.IncludeError{Kind: mdoc.IncludeLink, Detail: "덧말"}
			}
			return []byte{}, errors.New("다른 오류")
		}}
	c := rec.New("mdoc.Render", "x")
	c.Arg(&opts)
	for _, p := range []string{"a.go", "b.go", "c.go", "a.go"} {
		_, _ = opts.ReadInclude(p)
	}
	args, calls, bad := c.Input()
	if bad != "" || len(calls["ReadInclude"]) != 3 {
		t.Fatalf("기록: %q %v", bad, calls)
	}
	v, err := rec.ParseJSON(args[0])
	if err != nil {
		t.Fatal(err)
	}
	var got mdoc.Options
	d := &rec.Decoder{Calls: calls, Errors: errorTypes}
	if err := d.Decode(v, reflect.ValueOf(&got).Elem()); err != nil {
		t.Fatal(err)
	}
	if got.LocalImagePrefix != opts.LocalImagePrefix || got.FolderMeta == nil || got.ContainerNames != nil {
		t.Errorf("되돌린 값: %+v", got)
	}
	if b, err := got.ReadInclude("a.go"); string(b) != "x\xfe\n" || err != nil {
		t.Errorf("a.go: %q %v", b, err)
	}
	var ie *mdoc.IncludeError
	if _, err := got.ReadInclude("b.go"); !errors.As(err, &ie) || ie.Kind != mdoc.IncludeLink || ie.Detail != "덧말" {
		t.Errorf("b.go: %v", err)
	}
	if _, err := got.ReadInclude("c.go"); err == nil || err.Error() != "다른 오류" {
		t.Errorf("c.go: %v", err)
	}
	if len(d.Unknown) > 0 {
		t.Errorf("모르는 호출: %v", d.Unknown)
	}
	if _, _ = got.ReadInclude("d.go"); len(d.Unknown) != 1 {
		t.Error("표본에 없는 콜백 호출을 알리지 않음")
	}
	// 적은 글은 encoding/json 이 읽는 값과 같다
	for _, s := range []string{"가\n\t\r\x01\x7f\"\\/<>&\u2028\u2029", ""} {
		var back string
		if err := json.Unmarshal(rec.AppendString(nil, s), &back); err != nil || back != s {
			t.Errorf("%q → %q %v", s, back, err)
		}
	}
}

// 다른 칸과 자리를 짚는다.
// 저장소 밖에 적는 표본에도 콜백 기록이 실린다 — 없으면 Rust 쪽이 콜백의 답을 찾지 못한다.
func TestWriteInputsCalls(t *testing.T) {
	b, err := os.ReadFile("../samples/mdoc.Render.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	for l := range bytes.Lines(b) {
		var want, got sample
		if err := json.Unmarshal(l, &want); err != nil {
			t.Fatal(err)
		}
		if len(want.Calls) == 0 {
			continue
		}
		dir := t.TempDir()
		if err := writeInputs([]input{{Fn: "mdoc.Render", From: "t", Args: want.Args, Calls: want.Calls}}, dir); err != nil {
			t.Fatal(err)
		}
		out, err := os.ReadFile(filepath.Join(dir, "mdoc.Render.jsonl"))
		if err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal(out, &got); err != nil {
			t.Fatal(err)
		}
		if got.ID != want.ID || !reflect.DeepEqual(got.Calls, want.Calls) {
			t.Errorf("콜백 기록이 다름\n  넣은 것 %v\n  적은 것 %v", want.Calls, got.Calls)
		}
		return
	}
	t.Fatal("콜백이 든 표본이 없음")
}

func TestDiff(t *testing.T) {
	raw := func(s string) []json.RawMessage { return []json.RawMessage{[]byte(s)} }
	for _, c := range [][3]string{
		{`{"HTML":"ab\ncd"}`, `{"HTML":"ab\nce"}`, "out[0].HTML: 4번째 바이트(2번째 줄)부터 다름"},
		{`{"W":[{"Line":1}]}`, `{"W":[{"Line":2}]}`, "out[0].W[0].Line: 표본 "},
		{`{"W":[1]}`, `{"W":[1,2]}`, "out[0].W: 결과가 2칸"},
		{`{"W":1}`, `{}`, "out[0].W: 결과에 없음"},
		{`{}`, `{"W":1}`, "out[0].W: 표본에 없음"},
		{`{"W":[]}`, `{"W":null}`, "out[0].W: 표본 "},
	} {
		if d := diffOut(raw(c[0]), raw(c[1])); !strings.HasPrefix(d, c[2]) {
			t.Errorf("%s · %s: %q", c[0], c[1], d)
		}
	}
	if d := diffOut(raw(`{"a":1}`), raw(`{"a":1}`)); d != "" {
		t.Error(d)
	}
}

// 수는 값으로, 글자는 바이트로 견준다(README 「견주는 법」).
func TestDiffNumbers(t *testing.T) {
	for _, c := range []struct {
		a, b string
		same bool
	}{
		{`1`, `1.0`, true},
		{`100`, `1e2`, true},
		{`0.1`, `0.10`, true},
		{`1e-07`, `0.0000001`, true},
		{`{"a":[0.5,2]}`, `{"a":[5e-1,2.0]}`, true},
		{`"\u003c가"`, `"<가"`, true},
		{`{"a":1,"b":2}`, `{"b":2,"a":1}`, true},
		{`{"$float":"NaN"}`, `{"$float":"NaN"}`, true},
		{`0.1`, `0.10000000000000002`, false},
		{`9007199254740992`, `9007199254740993`, false}, // float64 로는 같다
		{`0`, `-0`, false},
		{`0.0`, `-0.0`, false},
		{`1`, `"1"`, false},
		{`"1"`, `"1.0"`, false},
		{`"r=\"2.5\""`, `"r=\"2.50\""`, false},
		{`{"$float":"+Inf"}`, `{"$float":"-Inf"}`, false},
		{`1e999`, `1e999 `, false}, // 읽을 수 없는 수는 같다고 하지 않는다
	} {
		for _, p := range [][2]string{{c.a, c.b}, {c.b, c.a}} {
			d := diffOut([]json.RawMessage{[]byte(p[0])}, []json.RawMessage{[]byte(p[1])})
			if (d == "") != c.same {
				t.Errorf("%s · %s: 같음=%v 기대, 결과 %q", p[0], p[1], c.same, d)
			}
		}
	}
	type s struct{ F, Zero float64 }
	type outer struct{ In, Empty s }
	neg := s{F: math.Copysign(0, -1)}
	for want, v := range map[string]any{
		`{"F":-0}`: neg, `{"In":{"F":-0}}`: outer{In: neg},
		`{"$float":"NaN"}`: math.NaN(), `{"$float":"+Inf"}`: math.Inf(1), `{"$float":"-Inf"}`: math.Inf(-1),
	} {
		if b, err := rec.Encode(v); err != nil || string(b) != want {
			t.Errorf("%v → %s %v, 기대 %s", v, b, err, want)
		}
	}
}

// 표본이 빠지거나 바뀐 묶음은 읽지 않는다.
func TestReadSetRejects(t *testing.T) {
	dir := t.TempDir()
	if err := os.CopyFS(dir, os.DirFS("../samples")); err != nil {
		t.Fatal(err)
	}
	m, _, err := readSet(dir)
	if err != nil {
		t.Fatal(err)
	}
	const fn = "mdoc.ChartRowLimit"
	at := slices.IndexFunc(m.Functions, func(f fnFile) bool { return f.Fn == fn })
	file := fnFileName(fn)
	orig, err := os.ReadFile(filepath.Join(dir, file))
	if err != nil {
		t.Fatal(err)
	}
	put := func(name string, b []byte) {
		if err := os.WriteFile(filepath.Join(dir, name), b, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for _, c := range []struct {
		name, want string
		change     func(m *manifest)
	}{
		{"둘째 줄을 첫 줄로 바꿈(manifest 의 크기도 맞춤)", "두 번 나옴", func(m *manifest) {
			l := bytes.SplitAfter(orig, []byte("\n"))
			l[1] = l[0]
			b := bytes.Join(l, nil)
			put(file, b)
			m.Functions[at].Bytes = len(b)
		}},
		{"크기가 다름", "바이트(manifest 는", func(m *manifest) { m.Functions[at].Bytes++ }},
		{"수가 다름", "개(manifest 는", func(m *manifest) { m.Functions[at].Samples++ }},
		{"함수가 통째로 사라짐", fn + " 의 표본이 없음", func(m *manifest) {
			m.Functions = slices.Delete(m.Functions, at, at+1)
			if err := os.Remove(filepath.Join(dir, file)); err != nil {
				t.Fatal(err)
			}
		}},
		{"함수가 두 번", fn + " 의 표본이 있음", func(m *manifest) { m.Functions = append(m.Functions, m.Functions[at]) }},
		{"manifest 에 없는 파일", "mdoc.Nope.jsonl", func(*manifest) { put("mdoc.Nope.jsonl", orig) }},
	} {
		c2 := m
		c2.Functions = slices.Clone(m.Functions)
		c.change(&c2)
		b, err := json.Marshal(c2)
		if err != nil {
			t.Fatal(err)
		}
		put(manifestName, b)
		if _, _, err := readSet(dir); err == nil || !strings.Contains(err.Error(), c.want) {
			t.Errorf("%s: 오류 %v, 기대 %q", c.name, err, c.want)
		}
		put(file, orig)
		if err := os.RemoveAll(filepath.Join(dir, "mdoc.Nope.jsonl")); err != nil {
			t.Fatal(err)
		}
	}
}

// 결과 폴더 안의 링크를 따라 쓰지 않고, 도구가 만들지 않은 파일을 지우거나 덮지 않는다.
func TestWriteSetFiles(t *testing.T) {
	in, tmp := t.TempDir(), t.TempDir()
	if err := writeFiles(in, map[string]any{"a.md": "# 바깥 글\n"}); err != nil {
		t.Fatal(err)
	}
	read := func(p string) string {
		b, err := os.ReadFile(p)
		if err != nil {
			t.Error(err)
		}
		return string(b)
	}
	// 다른 저장소 안의 파일을 가리키는 링크들
	clone, out := filepath.Join(tmp, "clone"), filepath.Join(tmp, "out")
	names := []string{"mdoc.Parse.jsonl", "page.CheckOpts.jsonl"}
	if err := writeFiles(clone, map[string]any{"go.mod": "module " + modulePath + "\n", names[0]: "원래 글\n", names[1]: "원래 글\n"}); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(out, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(filepath.Join(clone, names[0]), filepath.Join(out, names[0])); err != nil {
		t.Fatal(err)
	}
	if err := os.Link(filepath.Join(clone, names[1]), filepath.Join(out, names[1])); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(filepath.Join(clone, "new.json"), filepath.Join(out, manifestName)); err != nil {
		t.Fatal(err)
	}
	if err := makeDir(in, out); err != nil {
		t.Fatal(err)
	}
	for _, n := range names {
		if s := read(filepath.Join(clone, n)); s != "원래 글\n" {
			t.Errorf("링크를 따라 %s 를 덮음: %.80q", n, s)
		}
	}
	if _, err := os.Lstat(filepath.Join(clone, "new.json")); err == nil {
		t.Error("끊긴 링크를 따라 manifest 를 만듦")
	}
	if _, failed, err := checkSet(out, false, func(s string) { t.Error(s) }); err != nil || failed != 0 {
		t.Errorf("다시 견줌: %d %v", failed, err)
	}
	l, err := os.ReadDir(out)
	if err != nil {
		t.Fatal(err)
	}
	if len(l) != 4 {
		t.Errorf("남은 파일: %v", l)
	}
	for _, e := range l {
		if !e.Type().IsRegular() {
			t.Errorf("%s 가 일반 파일이 아님", e.Name())
		}
	}

	// 도구의 것이 아닌 파일이 있으면 아무것도 바꾸지 않고 실패한다
	for name, body := range map[string]string{
		manifestName:  `{"name": "남의 것"}`,
		"notes.jsonl": "{}\n",
	} {
		dir := t.TempDir()
		if err := writeFiles(dir, map[string]any{name: body}); err != nil {
			t.Fatal(err)
		}
		if err := makeDir(in, dir); err == nil {
			t.Errorf("%s 가 있는 폴더에 적음", name)
		}
		if s := read(filepath.Join(dir, name)); s != body {
			t.Errorf("%s 를 바꿈: %.80q", name, s)
		}
		if l, _ := os.ReadDir(dir); len(l) != 1 {
			t.Errorf("%s: 실패했는데 파일이 생김 %v", name, l)
		}
	}

	// 앞 묶음에만 있는 이름이라도 적은 그대로가 아니면 지우지 않는다
	m, err := readManifest(out)
	if err != nil {
		t.Fatal(err)
	}
	m.Functions = append(m.Functions, fnFile{Fn: "mine", File: "mine.jsonl", Bytes: 3})
	b, err := json.Marshal(m)
	if err != nil {
		t.Fatal(err)
	}
	for body, deleted := range map[string]bool{"고친 글\n": false, "{}\n": true} {
		if err := writeFiles(out, map[string]any{manifestName: string(b), "mine.jsonl": body}); err != nil {
			t.Fatal(err)
		}
		if err := makeDir(in, out); (err == nil) != deleted {
			t.Errorf("%q: 오류 %v", body, err)
		}
		if _, err := os.Lstat(filepath.Join(out, "mine.jsonl")); (err != nil) != deleted {
			t.Errorf("%q: 지움=%v 기대, %v", body, deleted, err)
		}
	}
}

// 검사 상한을 넘는 문서만 있는 폴더도 기록한다 — CheckOpts 는 오류가 표본이다.
func TestDirLargeDoc(t *testing.T) {
	in, out := t.TempDir(), filepath.Join(t.TempDir(), "out")
	if err := os.WriteFile(filepath.Join(in, "a.md"), bytes.Repeat([]byte("a"), page.MaxCheckBytes+1), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := makeDir(in, out); err != nil {
		t.Fatal(err)
	}
	b, err := os.ReadFile(filepath.Join(out, "page.CheckOpts.jsonl"))
	if err != nil || !bytes.Contains(b, []byte("문서가 너무 큼")) {
		t.Fatalf("상한 오류가 표본에 없음: %v", err)
	}
}

// README 의 노드 표가 docNode 의 칸을 빠뜨리지 않는다.
func TestReadmeNodeFields(t *testing.T) {
	b, err := os.ReadFile("../samples/README.md")
	if err != nil {
		t.Fatal(err)
	}
	_, s, _ := strings.Cut(string(b), "### 문서 모델의 노드")
	s, _, _ = strings.Cut(s, "\n### ")
	for _, f := range reflect.VisibleFields(reflect.TypeFor[docNode]()) {
		if !strings.Contains(s, "`"+f.Name+"`") {
			t.Errorf("노드의 칸 %s 가 README 에 없음", f.Name)
		}
	}
}

// 저장소 밖 문서의 표본은 저장소 안(하위 폴더·링크·다른 복제본)에 적지 않는다.
func TestDirRefusesRepo(t *testing.T) {
	in, tmp := t.TempDir(), t.TempDir()
	for p, s := range map[string]string{"a.md": "# 가\n\n```go src=x.go\n```\n", "x.go": "package x\n", "sub/b.md": "글\n", "_metadata.yml": "author: 나\n"} {
		if err := writeFiles(in, map[string]any{p: s}); err != nil {
			t.Fatal(err)
		}
	}
	link := filepath.Join(tmp, "link")
	repo, err := filepath.Abs("../samples")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(repo, link); err != nil {
		t.Fatal(err)
	}
	dangling := filepath.Join(tmp, "dangling")
	if err := os.Symlink(filepath.Join(repo, "nope"), dangling); err != nil {
		t.Fatal(err)
	}
	clone := filepath.Join(tmp, "clone")
	if err := writeFiles(clone, map[string]any{"go.mod": "module " + modulePath + "\n"}); err != nil {
		t.Fatal(err)
	}
	for _, out := range []string{".", "../samples", "../../build/new/deep", link, filepath.Join(link, "new"), dangling, filepath.Join(clone, "x", "y")} {
		if err := makeDir(in, out); err == nil {
			t.Errorf("%s 에 적음", out)
		}
	}
	for _, p := range []string{filepath.Join(clone, "x"), "../../build/new"} {
		if _, err := os.Lstat(p); err == nil {
			t.Errorf("거부했는데 %s 가 생김", p)
		}
	}
	out := filepath.Join(tmp, "out")
	if err := makeDir(in, out); err != nil {
		t.Fatal(err)
	}
	n, failed, err := checkSet(out, false, func(s string) { t.Error(s) })
	if err != nil || n != 6 || failed != 0 {
		t.Fatalf("다시 견줌: %d개 · 다름 %d · %v", n, failed, err)
	}
	b, err := os.ReadFile(filepath.Join(out, fnFileName("page.RenderViewOpts")))
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(b), `"calls":{"ReadInclude":[{"in":["x.go"]`) || strings.Contains(string(b), in) {
		t.Errorf("콜백 기록이 없거나 이 기계의 경로가 듦: %.600s", b)
	}
}
