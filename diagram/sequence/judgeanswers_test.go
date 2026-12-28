package sequence

import (
	"fmt"
	"strings"
	"testing"

	"github.com/itda-work/itda-markdown/diagram/policytest"
)

// judgeAnswers 는 판정기 시험의 원문을 정답(porting/judge/sequence.jsonl)과 견줄 함수와 마칠 함수다.
func judgeAnswers(t *testing.T) (answer func(string), done func()) {
	a := policytest.NewJudgeAnswers("sequence")
	answer = func(src string) {
		c, issues, err := Parse(src)
		if err != nil {
			a.Add(t, src, "", "", nil, err)
			return
		}
		a.Add(t, src, summary(c), c.FMCaption, issues, nil)
	}
	return answer, func() {
		a.AddReads(t, answer)
		a.Done(t)
	}
}

// summary 는 읽은 그림을 글로 줄인다 — 참여자(ID"이름"(actor)@무리) · 무리 · 사건 · 제목과 접근성.
func summary(c *chart) string {
	var b strings.Builder
	for _, a := range c.Actors {
		b.WriteString(" " + a.ID + `"` + a.Name + `"`)
		if a.Actor {
			b.WriteString("(actor)")
		}
		if a.Box >= 0 {
			fmt.Fprintf(&b, "@%d", a.Box)
		}
	}
	b.WriteString(" |")
	for _, x := range c.Boxes {
		b.WriteString(` "` + x.Name + `"`)
	}
	b.WriteString(" |")
	for _, ev := range c.Events {
		switch ev.kind {
		case evMessage:
			line, both := "-", ""
			if ev.ar.Dotted {
				line = "--"
			}
			if ev.ar.Both {
				both = "<"
			}
			fmt.Fprintf(&b, ` %s%s%s%c%s"%s"`, ev.from, both, line, ev.ar.Head, ev.to, ev.text)
		case evNote:
			fmt.Fprintf(&b, ` 메모%d %s,%s"%s"`, ev.placement, ev.from, ev.over2, ev.text)
		case evActiveStart:
			b.WriteString(" +" + ev.from)
		case evActiveEnd:
			b.WriteString(" -" + ev.from)
		case evAutonumber:
			if ev.numOff {
				b.WriteString(" 번호 끔")
			} else {
				fmt.Fprintf(&b, " 번호 %d %d", int(ev.numStart), int(ev.numStep))
			}
		case evBlockStart:
			fmt.Fprintf(&b, ` %s"%s"{`, blockName[ev.block], ev.text)
		case evBlockElse:
			fmt.Fprintf(&b, ` }"%s"{`, ev.text)
		case evBlockEnd:
			b.WriteString(" }")
		}
	}
	fmt.Fprintf(&b, ` | "%s" acc=%s/%s`, c.Title, c.AccTitle, c.AccDescr)
	return b.String()
}
