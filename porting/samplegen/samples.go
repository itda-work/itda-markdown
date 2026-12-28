package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"math/big"
	"os"
	"path/filepath"
	"runtime"
	"runtime/debug"
	"slices"
	"strings"
	"sync"
	"sync/atomic"
	"unicode"

	"github.com/itda-work/itda-markdown/page"
	"github.com/itda-work/itda-markdown/porting/rec"
)

// 표본 파일. 형식 설명은 porting/samples/README.md — 고치면 함께 고친다.

type sample struct {
	ID    string                   `json:"id"`
	From  []string                 `json:"from"`
	Args  []json.RawMessage        `json:"args"`
	Calls map[string][]rec.CallLog `json:"calls,omitempty"`
	Out   []json.RawMessage        `json:"out"`

	fn, hash string
}

type manifest struct {
	Format    int               `json:"format"`
	Docs      bool              `json:"docs,omitempty"` // 저장소 밖 문서의 묶음(dir)
	Commit    string            `json:"commit"`         // 정답을 낸 Go 판의 커밋
	Go        string            `json:"go"`
	Unicode   string            `json:"unicode"` // Go 표준 라이브러리의 Unicode 판
	Deps      map[string]string `json:"deps"`
	Functions []fnFile          `json:"functions"`
}

type fnFile struct {
	Fn        string `json:"fn"`
	File      string `json:"file"`
	Signature string `json:"signature,omitempty"`
	Samples   int    `json:"samples"`
	Bytes     int    `json:"bytes"`
}

const manifestName = "manifest.json"

func fnFileName(fn string) string { return strings.ReplaceAll(fn, "/", "-") + ".jsonl" }

// each 는 n 개의 일을 나눠 한다. 일꾼마다 replayer 가 따로다.
func each(n int, f func(r *replayer, i int) error) error {
	tmp, err := os.MkdirTemp("", "itda-samples")
	if err != nil {
		return err
	}
	defer os.RemoveAll(tmp)
	workers := min(max(runtime.GOMAXPROCS(0)/2, 1), 8)
	errs := make([]error, n)
	var next atomic.Int64
	var wg sync.WaitGroup
	for w := range workers {
		wg.Go(func() {
			r := &replayer{themes: map[string]*page.Themes{}, tmp: filepath.Join(tmp, fmt.Sprint(w))}
			for i := int(next.Add(1)) - 1; i < n; i = int(next.Add(1)) - 1 {
				errs[i] = f(r, i)
			}
		})
	}
	wg.Wait()
	return errors.Join(errs...)
}

// writeFile 은 도구가 묶음의 파일을 적는 하나뿐인 길이다. 있는 파일을 열지 않고 같은 폴더의 새 파일에 쓴 뒤 이름을 바꾼다 — 그 이름이
// 링크여도 가리키는 파일은 그대로고 링크만 새 파일로 바뀐다.
func writeFile(dir, name string, b []byte) (err error) {
	f, err := os.CreateTemp(dir, ".samplegen-*")
	if err != nil {
		return err
	}
	defer func() {
		if err != nil {
			f.Close()
			os.Remove(f.Name())
		}
	}()
	if _, err = f.Write(b); err != nil {
		return err
	}
	if err = f.Chmod(0o644); err != nil {
		return err
	}
	if err = f.Close(); err != nil {
		return err
	}
	return os.Rename(f.Name(), filepath.Join(dir, name))
}

// staleFiles 는 앞 묶음에는 있고 새 묶음(m)에는 없는 표본 파일이다. 앞 묶음이 적은 그대로(크기가 같은 일반 파일)만 지운다. 그렇지 않은
// 것, 도구가 만들지 않은 .jsonl, 읽을 수 없는 manifest.json 이 있으면 아무것도 적기 전에 실패한다.
func staleFiles(dir string, m manifest) ([]string, error) {
	keep := map[string]bool{}
	for _, f := range m.Functions {
		keep[f.File] = true
	}
	old, err := readManifest(dir)
	if err != nil && !os.IsNotExist(err) {
		return nil, fmt.Errorf("%s 의 %s 이 이 도구의 것이 아님 — 다른 폴더를 주거나 치운다: %w", dir, manifestName, err)
	}
	if err == nil && old.Docs != m.Docs {
		return nil, fmt.Errorf("%s 에 다른 종류의 묶음(make·dir)이 있음 — 다른 폴더를 준다", dir)
	}
	var stale []string
	for _, f := range old.Functions {
		if f.File != fnFileName(f.Fn) || filepath.Base(f.File) != f.File || keep[f.File] {
			continue
		}
		st, err := os.Lstat(filepath.Join(dir, f.File))
		if os.IsNotExist(err) {
			continue
		} else if err != nil {
			return nil, err
		}
		if !st.Mode().IsRegular() || st.Size() != int64(f.Bytes) {
			return nil, fmt.Errorf("%s 이 앞 묶음이 적은 그대로가 아니라 지우지 않음 — 보고 치운다", filepath.Join(dir, f.File))
		}
		stale = append(stale, f.File)
		keep[f.File] = true
	}
	return stale, strayFiles(dir, keep)
}

// strayFiles 는 dir 에 known 말고 다른 .jsonl 이 있으면 오류다.
func strayFiles(dir string, known map[string]bool) error {
	l, err := os.ReadDir(dir)
	if err != nil {
		return err
	}
	var errs []error
	for _, e := range l {
		if strings.HasSuffix(e.Name(), ".jsonl") && !known[e.Name()] {
			errs = append(errs, fmt.Errorf("%s 이 %s 에 없는 파일임", filepath.Join(dir, e.Name()), manifestName))
		}
	}
	return errors.Join(errs...)
}

// writeSet 은 표본 묶음을 dir 에 적는다. 앞 묶음의 파일 가운데 새 묶음에 없는 것만 지운다 — dir 의 다른 파일은 그대로 둔다.
func writeSet(dir string, samples []*sample, m manifest, sigs map[string]string) error {
	files := map[string][]byte{}
	byFn := map[string][]*sample{}
	for _, s := range samples {
		byFn[s.fn] = append(byFn[s.fn], s)
	}
	for _, fn := range sortedKeys(byFn) {
		l := byFn[fn]
		slices.SortFunc(l, func(a, b *sample) int {
			return strings.Compare(a.From[0]+"\x00"+a.ID, b.From[0]+"\x00"+b.ID)
		})
		var b []byte
		for _, s := range l {
			b = s.append(b)
		}
		f := fnFile{Fn: fn, File: fnFileName(fn), Signature: sigs[fn], Samples: len(l), Bytes: len(b)}
		files[f.File] = b
		m.Functions = append(m.Functions, f)
	}
	if err := checkFns(m); err != nil {
		return err
	}
	b, err := json.MarshalIndent(m, "", "  ")
	if err != nil {
		return err
	}
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	stale, err := staleFiles(dir, m)
	if err != nil {
		return err
	}
	for _, name := range sortedKeys(files) {
		if err := writeFile(dir, name, files[name]); err != nil {
			return err
		}
	}
	for _, name := range stale {
		if err := os.Remove(filepath.Join(dir, name)); err != nil {
			return err
		}
	}
	return writeFile(dir, manifestName, append(b, '\n')) // 마지막에 — 중간에 멈추면 견주기가 크기 차이로 실패한다
}

// append 는 표본 한 줄이다. 값은 적은 그대로 넣는다(encoding/json 을 다시 거치지 않는다).
func (s *sample) append(b []byte) []byte {
	list := func(l []json.RawMessage) {
		b = append(b, '[')
		for i, v := range l {
			if i > 0 {
				b = append(b, ',')
			}
			b = append(b, v...)
		}
		b = append(b, ']')
	}
	b = append(b, `{"id":"`+s.ID+`","from":[`...)
	for i, f := range s.From {
		if i > 0 {
			b = append(b, ',')
		}
		b = rec.AppendString(b, f)
	}
	b = append(b, `],"args":`...)
	list(s.Args)
	if len(s.Calls) > 0 {
		b = append(b, `,"calls":{`...)
		for i, name := range sortedKeys(s.Calls) {
			if i > 0 {
				b = append(b, ',')
			}
			b = append(b, `"`+name+`":[`...)
			for j, c := range s.Calls[name] {
				if j > 0 {
					b = append(b, ',')
				}
				b = append(b, `{"in":`...)
				list(c.In)
				b = append(b, `,"out":`...)
				list(c.Out)
				b = append(b, '}')
			}
			b = append(b, ']')
		}
		b = append(b, '}')
	}
	b = append(b, `,"out":`...)
	list(s.Out)
	return append(b, "}\n"...)
}

func readManifest(dir string) (manifest, error) {
	var m manifest
	b, err := os.ReadFile(filepath.Join(dir, manifestName))
	if err != nil {
		return m, err
	}
	if err := json.Unmarshal(b, &m); err != nil {
		return m, err
	}
	if m.Format != 1 {
		return m, fmt.Errorf("모르는 형식 %d", m.Format)
	}
	return m, nil
}

// readSet 은 묶음을 읽는다. 표본이 빠지거나 바뀐 묶음은 읽지 않는다 — 함수가 모자라거나 남음, 모르는 .jsonl, manifest 와 다른 크기·수,
// 같은 함수의 같은 id 는 모두 오류다.
func readSet(dir string) (manifest, []*sample, error) {
	m, err := readManifest(dir)
	if err != nil {
		return m, nil, err
	}
	if err := checkFns(m); err != nil {
		return m, nil, fmt.Errorf("%s: %w", filepath.Join(dir, manifestName), err)
	}
	known := map[string]bool{}
	for _, f := range m.Functions {
		if f.File != fnFileName(f.Fn) {
			return m, nil, fmt.Errorf("%s 의 파일 이름이 %q", f.Fn, f.File)
		}
		known[f.File] = true
	}
	if err := strayFiles(dir, known); err != nil {
		return m, nil, err
	}
	var out []*sample
	for _, f := range m.Functions {
		b, err := os.ReadFile(filepath.Join(dir, f.File))
		if err != nil {
			return m, nil, err
		}
		d := json.NewDecoder(bytes.NewReader(b))
		n := 0
		ids := map[string]bool{}
		for {
			s := &sample{fn: f.Fn}
			if err = d.Decode(s); err != nil {
				break
			}
			n++
			if ids[s.ID] {
				return m, nil, fmt.Errorf("%s 의 %d번째 줄: id %s 가 두 번 나옴", f.File, n, s.ID)
			}
			ids[s.ID] = true
			out = append(out, s)
		}
		if err != io.EOF {
			return m, nil, fmt.Errorf("%s 의 %d번째 줄: %w", f.File, n+1, err)
		}
		if n != f.Samples {
			return m, nil, fmt.Errorf("%s 의 표본이 %d개(manifest 는 %d)", f.File, n, f.Samples)
		}
		if len(b) != f.Bytes {
			return m, nil, fmt.Errorf("%s 이 %d바이트(manifest 는 %d)", f.File, len(b), f.Bytes)
		}
	}
	return m, out, nil
}

// versions 는 정답을 낸 도구들의 판이다.
func versions(commit string) manifest {
	m := manifest{Format: 1, Commit: commit, Go: runtime.Version(), Unicode: unicode.Version, Deps: map[string]string{}}
	if bi, ok := debug.ReadBuildInfo(); ok {
		for _, d := range bi.Deps {
			m.Deps[d.Path] = d.Version
		}
	}
	return m
}

// checkSet 은 표본의 입력만으로 함수를 다시 불러 결과를 견준다. 다른 것마다 한 덩이로 알린다. loose 면 수만 다른 것은 같다고
// 본다(fma.go).
func checkSet(dir string, loose bool, report func(string)) (checked, failed int, err error) {
	_, samples, err := readSet(dir)
	if err != nil {
		return 0, 0, err
	}
	diffs := make([]string, len(samples))
	err = each(len(samples), func(r *replayer, i int) error {
		s := samples[i]
		fail := func(why string) {
			diffs[i] = fmt.Sprintf("%s %s (%s)\n  %s", s.fn, s.ID, strings.Join(s.From, ", "), why)
		}
		if k := rec.Key(s.fn, s.Args, s.Calls); k != s.ID {
			fail("입력의 지문이 id 와 다름: " + k)
			return nil
		}
		_, out, err := r.call(s.fn, s.Args, s.Calls)
		if err != nil {
			fail("다시 부르지 못함: " + err.Error())
			return nil
		}
		if why := diffOut(s.Out, out); why != "" && !(loose && sameButNumbers(fmt.Sprintf("%s", s.Out), fmt.Sprintf("%s", out))) {
			fail(why)
		}
		return nil
	})
	for _, d := range diffs {
		if d != "" {
			failed++
			report(d)
		}
	}
	return len(samples), failed, err
}

// diffOut 은 처음 다른 칸과 자리다. 같으면 "".
func diffOut(want, got []json.RawMessage) string {
	if len(want) != len(got) {
		return fmt.Sprintf("결과가 %d개, 표본은 %d개", len(got), len(want))
	}
	for i := range want {
		if string(want[i]) == string(got[i]) {
			continue
		}
		a, err1 := rec.ParseJSON(want[i])
		b, err2 := rec.ParseJSON(got[i])
		if err1 != nil || err2 != nil {
			return fmt.Sprintf("out[%d]: JSON 이 아님", i)
		}
		if d := diffValue(fmt.Sprintf("out[%d]", i), a, b); d != "" {
			return d
		}
	}
	return ""
}

// sameNumber 는 적은 두 수가 같은 값인지다(README 「수를 견주는 법」). 둘 다 정수 꼴이면 정수로, 아니면 float64 로 읽어 견준다. 음의 0 은
// 0 과 다르다.
func sameNumber(a, b json.Number) bool {
	x, ok1 := new(big.Int).SetString(string(a), 10)
	y, ok2 := new(big.Int).SetString(string(b), 10)
	if ok1 && ok2 && a != "-0" && b != "-0" {
		return x.Cmp(y) == 0
	}
	f, err1 := a.Float64()
	g, err2 := b.Float64()
	return err1 == nil && err2 == nil && math.Float64bits(f) == math.Float64bits(g)
}

func diffValue(at string, want, got any) string {
	switch w := want.(type) {
	case map[string]any:
		g, ok := got.(map[string]any)
		if !ok {
			break
		}
		keys := map[string]bool{}
		for k := range w {
			keys[k] = true
		}
		for k := range g {
			keys[k] = true
		}
		for _, k := range sortedKeys(keys) {
			wv, wok := w[k]
			gv, gok := g[k]
			switch {
			case !gok:
				return fmt.Sprintf("%s.%s: 결과에 없음 (표본 %s)", at, k, show(wv, 0))
			case !wok:
				return fmt.Sprintf("%s.%s: 표본에 없음 (결과 %s)", at, k, show(gv, 0))
			}
			if d := diffValue(at+"."+k, wv, gv); d != "" {
				return d
			}
		}
		return ""
	case []any:
		g, ok := got.([]any)
		if !ok {
			break
		}
		for i := range min(len(w), len(g)) {
			if d := diffValue(fmt.Sprintf("%s[%d]", at, i), w[i], g[i]); d != "" {
				return d
			}
		}
		if len(w) != len(g) {
			return fmt.Sprintf("%s: 결과가 %d칸, 표본은 %d칸", at, len(g), len(w))
		}
		return ""
	case string:
		g, ok := got.(string)
		if !ok {
			break
		}
		if w == g {
			return ""
		}
		i := 0
		for i < min(len(w), len(g)) && w[i] == g[i] {
			i++
		}
		return fmt.Sprintf("%s: %d번째 바이트(%d번째 줄)부터 다름\n    표본 %s\n    결과 %s", at, i, strings.Count(w[:i], "\n")+1, show(w, i), show(g, i))
	case json.Number:
		if g, ok := got.(json.Number); ok && sameNumber(w, g) {
			return ""
		}
	default:
		if want == got {
			return ""
		}
	}
	return fmt.Sprintf("%s: 표본 %s, 결과 %s", at, show(want, 0), show(got, 0))
}

// show 는 값의 at 바이트 둘레다.
func show(v any, at int) string {
	s, ok := v.(string)
	if !ok {
		b, _ := json.Marshal(v)
		return fmt.Sprintf("%.120s", b)
	}
	return fmt.Sprintf("%q", s[max(0, at-40):min(len(s), at+80)])
}
