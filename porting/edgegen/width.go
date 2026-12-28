package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"math/rand"
	"os/exec"

	"github.com/mattn/go-runewidth"
)

// clusterChars 는 글자 묶음의 규칙(UAX #29 GB3–GB13)이 가르는 갈래마다의 글자다.
var clusterChars = []rune{
	'\r', '\n', 0x01, 0x200b, // 줄 끝·제어
	0x1112, 0x1161, 0x11ab, 0xac00, 0xac01, // 자모 L·V·T, 음절 LV·LVT
	0x0300, 0x036f, 0x200c, 0xfe0f, 0x1f3fb, // Extend
	0x200d, 0x0903, 0x0600, // ZWJ·SpacingMark·Prepend
	0x1f1f0, 0x1f1ff, // 국기 글자
	0x1f468, 0x2764, 0xa9, // 그림 글자
	0x0915, 0x0937, 0x094d, 0x093c, // 인도 자음·연결자·붙는 글자
	'a', '가', 0x3000, 0x4e00, 0xff21, 0x2460, // 그 밖(너비 1·2)
}

// addClusters 는 text-width 크레이트가 옮긴 두 함수 — go-runewidth 의 StringWidth 와 uax29 의 글자 묶음 — 의 표본이다.
func addClusters(s *set, root string) error {
	var texts []string
	for _, a := range clusterChars {
		for _, b := range clusterChars {
			texts = append(texts, string([]rune{a, b}))
		}
	}
	rng := rand.New(rand.NewSource(29))
	for range 3000 {
		r := make([]rune, 3+rng.Intn(8))
		for i := range r {
			r[i] = clusterChars[rng.Intn(len(clusterChars))]
		}
		texts = append(texts, string(r))
	}
	// uax29 는 go.mod 의 간접 의존이라 이 패키지가 바로 부르지 않는다
	in, err := json.Marshal(texts)
	if err != nil {
		return err
	}
	cmd := exec.Command("go", "run", "porting/edgegen/clusters.go")
	cmd.Dir, cmd.Stdin = root, bytes.NewReader(in)
	var stderr bytes.Buffer
	cmd.Stderr = &stderr
	b, err := cmd.Output()
	if err != nil {
		return fmt.Errorf("clusters.go: %w\n%s", err, stderr.Bytes())
	}
	var clusters [][]string
	if err := json.Unmarshal(b, &clusters); err != nil {
		return fmt.Errorf("clusters.go: %w", err)
	}
	if len(clusters) != len(texts) {
		return fmt.Errorf("clusters.go: 글 %d개에 답이 %d개", len(texts), len(clusters))
	}
	cond := &runewidth.Condition{EastAsianWidth: false} // mdoc/table.go 와 같다
	for i, t := range texts {
		s.add("uax29.Graphemes", "cluster", []any{t}, []any{clusters[i]})
		s.add("runewidth.StringWidth", "cluster", []any{t}, []any{cond.StringWidth(t)})
	}
	return nil
}
