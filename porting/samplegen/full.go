package main

import (
	"fmt"
	"slices"
	"strconv"
	"strings"
)

// fullTests 는 입력을 모두 싣는 시험이다("파일:시험") — 개수·바이트 상한을 걸지 않는다. 입력마다 결과를 못 박는 시험이라, 고르지 않은
// 입력은 Go 를 지우면 아무도 보지 않게 된다. 성질(좌표가 그림 안, 두 번 그려도 같음 등)을 보는 시험은 넣지 않는다 — 수천 개를 싣는 대신
// Rust 의 성질 시험으로 옮긴다.
var fullTests = []string{
	"diagram/gantt/gantt_test.go:TestParseStatements",
	"diagram/sequence/sequence_test.go:TestParseStatements",
	"diagram/timeline/timeline_test.go:TestParseStatements",
	"mdoc/chart_test.go:FuzzChart",
	"mdoc/chart_test.go:TestChartSecurity",
	"mdoc/chartaxis2_test.go:TestChartAxis2Header",
	"mdoc/chartcombo_test.go:TestChartBarNegativeLabelRoom",
	"mdoc/chartcombo_test.go:TestChartCombo",
	"mdoc/chartcombo_test.go:TestChartComboLineLabelBounds",
	"mdoc/chartref_test.go:TestChartRef",
	"mdoc/chartscatter_test.go:TestChartScatterWarnings",
	"mdoc/chartticks_test.go:TestChartTicksEnd",
	"mdoc/diagram_test.go:TestDiagramWarnLines",
	"mdoc/figuredesc_test.go:TestFigureNoDescMermaid",
	"mdoc/highlightguard_test.go:TestHighlightOffNested",
	"mdoc/highlighttext_test.go:TestHighlightKeepsText",
	"mdoc/nesting_test.go:TestNestingBoundary",
	"mdoc/nestingcmp_test.go:TestNestingPhantomReopen",
	"mdoc/nestingcmp_test.go:TestNestingReviewCases",
	"mdoc/security_test.go:FuzzRender",
	"mdoc/security_test.go:TestSecurity",
	"mdoc/speaker_test.go:FuzzSpeaker",
	"mdoc/speaker_test.go:TestSpeakerBlankInvariant",
	"mdoc/speakerexposed_test.go:TestSpeakerExposed",
	"mdoc/speakerexposed_test.go:TestSpeakerTypo",
}

// fullMark 는 tests.tsv 의 「뺀 까닭」 칸에서 fullTests 의 줄을 알리는 글이다.
const fullMark = "상한을 걸지 않음"

func isFull(test string) bool { return slices.Contains(fullTests, test) }

// checkFull 은 fullTests 의 시험이 넣은 입력이 표본 파일에 모두 있는지 본다. 고를 때 적은 수가 아니라 표본 줄의 id 로 센다.
// tests.tsv 의 표시와 목록이 다른 것(목록만 고치고 표본을 다시 만들지 않음)도 알린다.
func checkFull(samples []*sample, table string) []string {
	have := map[[2]string]map[string]bool{} // 시험, 함수 → id
	for _, s := range samples {
		for _, f := range s.From {
			k := [2]string{f, s.fn}
			if have[k] == nil {
				have[k] = map[string]bool{}
			}
			have[k][s.ID] = true
		}
	}
	var bad []string
	marked := map[string]bool{}
	for l := range strings.Lines(table) {
		c := strings.Split(strings.TrimSuffix(l, "\n"), "\t")
		if len(c) != 5 || !isFull(c[0]) && !strings.Contains(c[4], fullMark) {
			continue
		}
		if !isFull(c[0]) {
			bad = append(bad, fmt.Sprintf("%s: 표본은 상한 없이 만들었는데 fullTests 에 없음", c[0]))
			continue
		}
		if !strings.Contains(c[4], fullMark) {
			bad = append(bad, fmt.Sprintf("%s: fullTests 에 있는데 상한을 걸고 만든 표본임 — 다시 만든다(just samples)", c[0]))
			continue
		}
		marked[c[0]] = true
		total, err := strconv.Atoi(c[2])
		if n := len(have[[2]string{c[0], c[1]}]); err != nil || total == 0 || n != total {
			bad = append(bad, fmt.Sprintf("%s: %s 에 넣은 입력 %s개 가운데 %d개가 표본에 있음", c[0], c[1], c[2], n))
		}
	}
	for _, t := range fullTests {
		if !marked[t] {
			bad = append(bad, t+": 입력을 모두 실었다는 줄이 tests.tsv 에 없음")
		}
	}
	return bad
}
