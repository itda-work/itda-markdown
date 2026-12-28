package mdoc

import (
	"html"
	"slices"
	"strings"
	"testing"
	"unicode/utf16"

	"github.com/alecthomas/chroma/v2"
	"github.com/alecthomas/chroma/v2/lexers"
)

const httpHead = "HTTP/1.1 200 OK\n"

// codeText 는 첫 코드 블록의 글자다(태그를 빼고 엔티티를 푼다).
func codeText(t *testing.T, h string) string {
	t.Helper()
	i := strings.Index(h, "<code")
	j := strings.Index(h, "</code>")
	if i < 0 || j < i {
		t.Fatalf("코드 블록이 없다: %s", h)
	}
	i += strings.Index(h[i:], ">") + 1
	return html.UnescapeString(highlightTag.ReplaceAllString(h[i:j], ""))
}

// http 블록의 글자는 Content-Type 이 무엇이든 모두 나오고, 아는 형식이면 본문이 그 언어의 색이다.
func TestHTTPBodyKept(t *testing.T) {
	const jsonBody, jsonKey = "{\"a\": [1,\n  true]}\n", `<span class="hl-nt">&#34;a&#34;</span>`
	for _, c := range []struct {
		name, code string
		color      string // 본문에 있어야 하는 색
	}{
		{"응답", httpHead + "Content-Type: application/json\n\n" + jsonBody, jsonKey},
		{"요청", "POST /a HTTP/1.1\nHost: example.com\nContent-Type: application/json\n\n" + jsonBody, jsonKey},
		{"charset", httpHead + "Content-Type: application/json; charset=utf-8\n\n" + jsonBody, jsonKey},
		{"소문자 이름", httpHead + "content-type: application/json\n\n" + jsonBody, jsonKey},
		{"+json", httpHead + "Content-Type: application/problem+json\n\n" + jsonBody, jsonKey},
		{"+xml", httpHead + "Content-Type: application/atom+xml\n\n<a b=\"c\">\n  가\n</a>\n", `<span class="hl-nt">&lt;a</span>`},
		{"겹친 렉서", httpHead + "Content-Type: text/html\n\n<p>가</p>\n<script>var a = 1</script>\n", `<span class="hl-kd">var</span>`},
		{"뒤 머리", httpHead + "Content-Type: application/json\nX-A: b\n  이어짐\n\n" + jsonBody, jsonKey},
		{"본문의 빈 줄", httpHead + "Content-Type: application/json\n\n\n{\"a\": 1}\n\n\n{\"b\": 2}\n", jsonKey},
		{"모르는 형식", httpHead + "Content-Type: application/x-no-such\n\n" + jsonBody, ""},
		{"/ 없는 +", httpHead + "Content-Type: a+b\n\n" + jsonBody, ""},
		{"+ 뿐", httpHead + "Content-Type: +\n\n" + jsonBody, ""},
		{"; 뿐", httpHead + "Content-Type: ;\n\n" + jsonBody, ""},
		{"형식 없음", httpHead + "Host: a\n\n" + jsonBody, ""},
		{"본문 없음", httpHead + "Content-Type: application/json\n", ""},
		{"빈 본문", httpHead + "Content-Type: application/json\n\n", ""},
		{"머리도 없음", "그냥 글\n" + jsonBody, ""},
		{"안쪽이 http", httpHead + "Content-Type: message/http\n\n" + httpHead + "Content-Type: application/json\n\n" + jsonBody, ""},
	} {
		h := render(t, "```http\n"+c.code+"```\n").HTML
		if got := codeText(t, h); got != c.code {
			t.Errorf("%s: 글자가 다르다\n%q\n바란 것\n%q", c.name, got, c.code)
		}
		if !strings.Contains(h, c.color) || !strings.Contains(h, `class="hl-`) {
			t.Errorf("%s: %s 가 없다:\n%s", c.name, c.color, h)
		}
	}
	// 색칠하지 않는 여덟의 형식 — 본문은 색 없는 글자다
	for _, s := range highlightOffSamples {
		if s.mime == "" {
			continue
		}
		code := httpHead + "Content-Type: " + s.mime + "\n\n" + s.code
		h := render(t, "```http\n"+code+"```\n").HTML
		if got := codeText(t, h); got != code {
			t.Errorf("%s: %q, 바란 것 %q", s.mime, got, code)
		}
		if !strings.Contains(h, "\n\n"+html.EscapeString(s.code)+"</code>") {
			t.Errorf("%s: 본문에 색이 있다:\n%s", s.mime, h)
		}
	}
}

// 안쪽 블록으로 품는 렉서에서도 본문이 남는다. rst 는 전역 등록부에서, markdown·org 는 자기 등록부에서 http 를 찾는다.
func TestHTTPBodyKeptNested(t *testing.T) {
	const code = httpHead + "Content-Type: application/json\n\n{\"a\": 1}\n"
	for lang, src := range map[string]string{
		"markdown": "# a\n\n```http\n" + code + "```\n",
		"org":      "* a\n#+BEGIN_SRC http\n" + code + "#+END_SRC\n",
		"rst":      ".. code-block:: http\n\n" + "    " + strings.ReplaceAll(strings.TrimSuffix(code, "\n"), "\n", "\n    ") + "\n",
	} {
		h := render(t, "````"+lang+"\n"+src+"````\n").HTML
		if got := codeText(t, h); got != src {
			t.Errorf("%s: %q\n바란 것 %q", lang, got, src)
		}
		if lang != "rst" && !strings.Contains(h, `<span class="hl-nt">&#34;a&#34;</span>`) { // rst 는 들여쓴 채 넘겨 http 규칙에 맞지 않는다
			t.Errorf("%s: 안쪽 본문의 색이 없다:\n%s", lang, h)
		}
	}
}

// 줄 강조·줄 번호 속성은 그대로이고, 편집기 토큰과 판서 조각은 본문까지 원문 자리에 맞는다.
func TestHTTPBodyPositions(t *testing.T) {
	const code = httpHead + "Content-Type: application/json\n\n{\"가😀\": 1,\n \"b\": 2}\n"
	got, plain := render(t, "```http nonumber {4}\n"+code+"```\n"), render(t, "```no-such {4} nonumber\n"+code+"```\n")
	open := func(h string) string { return h[:strings.Index(h, "<code")] }
	if g, w := open(got.HTML), open(plain.HTML); g != w || !strings.Contains(g, `data-hl="4"`) {
		t.Errorf("pre 가 다르다: %s, 바란 것 %s", g, w)
	}
	units := utf16.Encode([]rune(code))
	key := len(utf16.Encode([]rune(code[:strings.Index(code, `"가`)])))
	at := func(kinds []string, where string) {
		if len(kinds) != len(units) {
			t.Fatalf("%s: 길이 %d, 원문 %d", where, len(kinds), len(units))
		}
		for i := key; i < key+5; i++ { // "가😀"
			if kinds[i] != "hl-nt" {
				t.Errorf("%s: %d 번째 종류 %q", where, i, kinds[i])
			}
		}
	}
	if len(got.EditorTokens) != 1 {
		t.Fatalf("편집기 블록 %d개", len(got.EditorTokens))
	}
	var kinds []string
	for _, k := range got.EditorTokens[0].Tokens {
		kinds = append(kinds, slices.Repeat([]string{k.Kind}, k.Length)...)
	}
	at(kinds, "편집기")
	r, err := WbFormat("code", "http", code)
	if err != nil || r.Lang != "http" {
		t.Fatalf("판서 %+v %v", r, err)
	}
	kinds = nil
	for _, s := range r.Spans {
		kinds = append(kinds, slices.Repeat([]string{s.K}, s.N)...)
	}
	for len(kinds) < len(units) { // 끝의 서식 없는 조각은 뺀다(wbRuns)
		kinds = append(kinds, "")
	}
	at(kinds, "판서")
}

// 등록부에서 HTTP 렉서의 자리와 설정은 chroma 의 것 그대로다.
func TestHTTPLexerRegistered(t *testing.T) {
	for _, name := range []string{"http", "HTTP"} {
		lx := highlightLexers.Get(name)
		if _, ok := lx.(httpBodyLexer); !ok || lx.Config() != lexers.HTTP.Config() || lexers.Get(name) != lx {
			t.Errorf("%s: %T", name, lx)
		}
	}
	names := []string{}
	for _, lx := range highlightLexers.Lexers {
		names = append(names, lx.Config().Name)
	}
	if n := len(slices.DeleteFunc(names, func(s string) bool { return s != "HTTP" })); n != 1 {
		t.Errorf("HTTP 렉서가 %d개", n)
	}
	if lx := lexers.MatchMimeType("message/http"); lx != nil {
		t.Errorf("message/http 가 %s 로 간다 — 안쪽이 다시 http 인 글을 시험에 더한다", lx.Config().Name)
	}
}

// 안전장치는 본문 렉서에도 걸린다: 본문에서 panic 하거나 제자리면 그 http 블록만 색이 없고 글자는 남는다.
func TestHTTPBodyGuard(t *testing.T) {
	saved := lexers.GlobalLexerRegistry
	reg := chroma.NewLexerRegistry()
	for name, lx := range guardLexers() {
		lx.Config().MimeTypes = []string{"text/x-" + name}
		reg.Register(lx)
	}
	lexers.GlobalLexerRegistry = reg // HTTP 렉서는 본문 렉서를 전역 등록부에서 찾는다
	t.Cleanup(func() { lexers.GlobalLexerRegistry = saved })
	for name := range guardLexers() {
		code := httpHead + "Content-Type: text/x-" + name + "\n\n{ <b> 가\n둘째\n"
		h := render(t, "```http\n"+code+"```\n\n```http\n"+httpHead+"```\n").HTML
		if got := codeText(t, h); got != code {
			t.Errorf("%s: %q, 바란 것 %q", name, got, code)
		}
		first, next, _ := strings.Cut(h, "</code>")
		if strings.Contains(first, `class="hl-`) || !strings.Contains(next, `class="hl-`) {
			t.Errorf("%s: 첫 블록만 색이 없어야 한다:\n%s", name, h)
		}
	}
}
