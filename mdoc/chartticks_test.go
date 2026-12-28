package mdoc

import (
	"fmt"
	"math"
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
				a, b, c, d := settleTicks(ok, tlo, thi, step, dec)
				if !ok(a, b, c) || d < 0 || d > 6 {
					t.Errorf("%s %v: %v %v %v %d", name, p, a, b, c, d)
				}
				if ok(tlo, thi, step) && (a != tlo || b != thi || c != step || d != dec) {
					t.Errorf("%s %v: 쓸 수 있는 눈금이 바뀜", name, p)
				}
				if finite := math.Abs(p[0]) < 1e301 && math.Abs(p[1]) < 1e301; finite && (a > p[0]+c || b < p[1]-c) {
					t.Errorf("%s %v: 눈금 %v~%v(간격 %v)이 값을 덮지 않음", name, p, a, b, c)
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
