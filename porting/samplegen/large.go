package main

import (
	"encoding/json"
	"fmt"
	"math"
	"math/rand/v2"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	"github.com/itda-work/itda-markdown/mdoc"
)

// 큰 글의 표본. 저장소의 표본은 입력을 64KB 까지만 담으므로, 그보다 큰 글은 저장소 밖에 만들어 견준다.

const (
	largeMin = 64 << 10
	largeMax = 1 << 20
)

// cmdLarge 는 저장소의 문서를 임의로 골라 이어 붙인 글 n 개(64KB~1MB)의 mdoc.Render·mdoc.Parse·mdoc.TableAt 표본을 out 에 적는다. 둘에 하나는
// 조각을 끼워 고친다. 같은 씨는 같은 글을 낸다.
func cmdLarge(seed uint64, n int, out string) error {
	out, err := outsideRepo(out)
	if err != nil {
		return err
	}
	root, err := repoRoot()
	if err != nil {
		return err
	}
	files, err := trackedFiles(root, "*.md")
	if err != nil {
		return err
	}
	var docs []string
	for _, f := range files {
		b, err := os.ReadFile(filepath.Join(root, f))
		if err != nil {
			return err
		}
		docs = append(docs, strings.TrimRight(dropFront(string(b)), "\n")+"\n\n")
	}
	r := rand.New(rand.NewPCG(seed, 3))
	var inputs []input
	for i := range n {
		size := int(math.Exp(math.Log(largeMin) + r.Float64()*(math.Log(largeMax)-math.Log(largeMin))))
		var b strings.Builder
		for b.Len() < size {
			b.WriteString(docs[r.IntN(len(docs))])
		}
		src := b.String()
		if i%2 == 1 {
			for range 1 + r.IntN(40) {
				at := r.IntN(len(src))
				src = src[:at] + fuzzPieces[r.IntN(len(fuzzPieces))] + src[at:]
			}
		}
		from := fmt.Sprintf("large:%d/%d", seed, i)
		opt := map[string]bool{"Speaker": r.IntN(2) == 0, "DropNotes": r.IntN(4) == 0, "NoMath": r.IntN(4) == 0, "RequireFigureDesc": r.IntN(4) == 0}
		o, err := json.Marshal(opt)
		if err != nil {
			return err
		}
		fns := []string{"mdoc.Render"}
		if i%4 == 0 {
			fns = append(fns, "mdoc.Parse")
		}
		for _, fn := range fns {
			in, err := newInput(fn, from, src)
			if err != nil {
				return err
			}
			in.Args = append(in.Args, o)
			inputs = append(inputs, in)
		}
		in, err := newInput("mdoc.TableAt", from, src, 1+r.IntN(1+strings.Count(src, "\n")))
		if err != nil {
			return err
		}
		inputs = append(inputs, in)
	}
	return writeInputs(inputs, out)
}

// cmdBench 는 파일을 되풀이해 렌더하고 첫 시간과 가장 짧은 시간을 낸다. 다시 그릴 때는 그림·수식의 기억한 결과를 쓴다.
func cmdBench(path, secs string) error {
	src, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	sec, err := strconv.ParseFloat(secs, 64)
	if err != nil {
		return err
	}
	var first, best time.Duration
	for n, start := 0, time.Now(); n < 3 || time.Since(start).Seconds() < sec; n++ {
		t := time.Now()
		if _, err := mdoc.Render(src, mdoc.Options{}); err != nil {
			return err
		}
		d := time.Since(t)
		if n == 0 {
			first, best = d, d
		}
		best = min(best, d)
	}
	fmt.Println(first.Nanoseconds(), best.Nanoseconds())
	return nil
}

func dropFront(s string) string {
	if rest, ok := strings.CutPrefix(s, "---\n"); ok {
		if _, body, ok := strings.Cut(rest, "\n---\n"); ok {
			return body
		}
	}
	return s
}
