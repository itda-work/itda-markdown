package main

import (
	"bufio"
	"bytes"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"math/rand/v2"
	"os"
	"os/exec"
	"path/filepath"
	"strings"

	"github.com/yuin/goldmark"
	"github.com/yuin/goldmark/ast"
	"github.com/yuin/goldmark/extension"
	east "github.com/yuin/goldmark/extension/ast"
	"github.com/yuin/goldmark/parser"
	"github.com/yuin/goldmark/renderer/html"
	"github.com/yuin/goldmark/text"
)

const (
	samplesPath = "porting/goldmarkgen/samples.tsv"
	samplesDir  = "porting/samples"
)

// newMdoc 은 mdoc 이 켜는 goldmark 확장·옵션 그대로다(mdoc/state.go newState). mdoc 이 스스로 끼우는 파서·렌더러는 없다.
func newMdoc() goldmark.Markdown {
	return goldmark.New(goldmark.WithExtensions(
		extension.NewTable(extension.WithTableCellAlignMethod(extension.TableCellAlignAttribute)),
		extension.Strikethrough,
		extension.TaskList,
		extension.DefinitionList,
		extension.NewFootnote(extension.WithFootnoteIDPrefixFunction(func(ast.Node) []byte { return nil })),
		extension.Linkify,
	))
}

// newFull 은 옮긴 옵션을 모두 켠 것이다. 원문 HTML·제목 속성·자동 id·칸 정렬 style 까지 견준다.
func newFull() goldmark.Markdown {
	return goldmark.New(
		goldmark.WithExtensions(
			extension.NewTable(extension.WithTableCellAlignMethod(extension.TableCellAlignStyle)),
			extension.Strikethrough, extension.TaskList, extension.DefinitionList, extension.Footnote, extension.Linkify),
		goldmark.WithParserOptions(parser.WithAttribute(), parser.WithAutoHeadingID()),
		goldmark.WithRendererOptions(html.WithUnsafe(), html.WithXHTML()),
	)
}

func renderMdoc(md goldmark.Markdown, src []byte, doc ast.Node) []byte {
	var b bytes.Buffer
	if err := md.Renderer().Render(&b, src, doc); err != nil {
		panic(err)
	}
	return b.Bytes()
}

func renderFull(src []byte) []byte {
	var b bytes.Buffer
	if err := newFull().Convert(src, &b); err != nil {
		panic(err)
	}
	return b.Bytes()
}

// show 는 한 조의 결과 그대로다. mdoc·full 은 HTML, tree 는 mdoc 조의 트리다.
func show(mode string, src []byte) ([]byte, error) {
	if mode == "full" {
		return renderFull(src), nil
	}
	md := newMdoc()
	doc := md.Parser().Parse(text.NewReader(src))
	switch mode {
	case "mdoc":
		return renderMdoc(md, src, doc), nil
	case "tree":
		var b bytes.Buffer
		dump(&b, doc, src, 0)
		return b.Bytes(), nil
	}
	return nil, fmt.Errorf("모르는 조: %s", mode)
}

// hash 는 FNV-1a 64 다. Rust 쪽 시험(crates/goldmark/tests/common/mod.rs)도 같은 식을 쓴다.
func hash(b []byte) uint64 {
	h := uint64(0xcbf29ce484222325)
	for _, c := range b {
		h = (h ^ uint64(c)) * 0x100000001b3
	}
	return h
}

// line 은 지문 셋(mdoc 조 HTML·full 조 HTML·mdoc 조 트리)이다. goldmark 가 죽은 조의 칸만 panic 이다.
func line(src []byte) string {
	cells := [3]string{"panic", "panic", "panic"}
	guard := func(f func()) {
		defer func() { _ = recover() }()
		f()
	}
	set := func(i int, b []byte) { cells[i] = fmt.Sprintf("%016x", hash(b)) }
	guard(func() {
		md := newMdoc()
		doc := md.Parser().Parse(text.NewReader(src))
		var t bytes.Buffer
		dump(&t, doc, src, 0)
		set(2, t.Bytes())
		set(0, renderMdoc(md, src, doc))
	})
	guard(func() { set(1, renderFull(src)) })
	return strings.Join(cells[:], "\t")
}

func seg(w *bytes.Buffer, s text.Segment) {
	fmt.Fprintf(w, "%d,%d,%d,%t;", s.Start, s.Stop, s.Padding, s.ForceNewline)
}

// dump 는 노드 하나를 한 줄로 적는다. Rust 쪽은 crates/goldmark/tests/common/mod.rs 의 dump 다.
func dump(w *bytes.Buffer, n ast.Node, src []byte, depth int) {
	fmt.Fprintf(w, "%d %s pos=%d n=%d raw=%t", depth, n.Kind(), n.Pos(), n.ChildCount(), n.IsRaw())
	if n.Type() != ast.TypeInline {
		fmt.Fprintf(w, " blank=%t lines=", n.HasBlankPreviousLines())
		for i := range n.Lines().Len() {
			seg(w, n.Lines().At(i))
		}
	}
	link := func(dest, title []byte, ref *ast.ReferenceLink) {
		fmt.Fprintf(w, " dest=%x title=%t,%x", dest, title != nil, title)
		if ref != nil {
			fmt.Fprintf(w, " ref=%s,%x", ref.Type, ref.Value)
		}
	}
	switch n := n.(type) {
	case *ast.Heading:
		fmt.Fprintf(w, " level=%d", n.Level)
	case *ast.List:
		fmt.Fprintf(w, " marker=%d tight=%t start=%d", n.Marker, n.IsTight, n.Start)
	case *ast.ListItem:
		fmt.Fprintf(w, " offset=%d", n.Offset)
	case *ast.FencedCodeBlock:
		fmt.Fprintf(w, " lang=%t,%x", n.Language(src) != nil, n.Language(src))
		if n.Info != nil {
			w.WriteString(" info=")
			seg(w, n.Info.Segment)
		}
	case *ast.HTMLBlock:
		fmt.Fprintf(w, " type=%d closure=", n.HTMLBlockType)
		seg(w, n.ClosureLine)
	case *ast.LinkReferenceDefinition:
		fmt.Fprintf(w, " label=%x", n.Label)
		link(n.Destination, n.Title, nil)
	case *ast.Text:
		fmt.Fprintf(w, " soft=%t hard=%t seg=", n.SoftLineBreak(), n.HardLineBreak())
		seg(w, n.Segment)
	case *ast.Emphasis:
		fmt.Fprintf(w, " level=%d", n.Level)
	case *ast.Link:
		link(n.Destination, n.Title, n.Reference)
	case *ast.Image:
		link(n.Destination, n.Title, n.Reference)
	case *ast.AutoLink:
		fmt.Fprintf(w, " type=%d label=%x url=%x", n.AutoLinkType, n.Label(src), n.URL(src))
	case *ast.RawHTML:
		w.WriteString(" segs=")
		for i := range n.Segments.Len() {
			seg(w, n.Segments.At(i))
		}
	case *east.Table:
		fmt.Fprintf(w, " align=%d", n.Alignments)
	case *east.TableCell:
		fmt.Fprintf(w, " align=%d", n.Alignment)
	case *east.TaskCheckBox:
		fmt.Fprintf(w, " checked=%t", n.IsChecked)
	case *east.DefinitionList:
		fmt.Fprintf(w, " offset=%d", n.Offset)
	case *east.DefinitionDescription:
		fmt.Fprintf(w, " tight=%t", n.IsTight)
	case *east.FootnoteList:
		fmt.Fprintf(w, " count=%d", n.Count)
	case *east.Footnote:
		fmt.Fprintf(w, " index=%d ref=%x", n.Index, n.Ref)
	case *east.FootnoteLink:
		fmt.Fprintf(w, " index=%d,%d,%d", n.Index, n.RefCount, n.RefIndex)
	case *east.FootnoteBacklink:
		fmt.Fprintf(w, " index=%d,%d,%d", n.Index, n.RefCount, n.RefIndex)
	}
	w.WriteByte('\n')
	for c := n.FirstChild(); c != nil; c = c.NextSibling() {
		dump(w, c, src, depth+1)
	}
}

type input struct {
	name string // 표본의 `함수/id` 또는 `file:경로`
	src  []byte
}

// sampleInputs 는 mdoc.Render·mdoc.Parse 표본의 입력 글과 경계의 글(edges)이다. 표본의 같은 글은 한 번만 넣는다.
func sampleInputs() ([]input, error) {
	var ret []input
	seen := map[string]bool{}
	for _, fn := range []string{"mdoc.Render", "mdoc.Parse"} {
		b, err := os.ReadFile(filepath.Join(samplesDir, fn+".jsonl"))
		if err != nil {
			return nil, err
		}
		for l := range bytes.Lines(b) {
			var s struct {
				ID   string            `json:"id"`
				Args []json.RawMessage `json:"args"`
			}
			if err := json.Unmarshal(l, &s); err != nil {
				return nil, fmt.Errorf("%s: %w", fn, err)
			}
			src, err := value(s.Args[0])
			if err != nil {
				return nil, fmt.Errorf("%s %s: %w", fn, s.ID, err)
			}
			if !seen[string(src)] {
				seen[string(src)] = true
				ret = append(ret, input{fn + "/" + s.ID, src})
			}
		}
	}
	return append(ret, edges()...), nil
}

// inputs 는 sampleInputs 에 저장소의 .md 를 더한 것이다. 이미 있는 글은 빼서 크기를 줄인다.
func inputs() ([]input, error) {
	ret, err := sampleInputs()
	if err != nil {
		return nil, err
	}
	seen := map[string]bool{}
	for _, i := range ret {
		seen[string(i.src)] = true
	}
	out, err := exec.Command("git", "ls-files", "-z", "*.md").Output()
	if err != nil {
		return nil, err
	}
	for p := range strings.SplitSeq(strings.TrimRight(string(out), "\x00"), "\x00") {
		src, err := os.ReadFile(p)
		if err != nil {
			return nil, err
		}
		if !seen[string(src)] {
			seen[string(src)] = true
			ret = append(ret, input{"file:" + p, src})
		}
	}
	return ret, nil
}

// value 는 표본의 글 값을 푼다(porting/samples/README.md 「값 적는 법」).
func value(raw json.RawMessage) ([]byte, error) {
	var s string
	if err := json.Unmarshal(raw, &s); err == nil {
		return []byte(s), nil
	}
	var o struct {
		Base64 *string              `json:"$base64"`
		Repeat [][2]json.RawMessage `json:"$repeat"`
	}
	if err := json.Unmarshal(raw, &o); err != nil {
		return nil, err
	}
	if o.Base64 != nil {
		return base64.StdEncoding.DecodeString(*o.Base64)
	}
	var b []byte
	for _, p := range o.Repeat {
		v, err := value(p[0])
		if err != nil {
			return nil, err
		}
		var n int
		if err := json.Unmarshal(p[1], &n); err != nil {
			return nil, err
		}
		b = append(b, bytes.Repeat(v, n)...)
	}
	return b, nil
}

func samples(in []input) []byte {
	var b bytes.Buffer
	for _, i := range in {
		fmt.Fprintf(&b, "%s\t%s", i.name, line(i.src))
		if strings.HasPrefix(i.name, "file:") || strings.HasPrefix(i.name, "edge:") {
			// porting/samples 에 없는 글은 함께 적는다. 문서는 고쳐지므로 그때의 글이다
			fmt.Fprintf(&b, "\t%s", base64.StdEncoding.EncodeToString(i.src))
		}
		b.WriteByte('\n')
	}
	return b.Bytes()
}

// pieces 는 고친 글에 끼우는 조각이다.
var pieces = []string{
	"*", "**", "_", "__", "~", "~~", "`", "``", "```", "~~~", "[", "]", "![", "](", "](/u \"t\")", "][", "][]",
	"[^1]", "[^1]: ", "[a]: /u 't'\n", "[a]", "(", ")", "<", ">", "<a href=\"x\">", "</a>", "<!--", "-->", "<?", "?>",
	"<![CDATA[", "]]>", "<!A", "<div>\n", "<script>", "</script>", "<a b='", "<https://a.b>", "<a@b.c>",
	"\n", "\n\n", "\r\n", "\t", " ", "  ", "    ", "  \n", "\\\n", "\\", "\\|", "|", "|-|-|\n",
	"| a | b |\n|:-:|--:|\n| `c\\|d` | e |\n", "-", "- ", "+ ", "1. ", "1) ", "10. ", "> ", ">", "# ", "###### ", " #",
	"===\n", "---\n", "***\n", ": ", ":   ", ":", "- [ ] ", "- [x] ", "- [X] ", "&amp;", "&#35;", "&#x1F600;", "&#0;", "&copy", "&", ";",
	"http://a.b/c?d=e&f", "www.a.com", "a@b.co", "{#id .c k=v}", "{", "}", "\"", "'", "=", "\x00", "\xff", "\xed\x95",
	"한글", "「글」", "é", "ẞ", "\u00a0", "\u3000", "\ufffd", "😀",
}

// fuzz 는 표본 입력을 자르고 섞고 조각을 끼운 글을 적는다. 같은 씨는 같은 글을 낸다.
func fuzz(seed uint64, n int, dir string) error {
	in, err := inputs()
	if err != nil {
		return err
	}
	r := rand.New(rand.NewPCG(seed, 1))
	cut := func(b []byte, most int) []byte {
		if len(b) == 0 {
			return nil
		}
		from := r.IntN(len(b))
		return b[from:min(len(b), from+1+r.IntN(most))]
	}
	var docs, hashes bytes.Buffer
	for range n {
		var b []byte
		if r.IntN(3) > 0 {
			b = append(b, cut(in[r.IntN(len(in))].src, 400)...)
		}
		for range 1 + r.IntN(24) {
			var p []byte
			switch r.IntN(8) {
			case 0:
				p = cut(in[r.IntN(len(in))].src, 60)
			case 1:
				p = cut(b, 30)
			default:
				p = []byte(pieces[r.IntN(len(pieces))])
			}
			at := len(b)
			if len(b) > 0 && r.IntN(3) > 0 {
				at = r.IntN(len(b) + 1)
			}
			b = bytes.Join([][]byte{b[:at], p, b[at:]}, nil)
			if len(b) > 1 && r.IntN(6) == 0 {
				at := r.IntN(len(b))
				b = append(b[:at], b[min(len(b), at+1+r.IntN(8)):]...)
			}
		}
		if err := writeDoc(&docs, b); err != nil {
			return err
		}
		fmt.Fprintln(&hashes, line(b))
	}
	if err := os.WriteFile(filepath.Join(dir, "in.bin"), docs.Bytes(), 0o644); err != nil {
		return err
	}
	w, err := os.Create(filepath.Join(dir, "go.txt"))
	if err != nil {
		return err
	}
	bw := bufio.NewWriter(w)
	if _, err := bw.Write(hashes.Bytes()); err != nil {
		return err
	}
	if err := bw.Flush(); err != nil {
		return err
	}
	return w.Close()
}
