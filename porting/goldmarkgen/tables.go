package main

import (
	"bytes"
	"cmp"
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"os/exec"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/yuin/goldmark/util"
)

const tablesPath = "crates/goldmark/src/util/tables.rs"

// tables 는 goldmark/util 의 글자 표·엔티티·대소문자 접기와 Go unicode 의 문장부호·기호·공백 범위를 Rust 표로 적는다.
func tables() ([]byte, error) {
	out, err := exec.Command("go", "list", "-m", "-f", "{{.Dir}}", "github.com/yuin/goldmark").Output()
	if err != nil {
		return nil, err
	}
	dir := filepath.Join(strings.TrimSpace(string(out)), "util")
	var b bytes.Buffer
	fmt.Fprintf(&b, "// @generated porting/goldmarkgen tables — 손으로 고치지 않는다.\n// goldmark v1.8.6(MIT)의 util 표와 Go unicode %s 에서 만들었다.\n", unicode.Version)

	vals, err := literals(filepath.Join(dir, "util.go"))
	if err != nil {
		return nil, err
	}
	for _, t := range []struct{ name, rust, doc string }{
		{"urlEscapeTable", "URL_ESCAPE", "1 이면 URL 에 그대로 쓰는 바이트"},
		{"utf8lenTable", "UTF8_LEN", "첫 바이트로 본 UTF-8 길이. 첫 바이트가 아니면 99"},
		{"urlTable", "URL", "자동 링크의 URL 바이트: 비트 1 본문, 4 스킴, 7 스킴 첫 글자"},
		{"emailTable", "EMAIL", "1 이면 전자우편 주소의 @ 앞에 쓰는 바이트"},
	} {
		v := vals[t.name]
		if len(v) != 256 {
			return nil, fmt.Errorf("%s: %d 칸", t.name, len(v))
		}
		fmt.Fprintf(&b, "\n/// %s\n#[rustfmt::skip]\npub static %s: [u8; 256] = [\n", t.doc, t.rust)
		for i := 0; i < 256; i += 32 {
			b.WriteString("   ")
			for _, x := range v[i : i+32] {
				fmt.Fprintf(&b, " %s,", x)
			}
			b.WriteByte('\n')
		}
		b.WriteString("];\n")
	}

	gen, err := strs(filepath.Join(dir, "html5entities.gen.go"))
	if err != nil {
		return nil, err
	}
	names, index := gen["_html5entitiesName"], gen["_html5entitiesNameIndex"]
	type entity struct{ name, chars string }
	var es []entity
	at := 0
	for i := range len(index) {
		name := names[at : at+int(index[i])]
		at += int(index[i])
		e, ok := util.LookUpHTML5EntityByName(name)
		if !ok {
			return nil, fmt.Errorf("엔티티 %q 없음", name)
		}
		es = append(es, entity{name, string(e.Characters)})
	}
	if at != len(names) || at == 0 {
		return nil, fmt.Errorf("엔티티 이름을 다 읽지 못함: %d/%d", at, len(names))
	}
	slices.SortFunc(es, func(a, b entity) int { return cmp.Compare(a.name, b.name) })
	es = slices.Compact(es)
	fmt.Fprintf(&b, "\n/// HTML5 엔티티(이름 순)\n#[rustfmt::skip]\npub static ENTITIES: [(&str, &str); %d] = [\n", len(es))
	for _, e := range es {
		fmt.Fprintf(&b, "    (%s, %s),\n", rustStr(e.name), rustStr(e.chars))
	}
	b.WriteString("];\n")

	type fold struct {
		from rune
		to   string
	}
	var fs []fold
	for r := rune(0x80); r <= unicode.MaxRune; r++ {
		if !utf8.ValidRune(r) {
			continue
		}
		s := string(r)
		if f := string(util.DoFullUnicodeCaseFolding([]byte(s))); f != s {
			fs = append(fs, fold{r, f})
		}
	}
	fmt.Fprintf(&b, "\n/// 유니코드 완전 대소문자 접기(ASCII 밖, 코드 순)\n#[rustfmt::skip]\npub static FOLDS: [(char, &str); %d] = [\n", len(fs))
	for _, f := range fs {
		fmt.Fprintf(&b, "    ('\\u{%x}', %s),\n", f.from, rustStr(f.to))
	}
	b.WriteString("];\n")

	writeRanges(&b, "PUNCT_OR_SYMBOL", "Go 의 unicode.IsPunct 또는 IsSymbol 인 범위(양 끝 포함)", util.IsPunctRune)
	writeRanges(&b, "SPACE", "Go 의 unicode.IsSpace 인 범위(양 끝 포함)", unicode.IsSpace)
	return b.Bytes(), nil
}

func writeRanges(b *bytes.Buffer, name, doc string, in func(rune) bool) {
	var rs [][2]rune
	for r := rune(0); r <= unicode.MaxRune; r++ {
		if !in(r) {
			continue
		}
		if n := len(rs); n > 0 && rs[n-1][1] == r-1 {
			rs[n-1][1] = r
		} else {
			rs = append(rs, [2]rune{r, r})
		}
	}
	fmt.Fprintf(b, "\n/// %s\n#[rustfmt::skip]\npub static %s: [(u32, u32); %d] = [\n", doc, name, len(rs))
	for _, r := range rs {
		fmt.Fprintf(b, "    (0x%x, 0x%x),\n", r[0], r[1])
	}
	b.WriteString("];\n")
}

func rustStr(s string) string {
	var b strings.Builder
	b.WriteByte('"')
	for _, r := range s {
		if r > ' ' && r < 0x7f && r != '"' && r != '\\' {
			b.WriteRune(r)
		} else {
			fmt.Fprintf(&b, "\\u{%x}", r)
		}
	}
	b.WriteByte('"')
	return b.String()
}

// literals 는 파일의 `var 이름 = […]…{수, …}` 를 읽는다.
func literals(path string) (map[string][]string, error) {
	f, err := parser.ParseFile(token.NewFileSet(), path, nil, 0)
	if err != nil {
		return nil, err
	}
	ret := map[string][]string{}
	ast.Inspect(f, func(n ast.Node) bool {
		v, ok := n.(*ast.ValueSpec)
		if !ok || len(v.Values) != 1 {
			return true
		}
		c, ok := v.Values[0].(*ast.CompositeLit)
		if !ok {
			return true
		}
		for _, e := range c.Elts {
			if l, ok := e.(*ast.BasicLit); ok {
				ret[v.Names[0].Name] = append(ret[v.Names[0].Name], l.Value)
			}
		}
		return true
	})
	return ret, nil
}

// strs 는 파일의 `이름 = "글"` 을 읽는다.
func strs(path string) (map[string]string, error) {
	f, err := parser.ParseFile(token.NewFileSet(), path, nil, 0)
	if err != nil {
		return nil, err
	}
	ret := map[string]string{}
	ast.Inspect(f, func(n ast.Node) bool {
		if v, ok := n.(*ast.ValueSpec); ok && len(v.Values) == 1 {
			if l, ok := v.Values[0].(*ast.BasicLit); ok && l.Kind == token.STRING {
				if s, err := strconv.Unquote(l.Value); err == nil {
					ret[v.Names[0].Name] = s
				}
			}
		}
		return true
	})
	return ret, nil
}
