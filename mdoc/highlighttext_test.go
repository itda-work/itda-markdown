package mdoc

import (
	"strings"
	"testing"

	"github.com/alecthomas/chroma/v2"
)

// chroma v2.23.1 의 렉서가 글자를 빼거나 더하는 글과, 같은 언어에서 색이 남는 글.
var highlightTextSamples = []struct{ lang, bad, good string }{
	{"c3", "import std::collections::{List, Map, Set};\n", "import std::io;\nfn void main() {}\n"},
	{"odin", "#+build linux,darwin,windows\npackage a\n", "#+build linux, darwin, windows\npackage a\n"},
	{"odin", "#+feature dynamic-lit\n", "#+feature dynamic-lit\npackage a\n"},
	{"rgbasm", "opt b.X, g.oOX, p1\n", "ld a, b\n"},
	{"rgbasm", "pusho a, b, c\n", "ld a, 1\n"},
	{"devicetree", "a {\n\tstatus = <&b>;\n};\n", "&uart0 {\n\tstatus = \"okay\";\n};\n"},
	{"dts", "a {\n\tstatus ;\n\tb;\n};\n", "a {\n\tb;\n};\n"},
	{"caddyfile", "\n{\n\tdebug\n}\n", "{\n\tdebug\n}\n"},
	{"caddyfile", "  {\n\tdebug\n}\n", "# a\n{\n\tdebug\n}\n"},
	{"caddyfile", "{\n", "example.com {\n\troot * /a\n}\n"},
	{"xorg.conf", "Section \"A\"\nSubSection \"B\"\nEndSubSection\nEndSection\n", "Section \"A\"\nEndSection\n"},
	{"sed", "\\,a, d\n", "s/a/b/g\n"},
	{"sed", "\\|/usr|d\n", "/usr/d\n"},
	{"ruby", "y = %  a\n", "y = a % b # 가 😀\n"},
	{"crystal", "%  a\n", "a % b\n"},
	{"svelte", "<script lang=\"ts\">let a = 1 </script>\n", "<script lang=\"ts\">let a = {}</script>\n"},
	{"cql", "CREATE FUNCTION f(a int) RETURNS int LANGUAGE javascript AS $$ return a; $$;\n", "SELECT a FROM b;\n"},
}

// 어느 언어든 코드 블록의 글자는 원문 그대로다. 색칠한 글자가 원문과 다른 블록은 모르는 언어와 같은 꼴이다.
func TestHighlightKeepsText(t *testing.T) {
	const next = "\n```go\nvar a = 1\n```\n"
	for _, s := range highlightTextSamples {
		doc := func(lang, code string) string { return "```" + lang + " {1}\n" + code + "```\n" + next }
		got, plain := render(t, doc(s.lang, s.bad)), render(t, doc("no-such-lang", s.bad))
		if text := codeText(t, got.HTML); text != s.bad {
			t.Errorf("%s: %q, 원문 %q", s.lang, text, s.bad)
		}
		if want := strings.ReplaceAll(plain.HTML, "no-such-lang", s.lang); got.HTML != want {
			t.Errorf("%s:\n%s\n모르는 언어:\n%s", s.lang, got.HTML, want)
		}
		if b := got.EditorTokens; len(b) != 2 || len(b[0].Tokens) != 0 || len(b[1].Tokens) == 0 {
			t.Errorf("%s: 편집기 블록 %+v", s.lang, b)
		}
		if r, err := WbFormat("code", s.lang, s.bad); err != nil || len(r.Spans) != 0 {
			t.Errorf("%s: 판서 %+v %v", s.lang, r, err)
		}

		h := render(t, doc(s.lang, s.good))
		first, _, _ := strings.Cut(h.HTML, "</code>")
		if text := codeText(t, h.HTML); text != s.good || !strings.Contains(first, `class="hl-`) || len(h.EditorTokens[0].Tokens) == 0 {
			t.Errorf("%s: 정상 글의 색이나 글자가 다르다: %q\n%s", s.lang, text, first)
		}
		if r, err := WbFormat("code", s.lang, s.good); err != nil || len(r.Spans) == 0 {
			t.Errorf("%s: 정상 글의 판서 %+v %v", s.lang, r, err)
		}
	}
}

// 안쪽 블록의 글자가 어긋나면 바깥 블록 전체가 색 없이 원문 그대로다.
func TestHighlightKeepsNestedText(t *testing.T) {
	inner := highlightTextSamples[0]
	for _, c := range []struct{ lang, before, after string }{
		{"markdown", "# a\n\n```c3\n", "```\n"},
		{"org", "* a\n#+BEGIN_SRC c3\n", "#+END_SRC\n"},
		{"rst", ".. code-block:: c3\n\n    ", "\n뒤\n"},
	} {
		for _, code := range []string{inner.bad, "int a;\n"} {
			src := c.before + code + c.after
			h := render(t, "````"+c.lang+"\n"+src+"````\n").HTML
			if got := codeText(t, h); got != src {
				t.Errorf("%s: %q, 원문 %q", c.lang, got, src)
			}
			if colored := strings.Contains(h, `class="hl-`); colored != (code != inner.bad) {
				t.Errorf("%s: 색 %v:\n%s", c.lang, colored, h)
			}
		}
	}
}

// 봐주는 차이는 줄바꿈 꼴과, 줄바꿈으로 끝나지 않는 글에 더한 끝 줄바꿈뿐이다.
func TestHighlightTokensText(t *testing.T) {
	lexer := func(parts ...string) chroma.Lexer {
		l := fixedLexer{}
		for _, p := range parts {
			l.tokens = append(l.tokens, chroma.Token{Type: chroma.Name, Value: p})
		}
		return l
	}
	for _, c := range []struct {
		text string
		out  []string
		ok   bool
	}{
		{"가 😀\n", []string{"가 ", "", "😀\n"}, true},
		{"a\r\nb\rc\r\n", []string{"a\nb", "\nc\n"}, true},
		{"a", []string{"a"}, true},
		{"a", []string{"a\n"}, true},
		{"a", []string{"a", "\n"}, true},
		{"", nil, true},
		{"", []string{"\n"}, true},
		{"a", []string{"a\n\n"}, false},
		{"a", []string{"a", "\n", "\n"}, false},
		{"a\n", []string{"a"}, false},     // 원문의 끝 줄바꿈이 사라졌다
		{"a\n", []string{"a\n\n"}, false}, // 이미 줄바꿈으로 끝난다
		{"a\r\n", []string{"a\r\n"}, false},
		{"ab", []string{"a"}, false},
		{"ab", nil, false},
		{"ab", []string{"b", "a"}, false},
		{"a b\n", []string{"a\n", " b\n"}, false},
		{"a\xffb\n", []string{"a\ufffdb\n"}, false}, // 깨진 UTF-8 을 바꾼 것도 봐주지 않는다
	} {
		if tokens, ok := highlightTokens(lexer(c.out...), c.text); ok != c.ok || ok && len(tokens) != len(c.out) {
			t.Errorf("%q → %q: %v(토큰 %d), 바란 것 %v", c.text, c.out, ok, len(tokens), c.ok)
		}
	}
}

// 줄바꿈 꼴·닫지 않은 펜스·빈 블록·여러 바이트 글자에서도 색과 글자가 남는다.
func TestHighlightTextEdges(t *testing.T) {
	const code = "// 가 😀 é\nvar a = \"나\"\n"
	want := codeText(t, render(t, "```go\n"+code+"```\n").HTML)
	for name, src := range map[string]string{
		"LF": "```go\n" + code + "```\n", "CRLF": strings.ReplaceAll("```go\n"+code+"```\n", "\n", "\r\n"), "CR": strings.ReplaceAll("```go\n"+code+"```\n", "\n", "\r"),
		"닫지 않음": "```go\n" + code, "끝 줄바꿈 없음": strings.TrimSuffix("```go\n"+code, "\n"),
	} {
		r := render(t, src)
		if got := codeText(t, r.HTML); got != want || want != code || !strings.Contains(r.HTML, `class="hl-`) || len(r.EditorTokens[0].Tokens) == 0 {
			t.Errorf("%s: %q\n%s", name, got, r.HTML)
		}
	}
	for _, lang := range []string{"go", "php", "json", "c3", "http"} {
		if got := codeText(t, render(t, "```"+lang+"\n```\n").HTML); got != "" {
			t.Errorf("빈 %s 블록: %q", lang, got)
		}
		if r, err := WbFormat("code", lang, ""); err != nil || len(r.Spans) != 0 {
			t.Errorf("빈 %s 판서: %+v %v", lang, r, err)
		}
	}
	// 판서는 CRLF 원문을 그대로 받는다 — 첫 줄까지 칠하고 줄바꿈이 어긋난 데서 멈추는 것은 전과 같다(wbTokens)
	r, err := WbFormat("code", "go", "var a = 1\r\nvar b = 2\r\n")
	if err != nil || len(r.Spans) == 0 || wbSum(r.Spans) > len("var a = 1\r\n") {
		t.Errorf("CRLF 판서: %+v %v", r, err)
	}
}
