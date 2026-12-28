// rsdata 는 Rust 판(crates/)이 쓰는 표·규칙과 견줄 결과를 Go 판에서 뽑아 적는다. 손으로 고치지 않는 파일만 적는다.
//
//	go run ./porting/rsdata xml <적을 파일>    # encoding/xml 의 HTMLEntity 와 이름 글자 범위
//	go run ./porting/rsdata chroma <적을 파일> # chroma 의 렉서 규칙
//	go run ./porting/rsdata mdoc <적을 파일>   # 유니코드 범주와 ; 없는 엔티티 이름
//	go run ./porting/rsdata lex-inputs <porting/samples> <적을 파일>       # 토큰을 견줄 글을 모은다
//	go run ./porting/rsdata lex <글 파일> <적을 파일> [k/n]                 # 렉서마다 글마다 토큰의 지문
//	go run ./porting/rsdata lex-own <글 파일> <적을 파일>                   # 글마다 제 렉서로 나눈 토큰의 지문
//	go run ./porting/rsdata lex-names <글 파일> <적을 파일>                 # 이름·파일 이름·내용으로 찾은 렉서와 HTML 의 지문
//	go run ./porting/rsdata lex-one<글 파일> <렉서> <글 번호>              # 토큰을 모두 화면에
package main

import (
	"encoding/json"
	"encoding/xml"
	"fmt"
	"os"
	"sort"
	"strconv"
	"strings"
)

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "rsdata:", err)
		os.Exit(1)
	}
}

func run(args []string) error {
	cmd := ""
	if len(args) > 0 {
		cmd, args = args[0], args[1:]
	}
	arg := func(i int) string {
		if i < len(args) {
			return args[i]
		}
		return ""
	}
	if arg(0) == "" {
		return fmt.Errorf("쓰는 법: rsdata xml|chroma|mdoc|lex-inputs|lex|lex-own|lex-names|lex-one …(porting/rsdata/main.go 의 머리 글)")
	}
	write := func(path, s string) error { return os.WriteFile(path, []byte(s), 0o644) }
	switch cmd {
	case "xml":
		return write(arg(0), xmlTables())
	case "chroma":
		return write(arg(0), chromaRules())
	case "mdoc":
		return write(arg(0), mdocTables())
	case "lex-inputs":
		inputs, err := lexInputs(arg(0))
		if err != nil {
			return err
		}
		var b strings.Builder
		enc := json.NewEncoder(&b)
		enc.SetEscapeHTML(false)
		for _, in := range inputs {
			if err := enc.Encode(in); err != nil {
				return err
			}
		}
		return write(arg(1), b.String())
	case "lex", "lex-own", "lex-names", "lex-one":
		inputs, err := readInputs(arg(0))
		if err != nil {
			return err
		}
		s := ""
		switch cmd {
		case "lex":
			s, err = lexHashes(inputs, arg(2))
		case "lex-own":
			s = lexOwn(inputs)
		case "lex-names":
			s, err = lexNames(inputs)
		}
		if err != nil {
			return err
		}
		if cmd != "lex-one" {
			return write(arg(1), s)
		}
		i, err := strconv.Atoi(arg(2))
		if err != nil {
			return err
		}
		fmt.Println(lexOne(inputs, arg(1), i))
		return nil
	}
	return fmt.Errorf("모르는 명령 %q", cmd)
}

// xmlTables 는 encoding/xml 의 표를 Rust 소스로 적는다. 이름 글자의 표는 밖에 보이지 않아, 글자마다 디코더에 넣어 받는지 본다.
func xmlTables() string {
	var b strings.Builder
	b.WriteString("//! Go `encoding/xml` 의 표 — `go run ./porting/rsdata xml` 이 만든다. 손으로 고치지 않는다.\n\n")
	b.WriteString("/// `xml.HTMLEntity`. 이름 차례다.\n#[rustfmt::skip]\npub(crate) const HTML_ENTITY: &[(&str, char)] = &[\n")
	names := make([]string, 0, len(xml.HTMLEntity))
	for n := range xml.HTMLEntity {
		names = append(names, n)
	}
	sort.Strings(names)
	for i, n := range names {
		r := []rune(xml.HTMLEntity[n])
		if len(r) != 1 {
			panic("글자 하나가 아닌 엔티티 " + n)
		}
		item(&b, i, len(names), 4, fmt.Sprintf(`("%s", '\u{%x}')`, n, r[0]))
	}
	b.WriteString("];\n")
	writeRanges(&b, "NAME_FIRST", "이름의 첫 글자가 될 수 있는 범위(양 끝 포함).", func(r rune) bool { return accepts("<" + string(r) + "/>") })
	writeRanges(&b, "NAME_REST", "이름의 둘째부터 올 수 있는 범위(양 끝 포함).", func(r rune) bool { return accepts("<a" + string(r) + "/>") })
	return b.String()
}

func accepts(s string) bool {
	_, err := xml.NewDecoder(strings.NewReader(s)).Token()
	return err == nil
}

func writeRanges(b *strings.Builder, name, doc string, ok func(rune) bool) {
	var list [][2]rune
	for r := rune(0x80); r <= 0x10FFFF; r++ {
		if r >= 0xD800 && r <= 0xDFFF || !ok(r) {
			continue
		}
		if n := len(list); n > 0 && list[n-1][1] == r-1 {
			list[n-1][1] = r
		} else {
			list = append(list, [2]rune{r, r})
		}
	}
	fmt.Fprintf(b, "\n/// %s ASCII 는 넣지 않았다.\n#[rustfmt::skip]\npub(crate) const %s: &[(char, char)] = &[\n", doc, name)
	for i, p := range list {
		item(b, i, len(list), 6, fmt.Sprintf(`('\u{%x}', '\u{%x}')`, p[0], p[1]))
	}
	b.WriteString("];\n")
}

// item 은 목록의 한 칸을 한 줄에 per 개씩 적는다.
func item(b *strings.Builder, i, n, per int, s string) {
	if i%per == 0 {
		b.WriteString("    ")
	}
	b.WriteString(s + ",")
	if i%per == per-1 || i == n-1 {
		b.WriteString("\n")
	} else {
		b.WriteString(" ")
	}
}
