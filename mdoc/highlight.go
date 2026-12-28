package mdoc

import (
	"slices"
	"strings"
	"unicode/utf8"

	"github.com/alecthomas/chroma/v2"
	"github.com/alecthomas/chroma/v2/lexers"
)

// 구문 강조 렉서(chroma)는 모두 이 파일의 highlightLexers 에서 찾고 highlightTokens 로 돌린다.

// highlightOff 는 색칠하지 않는 chroma 렉서의 이름이다 — chroma v2.23.1 에서 짧은 글로 끝나지 않거나 panic 한다.
// 이 언어의 코드 블록은 모르는 언어처럼 색 없이 그린다. 재현 글은 highlightguard_test.go 에 있다.
var highlightOff = []string{
	"Jungle",      // `a {` — 끝나지 않는다
	"JSONata",     // `/* a` — 끝나지 않는다
	"SquidConf",   // `::T` — 끝나지 않는다
	"Standard ML", // `exception` — 끝나지 않는다
	"Raku",        // `=begin pod` — panic. 전역 규칙을 고쳐 앞 블록이 뒤 블록의 색을 바꾸기도 한다
	"YANG",        // `/* a /* b */ */` — 규칙에 없는 상태로 가 panic
	"SourcePawn",  // `가 f() {` — 규칙에 없는 상태로 가 panic
	"PSL",         // `#WARN` — 규칙에 없는 상태로 가 panic
}

// highlightLexers 는 highlightOff 를 뺀 렉서 등록부다. chroma 의 전역 등록부(lexers.GlobalLexerRegistry)도 이것으로 바꾼다 —
// rst·HTTP 렉서는 안쪽 언어를 전역 등록부에서, markdown·org 렉서는 자기가 든 등록부에서 찾으므로 둘 다 바꿔야 안쪽 블록에서도 빠진다.
// 그래서 이 패키지를 들인 프로그램 전체에서 lexers.Get 등이 이 언어들을 모른다.
var highlightLexers = func() *chroma.LexerRegistry {
	reg := chroma.NewLexerRegistry()
	for _, lx := range lexers.GlobalLexerRegistry.Lexers {
		if !slices.Contains(highlightOff, lx.Config().Name) {
			if lx.Config().Name == "HTTP" {
				lx = httpBodyLexer{lx}
			}
			reg.Register(lx)
		} else {
			for _, name := range append([]string{lx.Config().Name}, lx.Config().Aliases...) {
				highlightOffNames[strings.ToLower(name)] = true
			}
		}
	}
	lexers.GlobalLexerRegistry = reg
	return reg
}()

// highlightOffNames 는 highlightOff 렉서의 이름·별칭(소문자)이다. 판서가 이 이름을 받으면 다른 언어로 추정하지 않는다(wbLexer).
var highlightOffNames = map[string]bool{}

// httpBodyLexer 는 chroma 의 HTTP 렉서를 감싸 본문을 잃지 않게 한다. chroma v2.23.1 의 HTTP 렉서(lexers/http.go)는
// Content-Type 의 렉서로 본문을 넘길 때 EOF 를 한 번 내고 그다음 부름부터 본문 토큰을 낸다 — 받는 쪽은 첫 EOF 에서 멈춘다.
// 그래서 첫 EOF 는 건너뛰고 한 번 더 부른다. 넘긴 본문이 없으면 다시 EOF 다.
type httpBodyLexer struct{ chroma.Lexer }

func (l httpBodyLexer) Tokenise(options *chroma.TokeniseOptions, text string) (chroma.Iterator, error) {
	next, err := l.Lexer.Tokenise(options, text)
	if err != nil {
		return nil, err
	}
	skipped := false
	return func() chroma.Token {
		t := next()
		if t == chroma.EOF && !skipped {
			skipped = true
			t = next()
		}
		return t
	}, nil
}

// highlightTokens 는 text 를 렉서 lx 로 나눈다. 토큰 글자를 이은 것이 text 와 다르거나(chroma 에는 글자를 빼거나 더하는 렉서가 있다)
// 렉서가 panic 하거나 제자리걸음을 하면 false 다 — 부르는 쪽은 색 없이 그린다.
//
// 봐주는 차이는 chroma 가 설정대로 하는 둘뿐이다(regexp.go Tokenise): CRLF·CR 을 LF 로 바꾸는 것(EnsureLF), 줄바꿈으로 끝나지 않는
// 글의 끝에 줄바꿈 하나를 더하는 것(EnsureNL).
//
// 제자리걸음은 시계가 아니라 나온 토큰으로 가린다: 글자 있는 토큰을 되풀이하면 원문과 어긋나고, 빈 토큰은 글자 수 + 1024 개보다 많이
// 잇달아 나오면 끊는다. 렉서가 토큰을 내지 않고 안에서 도는 것(PHP·Svelte 처럼 두 렉서를 겹친 렉서가 안쪽 렉서를 미리 끝까지 돌리는 것
// 포함)과 정규식이 오래 걸리는 것은 여기서 끊지 못한다.
func highlightTokens(lx chroma.Lexer, text string) (tokens []chroma.Token, ok bool) {
	defer func() {
		if recover() != nil {
			tokens, ok = nil, false
		}
	}()
	next, err := lx.Tokenise(nil, text)
	if err != nil {
		return nil, false
	}
	rest := strings.ReplaceAll(strings.ReplaceAll(text, "\r\n", "\n"), "\r", "\n") // 아직 토큰으로 나오지 않은 글자
	added := ""                                                                    // 렉서가 더해도 되는 끝 줄바꿈
	if !strings.HasSuffix(rest, "\n") {
		added = "\n"
		rest += added
	}
	maxEmpty, empty := utf8.RuneCountInString(text)+1024, 0
	for t := next(); t != chroma.EOF; t = next() {
		if t.Value == "" {
			empty++
		} else {
			empty = 0
		}
		var match bool
		if rest, match = strings.CutPrefix(rest, t.Value); !match || empty > maxEmpty {
			return nil, false
		}
		tokens = append(tokens, t)
	}
	if rest != "" && rest != added {
		return nil, false
	}
	return tokens, true
}
