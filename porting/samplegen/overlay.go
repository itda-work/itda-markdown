package main

import (
	"encoding/json"
	"fmt"
	"go/ast"
	"go/build"
	"go/parser"
	"go/token"
	"os"
	"path"
	"path/filepath"
	"sort"
	"strconv"
	"strings"

	"github.com/itda-work/itda-markdown/porting/rec"
)

// 기록 코드를 얹는 overlay. 지금 소스에서 표본 함수의 선언 이름만 바꾸고(줄 번호는 그대로다), 같은 이름의 감싼 함수를 새 파일에 둔다.
// 바꾼 소스는 dir(저장소 밖)에만 쓴다.

const origPrefix = "samplesOrig_"

// 테마·문서 경로를 다루는 함수는 재료를 적어야 해서 감싼 소스를 손으로 둔다. 서명이 바뀌면 overlay 가 컴파일되지 않는다.
const (
	wrapRenderViewOpts = `func renderViewOpts(src []byte, path string, ts *Themes, themeOverride string, opts mdoc.Options) View {
	c := rec.Begin("page.RenderViewOpts")
	if c == nil {
		return samplesOrig_renderViewOpts(src, path, ts, themeOverride, opts)
	}
	samplesFolder(path, &opts)
	c.Arg(&src)
	c.Path(path)
	c.Arg(&ts)
	c.Arg(&themeOverride)
	c.Arg(&opts)
	v := samplesOrig_renderViewOpts(src, path, ts, themeOverride, opts)
	r := v
	r.EditorTokens = v.EditorCodeBlocks()
	r.HTML, r.Logo = rec.Rev(v.HTML, v.ThemeRev), rec.Rev(v.Logo, v.ThemeRev)
	c.End(r)
	return v
}

// samplesFolder 는 렌더가 디스크에서 읽을 폴더 기본값을 미리 읽어 옵션에 넣는다 — 표본은 디스크를 보지 않는다.
func samplesFolder(path string, opts *mdoc.Options) {
	if path != "" && opts.FolderMeta == nil {
		if opts.FolderMeta = findFolderMetas(path); opts.FolderMeta == nil {
			opts.FolderMeta = []mdoc.FolderMeta{}
		}
	}
}
`
	wrapCheckOpts = `func CheckOpts(src []byte, path string, ts *Themes, opts mdoc.Options) (CheckResult, error) {
	c := rec.Begin("page.CheckOpts")
	if c == nil {
		return samplesOrig_CheckOpts(src, path, ts, opts)
	}
	samplesFolder(path, &opts)
	c.Arg(&src)
	c.Path(path)
	c.Arg(&ts)
	c.Arg(&opts)
	r, err := samplesOrig_CheckOpts(src, path, ts, opts)
	c.End(r, err)
	return r, err
}
`
	wrapLoadThemes = `func LoadThemes(fsys fs.FS) (*Themes, error) {
	c := rec.Begin("page.LoadThemes")
	spec, bad := rec.ThemesSpec(fsys, "")
	ts, err := samplesOrig_LoadThemes(fsys)
	samplesThemes(c, spec, bad, ts, err)
	return ts, err
}

// samplesThemes 는 묶음의 재료를 기억한다 — 다른 기록 안에서 불러온 묶음도 뒤에 인자로 온다.
func samplesThemes(c *rec.Call, spec []byte, bad string, ts *Themes, err error) {
	if err == nil {
		rec.SetThemes(ts, spec)
	}
	if c == nil {
		return
	}
	c.Raw(spec, bad)
	if err != nil {
		c.End(nil, err)
		return
	}
	c.End(ts.List(), err)
}
`
	wrapLoadThemeSet = `func LoadThemeSet(builtin fs.FS, userDir string) (*Themes, error) {
	c := rec.Begin("page.LoadThemeSet")
	spec, bad := rec.ThemesSpec(builtin, userDir)
	ts, err := samplesOrig_LoadThemeSet(builtin, userDir)
	samplesThemes(c, spec, bad, ts, err)
	return ts, err
}
`
)

// testMain 은 시험이 끝나면 거둔 것을 적는다. 바깥 시험 패키지(_test)에 둔다 — 안쪽에 두면 themes 처럼 rec 이 부르는 패키지가 고리가 된다.
const testMain = `package %s_test

import (
	"testing"

	"github.com/itda-work/itda-markdown/porting/rec"
)

func TestMain(m *testing.M) { rec.Main(m.Run) }
`

// writeOverlay 는 overlay JSON 을 만들어 그 경로를 돌려준다. 함수마다의 서명도 돌려준다(manifest 에 적는다).
// testPkgs(패키지 폴더 → 패키지 이름)마다 TestMain 을 더한다.
func writeOverlay(root, dir string, testPkgs map[string]string) (string, map[string]string, error) {
	replace := map[string]string{}
	sigs := map[string]string{}
	byPkg := map[string][]target{}
	for _, t := range targets {
		if t.tool {
			sigs[t.id()] = t.sig
			continue
		}
		byPkg[t.pkg] = append(byPkg[t.pkg], t)
	}
	n := 0
	put := func(abs string, b []byte) error {
		n++
		p := filepath.Join(dir, fmt.Sprintf("%03d_%s", n, filepath.Base(abs)))
		replace[abs] = p
		return os.WriteFile(p, b, 0o644)
	}
	for _, pkg := range sortedKeys(byPkg) {
		fns, err := parsePkg(filepath.Join(root, pkg))
		if err != nil {
			return "", nil, err
		}
		edits := map[string][]int{} // 파일 → 이름을 바꿀 자리
		imports := map[string]string{"rec": strconv.Quote(modulePath + "/porting/rec")}
		var body strings.Builder
		for _, t := range byPkg[pkg] {
			pub, ok := fns[t.name]
			if !ok {
				return "", nil, fmt.Errorf("%s 에 함수 %s 가 없음", pkg, t.name)
			}
			sigs[t.id()] = "func " + t.name + pub.text(pub.decl.Type.Pos(), pub.decl.Type.End())
			f := pub
			if t.hook != "" {
				if f, ok = fns[t.hook]; !ok {
					return "", nil, fmt.Errorf("%s 에 함수 %s 가 없음", pkg, t.hook)
				}
			}
			edits[f.file] = append(edits[f.file], f.offset(f.decl.Name.Pos()))
			src := t.wrap
			if src == "" {
				src = f.wrapper(t.id())
			}
			if t.direct {
				src = strings.Replace(src, "rec.Begin(", "rec.BeginDirect(", 1)
			}
			if err := f.usedImports(src, imports); err != nil {
				return "", nil, err
			}
			body.WriteString("\n" + src)
		}
		for file, at := range edits {
			b, err := os.ReadFile(file)
			if err != nil {
				return "", nil, err
			}
			sort.Sort(sort.Reverse(sort.IntSlice(at)))
			s := string(b)
			for _, i := range at {
				s = s[:i] + origPrefix + s[i:]
			}
			if err := put(file, []byte(s)); err != nil {
				return "", nil, err
			}
		}
		head := "package " + fns[byPkg[pkg][0].name].pkg + "\n\nimport (\n"
		for _, name := range sortedKeys(imports) {
			head += "\t" + name + " " + imports[name] + "\n"
		}
		if err := put(filepath.Join(root, pkg, rec.OverlayFile), []byte(head+")\n"+body.String())); err != nil {
			return "", nil, err
		}
	}
	for pkg, name := range testPkgs {
		if err := put(filepath.Join(root, pkg, "zz_samples_main_test.go"), fmt.Appendf(nil, testMain, name)); err != nil {
			return "", nil, err
		}
	}
	b, err := json.Marshal(map[string]any{"Replace": replace})
	if err != nil {
		return "", nil, err
	}
	p := filepath.Join(dir, "overlay.json")
	return p, sigs, os.WriteFile(p, b, 0o644)
}

type goFunc struct {
	pkg, file, src string
	fset           *token.FileSet
	decl           *ast.FuncDecl
	ast            *ast.File
}

func (f goFunc) offset(p token.Pos) int { return f.fset.Position(p).Offset }

func (f goFunc) text(from, to token.Pos) string {
	s := f.src[f.offset(from):f.offset(to)]
	return s[strings.IndexByte(s, '('):] // "func Name(" 의 앞을 뺀다
}

func parsePkg(dir string) (map[string]goFunc, error) {
	names, err := filepath.Glob(filepath.Join(dir, "*.go"))
	if err != nil {
		return nil, err
	}
	out := map[string]goFunc{}
	for _, p := range names {
		if strings.HasSuffix(p, "_test.go") {
			continue
		}
		if ok, err := build.Default.MatchFile(dir, filepath.Base(p)); err != nil || !ok {
			continue
		}
		b, err := os.ReadFile(p)
		if err != nil {
			return nil, err
		}
		fset := token.NewFileSet()
		file, err := parser.ParseFile(fset, p, b, 0)
		if err != nil {
			return nil, err
		}
		for _, d := range file.Decls {
			if fd, ok := d.(*ast.FuncDecl); ok && fd.Recv == nil {
				out[fd.Name.Name] = goFunc{pkg: file.Name.Name, file: p, src: string(b), fset: fset, decl: fd, ast: file}
			}
		}
	}
	return out, nil
}

// wrapper 는 인자와 결과를 그대로 넘기며 적는 함수다.
func (f goFunc) wrapper(id string) string {
	typeText := func(e ast.Expr) string { return f.src[f.offset(e.Pos()):f.offset(e.End())] }
	var params, args, results, outs []string
	for _, p := range f.decl.Type.Params.List {
		for range max(len(p.Names), 1) {
			a := fmt.Sprintf("a%d", len(args))
			args = append(args, a)
			params = append(params, a+" "+typeText(p.Type))
		}
	}
	for _, r := range f.decl.Type.Results.List {
		for range max(len(r.Names), 1) {
			o := fmt.Sprintf("r%d", len(outs))
			outs = append(outs, o)
			results = append(results, typeText(r.Type))
		}
	}
	name := f.decl.Name.Name
	call := origPrefix + name + "(" + strings.Join(args, ", ") + ")"
	s := "func " + name + "(" + strings.Join(params, ", ") + ") (" + strings.Join(results, ", ") + ") {\n"
	s += "\tc := rec.Begin(" + strconv.Quote(id) + ")\n\tif c == nil {\n\t\treturn " + call + "\n\t}\n"
	for _, a := range args {
		s += "\tc.Arg(&" + a + ")\n"
	}
	o := strings.Join(outs, ", ")
	return s + "\t" + o + " := " + call + "\n\tc.End(" + o + ")\n\treturn " + o + "\n}\n"
}

// usedImports 는 감싼 소스가 쓰는 패키지를 원래 파일의 import 에서 찾아 더한다.
func (f goFunc) usedImports(src string, imports map[string]string) error {
	file, err := parser.ParseFile(token.NewFileSet(), "", "package p\n"+src, 0)
	if err != nil {
		return err
	}
	have := map[string]string{}
	for _, im := range f.ast.Imports {
		p, _ := strconv.Unquote(im.Path.Value)
		name := path.Base(p)
		if im.Name != nil {
			name = im.Name.Name
		}
		have[name] = im.Path.Value
	}
	ast.Inspect(file, func(n ast.Node) bool {
		if s, ok := n.(*ast.SelectorExpr); ok {
			if x, ok := s.X.(*ast.Ident); ok && have[x.Name] != "" {
				imports[x.Name] = have[x.Name]
			}
		}
		return true
	})
	return nil
}
