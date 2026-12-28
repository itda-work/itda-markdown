//go:build codegen

package main

import (
	"bytes"
	"errors"
	"fmt"
	"hash/fnv"
	"math/rand"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"

	"github.com/itda-work/itda-markdown/mdoc"
	"github.com/itda-work/itda-markdown/porting/rec"
)

func init() { generate = gen }

const casesFile = "porting/codes/cases.jsonl"

func gen(root string, args []string) error {
	c := &cases{seen: map[string]bool{}}
	if args[0] == "fuzz" {
		seed, err1 := strconv.ParseInt(args[1], 10, 64)
		n, err2 := strconv.Atoi(args[2])
		if err := errors.Join(err1, err2); err != nil {
			return err
		}
		random(c, rand.New(rand.NewSource(seed)), n)
		if c.err != nil {
			return c.err
		}
		return os.WriteFile(filepath.Join(args[3], "cases.jsonl"), c.out.Bytes(), 0o644)
	}
	edges(c)
	random(c, rand.New(rand.NewSource(1)), 60)
	if c.err != nil {
		return c.err
	}
	path := filepath.Join(root, casesFile)
	if args[0] == "make" {
		return os.WriteFile(path, c.out.Bytes(), 0o644)
	}
	got, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	a, b := bytes.SplitAfter(got, []byte("\n")), bytes.SplitAfter(c.out.Bytes(), []byte("\n"))
	for i := range max(len(a), len(b)) {
		if i >= len(a) || i >= len(b) || !bytes.Equal(a[i], b[i]) {
			return fmt.Errorf("%s 의 %d번째 줄부터 지금 Go 판과 다름(저장소 %d줄, 지금 %d줄) — 고친 것이 맞으면 `just codes`",
				casesFile, i+1, len(a)-1, len(b)-1)
		}
	}
	return nil
}

// ---- 적기

type cases struct {
	out  bytes.Buffer
	seen map[string]bool
	err  error
}

// add 는 같은 입력이 처음일 때만 적는다.
func (c *cases) add(fn string, args []any, call func() []any) {
	a, err1 := encode(args)
	key := fn + "\x00" + string(a)
	if c.seen[key] {
		return
	}
	c.seen[key] = true
	o, err2 := rec.Encode(guarded(call))
	if err := errors.Join(err1, err2); err != nil {
		c.err = errors.Join(c.err, fmt.Errorf("%s: %w", fn, err))
		return
	}
	fmt.Fprintf(&c.out, `{"fn":%q,"args":%s,"out":%s}`+"\n", fn, a, o)
}

// guarded 는 Go 판이 panic 하면 결과 대신 "panic" 과 그 까닭을 적는다.
func guarded(call func() []any) (out []any) {
	defer func() {
		if e := recover(); e != nil {
			out = []any{"panic", fmt.Sprint(e)}
		}
	}()
	return call()
}

// short 는 긴 글을 길이와 지문(FNV-1a 64)으로 줄인다.
func short(s string, limit int) any {
	if len(s) <= limit {
		return s
	}
	h := fnv.New64a()
	_, _ = h.Write([]byte(s))
	return map[string]any{"len": len(s), "fnv": strconv.FormatUint(h.Sum64(), 16)}
}

// text 는 조각을 되풀이해 이은 글이다. 표본에는 $repeat 로 적는다.
type text []any

func rep(s string, n int) text { return text{[]any{s, n}} }

func (t text) plus(u ...text) text { return slices.Concat(append([]text{t}, u...)...) }

func (t text) String() string {
	var b strings.Builder
	for _, p := range t {
		b.WriteString(strings.Repeat(p.([]any)[0].(string), p.([]any)[1].(int)))
	}
	return b.String()
}

// encode 는 rec.Encode 에 text 를 더한 것이다 — 긴 것은 {"$repeat":[[조각,횟수],…]} 로 적는다.
func encode(v any) ([]byte, error) {
	if t, ok := v.(text); ok {
		if s := t.String(); len(s) < 2000 {
			return rec.Encode(s)
		}
		b, err := rec.Encode([]any(t))
		return fmt.Appendf(nil, `{"$repeat":%s}`, b), err
	}
	l, ok := v.([]any)
	if !ok {
		return rec.Encode(v)
	}
	out := []byte{'['}
	for i, v := range l {
		if i > 0 {
			out = append(out, ',')
		}
		b, err := encode(v)
		if err != nil {
			return nil, err
		}
		out = append(out, b...)
	}
	return append(out, ']'), nil
}

// file 은 ReadInclude 가 돌려줄 파일이다.
type file struct {
	rel    string
	data   text
	kind   int
	detail string
}

func (c *cases) blocks(src text, files []file, href, noMath bool) {
	var m map[string]mdoc.CodegenFile
	var enc any
	if files != nil {
		m = map[string]mdoc.CodegenFile{}
		l := []any{}
		for _, f := range files {
			m[f.rel] = mdoc.CodegenFile{Data: f.data.String(), Kind: f.kind, Detail: f.detail}
			l = append(l, []any{f.rel, f.data, f.kind, f.detail})
		}
		enc = l
	}
	c.add("blocks", []any{src, enc, href, noMath}, func() []any {
		out := mdoc.CodegenBlocks(src.String(), m, href, noMath)
		if out == nil {
			return []any{}
		}
		blocks := out[1].([]any)
		for _, b := range blocks {
			b := b.([]any)
			var tokens strings.Builder
			for _, t := range b[2].([]mdoc.EditorCodeToken) {
				fmt.Fprintf(&tokens, "%s:%d ", t.Kind, t.Length)
			}
			b[0], b[1], b[2], b[5] = short(b[0].(string), 1500), warnings(b[1]), short(tokens.String(), 300), short(b[5].(string), 60)
		}
		return []any{warnings(out[0]), blocks}
	})
	if !slices.ContainsFunc(src, func(p any) bool { return strings.HasPrefix(p.([]any)[0].(string), "---") }) {
		c.add("paths", []any{src}, func() []any {
			return []any{append([]string{}, mdoc.CodeSrcPaths([]byte(src.String()))...)}
		})
	}
}

func warnings(v any) []any {
	out := []any{}
	for _, w := range v.([]mdoc.Warning) {
		out = append(out, []any{w.Line, w.Code, w.Message})
	}
	return out
}

func (c *cases) str(fn, s string, f func(string) []any) {
	c.add(fn, []any{s}, func() []any { return f(s) })
}

func one(f func(string) string) func(string) []any {
	return func(s string) []any { return []any{f(s)} }
}

func (c *cases) info(s string) {
	c.str("info", s, mdoc.CodegenInfo)
	c.str("cols", s, mdoc.CodegenCols)
}

func (c *cases) hl(spec string, n int, directive bool) {
	c.add("hl", []any{spec, n, directive}, func() []any { return mdoc.CodegenHL(spec, n, directive) })
}

func (c *cases) wb(kind, lang string, src text) {
	c.add("wb", []any{kind, lang, src}, func() []any {
		r, err := mdoc.WbFormat(kind, lang, src.String())
		if err != nil {
			return []any{err.Error()}
		}
		var b strings.Builder
		for _, s := range r.Spans {
			fmt.Fprintf(&b, "%s:%d ", s.K, s.N)
		}
		return []any{r.Lang, short(b.String(), 600)}
	})
}

// ---- 경계를 겨눈 입력

const blockBytes, docBytes = 64 << 10, 256 << 10

func edges(c *cases) {
	infos := []string{
		// 펜스 줄 가르기: Go 시험(code_hl·code_title·codecols·codemark·codenonumber·codesrc)의 입력
		"go {1,3-5}", "go{1,3-5}", "js{4}", "{2}", " {2}", `go title="a.go" {2-3}`, "go:a.go {2}", "go:a.go{2}", "go {1 3}", "go {}",
		`go title="x {2}"`, `go title="part {2} draft.go" {1}`, `go title='part {2} draft.go' {1}`, `go {3} title="part {2} draft.go"`,
		`go title="{2} a.go" {1}`, `go title="part {2} draft.go`, `go foo=' title="part ' {2} draft.go" {1}`, `go foo=" title='part " {2} draft.go' {1}`,
		`go title="first {2} file.go" title='second {3} file.go' {1}`, `go:short.go title="part {2} file.go" {1}`, `go title='a=" {2} file.go' {1}`,
		`{1} go:a.go`, "\u3000title=\"part {2} draft.go\" {1}", "\u3000title=x{2} {1}", "\u3000\u3000title=x.go{2}", "\u00a0title=\"part {2} draft.go\" {1}",
		"\u2003 title='part {2} draft.go' {1}\u3000", "\t\u3000go:a{2}.go {1}", "go\u3000{2}", "go\u3000{2} title='a {3}.go'", "go\u3000{2}\u3000title='a {3}.go'",
		"go {a}", "go", "yaml:docker-compose.yml", "", "   ", " yaml ", `yaml title="docker-compose.yml"`, `title=".env"`, ":.env", "title='.env'", "title=.env",
		`title="my compose.yml"`, `yaml title='a.yml' x=1`, `yaml title=""`, `yaml title="`, `yaml mytitle="x.yml"`, "go:main.go", "go:main.go:1",
		`go:main.go title="other.md"`, "yaml:", "x=y", "go title=\"a\x01.go\"", `go title="` + strings.Repeat("가", 205) + `"`, "c++", "{x}",
		"python cols=2", "python cols=3", "cols=2", "python cols=1", "python cols=4", "python cols=x", "python cols=", "python cols=02", `python cols="2"`,
		"python mycols=2", "python cols=2 cols=3", "python cols=x cols=3", `python title="a cols=2"`, `python title='a cols=2' cols=3`, `python title="a cols=2`,
		"python\u3000cols=2", "python\tcols=3", "mermaid width=50% cols=2", "python cols=" + strings.Repeat("가", 50), "python cols=" + strings.Repeat("가", 51),
		`go {1,3} mark="x"`, `go mark="{2}" {1}`, `bash mark=a dim=2-3`, `bash dim={2} mark='b c'`, `mark=x title=c.yml`, `ps1 src="./a.ps1" mark="Get-Item"`,
		`text mark='a title="x' title="a.txt"`, `text mark='a title="x' {2} title="a.txt"`, `text mark='title="x' title="a.txt"`, `text title="a mark=b {1}" {2}`,
		`text title='a mark="b {1}' {2}`, `text mark="a`, `mark="a"mark="b"`, `mark=a"b"mark=c`, `mark= mark=""`, `text mark=a'b mark=c`,
		"text nonumber", "nonumber text", "nonumber", "nonumber{2}", `nonumber title="a.py"`, "go {2} nonumber", "text nonumbers", "text nonumber=1", "text NoNumber",
		"nonumber:a.py", `bash title="a nonumber"`, `bash title='a nonumber' nonumber`, `bash title="a nonumber`, `text nonumbers="a nonumber b"`,
		`text a"x y"nonumber`, "text\u3000nonumber", "fit", "fit{1}", "python fit scale=0.8", "fit nonumber", "nonumber fit", "fit:a.py fit",
		`powershell title="~/a.ps1" src="./assets/03/a.ps1"`, `src="./a b.py"`, `src='x.go'`, `go src=x.go {2}`, `go src="a{2}.go" {1}`, `go mysrc=x.go`,
		`go title="a src=b.go"`, `go src="x.go`, `go:main.go src=./m.go`, "src=", "src=.", "src=/", "src=a/", "src=a//b//", "src=..", "src=Makefile", "src=.env", "src=\x01\x02.py",
		"src=main.go title=x.py", "src=noext title=x.py", "src=x.unknownext title=main.go",
		"text dim=2-3", "text dim={2,3}", "text dim={", "text dim=}", "text dim={}", "text dim=", "text dim=1{2}", "text dim=1{2} {3}", `text dim="1 2"`, `text title="a dim=2" dim=3`,
		"text dim=2 dim=3", "dim=2", `x=" dim=2`,
		// 앞뒤 글자: { 앞의 언어 글자, 어느 글자인지 가르는 공백
		"c#{1}", "a.b{1}", "a_b{1}", "a-b{1}", "a+{1}", "가{1}", "a/{1}", "a{1}b", "a{1}\u3000b", "a{1}\u200bb", "a\x85{1}", "a\u0085{1}", "a\u2028{1}", "a\v{1}", "a\f{1} title=b",
		"a\vtitle=b", "a\ftitle=b.go", "a{1} {2}", "a {1}{2}", "{1}{2}", "{1", "1}", "{}", "{ }", "{\t1}", "{1\u3000}",
		// 깨진 바이트
		"go\xff", "go\xff{1}", "\xffgo {1}", "go title=\"a\xff.go\"", "go title=\xff\"x\"", "go:\xff.go", "src=\"a\xff.go\"", "mark=\xff", "mark='\xc3'", "dim=\xff {1}", "go {1}\xff", "go {1} \xff",
		"\xe3\x80{1}", "\xe3\x80\x80{1}", "cols=\xff", "go\xc2title=a", "go \xc2\xa0title=a", "go nonumber\xff",
		// 이름으로 짐작하는 언어
		"title=main.go", "title=Dockerfile", "title=a.yml", "title=.bashrc", "title=x.squid.conf", "title=squid.conf", "title=a.raku", "title=a.sml", "title=CMakeLists.txt",
		"title=a.b/c.py", "title=a.PY", "title=\"a b.rs\"", "title=index.html", "title=nginx.conf",
	}
	for _, s := range infos {
		c.info(s)
	}

	for _, h := range []struct {
		spec string
		n    int
	}{{"1,3-5", 10}, {"5,1,3-4,2", 10}, {"1 3", 5}, {"3-99", 5}, {"9", 5}, {"0,5-3,x,2", 5}, {"1-99999999999999999999", 3}, {"1-9223372036854775807", 3}, {"1-9223372036854775808", 3},
		{"1-1000000", 2000}, {"all", 3}, {"ALL", 3}, {" None ", 3}, {"alİ", 3}, {"1", 0}, {"+1-+3", 5}, {"-1", 5}, {"1-", 5}, {"1--2", 5}, {"1-2-3", 5}, {"01,1_0", 20}, {"١", 5},
		{"999,1000,1001", 1000}, {"1\u30002", 5}, {"1\xff,2", 5}, {"", 5}, {",, \t", 5}, {"2,2,2-2", 3}} {
		c.hl(h.spec, h.n, false)
		c.hl(h.spec, h.n, true)
	}

	paths := []string{
		"", " ", "\u3000", "\u00a0\t", "a.py", "./a.py", "a/./b.py", "a//b.py", "a/../b.py", "a/b/../../c.py", "a/../../c.py", "..", "../a.py", "../../a.py", "a/..", "a/../..", ".", "./", "./.",
		"/a.py", "//a.py", "~", "~/a.py", "~a.py", "a~.py", "a/~/b.py", "\\a.py", "a\\b.py", "..\\a.py", "a.py\\", "C:a.py", "C:/a.py", "c:\\a.py", "C.py", "http://x/a.py", "file:a.py", "a+b.c-d:e.py",
		"1:a.py", "a/b:c.py", "a b:c.py", ":a.py", "-:a.py", "é:a.py", "a\u0130:b.py", ".a.py", "a/.b.py", "a/.b/c.py", ".../a.py", "..a.py", "a/..b.py", "a/.../b.py", "a/", "a.py/", "a.py//", "a.py/.",
		"a.py/..", "a", "a.", "a.PY", "a.Py", "a.İnİ", "a.INI", "a.\u212as", "a.py ", " a.py", "a.py\t", "a.tar.gz", "a.exe", "a.md", "a/b.c/d", "a.b/c", "a\x00.py", "\x00", "a.py\x00", "a\xff.py", "\xff/a.py",
		"a.\xffpy", "a.py\xff", "\xff", "a/\xc0\xae\xc0\xae/b.py", "a/%2e%2e/b.py", "a\u2215b.py", "\uff0e\uff0e/a.py", "a\n.py", "a\r/b.py", "a\u202e.py", "CON.txt", "a:.py", "a.py:x", "a/b/c/d/e/f.csv", "가/나.txt",
		"`a`.py", "a`b.exe", "`.exe`", strings.Repeat("a/", 300) + "b.py", strings.Repeat("a/../", 300) + "b.py", strings.Repeat("a/../", 300) + "../b.py",
	}
	for _, e := range mdoc.CodeSrcExts {
		paths = append(paths, "x"+e, "x"+strings.ToUpper(e), "x"+e+"x", e, "x"+e[1:])
	}
	for _, s := range paths {
		c.str("path", s, mdoc.CodegenPath)
	}
	for k := 1; k <= 10; k++ {
		for _, s := range []string{"", "a.PY", "a", "a\xff.`exe"} {
			for _, d := range []string{"", "덧말"} {
				c.add("message", []any{s, k, d}, func() []any { return []any{mdoc.CodegenMessage(s, k, d)} })
			}
		}
	}
	for _, s := range []string{"", "a", "`a`", "`a` b `<c>`", "`a", "a` `b", "``", "```", "````", "<`&`>", "`\xff`", "\xff`"} {
		c.str("spans", s, one(mdoc.CodegenSpans))
	}
	for _, s := range []string{"", "a`b", "a\nb\tc\x7f\u0085d", "\xff\xfe", strings.Repeat("가", 40), strings.Repeat("가", 41), strings.Repeat("\xff", 41)} {
		c.str("shortmark", s, one(mdoc.CodegenShortMark))
	}
	for _, s := range []string{"[.code-highlight: 1]", "[.CODE-Highlight:all]", " \u3000[.code-highlight:\t 1, 2 ]\u00a0", "[.code-highlight:]", "[.code-highlight: 1", "[.code-highlight: 1]]",
		"[.code-highlight: [1]", "[.code-highlight 1]", "[.code-highlight: 1] x", "x [.code-highlight: 1]", "[.code-hİghlight: 1]", "[.code-highlight:\v1]", "[.code-highlight:\xff]", "[.code-highlight:a\nb]"} {
		c.str("directive", s, func(s string) []any { return []any{mdoc.CodegenDirective(s)} })
	}
	for _, s := range []string{"", "a.go", "A.GO", "main.go.txt", "*.go", "[a", "a[b].py", "a\\b.py", "dir/", "dir/x.rs", "/", "Makefile", "makefile", "GNUmakefile", ".gitignore", "a.sql", "a.h", "a.m", "a.pl", "a.t", "a.v", "a.inc",
		"a.conf", "a.cfg", "a.yang", "a.jq", "a.psl", "a.sp", "a.jungle", "x.svelte", "x.vue", "x.http", "x.tsx", "x.JSX"} {
		c.str("guesslang", s, one(mdoc.CodegenGuessLang))
	}

	guesses := []string{"#!/usr/bin/env python3\n", "def f(x):\n", "\u3000def f():\n", "\vdef f():\n", "\fdef f():", "import os\n", "import os.path  \n\n", "import os x\n", "class A:\n", "class A(B): \n", "if __name__ == 1",
		"package a\n", "package a // x\n", "func f() {", "func (a *B) c() {", "import (\n", "a := 1", "a :=1", "fn main() {", "fn main() -> i32 {", "let mut x", "use std::a", "impl X", "implx", "impl", "pub fn a() {",
		"public class A", "private static void a", "public Stringer", "x System.out.println", "interface A {", "type A = ", "const a: b", "let a: \u00e9", "const a = 1", "function (", "x => {", "console.log(", "require(", "export ", "export default x", "exports",
		"#include <a>", "#include\"a\"", "#include\n<a", "select a from b", "SELECT a FROM b", "\u017felect a from b", "in\u017fert into b", "update a set b", "update \u212aa \u017fet b", "update é set b", "create table a", "delete from a", "select a\nfrom b",
		"#!/bin/sh\n", "#!/bin/bash -e", "#!/bin/zshx", "echo a", "export A=1", "if [ -f a", "<!DOCTYPE html>", " \n<div>", "<divx>", "<body\u017f>", "<HEAD>", "{\"a\"", "[ \"a\"", " { \n\"", "{a", "a {\n", ".a-b {", "a: b;", "a: b\nc;", "color:\u3000red;\n", "a:\n", "a-b:  \n", "- a: b", "- a:b", "  - a:\n",
		"\xff def", "a\xff {\n", "\xffa: b;", "a: \xff;"}
	for _, s := range guesses {
		c.str("guess", s, one(mdoc.CodegenGuess))
		c.wb("code", "", rep(s, 1))
	}
	for _, head := range []string{strings.Repeat("x\n", 2047) + "a:", strings.Repeat("x\n", 2047) + "a:\n", strings.Repeat("x", 4093) + "\na:", strings.Repeat("\n", 4093) + "a:가", strings.Repeat("\n", 4094) + "a:가",
		strings.Repeat("\n", 4080) + "import os가", strings.Repeat("\n", 4086) + "import os가", strings.Repeat("\n", 4087) + "import os가\n", strings.Repeat("\n", 4088) + "import os가"} {
		c.str("guess", head, one(mdoc.CodegenGuess))
	}

	for _, lang := range []string{"go", "GO", " go ", "go\u3000", "Go ", "nope", "yml", "raku", "RAKU", " yang", "squid.conf", "*.go", "main.go", "a.go", "\xff", "go\xff", "\u212aotlin", strings.Repeat("g", 64), strings.Repeat("g", 65), "text", "plaintext", "php", "http", "c3", "math", "mermaid"} {
		for _, s := range []string{"", " \n", "package a\nvar b = \"가😀\"\n", "x\r\ny\r\n", "a\xff\xfeb\xffc\n"} {
			c.wb("code", lang, rep(s, 1))
		}
	}
	c.wb("rich", "", rep("a", 1))
	c.wb("code", "go", rep("x", blockBytes))
	c.wb("code", "go", rep("x", blockBytes+1))
	c.wb("md", "", rep("a\n", blockBytes/2))
	c.wb("md", "", rep("\xff", blockBytes))
	for _, s := range []string{"# a #\n## b ##  \n####### c\nd\n===\ne\n---\n", "#\n# \n#a\n", "**a** *b* ***c*** __d__ _e_ **a *b* c** *a **b** c*", "`a` ``b`c`` ` d `", "[a](b) [c](d \"e\") [f][g] [h](i\nj)\n\n[g]: x\n", "![a](b) [![a](b)](c)",
		"> a\n> b\nc\n> > d\n>e\n", "- a\n  - b\n1. c\n10) d\n* [ ] e\n\n+ f\n\n  g\n", "> - # a\n> - `b`\n", "```go\nvar a = 1\n```\n", "```go\nvar a = 1", "```\nx\n```\n", "```\n```\n", "``` go x\na\n~~~\n```\n", "~~~yml\na: 1\n~~~\n", "```\u00a0\nx\n```\n",
		"```\u00a0go\nx\n```\n", "```\u00a0", "``` \u3000 \nx\n```\n", "> ```go\n> var a = 1\n> ```\n", "- ```go\n  var a = 1\n  ```\n", " ```go\n var a = 1\n ```\n", "```GO\nvar a\n```\n", "```raku\n=begin pod\n```\n", "\tcode\n", "a  \nb\\\nc", "<b>*a*</b> &amp; \\* *&amp;*",
		"가 **나😀** `다`\n", "*a\nb* **c\nd**\n", "\xff **a\xff** `\xff\xfe`\n", "**\u3000a**", "[a]()", "[](b)", "[a](<b)c>)", "[a](b", "***a** b*", "****a****", "> \n>\n", "-\n- a\n", "\x00# a\n", "# a\tb\n#\ta\n", "1. ```go\n   a\n   ```\n2. b\n", "a\n# b", "`` ` ``", "<a@b.c> **x**"} {
		c.wb("md", "", rep(s, 1))
	}

	docs(c)
}

func fence(info, body string) string { return "```" + info + "\n" + body + "```\n\n" }

func docs(c *cases) {
	plain := func(s string) { c.blocks(rep(s, 1), nil, false, false) }
	for _, s := range []string{
		"```go {1,3-5}\na\nb\nc\nd\ne\nf\n```\n", "```go {3-1,2}\na\nb\nc\n```\n", "```go {1} dim=1-3\na\nb\nc\n```\n", "```go {1-3} dim=1-3\na\nb\nc\n```\n", "```go dim=x,2,3-1\na\nb\nc\n```\n", "```text dim={9}\na\n```\n",
		"[.code-highlight: 1, 3-4]\n\n```go\na\nb\nc\nd\n```\n", "[.code-highlight: 2]\n```go\na\nb\n```\n", "[.code-highlight: all]\n\n```go\na\nb\nc\n```\n", "[.code-highlight: none]\n\n```go\na\n```\n", "[.code-highlight: x, 1]\n\n```go\na\n```\n",
		"[.code-highlight: 1]\n[.code-highlight: 2]\n\n[.code-highlight: 3]\n\n```go\na\nb\nc\n```\n", "[.code-highlight: 1]\n\n```go {2}\na\nb\n```\n", "[.code-highlight: 1]\n\n```go {}\na\nb\n```\n", "[.code-highlight: 1]\n\n글\n\n```go\na\n```\n",
		"[.code-highlight: 1]\n글\n```go\na\n```\n", "- [.code-highlight: 2]\n  ```go\n  a\n  b\n  ```\n", "- 글\n  [.code-highlight: 2]\n  ```go\n  a\n  b\n  ```\n", "[.code-highlight: 1]\n\n    a\n    b\n", "> [.code-highlight: 1]\n>\n> ```\n> a\n> ```\n",
		"[.code-highlight: 1]\n\n```\na\n```\n[.code-highlight: 2]\n```\na\nb\n```\n", "[.code-highlight: 2]\n\n```mermaid\nflowchart LR\n  a --> b\n```\n",
		"```go cols=2 scale=0.8 fit nonumber title=\"a.go\"\nx\n```\n", "```go cols=9 scale=9\nx\n```\n", "```\nx\n```\n", "```math\nx^2\n```\n", "```math\n\\frac{\n```\n", "```math mark=x src=a.py title=t\nx\n```\n", "```math src=a.py mark=y\n\\bad\n```\n",
		"```mermaid mark=a src=b.py cols=2\nflowchart LR\n  a --> b\n```\n", "```mermaid mark=a mark=b src=b.py cols=2 {1}\nnope\n```\n", "```mermaid src=\"\"\nnope\n```\n", "```MATH\nx\n```\n",
		"```text mark=a mark=\"\" mark= mark=a mark='b\"<&>'\nab\"<&>\n```\n", "```text mark=\"a\tb\x01\x7f\u2028\\\"\na\n```\n", "```text mark=\xff mark='\xff\xfe\ufffd'\n\xff\n```\n", "```text mark=\"\u2029\b\f\u0085\"\na\n```\n",
		"```text mark=\"" + strings.Repeat("가", 200) + "\" mark=\"" + strings.Repeat("나", 201) + "\"\na\n```\n",
		"```text" + strings.Repeat(" mark=a", 20) + manyMarks(16) + "\nm1 m2\n```\n", "```text" + manyMarks(17) + "\nm1\n```\n", "```text" + manyMarks(20) + " mark=m1 mark=\nm1\n```\n",
		"    a <b>\n\n    c\n", "\ta\n\t\tb\n", "- a\n\n      b\n", "- ```go\n\tvar a = 1\n\t\tb\n  ```\n", ">\t```go\n>\tvar\ta\n>\t```\n", " ```go\n  a\n\tb\n ```\n", "```go\nvar a = 1", "```go\nvar 가 = \"😀\"", "```go\n", "```go", "```go\n```", "~~~go\n```\n~~~\n",
		"- ```go\n  a", "> ```go\n> a\nb\n", "```yml\na: 1\n```\n", "```YAML\na: 1\n```\n", "```*.go\na\n```\n", "```main.go\na\n```\n", "```unknown\n<a>\n```\n", "```go\xff\na\n```\n", "```go\na\xff\n```\n", "```go\n\x00\n```\n", "```title=a.go\nvar a\n```\n", "```title=a.raku\n=begin pod\n```\n",
		"```http\nHTTP/1.1 200 OK\nContent-Type: application/json\n\n{\"a\": 1}\n```\n", "```http\nPOST / HTTP/1.1\nContent-Type: text/x-yang\n\n/* a /* b */ */\n```\n", "```c3\na $x b\n```\n", "```php\n<b>가</b><?php $a = 1;\n```\n",
		"```" + strings.Repeat("a", 64) + "\nx\n```\n", "```" + strings.Repeat("a", 65) + "\nx\n```\n", "```title=\"<>&'.go\"\nx\n```\n", ":::notes\n\n```src=a.py\n```\n\n:::\n", ":::speaker\n```go\na\n```\n:::\n", strings.Repeat("> ", 200) + "x\n\n```src=a.py\n```\n",
	} {
		plain(s)
	}
	c.blocks(rep("```math\nx\n```\n", 1), nil, false, true)

	// 구문 강조의 상한: 블록 바이트·줄 수, 문서 합의 바로 안쪽과 바깥쪽
	block := func(info, piece string, n int, end string) text {
		return text{[]any{"```" + info + "\n", 1}, []any{piece, n}, []any{end + "```\n\n", 1}}
	}
	for _, d := range []int{-1, 0, 1} {
		c.blocks(block("go", "x", blockBytes-1+d, "\n"), nil, false, false)
		c.blocks(block("go", "x\n", 1000+d, ""), nil, false, false)
		c.blocks(block("text", "가", blockBytes/3-1, strings.Repeat("a", blockBytes%3+2+d)+"\n"), nil, false, false)
	}
	fill := func(info, piece string, last int) text { // 네 블록의 코드가 256KiB 에서 last 를 뺀 만큼
		full := block(info, piece, blockBytes-1, "\n")
		return full.plus(full, full, block(info, piece, blockBytes-1-last, "\n"))
	}
	next := func(n int) text { return block("go", "y", n-1, "\n") }
	for _, last := range []int{0, 1, 2, 10} {
		for _, n := range []int{1, 2, 3, 10, 11} {
			// 상한에 넘쳐 색이 없는 블록 뒤에도 남은 만큼 드는 블록은 색칠한다
			c.blocks(fill("go", "x", last).plus(next(n), next(2)), nil, false, false)
		}
	}
	// 색칠에 실패한 블록도 센다(깨진 바이트 — 토큰이 원문과 어긋난다)
	c.blocks(fill("go", "\xff", 0).plus(next(2)), nil, false, false)
	c.blocks(fill("go", "\xff", 2).plus(next(3), next(2), next(1)), nil, false, false)
	c.blocks(block("go", "\xff", blockBytes, "\n").plus(fill("go", "x", 0), next(2)), nil, false, false) // 너무 큰 블록은 세지 않는다
	c.blocks(fill("unknown", "x", 0).plus(next(2)), nil, false, false)                                   // 모르는 언어는 세지 않는다
	c.blocks(fill("raku", "x", 0).plus(next(2)), nil, false, false)

	// src
	f := func(rel, data string) file { return file{rel: rel, data: rep(data, 1)} }
	files := []file{
		f("a.py", "import os\nprint('<b>')\n"), f("dir/b.go", "package a"), f("empty.txt", ""), f("bom.txt", "\ufeff한글\r\n둘\r\n셋"), f("onlybom.txt", "\ufeff"), f("cr.txt", "a\rb\r"), f("mix.sh", "a\r\nb\nc\r\n"), f("mix2.sh", "a\nb\r\n"),
		f("mix3.sh", "a\rb\nc\r"), f("mix4.sh", "a\r\nb\rc\n"), f("mix5.sh", "a\rb\r\n\r\r"), f("mix6.sh", "a\rb\n"), f("nl.txt", "\n\n"), f("bad.txt", "a\xff"), f("nul.txt", "a\x00b"), f("badnul.txt", "\x00\xff"), f("big.txt", ""),
		{rel: "io.sh", kind: -1}, f("same name.py", "x = 1\n"), f("a\u202e.py", "x"), f("fence.txt", "```\n{{secret:x}}\n```\n"), f("p.html", "<div>&amp;</div>\n"), f("Dockerfile.txt", "FROM a\n"),
	}
	for k := 1; k <= 10; k++ {
		files = append(files, file{rel: fmt.Sprintf("e%d.sh", k), kind: k}, file{rel: fmt.Sprintf("d%d.sh", k), kind: k, detail: "`덧말` <b>"})
	}
	files[16].data = rep("a", 256<<10+1)
	var all strings.Builder
	for _, x := range files {
		all.WriteString(fence("src=\""+x.rel+"\"", ""))
	}
	for _, info := range []string{"sh src=a.py mark=import mark=nope {2} dim=1-9 cols=2", "src=none.py", "src=../x.py", "src=.hidden.py", "src=x.exe", "src=x", "src=", "src=\"", "src=http://a/b.py", "src='a\\b.py'", "text src=./dir/../a.py title=t",
		"src=a.İnİ", "src=\"\xff.py\"", "src=a`b.py", "src=a`b.exe", "src=dir//b.go fit nonumber scale=0.9", "mermaid src=a.py", "math src=a.py"} {
		all.WriteString(fence(info, ""))
		all.WriteString(fence(info, "안 글\n"))
		all.WriteString(fence(info, "  \n\t\n\u3000\n"))
	}
	for _, href := range []bool{false, true} {
		c.blocks(rep(all.String(), 1), files, href, false)
	}
	c.blocks(rep(all.String(), 1), nil, false, false)
	c.blocks(rep(all.String(), 1), []file{}, true, false)
	// 콜백은 깨진 UTF-8 이 든 경로도 바이트 그대로 받는다
	broken := []file{f("\xff.py", "import os\n"), f("a/\xc3\x28.txt", "a\r\n"), {rel: "b\xff.sh", kind: -1}, {rel: "c\xff.sh", kind: 8, detail: "덧말"}, f("\ufffd.py", "다른 파일\n")}
	var refs strings.Builder
	for _, src := range []string{"\xff.py", "./a/../a/\xc3\x28.txt", "b\xff.sh", "c\xff.sh", "d\xff.sh", "\ufffd.py", "\xfe.py"} {
		refs.WriteString(fence("src=\""+src+"\" {1}", ""))
	}
	for _, href := range []bool{false, true} {
		c.blocks(rep(refs.String(), 1), broken, href, false)
	}

	// src 의 상한: 파일 하나, 문서 합(같은 파일은 한 번), 구문 강조 합
	sized := func(n int, sizes ...int) (out []file, doc text) {
		for i, size := range sizes {
			rel := fmt.Sprintf("f%d.txt", i)
			out = append(out, file{rel: rel, data: rep("a", size-1).plus(rep("\n", 1))})
			for range n {
				doc = doc.plus(rep(fence("src="+rel, ""), 1))
			}
		}
		return out, doc
	}
	many := slices.Repeat([]int{256 << 10}, 16)
	for _, sizes := range [][]int{{256<<10 - 1}, {256 << 10}, {256<<10 + 1}, append(many, 2), append(many[:15:15], 256<<10-2, 2), append(many[:15:15], 256<<10-1, 2, 3), append([]int{256<<10 + 1}, many...)} {
		fs, doc := sized(2, sizes...)
		c.blocks(doc, fs, false, false)
	}
	fs := []file{{rel: "x.go", data: rep("x", blockBytes-1).plus(rep("\n", 1))}, f("y.go", "y\n")}
	c.blocks(rep(fence("src=x.go", ""), 4).plus(rep(fence("src=y.go", ""), 1), next(2)), fs, false, false)
	c.blocks(rep(fence("src=x.go", ""), 3).plus(block("go", "z", blockBytes-3, "\n"), rep(fence("src=y.go", ""), 1), next(2)), fs, false, false)
}

func manyMarks(n int) string {
	var b strings.Builder
	for i := 1; i <= n; i++ {
		fmt.Fprintf(&b, " mark=m%d", i)
	}
	return b.String()
}

// ---- 되는대로 만든 입력

func pick[T any](r *rand.Rand, l []T) T { return l[r.Intn(len(l))] }

var infoParts = []string{" ", " ", " ", " ", "\t", "\u3000", "\u00a0", "\v", "\x85", "\xff", "\xe3\x80", "\"", "'", "`", "=", ":", "{", "}", "{1}", "{2-3}", "{1,3-5}", " {2}", "{}", "{1 2}", "{9-1}", "-", ",", "1", "2-3", "가", "😀", "\x01",
	"go", "python", "yaml", "text", "nonumber", "fit", "math", "title=", "title=\"a.go\"", "title='b {1} c'", " title=x.py", "src=", "src=\"a.py\"", " src=dir/b.go", "src=../x", "dim=", " dim=2", " dim={1,3}", "dim=1{2}", "mark=", " mark=a",
	" mark=\"a b\"", " mark='{1}'", "mark=\"title=x\"", "cols=", " cols=2", " cols=3", "scale=", " scale=0.8", "foo=\"", " x='y z'", "/", ".", "..", "\\", "main.go", ".env"}

func randomInfo(r *rand.Rand) string {
	var b strings.Builder
	if r.Intn(3) > 0 {
		b.WriteString(pick(r, []string{"go", "python", "js", "yaml", "text", "sh"}))
	}
	for range r.Intn(7) {
		if r.Intn(2) == 0 {
			b.WriteByte(' ')
		}
		b.WriteString(pick(r, infoParts))
	}
	return b.String()
}

var pathParts = []string{"a", "b", "/", "/", ".", "..", "../", "./", "\\", "~", ":", "C:", "http:", " ", "\u3000", "\x00", "\xff", ".py", ".go", ".PY", ".exe", ".txt", "가", "İ", "\u212a", "`", "+", "-", "1"}

var codeParts = []string{"\n", "\n", "\n", " ", " ", "  ", "\t", "var a = 1", "x", "\"가\"", "'😀", "\"", "'", "`", "/*", "*/", "//", "#", "# a", "{", "}", "(", ")", "[", "]", "<", ">", "&", "<b>", "</b>", "<?php ", "?>", "{{", "}}", "${", "$x", "\\", "def f(x):", "if a then", "end",
	"class A {", "import a", "func f() {", "SELECT * FROM a", "a: b", "- a", "1.5e3", "0x1f", "@a", "%", "|", ";", "=", "==", "=>", "->", "::", "\x00", "\x1a", "\u2028", "é", "가나다", "<script>", "</script>", "<style>", "--", "<<EOF", "EOF", "\"\"\"", "HTTP/1.1 200 OK", "Content-Type: text/html", "```go", "~~~"}

var mdParts = []string{"\n", "\n", "\n\n", " ", "# ", "## ", " #", "> ", "- ", "1. ", "  ", "\t", "*", "**", "***", "_", "__", "`", "``", "```", "```go\n", "```yml\n", "```\u00a0\n", "~~~", "[", "](", ")", "[a](b)", "![a](b)", "a", "b c", "가", "😀", "\\", "<b>", "&amp;", "\xff", "var a = 1", "===", "---", "\u3000", "|"}

func join(r *rand.Rand, parts []string, n int) string {
	var b strings.Builder
	for range n {
		b.WriteString(pick(r, parts))
	}
	return b.String()
}

func randomDoc(r *rand.Rand, langs []string) string {
	var b strings.Builder
	for range 1 + r.Intn(5) {
		prefix := pick(r, []string{"", "", "", "", "> ", ">", ">\t", "- ", "-\t", "1. ", "> - ", " ", "  "})
		rest := prefix
		if strings.ContainsAny(prefix, "-1") {
			rest = strings.NewReplacer("-", " ", "1.", "  ").Replace(prefix)
		}
		line := func(s string) {
			b.WriteString(prefix + s + "\n")
			prefix = rest
		}
		for range r.Intn(2) * r.Intn(3) {
			line(pick(r, []string{"[.code-highlight: 1]", "[.code-highlight: 2-3, 1]", "[.Code-Highlight: all]", "[.code-highlight: x 1]", "[.code-highlight: 1]\n", "글"}))
			if r.Intn(2) == 0 {
				line("")
			}
		}
		info := randomInfo(r)
		if r.Intn(2) == 0 {
			info = pick(r, langs) + pick(r, []string{"", "", " {1}", " title=a.go", " mark=x mark=\"가\"", " dim=1-2 {2}", " nonumber fit"})
		}
		if r.Intn(10) == 0 {
			info = pick(r, []string{"src=a.py", "src=\"dir/b.go\" {1}", "src=crlf.txt mark=a", "src=no.py", "sh src=../a.sh"})
		}
		info = strings.ReplaceAll(info, "`", "'")
		body := join(r, codeParts, r.Intn(14))
		if r.Intn(8) == 0 {
			for _, l := range strings.Split(body, "\n") {
				line("    " + l)
			}
			b.WriteString("\n")
			continue
		}
		mark := pick(r, []string{"```", "```", "```", "~~~", "````"})
		line(mark + info)
		if len(body) > 0 {
			for _, l := range strings.Split(body, "\n") {
				line(l)
			}
		}
		if r.Intn(8) > 0 {
			line(mark)
			b.WriteString("\n")
		}
	}
	if s := b.String(); r.Intn(6) == 0 {
		return strings.TrimRight(s, "\n")
	} else {
		return s
	}
}

func random(c *cases, r *rand.Rand, n int) {
	langs := mdoc.CodegenLanguages()
	files := []file{{rel: "a.py", data: rep("import os\n", 1)}, {rel: "dir/b.go", data: rep("package a\nvar b", 1)}, {rel: "crlf.txt", data: rep("a\r\nb\n", 1)}}
	for range n {
		for range 3 {
			c.info(randomInfo(r))
		}
		c.str("path", join(r, pathParts, 1+r.Intn(6)), mdoc.CodegenPath)
		c.hl(join(r, []string{"1", "2", "-", "-", ",", " ", "0", "99", "x", "+", "all", "\t", "3-5"}, r.Intn(7)), r.Intn(12), r.Intn(2) == 0)
		c.blocks(rep(randomDoc(r, langs), 1), files, r.Intn(2) == 0, false)
		c.wb("md", "", rep(join(r, mdParts, r.Intn(16)), 1))
		lang := ""
		if r.Intn(3) > 0 {
			lang = pick(r, langs)
		}
		code := join(r, codeParts, r.Intn(14))
		c.wb("code", lang, rep(code, 1))
		c.str("guess", code, one(mdoc.CodegenGuess))
	}
}
