package state

import (
	"strings"
	"testing"

	"github.com/itda-work/itda-markdown/diagram/policytest"
)

// judgeAnswers 는 판정기 시험의 원문을 정답(porting/judge/state.jsonl)과 견줄 함수와 마칠 함수다.
func judgeAnswers(t *testing.T) (answer func(string), done func()) {
	a := policytest.NewJudgeAnswers("state")
	answer = func(src string) {
		c, issues, err := Parse(src)
		if err != nil {
			a.Add(t, src, "", "", nil, err)
			return
		}
		a.Add(t, src, bars.Replace(summary(c)), c.FMCaption, issues, nil)
	}
	return answer, func() {
		a.AddReads(t, answer)
		a.Done(t)
	}
}

// bars 는 갈래와 합류를 한 이름으로 적는다 — 같은 막대로 그리고, Rust 읽개는 둘을 가르지 않는다.
var bars = strings.NewReplacer("(fork)", "(막대)", "(join)", "(막대)")
