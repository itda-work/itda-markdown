package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"fmt"
	"hash/fnv"
	"io/fs"
	"maps"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"
	"unsafe"

	"github.com/alecthomas/chroma/v2"
	chromahtml "github.com/alecthomas/chroma/v2/formatters/html"
	"github.com/alecthomas/chroma/v2/lexers"
	"github.com/alecthomas/chroma/v2/styles"
)

// lexInput 은 토큰을 견줄 글 하나다.
type lexInput struct {
	Name string `json:"name"` // testdata:파일, sample:지문, made:이름
	Lang string `json:"lang"` // 이 글의 렉서 이름. 모르면 빈 글
	Text string `json:"text"`
}

// crossLimit 는 제 언어가 아닌 렉서에 넣을 때 글을 자르는 길이(바이트). 렉서 285개에 모두 넣으므로 짧게 자른다.
const crossLimit = 2048

// lexInputs 는 견줄 글을 모은다: chroma 의 견본(lexers/testdata), 표본(porting/samples) 문서의 코드 블록, 손으로 만든 글.
func lexInputs(samples string) ([]lexInput, error) {
	var out []lexInput
	remap, _ := runtime.FuncForPC(reflect.ValueOf(chroma.RemappingLexer).Pointer()).FileLine(0)
	root := filepath.Join(filepath.Dir(remap), "lexers", "testdata")
	err := filepath.WalkDir(root, func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || !strings.HasSuffix(p, ".actual") {
			return err
		}
		b, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		if !utf8.Valid(b) {
			b = []byte(strings.ToValidUTF8(string(b), "\ufffd"))
		}
		rel, _ := filepath.Rel(root, p)
		rel = strings.TrimSuffix(filepath.ToSlash(rel), ".actual")
		lang, _, _ := strings.Cut(rel, "/")
		if lang == rel {
			lang, _, _ = strings.Cut(rel, ".")
		}
		if lang == "analysis" {
			lang = ""
		} else if lexers.Get(lang) == nil {
			return fmt.Errorf("%s: 렉서가 없다", rel)
		}
		out = append(out, lexInput{"testdata:" + rel, lang, string(b)})
		return nil
	})
	if err != nil {
		return nil, err
	}

	b, err := os.ReadFile(filepath.Join(samples, "mdoc.Render.jsonl"))
	if err != nil {
		return nil, err
	}
	fence := regexp.MustCompile("(?ms)^```([A-Za-z0-9+#._-]+)[^\n`]*\n(.*?)^```")
	seen := map[string]bool{}
	sc := bufio.NewScanner(bytes.NewReader(b))
	sc.Buffer(nil, 64<<20)
	for sc.Scan() {
		var s struct {
			ID   string `json:"id"`
			Args []any  `json:"args"`
		}
		if err := json.Unmarshal(sc.Bytes(), &s); err != nil {
			return nil, err
		}
		if len(s.Args) == 0 {
			continue
		}
		doc, _ := s.Args[0].(string)
		for i, m := range fence.FindAllStringSubmatch(doc, -1) {
			key := m[1] + "\x00" + m[2]
			if seen[key] || lexers.Get(m[1]) == nil || m[1] == "math" || len(m[2]) > 64<<10 {
				continue
			}
			seen[key] = true
			out = append(out, lexInput{fmt.Sprintf("sample:%s#%d", s.ID, i), m[1], m[2]})
		}
	}
	return append(out, madeInputs...), sc.Err()
}

// madeInputs 는 정규식 엔진마다 뜻이 갈리기 쉬운 글과 끝나지 않은 글이다.
var madeInputs = []lexInput{
	{"made:empty", "", ""},
	{"made:newlines", "", "\n\n\n"},
	{"made:crlf", "", "a = 1\r\nb = 2\rc = 3\r\n\r\n// d\r\n"},
	{"made:no-newline", "", "if (x == \"a\") { return 1 } # c"},
	{"made:word", "", "Ⅷ ⓐ ª º ﬀ K ſ İ ı ß ẞ Σ ς κ\u0301 का कि ก็ 𝐱 𝟗 ٣ ४ a\u200db a\u200cb _\u203f_ x\u20dd 한글 漢字 カナ\n"},
	{"made:space", "", "a\u0085b\u00a0c\u2003d\u2028e\u2029f\u3000g\u180eh\ufeffi\x0bj\x0ck\x1cl\x1fm\n"},
	{"made:case", "", "SELECT ſelect ſELECT KEY Kelvin KEYWORD İF ıf STRASSE straße BEGIN End eND İnt FUNCTION Function\n"},
	{"made:hangul", "", "변수 = \"값\" # 설명\nfunction 이름(인자) { return '글' + `글`; } // 끝\nclass 가 { 나: 다 } /* 라 */\n"},
	{"made:emoji", "", "x = \"😀👨‍👩‍👧\" // 🎉\nprint('🇰🇷') # 👍🏽\n"},
	{"made:nul", "", "a\x00b\x01c\x7f\u0080 \\ \" ' ` $ @ # % ^ & * ( ) [ ] { } < > | ~ ; : , . ? !\n"},
	{"made:open", "", "\"open string\n'open char\n/* open comment\n<tag attr=\"x\n{ [ ( <<EOF\ntext\n"},
	{"made:quotes", "", "\"a\\\"b\" 'c\\'d' `e` \"\"\"f\"g\"\"\" '''h'i''' r\"j\" b'k' @\"l\"\"m\" $\"n{o}p\" %q(r) q{s}\n"},
	{"made:numbers", "", "0 1 12 0x1F 0b101 0o17 017 1.5 .5 5. 1e10 1.5e-3 1_000 0xDEAD_BEEF 10L 1.0f 1i 3j 'a' 0x 1e 1..2 1...3\n"},
	{"made:nested", "", "((((((((((a))))))))))[[[[[[b]]]]]]{{{{{{c}}}}}}<<<<d>>>>/*/*/*e*/*/*/(*(*f*)*)\n"},
	{"made:html", "", "<!DOCTYPE html>\n<html><head><style>a{color:red}</style><script>let a = 1 < 2;</script></head><body class=\"a\" id=b>&amp; <?php echo \"x\"; ?> {{ x }} {% if a %} b {% endif %} <% c %></body></html>\n"},
	{"made:http", "http", "POST /a HTTP/1.1\nHost: a.example\nContent-Type: application/json; charset=utf-8\n\n{\"a\": [1, true, null]}\n"},
	{"made:http-plus", "http", "HTTP/1.1 200 OK\nContent-Type: application/calendar+xml\n\n<a b=\"c\">d</a>\n"},
	{"made:http-unknown", "http", "HTTP/1.1 200 OK\nContent-Type: application/x-none\n\nbody\nbody\n"},
	{"made:haxe-pre", "haxe", "class A {\n#if (a && !b)\n function f() { var x = [1, 2]; }\n#elseif c\n var y:Int = 3;\n#else\n function g(a:Int, ?b:String):Void {}\n#end\n #if d\n var z = { a: 1, b: function() return 2 };\n #error \"no\"\n #end\n}\n"},
	{"made:md-code", "markdown", "# a\n\n```go\npackage a\n```\n\n- [ ] b *c* **d**\n\n```none-such\nx\n```\n\n```raku\nmy $a = 'b';\n```\n"},
	{"made:rst-code", "rst", "a\n=\n\n.. code-block:: python\n\n    def a():\n        return 1\n\nb ``c`` *d*\n\n.. code:: none-such\n\n    x\n\n"},
	{"made:svelte", "svelte", "<script lang=\"ts\">\n let a: number = 1;\n</script>\n{#if a > 0}\n <p on:click|once={() => a++}>{a}</p>\n{:else}\n b\n{/if}\n{#await p then v}{v}{/await}\n<style lang=\"scss\">$a: 1; a { b: c }</style>\n"},
	{"made:php", "phtml", "<ul>\n<?php foreach ($a as $b): ?>\n <li class=\"<?= $b ?>\"><?php echo htmlspecialchars($b); ?></li>\n<?php endforeach ?>\n</ul>"},
	{"made:go-raw", "go", "package a\n\nconst t = `{{ if .A }}b{{ end }} c`\n\nfunc f (x int) string { return \"d\" + `e` }\n"},
	{"made:raku-quotes", "raku", "my $a = q:to/END/;\n  b $c\n  END\nsay qq{d {e} f}; say Q[g]; say q:c'h{1+2}';\nsay qw<i j>; say \"k $l.m() {n}\";\nmy %h = :a(1), :b<c d>, :!e, :3f;\n"},
	{"made:raku-regex", "raku", "if $a ~~ m:i/ <alpha>+ { say 'x' } $<b>=[c|d] / { }\n$b ~~ s/a/b/; $b ~~ s{c} = 'd'; $b ~~ tr/a..z/A..Z/;\ntoken t { <.ws> [ 'a' || \"b\" ] <!before c> <[a..z]-[aeiou]> }\nrx/ \\d+ % ',' /;\n"},
	{"made:raku-pod", "raku", "=begin pod\n\n=head1 A\n\nB<b> I<i C<c>> U<<d>>\n\n=begin code :lang<go>\npackage a\n=end code\n\n=item e\n\n=end pod\n\n#| f\nsub g(Int $h) { }\n#=( i )\n#`[ j [k] ]\n=finish\nl\n"},
	{"made:raku-open", "raku", "say q[a [b] c\n"},
	{"made:raku-open-pod", "raku", "=begin pod\na\n"},
	{"made:raku-open-comment", "raku", "#`( a\nb\n"},
	{"made:raku-hangul", "raku", "say q{가 \\} 나} ~ '다'; #`(라 (마) 바) say «사 아»;\nmy $자 = 1;\n"},
	{"made:yaml", "yaml", "a: &b\n  - c: 'd'\n    e: |\n      f\n      g\n  - *b\n\"h\": !!int 3 # i\n? j\n: k\n---\n...\n"},
	{"made:backtrack", "", strings.Repeat("a", 60) + "!\n" + strings.Repeat("(a+", 20) + "\n" + strings.Repeat("\\", 41) + "\"\n"},
	// 포장이 있는 렉서(PHTML)가 제 규칙으로 되돌아가는 글. 다른 렉서를 거쳐서도 닿는다
	{"made:phtml-self", "phtml", "<p><?php echo \"a {$b} c\"; ?></p>\n"},
	{"made:phtml-self-name", "phtml", "<p><?php echo \"a {${b}} c {$d[\"e\"]} {$f->g()}\"; ?></p>\n"},
	{"made:md-phtml", "markdown", "```phtml\n<?php echo \"{$a}\"; ?>\n```\n"},
	{"made:rst-phtml", "rst", ".. code-block:: phtml\n\n    <?php echo \"{$a}\"; ?>\n\n"},
	// 적어 둔 상태 더미가 덮어써지는지가 Go 슬라이스의 용량에 달린 글. 뒤의 것은 용량이 256 을 넘어 느는 법이 바뀐 다음이다
	{"made:haxe-stack", "haxe", "( #if b { #else 1 \n"},
	{"made:haxe-stack-deep", "haxe", "function f() { var x = " + strings.Repeat("( ", 195) + "#if a 1 #else ) "},
	// 대소문자를 가리지 않는 역참조. İ 는 i 와 같고 ſ 는 s 와 다르다
	{"made:ref-org-same", "org", "#+begin_İ\nx\n#+end_i\ny\n#+begin_a\nx\n#+end_A\n#+begin_\u212a\nx\n#+end_k\n#+begin_ǅ\nx\n#+end_ǆ\n#+begin_ß\nx\n#+end_ẞ\ny\n"},
	{"made:ref-org-other", "org", "#+begin_ſ\nx\n#+end_s\ny\n#+begin_Σ\nx\n#+end_ς\ny\n"},
	{"made:ref-php-same", "php", "<?php\n$a = <<<İD\nx\nid;\n$b = 1;\n"},
	{"made:ref-php-other", "php", "<?php\n$a = <<<sd\nx\nſd;\n$b = 1;\n"},
	{"made:ref-phtml", "phtml", "<?php\n$a = <<<İD\nx\nid;\n?><p>\n"},
	{"made:ref-sql", "postgres", "DO $İ$ select 1 $i$;\nselect $s$ a $ſ$;\nselect $İ$ b $i$;\n"},
	{"made:ref-cql", "cql", "CREATE FUNCTION f() RETURNS int LANGUAGE java AS $$ a $$;\nselect :'İ', :\"a\"\n"},
	// 게으른 되풀이의 양쪽이 같은 글자다. 짧은 쪽이 맞는다
	{"made:rgbasm-quotes", "rgbasm", "db #\"\"\"\"\"\"\" , #\"\"\"a\"\"\"\" b\n"},
	{"made:sourcepawn-hangul", "sourcepawn", "가 f() {\n}\n"},
}

// cut 은 글자 가운데를 자르지 않고 n 바이트 안으로 줄인다.
func cut(s string, n int) string {
	if len(s) <= n {
		return s
	}
	for !utf8.RuneStart(s[n]) {
		n--
	}
	return s[:n]
}

// 렉서 하나가 낸 토큰. 끝나지 않으면 ("endless", nil), panic 이면 ("panic: …", nil).
func lexTokens(l chroma.Lexer, text string) (tokens []chroma.Token, fail string) {
	defer func() {
		if r := recover(); r != nil {
			tokens, fail = nil, fmt.Sprint("panic: ", r)
		}
	}()
	defer restoreRules()
	it, err := l.Tokenise(nil, text)
	if err != nil {
		return nil, "error: " + err.Error()
	}
	empty := 0
	for t := it(); t != chroma.EOF; t = it() {
		tokens = append(tokens, t)
		if t.Value == "" {
			if empty++; empty > 100000 {
				return nil, "endless"
			}
		} else {
			empty = 0
		}
	}
	return tokens, ""
}

type savedRules struct {
	rules map[string][]*chroma.CompiledRule
	saved map[string][]*chroma.CompiledRule
}

var rakuSaved *savedRules

// restoreRules 는 raku 렉서가 돌면서 바꿔 끼운 규칙을 처음 것으로 되돌린다. 되돌리지 않으면 앞 글이 뒤 글의 결과를 바꿀 수
// 있다(TestRakuLeak).
func restoreRules() {
	if rakuSaved == nil {
		l := lexers.Get("raku").(*chroma.RegexLexer)
		if _, err := l.Rules(); err != nil {
			panic(err)
		}
		f := reflect.ValueOf(l).Elem().FieldByName("rules")
		rules := *(*map[string][]*chroma.CompiledRule)(unsafe.Pointer(f.UnsafeAddr()))
		rakuSaved = &savedRules{rules, map[string][]*chroma.CompiledRule{}}
		for k, v := range rules {
			rakuSaved.saved[k] = slices.Clone(v)
		}
		return
	}
	for k, v := range rakuSaved.saved {
		copy(rakuSaved.rules[k], v)
	}
}

// tokenHash 는 토큰 목록의 지문이다: 토큰마다 종류의 값(십진수), 0, 글, 0 을 이은 것의 FNV-1a 64비트 가운데 아래 32비트.
func tokenHash(tokens []chroma.Token) string {
	h := fnv.New64a()
	for _, t := range tokens {
		_, _ = h.Write(append(strconv.AppendInt(nil, int64(t.Type), 10), 0))
		_, _ = h.Write(append([]byte(t.Value), 0))
	}
	return fmt.Sprintf("%08x", uint32(h.Sum64()))
}

func readInputs(path string) ([]lexInput, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	var out []lexInput
	dec := json.NewDecoder(f)
	for dec.More() {
		var in lexInput
		if err := dec.Decode(&in); err != nil {
			return nil, err
		}
		out = append(out, in)
	}
	return out, nil
}

func lexerText(l chroma.Lexer, in lexInput) string {
	if in.Lang != "" && lexers.Get(in.Lang) == l {
		return in.Text
	}
	return cut(in.Text, crossLimit)
}

// lexResult 는 토큰의 지문이다. 끝나지 않으면 endless, panic 이면 panic.
func lexResult(l chroma.Lexer, text string) string {
	tokens, fail := lexTokens(l, text)
	if fail != "" {
		return strings.TrimSuffix(strings.Fields(fail)[0], ":")
	}
	return tokenHash(tokens)
}

// lexHashes 는 렉서마다(한 줄) 글마다(한 칸) 지문을 적는다. shard 는 "k/n" 이면 렉서를 n 조각으로 나눈 k 째만 한다.
func lexHashes(inputs []lexInput, shard string) (string, error) {
	k, n := 0, 1
	if shard != "" {
		if _, err := fmt.Sscanf(shard, "%d/%d", &k, &n); err != nil {
			return "", err
		}
	}
	restoreRules()
	var b strings.Builder
	for i, l := range lexers.GlobalLexerRegistry.Lexers {
		if i%n != k {
			continue
		}
		cells := make([]string, len(inputs))
		for j, in := range inputs {
			cells[j] = lexResult(l, lexerText(l, in))
		}
		b.WriteString(l.Config().Name + "\t" + strings.Join(cells, " ") + "\n")
	}
	return b.String(), nil
}

// lexOwn 은 글마다 제 렉서로 나눈 지문을 한 줄씩 적는다.
func lexOwn(inputs []lexInput) string {
	restoreRules()
	var b strings.Builder
	for _, in := range inputs {
		if l := lexers.Get(in.Lang); l != nil {
			b.WriteString(lexResult(l, in.Text))
		}
		b.WriteByte('\n')
	}
	return b.String()
}

// lexNames 는 이름·파일 이름·내용으로 렉서를 찾은 결과와 HTML 의 지문을 한 줄에 하나씩 적는다.
func lexNames(inputs []lexInput) (string, error) {
	var b strings.Builder
	name := func(l chroma.Lexer) string {
		if l == nil {
			return "-"
		}
		return l.Config().Name
	}
	line(&b, append([]string{"names"}, lexers.Names(true)...)...)

	seen := map[string]bool{}
	get := func(s string) {
		if !seen[s] {
			seen[s] = true
			line(&b, "get", s, name(lexers.Get(s)))
		}
	}
	for _, n := range lexers.Names(true) {
		get(n)
		get(strings.ToLower(n))
		get(strings.ToUpper(n))
	}
	for _, s := range []string{"", "none-such", "yml", "Dockerfile", "a.go", ".py", "x/y.rs", "İ", "TYPESCRIPT ", "GO\u0301"} {
		get(s)
	}

	files := map[string]bool{"": true, "/": true, "a": true, "a.none-such": true, ".": true, "a/": true, "가나.go": true, "a b.py": true, "*.go": true, "a.go/b": true}
	sets := regexp.MustCompile(`\[([^\]])[^\]]*\]`)
	for _, l := range lexers.GlobalLexerRegistry.Lexers {
		c := l.Config()
		for _, p := range slices.Concat(c.Filenames, c.AliasFilenames) {
			p = sets.ReplaceAllString(p, "$1")
			for _, f := range []string{p, strings.ReplaceAll(p, "*", "a"), strings.ReplaceAll(p, "*", "")} {
				files[f] = true
				files["d.py/"+f] = true
				files[f+".bak"] = true
				files[f+"~"] = true
				files[f+"x"] = true
				files[strings.ToUpper(f)] = true
			}
		}
	}
	for _, f := range slices.Sorted(maps.Keys(files)) {
		line(&b, "match", f, name(lexers.Match(f)))
	}

	restoreRules()
	formatter := chromahtml.New(chromahtml.WithClasses(true), chromahtml.ClassPrefix("hl-"), chromahtml.PreventSurroundingPre(true))
	for i, in := range inputs {
		line(&b, "analyse", strconv.Itoa(i), name(lexers.Analyse(in.Text)))
		l := lexers.Get(in.Lang)
		if l == nil {
			continue
		}
		tokens, fail := lexTokens(l, in.Text)
		if fail != "" {
			continue
		}
		h := fnv.New64a()
		if err := formatter.Format(h, styles.Fallback, chroma.Literator(tokens...)); err != nil {
			return "", err
		}
		line(&b, "html", strconv.Itoa(i), fmt.Sprintf("%08x", uint32(h.Sum64())))
	}
	return b.String(), nil
}

// lexOne 은 렉서 하나와 글 하나의 토큰을 모두 적는다(다른 곳을 찾을 때).
func lexOne(inputs []lexInput, lexer string, index int) string {
	restoreRules()
	l := lexers.Get(lexer)
	tokens, fail := lexTokens(l, lexerText(l, inputs[index]))
	var b strings.Builder
	for _, t := range tokens {
		fmt.Fprintf(&b, "%d\t%s\n", t.Type, strconv.Quote(t.Value))
	}
	return b.String() + fail
}
