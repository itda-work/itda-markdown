package policytest

import (
	"bytes"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"testing"
	"unicode"
	"unicode/utf8"

	"github.com/itda-work/itda-markdown/diagram"
)

// JudgeAnswers 는 판정기 시험(TestJudgeBoundaryProperties)이 만든 원문에서 경계마다 몇 개씩 고르고 AddReads 의 원문을 더해, 읽개의 답을 porting/judge 의
// 정답과 견준다. Rust 읽개도 그 정답과 견준다(crates/diagram/src/judge.rs) — Rust 에는 판정기가 없다.
// 환경 변수 ITDA_JUDGE_ANSWERS 가 make 면 정답을 다시 적고, 있는 폴더면 고르지 않은 원문까지 모두 그 폴더에 적는다.
type JudgeAnswers struct {
	kind, to string
	all      bool
	n        int
	seen     map[string]int
	out      bytes.Buffer
}

// judgeAnswer 는 정답 한 줄이다. 거부한 원문은 Line·Msg 만, 받은 원문은 나머지만 있다.
type judgeAnswer struct {
	Src     string          `json:"src"`
	Line    int             `json:"line,omitempty"`
	Msg     string          `json:"msg,omitempty"`
	Value   string          `json:"value,omitempty"`
	Caption string          `json:"caption,omitempty"`
	Issues  []diagram.Issue `json:"issues,omitempty"`
}

func NewJudgeAnswers(kind string) *JudgeAnswers {
	a := &JudgeAnswers{kind: kind, to: os.Getenv("ITDA_JUDGE_ANSWERS"), seen: map[string]int{}}
	a.all = a.to != "" && a.to != "make"
	return a
}

var (
	judgeQuoted = regexp.MustCompile("(?s)“.*”|\\(.*\\)|`.*`|\"[^\"]*\"|U\\+[0-9A-F]+|[0-9]+| \\S+ 를? ") // 문구에 옮겨 적은 원문
	judgeToken  = regexp.MustCompile(`#[^\s;#]{0,12};|[A-Za-z]+|[!-/:-@\[-` + "`" + `{-~ \t\n]{2}`)
)

// features 는 원문이 겨눈 경계의 이름이다 — 엔티티, 낱말, 이웃한 기호 둘, 한글 밖의 글자, 거부 문구의 꼴.
func (a *JudgeAnswers) features(src, msg string) []string {
	fs := judgeToken.FindAllString(src, -1)
	for _, r := range src {
		if r >= 0x80 && !unicode.Is(unicode.Hangul, r) {
			fs = append(fs, string(r))
		}
	}
	for i, f := range fs {
		fs[i] = map[bool]string{true: "받음 ", false: "거부 "}[msg == ""] + f
	}
	return append(fs, "문구 "+judgeQuoted.ReplaceAllString(msg, "·"))
}

// Add 는 원문 하나와 읽개의 답을 넣는다. value 는 받은 원문의 값(summary)이다.
func (a *JudgeAnswers) Add(t *testing.T, src, value, caption string, issues []diagram.Issue, err error) {
	t.Helper()
	if !utf8.ValidString(src) {
		t.Fatalf("UTF-8 이 아닌 원문 %q", src)
	}
	ans := judgeAnswer{Src: src, Value: value, Caption: caption, Issues: issues}
	if err != nil {
		var de *diagram.Error
		if !errors.As(err, &de) {
			t.Fatalf("오류가 *Error 가 아님: %v", err)
		}
		ans = judgeAnswer{Src: src, Line: de.Line, Msg: de.Msg}
	}
	pick, limit := a.all, 6
	if ans.Msg != "" {
		limit = 2 // 거부하는 원문이 훨씬 많다
	}
	for _, f := range a.features(src, ans.Msg) {
		if a.seen[f] < limit {
			pick = true
		}
	}
	if !pick {
		return
	}
	for _, f := range a.features(src, ans.Msg) {
		a.seen[f]++
	}
	a.n++
	enc := json.NewEncoder(&a.out)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(ans); err != nil {
		t.Fatal(err)
	}
}

// AddReads 는 읽개만 부르는 시험의 원문(porting/edgegen/reads.go)을 고르지 않고 모두 넣는다. 원문은 경계 표본에서 읽는다 — 그 시험이
// 보는 값 가운데 SVG 에 드러나지 않는 것은 이 답이 붙든다.
func (a *JudgeAnswers) AddReads(t *testing.T, answer func(src string)) {
	t.Helper()
	b, err := os.ReadFile(filepath.Join("..", "..", "porting", "edges", "diagram-"+a.kind+".Render.jsonl"))
	if err != nil {
		t.Fatal(err)
	}
	all, n := a.all, 0
	a.all = true
	for line := range strings.Lines(string(b)) {
		var s struct{ From, Args []string }
		if !strings.Contains(line, `"from":["edge:read:`) {
			continue
		}
		if err := json.Unmarshal([]byte(line), &s); err != nil {
			t.Fatal(err)
		}
		answer(s.Args[0])
		n++
	}
	a.all = all
	if n == 0 {
		t.Fatalf("%s: 읽개만 부르는 시험의 원문이 경계 표본에 없음", a.kind)
	}
}

// Done 은 모은 답을 정답과 견주거나 적는다.
func (a *JudgeAnswers) Done(t *testing.T) {
	t.Helper()
	path := filepath.Join("..", "..", "porting", "judge", a.kind+".jsonl")
	if a.all {
		path = filepath.Join(a.to, a.kind+".jsonl")
	}
	if a.to != "" {
		if err := os.WriteFile(path, a.out.Bytes(), 0o644); err != nil {
			t.Fatal(err)
		}
		t.Logf("%s: 답 %d개", path, a.n)
		return
	}
	want, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if bytes.Equal(want, a.out.Bytes()) {
		return
	}
	w, g := strings.Split(string(want), "\n"), strings.Split(a.out.String(), "\n")
	i := 0
	for i < min(len(w), len(g))-1 && w[i] == g[i] {
		i++
	}
	t.Errorf("%s:%d 이 지금 답과 다름 — just judge 로 다시 만든다\n정답 %s\n지금 %s", path, i+1, w[i], g[i])
}
