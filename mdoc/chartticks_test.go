package mdoc

import (
	"fmt"
	"math"
	"math/rand"
	"regexp"
	"runtime/debug"
	"strings"
	"testing"
	"time"
)

// within 은 f 가 끝나기를 기다린다. 끝나지 않는 되풀이는 고루틴을 멈출 수 없고 메모리를 계속 쓰므로(3초에 1.3GB) 시험 프로세스를 끝낸다.
func within(t *testing.T, name string, f func()) {
	t.Helper()
	done := make(chan any, 1)
	go func() {
		defer func() {
			if p := recover(); p != nil {
				done <- fmt.Sprintf("%v\n%s", p, debug.Stack())
				return
			}
			done <- nil
		}()
		f()
	}()
	select {
	case p := <-done:
		if p != nil {
			t.Fatalf("%s: panic %v", name, p)
		}
	case <-time.After(5 * time.Second):
		panic(name + ": 차트 그리기가 끝나지 않음")
	}
}

var badNumRe = regexp.MustCompile(` (?:x|y|x1|y1|x2|y2|cx|cy|width|height|r|d|viewBox)="[^"]*(?:NaN|Inf)`)

// 큰 값에서 간격이 float64 의 한 칸보다 작아도 그리기가 끝나고, 새 경고 없이 그림이 나오며, 좌표가 유한하다.
func TestChartTicksEnd(t *testing.T) {
	const (
		big  = "1000000000000000" // 받는 값의 상한(1e15). 이 크기에서 float64 한 칸은 0.125 다
		less = "999999999999999.9"
	)
	xy := func(attrs string, vs ...string) string {
		return chartSrc(attrs, "| a | b |\n|--|--|\n| x | "+strings.Join(vs, " |\n| x | ")+" |")
	}
	sc := func(typ string, rows ...string) string {
		return chartSrc("type="+typ, "| a | x | y | 크기 |\n|--|--|--|--|\n| p | "+strings.Join(rows, " |\n| q | ")+" |")
	}
	cases := []struct{ name, src string }{
		{"선", xy("type=line", big, less)},
		{"선 음수", xy("type=line", "-"+big, "-"+less)},
		{"선 %", xy("type=line", big+"%", less+"%")},
		{"선 기준선", xy("type=line ref="+less, big, big)},
		{"선 한 칸 차이", xy("type=line", "562949953421312", "562949953421312.1")}, // 2^49 — 한 칸의 크기가 바뀌는 자리
		{"선 두 칸 차이", xy("type=line", big, "999999999999999.75")},
		{"선 네 칸 차이", xy("type=line", big, "999999999999999.5")},
		{"선 여덟 칸 차이", xy("type=line", big, "999999999999999")},
		{"산점도 y", sc("scatter", "1 | "+big+" | 1", "2 | "+less+" | 1")},
		{"산점도 x", sc("scatter", big+" | 1 | 1", less+" | 2 | 1")},
		{"산점도 둘 다 음수", sc("scatter", "-"+big+" | -"+big+" | 1", "-"+less+" | -"+less+" | 1")},
		{"버블", sc("bubble", big+" | "+big+" | 1", less+" | "+less+" | 5")},
		{"보조 축", chartSrc("type=line axis2=c", "| a | b | c |\n|--|--|--|\n| x | 1 | "+big+" |\n| y | 2 | "+less+" |")},
		{"보조 축과 왼쪽 축", chartSrc("type=line axis2=c", "| a | b | c |\n|--|--|--|\n| x | "+big+" | -"+big+" |\n| y | "+less+" | -"+less+" |")},
		{"막대와 보조 축의 선", chartSrc("type=bar axis2=c", "| a | b | c |\n|--|--|--|\n| x | -1 | -"+big+" |\n| y | 2 | -"+less+" |")},
		{"막대", xy("type=bar", big, "-"+big)},
		{"쌓은 막대", chartSrc("type=stacked", "| a | b | c |\n|--|--|--|\n| x | "+big+" | "+big+" |\n| y | "+less+" | "+big+" |")},
		{"가로 막대", xy("type=hbar", big, "-"+less)},
		{"면", xy("type=area", big, less)},
		{"원", xy("type=pie", big, less)},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			var r Result
			within(t, c.name, func() { r = render(t, c.src) })
			if len(chartWarnings(r)) != 0 && !strings.Contains(c.src, "type=scatter") { // scatter 의 넷째 열은 전부터 경고한다
				t.Errorf("경고 %q", chartWarnings(r))
			}
			if !strings.Contains(r.HTML, `<svg class="chart-svg`) {
				t.Errorf("그림이 없음\n%s", r.HTML)
			}
			if m := badNumRe.FindString(r.HTML); m != "" {
				t.Errorf("좌표가 유한하지 않음: %s", m)
			}
			if n := strings.Count(r.HTML, `class="gl`); n > 40 {
				t.Errorf("격자선이 %d 개", n)
			}
		})
	}

	// 두 값의 점은 서로 다른 높이이고, 눈금 글자는 겹치지 않는다
	h := render(t, xy("type=line", big, less)).HTML
	ts := leftTicks(h)
	if len(ts) < 2 {
		t.Fatalf("눈금 %+v", ts)
	}
	seen := map[string]bool{}
	for _, m := range regexp.MustCompile(`class="tick">([^<]*)<`).FindAllStringSubmatch(h, -1) {
		if seen[m[1]] {
			t.Errorf("눈금 %s 이 두 번", m[1])
		}
		seen[m[1]] = true
	}
	ys := regexp.MustCompile(`<circle cx="[^"]*" cy="([^"]*)"`).FindAllStringSubmatch(h, -1)
	if len(ys) != 2 || !(num(ys[0][1]) < num(ys[1][1])) {
		t.Errorf("점 높이 %v", ys)
	}

	// 상한(1e15) 밖의 값은 전처럼 읽지 못한 칸이다
	for _, v := range []string{"1000000000000000.2", "1" + strings.Repeat("0", 300), strings.Repeat("9", 400)} {
		within(t, v, func() {
			r := render(t, xy("type=line", v, v))
			if strings.Contains(r.HTML, "<svg") || !strings.Contains(r.HTML, "<table") || len(chartWarnings(r)) == 0 {
				t.Errorf("%.20s…: 표로 두지 않음\n%s", v, r.HTML)
			}
		})
	}
}

// 간격이 0 이 될 만큼 작은 값에서도 좌표가 유한하다. Render 를 거치지 않는 까닭: 비정규수의 math.Log 는 amd64 와 arm64 가 달라
// 렌더 결과를 표본(porting/samples)으로 남기지 않는다.
func TestChartTicksTiny(t *testing.T) {
	for _, v := range []float64{math.SmallestNonzeroFloat64, 1e-323, 5e-323, 1e-310, 2.3e-308, 1e-300} {
		for _, w := range []float64{0, v, -v, 2 * v} {
			for _, typ := range []string{"bar", "hbar", "stacked", "line", "area", "pie", "scatter", "bubble", "axis2"} {
				name := fmt.Sprintf("%s %g %g", typ, v, w)
				ch := &Chart{ChartType: typ, Labels: true, Cats: []string{"x", "y"}, Line: -1, Axis2: -1,
					Series: []chartSeries{{Name: "b", Values: []float64{v, w}, Has: []bool{true, true}}}}
				switch typ {
				case "axis2":
					ch.ChartType, ch.Line, ch.Axis2 = "bar", 1, 1
					ch.Series = append(ch.Series, chartSeries{Name: "c", Values: []float64{w, v}, Has: []bool{true, true}})
				case "scatter", "bubble":
					ch.Scatter = &chartScatter{Points: []chartPoint{{Label: "p", V: [3]float64{v, w, v}}, {Label: "q", V: [3]float64{w, v, v}, Row: 1}}}
				}
				within(t, name, func() {
					if m := badNumRe.FindString(drawChart(ch)); m != "" {
						t.Errorf("%s: 좌표가 유한하지 않음: %s", name, m)
					}
				})
			}
		}
	}
}

var (
	gridLineRe = regexp.MustCompile(`<line x1="([^"]*)" y1="([^"]*)" x2="([^"]*)" y2="([^"]*)" class="gl`)
	markRe     = regexp.MustCompile(`<(?:circle cx="([^"]*)" cy="([^"]*)" r="([^"]*)"|rect x="([^"]*)" y="([^"]*)" width="([^"]*)" height="([^"]*)") class="([^"]*)"`)
)

// outsidePlot 은 그림 영역 밖에 놓인 점의 가운데·막대·격자선을 돌려준다. 없으면 "". 막대는 납작해도 0.5 로 그린다.
func outsidePlot(svg string) string {
	inf := math.Inf(1)
	lines := gridLineRe.FindAllStringSubmatch(svg, -1)
	flat := func(m []string) bool { return m[2] == m[4] }
	// 가로 격자선은 그림 영역의 너비를, 세로 격자선은 높이를 다 쓴다
	lo, hi := [2]float64{inf, inf}, [2]float64{-inf, -inf}
	for _, m := range lines {
		k := 1
		if flat(m) {
			k = 0
		}
		lo[k], hi[k] = min(lo[k], num(m[1+k])), max(hi[k], num(m[3+k]))
	}
	if lo[0] > hi[0] { // 가로 막대: 세로 격자선뿐이다
		for _, m := range lines {
			lo[0], hi[0] = min(lo[0], num(m[1])), max(hi[0], num(m[3]))
		}
	}
	if lo[1] > hi[1] { // drawXY: 가로 격자선뿐이다. 위 끝은 8, 범례나 단위 한 줄이 있으면 38, 아래 끝은 첫 격자선
		lo[1] = 8
		if strings.Contains(svg, `class="legend"`) {
			lo[1] = 38
		}
		for _, m := range lines {
			hi[1] = max(hi[1], num(m[2]))
		}
	}
	check := func(what string, k int, a, b, slack float64) string {
		if lo[k] <= hi[k] && (a < lo[k]-slack || b > hi[k]+slack) {
			return fmt.Sprintf("%s — 그림 영역 %v~%v", what, lo[k], hi[k])
		}
		return ""
	}
	for _, m := range lines {
		k := 0
		if flat(m) {
			k = 1
		}
		if s := check(m[0], k, num(m[1+k]), num(m[1+k]), 0.11); s != "" {
			return s
		}
	}
	for _, m := range markRe.FindAllStringSubmatch(svg, -1) {
		if strings.HasPrefix(m[8], "sw") {
			continue // 범례
		}
		a, b, slack := [2]float64{num(m[1]), num(m[2])}, [2]float64{num(m[1]), num(m[2])}, 0.11
		if m[1] == "" {
			a = [2]float64{num(m[4]), num(m[5])}
			b, slack = [2]float64{a[0] + num(m[6]), a[1] + num(m[7])}, 0.61
		}
		for k := range lo {
			if s := check(m[0], k, a[k], b[k], slack); s != "" {
				return s
			}
		}
	}
	return ""
}

// 끝나지 않던 차트의 점·막대·격자선이 그림 영역 안에 있다.
func TestChartTicksInside(t *testing.T) {
	near := func(attrs string, rows ...string) string {
		n := strings.Count(rows[0], "|") + 1
		head := "| " + strings.Join([]string{"a", "b", "c", "d"}[:n], " | ") + " |\n|" + strings.Repeat("--|", n)
		return chartSrc(attrs, head+"\n| "+strings.Join(rows, " |\n| ")+" |")
	}
	for _, src := range []string{
		near("type=line", "x | 0.57340901005193223", "y | 0.57340901005193246"),
		near("type=line", "x | -520081810916711.06", "y | -520081810916710.94"),
		near("type=line ref=0.57340901005193223", "x | 0.57340901005193246", "y | 0.57340901005193246"),
		near("type=line axis2=c", "x | 0.57340901005193223 | -5", "y | 0.57340901005193246 | 10"),
		near("type=line axis2=c", "x | 0.57340901005193223 | -520081810916711.06", "y | 0.57340901005193246 | -520081810916710.94"),
		near("type=scatter", "p | -520081810916711.06 | 0.57340901005193223", "q | -520081810916710.94 | 0.57340901005193246"),
		near("type=scatter", "p | 1 | -520081810916711.06", "q | 2 | -520081810916710.94"),
		near("type=bubble", "p | 0.57340901005193223 | -520081810916711.06 | 1", "q | 0.57340901005193246 | -520081810916710.94 | 9"),
	} {
		var h string
		within(t, src, func() { h = render(t, src).HTML })
		if !strings.Contains(h, `<svg class="chart-svg`) {
			t.Errorf("그림이 없음\n%s", src)
		}
		if m := outsidePlot(h); m != "" {
			t.Errorf("%s\n%s", m, src)
		}
	}
}

// 몇 칸 차이뿐인 float64 로 만든 축: 고친 것은 값을 하나도 빠짐없이 담고, 그 차트의 점과 격자선도 그림 영역 안이다.
func TestChartTicksNear(t *testing.T) {
	r := rand.New(rand.NewSource(901))
	pair := func() (float64, float64) {
		v := min(math.Pow(10, float64(r.Intn(32)-16))*(1+r.Float64()*9), 1e15)
		if r.Intn(2) == 0 {
			v = -v
		}
		w := v
		for range 1 + r.Intn(40) {
			w = math.Nextafter(w, math.Inf(1))
		}
		return v, w
	}
	fixed, drawn, bad := 0, 0, 0
	fail := func(format string, args ...any) {
		if bad++; bad <= 10 {
			t.Errorf(format, args...)
		}
	}
	within(t, "가까운 값", func() {
		for i := range 300000 {
			v, w := pair()
			tlo, thi, step, dec := niceTicks(v, w)
			ok := tickWalk(tlo, thi, step)
			if !ok {
				fixed++
				if a, b, c, _ := settleTicks(false, v, w, tlo, thi, step, dec); a > v || b < w || !tickWalk(a, b, c) {
					fail("%.17g %.17g: 눈금 %.17g~%.17g(간격 %g)", v, w, a, b, c)
				}
			}
			n := 2 + r.Intn(8)
			if a, c, _ := alignTicksIn(n, -1, v, w, true); a > v || a+float64(n)*c < w {
				fail("보조 축 %d칸 %.17g %.17g: %.17g(간격 %g)", n, v, w, a, c)
			}
			if a, c, _ := alignTicks(n, -1, v, w); !tickSpan(a, a+float64(n)*c, c) {
				fail("보조 축 %d칸 %.17g %.17g: 폭이 없음 %.17g(간격 %g)", n, v, w, a, c)
			}
			if ok || i%20 != 0 {
				continue
			}
			v2, w2 := pair()
			ch := &Chart{ChartType: []string{"line", "axis2", "scatter", "bubble"}[i/20%4], Labels: true, Cats: []string{"x", "y"}, Line: -1, Axis2: -1,
				Series: []chartSeries{{Name: "b", Values: []float64{v, w}, Has: []bool{true, true}}}}
			switch ch.ChartType {
			case "axis2":
				ch.ChartType, ch.Axis2 = "line", 1
				ch.Series = append(ch.Series, chartSeries{Name: "c", Values: []float64{w2, v2}, Has: []bool{true, true}})
			case "scatter", "bubble":
				ch.Scatter = &chartScatter{Points: []chartPoint{{Label: "p", V: [3]float64{v2, v, 1}}, {Label: "q", V: [3]float64{w2, w, 9}, Row: 1}}}
			}
			drawn++
			if m := outsidePlot(drawChart(ch)); m != "" {
				fail("%s(보조 축 %d) %.17g %.17g · %.17g %.17g: %s", ch.ChartType, ch.Axis2, v, w, v2, w2, m)
			}
		}
	})
	t.Logf("고친 축 %d · 그린 차트 %d · 어긋남 %d", fixed, drawn, bad)
	if fixed < 10000 || drawn < 500 {
		t.Error("본 것이 모자람")
	}
}

// 고른 눈금은 어떤 값에서도 끝나고 폭이 있다. 그대로 쓸 수 있는 눈금은 바꾸지 않는다.
func TestChartSettleTicks(t *testing.T) {
	up := func(v float64, n int) float64 {
		for range n {
			v = math.Nextafter(v, math.Inf(1))
		}
		return v
	}
	var pairs [][2]float64
	for _, v := range []float64{0, 1, 1e-7, 1 << 49, 1<<50 - 0.25, 1e15, 8e15, 1 << 53, 1e18, 1e300, math.MaxFloat64 / 4} {
		for _, n := range []int{0, 1, 2, 3, 5, 6, 7, 40, 1000} {
			pairs = append(pairs, [2]float64{v, up(v, n)}, [2]float64{-up(v, n), -v})
		}
	}
	nan, inf := math.NaN(), math.Inf(1)
	pairs = append(pairs, [2]float64{-math.MaxFloat64, math.MaxFloat64}, [2]float64{0, inf}, [2]float64{-inf, inf}, [2]float64{nan, 1}, [2]float64{nan, nan}, [2]float64{inf, inf})
	for _, p := range pairs {
		within(t, fmt.Sprint(p), func() {
			tlo, thi, step, dec := niceTicks(p[0], p[1])
			for name, ok := range map[string]func(a, b, c float64) bool{"span": tickSpan, "walk": tickWalk} {
				keep := ok(tlo, thi, step)
				a, b, c, d := settleTicks(keep, p[0], p[1], tlo, thi, step, dec)
				if !ok(a, b, c) || d < 0 || d > 6 {
					t.Errorf("%s %v: %v %v %v %d", name, p, a, b, c, d)
				}
				if keep && (a != tlo || b != thi || c != step || d != dec) {
					t.Errorf("%s %v: 쓸 수 있는 눈금이 바뀜", name, p)
				}
				if finite := math.Abs(p[0]) < 1e301 && math.Abs(p[1]) < 1e301; finite && !keep && (a > p[0] || b < p[1]) {
					t.Errorf("%s %v: 고친 눈금 %v~%v(간격 %v)이 값을 담지 않음", name, p, a, b, c)
				}
			}
			for _, n := range []int{1, 4, 6, 9} {
				if a, c, _ := alignTicks(n, 0, p[0], p[1]); math.Abs(p[0]) < 1e301 && math.Abs(p[1]) < 1e301 && !tickSpan(a, a+float64(n)*c, c) {
					t.Errorf("alignTicks(%d) %v: %v %v", n, p, a, c)
				}
			}
		})
	}
}
