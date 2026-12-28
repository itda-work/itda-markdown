//go:build chartgen

package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"math"
	"math/rand"
	"os"
	"path/filepath"
	"reflect"
	"strconv"
	"strings"

	"github.com/itda-work/itda-markdown/mdoc"
	"github.com/itda-work/itda-markdown/porting/rec"
)

func init() { generate = gen }

const casesFile = "porting/charts/cases.jsonl"

func gen(root string, args []string) error {
	c := &cases{seen: map[string]bool{}}
	mdoc.ChartgenHook = c.add
	if args[0] == "fuzz" {
		seed, err1 := strconv.ParseInt(args[1], 10, 64)
		n, err2 := strconv.Atoi(args[2])
		if err := errors.Join(err1, err2); err != nil {
			return err
		}
		r := rand.New(rand.NewSource(seed))
		funcs(c, r, n)
		for range n {
			if err := render([]byte(randomDoc(r)), mdoc.Options{RequireFigureDesc: r.Intn(4) == 0}); err != nil {
				return err
			}
			if err := render([]byte(nearDoc(r)), mdoc.Options{}); err != nil {
				return err
			}
		}
		nearTicks(c, r, n)
		if c.err != nil {
			return c.err
		}
		return os.WriteFile(filepath.Join(args[3], "cases.jsonl"), c.out.Bytes(), 0o644)
	}
	if err := fromSamples(root); err != nil {
		return err
	}
	for _, src := range edgeDocs() {
		if err := render([]byte(src), mdoc.Options{}); err != nil {
			return err
		}
	}
	r := rand.New(rand.NewSource(1))
	funcs(c, r, 100)
	for range 60 {
		if err := render([]byte(randomDoc(r)), mdoc.Options{}); err != nil {
			return err
		}
	}
	r = rand.New(rand.NewSource(2)) // 위에서 뽑은 정답이 바뀌지 않게 따로 뽑는다
	nearTicks(c, r, 100)
	for range 60 {
		if err := render([]byte(nearDoc(r)), mdoc.Options{}); err != nil {
			return err
		}
	}
	if c.err != nil {
		return c.err
	}
	path := filepath.Join(root, casesFile)
	if args[0] == "make" {
		return os.WriteFile(path, c.out.Bytes(), 0o644)
	}
	got, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	a, b := bytes.SplitAfter(got, []byte("\n")), bytes.SplitAfter(c.out.Bytes(), []byte("\n"))
	for i := range max(len(a), len(b)) {
		if i >= len(a) || i >= len(b) || !bytes.Equal(a[i], b[i]) {
			return fmt.Errorf("%s 의 %d번째 줄부터 지금 Go 판과 다름(저장소 %d줄, 지금 %d줄) — 고친 것이 맞으면 `go run ./porting/chartgen make`",
				casesFile, i+1, len(a)-1, len(b)-1)
		}
	}
	return nil
}

// ---- 적기

type cases struct {
	out  bytes.Buffer
	seen map[string]bool
	err  error
}

// add 는 같은 입력이 처음일 때만 적는다.
func (c *cases) add(fn string, args, out []any) {
	a, err1 := rec.Encode(args)
	o, err2 := rec.Encode(out)
	if err := errors.Join(err1, err2); err != nil {
		c.err = errors.Join(c.err, fmt.Errorf("%s: %w", fn, err))
		return
	}
	key := fn + "\x00" + string(a)
	if c.seen[key] {
		return
	}
	c.seen[key] = true
	fmt.Fprintf(&c.out, `{"fn":%q,"args":%s,"out":%s}`+"\n", fn, a, o)
}

func render(src []byte, opts mdoc.Options) (err error) {
	defer func() {
		if p := recover(); p != nil {
			err = fmt.Errorf("panic: %v\n%s", p, src)
		}
	}()
	_, _ = mdoc.Render(src, opts) // 못 그리는 문서(깨진 머리말 등)도 표본이다 — 차트에 닿은 것만 적힌다
	mdoc.ChartgenHTML(src, opts.RequireFigureDesc)
	return nil
}

// ---- 표본의 문서

// fromSamples 는 mdoc.Render 표본은 그 옵션으로, 다른 표본은 인자에 든 글마다 기본 옵션으로 그린다(차트·KPI 가 든 것만).
func fromSamples(root string) error {
	files, err := fs.Glob(os.DirFS(filepath.Join(root, "porting/samples")), "*.jsonl")
	if err != nil {
		return err
	}
	for _, name := range files {
		f, err := os.Open(filepath.Join(root, "porting/samples", name))
		if err != nil {
			return err
		}
		sc := bufio.NewScanner(f)
		sc.Buffer(nil, 64<<20)
		for sc.Scan() && err == nil {
			err = fromSample(name, sc.Bytes())
		}
		if err = errors.Join(err, sc.Err(), f.Close()); err != nil {
			return fmt.Errorf("%s: %w", name, err)
		}
	}
	return nil
}

func fromSample(name string, line []byte) error {
	var s struct {
		ID    string
		Args  []json.RawMessage
		Calls map[string][]rec.CallLog
	}
	if err := json.Unmarshal(line, &s); err != nil {
		return err
	}
	var args []any
	for _, a := range s.Args {
		v, err := rec.ParseJSON(a)
		if err != nil {
			return err
		}
		args = append(args, v)
	}
	if name != "mdoc.Render.jsonl" {
		return eachText(args, func(src string) error { return render([]byte(src), mdoc.Options{}) })
	}
	src, err := rec.Bytes(args[0])
	if err != nil || !charted(src) {
		return err
	}
	d := &rec.Decoder{Calls: s.Calls, Errors: map[string]reflect.Type{"mdoc.IncludeError": reflect.TypeFor[mdoc.IncludeError]()}}
	var opts mdoc.Options
	if err := d.Decode(args[1], reflect.ValueOf(&opts).Elem()); err != nil {
		return err
	}
	if err := render([]byte(src), opts); err != nil {
		return err
	}
	if len(d.Unknown) > 0 {
		return fmt.Errorf("%s: 표본에 없는 콜백 호출 %v", s.ID, d.Unknown)
	}
	return nil
}

func charted(s string) bool { return strings.Contains(s, "chart") || strings.Contains(s, "kpi") }

func eachText(v any, do func(string) error) error {
	if s, err := rec.Bytes(v); err == nil {
		if charted(s) {
			return do(s)
		}
		return nil
	}
	var kids []any
	switch v := v.(type) {
	case []any:
		kids = v
	case map[string]any:
		for _, k := range sortedKeys(v) {
			kids = append(kids, v[k])
		}
	}
	for _, k := range kids {
		if err := eachText(k, do); err != nil {
			return err
		}
	}
	return nil
}

func sortedKeys(m map[string]any) []string {
	var out []string
	for k := range m {
		out = append(out, k)
	}
	// 몇 개 되지 않는다
	for i := range out {
		for j := i + 1; j < len(out); j++ {
			if out[j] < out[i] {
				out[i], out[j] = out[j], out[i]
			}
		}
	}
	return out
}

// ---- 경계를 겨눈 문서

func edgeDocs() []string {
	table := func(attrs, head string, rows ...string) string {
		n := strings.Count(head, "|") + 1
		return ":::chart{" + attrs + "}\n| " + head + " |\n|" + strings.Repeat("--|", n) + "\n| " + strings.Join(rows, " |\n| ") + " |\n:::\n"
	}
	tiny := "0." + strings.Repeat("0", 323) + "5" // 5e-324, 가장 작은 비정규수
	var many []string
	for i := range 70 {
		many = append(many, fmt.Sprintf("항목 %d | %d | %d.5", i, i*i, 70-i))
	}
	docs := []string{
		// UTF-8 이 아닌 바이트: 항목·계열·단위·열 이름·라벨·캡션, 줄일 때와 그대로 둘 때
		table("type=bar unit=\"\xff원\"", "a | \xe2\x82매출 | b\xff", "\xf0\x9f항목 | 1 | 2", "\xed\xa0\x80 | 3\xff | 4"),
		table("type=line", "a | 값", strings.Repeat("가\xff나 ", 9)+" | 1", strings.Repeat("\xe3\x80", 30)+" | 5"),
		table("type=hbar", "a | 값", strings.Repeat("\xfe긴 이름", 12)+" | 1", "x | -5"),
		table("type=pie", "a | 값", strings.Repeat("\xc3", 60)+" | 1", "x\xc2 | 5"),
		table("type=scatter", "a | x\xff | "+strings.Repeat("\xffy", 45), "p\xff | 1% | 2%", "q | 3 | 4"),
		table("type=bubble", "a | x | y | \xff크기", strings.Repeat("\xfe라벨", 20)+" | 1 | 2 | 3", "q\xff | 3 | 4 | -5"),
		table("type=\xffbar", "a | b", "x | 1"),
		table("type=bar line=\"\xff\"", "a | b | \xff", "x | 1 | 2"),
		table("type=bar ref=\"\xff\" ref-label=\"\xffx\"", "a | b", "x | 1"),
		table("type=bar ref=1 ref-label=\"\xff목표\"", "a | b", "x | 1"),
		":::chart{type=bar}\n| a | b |\n|--|--|\n| x | 1 |\n\n: 캡션 \xff <b>&\n:::\n",
		// 대소문자·글자 접기
		table("type=\"BAR\" labels=OFF table=BELOW", "a | b", "x | N/A", "y | NA", "z | 2"),
		table("type=lİne", "a | b", "x | 1", "y | 2"),
		table("type=line table=\"ſ\" labels=\"nO\"", "a | b", "x | 1", "y | 2"),
		// 상한의 바로 앞뒤
		table("type=line", "a | b | c", many[:60]...), table("type=line", "a | b | c", many[:61]...),
		table("type=hbar", "a | b | c", many[:30]...), table("type=hbar", "a | b | c", many[:31]...),
		table("type=pie", "a | b | c", many[1:9]...), table("type=pie", "a | b | c", many[1:10]...),
		table("type=donut", "a | b | c", many[:1]...), table("type=donut", "a | b", "x | 1"),
		table("type=bubble", "a | b | c | d", "p | 1 | 2 | 0", "q | 1 | 2 | 0.00001", "r | 1 | 2 | 1000"),
		table("type=bubble", "a | b | c | d", "p | 1 | 2 | 0."+strings.Repeat("0", 323)+"5"), // 크기 5e-324 — 범례의 반지름이 +Inf 로 나간다
		// 눈금 고침: 막대의 축, 넓힌 뒤 다시 고치는 버블의 축, 눈금이 값을 담는지 볼 때의 여유
		table("type=hbar", "항목 | a | b", "r0 | "+tiny+" | "+tiny),
		table("type=bubble", "점 | x | y | 크기", "가 | 999999999999999 | 0.3 | 0.1", "나 | 1000000000000000 | 0.30000000000000004 | 0.1"),
		table("type=bubble", "점 | x | y | 크기", "p0 | "+tiny+" | "+tiny+" | "+tiny),
		table("type=bar", "a|1|2|3|4|5|6|7|8|9", "x|1|2|3|4|5|6|7|8|9"),
		table("type=bar line=9", "a|1|2|3|4|5|6|7|8|9", "x|1|2|3|4|5|6|7|8|9"),
		table("type=stacked", "a | b | c", many[:24]...), table("type=stacked", "a | b | c", many[:25]...),
		// 숫자의 끝: 가장 큰 값, 음의 0, 아주 작은 값, 10 의 거듭제곱(floor(log10))
		table("type=bar", "a | b", "x | 1000000000000000", "y | -1000000000000000"),
		table("type=bar", "a | b", "x | 1000000000000001", "y | 1"),
		table("type=line", "a | b", "x | -0", "y | 0"), table("type=bar", "a | b", "x | -0.0", "y | -0"),
		table("type=bar", "a | b", "x | 0."+strings.Repeat("0", 320)+"1", "y | 0."+strings.Repeat("0", 300)+"4"),
		table("type=bar line=c", "a | b | c | d", "x | 5000 | 1 | 3", "y | 1000 |  | 9", "z | 3 | 7 | 5"),
		table("type=bar unit=% axis2=c", "a | b | c", "x | 1% | 2%", "y | 3 | 4", "z | % | -"),
		table("type=bar axis2=c", "a | b | c", "x | - | 2", "y | - | 4"),
		// KPI
		":::kpi\n매출\n: 1\n: ▲ 3\n: − 2\n\n이익\n비용\n: 2\n: + 1\n:::\n",
		":::kpi\n| a | b | c |\n|--|--|--|\n| 매출 | 1 | ▲\xff |\n| 이익 | 2 |  |\n| 비용 | 3 | \u3000-1 |\n| x | | ▼ |\n:::\n",
		":::kpi\n| a | b |\n|--|--|\n| 1 | 2 |\n\n| a | b | c |\n|--|--|--|\n| 1 | 2 | 3 |\n\n용어\n: 값\n:::\n",
		":::kpi\n글\n:::\n", ":::kpi\n| a | b | c |\n|--|--|--|\n:::\n",
	}
	for _, n := range []int{12, 13, 18, 19, 25, 36, 37} { // 값 글자·점 크기의 갈래
		for _, typ := range []string{"bar", "bar line=c", "line", "area", "bar axis2=b unit2=x"} {
			docs = append(docs, table("type="+typ, "a | b | c", many[:n]...))
		}
	}
	return docs
}

// ---- 되는대로 만든 문서

func pick[T any](r *rand.Rand, l ...T) T { return l[r.Intn(len(l))] }

func word(r *rand.Rand) string {
	parts := []string{"매출", "이익", "a", "Wide", "M%", "1분기", " ", "긴 이름의 항목", "&", "<b>", "\"", "😀", "·", "é", "漢字", "かな", "\xff", "\xe2\x82", "\u00a0", "ﾊﾝ", "2024"}
	var b strings.Builder
	for range pick(r, 0, 1, 1, 1, 2, 2, 3, 5, 12) {
		b.WriteString(pick(r, parts...))
	}
	return b.String()
}

// nearValues 는 서로 float64 몇 칸에서 몇천 칸 떨어진 값 n 개다 — 눈금 간격이 한 칸보다 작아지는 자리를 본다.
// 정수가 아닌 지수의 math.Pow 는 쓰지 않는다 — amd64 와 arm64 의 끝자리가 달라 정답의 입력이 기계마다 갈린다.
func nearValues(r *rand.Rand, n int) []float64 {
	base := (1 + 9*r.Float64()) * math.Pow10(r.Intn(21)-6)
	switch r.Intn(5) {
	case 0:
		base = math.Ldexp(1, r.Intn(50))
	case 1:
		base = math.Pow10(r.Intn(16))
	}
	base = min(base, 1e15)
	spread := (math.Nextafter(base, math.Inf(1)) - base) * math.Ldexp(1+r.Float64(), r.Intn(pick(r, 4, 8, 12)))
	if r.Intn(3) == 0 {
		base = -base
	}
	out := make([]float64, n)
	for i := range out {
		out[i] = base + (r.Float64()*2-1)*spread
	}
	return out
}

func nearTicks(c *cases, r *rand.Rand, n int) {
	for range n {
		v := nearValues(r, 2)
		lo, hi := min(v[0], v[1]), max(v[0], v[1])
		c.add("niceTicks", []any{lo, hi}, mdoc.ChartgenNiceTicks(lo, hi))
		c.add("settleTicks", []any{lo, hi}, mdoc.ChartgenSettleTicks(lo, hi))
		k, k0 := 1+r.Intn(9), r.Intn(6)-1
		c.add("alignTicks", []any{k, k0, lo, hi}, mdoc.ChartgenAlignTicks(k, k0, lo, hi))
		c.add("alignTicksIn", []any{k, k0, lo, hi}, mdoc.ChartgenAlignTicksIn(k, k0, lo, hi))
	}
}

// nearDoc 은 열마다 값이 거의 같은 차트다.
func nearDoc(r *rand.Rand) string {
	typ := pick(r, "line", "line", "line", "scatter", "scatter", "bubble", "bubble", "bar", "stacked", "hbar", "area", "pie")
	cols, rows := pick(r, 1, 1, 2, 3), pick(r, 1, 2, 2, 3, 5, 8, 14)
	switch typ {
	case "scatter":
		cols = 2
	case "bubble":
		cols = 3
	}
	vals := make([][]float64, cols)
	for k := range vals {
		vals[k] = nearValues(r, rows+1)
	}
	num := func(v float64) string { return strconv.FormatFloat(v, 'f', -1, 64) }
	attrs := "type=" + typ
	switch {
	case r.Intn(4) == 0:
		attrs += " ref=" + num(vals[0][rows])
	case cols > 1 && typ == "bar":
		attrs += pick(r, "", " line=S2", " axis2=S2")
	case cols > 1 && typ == "line":
		attrs += pick(r, "", " axis2=S2")
	}
	attrs += pick(r, "", "", "", " labels=off")
	var b strings.Builder
	b.WriteString(":::chart{" + attrs + "}\n| a |")
	for k := range cols {
		fmt.Fprintf(&b, " S%d |", k+1)
	}
	b.WriteString("\n|--|" + strings.Repeat("--|", cols) + "\n")
	for i := range rows {
		fmt.Fprintf(&b, "| r%d |", i)
		for k := range cols {
			b.WriteString(" " + num(vals[k][i]) + " |")
		}
		b.WriteString("\n")
	}
	b.WriteString(":::\n")
	return b.String()
}

func randomDoc(r *rand.Rand) string {
	if r.Intn(12) == 0 {
		return randomKPI(r)
	}
	typ := pick(r, "bar", "bar", "bar", "hbar", "stacked", "line", "line", "area", "pie", "donut", "scatter", "bubble", "bubble")
	cols := 1 + pick(r, 1, 1, 2, 2, 3, 4, 8, 9)
	if typ == "scatter" || typ == "bubble" {
		cols = pick(r, 3, 4, 4, 4, 5)
	}
	head := []string{word(r)}
	for i := 1; i < cols; i++ {
		head = append(head, pick(r, word(r), fmt.Sprintf("계열%d", i), fmt.Sprintf("S%d", i)))
	}
	attrs := "type=" + typ
	attr := func(p int, name string, v string) {
		if r.Intn(p) == 0 {
			attrs += " " + name + `="` + strings.ReplaceAll(v, `"`, "") + `"`
		}
	}
	unit := pick(r, "원", "%", "억 원", "", word(r))
	attr(3, "unit", unit)
	attr(6, "labels", pick(r, "off", "on", "0"))
	attr(6, "table", pick(r, "below", "off"))
	attr(4, "ref", number(r, 100, 1))
	attr(5, "ref-label", word(r))
	if typ == "bar" || typ == "line" || r.Intn(10) == 0 {
		name := pick(r, head...)
		if typ == "bar" {
			attr(3, "line", name)
		}
		attr(3, "axis2", pick(r, name, name, pick(r, head...)))
		attr(4, "unit2", pick(r, "%", "건", word(r)))
	}
	rows := pick(r, 1, 2, 3, 4, 5, 6, 8, 12, 13, 20, 31, 45, 62)
	scale := make([]float64, cols)
	for i := range scale {
		scale[i] = math.Pow(10, float64(r.Intn(13)-3))
	}
	dec, neg, pct, miss := r.Intn(5), r.Intn(3) == 0, r.Intn(5) == 0, pick(r, 0, 0, 4, 10)
	var b strings.Builder
	cell := func(s string) { b.WriteString(strings.ReplaceAll(s, "|", "") + " | ") }
	b.WriteString(":::chart{" + attrs + "}\n| ")
	for _, h := range head {
		cell(h)
	}
	b.WriteString("\n|" + strings.Repeat("--|", cols) + "\n")
	for i := range rows {
		b.WriteString("| ")
		cell(pick(r, word(r), fmt.Sprintf("%d월", i+1), fmt.Sprintf("%d월", i+1)))
		for k := 1; k < cols; k++ {
			switch {
			case miss > 0 && r.Intn(miss) == 0:
				cell(pick(r, "", "-", "—", "n/a", "x", word(r)))
			default:
				v := strconv.FormatFloat(r.Float64()*scale[k], 'f', dec, 64)
				if neg && r.Intn(3) == 0 {
					v = pick(r, "-", "−") + v
				}
				if pct && r.Intn(20) != 0 {
					v += "%"
				} else if r.Intn(30) == 0 {
					v += pick(r, "%", " "+unit)
				}
				cell(v)
			}
		}
		b.WriteString("\n")
	}
	if r.Intn(2) == 0 {
		b.WriteString("\n: " + word(r) + "\n")
	}
	b.WriteString(":::\n")
	return strings.Repeat("\n", r.Intn(3)) + b.String()
}

func randomKPI(r *rand.Rand) string {
	var b strings.Builder
	b.WriteString(":::kpi\n")
	aux := func() string { return pick(r, "▲ ", "+", "▼", "−", "- ", "", "\u3000▲") + word(r) }
	if r.Intn(2) == 0 {
		for range 1 + r.Intn(4) {
			for range pick(r, 1, 1, 1, 2) {
				b.WriteString("용어" + word(r) + "\n")
			}
			for range 1 + r.Intn(3) {
				b.WriteString(": " + aux() + "\n")
			}
			b.WriteString("\n")
		}
	}
	if r.Intn(2) == 0 {
		b.WriteString("\n| a | b | c |\n|--|--|--|\n")
		for range r.Intn(4) {
			fmt.Fprintf(&b, "| %s | %s | %s |\n", word(r), word(r), aux())
		}
	}
	b.WriteString(":::\n")
	return b.String()
}

func number(r *rand.Rand, scale float64, dec int) string {
	return strconv.FormatFloat((r.Float64()*1.2-0.2)*scale, 'f', dec, 64)
}

// ---- 작은 함수

// funcs 는 정한 입력과 되는대로 만든 입력 n 묶음을 넣는다.
func funcs(c *cases, r *rand.Rand, n int) {
	one := func(fn string, out any, args ...any) { c.add(fn, args, []any{out}) }
	one("kpiTags", mdoc.ChartgenTags())
	for _, t := range append(mdoc.ChartTypeNames(), "BAR", "nope", "", " bar", "İ", "lİne", "\xffbar") {
		one("ChartRowLimit", mdoc.ChartRowLimit(t), t)
	}
	num := func(s, unit string) { c.add("parseChartNumber", []any{s, unit}, mdoc.ChartgenNumber(s, unit)) }
	text := func(s string) {
		one("clip", mdoc.ChartgenClip(s), s)
		one("quote", strconv.Quote(s), s)
		one("cellText", strings.Join(strings.Fields(s), " "), s)
	}
	cut := func(s string, size, width float64) {
		one("fitText", mdoc.ChartgenFit(s, size, width), s, size, width)
		one("wrap2", mdoc.ChartgenWrap(s, size, width), s, size, width)
	}
	value := func(v float64) {
		for d := range 5 {
			one("fmtNum", mdoc.ChartgenFmtNum(v, d), v, d)
			one("fmtVal", mdoc.ChartgenFmtVal(v, d), v, d)
		}
		one("niceUp", mdoc.ChartgenNiceUp(v), v)
	}
	ticks := func(lo, hi float64) {
		c.add("niceTicks", []any{lo, hi}, mdoc.ChartgenNiceTicks(lo, hi))
		for _, k := range [][2]int{{5, -1}, {5, 0}, {5, 2}, {6, 6}, {1, 1}, {9, 3}} {
			c.add("alignTicks", []any{k[0], k[1], lo, hi}, mdoc.ChartgenAlignTicks(k[0], k[1], lo, hi))
		}
	}

	for _, s := range []string{"1,234.5", "-3", "−2.25", "+4", "12%", " 12.5 % ", ".5", "1,000,000", "", "-", "—", "–", "·", "N/A", "nA", "12,34", "1e9", "abc",
		"3억", "--3", "1.2.3", "9999999999999999999", "Infinity", "NaN", "0x10", "1000000000000000", "1000000000000000.1", "1000000000000001", "-0", "+-1", "5.", "1,2345",
		"0,123", "٣", "１", "1\u00a0%", "%", "%%", "1%%", "\xff1", "1\xff", "\u30001\u3000", "1_000", "+.5", strings.Repeat("9", 400), "0." + strings.Repeat("0", 400) + "1", "0.1234567890123456789012345"} {
		num(s, "")
		for _, u := range []string{"%", "억", " 0 ", "\xff", "1"} {
			num(s, u)
		}
	}
	num("38.2억 원", "억 원")
	num("38.2 억 원", "억 원")
	num("38.2 억 원%", "억 원")
	num("38.2% 억 원", "억 원")
	for _, s := range []string{"", " ", "\u00a0a \t\v\f\r\n\u0085b\u2028c\u200b ", "\xff \xfe", "a\xe2\x82", "\xc2\xa0\xc2", strings.Repeat("가", 40), strings.Repeat("가", 41), strings.Repeat("\xff", 40),
		strings.Repeat("\xff", 41), "\"\\\n\x00\x7f\u00ad\ufeff\ufffd\U0001f600\U000e0001", "a\xed\xa0\x80b"} {
		text(s)
		for _, w := range []float64{-1, 0, 5, 12, 30, 200, 480} {
			cut(s, 12, w)
		}
	}
	// 비정규수(2.2e-308 아래)는 넣지 않는다 — Go 의 math.Log 가 amd64(어셈블리)와 다른 기계에서 다른 답을 낸다
	for _, v := range []float64{0, math.Copysign(0, -1), 1, -3, 999, 1000, -1000, 1234.5, 1e6, 1e15, -1e15, 0.5, 1.5, 2.5, -0.5, 0.05, 0.125, 0.375, 0.004, 0.0004, -0.00004, 1e-7, 5e-7, 999.9999, 0.000001, 1e-300,
		-0.001, 0.00049, 1234.6} {
		value(v)
	}
	for _, v := range []float64{math.Inf(1), math.Inf(-1), math.NaN()} { // 문서에서는 나오지 않는다
		one("fmtNum", mdoc.ChartgenFmtNum(v, 3), v, 3)
		one("fmtVal", mdoc.ChartgenFmtVal(v, 3), v, 3)
	}
	// 폭이 넘쳐 아래 끝이 -Inf 로 나온다. 문서에서는 나오지 않는다
	c.add("niceTicks", []any{-math.MaxFloat64, 2.7065262960564026e62}, mdoc.ChartgenNiceTicks(-math.MaxFloat64, 2.7065262960564026e62))
	for e := -20; e <= 16; e++ { // floor(log10(10^k)) 의 어긋남
		v := math.Pow10(e)
		value(v)
		ticks(0, 5*v)
		ticks(-v, v)
		ticks(3*v, 3*v)
		ticks(-v, -v)
	}
	// Go 시험의 입력(TestChartNumbers·TestChartAlignTicks)
	for _, l := range [][2]float64{{0, 0}, {0, 44.9}, {-2.5, 13.1}, {0, 2210}, {0, 1}, {-11, 18.4}, {0, 7}, {8.2, 12.6}, {-5, 10}, {-9, -1}, {0, 1e15}, {-1e15, 3},
		{0.0001, 0.0004}, {-3, 0}, {7, 7}, {-7, -7}} {
		ticks(l[0], l[1])
		for _, n := range []int{1, 3, 4, 5, 6, 9} {
			for k0 := -1; k0 <= n; k0++ {
				c.add("alignTicks", []any{n, k0, l[0], l[1]}, mdoc.ChartgenAlignTicks(n, k0, l[0], l[1]))
			}
		}
	}
	for i := range 201 {
		one("pctText", mdoc.ChartgenPct(float64(i)/2000), float64(i)/2000)
	}
	for range n {
		one("pctText", mdoc.ChartgenPct(1), 1.0)
		p := r.Float64() * pick(r, 0.1, 1)
		one("pctText", mdoc.ChartgenPct(p), p)
		a, b := (r.Float64()-0.3)*math.Pow10(r.Intn(18)-3), (r.Float64()-0.3)*math.Pow10(r.Intn(18)-3)
		value(a)
		ticks(min(a, b), max(a, b))
		s := word(r) + word(r)
		text(s)
		cut(s, pick(r, 11.0, 12), r.Float64()*150)
		num(number(r, math.Pow10(r.Intn(14)), r.Intn(6))+pick(r, "", "%", "원", word(r)), pick(r, "", "원", "%"))
	}
}
