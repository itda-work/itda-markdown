// spotgen 은 Go 판의 자리 찾기 함수(mdoc 의 NotesAt·InsertSpotAt 등)를 글의 모든 줄에서 불러 Rust 판의 정답을 만든다(README.md).
package main

import (
	"bytes"
	"encoding/base64"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"math/rand/v2"
	"os"
	"path/filepath"
	"runtime"
	"runtime/debug"
	"slices"
	"strconv"
	"strings"
	"sync"

	"github.com/itda-work/itda-markdown/porting/rec"
)

const usage = `쓰는 법: go run ./porting/spotgen <명령>
  make                 porting/spotgen/samples.tsv 를 다시 만든다(몇 분)
  check [all]          지금 Go 판의 결과를 samples.tsv 와 견준다. all 이 없으면 큰 글은 건너뛴다
  show <파일>           파일 하나의 결과를 모두 낸다
  fuzz <씨> <수> <폴더>  고친 글을 만들어 <폴더>/in.bin 과 정답 지문 <폴더>/go.txt 를 적는다`

const (
	samplesDir  = "porting/samples"
	samplesPath = "porting/spotgen/samples.tsv"
	// heavy 는 (줄 수 × 바이트 수)의 문턱이다. 넘는 글은 변형을 만들지 않고, 평소의 견주기에서 뺀다 — 줄마다 글 전체를 다시
	// 파싱하므로 드는 시간이 이 값에 비례한다.
	heavy = 100_000
)

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func run(args []string) error {
	switch {
	case len(args) == 1 && args[0] == "make":
		in, err := inputs()
		if err != nil {
			return err
		}
		return os.WriteFile(samplesPath, []byte(strings.Join(rows(in, true), "\n")+"\n"), 0o644)
	case len(args) == 1 && args[0] == "check":
		return check(false)
	case len(args) == 2 && args[0] == "check" && args[1] == "all":
		return check(true)
	case len(args) == 2 && args[0] == "show":
		src, err := os.ReadFile(args[1])
		if err != nil {
			return err
		}
		s, ok := dump(src, runtime.GOMAXPROCS(0))
		if !ok {
			return fmt.Errorf("Go 판이 죽는 글이다")
		}
		_, err = os.Stdout.WriteString(s)
		return err
	case len(args) == 4 && args[0] == "fuzz":
		seed, err := strconv.ParseUint(args[1], 10, 64)
		if err != nil {
			return err
		}
		n, err := strconv.Atoi(args[2])
		if err != nil {
			return err
		}
		return fuzz(seed, n, args[3])
	}
	return fmt.Errorf("%s", usage)
}

type input struct {
	name string // 표본의 `함수/id` 또는 `edge:번호`
	src  string
}

// inputFuncs 는 글(args[0])을 거둘 표본이다.
var inputFuncs = []string{
	"Render", "Parse", "InsertSpotAt", "InsertFitsAt", "NotesAt", "NoteSlotAt", "ReplaceFitsAt", "TopBlockAt", "TableAt", "TabBlockAt", "TabPasteSpot",
}

// inputs 는 표본의 서로 다른 글과 경계의 글(edges)이다.
func inputs() ([]input, error) {
	var ret []input
	seen := map[string]bool{}
	add := func(name, src string) {
		if !seen[src] {
			seen[src] = true
			ret = append(ret, input{name, src})
		}
	}
	for _, fn := range inputFuncs {
		fn = "mdoc." + fn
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
			v, err := rec.ParseJSON(s.Args[0])
			if err != nil {
				return nil, fmt.Errorf("%s/%s: %w", fn, s.ID, err)
			}
			src := ""
			if v != nil { // 없는 글(nil)은 빈 글이다
				if src, err = rec.Bytes(v); err != nil {
					return nil, fmt.Errorf("%s/%s: %w", fn, s.ID, err)
				}
			}
			add(fn+"/"+s.ID, src)
		}
	}
	for i, src := range edges {
		add(fmt.Sprintf("edge:%d", i), src)
	}
	return ret, nil
}

func isHeavy(src string) bool { return (strings.Count(src, "\n")+1)*len(src) > heavy }

// variants 는 글과 그 변형이다 — 그대로, 줄 끝을 CRLF 로, 끝 줄바꿈을 모두 떼고, 머리말을 앞에.
func variants(src string) []string {
	lf := strings.ReplaceAll(src, "\r\n", "\n")
	return []string{src, strings.ReplaceAll(lf, "\n", "\r\n"), strings.TrimRight(src, "\r\n"), "---\ntitle: t\n---\n" + src}
}

// rows 는 글마다 한 줄 — 이름, 변형마다의 지문, 표본에 없는 글이면 그 글(base64). all 이 거짓이면 큰 글의 지문은 비운다.
func rows(in []input, all bool) []string {
	// 살아 있는 것은 적고 버리는 것은 많아, 그대로 두면 메모리 정리가 하는 일보다 오래 걸린다. 덜 정리하되 1GB 에 가까워지면 다시 자주 한다
	defer debug.SetGCPercent(debug.SetGCPercent(400))
	defer debug.SetMemoryLimit(debug.SetMemoryLimit(1 << 30))
	ret := make([]string, len(in))
	cpus := runtime.GOMAXPROCS(0)
	big := make([]string, len(in)) // 큰 글은 하나씩, 그 줄들을 나눠 부른다
	for i := range in {
		if all && isHeavy(in[i].src) {
			big[i] = hash(in[i].src, cpus)
		}
	}
	// 변형하면 같아지는 글이 많다(줄바꿈이 없는 글 등) — 서로 다른 글마다 한 번만 부른다
	var texts []string
	at := map[string]int{}
	for i := range in {
		if isHeavy(in[i].src) {
			continue
		}
		for _, v := range variants(in[i].src) {
			if _, ok := at[v]; !ok {
				at[v] = len(texts)
				texts = append(texts, v)
			}
		}
	}
	hashes := make([]string, len(texts))
	each(len(texts), cpus, func(i int) { hashes[i] = hash(texts[i], 1) })
	for i := range in {
		f := []string{in[i].name}
		if isHeavy(in[i].src) {
			f = append(f, big[i], "-", "-", "-")
		} else {
			for _, v := range variants(in[i].src) {
				f = append(f, hashes[at[v]])
			}
		}
		if strings.HasPrefix(in[i].name, "edge:") {
			f = append(f, base64.StdEncoding.EncodeToString([]byte(in[i].src)))
		}
		ret[i] = strings.Join(f, "\t")
	}
	return ret
}

// each 는 0..n 을 workers 개로 나눠 부른다.
func each(n, workers int, f func(int)) {
	next := make(chan int)
	var wg sync.WaitGroup
	for range workers {
		wg.Go(func() {
			for i := range next {
				f(i)
			}
		})
	}
	for i := range n {
		next <- i
	}
	close(next)
	wg.Wait()
}

func check(all bool) error {
	b, err := os.ReadFile(samplesPath)
	if err != nil {
		return err
	}
	in, err := inputs()
	if err != nil {
		return err
	}
	want := strings.Split(strings.TrimSuffix(string(b), "\n"), "\n")
	got := rows(in, all)
	if len(want) != len(got) {
		return fmt.Errorf("%s 의 글이 %d개, 지금은 %d개 — just spot-samples 로 다시 만든다", samplesPath, len(want), len(got))
	}
	for i := range want {
		w := strings.Split(want[i], "\t")
		if !all && len(w) > 2 && w[2] == "-" {
			w[1] = ""
		}
		if strings.Join(w, "\t") != got[i] {
			return fmt.Errorf("%s: %s 가 지금 Go 판과 다름 — just spot-samples 로 다시 만들고 바뀐 줄을 본다", samplesPath, in[i].name)
		}
	}
	return nil
}

// pieces 는 고친 글에 끼우는 조각이다.
var pieces = []string{
	"[^a]: ", "[^a]:", "[^b]: 글\n", "[^a]", "\n[^a]:\n    ", "[a]: /u\n", ":::notes\n", ":::speaker\n", "::: {.notes}\n", ":::box\n", ":::chart\n",
	":::chart{type=bar}\n", ":::\n", ":::", "::::\n", "| a | b |\n|---|--:|\n| x | 1 |\n", "| a |\n|---|\n", "| y |\n", "Table: 캡\n", "Table: ", ": 캡\n", ": ",
	":", "<!-- itda-data -->\n", "<!-- a\n", "-->\n", "<div>\n", "</div>\n", "```\n", "```", "~~~\n", "$$\n", "$$", "- ", "  - ", "1. ", "> ", ">", "# 제목\n", "---\n",
	"---\nt: 1\n---\n", "===\n", "\n", "\n\n", "\n\n\n", "\r\n", "\r", " ", "  ", "   ", "    ", "\t", "\\", "|", "a\tb\nc\td\n", "\t\t\n", "글", "가나 다", "😀", "\u00a0", "\u3000", "\v",
	"\f", "\x00", "\xff", "\xed\x95", "\ufeff", "*", "`", "[TOC]\n", "***\n", "용어\n: 정의\n", "x\n",
	"\"", "\"\"", "\t\"", "\"\t", "\"\n", "a\t\"x\ty\"\nc\td\n", "a\t\"x\ny\"\nc\td\n",
}

// fuzz 는 표본의 글을 자르고 조각을 끼운 글을 적는다. 같은 씨는 같은 글을 낸다.
func fuzz(seed uint64, n int, dir string) error {
	in, err := inputs()
	if err != nil {
		return err
	}
	r := rand.New(rand.NewPCG(seed, 1))
	docs := make([]string, n)
	for i := range docs {
		var b []byte
		if r.IntN(3) > 0 { // 줄 머리에서 자른 표본 한 토막
			src := in[r.IntN(len(in))].src
			from := 0
			if len(src) > 0 {
				from = strings.LastIndexByte(src[:r.IntN(len(src))], '\n') + 1
			}
			b = []byte(src[from:min(len(src), from+1+r.IntN(300))])
		}
		for range 1 + r.IntN(16) {
			p := pieces[r.IntN(len(pieces))]
			at := len(b)
			if r.IntN(3) > 0 {
				at = r.IntN(len(b) + 1)
				if r.IntN(2) > 0 {
					at = bytes.LastIndexByte(b[:at], '\n') + 1
				}
			}
			b = slices.Insert(b, at, []byte(p)...)
			if r.IntN(8) == 0 {
				at := r.IntN(len(b))
				b = slices.Delete(b, at, min(len(b), at+1+r.IntN(8)))
			}
		}
		docs[i] = string(b)
	}
	hashes := make([]string, n)
	each(n, runtime.GOMAXPROCS(0), func(i int) { hashes[i] = hash(docs[i], 1) })
	var bin []byte
	for _, d := range docs {
		bin = binary.LittleEndian.AppendUint32(bin, uint32(len(d)))
		bin = append(bin, d...)
	}
	if err := os.WriteFile(filepath.Join(dir, "in.bin"), bin, 0o644); err != nil {
		return err
	}
	return os.WriteFile(filepath.Join(dir, "go.txt"), []byte(strings.Join(hashes, "\n")+"\n"), 0o644)
}
