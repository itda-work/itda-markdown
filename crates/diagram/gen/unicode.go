//go:build ignore

// gen 은 Go 의 unicode 꾸러미 표를 Rust 표(src/unicode/tables.rs)로 적는다.
//
//	go run crates/diagram/gen/unicode.go
//
// Go 판과 같은 판정을 하려고 옮긴다 — Rust 표준 라이브러리에는 일반 범주(L·N·Cf)와 문자 체계 표가 없다.
package main

import (
	"fmt"
	"os"
	"strings"
	"unicode"
)

func main() {
	var b strings.Builder
	fmt.Fprintf(&b, "//! 만든 파일 — 고치지 않는다. Go unicode 꾸러미(Unicode %s)에서 gen/unicode.go 가 적었다.\n\n", unicode.Version)
	fmt.Fprintf(&b, "/// 표의 유니코드 판.\npub const VERSION: &str = %q;\n", unicode.Version)
	for _, t := range []struct {
		name, doc string
		tab       []*unicode.RangeTable
	}{
		{"LETTER", "범주 L", []*unicode.RangeTable{unicode.L}},
		{"NUMBER", "범주 N", []*unicode.RangeTable{unicode.N}},
		{"DIGIT", "범주 Nd", []*unicode.RangeTable{unicode.Nd}},
		{"FORMAT", "범주 Cf", []*unicode.RangeTable{unicode.Cf}},
		{"WIDE_SCRIPTS", "문자 체계 Hangul·Han·Hiragana·Katakana",
			[]*unicode.RangeTable{unicode.Hangul, unicode.Han, unicode.Hiragana, unicode.Katakana}},
	} {
		var rows []string
		for r := rune(0); r <= unicode.MaxRune; r++ {
			if !unicode.In(r, t.tab...) {
				continue
			}
			e := r
			for e < unicode.MaxRune && unicode.In(e+1, t.tab...) {
				e++
			}
			rows = append(rows, fmt.Sprintf("    (0x%04X, 0x%04X),\n", r, e))
			r = e
		}
		fmt.Fprintf(&b, "\n/// %s.\n#[rustfmt::skip]\npub static %s: [(u32, u32); %d] = [\n%s];\n", t.doc, t.name, len(rows), strings.Join(rows, ""))
	}
	if err := os.WriteFile("crates/diagram/src/unicode/tables.rs", []byte(b.String()), 0o644); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
