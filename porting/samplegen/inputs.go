package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"strings"

	"github.com/itda-work/itda-markdown/mdoc"
	"github.com/itda-work/itda-markdown/mdsyntax"
	"github.com/itda-work/itda-markdown/page"
	"github.com/itda-work/itda-markdown/porting/rec"
	"github.com/itda-work/itda-markdown/texmath"
)

// 시험이 아니라 파일·식·명령줄에서 오는 입력.

// input 은 표본의 입력이다(결과는 replayer 가 만든다).
type input struct {
	Fn    string
	From  string
	Args  []json.RawMessage
	Calls map[string][]rec.CallLog
}

func newInput(fn, from string, args ...any) (input, error) {
	in := input{Fn: fn, From: from}
	for _, a := range args {
		b, err := rec.Encode(a)
		if err != nil {
			return in, err
		}
		in.Args = append(in.Args, b)
	}
	return in, nil
}

// repeat 는 큰 글자를 만드는 식이다 — {"$repeat": [["글자", 횟수], …]} 은 차례로 되풀이해 이은 글자다(rec.Bytes).
type repeat []any

func (r repeat) json() json.RawMessage {
	b := []byte(`{"$repeat":[`)
	for i := 0; i < len(r); i += 2 {
		if i > 0 {
			b = append(b, ',')
		}
		b = rec.AppendString(append(b, '['), r[i].(string))
		b = fmt.Appendf(b, ",%d]", r[i+1].(int))
	}
	return append(b, "]}"...)
}

// repoDocs 는 표본으로 쓰는 저장소의 문서다. mdsyntax/topics 는 mdsyntax.Topic 표본에 있다.
var repoDocs = []string{"spec/*.md", "mdoc/testdata/*.md", "themes/samples/*.md"}

func repoInputs(root string) ([]input, error) {
	ts, err := page.BuiltinThemes()
	if err != nil {
		return nil, err
	}
	rec.SetThemes(ts, []byte(`{"builtin":"repo"}`))
	files, err := trackedFiles(root, repoDocs...)
	if err != nil {
		return nil, err
	}
	var out []input
	for _, f := range files {
		in, err := docInputs("file:"+f, filepath.Join(root, f), []mdoc.FolderMeta{}, ts)
		if err != nil {
			return nil, err
		}
		out = append(out, in...)
	}
	add := func(fn, from string, args ...any) {
		in, e := newInput(fn, from, args...)
		err = errors.Join(err, e)
		out = append(out, in)
	}

	// 같은 문서를 내장 테마마다
	report, e := os.ReadFile(filepath.Join(root, "mdoc/testdata/report.md"))
	if e != nil {
		return nil, e
	}
	for _, t := range ts.List() {
		add("page.RenderViewOpts", "file:mdoc/testdata/report.md", report, rec.DocDir+"report.md", ts, t.Name, mdoc.Options{FolderMeta: []mdoc.FolderMeta{}})
	}
	add("page.LoadThemes", "file:themes", ts)

	for _, t := range append(append([]string{}, mdsyntax.Topics...), mdsyntax.TopicAll) {
		add("mdsyntax.Topic", "file:mdsyntax/topics", t)
	}
	for _, fn := range []string{"mdsyntax.Completions", "mdsyntax.Hash", "mdoc.ChartMaxSeries", "mdoc.ChartMaxSlices", "mdoc.ChartTypeNames", "mdoc.ContainerNames", "mdoc.FrontmatterSchema", "mdoc.CodeSrcExts", "page.ThemeGroups"} {
		add(fn, "const")
	}
	for _, t := range mdoc.ChartTypeNames() {
		add("mdoc.ChartRowLimit", "const", t)
	}

	spec, e := commonMark(root)
	if e != nil {
		return nil, e
	}
	for _, ex := range spec {
		add("mdoc.Render", fmt.Sprintf("commonmark:%d", ex.Example), ex.Markdown, mdoc.Options{})
	}
	if err != nil {
		return nil, err
	}
	out = append(out, limitInputs()...)
	return append(out, cliInputs(root)...), nil
}

type cmExample struct {
	Markdown string `json:"markdown"`
	Example  int    `json:"example"`
}

// commonMark 는 goldmark 모듈에 든 CommonMark 예제다(mdoc 의 예제 시험과 같은 파일).
func commonMark(root string) ([]cmExample, error) {
	cmd := exec.Command("go", "list", "-m", "-f", "{{.Dir}}", "github.com/yuin/goldmark")
	cmd.Dir = root
	dir, err := cmd.Output()
	if err != nil {
		return nil, fmt.Errorf("goldmark 모듈 폴더: %w", err)
	}
	b, err := os.ReadFile(filepath.Join(strings.TrimSpace(string(dir)), "_test", "spec.json"))
	if err != nil {
		return nil, err
	}
	var out []cmExample
	return out, json.Unmarshal(b, &out)
}

// docInputs 는 문서 하나를 세 입구에 넣는다. 콜백이 받은 값·돌려준 값을 적으려고 한 번 부른다. src= 파일은 문서 폴더 안에서만 읽는다.
func docInputs(from, abs string, folder []mdoc.FolderMeta, ts *page.Themes) ([]input, error) {
	src, err := os.ReadFile(abs)
	if err != nil {
		return nil, err
	}
	root, err := os.OpenRoot(filepath.Dir(abs))
	if err != nil {
		return nil, err
	}
	defer root.Close()
	opts := func() mdoc.Options {
		return mdoc.Options{FolderMeta: folder, ReadInclude: func(rel string) ([]byte, error) {
			b, err := root.ReadFile(filepath.FromSlash(rel))
			if err != nil {
				return nil, &mdoc.IncludeError{Kind: mdoc.IncludeMissing}
			}
			return b, nil
		}}
	}
	p := rec.DocDir + path.Base(filepath.ToSlash(abs))
	var out []input
	record := func(fn string, o mdoc.Options, args []any, call func(o mdoc.Options) error) error {
		c := rec.New(fn, from)
		for _, a := range args {
			if a == nil {
				c.Arg(&o)
				continue
			}
			c.Arg(&a)
		}
		if err := call(o); err != nil {
			return err
		}
		args2, calls, bad := c.Input()
		if bad != "" {
			return errors.New(from + ": " + bad)
		}
		out = append(out, input{Fn: fn, From: from, Args: args2, Calls: calls})
		return nil
	}
	err = record("page.RenderViewOpts", opts(), []any{src, p, ts, "", nil}, func(o mdoc.Options) error {
		page.RenderViewOpts(src, p, ts, "", o)
		return nil
	})
	if err != nil {
		return nil, err
	}
	// 상한(page.MaxCheckBytes)을 넘는 문서는 오류를 돌려준 것이 표본이다 — 여기서 부르는 것은 콜백을 적기 위해서다
	err = record("page.CheckOpts", opts(), []any{src, p, ts, nil}, func(o mdoc.Options) error {
		page.CheckOpts(src, p, ts, o)
		return nil
	})
	if err != nil {
		return nil, err
	}
	o := opts()
	o.AllowRemoteImages, o.Speaker, o.RequireFigureDesc, o.LocalImagePrefix = true, true, true, "/_doc/"
	err = record("mdoc.Parse", o, []any{src, nil}, func(o mdoc.Options) error {
		_, err := mdoc.Parse(src, o)
		return err
	})
	return out, err
}

// limitInputs 는 상한 바로 앞과 뒤다.
func limitInputs() []input {
	var out []input
	doc := func(name string, r repeat) {
		out = append(out, input{Fn: "mdoc.Render", From: "limit:" + name, Args: []json.RawMessage{r.json(), []byte("{}")}})
	}
	n := mdoc.MaxNestingDepth
	for _, d := range []int{n, n + 1} {
		doc("nesting-quote", repeat{"> ", d, "끝\n", 1})
		doc("nesting-ordered", repeat{"1. ", d, "끝\n", 1})
		doc("nesting-container", repeat{":::a\n", d, "끝\n", 1, ":::\n", d})
		doc("nesting-mixed", repeat{"> ", d - n/2, "- ", n / 2, "끝\n", 1})
	}
	// 노트를 빼는 렌더는 상한을 넘은 문서에 원문 대신 안내만 낸다
	out = append(out, input{Fn: "mdoc.Render", From: "limit:nesting-dropnotes",
		Args: []json.RawMessage{repeat{"> ", n + 1, "끝\n", 1}.json(), []byte(`{"DropNotes":true}`)}})
	for _, d := range []int{mdoc.MaxDelimitersPerBlock, mdoc.MaxDelimitersPerBlock + 2} {
		doc("delimiters", repeat{"*a* ", d / 2, "\n\n*b*\n", 1})
	}
	for _, d := range []int{mdoc.MaxLinkClosersPerBlock, mdoc.MaxLinkClosersPerBlock + 1} {
		doc("link-closers", repeat{"[x](#u) ", d, "\n\n[y](#v)\n", 1})
	}
	for _, d := range []int{mdoc.MaxMathPerDoc, mdoc.MaxMathPerDoc + 1} {
		doc("math-count", repeat{"$x$\n", d})
	}
	for _, d := range []int{mdoc.MaxDiagramsPerDoc, mdoc.MaxDiagramsPerDoc + 1} {
		doc("diagram-count", repeat{"```mermaid\nflowchart LR\nA-->B\n```\n\n", d})
	}
	points := func(name string, n int) {
		doc(name, repeat{":::chart{type=scatter}\n| a | x | y |\n|--|--|--|\n", 1, "| p | 1 | 2 |\n| q | 3 | 5 |\n", n / 2, "| r | 2 | 4 |\n", n % 2, ":::\n", 1})
	}
	// 산점도는 점이 60 개를 넘으면 점이 작아진다(mdoc/chartscatter.go 의 rOf). 이 문서들은 상한 안이라 경고가 없다
	points("scatter-dots", 60)
	points("scatter-dots", 61)
	points("chart-points", mdoc.ChartRowLimit("scatter"))
	points("chart-points", mdoc.ChartRowLimit("scatter")+1)
	math := func(name string, r repeat) {
		out = append(out, input{Fn: "texmath.Render", From: "limit:" + name, Args: []json.RawMessage{r.json(), []byte("false")}})
	}
	for _, d := range []int{texmath.MaxInputBytes, texmath.MaxInputBytes + 1} {
		math("math-bytes", repeat{"x", d})
	}
	for _, d := range []int{texmath.MaxDepth, texmath.MaxDepth + 1} {
		math("math-depth", repeat{"{", d, "x", 1, "}", d})
	}
	math("math-expand", repeat{`\def\a{\a\a}\a`, 1})
	return out
}
