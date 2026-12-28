package classdiag

import (
	"testing"

	"github.com/itda-work/itda-markdown/diagram/policytest"
)

// judgeAnswers 는 판정기 시험의 원문을 정답(porting/judge/classdiag.jsonl)과 견줄 함수와 마칠 함수다.
func judgeAnswers(t *testing.T) (answer func(string), done func()) {
	a := policytest.NewJudgeAnswers("classdiag")
	answer = func(src string) {
		c, issues, err := Parse(src)
		if err != nil {
			a.Add(t, src, "", "", nil, err)
			return
		}
		// 가시성은 표시 글의 첫 글자에 있다. Rust 읽개는 따로 두지 않는다
		for _, cl := range c.Classes {
			for _, ms := range [][]member{cl.Attrs, cl.Methods} {
				for i := range ms {
					ms[i].Vis = 0
				}
			}
		}
		a.Add(t, src, summary(c), c.FMCaption, issues, nil)
	}
	return answer, func() {
		a.AddReads(t, answer)
		a.Done(t)
	}
}
