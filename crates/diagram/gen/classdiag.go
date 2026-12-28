//go:build ignore

// gen 은 Go 판의 클래스 이름 글자표(diagram/classdiag/unicode.go 의 unicodeText)를 Rust 표로 적는다.
//
//	go run crates/diagram/gen/classdiag.go
package main

import (
	"fmt"
	"os"
	"regexp"
	"strings"
)

func main() {
	src, err := os.ReadFile("diagram/classdiag/unicode.go")
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	rows := regexp.MustCompile(`\{(0x[0-9A-F]+), (0x[0-9A-F]+)\}`).FindAllStringSubmatch(string(src), -1)
	var b strings.Builder
	b.WriteString("//! 만든 파일 — 고치지 않는다. diagram/classdiag/unicode.go 에서 gen/classdiag.go 가 적었다.\n\n")
	b.WriteString("/// 원본 lexer 의 UNICODE_TEXT 규칙이 받는 BMP 구간.\n#[rustfmt::skip]\n")
	fmt.Fprintf(&b, "pub(super) static UNICODE_TEXT: [(u32, u32); %d] = [\n", len(rows))
	for _, r := range rows {
		fmt.Fprintf(&b, "    (%s, %s),\n", r[1], r[2])
	}
	b.WriteString("];\n")
	to := "crates/diagram/src/classdiag/names.rs"
	if len(os.Args) > 1 {
		to = os.Args[1] // 저장소의 표와 견줄 때(porting/edgegen 의 TestTables)
	}
	if err := os.WriteFile(to, []byte(b.String()), 0o644); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
