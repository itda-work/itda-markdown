// pagegen 은 표본(porting/samples)이 닿지 않는 page 의 입력을 지어내 Go 판의 답을 적는다 — 테마 CSS·theme.json, 사용자 테마 폴더와 폴더
// 기본값(_metadata.yml)의 링크·FIFO·크기·권한, 회사 테마 만들기, View·CheckResult 의 JSON, 경로 함수.
//
//	go run ./porting/pagegen <씨> <수> <저장소 밖 폴더>
//
// 폴더에 cases.jsonl 과 거기서 가리키는 파일들을 만든다. Rust 쪽은 crates/page 의 matches_go_on_fuzz 가 같은 폴더를 읽는다(just page-fuzz).
package main

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"math/rand/v2"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"testing/fstest"

	"github.com/itda-work/itda-markdown/mdoc"
	"github.com/itda-work/itda-markdown/page"
)

// line 은 cases.jsonl 의 한 줄이다. 글은 UTF-8 이 아닐 수 있어 base64 로 적힌다([]byte).
type line struct {
	Kind string   `json:"kind"`
	In   [][]byte `json:"in"`
	Out  []byte   `json:"out"`
}

type gen struct {
	r    *rand.Rand
	dir  string
	w    *json.Encoder
	css  []string // 저장소 테마 CSS 의 규칙들
	docs []string
	ts   *page.Themes
	n    map[string]int
}

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "pagegen:", err)
		os.Exit(1)
	}
}

func run(args []string) error {
	if len(args) != 3 {
		return errors.New("쓰는 법: pagegen <씨> <수> <저장소 밖 폴더>")
	}
	seed, err := strconv.ParseUint(args[0], 10, 64)
	if err != nil {
		return err
	}
	n, err := strconv.Atoi(args[1])
	if err != nil {
		return err
	}
	dir, err := workDir(args[2])
	if err != nil {
		return err
	}
	f, err := os.Create(filepath.Join(dir, "cases.jsonl"))
	if err != nil {
		return err
	}
	defer f.Close()
	buf := bufio.NewWriter(f)
	g := &gen{r: rand.New(rand.NewPCG(seed, 7)), dir: dir, w: json.NewEncoder(buf), n: map[string]int{}}
	if err := g.sources(); err != nil {
		return err
	}
	// 홈 폴더에서 멈추는 것도 본다. Rust 쪽 시험도 같은 HOME 으로 돈다
	if err := os.Setenv("HOME", filepath.Join(dir, "trees", "home")); err != nil {
		return err
	}
	for i := range n {
		g.themes(false)
		g.themes(true)
		g.themes(true)
		g.themes(true)
		g.paths()
		if i%4 == 0 {
			g.view()
		}
		if i%20 == 0 {
			g.userDir(i)
			g.folderTree(i)
			g.create(i)
		}
	}
	for _, k := range slices.Sorted(func(yield func(string) bool) {
		for k := range g.n {
			if !yield(k) {
				return
			}
		}
	}) {
		fmt.Printf("%s: %d\n", k, g.n[k])
	}
	return buf.Flush()
}

// workDir 은 저장소 밖의 빈 자리 <dir>/page 를 새로 만든다. 앞서 만든 것은 지운다.
func workDir(dir string) (string, error) {
	abs, err := filepath.Abs(dir)
	if err != nil {
		return "", err
	}
	if abs, err = filepath.EvalSymlinks(abs); err != nil {
		return "", err
	}
	cwd, err := os.Getwd()
	if err != nil {
		return "", err
	}
	if rel, err := filepath.Rel(cwd, abs); err == nil && filepath.IsLocal(rel) {
		return "", fmt.Errorf("%s 는 저장소 안이다", dir)
	}
	dir = filepath.Join(abs, "page")
	if _, err := os.Lstat(dir); err == nil {
		if _, err := os.Lstat(filepath.Join(dir, "cases.jsonl")); err != nil {
			return "", fmt.Errorf("%s 는 이 도구가 만든 폴더가 아니다", dir)
		}
		// 권한을 없앤 폴더도 지운다
		_ = filepath.WalkDir(dir, func(p string, d fs.DirEntry, _ error) error {
			if d != nil && d.IsDir() {
				_ = os.Chmod(p, 0o755)
			}
			return nil
		})
		if err := os.RemoveAll(dir); err != nil {
			return "", err
		}
	}
	return dir, os.MkdirAll(dir, 0o755)
}

// sources 는 고칠 거리를 모은다: 저장소의 테마 CSS 와 명세의 문서들.
func (g *gen) sources() error {
	files, err := filepath.Glob("themes/*/theme.css")
	if err != nil || len(files) == 0 {
		return fmt.Errorf("themes/*/theme.css 가 없음 — 저장소 뿌리에서 돌린다 (%v)", err)
	}
	for _, p := range files {
		b, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		for r := range strings.SplitAfterSeq(string(b), "}\n") {
			if len(r) < 600 {
				g.css = append(g.css, r)
			}
		}
	}
	docs, err := filepath.Glob("spec/*.md")
	if err != nil {
		return err
	}
	for _, p := range docs {
		b, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		g.docs = append(g.docs, strings.Split(string(b), "\n\n")...)
	}
	g.ts, err = page.BuiltinThemes()
	return err
}

func (g *gen) put(kind, out string, in ...string) {
	l := line{Kind: kind, Out: []byte(out)}
	for _, s := range in {
		l.In = append(l.In, []byte(s))
	}
	if err := g.w.Encode(l); err != nil {
		panic(err)
	}
	g.n[kind]++
}

func (g *gen) pick(l ...string) string { return l[g.r.IntN(len(l))] }

func (g *gen) one(n int) bool { return g.r.IntN(n) == 0 }

// mutate 는 가끔 바이트를 지우거나 조각을 끼운다.
func (g *gen) mutate(s string, pieces []string) string {
	for g.one(3) {
		at := g.r.IntN(len(s) + 1)
		if g.one(2) {
			s = s[:at] + s[min(len(s), at+1+g.r.IntN(4)):]
		} else {
			s = s[:at] + g.pick(pieces...) + s[at:]
		}
	}
	return s
}

func must(err error) {
	if err != nil {
		panic(err)
	}
}

// ---- 테마 하나(theme.json·theme.css)

var cssPieces = []string{
	"@import", "@im/**/port", "@IMPORT url(assets/a.png);", "@import \"a.css\";", "@\\69mport 'x';",
	"url(", "u/**/rl(", "url/**/(", "url(assets/a.png)", "url( \"assets/a.png\" )", "URL('assets/a.png')", "url(assets/./a.png)", "url(assets/none.png)",
	"url(\"https://evil.example/a\")", "url(//evil.example/a)", "url(data:image/png;base64,AA)", "url(assets/../../x.png)", "url(/assets/a.png)",
	"url(assets/a.png?x)", "url(assets/a.png#x)", "url(assets\\a.png)", "url(\"assets/a.png\")", "url(\u00a0assets/a.png)", "url(\vassets/a.png)", "url(\"assets/a.png\"", "\\75rl(assets/a.png)", "url(assets/.a.png)", "url(ASSETS/a.png)",
	"image-set(\"a.png\" 1x)", "-webkit-image-set(", "a-image-set(", "src(\"x\")", "\u017frc(", "cro\u017f\u017f-fade(", "image(", "element(#a)", "paint(x)", "-\u017frc(", "\uac00image(", "IMAGE-SET(",
	"@media print {", "@media print{.a{color:red}}", "@supports (color: red) {", "@SUPPORTS not (x){", "@media print;", "@layer a;", "@layer a{.b{}}", "@page{margin:0}", "@keyframes a{0%{top:0}12.5%{top:1px}}", "@property --x{syntax:'*'}", "@namespace x url(assets/a.png);", "@charset \"utf-8\";", "@{}", "@media\u00a0print{}",
	"@font-face{font-family:\"회사\";src:url(assets/f.woff2)}", "@font-face { font-family: X; src: url(\"assets/f.woff2\") format('woff2'); font-weight: 400 }", "@font-face{font-family:Pretendard;src:url(assets/f.woff2)}", "@font-face{font-family:'SF MONO ';src:url(assets/f.woff2)}",
	"@font-face{font-family:x;src:url(assets/a.png)}", "@font-face{font-family:x;src:local(\"x\")}", "@font-face{src:url(assets/f.woff2)}", "@font-face{font-family:x;x;src:url(assets/f.woff2)}", "@font-face{font-family:x;size:1;src:url(assets/f.woff2)}", "@media print{@font-face{font-family:x;src:url(assets/f.woff2)}}", "@font-face;",
	"{", "}", "(", ")", "[", "]", ";", ":", ",", "\"", "'", "\\", "/*", "*/", "/* 주석 */", "/*/", "\n", "\r\n", "\f", "\v", "\t", " ", "\u00a0", "\u3000", "\xff", "\xed\xa0\x80", "\x00", "\u0130", "\u212a", "\u017f",
	":scope", ":SCOPE .a{}", ":root{--x:1}", ":root-x{}", "html{color:red}", "body .a{}", ".body{}", "HTML>.a{}", "a,body{}", "b body.x{}", ":host{}", ":ho\u017ft{}", ":host(.a){}", ":hosted{}", "&{}", ".a &{}", ".a{&:hover{}}", ":not(body){}", ".a\vbody{}",
	"</style", "</STYLE>", "expression(", "expression (", "EXPRESSION(", "javascript:", "java/**/script:", "behavior:", "behavior :", "-moz-binding",
	".a{color:red}", ".가나 , .a-b_1{}", ".1a{}", ".a\\.b{}", ".a\\", ".a.b.c{}", ".a{.b{}}", "a{b:c;}", ".{}", "..a{}", ".\xffa{}", ".é{}", "#a{content:\".x{\"}", "a", "가 나 다",
	".sc-title{font-size:calc(40pt * var(--slide-scale))}", ".slide-x{font-size:12pt}", ".ss-a,.b{font:bold 1em x}", ".slide-foot{font-size:9pt}", ".sc-a{font-size:calc(var(--slide-title-size) * 0.86 * var(--slide-scale))}", ".sc-a{font-size:1.2em !important}", ".sc-a{FONT-SIZE:calc(1pt*2pt*var(--slide-scale))}", ".sc-a:is(.b,.c){font-size:calc(13pt * var(--slide-body-scale, var(--slide-scale)))}", ".page.slide{font-size:.5%}",
}

func (g *gen) cssText() string {
	var b strings.Builder
	for range g.r.IntN(7) {
		if g.one(3) {
			b.WriteString(g.mutate(g.css[g.r.IntN(len(g.css))], cssPieces))
		} else {
			b.WriteString(g.pick(cssPieces...))
		}
		b.WriteString(g.pick("", "", " ", "\n"))
	}
	return b.String()
}

var jsonStrings = []string{
	`""`, `"a"`, `"회사"`, `"classic"`, `"x"`, `"y"`, `"none"`, `"#1f3a5f"`, `"#ABCDEF"`, `"red"`, `"20mm"`, `"0"`, `"1.5cm"`, `"1.cm"`, `".5mm"`, `"5"`, `"a\nb"`, `"a\u0000"`, `"{a}"`, `"never"`, `"auto"`, `"assets/a.png"`, `"assets/f.woff2"`, `"assets/none.png"`, `"../a.png"`, `"assets/../assets/a.png"`,
	`"url(x)"`, `"URL (x)"`, `"a;b"`, `"a\\b"`, `"image-set(x)"`, `"\u017frc(x)"`, `"@x"`, `"/*"`, `"expression(1)"`, `"oklch(from var(--accent) 0.95 0.02 h)"`, `"oklch(from var(--accent) l c h)"`, `"oklch(from var(--accent) calc(l + 0.1) calc(c * 0.5) h)"`, `"oklch(from var(--accent) calc(l - 1.2.3) c h)"`, `"oklch(from var(--none) l c h)"`, `"oklch(from red l c h)"`,
	`"basic"`, `"dark"`, `"정체불명"`, `"{organization} · {title}"`, `"{page} / {pages}"`, `"\ud800"`, `"\ud83d\ude00"`, "\"\xff\"", `"\u2028<&>"`, `"gongmun"`, `"gaejosik"`, `"plain"`, `"always"`, `"` + strings.Repeat("긴", 70) + `"`, `"` + strings.Repeat("a", 401) + `"`, `"\x"`, `"\u12"`, "\"\t\"",
}

var jsonOthers = []string{"null", "true", "false", "0", "-1", "1.5e3", "01", "1.", "[]", "{}", "[1]", `["a"]`, `["a", null, "b"]`, `["gaejosik", "gongmun"]`, `["plain", "gongmun"]`, `{"a": 1}`, `{"a": "b"}`, `{"a": null}`, `[[["a"]]]`, "nul", "tru", "", "\u00a0"}

func (g *gen) jsonString() string { return g.pick(jsonStrings...) }

// value 는 대개 형이 맞는 값, 가끔 아무 값이다.
func (g *gen) value(want string) string {
	if g.one(9) {
		if g.one(3) {
			return g.jsonString()
		}
		return g.pick(jsonOthers...)
	}
	object := func(keys []string, val func() string) string {
		var kvs []string
		for range g.r.IntN(4) {
			kvs = append(kvs, g.pick(keys...)+": "+val())
		}
		return "{" + strings.Join(kvs, ", ") + "}"
	}
	switch want {
	case "list":
		var l []string
		for range g.r.IntN(4) {
			l = append(l, g.jsonString())
		}
		return "[" + strings.Join(l, ",") + "]"
	case "tokens":
		return object([]string{`"--accent"`, `"--accent"`, `"--bg"`, `"--a-1"`, `"--h2-color"`, `"--ui-x"`, `"--wails-draggable"`, `"--page-w"`, `"--A"`, `"color"`, `"--"`, `"--가"`, `"--page-margin-top"`}, func() string {
			if g.one(2) {
				return g.pick(`"#1f3a5f"`, `"#c02942"`, `"1px"`, `"var(--accent)"`)
			}
			return g.jsonString()
		})
	case "map":
		return object([]string{`"organization"`, `"수신"`, `"doc-no"`, `"a b"`, `""`, `"title"`, `"` + strings.Repeat("가", 41) + `"`, `"\u0000"`, `"<b>"`}, g.jsonString)
	case "margin":
		return object([]string{`"top"`, `"right"`, `"bottom"`, `"left"`, `"Top"`, `"center"`}, func() string { return g.value("length") })
	case "slots":
		return object([]string{`"left"`, `"center"`, `"right"`, `"LEFT"`, `"top"`}, func() string { return g.pick(`"{title}"`, `"{page}"`, `null`, `""`, `"x"`, `1`) })
	case "length":
		return g.pick(`"20mm"`, `"1.5cm"`, `"0"`, `"12pt"`, `"5"`, `"-1mm"`, `"1e2mm"`)
	case "bool":
		return g.pick("true", "false")
	case "break":
		return g.pick("true", "false", `"always"`, `"no"`, `1`, `[ 1 ]`)
	case "style":
		return g.pick(`"gongmun"`, `"plain"`, `["gaejosik","gongmun"]`, `["gongmun", null]`, `[1]`, `[]`, `"x"`, `[ "plain" , "plain" ]`)
	case "extends":
		return g.pick(`"y"`, `"y"`, `""`, `"x"`, `"none"`)
	case "group":
		return g.pick(`"basic"`, `"vivid"`, `"x"`, `""`)
	case "cover":
		return g.pick(`"never"`, `"auto"`, `""`)
	case "logo":
		return g.pick(`"assets/a.png"`, `"assets/A.SVG"`, `"assets/f.woff2"`, `"assets/none.png"`, `"a.png"`, `"assets/./a.png"`, `"assets/.a.png"`, `"/assets/a.png"`)
	}
	return g.jsonString()
}

var themeKeys = [][2]string{
	{"name", ""}, {"title", ""}, {"description", ""}, {"extends", "extends"}, {"aliases", "list"}, {"group", "group"}, {"tokens", "tokens"}, {"tokens", "tokens"}, {"derived", "tokens"},
	{"margin", "margin"}, {"header", "slots"}, {"footer", "slots"}, {"cover", "cover"}, {"meta", "list"}, {"labels", "map"}, {"logo", "logo"}, {"defaults", "map"}, {"h1-break", "break"},
	{"toc-break", "bool"}, {"list-style", "style"},
}

func (g *gen) themeJSON() string {
	var kvs []string
	for range g.r.IntN(5) {
		k := themeKeys[g.r.IntN(len(themeKeys))]
		name := k[0]
		switch g.r.IntN(30) {
		case 0:
			name = strings.ToUpper(name)
		case 1:
			name = strings.ReplaceAll(name, "s", "\u017f")
		case 2:
			name = strings.ReplaceAll(name, "k", "\u212a")
		case 3:
			name = g.pick("x", "", "a~b/c", "h1_break", "\\u0074itle")
		}
		kvs = append(kvs, `"`+name+`": `+g.value(k[1]))
	}
	head := ""
	if g.one(20) {
		head = g.pick(" \n", "\ufeff", "\v")
	}
	s := head + "{" + strings.Join(kvs, g.pick(", ", ",\n  ", ",")) + "}" + g.pick("", "", "", "\n", " x", "{}")
	if g.one(12) {
		s = g.pick(jsonOthers...)
	}
	if g.one(8) {
		s = g.mutate(s, append(jsonOthers, `"`, ",", ":", "{", "}", "[", "]", "\\", "\x00", "\xff", " "))
	}
	return s
}

var revRe = regexp.MustCompile(`\?v=\d+`)

// maskRev 는 불러올 때마다 오르는 판을 자리표로 바꾼다.
func maskRev(s string) string { return revRe.ReplaceAllString(s, "?v=REV") }

func marshal(v any) string {
	b, err := json.Marshal(v)
	must(err)
	return string(b)
}

func dump(ts *page.Themes, err error) string {
	if err != nil {
		return "오류: " + err.Error()
	}
	var b strings.Builder
	list := ts.List()
	fmt.Fprintln(&b, marshal(list))
	fmt.Fprintln(&b, strings.Join(ts.ContainerNames(), " "))
	for _, i := range list {
		if t, ok := ts.Get(i.Name); ok && i.Error == "" {
			fmt.Fprintln(&b, i.Name, t.Hash, t.GroupWarning())
			if i.User || len(list) < 5 {
				fmt.Fprintln(&b, marshal(t))
				b.WriteString(t.StyleSheet(page.CSSMode{Unscoped: true}))
				b.WriteString(t.StyleSheet(page.CSSMode{FakeNoRelColor: true}))
			}
		}
	}
	if len(list) < 5 {
		fmt.Fprintln(&b, strings.Join(page.BuiltinThemeProblems(ts), "\n"))
	}
	w := ts.WithoutUser("왜")
	fmt.Fprintln(&b, len(w.List()), strings.Join(w.ContainerNames(), " ") == strings.Join(ts.ContainerNames(), " "))
	return maskRev(b.String())
}

func (g *gen) themeFiles(name string) map[string]string {
	f := map[string]string{name + "/theme.json": g.pick("{}", g.themeJSON(), g.themeJSON(), g.themeJSON()), name + "/assets/a.png": "그림", name + "/assets/f.woff2": "글꼴"}
	if g.one(2) {
		f[name+"/theme.css"] = g.cssText()
	}
	if g.one(6) {
		f[name+"/template.md"] = g.pick("# 새 문서\n", "", "\xff")
	}
	if g.one(8) {
		f[name+"/"+g.pick("assets/A.SVG", "a.js", ".DS_Store", "assets/.x/a.exe", "theme.css~", "#theme.css#", "#", "assets/b/c/d/e/f.png", "assets/b/c/d.png", "README.MD", "x", "x.")] = "x"
	}
	return f
}

// themes 는 메모리 묶음 하나다. x 가 y 를 물려받을 수 있다. cssOnly 면 theme.json 은 성하고 CSS 만 흔든다.
func (g *gen) themes(cssOnly bool) {
	files := g.themeFiles("x")
	if cssOnly {
		files["x/theme.json"], files["x/theme.css"] = `{"extends":"y"}`, g.cssText()
		files["y/theme.json"] = "{}"
	} else if g.one(3) {
		for p, s := range g.themeFiles("y") {
			files[p] = s
		}
	} else {
		files["y/theme.json"] = `{"tokens":{"--accent":"#1f3a5f"},"logo":"","labels":{"date":"날짜"}}`
	}
	if g.one(15) {
		files[g.pick("Big/theme.json", "a b/theme.json", ".git/x", "낱파일", "\u1100\u1161/theme.json")] = "{}"
	}
	mfs := fstest.MapFS{}
	var in []string
	for _, p := range slices.Sorted(func(yield func(string) bool) {
		for p := range files {
			if !yield(p) {
				return
			}
		}
	}) {
		mfs[p] = &fstest.MapFile{Data: []byte(files[p])}
		in = append(in, p, files[p])
	}
	if out, ok := g.stable(func() string { return dump(page.LoadThemes(mfs)) }); ok {
		g.put("themes", out, in...)
	}
}

// ---- 경로와 이름

func (g *gen) paths() {
	one := func() string {
		var b strings.Builder
		for range g.r.IntN(7) {
			b.WriteString(g.pick("/", "/", "..", ".", "a", "b", "a.b", "가", "\xff", "\\", "C:", "//"))
		}
		return b.String()
	}
	a, b := one(), one()
	rel, err := filepath.Rel(a, b)
	if err != nil {
		rel = "오류"
	}
	g.put("path", strings.Join([]string{filepath.Clean(a), filepath.Dir(a), filepath.Base(a), filepath.Ext(a), filepath.Join(a, b), rel}, "\x00"), a, b)
	name := ""
	for range g.r.IntN(45) {
		name += g.pick("a", "z", "0", "-", "_", "가", "힣", "ㄱ", "A", " ", "\xff", "a", "b", "c", "d")
		if g.one(12) {
			break
		}
	}
	g.put("name", fmt.Sprint(page.ValidThemeName(name), page.FolderMetaStop(a)), name, a)
}

// ---- 디스크의 폴더

func write(p, s string) {
	must(os.MkdirAll(filepath.Dir(p), 0o755))
	must(os.WriteFile(p, []byte(s), 0o644))
}

// sparse 는 자리만 큰 파일이다.
func sparse(p string, size int64) {
	write(p, "")
	must(os.Truncate(p, size))
}

// userDir 은 사용자 테마 폴더 하나다. 링크·FIFO·크기·권한·깊이를 섞는다.
func (g *gen) userDir(i int) {
	dir := filepath.Join(g.dir, "users", strconv.Itoa(i))
	must(os.MkdirAll(dir, 0o755))
	outside := filepath.Join(g.dir, "users", "outside")
	write(filepath.Join(outside, "theme.json"), "{}")
	write(filepath.Join(outside, "a.png"), "밖")
	for t := range 6 {
		name := fmt.Sprintf("t%d", t)
		for p, s := range g.themeFiles(name) {
			write(filepath.Join(dir, p), s)
		}
		d := filepath.Join(dir, name)
		switch g.r.IntN(22) {
		case 0:
			must(os.Symlink(filepath.Join(outside, "a.png"), filepath.Join(d, "assets", "l.png")))
		case 1:
			must(os.Symlink(outside, filepath.Join(d, "assets", "out")))
		case 2:
			must(os.Symlink("a.png", filepath.Join(d, "assets", ".hidden.png")))
		case 3:
			must(mkfifo(filepath.Join(d, "assets", "p.png")))
		case 4:
			sparse(filepath.Join(d, "assets", "big.png"), 8<<20+int64(g.r.IntN(2)))
		case 5:
			for k := range 5 {
				sparse(filepath.Join(d, "assets", fmt.Sprintf("b%d.png", k)), 7<<20)
			}
		case 6:
			for k := range 196 + g.r.IntN(6) {
				write(filepath.Join(d, "assets", fmt.Sprintf("m%d.png", k)), "")
			}
		case 7:
			must(os.Chmod(filepath.Join(d, "assets", "a.png"), 0))
		case 8:
			must(os.Chmod(filepath.Join(d, "assets"), 0))
		case 9:
			must(os.MkdirAll(filepath.Join(d, "a/b/c/d/e"), 0o755))
		case 10:
			must(os.MkdirAll(filepath.Join(d, "a/b/c/d"), 0o755))
		case 11:
			must(os.Remove(filepath.Join(d, "theme.json")))
		case 12:
			must(os.Remove(filepath.Join(d, "theme.json")))
			must(os.MkdirAll(filepath.Join(d, "theme.json"), 0o755))
		case 13:
			must(os.Symlink(d, filepath.Join(dir, "linked-"+name)))
		case 14:
			sparse(filepath.Join(d, "theme.json"), 64<<10+int64(g.r.IntN(2)))
		case 15:
			write(filepath.Join(d, "theme.css"), strings.Repeat("/", 256<<10+g.r.IntN(2)))
		case 16:
			write(filepath.Join(d, "template.md"), strings.Repeat("가", 64<<10/3+g.r.IntN(2)))
		case 17:
			write(filepath.Join(d, "theme.json"), g.pick(`{"extends":"t0"}`, `{"extends":"classic","tokens":{"--accent":"#c02942"}}`, `{"aliases":["classic"]}`, `{"aliases":["dup"]}`, `{"aliases":["t1","dup"]}`, `{"extends":"spine","name":"`+name+`"}`))
		case 18:
			write(filepath.Join(d, "theme.json"), `{"aliases":["dup"],"extends":"`+g.pick("t1", "t2", "mono")+`"}`)
		}
	}
	write(filepath.Join(dir, "메모.txt"), "x")
	switch g.r.IntN(6) {
	case 0:
		write(filepath.Join(dir, "classic", "theme.json"), "{}")
	case 1:
		write(filepath.Join(dir, "Upper", "theme.json"), "{}")
	case 2:
		must(os.MkdirAll(filepath.Join(dir, "빈폴더"), 0o755))
	}
	target := dir
	switch g.r.IntN(8) {
	case 0:
		target = dir + "-link"
		must(os.Symlink(dir, target))
	case 1:
		target = filepath.Join(dir, "메모.txt")
	case 2:
		target = filepath.Join(dir, "없음")
	case 3:
		target = filepath.Join(dir, "메모.txt", "x")
	}
	load := func() string { return dump(page.LoadThemeSet(page.Builtin, target)) }
	if out, ok := g.stable(load); ok {
		g.put("set", out+"\n"+page.UserThemesStamp(target)+" "+page.UserThemesStamp(dir), target, dir)
	}
}

// stable 은 f 를 거듭 불러 늘 같은 답인지 본다. Go 의 map 순회 차례에 달린 오류(정적 값이 없는 derived 가 여럿)는 견줄 수 없어 뺀다.
func (g *gen) stable(f func() string) (string, bool) {
	out := f()
	n := 2
	if strings.Contains(out, "에 정적 값이 없음") {
		n = 40 // 둘 가운데 하나가 늘 먼저 나오는 우연을 없앤다
	}
	for range n {
		if f() != out {
			g.n["(뺀 것) Go 의 답이 실행마다 다른 테마"]++
			return "", false
		}
	}
	return out, true
}

// folderTree 는 겹친 폴더와 문서 하나다. _metadata.yml 이 보통 파일이 아닌 자리도 둔다.
func (g *gen) folderTree(i int) {
	root := filepath.Join(g.dir, "trees", g.pick("home", "home", "homes", "other"))
	cur := filepath.Join(root, strconv.Itoa(i))
	must(os.MkdirAll(cur, 0o755))
	var metas []string
	for range 1 + g.r.IntN(5) {
		p := filepath.Join(cur, page.FolderMetaName)
		metas = append(metas, p)
		switch g.r.IntN(12) {
		case 0, 1, 2, 3:
			write(p, g.pick("theme: mono\n", "title: 폴더\nlang: en\n", "slides:\n  level: 2\n", "a: [", "", "theme: none\n", "organization: 회사\n"))
		case 4:
			must(os.MkdirAll(p, 0o755))
		case 5:
			write(filepath.Join(cur, "real.yml"), "theme: compact\n")
			must(os.Symlink("real.yml", p))
		case 6:
			must(os.Symlink("none.yml", p))
		case 7:
			must(mkfifo(p))
		case 8:
			write(p, "# "+strings.Repeat("a", page.MaxFolderMetaBytes-2+g.r.IntN(2)))
		case 9:
			write(p, "theme: bold\n")
			must(os.Chmod(p, 0))
		}
		cur = filepath.Join(cur, g.pick("a", "가 나", ".x", "b.c"))
		must(os.MkdirAll(cur, 0o755))
	}
	doc := filepath.Join(cur, "문서.md")
	if g.one(10) {
		doc = g.pick("", cur+"/../x/./문서.md", cur+"//문서.md", root+"/문서.md")
	}
	var b strings.Builder
	for _, m := range page.FindFolderMetas(doc) {
		fmt.Fprintf(&b, "%s|%d|%.40s|%s\n", m.Rel, len(m.YAML), m.YAML, m.Err)
	}
	fmt.Fprintf(&b, "%s\n%s\n", page.FolderMetaStamp(doc), page.HomeDirFor(filepath.Dir(doc)))
	in := []string{doc}
	for _, p := range append(metas, cur) {
		m := page.ReadMetaFile(p)
		fmt.Fprintf(&b, "%d|%o|%t|%s\n", len(m.B), m.Mode, m.Missing, m.Err)
		in = append(in, p)
	}
	v := page.RenderView([]byte("글\n"), doc, "", g.ts, "", false)
	v.Version, v.ThemeRev = 0, 0
	b.WriteString(marshal(v))
	g.put("meta", b.String(), in...)
}

// ---- 회사 테마 만들기

func (g *gen) create(i int) {
	base := filepath.Join(g.dir, "create", strconv.Itoa(i))
	logo := filepath.Join(base, g.pick("logo.png", "logo.JPEG", "logo.svg", "logo.gif", "logo", "로고.WebP"))
	must(os.MkdirAll(base, 0o755))
	switch g.r.IntN(8) {
	case 0:
	case 1:
		write(filepath.Join(base, "real.png"), "x")
		must(os.Symlink("real.png", logo))
	case 2:
		must(mkfifo(logo))
	case 3:
		sparse(logo, 2<<20+int64(g.r.IntN(2)))
	default:
		write(logo, "그림\xff")
	}
	dir := filepath.Join(base, "themes")
	switch g.r.IntN(8) {
	case 0:
		write(filepath.Join(dir, "회사", "theme.json"), "{}")
	case 1:
		write(dir, "파일")
	case 2:
		dir = filepath.Join(dir, "a", "b")
	}
	hex := fmt.Sprintf("#%06x", g.r.IntN(1<<24))
	infos := g.ts.List()
	for range 12 {
		req := page.NewTheme{
			Name:         g.pick("회사", "Acme Corp", " a  b ", "a/b", "-x-", "", "새 테마\u3000하나", "classic", "\ufffd", strings.Repeat("가", 41), "a", "b-1", "K\u212a", "é"),
			Base:         infos[g.r.IntN(len(infos))].Name,
			Accent:       g.pick(hex, hex, hex, strings.ToUpper(hex), "#fff", "red", "#000000", "#ffffff"),
			Organization: g.pick("", "", "회사 <&>", " 앞뒤 ", strings.Repeat("가", 61), "a{b", "a\nb", "\u2028"),
			Logo:         g.one(2),
		}
		if g.one(12) {
			req.Base = g.pick("", "none")
		}
		logoPath := logo
		if g.one(8) {
			logoPath = ""
		}
		id, err := page.CreateUserTheme(dir, g.ts, req, logoPath)
		var b strings.Builder
		fmt.Fprintf(&b, "%s|%v\n", id, err)
		// 만든 것을 적고 치운다 — Rust 쪽이 같은 자리에 다시 만든다
		if err == nil {
			made := filepath.Join(dir, id)
			must(filepath.WalkDir(made, func(p string, d fs.DirEntry, err error) error {
				must(err)
				info, err := d.Info()
				must(err)
				fmt.Fprintf(&b, "%s %v\n", strings.TrimPrefix(p, made), info.Mode())
				if !d.IsDir() {
					c, err := os.ReadFile(p)
					must(err)
					b.Write(c)
				}
				return nil
			}))
			must(os.RemoveAll(made))
		}
		flag := ""
		if req.Logo {
			flag = "1"
		}
		g.put("create", b.String(), dir, req.Name, req.Base, req.Accent, req.Organization, flag, logoPath)
	}
}

// ---- View·CheckResult 의 JSON

var frontLines = []string{
	"title: 제목 <&> \"'", "title: \" 앞뒤 \"", "subtitle: 부제", "author: [홍길동, 김철수]", "date: 2026-10-02", "lang: ko-KR", "lang: en", "toc: true", "toc-depth: 2", "number-sections: true",
	"papersize: a4-landscape", "theme: mono", "theme: compact", "theme: spine", "theme: none", "theme: classic", "cover: true", "cover: true", "doc-no: A-1", "version: \"1.2\"", "classification: 대외비", "organization: 회사 \u2028",
	"list-style: gongmun", "list-style: plain", "slides: true", "slides: {level: 2, incremental: true, transition: fade}", "slides:\n  ratio: \"4:3\"\n  font-scale: 0.85\n  text-size: 18.5", "code: {line-numbers: false}", "수신: 각 부서장", "시행일: 오늘", "참조: [가, 나]", "저자: ''",
}

var docPieces = []string{
	"# 제목 하나\n", "## 둘 <b> & \"따옴표\"\n", "###### 여섯\n", "본문 \u2028 글\n", ":::notes\n노트\n:::\n", ":::speaker\n발표 <b>글</b>\n:::\n", ":::speaker\n", "[TOC]\n", "![](https://a.b/c.png)\n", "![그림](images/a.png)\n",
	":::moda\n글\n:::\n", ":::kicker\n글\n:::\n", ":::dialog\n글\n:::\n", ":::box\n    글\n    :::\n", "```\n코드\n```\n", "- 가\n  - 나\n", "<script>x</script>\n", "글[^1]\n\n[^1]: 각주\n", "\x00\xff\n", "> [!TODO] 할 일\n> 글\n", "| a | b |\n|--|--|\n| 1 | 2 |\n",
}

var words = []string{"매출", "이익 <b>", "1분기", "긴 이름의 항목 & 값", "\"M%\"", "漢字", "😀", "\xff", "\u2028", "", "S1", "S2"}

func (g *gen) num() string {
	if g.one(12) {
		return g.pick("", "-", "—", "n/a", "12%", "3억", "−2.5", "1,234.5", "1e9")
	}
	return strconv.FormatFloat((g.r.Float64()*1.3-0.3)*float64(g.r.IntN(5000)), 'f', g.r.IntN(4), 64)
}

// chart 는 표 하나를 담은 :::chart 다. 차트 하나하나는 chartgen 이 보고, 여기서는 View·검사 JSON 에 실린 꼴을 본다.
func (g *gen) chart() string {
	typ := g.pick("bar", "hbar", "stacked", "line", "area", "pie", "donut", "scatter", "bubble", "nope")
	cols := 1 + g.r.IntN(4)
	var b strings.Builder
	b.WriteString(":::chart{type=" + typ + g.pick("", "", " unit=%", " unit=\"억 원\"", " ref=100 ref-label=목표", " axis2=S2 unit2=건", " line=S2", " labels=off", " table=below", " color=red") + "}\n| " + g.pick(words...) + " |")
	for k := range cols {
		fmt.Fprintf(&b, " %s |", g.pick(fmt.Sprintf("S%d", k+1), fmt.Sprintf("S%d", k+1), g.pick(words...)))
	}
	b.WriteString("\n|--|" + strings.Repeat("--:|", cols) + "\n")
	for range g.r.IntN(14) {
		b.WriteString("| " + g.pick(words...) + " |")
		for range cols {
			b.WriteString(" " + g.num() + " |")
		}
		b.WriteString("\n")
	}
	return b.String() + g.pick("", "\nTable: 캡션 <&>\n", "\n: 캡션\n") + g.pick(":::\n", ":::\n", ":::\n", "")
}

func (g *gen) kpi() string {
	var b strings.Builder
	b.WriteString(":::kpi\n")
	if g.one(2) {
		b.WriteString("| 이름 | 값 | 변화 |\n|--|--|--|\n")
	}
	for range g.r.IntN(5) {
		name, val, aux := g.pick(words...), g.num(), g.pick("▲ ", "▼ ", "+", "−", "")+g.num()
		b.WriteString(g.pick("| "+name+" | "+val+" | "+aux+" |\n", name+"\n: "+val+"\n: "+aux+"\n\n"))
	}
	return b.String() + ":::\n"
}

var codeLines = []string{
	"func f(a int) { return a<b && \"글\" }", "def f(x): # 주석 <b>", "    return 'a' + \"&amp;\"", "/* 열린 주석", "*/", "a: [1, 2.5e3, \"x\"]", "$ ls -la | grep 'x' > out", "<div class=\"a\">글</div>", "<script>var a = `${b}`;</script>",
	"SELECT * FROM a WHERE b = 'c';", "{\"키\": null, \"값\": [true]}", "", "\t탭\t글", "😀 \u2028", "\xff\xfe", "GET / HTTP/1.1", "- 뺀 줄", "+ 더한 줄", "```", "\"\"\"", "graph TD; A-->B;",
}

// code 는 울타리 코드 블록이다 — 언어·낱말·줄 강조 지시어·목록과 인용 안.
func (g *gen) code() string {
	info := g.pick("go", "python", "js", "yaml", "html", "sh", "json", "sql", "diff", "http", "text", "mermaid", "math", "없는말", "", "GO") +
		g.pick("", "", "", " {1,3-5}", " title=\"a <b>.go\"", " title=a.py {2}", " mark=\"글\" mark=a", " dim=1-2", " nonumber fit", " cols=2 scale=0.8", " src=a.py", " {9-1} foo=\"")
	lines := []string{"```" + info}
	for range g.r.IntN(9) {
		lines = append(lines, g.pick(codeLines...))
	}
	if !g.one(10) {
		lines = append(lines, "```")
	}
	first := g.pick("", "", "", "", "> ", "- ")
	rest := strings.ReplaceAll(first, "-", " ")
	s := first + strings.Join(lines, "\n"+rest) + "\n"
	return g.pick("", "", "", "[.code-highlight: 1]\n\n", "[.code-highlight: 2-3, 1]\n", "[.code-highlight: all]\n\n") + s
}

func (g *gen) view() {
	var b strings.Builder
	if g.one(4) {
		b.WriteString("글\n\n")
	} else {
		b.WriteString("---\n")
		for range g.r.IntN(8) {
			b.WriteString(g.pick(frontLines...) + "\n")
		}
		b.WriteString("---\n\n")
	}
	for range g.r.IntN(7) {
		switch g.r.IntN(10) {
		case 0, 1:
			b.WriteString(g.docs[g.r.IntN(len(g.docs))])
		case 2:
			b.WriteString(g.mutate(g.chart(), docPieces))
		case 3:
			b.WriteString(g.mutate(g.kpi(), docPieces))
		case 4, 5:
			b.WriteString(g.mutate(g.code(), docPieces))
		default:
			b.WriteString(g.pick(docPieces...))
		}
		b.WriteString("\n")
	}
	src := b.String()
	path := g.pick("", "", "/없는 폴더/문서.v1.md", "/없는 폴더/.md", "/없는 폴더/<이름>", "/없는 폴더/\xff.md")
	theme := g.pick("", "", "", "bold", "mono", "없음", "hyrule")
	flags := g.pick("", "r", "s", "d", "rsf", "i", "it")
	opts := mdoc.Options{AllowRemoteImages: strings.Contains(flags, "r"), Speaker: strings.Contains(flags, "s"), DropNotes: strings.Contains(flags, "d"), RequireFigureDesc: strings.Contains(flags, "f")}
	if strings.Contains(flags, "i") {
		opts.LocalImagePrefix = "/_doc/"
	}
	v := page.RenderViewOpts([]byte(src), path, g.ts, theme, opts)
	v.Version, v.ThemeRev = 0, 0
	if strings.Contains(flags, "t") {
		v.EditorTokens = v.EditorCodeBlocks()
		v.Ask = &page.AskView{Services: []string{"claude"}, Course: "강의", DocID: "a<b"}
	}
	c, err := page.CheckOpts([]byte(src), path, g.ts, opts)
	must(err)
	g.put("view", marshal(v)+"\n"+marshal(c), src, path, theme, flags)
}
