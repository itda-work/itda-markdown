package mdoc

import (
	"html"
	"reflect"
	"strings"
	"testing"

	"github.com/alecthomas/chroma/v2"
	"github.com/alecthomas/chroma/v2/lexers"
)

// 색칠하지 않는 언어마다 chroma 렉서가 끝나지 않거나 panic 하는 글(highlight.go highlightOff).
var highlightOffSamples = []struct {
	name  string // chroma 렉서 이름
	langs []string
	files []string
	mime  string
	code  string
}{
	{"Jungle", []string{"jungle", "JUNGLE"}, []string{"a.jungle"}, "text/x-jungle", "a {\n"},
	{"JSONata", []string{"jsonata", "JSONata"}, []string{"a.jsonata"}, "", "/* a\n"},
	{"SquidConf", []string{"squidconf", "squid.conf", "squid"}, []string{"squid.conf"}, "text/x-squidconf", "::T\n"},
	{"Standard ML", []string{"sml"}, []string{"a.sml", "a.sig", "a.fun"}, "text/x-standardml", "exception\n"},
	{"Raku", []string{"raku", "perl6", "pl6"}, []string{"a.raku", "a.p6", "a.rakumod"}, "text/x-raku", "=begin pod\n"},
	{"YANG", []string{"yang"}, []string{"a.yang"}, "application/yang", "/* a /* b */ */\n"},
	{"SourcePawn", []string{"sp", "SourcePawn"}, []string{"a.sp"}, "text/x-sourcepawn", "가 f() {\n"},
	{"PSL", []string{"psl"}, []string{"a.psl", "a.TRIG"}, "text/x-psl", "#WARN\n"},
}

func TestHighlightOffList(t *testing.T) {
	if len(highlightOffSamples) != len(highlightOff) {
		t.Errorf("시험 글 %d개, highlightOff %d개", len(highlightOffSamples), len(highlightOff))
	}
	for i, s := range highlightOffSamples {
		if s.name != highlightOff[i] {
			t.Errorf("%d: %q, highlightOff 는 %q", i, s.name, highlightOff[i])
		}
		// chroma 를 올려 이름이 바뀌면 여기서 드러난다 — 이름이 어긋나면 빠지지 않는다
		if !highlightOffNames[strings.ToLower(s.name)] {
			t.Errorf("%s: chroma 에 그 이름의 렉서가 없다", s.name)
		}
	}
	if lexers.GlobalLexerRegistry != highlightLexers {
		t.Error("chroma 전역 등록부가 바뀌지 않았다")
	}
}

// 이름·별칭·파일 이름 어느 길로 와도 모르는 언어와 같은 꼴이다.
func TestHighlightOffRendersLikeUnknown(t *testing.T) {
	doc := func(lang, code string) string {
		return "```" + lang + " title=\"t\" cols=2 {2} mark=\"b\"\n" + code + "a b <c>\n```\n\n뒤\n"
	}
	for _, s := range highlightOffSamples {
		for _, lang := range s.langs {
			got, want := render(t, doc(lang, s.code)), render(t, doc("no-such-lang", s.code))
			if h := strings.ReplaceAll(want.HTML, "no-such-lang", lang); got.HTML != h {
				t.Errorf("%s:\n%s\n모르는 언어:\n%s", lang, got.HTML, h)
			}
			if !strings.Contains(got.HTML, "data-hl=") || !reflect.DeepEqual(got.Warnings, want.Warnings) {
				t.Errorf("%s: 줄 강조나 경고가 다르다: %v\n%s", lang, got.Warnings, got.HTML)
			}
			if b := got.EditorTokens; len(b) != 1 || len(b[0].Tokens) != 0 || len(b[0].Content) == 0 {
				t.Errorf("%s: 편집기 블록 %+v", lang, b)
			}
			if r, err := WbFormat("code", lang, s.code+"var a = 1;\n"); err != nil || r.Lang != "" || len(r.Spans) != 0 {
				t.Errorf("%s: 판서 %+v %v", lang, r, err)
			}
			r, err := WbFormat("md", "", "```"+lang+"\n"+s.code+"```\n")
			if err != nil {
				t.Fatal(err)
			}
			for _, sp := range r.Spans {
				if strings.HasPrefix(sp.K, "hl-") {
					t.Errorf("%s: 판서 md 의 펜스에 색 %+v", lang, r.Spans)
				}
			}
		}
		for _, file := range s.files {
			for _, fence := range []string{"```title=\"" + file + "\"\n", "```:" + file + "\n"} {
				if got := render(t, fence+s.code+"```\n").HTML; strings.Contains(got, `class="hl-`) || !strings.Contains(got, `data-title="`+file+`"`) {
					t.Errorf("%s: %s", file, got)
				}
			}
		}
		// 언어 없이 내용만 — 이 렉서로 추정하지 않는다
		if r, err := WbFormat("code", "", s.code); err != nil || highlightOffNames[r.Lang] {
			t.Errorf("%s: 추정 %+v %v", s.name, r, err)
		}
	}
}

// 다른 렉서가 안쪽 언어로 넘기는 길 — 바깥은 색칠하고 안쪽은 넘기지 않는다.
func TestHighlightOffNested(t *testing.T) {
	type route struct{ lang, code string }
	routes := func(lang, mime, code string) []route {
		indent := "   " + strings.ReplaceAll(strings.TrimSuffix(code, "\n"), "\n", "\n   ") + "\n"
		out := []route{
			{"markdown", "# a\n\n```" + lang + "\n" + code + "```\n"},
			{"rst", ".. code-block:: " + lang + "\n\n" + indent + "\nb\n"},
			{"org", "* a\n#+BEGIN_SRC " + lang + "\n" + code + "#+END_SRC\n"},
		}
		if mime != "" {
			out = append(out, route{"http", "HTTP/1.1 200 OK\nContent-Type: " + mime + "\n\n" + code})
		}
		return out
	}
	// 길이 맞는지: 아는 언어면 안쪽도 색칠된다
	for _, r := range routes("go", "", "package a\n") {
		if got := render(t, "````"+r.lang+"\n"+r.code+"````\n").HTML; !strings.Contains(got, `<span class="hl-kn">package</span>`) {
			t.Errorf("%s 에서 안쪽 go 로 넘어가지 않는다:\n%s", r.lang, got)
		}
	}
	for _, s := range highlightOffSamples {
		for _, lang := range s.langs {
			want := routes("nosuchlang", "", s.code)
			for i, r := range routes(lang, s.mime, s.code) {
				got := render(t, "````"+r.lang+"\n"+r.code+"````\n").HTML
				if !strings.Contains(got, `class="hl-`) {
					t.Errorf("%s > %s: 바깥 색이 없다:\n%s", r.lang, lang, got)
				}
				if r.lang == "http" && !strings.Contains(got, html.EscapeString(strings.TrimSuffix(s.code, "\n"))) {
					t.Errorf("http > %s: 본문이 글자 그대로 나오지 않는다:\n%s", s.mime, got)
				}
				if i < len(want) && lang != "squid.conf" { // 점이 든 이름은 바깥 렉서의 언어 자리 규칙에 맞지 않는다
					w := render(t, "````"+r.lang+"\n"+want[i].code+"````\n").HTML
					if w = strings.ReplaceAll(w, "nosuchlang", lang); got != w {
						t.Errorf("%s > %s:\n%s\n모르는 언어:\n%s", r.lang, lang, got, w)
					}
				}
			}
		}
	}
}

// raku 블록이 앞에 있어도 뒤 블록이 달라지지 않는다(chroma 의 Raku 렉서는 전역 규칙을 고친다).
func TestHighlightOffRakuTwice(t *testing.T) {
	a, b := "```raku\nsay q[a];\n#`( x )\n```\n", "```raku\nmy $x = q:to/E/;\n b\n E\n```\n"
	one := strings.Replace(render(t, b).HTML, `data-line="1"`, `data-line="6"`, 1)
	if two := render(t, a+"\n"+b).HTML; !strings.HasSuffix(two, one) {
		t.Errorf("둘째 블록이 다르다:\n%s\n홀로:\n%s", two, one)
	}
}

// 시험용 렉서 — 규칙 "root" 하나.
func guardLexer(name string, rules chroma.Rules) chroma.Lexer {
	return chroma.MustNewLexer(&chroma.Config{Name: name, Aliases: []string{name}}, func() chroma.Rules { return rules })
}

func guardLexers() map[string]chroma.Lexer {
	return map[string]chroma.Lexer{
		// 폭 0 규칙이 되풀이된다(JSONata·SquidConf 꼴)
		"loopself": guardLexer("loopself", chroma.Rules{"root": {{Pattern: `x`, Type: chroma.Name}, {Pattern: `\w*`, Type: chroma.Name}}}),
		// 두 상태가 서로 밀고 뺀다(Jungle·Standard ML 꼴)
		"loopstate": guardLexer("loopstate", chroma.Rules{
			"root": {{Pattern: `x`, Type: chroma.Name}, {Pattern: `(?=\S)`, Type: chroma.None, Mutator: chroma.Push("in")}},
			"in":   {{Pattern: ``, Type: nil, Mutator: chroma.Pop(1)}},
		}),
		// 글자 있는 토큰을 내면서 제자리다
		"looptext": guardLexer("looptext", chroma.Rules{"root": {{Pattern: `(?=(.))`, Type: chroma.ByGroups(chroma.Name)}}}),
		// 규칙에 없는 상태로 간다(YANG·SourcePawn·PSL 꼴)
		"nostate": guardLexer("nostate", chroma.Rules{"root": {{Pattern: `.`, Type: chroma.Name, Mutator: chroma.Push("none")}}}),
	}
}

func TestHighlightTokensGuard(t *testing.T) {
	for name, lx := range guardLexers() {
		for _, text := range []string{"{ a", "a {\n", strings.Repeat("{ 가 ", 3000)} {
			if tokens, ok := highlightTokens(lx, text); ok || tokens != nil {
				t.Errorf("%s: %d 바이트에서 끊지 않았다(토큰 %d)", name, len(text), len(tokens))
			}
		}
	}
	// 끊는 기준 바로 안쪽은 그대로 둔다: 빈 토큰 글자 수 + 1024 개
	empties := func(n int) chroma.Lexer {
		return fixedLexer{append(repeatToken(chroma.Token{Type: chroma.Name}, n), chroma.Token{Type: chroma.Name, Value: "가나다"})}
	}
	if tokens, ok := highlightTokens(empties(1024+3), "가나다"); !ok || len(tokens) != 1024+4 {
		t.Errorf("기준 안쪽을 끊었다: %v %d", ok, len(tokens))
	}
	if _, ok := highlightTokens(empties(1024+4), "가나다"); ok {
		t.Error("기준 바깥을 끊지 않았다")
	}
}

func repeatToken(t chroma.Token, n int) []chroma.Token {
	out := make([]chroma.Token, n)
	for i := range out {
		out[i] = t
	}
	return out
}

// fixedLexer 는 정한 토큰만 낸다.
type fixedLexer struct{ tokens []chroma.Token }

func (l fixedLexer) Config() *chroma.Config { return &chroma.Config{Name: "fixed"} }
func (l fixedLexer) Tokenise(*chroma.TokeniseOptions, string) (chroma.Iterator, error) {
	return chroma.Literator(l.tokens...), nil
}
func (l fixedLexer) SetRegistry(*chroma.LexerRegistry) chroma.Lexer     { return l }
func (l fixedLexer) SetAnalyser(func(text string) float32) chroma.Lexer { return l }
func (l fixedLexer) AnalyseText(string) float32                         { return 0 }

// 색칠이 끊긴 블록만 색이 없고, 앞뒤 블록과 문서는 그대로다.
func TestHighlightGuardKeepsDocument(t *testing.T) {
	saved := highlightLexers
	goLexer := saved.Get("go")
	highlightLexers = chroma.NewLexerRegistry()
	highlightLexers.Register(goLexer)
	names := []string{}
	for name, lx := range guardLexers() {
		highlightLexers.Register(lx)
		highlightLanguages[name] = true
		names = append(names, name)
	}
	t.Cleanup(func() {
		highlightLexers = saved
		goLexer.SetRegistry(saved)
		for _, name := range names {
			delete(highlightLanguages, name)
		}
	})
	const next = "```go\nvar a = 1\n```\n"
	const bad = "{ <b> 가\n둘째 줄\n"
	colored := render(t, next).HTML
	colored = colored[strings.Index(colored, "<code"):]
	for _, name := range names {
		got := render(t, "```"+name+" {2}\n"+bad+"```\n\n"+next)
		plain := render(t, "```no-such-lang {2}\n"+bad+"```\n\n"+next)
		if want := strings.ReplaceAll(plain.HTML, "no-such-lang", name); got.HTML != want {
			t.Errorf("%s:\n%s\n모르는 언어:\n%s", name, got.HTML, want)
		}
		if !strings.HasSuffix(got.HTML, colored) || !strings.Contains(colored, `class="hl-`) {
			t.Errorf("%s: 다음 블록의 색이 다르다:\n%s", name, got.HTML)
		}
		if b := got.EditorTokens; len(b) != 2 || len(b[0].Tokens) != 0 || len(b[1].Tokens) == 0 {
			t.Errorf("%s: 편집기 블록 %+v", name, b)
		}
		if r, err := WbFormat("code", name, bad); err != nil || len(r.Spans) != 0 {
			t.Errorf("%s: 판서 %+v %v", name, r, err)
		}
	}
}

// 남은 렉서 모두가 짧은 깨진 글을 끝까지 나눈다 — chroma 를 올릴 때 새로 생긴 것을 찾는다.
func TestHighlightLexersShortText(t *testing.T) {
	texts := []string{
		"a {", "/* a", "::T", "=begin pod\n", "/* a /* b */ */", "가 f() {\n", "exception\n", "#WARN\n",
		"'", "\"a", "`", "{", "}", "(", ")", "[", "]", "<", "<a b=\"", "<?php $a = \"{$", "<%", "{{", "{%", "${", "#{", "\\",
		"/", "/a", "//", "#", "#if a\n", "--", "(*", "{-", "|", "<<E\n", "\"\"\"", "'''", "```a\n", "$", "@", "%", "&", "~", ":", ";", "=", "!", "?", "*",
		"0x", "1.", "a:b", "a = b\n", "[a]\n", "a\n\n  b", "\n", "\t", "\x00", "\x1a", "\u2028", "가", "😀", "İ",
		"if a then", "end", "begin", "function f(", "class A", "import a", "let x =", "fun f", "sig", "type a =",
	}
	for _, lx := range highlightLexers.Lexers {
		for _, text := range texts {
			if _, ok := highlightTokens(lx, text); !ok {
				t.Errorf("%s: %q 를 색칠하지 못한다", lx.Config().Name, text)
			}
		}
	}
}
