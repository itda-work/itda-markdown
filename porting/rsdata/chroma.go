package main

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"sort"
	"strconv"
	"strings"
	"unsafe"

	"github.com/alecthomas/chroma/v2"
	"github.com/alecthomas/chroma/v2/lexers"
)

// chromaRules 는 chroma 의 렉서를 모두(XML 로 적힌 것과 Go 코드로 적힌 것) 한 글로 적는다. 렉서의 차례는 등록부의 차례다.
//
// 한 줄이 한 항목이고 칸은 탭으로 나눈다. 값 안의 탭·줄바꿈·CR 은 ␉·␊·␍ 로 적는다(원래 이 글자를 쓰는 값이 있으면 멈춘다).
//
//	T 이름 값 class           토큰 종류. class 가 StandardTypes 에 없으면 -
//	L 이름 깃발 우선순위 꼴    렉서. 깃발: i 대소문자 무시, s DotAll, n NotMultiline, e EnsureNL
//	A·F·G·M 값                별칭·파일 이름·둘째 파일 이름·MIME
//	Y 정규식 점수             내용으로 짐작하는 정규식. 앞에 `y` 줄이 있으면 처음 맞은 것의 점수만 쓴다
//	Z 이름                    짐작하는 함수가 Go 코드인 것
//	B 짝…                     raku 의 괄호: 여는 글자와 닫는 글자
//	W 바꿀 종류 낱말…       TypeRemappingLexer 가 NameVariable 에서 바꾸는 낱말
//	S 이름                    상태
//	R 정규식 내보내기 바꾸기  규칙
func chromaRules() string {
	var b strings.Builder
	b.WriteString("# chroma v2 의 렉서 규칙 — `go run ./porting/rsdata chroma` 가 만든다. 손으로 고치지 않는다. 형식은 porting/rsdata/chroma.go\n")
	for _, t := range chroma.TokenTypeValues() {
		cls, ok := chroma.StandardTypes[t]
		if !ok {
			cls = "-"
		}
		line(&b, "T", t.String(), strconv.Itoa(int(t)), cls)
	}
	for _, l := range lexers.GlobalLexerRegistry.Lexers {
		writeLexer(&b, l, "")
	}
	return b.String()
}

func field(v reflect.Value, name string) reflect.Value {
	f := v.Elem().FieldByName(name)
	return reflect.NewAt(f.Type(), unsafe.Pointer(f.UnsafeAddr())).Elem()
}

func clean(s string) string {
	if strings.ContainsAny(s, "␉␊␍") {
		panic(fmt.Sprintf("나눔 글자를 쓰는 값: %q", s))
	}
	return strings.NewReplacer("\t", "␉", "\n", "␊", "\r", "␍").Replace(s)
}

func line(b *strings.Builder, cells ...string) {
	for i, c := range cells {
		if i > 0 {
			b.WriteByte('\t')
		}
		b.WriteString(clean(c))
	}
	b.WriteByte('\n')
}

func writeLexer(b *strings.Builder, l chroma.Lexer, kind string) {
	v := reflect.ValueOf(l)
	switch t := v.Type().String(); t {
	case "*chroma.RegexLexer":
	case "*chroma.delegatingLexer":
		root := field(v, "root").Interface().(chroma.Lexer)
		if root != chroma.Lexer(lexers.HTML) {
			panic("HTML 이 아닌 바탕: " + root.Config().Name)
		}
		writeLexer(b, field(v, "language").Interface().(chroma.Lexer), "html")
		return
	case "*chroma.remappingLexer":
		writeLexer(b, field(v, "lexer").Interface().(chroma.Lexer), "remap")
		writeRemap(b, field(v, "mapper").Interface().(func(chroma.Token) []chroma.Token), l.Config().Name)
		return
	case "*lexers.httpBodyContentTyper":
		writeLexer(b, v.Elem().Field(0).Interface().(chroma.Lexer), "http")
		return
	default:
		panic("모르는 렉서 꼴 " + t)
	}
	r := l.(*chroma.RegexLexer)
	c := r.Config()
	flags := ""
	for _, f := range []struct {
		on bool
		s  string
	}{{c.CaseInsensitive, "i"}, {c.DotAll, "s"}, {c.NotMultiline, "n"}, {c.EnsureNL, "e"}} {
		if f.on {
			flags += f.s
		}
	}
	line(b, "L", c.Name, flags, strconv.FormatFloat(float64(c.Priority), 'g', -1, 32), kind)
	for _, g := range []struct {
		k  string
		vs []string
	}{{"A", c.Aliases}, {"F", c.Filenames}, {"G", c.AliasFilenames}, {"M", c.MimeTypes}} {
		for _, s := range g.vs {
			line(b, g.k, s)
		}
	}
	if c.Analyse != nil {
		if c.Analyse.First {
			line(b, "y")
		}
		for _, a := range c.Analyse.Regexes {
			line(b, "Y", a.Pattern, strconv.FormatFloat(float64(a.Score), 'g', -1, 32))
		}
	} else if !field(reflect.ValueOf(r), "analyser").IsNil() {
		// 위임하는 렉서의 것은 불리지 않는다(바탕의 것을 쓴다)
		line(b, "Z", c.Name)
	}
	if c.Name == "Raku" {
		line(b, append([]string{"B"}, rakuBrackets()...)...)
	}
	rules, err := r.Rules()
	if err != nil {
		panic(fmt.Sprintf("%s: %v", c.Name, err))
	}
	states := make([]string, 0, len(rules))
	for s := range rules {
		states = append(states, s)
	}
	sort.Strings(states)
	for _, s := range states {
		line(b, "S", s)
		for i, rule := range rules[s] {
			line(b, "R", stable(rule.Pattern), emitter(rule.Type, s, i), mutator(rule.Mutator, s, i))
		}
	}
}

// lexerSource 는 chroma 의 lexers/ 아래 소스를 읽는다.
func lexerSource(name string) *ast.File {
	remap, _ := runtime.FuncForPC(reflect.ValueOf(chroma.RemappingLexer).Pointer()).FileLine(0)
	f, err := parser.ParseFile(token.NewFileSet(), filepath.Join(filepath.Dir(remap), "lexers", name), nil, 0)
	if err != nil {
		panic(err)
	}
	return f
}

// rakuBrackets 는 raku.go 의 brackets 지도(여는 괄호와 닫는 괄호)를 글자 둘씩 적는다.
func rakuBrackets() []string {
	var out []string
	ast.Inspect(lexerSource("raku.go"), func(n ast.Node) bool {
		as, ok := n.(*ast.AssignStmt)
		if !ok || len(as.Lhs) != 1 {
			return true
		}
		if id, ok := as.Lhs[0].(*ast.Ident); !ok || id.Name != "brackets" {
			return true
		}
		for _, e := range as.Rhs[0].(*ast.CompositeLit).Elts {
			kv := e.(*ast.KeyValueExpr)
			pair := ""
			for _, x := range []ast.Expr{kv.Key, kv.Value} {
				s, err := strconv.Unquote(x.(*ast.BasicLit).Value)
				if err != nil {
					panic(err)
				}
				pair += s
			}
			out = append(out, pair)
		}
		return false
	})
	return out
}

// writeRemap 은 TypeRemappingLexer 의 표를 적는다. 표는 밖에 보이지 않아, 그 소스에 있는 글을 모두 넣어 바뀌는 것을 적는다.
func writeRemap(b *strings.Builder, mapper func(chroma.Token) []chroma.Token, lexer string) {
	src := map[string]string{"Common Lisp": "cl.go", "EmacsLisp": "emacs.go"}[lexer]
	if src == "" {
		panic("모르는 바꾸는 렉서 " + lexer)
	}
	f := lexerSource(src)
	words := map[chroma.TokenType][]string{}
	seen := map[string]bool{}
	ast.Inspect(f, func(n ast.Node) bool {
		if lit, ok := n.(*ast.BasicLit); ok && lit.Kind == token.STRING {
			w, err := strconv.Unquote(lit.Value)
			if err != nil {
				panic(err)
			}
			out := mapper(chroma.Token{Type: chroma.NameVariable, Value: w})
			if len(out) != 1 {
				panic("토큰 하나가 아니다")
			}
			if t := out[0].Type; t != chroma.NameVariable && !seen[w] {
				seen[w] = true
				words[t] = append(words[t], w)
			}
		}
		return true
	})
	var types []chroma.TokenType
	for t := range words {
		types = append(types, t)
	}
	slices.Sort(types)
	for _, t := range types {
		slices.Sort(words[t])
		line(b, append([]string{"W", t.String()}, words[t]...)...)
	}
}

// stable 은 raku 의 괄호 묶음처럼 지도를 도는 차례로 만들어져 부를 때마다 달라지는 글자 부류를 글자 차례로 고른다.
func stable(p string) string {
	const mark = '⁅' // 괄호 묶음에만 있는 글자
	for from := 0; ; {
		at := strings.IndexRune(p[from:], mark)
		if at < 0 {
			return p
		}
		at += from
		// 묶음의 시작: 앞의 `[` 가운데 뒤집은 빗금이 없는 가장 가까운 것
		start := at
		for start > 0 && !(p[start-1] == '[' && (start < 2 || p[start-2] != '\\')) {
			start--
		}
		end := at
		for p[end] != ']' || p[end-1] == '\\' {
			end++
		}
		var items []string
		for i := start; i < end; {
			n := 1
			if p[i] == '\\' {
				n = 2
			}
			r := []rune(p[i:end])
			w := len(string(r[:n]))
			items = append(items, p[i:i+w])
			i += w
		}
		slices.Sort(items)
		p = p[:start] + strings.Join(items, "") + p[end:]
		from = end
	}
}

// name 은 상태·렉서 이름을 적는다. 나눔 글자는 %16진수 두 자리로 바꾼다(`(?` 같은 이름의 상태가 있다).
func name(s string) string {
	var b strings.Builder
	for _, r := range s {
		if strings.ContainsRune("(){}[],; %", r) {
			fmt.Fprintf(&b, "%%%02x", r)
		} else {
			b.WriteRune(r)
		}
	}
	return b.String()
}

func names(v reflect.Value) string {
	var out []string
	for i := range v.Len() {
		out = append(out, name(v.Index(i).String()))
	}
	return strings.Join(out, ",")
}

func funcName(v reflect.Value, state string, i int) string {
	n := runtime.FuncForPC(v.Pointer()).Name()
	n = n[strings.LastIndexByte(n, '/')+1:]
	return fmt.Sprintf("!%s %s %d", n, name(state), i)
}

// emitter 는 내보내기를 적는다: - 없음, 종류 이름, (a,b) ByGroups, >이름 Using, @상태 UsingSelf,
// {이름 묶음;코드 묶음;a,b} UsingByGroup, !함수 상태 번호.
func emitter(e chroma.Emitter, state string, i int) string {
	if e == nil {
		return "-"
	}
	list := func(v reflect.Value) string {
		var out []string
		for k := range v.Len() {
			var sub chroma.Emitter
			if !v.Index(k).IsNil() {
				sub = v.Index(k).Interface().(chroma.Emitter)
			}
			out = append(out, emitter(sub, state, i))
		}
		return strings.Join(out, ",")
	}
	v := reflect.ValueOf(e)
	switch t := v.Type().String(); t {
	case "chroma.TokenType":
		return e.(chroma.TokenType).String()
	case "*chroma.byGroupsEmitter":
		return "(" + list(v.Elem().FieldByName("Emitters")) + ")"
	case "*chroma.usingEmitter":
		return ">" + name(v.Elem().FieldByName("Lexer").String())
	case "*chroma.usingSelfEmitter":
		return "@" + name(v.Elem().FieldByName("State").String())
	case "*chroma.usingByGroup":
		return fmt.Sprintf("{%d;%d;%s}", v.Elem().FieldByName("SublexerNameGroup").Int(),
			v.Elem().FieldByName("CodeGroup").Int(), list(v.Elem().FieldByName("Emitters")))
	case "chroma.EmitterFunc":
		return funcName(v, state, i)
	default:
		panic("모르는 내보내기 " + t)
	}
}

// mutator 는 바꾸기를 적는다: - 없음, <상태 Include, +a,b Push, ^n Pop, &a,b Combined, [m;m] Mutators, !함수 상태 번호.
func mutator(m chroma.Mutator, state string, i int) string {
	if m == nil {
		return "-"
	}
	v := reflect.ValueOf(m)
	switch t := v.Type().String(); t {
	case "*chroma.includeMutator":
		return "<" + name(v.Elem().FieldByName("State").String())
	case "*chroma.pushMutator":
		return "+" + names(v.Elem().FieldByName("States"))
	case "*chroma.popMutator":
		return "^" + strconv.FormatInt(v.Elem().FieldByName("Depth").Int(), 10)
	case "*chroma.combinedMutator":
		return "&" + names(v.Elem().FieldByName("States"))
	case "*chroma.multiMutator":
		var out []string
		ms := v.Elem().FieldByName("Mutators")
		for k := range ms.Len() {
			out = append(out, mutator(ms.Index(k).Interface().(chroma.Mutator), state, i))
		}
		return "[" + strings.Join(out, ";") + "]"
	case "chroma.MutatorFunc":
		return funcName(v, state, i)
	default:
		panic("모르는 바꾸기 " + t)
	}
}
