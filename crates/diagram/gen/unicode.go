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
	"strconv"
	"strings"
	"unicode"
)

func main() {
	var b strings.Builder
	fmt.Fprintf(&b, "//! 만든 파일 — 고치지 않는다. Go unicode 꾸러미(Unicode %s)에서 gen/unicode.go 가 적었다.\n\n", unicode.Version)
	fmt.Fprintf(&b, "/// 표의 유니코드 판.\npub const VERSION: &str = %q;\n", unicode.Version)
	in := func(tab ...*unicode.RangeTable) func(rune) bool {
		return func(r rune) bool { return unicode.In(r, tab...) }
	}
	for _, t := range []struct {
		name, doc string
		in        func(rune) bool
	}{
		{"LETTER", "범주 L", in(unicode.L)},
		{"NUMBER", "범주 N", in(unicode.N)},
		{"DIGIT", "범주 Nd", in(unicode.Nd)},
		{"FORMAT", "범주 Cf", in(unicode.Cf)},
		{"WIDE_SCRIPTS", "문자 체계 Hangul·Han·Hiragana·Katakana", in(unicode.Hangul, unicode.Han, unicode.Hiragana, unicode.Katakana)},
		{"PRINT", "`strconv.IsPrint` 가 참인 글자", strconv.IsPrint},
	} {
		var rows []string
		for r := rune(0); r <= unicode.MaxRune; r++ {
			if !t.in(r) {
				continue
			}
			e := r
			for e < unicode.MaxRune && t.in(e+1) {
				e++
			}
			rows = append(rows, fmt.Sprintf("    (0x%04X, 0x%04X),\n", r, e))
			r = e
		}
		fmt.Fprintf(&b, "\n/// %s.\n#[rustfmt::skip]\npub static %s: [(u32, u32); %d] = [\n%s];\n", t.doc, t.name, len(rows), strings.Join(rows, ""))
	}
	to := "crates/diagram/src/unicode/tables.rs"
	if len(os.Args) > 1 {
		to = os.Args[1] // 저장소의 표와 견줄 때(porting/edgegen 의 TestTables)
	}
	if err := os.WriteFile(to, []byte(b.String()), 0o644); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
