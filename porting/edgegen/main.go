// edgegen 은 Go 판이 정답을 내는 경계 표본(porting/edges)을 만들고 견준다. samplegen 이 시험·문서에서 거두는 입력이 닿지 않는
// 자리 — frontmatter YAML 의 갈래, 줄바꿈 너비의 바로 앞뒤, 글자 묶음, 유한하지 않은 수 — 를 겨눈 입력을 여기서 정한다.
//
//	go run ./porting/edgegen make     표본을 다시 만든다
//	go run ./porting/edgegen check    지금 Go 판으로 다시 만들어 저장소의 것과 바이트까지 견준다(go test ./... 에도 든다)
//	go run ./porting/edgegen fuzz <씨> <수> <폴더>    머리말·YAML·소수를 지어내 같은 꼴의 표본을 저장소 밖 폴더에 적는다
package main

import (
	"bytes"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"

	"github.com/itda-work/itda-markdown/porting/rec"
)

const edgesDir = "porting/edges"

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "edgegen:", err)
		os.Exit(1)
	}
}

func run(args []string) error {
	if len(args) == 4 && args[0] == "fuzz" {
		return fuzz(args[1], args[2], args[3])
	}
	if len(args) != 1 || args[0] != "make" && args[0] != "check" {
		return errors.New("쓰는 법: edgegen make | check | fuzz <씨> <수> <저장소 밖 폴더>")
	}
	root, err := repoRoot()
	if err != nil {
		return err
	}
	if fused() {
		return runUnfused(root, args[0])
	}
	want, err := build(root)
	if err != nil {
		return err
	}
	dir := filepath.Join(root, edgesDir)
	if args[0] == "check" {
		return compare(dir, want)
	}
	for name, b := range want {
		if err := os.WriteFile(filepath.Join(dir, name), b, 0o644); err != nil {
			return err
		}
	}
	return nil
}

func repoRoot() (string, error) {
	out, err := exec.Command("go", "list", "-m", "-f", "{{.Dir}}").Output()
	if err != nil {
		return "", fmt.Errorf("go list -m: %w", err)
	}
	return strings.TrimSpace(string(out)), nil
}

// ---- 표본

// sample 은 표본 하나다. 적는 꼴은 porting/samples/README.md 와 같다.
type sample struct {
	fn, from  string
	args, out []json.RawMessage
}

// add 는 fn 의 표본을 하나 더한다. args 가운데 json.RawMessage 는 적은 그대로 쓴다.
func (s *set) add(fn, from string, args, out []any) {
	enc := func(l []any) []json.RawMessage {
		var r []json.RawMessage
		for _, v := range l {
			b, ok := v.(json.RawMessage)
			if !ok {
				var err error
				if b, err = rec.Encode(v); err != nil {
					s.errs = append(s.errs, fmt.Errorf("%s %s: %w", fn, from, err))
				}
			}
			r = append(r, b)
		}
		return r
	}
	a := enc(args)
	key := fn + string(bytes.Join(raw(a), []byte{0}))
	if s.seen[key] {
		return
	}
	s.seen[key] = true
	s.samples = append(s.samples, sample{fn: fn, from: from, args: a, out: enc(out)})
}

func raw(l []json.RawMessage) [][]byte {
	r := make([][]byte, len(l))
	for i, v := range l {
		r[i] = v
	}
	return r
}

type set struct {
	samples []sample
	seen    map[string]bool
	errs    []error
	panics  []string // yaml.v3 이 죽은 입력
}

// build 는 표본 파일 모두(이름 → 내용)를 만든다.
func build(root string) (map[string][]byte, error) {
	s := &set{seen: map[string]bool{}}
	addYAML(s)
	addMeta(s)
	addNumbers(s)
	addFloats(s)
	if err := addWraps(s); err != nil {
		return nil, err
	}
	addReads(s)
	if err := addClusters(s, root); err != nil {
		return nil, err
	}
	if len(s.panics) > 0 {
		return nil, fmt.Errorf("yaml.v3 이 죽는 입력: %s", strings.Join(s.panics, "\n"))
	}
	if err := errors.Join(s.errs...); err != nil {
		return nil, err
	}
	return s.files()
}

// files 는 표본을 함수마다의 파일(이름 → 내용)과 manifest.json 으로 적는다.
func (s *set) files() (map[string][]byte, error) {
	type fnFile struct {
		Fn      string `json:"fn"`
		File    string `json:"file"`
		Samples int    `json:"samples"`
		Bytes   int    `json:"bytes"`
	}
	files := map[string][]byte{}
	count := map[string]int{}
	for _, x := range s.samples {
		name := strings.ReplaceAll(x.fn, "/", "-") + ".jsonl"
		args, out := bytes.Join(raw(x.args), []byte(",")), bytes.Join(raw(x.out), []byte(","))
		id := sha256.Sum256(append([]byte(x.fn+"\x00"), args...))
		b := fmt.Appendf(files[name], `{"id":"%x","from":[`, id[:6])
		b = rec.AppendString(b, "edge:"+x.from)
		files[name] = fmt.Appendf(b, `],"args":[%s],"out":[%s]}`+"\n", args, out)
		count[x.fn]++
	}
	var fns []fnFile
	for _, fn := range slices.Sorted(maps.Keys(count)) {
		name := strings.ReplaceAll(fn, "/", "-") + ".jsonl"
		fns = append(fns, fnFile{fn, name, count[fn], len(files[name])})
	}
	m, err := json.MarshalIndent(map[string]any{"format": 1, "functions": fns}, "", "  ")
	if err != nil {
		return nil, err
	}
	files["manifest.json"] = append(m, '\n')
	return files, nil
}

// compare 는 dir 의 표본이 want 와 바이트까지 같은지 본다.
func compare(dir string, want map[string][]byte) error {
	const again = "고친 것이 맞으면 `go run ./porting/edgegen make` 로 다시 만든다"
	for _, name := range slices.Sorted(maps.Keys(want)) {
		got, err := os.ReadFile(filepath.Join(dir, name))
		if err != nil {
			return err
		}
		a, b := bytes.SplitAfter(got, []byte("\n")), bytes.SplitAfter(want[name], []byte("\n"))
		for i := range max(len(a), len(b)) {
			if i >= len(a) || i >= len(b) || !bytes.Equal(a[i], b[i]) {
				at := func(l [][]byte) []byte {
					if i >= len(l) {
						return []byte("(없음)")
					}
					return l[i][:min(len(l[i]), 2000)]
				}
				return fmt.Errorf("%s 의 %d번째 줄이 지금 Go 판과 다름 — %s\n저장소 %s\n지금   %s", name, i+1, again, at(a), at(b))
			}
		}
	}
	files, err := filepath.Glob(filepath.Join(dir, "*.jsonl"))
	if err != nil {
		return err
	}
	for _, p := range files {
		if want[filepath.Base(p)] == nil {
			return fmt.Errorf("%s 는 이 도구가 만들지 않는 표본이다 — 지운다", filepath.Base(p))
		}
	}
	return nil
}

// ---- 곱셈·덧셈을 합치지 않는 판(까닭은 porting/samples/README.md 「소수 계산」, 방법은 porting/samplegen/fma.go)

const envUnfused = "ITDA_EDGES_UNFUSED"

//go:noinline
func mulAdd(x, y, z float64) float64 { return x*y + z }

func fused() bool {
	x := 1 + 1.0/(1<<30)
	return mulAdd(x, x, -float64(x*x)) != 0
}

// runUnfused 는 이 도구를 합치지 않게 다시 컴파일해 돌린다.
func runUnfused(root, cmd string) error {
	if os.Getenv(envUnfused) != "" {
		return errors.New("곱셈·덧셈을 합치지 않게 컴파일하지 못함 — 이 Go 판에 -d=fmahash 가 없으면 GOARCH=amd64 로 돌린다")
	}
	tmp, err := os.MkdirTemp("", "edgegen")
	if err != nil {
		return err
	}
	defer os.RemoveAll(tmp)
	bin := filepath.Join(tmp, "edgegen")
	env := append(os.Environ(), envUnfused+"=1", "GSHS_LOGFILE="+os.DevNull,
		"GOFLAGS="+strings.TrimSpace(os.Getenv("GOFLAGS")+" -gcflags=all=-d=fmahash=n"))
	args := []string{"build", "-o", bin}
	if o := os.Getenv("ITDA_MARKDOWN_TEST_OVERLAY"); o != "" {
		args = append(args, "-overlay", o)
	}
	b := exec.Command("go", append(args, "./porting/edgegen")...)
	b.Dir, b.Env = root, env
	if out, err := b.CombinedOutput(); err != nil {
		return fmt.Errorf("곱셈·덧셈을 합치지 않는 판을 만들지 못함: %w\n%s", err, out[max(0, len(out)-4000):])
	}
	c := exec.Command(bin, cmd)
	c.Dir, c.Env = root, env
	if out, err := c.CombinedOutput(); err != nil {
		return fmt.Errorf("%w\n%s", err, out)
	}
	return nil
}
