package main

import (
	"cmp"
	"fmt"
	"math"
	"slices"
	"sort"
	"strings"

	"github.com/itda-work/itda-markdown/diagram"
	"github.com/itda-work/itda-markdown/diagram/classdiag"
	"github.com/itda-work/itda-markdown/diagram/er"
	"github.com/itda-work/itda-markdown/diagram/flowchart"
	"github.com/itda-work/itda-markdown/diagram/gantt"
	"github.com/itda-work/itda-markdown/diagram/sequence"
	"github.com/itda-work/itda-markdown/diagram/state"
	"github.com/itda-work/itda-markdown/diagram/timeline"
)

// addNumbers 는 그림의 글·수 함수에 유한하지 않은 수와 경계의 수를 넣은 표본이다. 음수 너비는 Go 판이 panic 해서 표본이 없다.
func addNumbers(s *set) {
	inf, zero := math.Inf(1), 0.0
	for _, src := range []string{"", " ", "a b c", "가나 다\n라  마", "가나다라마바사 abc", "x\n\ny"} {
		for _, w := range []float64{math.NaN(), inf, 0, -zero, 0.5, 1e-300, 13.72, 14, 1e308} {
			s.add("diagram.WrapLabel", "wrap-number", []any{src, w}, []any{diagram.WrapLabel(src, w)})
		}
	}
	for _, v := range append([]float64{math.NaN(), inf, -inf, 1.7e308, -1.7e308, 0, -zero, 0.04, -0.04, 0.05, -0.05, 0.25, 0.35, 2.5, -2.5, 1e15, 123456789.05, 1e21, 5e-324}, tieFloats...) {
		s.add("diagram.F1", "number", []any{v}, []any{diagram.F1(v)})
	}
}

// wrapCase 는 줄바꿈 너비 하나다. src 의 `§` 자리에 라벨을 넣으면 SVG 의 한 줄이 show 의 `§` 자리에 라벨을 넣은 글이 된다.
type wrapCase struct{ kind, name, src, show string }

// wrapCases 에는 diagram.WrapLabel 에 주는 너비가 모두 있다. 순서도 무리 이름의 아래 끝(100)만 없다 — 띠가 언제나 참여자 칸(150)보다
// 넓어 닿지 않는다.
var wrapCases = []wrapCase{
	{"flowchart", "노드", "flowchart TD\nA[§]", "§"},
	{"flowchart", "화살표 글", "flowchart TD\nA -->|§| B", "§"},
	{"flowchart", "묶음 제목(세로)", "flowchart TD\nsubgraph s [§]\nA\nend", "§"},
	{"flowchart", "묶음 제목(가로)", "flowchart LR\nsubgraph s [§]\nA --> B\nend", "§"},
	{"flowchart", "묶음 제목(가로, 가장 좁음)", "flowchart LR\nsubgraph s [§]\nA[1]\nend", "§"},
	{"timeline", "시기", "timeline\n§ : 사건", "§"},
	{"timeline", "사건", "timeline\n2026 : §", "§"},
	{"timeline", "구역(시기 하나)", "timeline\nsection §\n1 : a", "§"},
	{"timeline", "구역(시기 둘)", "timeline\nsection §\n1 : a\n2 : b", "§"},
	{"sequence", "참여자", "sequenceDiagram\nparticipant A as §\nA->>A: x", "§"},
	{"sequence", "메시지", "sequenceDiagram\nA->>B: §", "§"},
	{"sequence", "자기 메시지", "sequenceDiagram\nA->>A: §", "§"},
	{"sequence", "메모", "sequenceDiagram\nA->>B: x\nNote over A: §", "§"},
	{"sequence", "옆 메모", "sequenceDiagram\nA->>B: x\nNote right of A: §", "§"},
	{"sequence", "조건 글", "sequenceDiagram\nloop §\nA->>B: x\nend", "[§]"},
	{"sequence", "무리(하나)", "sequenceDiagram\nbox §\nparticipant A\nend\nA->>A: x", "§"},
	{"sequence", "무리(둘)", "sequenceDiagram\nbox §\nparticipant A\nparticipant B\nend\nA->>B: x", "§"},
	{"er", "이름", "erDiagram\nA[\"§\"] {\nint a\n}", "§"},
	{"er", "타입 칸", "erDiagram\nA {\n§ a\n}", "§"},
	{"er", "이름 칸", "erDiagram\nA {\nint §\n}", "§"},
	{"er", "설명 칸", "erDiagram\nA {\nint a \"§\"\n}", "§"},
	{"er", "역할", "erDiagram\nA ||--o{ B : \"§\"", "§"},
	{"state", "이름", "stateDiagram-v2\nA : §", "§"},
	{"state", "설명", "stateDiagram-v2\nA : 이름\nA : §", "§"},
	{"state", "전이", "stateDiagram-v2\nA --> B : §", "§"},
	{"state", "묶음 제목", "stateDiagram-v2\nstate \"§\" as S {\nA --> B\n}", "§"},
	{"state", "묶음 제목(가로, 가장 좁음)", "stateDiagram-v2\ndirection LR\nstate \"§\" as S {\nstate f <<fork>>\n}\nf --> B", "§"},
	{"classdiag", "이름", "classDiagram\nclass §", "§"},
	{"classdiag", "주석", "classDiagram\nclass A\n<<§>> A", "«§»"},
	{"classdiag", "멤버", "classDiagram\nA : +§", "+§"},
	{"classdiag", "관계", "classDiagram\nA --> B : §", "§"},
	{"gantt", "작업 이름", "gantt\n§ :2026-01-01, 1d\nb :2027-01-01, 1d", "§"},
	{"gantt", "구역", "gantt\nsection §\na :2026-01-01, 1d", "§"},
}

var renders = map[string]func(string) (diagram.Result, error){
	"flowchart": flowchart.Render, "timeline": timeline.Render, "sequence": sequence.Render, "er": er.Render,
	"state": state.Render, "classdiag": classdiag.Render, "gantt": gantt.Render,
}

// addWraps 는 너비마다 한 줄에 드는 가장 넓은 라벨과 넘치는 가장 좁은 라벨의 표본이다. 둘의 너비 차이는 1 보다 작아서, 너비를 1 바꾸면
// 어느 한쪽의 줄 수가 달라진다. 너비는 여기 적지 않고 Go 판을 그려 찾는다.
func addWraps(s *set) error {
	hangul, ascii := wrapLabels("가"), wrapLabels("A")
	for _, c := range wrapCases {
		labels := hangul
		if strings.Contains(c.src, "<<§>>") { // 주석 이름은 ASCII 낱말만 받는다
			labels = ascii
		}
		draw := func(label string) (string, diagram.Result, bool, error) {
			src := strings.ReplaceAll(c.src, "§", label)
			r, err := renders[c.kind](src)
			if err != nil {
				return src, r, false, fmt.Errorf("%s %s: %q: %w", c.kind, c.name, src, err)
			}
			return src, r, strings.Contains(r.SVG, ">"+strings.ReplaceAll(c.show, "§", label)+"<"), nil
		}
		var failed error
		n := sort.Search(len(labels), func(i int) bool {
			_, _, one, err := draw(labels[i])
			failed = cmp.Or(failed, err)
			return !one
		})
		if failed != nil {
			return failed
		}
		if n == 0 || n == len(labels) {
			return fmt.Errorf("%s %s: 너비의 경계를 찾지 못함(%d/%d)", c.kind, c.name, n, len(labels))
		}
		in, out := width(labels[n-1]), width(labels[n])
		if out-in >= 1 {
			return fmt.Errorf("%s %s: 경계의 두 라벨이 %.2f·%.2f 로 1 넘게 벌어짐", c.kind, c.name, in, out)
		}
		for _, l := range labels[n-1 : n+1] {
			src, r, _, err := draw(l)
			if err != nil {
				return err
			}
			s.add("diagram/"+c.kind+".Render", "wrap:"+c.name, []any{src}, []any{r, nil})
		}
	}
	return nil
}

func width(s string) float64 { return diagram.TextW(s, diagram.FontSize) }

// wrapLabels 는 head 로 시작하는, 빈칸 없는 라벨들이다 — 너비 순이고, 이웃한 둘의 너비가 조금씩 다르다.
func wrapLabels(head string) []string {
	var l []string
	for i := 1; width(strings.Repeat(head, i)) < 370; i++ {
		for n := range 5 * 5 * 5 {
			l = append(l, strings.Repeat(head, i)+strings.Repeat("a", n%5)+strings.Repeat("A", n/5%5)+strings.Repeat("1", n/25))
		}
	}
	slices.SortStableFunc(l, func(a, b string) int { return cmp.Compare(width(a), width(b)) })
	return slices.CompactFunc(l, func(a, b string) bool { return math.Abs(width(a)-width(b)) < 0.01 })
}
