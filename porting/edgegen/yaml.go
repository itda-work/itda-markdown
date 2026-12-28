package main

import (
	"encoding/json"
	"fmt"
	"math/rand"
	"strings"

	"github.com/itda-work/itda-markdown/diagram"
)

const fmFn = "diagram.ParseFrontmatter"

// addYAML 은 frontmatter YAML 의 갈래를 겨눈 표본이다. 옮긴 읽개의 오류 문구가 저마다 나오는지는 Rust 시험이 센다
// (crates/diagram/tests/samples.rs 의 yaml_messages).
func addYAML(s *set) {
	add := func(from, src string) {
		f, err := diagram.ParseFrontmatter(src)
		s.add(fmFn, from, []any{src}, []any{f, err})
	}
	for _, src := range yamlErrors {
		add("yaml-error", src)
	}
	for _, v := range yamlValues {
		add("yaml-value", "title: "+v+"\n")
		add("yaml-value", "title: "+v+"\nx: 1\n")
	}
	// 이스케이프마다 하나씩 — 값은 title 의 Raw 로 드러난다
	for c := rune(0x21); c < 0x7f; c++ {
		add("yaml-escape", fmt.Sprintf("title: \"a\\%cb\"\n", c))
	}
	for _, e := range []string{`\x41`, `\x4`, `\xzz`, `\x80`, `\u00e9`, `\u12`, `\uD7FF`, `\uD800`, `\uDFFF`, `\uE000`, `\uFFFE`, `\U0001F600`,
		`\U0010FFFF`, `\U00110000`, `\UFFFFFFFF`, `\U1F600`} {
		add("yaml-escape", "title: \"a"+e+"b\"\n")
	}
	// 블록 스칼라 — 꼴 × 다듬기 × 들여쓰기 × 몸
	for _, style := range []string{"|", ">"} {
		for _, head := range []string{"", "+", "-", "1", "2", "2+", "+2", "-1", "9", "0", "10", "++", " # 주석", "#x", "x"} {
			for _, body := range []string{"  a\n", "  a\n\n\n", "  a\n  b\n\n  c\n", "\n\n  a\n   b\n  c\n", "  a\n\tb\n", "", "\n", "  a", "   a\n  b\n", "\ta\n"} {
				add("yaml-block", "title: "+style+head+"\n"+body+"x: 1\n")
				if body == "" || body[len(body)-1] != '\n' {
					add("yaml-block", "title: "+style+head+"\n"+body)
				}
			}
		}
	}
	addBuffer(s)
	addDepth(s)
	rng := rand.New(rand.NewSource(121))
	for range 3000 {
		add("yaml-random", randomYAML(rng))
	}
}

// yamlErrors 는 오류 문구마다의 입력과 그 이웃이다.
var yamlErrors = []string{
	// 읽개
	"title: a\x01b\n", "a\x00b", "title: \x7f\n", "\ufeff\ufefftitle: a\n", "title: \ufffe\n",
	// 훑개 — 글자·키·자리
	"title: @a\n", "title: `a\n", "title: %a\n", "@", "\ttitle: a\n", "title:\ta\n",
	"title\nx: 1\n", "a: 1\ntitle\n", "a: 1\ntitle\nb: 2\n", "title: 1\n\"a\nb\": 2\n",
	"title: - a\n", "- a: 1\n b: - c\n", "a: b: c\n", "title: x: y\n", "a: ? b\n", "title: 'a' ? b\n", "\"a\" ? b", "a: 'b': c\n",
	"title: &\n", "title: &a!b c\n", "title: *\n", "title: *a%\n", "title: *없음\n", "title: *none\n", "x: &a 1\ntitle: *b\n",
	// 지시자
	"%\n---\na: 1\n", "%YAML-x 1.1\n---\n", "%YAML! 1.1\n---\n", "%YAML 1\n---\n", "%YAML 1-1\n---\n", "%YAML x\n---\n", "%YAML 1.\n---\n",
	"%YAML 111.1\n---\n", "%YAML 1.111\n---\n", "%YAML 1.1 x\n---\n", "%YAML 1.1 # 주석\n---\ntitle: a\n", "%YAML 1.1x\n---\n",
	"%YAML 1.1\n%YAML 1.1\n---\n", "%YAML 1.2\n---\ntitle: a\n", "%YAML 2.0\n---\n", "%YAML 1.3\n---\n", "%YAML 1.1\ntitle: a\n", "%YAML 1.1\n",
	"%TAG x\n---\n", "%TAG !a\n---\n", "%TAG !a!\n---\n", "%TAG !a!x y\n---\n", "%TAG !a! \n---\n", "%TAG !a! tag:x^\n---\n",
	"%TAG !a! tag:x\n%TAG !a! tag:y\n---\n", "%TAG !a! tag:yaml.org,2002:\n---\ntitle: !a!null x\n", "%TAG ! tag:yaml.org,2002:\n---\ntitle: !null x\n",
	"%TAG !! tag:x,\n---\ntitle: !!null x\n", "%FOO a\n---\n", "%foo\n",
	// 태그
	"title: !<a b\n", "title: !<> a\n", "title: !<tag:yaml.org,2002:null> a\n", "title: !<!!null> a\n", "title: !a!b c\n", "title: !!null a\n",
	"title: !!str\n", "title: !!str ~\n", "title: !!str null\n", "title: ! ~\n", "title: ! a\n", "title: !a^ b\n", "title: !a{ b\n", "title: !!\n", "title: !a!\n",
	"title: !%41 b\n", "title: !%4 b\n", "title: !%zz b\n", "title: !%80 b\n", "title: !%ff b\n", "title: !%c3%a9 b\n", "title: !%c3%41 b\n", "title: !%c3b c\n",
	"title: !%ea%b0%80 b\n", "title: !%f0%9f%98%80 b\n",
	// 따옴표
	"title: 'a\n---\nb'\n", "title: \"a\n...\nb\"\n", "title: 'a\n", "title: \"a", "title: \"a\\", "title: 'a''", "title: \"a\\q\"\n",
	"title: 'a'b\n", "title: \"a\" b\n",
	// 탭
	"title: a\n\tb: c\n", "title: a\n  b\n\tc\n", "title:\n  a\n \tb\n", "a:\n  b: c\n\td: e\n", "title: |\n\ta\n", "title: >\n \ta\n", "- a\n-\tb\n",
	// 파서 — 묶음
	"title: a\n- b\n", "title: a\n  - b\n", "- a\nb: c\n", "- a\nb\n", "- a\n b: c\n", "a:\n  - b\n  c: d\n", "a:\n  - b\n  c\n", "a:\n  b: c\n d: e\n", "a:\n    b: c\n  d: e\n",
	"title: [a\n", "title: [a b: c: d]\n", "title: [a, b\n", "title: [a}\n", "title: [a]]\n", "title: [,a]\n", "title: [a,,b]\n", "title: [a \"b\"]\n", "title: [? a : b, c]\n", "title: [a: b]\n", "title: [: b]\n",
	"title: {a\n", "title: {a: b\n", "title: {a: b c: d}\n", "title: {a ]\n", "title: {a: b]\n", "title: {,}\n", "title: {a: b, ? c : d, e}\n", "title: {a \"b\"}\n", "title: {: b}\n",
	"title: }\n", "title: ]\n", "title: ,\n", ", a\n", "}\n", "{a: b}: c\n", "[a]: b\ntitle: c\n",
	"title: &a &b c\n", "title: !!str !!str c\n", "title: &a *a\n", "title: &a\n", "title: !!str &a b\n", "title: &a !!null b\n", "&a title: b\n", "&a\ntitle: b\n",
	"title: !!str\n- a\n", "title: &a\n  - b\n  c\n", "title: &a ]\n", "title: !!str ]\n",
	// 문서
	"a: 1\n---\nb: 2\n", "a: 1\n...\nb: 2\n", "a: 1\n... x\n", "a: 1\n...\n%YAML 1.1\n", "---\ntitle: a\n", "--- title: a\n", "--- |\n a\n", "--- 'a'\nb: c\n", "a\n---\n%b\n",
	"... \n", "---\n---\n", "---\n", "", "\n", "# 주석", "   \n# 주석\n", "a: 1\n--- b: [\n", "[a]\nb\n", "{a: b}\nc: d\n", "'a'\nb: c\n", "a: b\n]\n", "a: b\n}\n",
	// 뿌리와 title 의 종류
	"a\n", "- a\n", "[a, b]\n", "~\n", "title: [a]\n", "title: {a: b}\n", "title:\n  a: b\n", "title:\n- a\n", "? title\n: a\n", "? title\n", "? [title]\n: a\n", "title: a\ntitle: b\n",
	"x: 1\n\n# c\ntitle: a\ny:\n  z: 1\n1: 2\n~: 3\n", "\"title\": a\n", "'title': a\n", "!!str title: a\n", "title : a\n", "title:a\n", "title:\n\n  a\n  b\n\n  c\n",
	// 별칭
	"x: &a 글\ntitle: *a\n", "x: &a ~\ntitle: *a\n", "x: &a [1]\ntitle: *a\n", "x: &a 1\ny: &a 2\ntitle: *a\n", "x: &a 1\n*a : 2\ntitle: b\n", "x: &title 1\n*title : 2\n", "title: &a b\nx: *a\n",
	"x: [&a 가, *a]\ntitle: *a\n", "x: &a\ntitle: *a\n", "x: &a |+\n  b\n\ntitle: *a\n",
	// 줄 끝
	"title: a\r\nx: 1\r\n", "title: a\rx: 1\r", "title: a\u0085x: 1\u0085", "title: a\u2028x: 1\u2029", "title: 'a\r\n\r\n  b'\n", "title: \"a\u2028b\"\n", "title: |\n  a\u0085  b\u2028  c\u2029",
}

// yamlValues 는 title 자리에 놓는 값이다.
var yamlValues = []string{
	"", "~", "null", "Null", "NULL", "nUll", "nulL", "NuLL", "null x", "'null'", "\"~\"", "''", "\"\"", "~~", "|", ">",
	"true", "yes", "1", "0x1F", "1e3", ".inf", ".nan", "2001-01-01", "1:2:3", "<<", "=", "-", "- ", "-a", "?", "?a", ":", ":a", "a:b", "a :b", "a#b", "a #b", "a # b", "#b",
	"가나다", "😀", "a b  c", " a ", "a\n  b", "a\n\n  b", "a\n\n\n  b", "'a\n  b'", "'a\n\n  b'", "'a  \n  b'", "'a''b'", "''''", "\"a\n  b\"", "\"a\n\n  b\"", "\"a\\\n  b\"", "\"a \\\n  \\ b\"", "\"a\\n\n b\"",
	"a<br>b", "<BR/>a", "#35;1", "#quot;x#quot;", "a\tb", "'a\tb'", "a\u00a0b", "a\ufeffb", "a\\nb", "a'b", "a\"b", "a, b", "a [b]", "a]b", "a}", "a{", "a!b", "a&b", "a*b", "a%b", "a@b",
	"\"" + strings.Repeat("a", 200) + "\"", strings.Repeat("a", 201), strings.Repeat("가", 200), strings.Repeat("가", 201), strings.Repeat("가 ", 101),
}

// repeated 는 되풀이한 조각을 `$repeat` 로 적은 frontmatter 표본을 더한다.
func repeated(s *set, from string, parts ...any) {
	var src strings.Builder
	b := []byte(`{"$repeat":[`)
	for i := 0; i < len(parts); i += 2 {
		t, n := parts[i].(string), parts[i+1].(int)
		src.WriteString(strings.Repeat(t, n))
		if i > 0 {
			b = append(b, ',')
		}
		q, err := json.Marshal(t)
		if err != nil {
			s.errs = append(s.errs, err)
		}
		b = fmt.Appendf(b, "[%s,%d]", q, n)
	}
	f, err := diagram.ParseFrontmatter(src.String())
	s.add(fmFn, from, []any{json.RawMessage(append(b, `]}`...))}, []any{f, err})
}

// addBuffer 는 읽기 버퍼(원문 512바이트씩, 글자 1536바이트)의 끝에 여러 바이트 글자·줄 끝·따옴표가 걸치게 한다.
func addBuffer(s *set) {
	tails := []string{"가나😀: b\ntitle: 가\n", "\r\ntitle: 가😀\r\n", "\u2028title: \"가\\u00e9\"\n", " \ntitle: |+\n  가\n\n", "\ntitle: 'a''b'\nx: [\n"}
	for _, edge := range []int{512, 1024, 1536, 3072} {
		for d := -4; d <= 1; d++ {
			for _, t := range tails {
				repeated(s, "yaml-buffer", "#", edge+d, t, 1)
			}
		}
	}
	for _, unit := range []string{"가", "😀", "\u0085", "\u2028", "\ufeff", "é", " ", "\n", "\r\n"} {
		for _, n := range []int{170, 171, 384, 511, 512, 513, 768, 1023, 1024, 1025, 1536, 2048} {
			repeated(s, "yaml-buffer", "x: \"a", 1, unit, n, "b\"\ntitle: 끝\n", 1)
			repeated(s, "yaml-buffer", "x: a", 1, unit, n, "\ntitle: 끝\n", 1)
		}
	}
	// 단순 키는 1024글자까지다
	for _, n := range []int{1022, 1023, 1024, 1025, 1026} {
		repeated(s, "yaml-key", "k", n, ": 1\ntitle: a\n", 1)
		repeated(s, "yaml-key", "title: a\n\"", 1, "k", n, "\": 1\n", 1)
		repeated(s, "yaml-key", "title: {", 1, "k", n, ": 1}\n", 1)
		repeated(s, "yaml-key", "? ", 1, "k", n, "\n: 1\ntitle: a\n", 1)
	}
}

// addDepth 는 겹침의 상한(10,000)이다.
func addDepth(s *set) {
	for _, n := range []int{100, 9999, 10000, 10001} {
		repeated(s, "yaml-depth", "x: ", 1, "[", n, "]", n, "\ntitle: a\n", 1)
		repeated(s, "yaml-depth", "x: ", 1, "{a: ", n, "}", n, "\ntitle: a\n", 1)
		repeated(s, "yaml-depth", "- ", n, "a\n", 1)
		repeated(s, "yaml-depth", "? ", n, "a\n", 1)
	}
}

var (
	randKeys = []string{"title", "title", "title", "title", "a", "b", "config", "\"title\"", "'title'", "? title", "? a", "*t", "&t title", "!!str title",
		"<<", "~", "", "1", "t i", "제목", " title", "[a]", "{a: b}", "-", "|", ">", "&a", "*a", "&title a", "*title"}
	randSeps  = []string{": ", ": ", ": ", ": ", ":", " : ", ":\t", ":  ", ":\n  ", ":\n", ": \n "}
	randLines = []string{"# c", " # c", "#", "", " ", "\t", "---", "--- ", "--- x", "--- # c", "--- |", "--- !!map", "--- &a", "...", "... x", "%YAML 1.1", "%TAG !e! tag:yaml.org,2002:",
		"- a", "- b: c", "-", "- - a", "? a", ": b", "? a\n: b", "?", ":", "a", "a:", "a: b: c", "[a]", "{a: b}", "'q': r", "\"q\":r", "*a : b", "&x a: &y b",
		"a:\n  b: c\n  d: e", "a:\n- b\n- c", "a:\n  - b\n - c", "a:\n b\nc: d", "  a: b", "\ta: b", "a: \tb", "a: |\n b\nc: d", "a: >\n b\n\n c", "a: 'x\n  y'\nb: c",
		"a: [\n b,\n c\n]", "a: [b\n]", "a: {\n b: c\n}", "a: [b, c", "a: b]", "a: }", "a: *nope"}
	randBreaks  = []string{"\n", "\n", "\n", "\n", "\n", "\r\n", "\r", "\u0085", "\u2028", "\n\n", "\n \n", "\n\t\n"}
	randIndents = []string{"", "", "", "", " ", "  ", "\t"}
	randEdits   = []string{"\t", " ", ":", "#", "-", "'", "\"", "[", "]", "{", "}", ",", "&", "*", "!", "|", ">", "%", "@", "\\", "\n", "\r"}
)

// randomYAML 은 조각을 이은 frontmatter 다.
func randomYAML(rng *rand.Rand) string {
	pick := func(l []string) string { return l[rng.Intn(len(l))] }
	value := func() string {
		if rng.Intn(3) == 0 {
			_, v, ok := strings.Cut(pick(yamlErrors), ": ")
			if ok {
				return strings.TrimRight(v, "\n")
			}
		}
		for {
			if v := pick(yamlValues); len(v) < 100 {
				return v
			}
		}
	}
	var b strings.Builder
	for range 1 + rng.Intn(5) {
		switch n := rng.Intn(20); {
		case n < 12:
			b.WriteString(pick(randIndents) + pick(randKeys) + pick(randSeps) + value())
		case n < 18:
			b.WriteString(pick(randLines))
		default:
			b.WriteString(pick(randIndents) + value())
		}
		b.WriteString(pick(randBreaks))
	}
	src := []rune(b.String())
	if rng.Intn(10) == 0 {
		src[rng.Intn(len(src))] = []rune(pick(randEdits))[0]
	}
	return string(src)
}
