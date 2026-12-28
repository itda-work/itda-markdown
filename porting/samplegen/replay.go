package main

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing/fstest"

	"github.com/yuin/goldmark/ast"

	"github.com/itda-work/itda-markdown/mdoc"
	"github.com/itda-work/itda-markdown/page"
	"github.com/itda-work/itda-markdown/porting/rec"
)

// 표본의 입력만으로 함수를 다시 부른다. 기록·만들기·견주기가 모두 이 길을 쓴다.

type replayer struct {
	themes map[string]*page.Themes // 재료(JSON) → 불러온 묶음
	tmp    string                  // 사용자 테마 폴더를 풀어 둘 자리
	n      int
}

func (r *replayer) load(spec any) (*page.Themes, error) {
	m, ok := spec.(map[string]any)
	if !ok {
		return nil, fmt.Errorf("테마 재료가 아님: %T", spec)
	}
	user, hasUser := m["user"]
	var builtin = page.Builtin
	if files, ok := m["builtin"].(map[string]any); ok {
		mfs := fstest.MapFS{}
		for p, c := range files {
			if dir, ok := strings.CutSuffix(p, "/"); ok {
				mfs[dir] = &fstest.MapFile{Mode: os.ModeDir | 0o755}
				continue
			}
			s, err := rec.Bytes(c)
			if err != nil {
				return nil, err
			}
			mfs[p] = &fstest.MapFile{Data: []byte(s)}
		}
		builtin = mfs
	}
	if !hasUser {
		return page.LoadThemes(builtin)
	}
	r.n++
	dir := filepath.Join(r.tmp, fmt.Sprintf("themes%d", r.n))
	if files, ok := user.(map[string]any); ok {
		if err := writeFiles(dir, files); err != nil {
			return nil, err
		}
	}
	return page.LoadThemeSet(builtin, dir)
}

// writeFiles 는 파일 묶음(경로 → 내용, "이름/" 은 빈 폴더)을 dir 에 푼다.
func writeFiles(dir string, files map[string]any) error {
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	for _, p := range sortedKeys(files) {
		if !filepath.IsLocal(filepath.FromSlash(strings.TrimSuffix(p, "/"))) {
			return fmt.Errorf("폴더 밖 경로 %q", p)
		}
		abs := filepath.Join(dir, filepath.FromSlash(p))
		if strings.HasSuffix(p, "/") {
			if err := os.MkdirAll(abs, 0o755); err != nil {
				return err
			}
			continue
		}
		s, err := rec.Bytes(files[p])
		if err != nil {
			return err
		}
		if err := os.MkdirAll(filepath.Dir(abs), 0o755); err != nil {
			return err
		}
		if err := os.WriteFile(abs, []byte(s), 0o644); err != nil {
			return err
		}
	}
	return nil
}

func (r *replayer) themesFor(spec any) (any, error) {
	k, err := json.Marshal(spec) // map 열쇠가 정렬된다
	if err != nil {
		return nil, err
	}
	if ts, ok := r.themes[string(k)]; ok {
		return ts, nil
	}
	ts, err := r.load(spec)
	if err == nil {
		r.themes[string(k)] = ts
	}
	return ts, err
}

// call 은 표본의 인자로 함수를 부른다. hash 는 시험 안의 결과(rec.Line.Hash)와 견줄 지문이고 out 은 표본에 적을 결과다.
func (r *replayer) call(fn string, args []json.RawMessage, calls map[string][]rec.CallLog) (hash string, out []json.RawMessage, err error) {
	t, ok := targetByID[fn]
	if !ok {
		return "", nil, fmt.Errorf("모르는 함수 %s", fn)
	}
	defer func() {
		if p := recover(); p != nil {
			err = fmt.Errorf("panic: %v", p)
		}
	}()
	d := &rec.Decoder{Calls: calls, Errors: errorTypes, Themes: r.themesFor}
	var results []any
	if fn == "page.LoadThemes" || fn == "page.LoadThemeSet" {
		// 인자가 파일 묶음(fs.FS)·폴더라 재료에서 바로 부른다. 묶음은 늘 새로 불러온다
		spec, err := rec.ParseJSON(args[0])
		if err != nil {
			return "", nil, err
		}
		ts, err := r.load(spec)
		results = []any{ts, err}
	} else {
		f := reflect.ValueOf(t.fn)
		if len(args) != f.Type().NumIn() {
			return "", nil, fmt.Errorf("인자가 %d개(기대 %d)", len(args), f.Type().NumIn())
		}
		in := make([]reflect.Value, len(args))
		for i, a := range args {
			v, err := rec.ParseJSON(a)
			if err != nil {
				return "", nil, err
			}
			in[i] = reflect.New(f.Type().In(i)).Elem()
			if err := d.Decode(v, in[i]); err != nil {
				return "", nil, fmt.Errorf("인자 %d: %w", i, err)
			}
		}
		for _, v := range f.Call(in) {
			results = append(results, v.Interface())
		}
	}
	if len(d.Unknown) > 0 {
		return "", nil, fmt.Errorf("표본에 없는 콜백 호출: %s", strings.Join(d.Unknown, ", "))
	}
	raw := results
	if t.rec != nil {
		raw = t.rec(results)
	}
	if hash, err = rec.HashAll(raw); err != nil {
		return "", nil, err
	}
	if t.view != nil {
		raw = t.view(results)
	}
	for _, v := range raw {
		b, err := rec.Encode(v)
		if err != nil {
			return "", nil, err
		}
		out = append(out, b)
	}
	return hash, out, nil
}

// ---- 결과를 견줄 수 있는 값으로

// viewRec 은 View 에 편집기 토큰을 싣고, 사용자 테마의 주소에 붙는 판(불러온 차례)을 자리표로 바꾼다(overlay.go 의 감싼 소스와 같다).
func viewRec(out []any) []any {
	v := out[0].(page.View)
	v.EditorTokens = v.EditorCodeBlocks()
	v.HTML, v.Logo = rec.Rev(v.HTML, v.ThemeRev), rec.Rev(v.Logo, v.ThemeRev)
	return []any{v}
}

func themesRec(out []any) []any {
	ts, _ := out[0].(*page.Themes)
	if ts == nil {
		return []any{nil, out[1]}
	}
	return []any{ts.List(), out[1]}
}

type themeDump struct {
	Theme        page.Theme
	GroupWarning string
	Scoped       string // StyleSheet(CSSMode{})
	Unscoped     string // StyleSheet(CSSMode{Unscoped: true})
}

type themesDump struct {
	List           []page.ThemeInfo
	ContainerNames []string
	Themes         []themeDump // 저장소의 내장 테마는 재료가 {"builtin":"repo"} 인 표본에만 싣는다
}

func themesView(out []any) []any {
	ts, _ := out[0].(*page.Themes)
	if ts == nil {
		return []any{nil, out[1]}
	}
	d := themesDump{List: ts.List(), ContainerNames: ts.ContainerNames()}
	users := false
	for _, i := range d.List {
		users = users || i.User
	}
	for _, i := range d.List {
		t, ok := ts.Get(i.Name)
		if !ok || i.Error != "" || users != t.User {
			continue
		}
		c := *t
		c.CSS, c.Fonts, c.LogoURL = rec.Rev(c.CSS, ts.Rev), rec.Rev(c.Fonts, ts.Rev), rec.Rev(c.LogoURL, ts.Rev)
		d.Themes = append(d.Themes, themeDump{Theme: c, GroupWarning: t.GroupWarning(),
			Scoped: rec.Rev(t.StyleSheet(page.CSSMode{}), ts.Rev), Unscoped: rec.Rev(t.StyleSheet(page.CSSMode{Unscoped: true}), ts.Rev)})
	}
	return []any{d, out[1]}
}

// docNode 는 문서 모델의 노드 하나다 — 종류·줄과, 그 종류에 맞는 조회 함수의 답.
type docNode struct {
	Kind       string
	Line       int
	Heading    *mdoc.HeadingInfo
	Image      *mdoc.ImageInfo
	Link       *string // 막은 링크면 nil
	AutoLabel  string
	RawTag     *string // 버린 태그면 nil
	Breaks     int
	Math       *string // 그리지 못한 수식이면 nil
	MathSource string
	Diagram    *mdoc.DiagramPic
	Code       *mdoc.CodeInfo
	CodeSource *mdoc.CodeSource
	CodeText   string
	Text       string
	Children   []docNode
}

type docDump struct {
	Result   mdoc.Result
	Source   []byte
	RawLines []string
	Root     *docNode
}

func docView(out []any) []any {
	d, _ := out[0].(*mdoc.Doc)
	if d == nil {
		return []any{nil, out[1]}
	}
	dump := docDump{Result: d.Result, Source: d.Source(), RawLines: d.RawLines()}
	if d.Root() != nil {
		n := dumpNode(d, d.Root())
		dump.Root = &n
	}
	return []any{dump, out[1]}
}

func dumpNode(d *mdoc.Doc, n ast.Node) docNode {
	o := docNode{Kind: n.Kind().String(), Line: d.Line(n)}
	opt := func(s string, ok bool) *string {
		if !ok {
			return nil
		}
		return &s
	}
	switch n := n.(type) {
	case *ast.Heading:
		h := d.Heading(n)
		o.Heading = &h
	case *ast.Image:
		i := d.Image(n)
		o.Image = &i
	case *ast.Link:
		o.Link = opt(d.Link(n))
	case *ast.AutoLink:
		o.Link, o.AutoLabel = opt(d.Link(n)), d.AutoLinkLabel(n)
	case *ast.RawHTML:
		o.RawTag = opt(d.RawTag(n))
	case *ast.HTMLBlock:
		o.Breaks = d.BreakBlock(n)
	case *mdoc.MathInline, *mdoc.MathBlock:
		o.Math, o.MathSource = opt(d.Math(n)), d.MathSource(n)
	case *ast.CodeBlock:
		o.CodeText = d.CodeText(n)
	case *ast.FencedCodeBlock:
		c := d.Code(n)
		o.Code, o.CodeText, o.Math = &c, d.CodeText(n), opt(d.Math(n))
		if s, ok := d.CodeSource(n); ok {
			o.CodeSource = &s
		}
		if p, ok := d.Diagram(n); ok {
			o.Diagram = &p
		}
	case *ast.Text, *ast.String:
		o.Text = d.Text(n)
	}
	for c := n.FirstChild(); c != nil; c = c.NextSibling() {
		o.Children = append(o.Children, dumpNode(d, c))
	}
	return o
}
