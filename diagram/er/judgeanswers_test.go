package er

import (
	"testing"

	"github.com/itda-work/itda-markdown/diagram/policytest"
)

// judgeAnswers 는 판정기 시험의 원문을 정답(porting/judge/er.jsonl)과 견줄 함수와 마칠 함수다.
func judgeAnswers(t *testing.T) (answer func(string), done func()) {
	a := policytest.NewJudgeAnswers("er")
	return func(src string) {
		c, issues, err := Parse(src)
		if err != nil {
			a.Add(t, src, "", "", nil, err)
			return
		}
		a.Add(t, src, summary(c), c.FMCaption, issues, nil)
	}, func() { a.Done(t) }
}
