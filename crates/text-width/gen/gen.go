//go:build ignore

// gen 은 go.mod 가 고른 go-runewidth·uax29 의 표를 Rust 표(src/tables.rs)로 적는다.
//
//	go run crates/text-width/gen/gen.go
//
// 두 모듈의 표는 내보내지 않은 이름이라, 표 파일을 임시 폴더의 main 꾸러미로 베껴 그 안에서 읽는다.
package main

import (
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
)

const dump = `package main

import (
	"fmt"
	"strings"
	"unicode/utf8"
)

type interval struct{ first, last rune }
type table []interval

func ranges(name string, f func(rune) uint32, typ string) {
	var b strings.Builder
	n := 0
	for r := rune(0); r <= utf8.MaxRune; {
		v, e := f(r), r
		for e < utf8.MaxRune && f(e+1) == v {
			e++
		}
		if v != 0 {
			if typ == "" {
				fmt.Fprintf(&b, "    (0x%04X, 0x%04X),\n", r, e)
			} else {
				fmt.Fprintf(&b, "    (0x%04X, 0x%04X, 0x%X),\n", r, e, v)
			}
			n++
		}
		r = e + 1
	}
	fmt.Printf("\n#[rustfmt::skip]\npub static %s: [(u32, u32%s); %d] = [\n%s];\n", name, typ, n, b.String())
}

func in(t table) func(rune) uint32 {
	return func(r rune) uint32 {
		for _, x := range t {
			if x.first <= r && r <= x.last {
				return 1
			}
		}
		return 0
	}
}

func main() {
	fmt.Println("//! 만든 파일 — 고치지 않는다. 출처와 만드는 법은 gen/gen.go.")
	fmt.Println()
	for i, n := range []string{"CR", "CONTROL", "EXTEND", "EXTENDED_PICTOGRAPHIC", "INCB_CONSONANT", "INCB_EXTEND", "INCB_LINKER",
		"L", "LF", "LV", "LVT", "PREPEND", "REGIONAL_INDICATOR", "SPACING_MARK", "T", "V", "ZWJ"} {
		fmt.Printf("pub const %s: u32 = 1 << %d;\n", n, i)
	}
	ranges("COMBINING", in(combining), "")
	ranges("DOUBLEWIDTH", in(doublewidth), "")
	ranges("NARROW", in(narrow), "")
	ranges("GRAPHEME", func(r rune) uint32 {
		if 0xd800 <= r && r <= 0xdfff {
			return 0
		}
		v, _ := lookup(string(r))
		return uint32(v)
	}, ", u32")
}
`

func must(err error) {
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func dir(mod string) string {
	out, err := exec.Command("go", "list", "-m", "-f", "{{.Dir}}", mod).Output()
	must(err)
	return strings.TrimSpace(string(out))
}

func main() {
	tmp, err := os.MkdirTemp("", "text-width")
	must(err)
	defer os.RemoveAll(tmp)
	for src, pkg := range map[string]string{
		filepath.Join(dir("github.com/mattn/go-runewidth"), "runewidth_table.go"):      "package runewidth",
		filepath.Join(dir("github.com/clipperhouse/uax29/v2"), "graphemes", "trie.go"): "package graphemes",
	} {
		b, err := os.ReadFile(src)
		must(err)
		must(os.WriteFile(filepath.Join(tmp, filepath.Base(src)), []byte(strings.Replace(string(b), pkg, "package main", 1)), 0o600))
	}
	must(os.WriteFile(filepath.Join(tmp, "main.go"), []byte(dump), 0o600))
	must(os.WriteFile(filepath.Join(tmp, "go.mod"), []byte("module dump\n\ngo 1.24\n"), 0o600))
	cmd := exec.Command("go", "run", ".")
	cmd.Dir, cmd.Stderr = tmp, os.Stderr
	out, err := cmd.Output()
	must(err)
	to := "crates/text-width/src/tables.rs"
	if len(os.Args) > 1 {
		to = os.Args[1] // 저장소의 표와 견줄 때(porting/edgegen 의 TestTables)
	}
	must(os.WriteFile(to, out, 0o644))
}
