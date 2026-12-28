// rsdata 는 Rust 판(crates/)이 쓰는 표·규칙과 견줄 결과를 Go 판에서 뽑아 적는다. 손으로 고치지 않는 파일만 적는다.
//
//	go run ./porting/rsdata xml <적을 파일>    # encoding/xml 의 HTMLEntity 와 이름 글자 범위
package main

import (
	"encoding/xml"
	"fmt"
	"os"
	"sort"
	"strings"
)

func main() {
	if len(os.Args) != 3 {
		fmt.Fprintln(os.Stderr, "쓰는 법: rsdata xml <적을 파일>")
		os.Exit(2)
	}
	var err error
	switch os.Args[1] {
	case "xml":
		err = os.WriteFile(os.Args[2], []byte(xmlTables()), 0o644)
	default:
		err = fmt.Errorf("모르는 명령 %q", os.Args[1])
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, "rsdata:", err)
		os.Exit(1)
	}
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
