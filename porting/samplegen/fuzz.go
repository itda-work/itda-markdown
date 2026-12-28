package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"math/rand/v2"
	"os"
	"path/filepath"
	"strings"

	"github.com/itda-work/itda-markdown/porting/rec"
)

// 임의로 고친 글의 표본. mdoc.Render 표본의 입력을 자르고 섞고 조각을 끼워 새 글을 만든다. 결과는 저장소 밖에만 적는다.

// fuzzPieces 는 고친 글에 끼우는 조각이다. goldmark 만의 문법은 goldmarkgen fuzz 가 보므로 mdoc 이 더한 문법을 많이 둔다.
var fuzzPieces = []string{
	"*", "**", "_", "~", "~~", "==", "`", "```\n", "~~~\n", "[", "]", "![", "](", "](a.png)", "](https://a.b/c.png \"제목\")", "[^1]", "\n[^1]: 각주\n", "[a]: /u\n",
	"<", ">", "<br>", "<br/>", "<sub>", "</sub>", "<u>", "</u>", "<kbd/>", "<span>", "<!-- 주석 -->", "\n<!-- pagebreak -->\n", "\n<div>글</div>\n",
	"\n", "\n\n", "\r\n", "\t", " ", "    ", "  \n", "\\\n", "\\", "|", "\n| a | b |\n|:-:|--:|\n| 낱말 | 12,000원 |\n", "\nTable: 캡션\n", "\n: 캡션\n", "\nFigure: 그림\n",
	"- ", "1. ", "10. ", "> ", "# ", "## 제목\n", "---\n", "- [ ] ", "- [x] ", "\n:::box\n", "\n:::\n", "\n::::columns\n", "\n:::column{width=40%}\n", "\n::::\n",
	"\n:::notes\n", "\n:::speaker\n", "\n::: {.speaker}\n", "\n    :::\n", "\n:::todos\n:::\n", ":::", ": ", "{.notes}", "{.page-break}", "{#가 .나 k=값}", "{-}", "{.unlisted}", "{", "}",
	"{width=40%}", "{.fit}", "{.left split=1:2}", "{.full .fill}", "{margin=1em padding-x=2mm}", "![](a.png){.fit}", "![left](b.png)", "[![](a.png)](/u)", "![v](https://youtu.be/dQw4w9WgXcQ)",
	"> [!NOTE]\n> ", "> [!TODO] 할 일\n> ", "[!tip]", "[TOC]", "\n[TOC]\n", "\\newpage", "\n\\newpage\n", "\n. . .\n", "$x^2$", "$", "$$", "\n$$\nx\n$$\n", "\\(", "\\)", "\\[", "\\]",
	"3~5명", "\n2026. 10. 14. 회의\n", "가. ", "□ ", "https://a.b/c가", "www.a.com", "a@b.co", "**\"인용\"**은", "&amp;", "&#35;", "\"", "'", "\x00", "\xff", "\xed\x95",
	"\n:::chart{type=bar}\n| 달 | 매출 | 비용 |\n|---|--:|--:|\n| 1월 | 10 | 3.5 |\n| 2월 | 1,200 | -4 |\n\nTable: 월별\n:::\n",
	"\n:::chart{type=line unit=% axis2=비용 unit2=원 ref=5 ref-label=목표}\n| 달 | 매출 | 비용 |\n|---|---|---|\n| 1월 | 10% | 3원 |\n| 2월 | - | 가 |\n:::\n",
	"\n:::chart{type=pie table=below}\n| 이름 | 몫 |\n|---|---|\n| 가 | 60 |\n| 나 | 40 |\n:::\n", "\n:::chart{type=scatter}\n| 점 | x | y |\n|---|---|---|\n| 가 | 1 | 2 |\n| 나 | 3 | 5 |\n:::\n",
	"\n:::chart\n", "\n::: {.chart type=stacked}\n", "{type=hbar labels=off}", "{type=donut}", "{type=area ref=3}", "{type=bubble}", "{type=x color=red}", "\n| 가 | 1 | 2 | 3 |\n", "\n| 나 | 0.0004 | 12% | — |\n",
	"\n:::kpi\n매출\n: 12억 원\n: ▲ 3%\n\n비용\n: 4억 원\n: ▼ 1%\n:::\n", "\n:::kpi\n| 이름 | 값 | 변화 |\n|:-:|:-:|:-:|\n| 매출 | 12억 | +3% |\n| 비용 | 4억 | -1% |\n:::\n", "\n:::kpi\n", "\n이익\n: 8억 원\n: 전년과 같음\n",
	"한글", "「글」", "é", "ſ", "\u212a", "\u00a0", "\u3000", "\u200b", "\ufffd", "😀", "👨\u200d👩\u200d👧",
}

// cmdFuzz 는 고친 글 n 개의 mdoc.Render·mdoc.Parse·mdoc.TableAt 표본을 out 에 적는다. 머리말과 폴더 기본값도 지어내 단다(fuzzmeta.go). 같은 씨는 같은 글을 낸다. Go 판이 죽은 글은 싣지 않고 센다.
func cmdFuzz(seed uint64, n int, out string) error {
	out, err := outsideRepo(out)
	if err != nil {
		return err
	}
	root, err := repoRoot()
	if err != nil {
		return err
	}
	b, err := os.ReadFile(filepath.Join(root, samplesDir, fnFileName("mdoc.Render")))
	if err != nil {
		return err
	}
	var docs []string
	var opts []json.RawMessage
	for l := range bytes.Lines(b) {
		var s sample
		if err := json.Unmarshal(l, &s); err != nil {
			return err
		}
		v, err := rec.ParseJSON(s.Args[0])
		if err != nil {
			return err
		}
		src, err := rec.Bytes(v)
		if err != nil {
			return err
		}
		if len(src) < 64<<10 {
			docs = append(docs, src)
		}
		if !bytes.Contains(s.Args[1], []byte(`"$calls"`)) {
			opts = append(opts, s.Args[1])
		}
	}
	r := rand.New(rand.NewPCG(seed, 1))
	meta := rand.New(rand.NewPCG(seed, 2))
	inputs := make([]input, 0, 2*n)
	for i := range n {
		src := fuzzFront(meta, fuzzDoc(r, docs))
		from := fmt.Sprintf("fuzz:%d/%d", seed, i)
		in, err := newInput("mdoc.Render", from, src)
		if err != nil {
			return err
		}
		opt, err := fuzzFolder(meta, opts[r.IntN(len(opts))])
		if err != nil {
			return err
		}
		in.Args = append(in.Args, opt)
		inputs = append(inputs, in)
		if i%8 == 0 { // 문서 모델은 글이 길어 여덟에 하나만
			in.Fn = "mdoc.Parse"
			inputs = append(inputs, in)
		}
		if strings.Contains(src, "|") {
			in, err := newInput("mdoc.TableAt", from, src, 1+r.IntN(2+strings.Count(src, "\n")))
			if err != nil {
				return err
			}
			inputs = append(inputs, in)
		}
	}
	return writeInputs(inputs, out)
}

// writeInputs 는 입력마다 Go 판을 불러 표본을 out 에 적는다. Go 판이 죽은 글은 싣지 않고 센다.
func writeInputs(inputs []input, out string) error {
	lines := make([][]byte, len(inputs))
	dead := make([]error, len(inputs))
	err := each(len(inputs), func(r *replayer, i int) error {
		in := inputs[i]
		_, res, err := r.call(in.Fn, in.Args, in.Calls)
		if err != nil {
			dead[i] = fmt.Errorf("%s (%s): %w", in.Fn, in.From, err)
			return nil
		}
		s := sample{ID: rec.Key(in.Fn, in.Args, in.Calls), From: []string{in.From}, Args: in.Args, Calls: in.Calls, Out: res}
		lines[i] = s.append(nil)
		return nil
	})
	if err != nil {
		return err
	}
	files := map[string][]byte{}
	count := map[string]int{}
	deep := 0
	for i, l := range lines {
		if dead[i] != nil {
			fmt.Println("Go 판이 죽음:", dead[i])
			continue
		}
		if jsonDepth(l) > maxJSONDepth {
			deep++
			continue
		}
		files[inputs[i].Fn] = append(files[inputs[i].Fn], l...)
		count[inputs[i].Fn]++
	}
	if err := os.MkdirAll(out, 0o755); err != nil {
		return err
	}
	for _, fn := range sortedKeys(files) {
		if err := writeFile(out, fnFileName(fn), files[fn]); err != nil {
			return err
		}
		fmt.Printf("%s: %d개\n", fn, count[fn])
	}
	if deep > 0 {
		fmt.Printf("노드가 너무 깊이 겹쳐 뺀 표본: %d개\n", deep)
	}
	return nil
}

// maxJSONDepth 는 표본을 읽는 쪽(serde_json 은 128)이 받는 겹침보다 조금 얕다. 문서 모델은 블록 하나에 두 겹이다.
const maxJSONDepth = 120

func jsonDepth(b []byte) int {
	depth, most, str := 0, 0, false
	for i := 0; i < len(b); i++ {
		switch c := b[i]; {
		case str && c == '\\':
			i++
		case c == '"':
			str = !str
		case str:
		case c == '{' || c == '[':
			depth++
			most = max(most, depth)
		case c == '}' || c == ']':
			depth--
		}
	}
	return most
}

func fuzzDoc(r *rand.Rand, docs []string) string {
	cut := func(s string, most int) string {
		if s == "" {
			return ""
		}
		from := r.IntN(len(s))
		return s[from:min(len(s), from+1+r.IntN(most))]
	}
	doc := func() string { return docs[r.IntN(len(docs))] }
	var s string
	switch r.IntN(4) {
	case 0:
	case 1:
		s = cut(doc(), 600)
	default:
		if s = doc(); len(s) > 1500 {
			s = cut(s, 1500)
		}
	}
	for range 1 + r.IntN(12) {
		var p string
		switch r.IntN(8) {
		case 0:
			p = cut(doc(), 80)
		case 1:
			p = cut(s, 40)
		default:
			p = fuzzPieces[r.IntN(len(fuzzPieces))]
		}
		at := len(s)
		if s != "" && r.IntN(4) > 0 {
			at = r.IntN(len(s) + 1)
			if r.IntN(2) == 0 { // 줄 머리에 — 블록 문법은 거기서만 산다
				at = strings.LastIndexByte(s[:at], '\n') + 1
			}
		}
		s = s[:at] + p + s[at:]
		if len(s) > 1 && r.IntN(6) == 0 {
			at := r.IntN(len(s))
			s = s[:at] + s[min(len(s), at+1+r.IntN(8)):]
		}
	}
	return s
}
