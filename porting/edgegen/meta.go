package main

import (
	"encoding/binary"
	"errors"
	"fmt"
	"math"
	"math/rand"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"unicode/utf16"

	"gopkg.in/yaml.v3"

	"github.com/itda-work/itda-markdown/mdoc"
)

// yamlNode 는 yaml.v3 의 노드 하나를 표본에 적는 꼴이다. 노드는 읽은 차례(부모 먼저)의 목록이고, 자식과 별칭이 가리키는 것은 그 차례다.
type yamlNode struct {
	Kind                 yaml.Kind
	Style                yaml.Style
	Tag, Value, Anchor   string
	Line                 int
	Head, LineTail, Foot string
	Children             []int
	Alias                int
	// Decode 는 스칼라를 bool·int·float64 로 바꾼 값이나 오류다. null 이면 nil.
	Decode []any
}

// parseYAML 은 글을 읽어 첫 문서의 노드들과, 뿌리를 다시 쓴 글을 낸다.
func parseYAML(src []byte) (nodes []yamlNode, out string, err error) {
	var doc yaml.Node
	if err := yaml.Unmarshal(src, &doc); err != nil || len(doc.Content) == 0 {
		return nil, "", err
	}
	index := map[*yaml.Node]int{}
	var walk func(n *yaml.Node) int
	walk = func(n *yaml.Node) int {
		i := len(nodes)
		index[n] = i
		x := yamlNode{Kind: n.Kind, Style: n.Style, Tag: n.Tag, Value: n.Value, Anchor: n.Anchor, Line: n.Line,
			Head: n.HeadComment, LineTail: n.LineComment, Foot: n.FootComment}
		if n.Kind == yaml.AliasNode {
			x.Alias = index[n.Alias]
		}
		if n.Kind == yaml.ScalarNode {
			var b *bool
			var d *int
			var f *float64
			x.Decode = []any{decoded(&b, n.Decode(&b)), decoded(&d, n.Decode(&d)), decoded(&f, n.Decode(&f))}
		}
		nodes = append(nodes, x)
		for _, c := range n.Content {
			j := walk(c)
			nodes[i].Children = append(nodes[i].Children, j)
		}
		return i
	}
	walk(doc.Content[0])
	b, err := yaml.Marshal(doc.Content[0])
	return nodes, string(b), err
}

func decoded[T any](v **T, err error) any {
	if err != nil {
		return err
	}
	return *v
}

const (
	nodeFn    = "yaml.Unmarshal"
	resolveFn = "mdoc.ResolveFrontmatter"
	tidyFn    = "mdoc.TidyFolderMetaNode"
)

// guard 는 yaml.v3 이 죽는 입력을 세고 넘긴다. 그런 입력에는 견줄 답이 없다.
func (s *set) guard(src any, f func()) {
	defer func() {
		if r := recover(); r != nil {
			s.panics = append(s.panics, fmt.Sprintf("%q: %v", src, r))
		}
	}()
	f()
}

func (s *set) node(from string, src []byte) {
	s.guard(src, func() {
		nodes, out, err := parseYAML(src)
		s.add(nodeFn, from, []any{src}, []any{nodes, out, err})
	})
}

func (s *set) resolve(from string, src []byte, folder []mdoc.FolderMeta) {
	s.guard(src, func() {
		meta, keys, warns := mdoc.ResolveFrontmatter(src, folder)
		s.add(resolveFn, from, []any{src, folder}, []any{meta, keys, warns})
		s.add("mdoc.MetaValues", from, []any{meta}, []any{mdoc.MetaValues(meta)})
	})
}

// tidy 의 표본은 노드 대신 글로 적는다 — 받은 글의 뿌리 매핑을 정리해 다시 쓴 글이다.
func (s *set) tidy(from string, src []byte) {
	s.guard(src, func() {
		var doc yaml.Node
		if yaml.Unmarshal(src, &doc) != nil || len(doc.Content) == 0 || doc.Content[0].Kind != yaml.MappingNode {
			return
		}
		b, err := yaml.Marshal(mdoc.TidyFolderMetaNode(doc.Content[0]))
		s.add(tidyFn, from, []any{src}, []any{string(b), err})
	})
}

// addMeta 는 머리말과 폴더 기본값, 그 밑의 YAML 노드·태그 풀이·쓰기를 겨눈 표본이다.
func addMeta(s *set) {
	for _, src := range slices.Concat(yamlErrors, yamlComments, yamlTags) {
		s.node("yaml-text", []byte(src))
	}
	for _, v := range slices.Concat(yamlScalars, yamlValues) {
		if len(v) < 100 {
			s.node("yaml-scalar", []byte("- "+v+"\n"))
		}
	}
	for _, tag := range []string{"!", "!!str", "!!bool", "!!int", "!!float", "!!null", "!!timestamp", "!!binary", "!!merge", "!!seq", "!x", "!<tag:yaml.org,2002:int>"} {
		for _, v := range []string{"", "1", "1.5", "0x1F", "18446744073709551615", "true", "yes", "~", "a", "'1'", "'yes'", "2001-01-01", "eWVz", "<<", ".inf"} {
			s.node("yaml-tagged", []byte("- "+tag+" "+v+"\n"))
		}
	}
	for _, src := range yamlBytes() {
		s.node("yaml-bytes", src)
	}
	addMetaCases(s)
	rng := rand.New(rand.NewSource(121))
	for range 300 { // 더 많이는 fuzz 가 견준다
		s.node("yaml-random", []byte(randomTree(rng)))
	}
	for range 100 {
		s.randomMeta(rng)
	}
}

// yamlComments 는 주석이 붙는 자리마다의 글이다.
var yamlComments = []string{
	"# 머리\n\n# 위\na: 1 # 옆\n# 아래\n\nb: 2\n# 끝\n", "# 위\na: 1\n", "a:\n  # 안 위\n  b: 1\n  # 안 아래\n# 밖\nc: 2\n",
	"- # 옆\n  a: 1\n", "- # 옆\n  - b\n", "-   # 하나\n    # 둘\n    a: 1\n", "# 위\n- a # 옆\n# 아래\n\n- b\n", "a: # 키 옆\n  b: 1\n", "a: # 키 옆\n  - 1\n",
	"a: # 키 옆\n  글\n", "a: # 키 옆\n  글 # 값 옆\n", "a: # 키 옆\n  [1, 2]\nb: 1\n", "a: # 키 옆\n  {b: c}\nb: # 또\n  c: 1\n", "a: [1, # 하나\n  2, # 둘\n  # 셋\n  3]\n", "a: {b: 1, # 하나\n  c: 2 # 둘\n  }\n",
	"a: [ # 여는\n  1\n  # 끝\n  ]\n", "a: { # 여는\n  b: 1\n  # 끝\n  }\n", "a: [1] # 옆\n# 아래\n\nb: 1\n", "a: |  # 옆\n  글\n# 아래\n\nb: 1\n", "a: > # 옆\n  글\n\n  글\nb: 1\n", "a:\n  - 1\n  # 아래\n\n  - 2\n# 밖\n",
	"a:\n  b:\n    c: 1\n    # 셋\n  # 둘\n# 하나\n", "a:\n  b:\n    c: 1\n\n    # 셋\n\n  # 둘\n\n# 하나\n\nd: 1\n", "? a # 키\n: b # 값\n", "? # 옆\n  a: 1\n: b\n", "x: &a 1 # 옆\ny: *a # 별칭\n# 아래\n\nz: 1\n",
	"a: 1\n\n\n# 멀리\n\n\nb: 2\n", "a: 1\n#\n# 빈\n#\nb: 2\n", "a: 1\n  # 들인\nb: 2\n", "a:\n# 덜 들인\n  b: 2\n", "- 1\n# 아래\n- 2\n\n# 아래 둘\n\n- 3\n", "a: 1 #a\nb: 2 ## b\n", "a: ''  # 옆\nb: # 빈\nc:\n",
	"a: &x # 앵커\n  b: 1\n", "a: !!map # 태그\n  b: 1\n", "- - # 겹\n    a\n  # 밑\n- b\n", "[a, b] # 옆\n# 아래\n", "{a: b} # 옆\n# 아래\n", "글 # 옆\n# 아래\n", "[a: b, # 쌍\n c: d]\n", "[? a # 키\n : b, c]\n",
	"%YAML 1.1 # 지시자\n---\n# 위\na: 1\n", "--- # 문서\na: 1\n... # 끝\n", "# 머리\n---\n# 위\na: 1\n", "a: 1 # 옆\n     # 이은 옆\nb: 2\n", "a:\n  - b: 1\n    # 하나\n    c: 2\n  # 둘\n  - d: 1\n", "# 한글 주석 가나다\r\na: 1 # 옆\r\n# 아래\r\n",
}

// yamlTags 는 다시 쓸 때 꼴이 달라지는 글이다.
var yamlTags = []string{
	"a: !x b\n", "a: !<x> b\n", "a: !<tag:x,2000:y> b\n", "a: !%EA%B0%80 b\n", "a: !<tag:yaml.org,2002:str> 1\n", "a: !!str 1\n", "a: !!map {b: c}\n", "a: !!omap\n  - b: c\n", "a: !!set {b}\n", "a: !x [1]\n", "a: !x\n  - 1\n", "a: !x\n  b: 1\n",
	"a: &x !y b\n", "a: &x\n  b: *x\n", "<<: {a: 1}\n", "x: &a {b: 1}\ny:\n  <<: *a\n", "'<<': 1\n", "a: <<\n", "? [a, b]\n: c\n", "? {a: b}\n: c\n", "? []\n: c\n", "? {}\n: c\n", "? |\n  a\n  b\n: c\n", "? - a\n: - b\n", "a: []\nb: {}\nc:\n  - []\n  - {}\n",
	"a: {? b : c, ? d}\n", "a: [[1, 2], {b: [c]}]\n", "- - - a\n    - b\n  - c\n- d\n", "- a: 1\n  b:\n  - c\n  - d: 2\n", "a: \"b\\nc\"\n", "a: \"b\\n\"\n", "a: \"\\n b\"\n", "a: ' b'\n", "a: 'b '\n", "a: \"b \\nc\"\n", "a: \"b\\n c\"\n", "a: 'x\n\n  y'\n",
	"a: \"\\0\\a\\b\\t\\v\\f\\r\\e\\N\\_\\L\\P\\x01\\u0100\\U0001F600\"\n", "a: \"\\uFEFFb\"\n", "a: \"b\\uFEFF\"\n", "a: 😀\n", "a: '😀'\n", "a: |\n  😀\n", "a: b\u00a0c\n", "a: 'b''c'\n", "a: 'b\"c'\n", "a: \"b\\\\c\"\n",
	"a: |+\n  b\n\n\n", "a: |-\n  b\n", "a: |2\n   b\n", "a: |\n\n  b\n", "a: >\n  b\n  c\n\n  d\n\n    e\n  f\n", "a: >\n\n  b\n\n  c\n", "a: >+\n  b\n\n", "a: >-\n   b\n  c\n", "a: [|]\n", "a: [\"b\\nc\"]\n", "a: {\"b\\nc\": d}\n", "\"b\\nc\": d\n", "a: |\n  b\tc\n", "a: \"b\\tc\"\n",
	"a: --- b\n", "a: '---'\n", "a: '...'\n", "a: '- b'\n", "a: '-'\n", "a: '? b'\n", "a: '?b'\n", "a: 'b: c'\n", "a: 'b:'\n", "a: 'b #c'\n", "a: 'b#c'\n", "a: ''\n", "a: ['']\n", "'': a\n", "a: 'null'\n", "a: 'true'\n", "a: '1'\n", "a: b,c\n", "a: ['b,c', b]\n",
	strings.Repeat("k", 127) + ": 1\n", strings.Repeat("k", 128) + ": 1\n", strings.Repeat("k", 129) + ": 1\n", strings.Repeat("가", 43) + ": 1\n", "a: {" + strings.Repeat("k", 129) + ": 1}\n", "a: " + strings.Repeat("긴 글 ", 60) + "끝\n",
}

// yamlScalars 는 태그를 짐작하는 갈래의 바로 앞뒤에 있는 맨글이다.
var yamlScalars = []string{
	"0", "-0", "+0", "00", "007", "08", "-08", "1_000", "_1", "1_", "1__0", "0b101", "0b102", "-0b101", "+0b1", "0b", "0b-1", "0b+1", "0B1", "0o17", "0o18", "-0o17", "0o-7", "0O17", "0x", "0xg", "0XfF", "-0x1f", "0x_1F", "0b1_0",
	"9223372036854775807", "9223372036854775808", "-9223372036854775808", "-9223372036854775809", "18446744073709551615", "18446744073709551616", "0xFFFFFFFFFFFFFFFF", "0x1FFFFFFFFFFFFFFFF", "0b" + strings.Repeat("1", 64),
	"1.5", "1.", ".5", "-.5", "+.5", ".", "..", ".5.", "1e3", "1E3", "1e+3", "1e-3", "1e", "1e+", "1.e1", ".e1", "1e400", "-1e400", "1e-400", "1.7976931348623157e308", "1.7976931348623159e308", "5e-324", "2e-324", "0.1", "123456789012345678901234567890",
	"9007199254740993", "9223372036854775295.0", "9.3e18", "0x1p4", "0x1.8p1", "1_0.5", "._5", ".5_0", ".1e", ".inf", ".Inf", ".INF", ".iNf", "+.inf", "-.inf", "-.INF", ".nan", ".NaN", ".NAN", ".Nan", "+.nan", "inf", "nan", "+inf", "-inf", ".infinity",
	"true", "True", "TRUE", "tRue", "false", "False", "FALSE", "yes", "Yes", "YES", "yEs", "no", "No", "NO", "on", "On", "ON", "off", "Off", "OFF", "y", "Y", "n", "N", "yup", "t", "f", "o", "~a", "null1",
	"2001-01-01", "2001-1-1", "2001-13-01", "2001-02-29", "2000-02-29", "1900-02-29", "2004-02-30", "2001-04-31", "2001-00-10", "2001-01-00", "2001-01-32", "0000-01-01", "0000-02-29", "20010-01-01", "201-01-01", "2001-01", "2001-01-01 ", "2001-01-001",
	"2001-12-14t21:59:43.10-05:00", "2001-12-14T21:59:43Z", "2001-12-14T21:59:43z", "2001-12-14T21:59:43", "2001-12-14T1:2:3Z", "2001-12-14T24:00:00Z", "2001-12-14T23:60:00Z", "2001-12-14T23:59:60Z", "2001-12-14T23:59:59.Z", "2001-12-14T23:59:59,5Z",
	"2001-12-14T23:59:59.1234567890123Z", "2001-12-14T23:59:59+24:60", "2001-12-14T23:59:59+25:00", "2001-12-14T23:59:59+24:61", "2001-12-14T23:59:59+0900", "2001-12-14T23:59:59+09", "2001-12-14T23:59:59Z ", "2001-12-14T23:59Z",
	"2001-12-14 21:59:43.10 -5", "2001-12-14 21:59:43.10", "2001-12-14 21:59:43", "2001-12-14   21:59:43", "2001-12-14 21:59:43Z", "2001-12-14 21:59", "2001-12-14 21:59:43.", "2001-12-14 1:2:3", "2001-12-14\t21:59:43", "2001-12-14x", "1:20", "+2001-01-01",
	"12e03", "-2E+05", "1,000", "+1", "+-1", "-+1", "--1", "- 1", "+", "0.0", "-0.0", "3.14.15", "1 2", "0777", "0o", "0b2", "１", "1a", "a1",
}

// yamlBytes 는 UTF-8 이 아닌 글과 부호화의 표시다.
func yamlBytes() [][]byte {
	out := [][]byte{{}, {0xEF}, {0xEF, 0xBB}, {0xEF, 0xBB, 0xBF}, {0xFF}, {0xFE}, {0xFF, 0xFE}, {0xFE, 0xFF}}
	for _, bad := range []string{"\x80", "\xbf", "\xc0\x80", "\xc1\xbf", "\xc2", "\xc2a", "\xe0\x80\x80", "\xe0\xa0", "\xe1a", "\xe1\x80a", "\xed\xa0\x80", "\xed\x9f\xbf", "\xef\xbf\xbe", "\xf0\x80\x80\x80", "\xf0\x9f\x98", "\xf4\x90\x80\x80", "\xf7\xbf\xbf\xbf", "\xf8", "\xff"} {
		for _, form := range []string{"%s", "a: %s\n", "a: '%s'\n", "a: b%sc\nd: [\n", "# %s\na: 1\n", "a: 1 # %s\n", "가%s", "%s: a\n"} {
			out = append(out, fmt.Appendf(nil, form, bad))
		}
	}
	for _, src := range []string{"a: 가😀\n", "a: 1 # 옆\r\nb: [\r\n", "\ufeffa: 1\n", "a: \u0001\n", ""} {
		for _, o := range []binary.AppendByteOrder{binary.LittleEndian, binary.BigEndian} {
			b := encode16(o, utf16.Encode([]rune("\ufeff"+src)))
			out = append(out, b, b[:len(b)-1], b[:max(2, len(b)-4)])
		}
	}
	for _, units := range [][]uint16{{0xD83D}, {0xDE00}, {0xD83D, 'a'}, {0xD83D, 0xD83D}, {'a', 0xDC00, ':'}, {0xFFFE}} {
		for _, o := range []binary.AppendByteOrder{binary.LittleEndian, binary.BigEndian} {
			b := encode16(o, append([]uint16{0xFEFF, 'x'}, units...))
			out = append(out, b, b[:len(b)-1])
		}
	}
	return out
}

func encode16(o binary.AppendByteOrder, units []uint16) []byte {
	var b []byte
	for _, u := range units {
		b = o.AppendUint16(b, u)
	}
	return b
}

// ---- 머리말

// metaValues 는 아는 키의 자리에 놓는 값이다.
var metaValues = []string{
	"", "~", "글", "'글'", "\"글\\n둘\"", "가 나 # 옆", "true", "false", "yes", "off", "'true'", "'yes'", "1", "3", "6", "7", "0", "-1", "2.9", "'2'", "1e1", "0x2", "10", "17.5", "18pt", "' 18 pt '", "18 px", "32", "32.1", "1_8", "0x1p4", "inf", "nan", ".nan", ".inf", "0.6", "0.59", "1.5", "0.9",
	"a4", "A4", " a4-Landscape", "' a4 '", "b5", "16:9", "'4/3'", "\"16:9\"", "21:9", "none", "Fade", "push", "zoooom", "gaejosik", "Gongmun", "plain", "[gaejosik, gongmun]", "[plain, gongmun]", "[plain, plain]", "[]", "[~]", "[[a]]", "[gaejosik, x]",
	"0", "1px 2px", "1mm 2cm 3in 4pt", "1 2 3 4 5", "1%", "-1px", "1.50em", ".5rem", "1.px", "1e2px", "10PT", "'1px  2'", "1ch 2pc", "+1px", "00.10px",
	"2026-01-02", "2026-01-02T03:04:05Z", "[가, 나]", "[1, ~, 'x']", "[{name: 가}, 나]", "[{name: [가]}]", "[{x: 가}]", "[*없음]", "{a: 1}", "{a: {b: [1, 2]}, c: ~}", "[{a: 1}, 2]", "!!str 1", "!!int a", "!x 1", "!!binary eWVz", "!!null x", "|\n    가\n    나", ">-\n    가\n    나", "&v 값", "&m {a: 1}",
	"\n  - 가\n  - 나", "\n  - name: 가\n    mail: x\n  - 나", "\n  a: 1\n  b: [2]", "\n  # 주석\n  a: 1 # 옆", "'\u00a0a4\u3000'", "'\u00a018\u3000'", "'İ'", "'K'", "GONGMUN", "'ſlide'",
}

var (
	metaTop    = []string{"title", "subtitle", "author", "date", "lang", "toc", "toc-depth", "number-sections", "papersize", "theme", "cover", "doc-no", "version", "classification", "organization", "list-style", "image-margin", "image-padding"}
	metaOther  = []string{"수신", "toc_depth", "Toc-Depth", "tittle", "titel", "titl", "ttl", "tco", "themes", "ratio", "level", "Slides", "slide", "cod", "paper-size", "list_style", "liststyel", "image-magrin", "image-paddign", "image-padgin", "doc--no", "-", "_", "<<", "1", "~", "'a b'", "organisation", "clasification", "number-sectoins", "verison", "xlang", "'제목'", "'title '", "title\u200b"}
	metaSlides = []string{"ratio", "aspect", "aspectratio", "level", "slide-level", "transition", "incremental", "font-scale", "fontscale", "font_scale", "text-size", "textsize", "text_size", "rato", "Level", "font-size", "transitoin", "수", "slides", "textsise"}
	metaCode   = []string{"line-numbers", "linenumbers", "line_numbers", "line-number", "Line-Numbers", "linenumber", "theme", "수"}
	metaGroups = []string{"", "~", "true", "false", "yes", "no", "발표", "'true'", "[1]", "1", "{}", "!!null x", "&s true"}
)

// addMetaCases 는 값의 꼴마다 하나씩, 그리고 문서·폴더가 겹치는 갈래마다 하나씩이다.
func addMetaCases(s *set) {
	// 풀이가 내지 않는 수도 받는 함수라, 소수를 적는 꼴이 바뀌는 자리를 따로 본다
	for _, f := range append([]float64{0.00001234, 0.0001, 0.1 + 0.2, 1, 17.5, 100000, 123456.5, 999999.5, 1000000, 1234567, 1e21, 1e100, 5e-324, math.MaxFloat64, math.Inf(1), math.Inf(-1), math.NaN(), -1}, tieFloats...) {
		m := mdoc.Meta{Slides: &mdoc.SlidesMeta{FontScale: f, TextSize: f}, Author: []string{""}}
		s.add("mdoc.MetaValues", "number", []any{m}, []any{mdoc.MetaValues(m)})
	}
	for i, v := range metaValues {
		doc := func(k string) []byte { return []byte("---\n" + k + ": " + v + "\n---\n본문\n") }
		for _, k := range metaTop {
			// 글자 키는 모두 같은 길이라 title 하나로 본다
			if !slices.Contains([]string{"subtitle", "date", "lang", "theme", "doc-no", "version", "classification", "organization", "cover", "number-sections"}, k) || i < 3 {
				s.resolve("meta-value", doc(k), nil)
			}
		}
		s.resolve("meta-value", doc("모름"), nil)
		if strings.Contains(v, "\n") {
			continue
		}
		for _, k := range []string{"ratio", "level", "transition", "incremental", "font-scale", "text-size"} {
			s.resolve("meta-value", []byte("---\nslides:\n  "+k+": "+v+"\n---\n"), nil)
		}
		s.resolve("meta-value", []byte("---\ncode: {line-numbers: "+v+"}\n---\n"), nil)
	}
	for _, k := range slices.Concat(metaTop, metaOther) {
		s.resolve("meta-key", []byte("---\n"+k+": 글\n---\n"), nil)
	}
	for _, k := range metaSlides {
		s.resolve("meta-key", []byte("---\nslides:\n  "+k+": 글\n---\n"), nil)
	}
	for _, k := range metaCode {
		s.resolve("meta-key", []byte("---\ncode:\n  "+k+": 글\n---\n"), nil)
	}
	for _, g := range []string{"slides", "code"} {
		for _, doc := range slices.Concat([]string{"-"}, metaGroups, []string{"{level: 9, line-numbers: x, aspect: 4/3}"}) {
			src := "---\ntitle: 글\n" + g + ": " + doc + "\n---\n"
			if doc == "-" {
				src = "---\ntitle: 글\n---\n"
			}
			for _, folder := range slices.Concat(metaGroups, []string{"{ratio: '4:3', level: 0, line_numbers: false}"}) {
				s.resolve("meta-group", []byte(src), []mdoc.FolderMeta{{Rel: "_metadata.yml", YAML: []byte(g + ": " + folder + "\n")}})
			}
		}
	}
	for _, src := range []string{
		"", "\n", "---", "---\n", "---\n---", "---\n---\n", "--- \t\n...", "---\n...\n본문", "----\na: 1\n---\n", " ---\na: 1\n---\n", "---\na: 1\n", "---\na: 1\n ---\n", "---\na: 1\n---x\n---\n", "---\r\ntitle: a\r\n---\r\n", "\ufeff---\ntitle: a\n---\n", "---\n\ufefftitle: a\n---\n",
		"---\n# 주석\n---\n", "---\n- a\n---\n", "---\na\n---\n", "---\na: [\n---\n", "---\n\ta: 1\n---\n", "---\ntitle: a\n\xff\n---\n", "---\ntitle: a\ntitle: [b]\ntitle: c\n---\n", "---\ntitle: a\ntitle: [b]\n---\n", "---\ntoc-depth: 2\ntoc-depth: 9\n---\n", "---\nslides: {aspect: '4:3', ratio: x}\n---\n",
		"---\n&a title: 글\n*a : 둘\n---\n", "---\nx: &a 글\ntitle: *a\nslides: *a\ncode: *a\ny: *a\n---\n", "---\nx: &a {level: 2}\nslides: *a\n---\n", "---\nx: &a [1]\nauthor: *a\nlist-style: *a\ny: [*a]\n---\n", "---\n? [a]\n: 1\n? {b: c}\n: 2\n---\n", "---\ntitle: a # 옆\n# 아래\n\nx: {a: 1} # 옆\n---\n",
	} {
		for _, folder := range [][]mdoc.FolderMeta{nil, {{Rel: "_metadata.yml", YAML: []byte("title: 폴더\ntoc-depth: 9\nslides: {level: 3, x: 1}\n")}}, {{Rel: "../_metadata.yml", YAML: []byte("theme: [a]\ntheme: b\nthem: c\n")}, {Rel: "_metadata.yml", Err: "너무 큼"}}} {
			s.resolve("meta-doc", []byte(src), folder)
		}
	}
	for _, y := range []string{"", "# 주석\n", "a: [\n", "- a\n", "a\n", "\xff", "title: a\n---\ntitle: b\n", "title: a\r\ntheme: b\r\n", "\ufefftitle: a\n"} {
		s.resolve("meta-folder", []byte("---\nlang: ko\n---\n"), []mdoc.FolderMeta{{Rel: "../../_metadata.yml", YAML: []byte("slides: {level: 2}\nlang: [a]\n")}, {Rel: "_metadata.yml", YAML: []byte(y)}})
	}
	for _, vals := range [][]string{nil, {}, {""}, {"gaejosik"}, {" GONGMUN\u00a0"}, {"plain", "plain"}, {"plain", "gongmun"}, {"gongmun", "gaejosik", "gongmun"}, {"a\"\\\n\t\x00\x7f\u00a0가😀\u200b\U000e0001"}, {"gongmun", "x"}, {"GON\u212aMUN"}, {"\u0130"}} {
		v, err := mdoc.NormalizeListStyle(vals)
		s.add("mdoc.NormalizeListStyle", "list-style", []any{vals}, []any{v, err})
	}
	for _, g := range []string{"", "slides", "code", "x"} {
		for _, k := range slices.Concat(metaTop, metaSlides, metaCode, []string{"", "."}) {
			s.add("mdoc.NormalizeAliasKey", "alias", []any{g, k}, []any{mdoc.NormalizeAliasKey(g, k)})
		}
	}
	for _, src := range []string{
		"slides:\n  aspect: 4/3 # 하나\n  # 둘\n  ratio: '4:3'\ntheme: a\ntheme: b # 뒤\n", "# 위\nslides: &s {aspect: a, aspectratio: b}\nslides: {text_size: 1}\ncode:\n  # 안\n  linenumbers: false\nx: {aspect: 1, aspect: 2}\n", "aspect: 1\nslides: true\ncode: [line_numbers]\n",
		"&k title: a\n*k : b\ntitle: c\n", "slides:\n  &r aspect: 1\nx: *r\n",
	} {
		s.tidy("tidy", []byte(src))
	}
}

// ---- 지어낸 글

// randomTree 는 주석·앵커·태그가 섞인, 들여쓰기가 대체로 맞는 YAML 이다.
func randomTree(rng *rand.Rand) string {
	if rng.Intn(4) == 0 {
		return randomYAML(rng)
	}
	pick := func(l []string) string { return l[rng.Intn(len(l))] }
	comment := func() string {
		if rng.Intn(4) > 0 {
			return ""
		}
		return pick([]string{" # 옆", " #", "  ## x", " # a: b", " #\t탭"})
	}
	scalar := func() string {
		if rng.Intn(2) == 0 {
			return pick(yamlScalars)
		}
		for {
			if v := pick(yamlValues); len(v) < 60 && !strings.Contains(v, "\n") {
				return v
			}
		}
	}
	var b strings.Builder
	between := func(pad string) {
		for rng.Intn(5) == 0 {
			b.WriteString(pick([]string{"", pad, pad, "", "  "}) + pick([]string{"# 주석", "", "#", "# a\n" + pad + "# b", ""}) + "\n")
		}
	}
	var node func(depth, indent int)
	var flow func(depth int) string
	flow = func(depth int) string {
		sep := func() string {
			return pick([]string{", ", ", ", ", ", ",", ", # 안\n   ", "\n   , ", ",\n   # 줄\n   "})
		}
		if depth > 2 || rng.Intn(3) == 0 {
			return strings.Trim(scalar(), " |>")
		}
		var parts []string
		mapping := rng.Intn(2) == 0
		for range rng.Intn(4) {
			v := flow(depth + 1)
			if mapping || rng.Intn(8) == 0 {
				v = pick(yamlScalars) + ": " + v
			}
			parts = append(parts, v)
		}
		out := ""
		for i, p := range parts {
			if i > 0 {
				out += sep()
			}
			out += p
		}
		if mapping {
			return "{" + out + pick([]string{"", "", "\n   "}) + "}"
		}
		return "[" + pick([]string{"", "", " # 여는\n   "}) + out + pick([]string{"", "", "\n   # 끝\n   "}) + "]"
	}
	value := func(depth, indent int) {
		prop := ""
		if rng.Intn(8) == 0 {
			prop = pick([]string{" &a", " &b", " !x", " !!str", " !!map", " !!seq", " !", " &a !!int"})
		}
		switch n := rng.Intn(12); {
		case n < 4 && depth < 5:
			b.WriteString(prop + comment() + "\n")
			node(depth+1, indent+1+rng.Intn(3))
		case n < 5:
			pad := strings.Repeat(" ", indent+2)
			b.WriteString(prop + " " + pick([]string{"|", ">", "|-", ">+", "|+", ">-"}) + comment() + "\n")
			for range 1 + rng.Intn(4) {
				b.WriteString(pick([]string{pad + "글 하나", pad + "둘", "", pad + " 들인", pad + "끝 "}) + "\n")
			}
		case n < 7:
			b.WriteString(prop + " " + flow(0) + comment() + "\n")
		case n < 8:
			b.WriteString(" " + pick([]string{"*a", "*b"}) + comment() + "\n")
		default:
			b.WriteString(prop + " " + scalar() + comment() + "\n")
		}
	}
	keys := []string{"a", "b", "c", "가", "\"q\"", "'r s'", "1", "~", "<<", "? k", "? [a]", "&a k", "!x k", "true", "*a ", "long key"}
	node = func(depth, indent int) {
		pad := strings.Repeat(" ", indent)
		seq := rng.Intn(3) == 0
		for range 1 + rng.Intn(4) {
			between(pad)
			switch {
			case seq && rng.Intn(3) == 0 && depth < 5:
				b.WriteString(pad + "- " + pick(keys) + ":")
				value(depth+1, indent+2)
				if rng.Intn(2) == 0 {
					between(pad + "  ")
					b.WriteString(pad + "  z:")
					value(depth+1, indent+2)
				}
			case seq:
				b.WriteString(pad + "-")
				value(depth, indent)
			default:
				k := pick(keys)
				if strings.HasPrefix(k, "?") {
					k += pick([]string{"", " # 키"}) + "\n" + pad
				}
				b.WriteString(pad + k + ":")
				value(depth, indent)
			}
		}
		between(pad)
	}
	if rng.Intn(5) == 0 {
		b.WriteString(pick([]string{"---\n", "# 머리\n\n", "# 머리\n---\n", "%YAML 1.1\n---\n"}))
	}
	if rng.Intn(3) > 0 {
		b.WriteString("x: &a 1\ny: &b [1]\n")
	}
	node(0, 0)
	src := b.String()
	if rng.Intn(12) == 0 {
		src = strings.ReplaceAll(src, "\n", pick([]string{"\r\n", "\r", "\u2028", "\u0085"}))
	}
	return src
}

// randomMap 은 머리말이나 폴더 파일로 쓸 만한 매핑이다.
func randomMap(rng *rand.Rand) string {
	pick := func(l []string) string { return l[rng.Intn(len(l))] }
	var b strings.Builder
	group := func(name string, keys []string) {
		if rng.Intn(3) == 0 {
			b.WriteString(name + ": " + pick(metaGroups) + "\n")
			return
		}
		b.WriteString(name + ":" + pick([]string{"", " # 옆", " &g"}) + "\n")
		for range 1 + rng.Intn(4) {
			v := pick(metaValues)
			for strings.Contains(v, "\n") {
				v = pick(metaValues)
			}
			b.WriteString("  " + pick(keys) + ": " + v + "\n")
		}
	}
	for range 1 + rng.Intn(5) {
		switch n := rng.Intn(12); {
		case n < 5:
			b.WriteString(pick(metaTop) + ": " + pick(metaValues) + "\n")
		case n < 7:
			b.WriteString(pick(metaOther) + ": " + pick(metaValues) + "\n")
		case n < 9:
			group("slides", metaSlides)
		case n < 10:
			group("code", metaCode)
		case n < 11:
			b.WriteString(pick([]string{"# 주석", "", "x: *v", "x: *m", "y: *g", "  # 들인"}) + "\n")
		default:
			b.WriteString("x:\n  a: " + pick(yamlScalars) + " # 옆\n  # 아래\n")
		}
	}
	return b.String()
}

func (s *set) randomMeta(rng *rand.Rand) {
	src := "---\n" + randomMap(rng) + "---\n본문\n"
	switch rng.Intn(25) {
	case 0:
		src = randomMap(rng)
	case 1:
		src = "---\n" + randomTree(rng) + "\n---\n"
	case 2:
		src = "---\n---\n"
	case 3:
		src = strings.ReplaceAll(src, "\n", "\r\n")
	case 4:
		src = strings.Replace(src, "\n", "\n"+string([]byte{byte(rng.Intn(256))}), 1+rng.Intn(3))
	}
	var folder []mdoc.FolderMeta
	for i := rng.Intn(4); i > 0; i-- {
		f := mdoc.FolderMeta{Rel: strings.Repeat("../", i-1) + "_metadata.yml", YAML: []byte(randomMap(rng))}
		switch rng.Intn(20) {
		case 0:
			f.YAML, f.Err = nil, "읽지 못함"
		case 1:
			f.YAML = []byte(randomTree(rng))
		}
		folder = append(folder, f)
		s.tidy("tidy-random", f.YAML)
	}
	s.resolve("meta-random", []byte(src), folder)
}

// fuzz 는 씨 seed 로 지어낸 글 n 묶음의 표본을 저장소 밖 폴더 dir 에 적는다(crates/mdoc·crates/yaml·crates/diagram 의 matches_go_on_fuzz 가 읽는다).
func fuzz(seedArg, nArg, dir string) error {
	seed, err := strconv.ParseInt(seedArg, 10, 64)
	if err != nil {
		return err
	}
	n, err := strconv.Atoi(nArg)
	if err != nil {
		return err
	}
	s := &set{seen: map[string]bool{}}
	rng := rand.New(rand.NewSource(seed))
	for range n {
		src := []byte(randomTree(rng))
		switch rng.Intn(12) {
		case 0: // 바이트 하나를 아무것으로나
			if len(src) > 0 {
				src[rng.Intn(len(src))] = byte(rng.Intn(256))
			}
		case 1: // 가운데를 자른다
			i := rng.Intn(len(src) + 1)
			src = append(src[:i:i], src[min(len(src), i+1+rng.Intn(8)):]...)
		case 2: // 읽기 버퍼의 끝에 걸친다
			src = append([]byte("#"+strings.Repeat("x", 512*(1+rng.Intn(3))-rng.Intn(40))+"\n"), src...)
		case 3:
			src = encode16(binary.LittleEndian, utf16.Encode([]rune("\ufeff"+string(src))))
		}
		s.node("fuzz", src)
		s.randomMeta(rng)
		for range 20 {
			s.float("fuzz", randomFloat(rng))
		}
	}
	for _, p := range s.panics {
		fmt.Fprintln(os.Stderr, "Go 가 죽음:", p)
	}
	if err := errors.Join(s.errs...); err != nil {
		return err
	}
	files, err := s.files()
	if err != nil {
		return err
	}
	for name, b := range files {
		if err := os.WriteFile(filepath.Join(dir, name), b, 0o600); err != nil {
			return err
		}
	}
	fmt.Printf("표본 %d개, Go 가 죽은 입력 %d개\n", len(s.samples), len(s.panics))
	return nil
}
