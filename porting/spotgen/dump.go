package main

import (
	"fmt"
	"hash/fnv"
	"strings"
	"sync"
	"sync/atomic"

	"github.com/itda-work/itda-markdown/mdoc"
)

// 넣어 보는 글. 표는 줄바꿈으로 끝나고 차트는 그렇지 않다. openBlock 은 닫히지 않아 뒤 글을 삼킨다.
const (
	openBlock  = "<!-- a -->\n:::chart\n| a |\n|---|\n"
	tableBlock = "<!-- itda-data {\"v\":1} -->\n| 지점 | 매출(원) |\n| :-- | --: |\n| 강남 | 100 |\n\nTable: 지점 매출 · 판1 기준\n"
	chartBlock = "<!-- itda-data -->\n:::chart{type=bar}\n\n| a | b |\n|---|--:|\n| x | 1 |\n\n: 캡\n\n:::"
)

func fnv64(s string) string {
	h := fnv.New64a()
	h.Write([]byte(s))
	return fmt.Sprintf("%016x", h.Sum64())
}

// tableText 는 표의 줄 범위와 글의 지문이다.
func tableText(t mdoc.Table, ok bool) string {
	if !ok {
		return "-"
	}
	var b strings.Builder
	add := func(cells ...string) { b.WriteString(strings.Join(cells, "\x00") + "\x01") }
	add(t.Align...)
	add(t.Notes...)
	add(t.Caption, t.CaptionPrefix, t.HeadPrefix, t.Prefix)
	add(t.Header...)
	for _, r := range t.Rows {
		add(r...)
	}
	return fmt.Sprintf("%d-%d,%d-%d,%t,%t,%s", t.Start, t.End, t.CaptionStart, t.CaptionEnd, t.InChart, t.Tabs, fnv64(b.String()))
}

func tabText(text string) string {
	t, err := mdoc.TabTable(text)
	return tableText(t, err == nil)
}

// hash 는 dump 의 지문이다. Go 판이 죽는 글이면 panic 이다. 글의 줄들을 workers 개로 나눠 부른다.
func hash(src string, workers int) string {
	s, ok := dump([]byte(src), workers)
	if !ok {
		return "panic"
	}
	return fnv64(s)
}

// dump 는 글의 모든 줄과 그 바깥(-1·0·줄 수 + 1·+ 2)에서 자리 찾기 함수를 부른 결과를 한 줄에 하나씩 적는다.
// crates/mdoc/src/spot_samples.rs 의 dump 와 같은 글을 낸다. Go 판이 죽으면 거짓이다.
func dump(src []byte, workers int) (string, bool) {
	lf := strings.ReplaceAll(strings.ReplaceAll(strings.TrimPrefix(string(src), "\ufeff"), "\r\n", "\n"), "\r", "\n")
	lines := strings.Split(lf, "\n")
	parts := make([]string, len(lines)+5) // 첫 칸은 줄과 무관한 것, 그다음이 -1 줄부터다
	// 줄 l 의 최상위 블록은 l 과 l-1 에서 쓴다 — 한 번만 부른다
	tops := make([]func() (mdoc.TopBlock, bool), len(parts)+1)
	for i := range tops {
		tops[i] = sync.OnceValues(func() (mdoc.TopBlock, bool) { return mdoc.TopBlockAt(src, i-2) })
	}
	var dead atomic.Bool
	each(len(parts), workers, func(i int) {
		defer func() {
			if recover() != nil {
				dead.Store(true)
			}
		}()
		if i == 0 {
			cell, brs, dropped := mdoc.EscapeCell(string(src))
			parts[i] = fmt.Sprintf("cell %s %d %d\n", fnv64(cell), brs, dropped)
		} else {
			parts[i] = dumpLine(src, lines, i-2, tops[i], tops[i+1])
		}
	})
	return strings.Join(parts, ""), !dead.Load()
}

// dumpLine 은 줄 l 의 결과다. top 과 nextTop 은 그 줄과 다음 줄의 TopBlockAt 이다.
func dumpLine(src []byte, lines []string, l int, top, nextTop func() (mdoc.TopBlock, bool)) string {
	var b strings.Builder
	p := func(format string, args ...any) { fmt.Fprintf(&b, format+"\n", args...) }
	if t, ok := top(); ok {
		attrs := ""
		for _, kv := range t.ChartAttrs {
			attrs += kv[0] + "=" + kv[1] + "\x00"
		}
		p("top %d %s %d-%d %t %s %s", l, t.Kind, t.Start, t.End, t.Closed, tableText(t.Table, t.HasTable), fnv64(attrs))
	}
	if t, ok := mdoc.TabBlockAt(src, l); ok {
		p("tabs %d %s", l, tableText(t, true))
	}
	if n, ok := mdoc.NotesAt(src, l); ok {
		p("notes %d %d-%d %d-%d %s", l, n.Open, n.Close, n.InnerStart, n.InnerEnd, fnv64(n.Inner))
	}
	if s, ok := mdoc.NoteSlotAt(src, l); ok {
		p("slot %d %d %t %t", l, s.Line, s.PadBefore, s.PadAfter)
	}
	spot := func(what string, s mdoc.InsertSpot, ok bool) {
		if ok {
			p("%s %d %d", what, l, s.Line)
		} else {
			p("%s %d %q", what, l, s.Kind)
		}
	}
	s, ok := mdoc.InsertSpotAt(src, l)
	spot("insert", s, ok)
	s, ok = mdoc.InsertFitsAt(src, l, tableBlock)
	spot("fits-table", s, ok)
	s, ok = mdoc.InsertFitsAt(src, l, chartBlock)
	spot("fits-chart", s, ok)
	s, ok = mdoc.InsertFitsAt(src, l, openBlock)
	spot("fits-open", s, ok)
	pos, text, tail := mdoc.InsertText(string(src), l, tableBlock)
	p("text %d %d %s %d", l, pos, fnv64(text), tail)

	// 바꾸기: 다음 줄의 최상위 블록 끝까지, 그리고 한 줄 더. 다음 줄에 블록이 없으면 다음 줄까지
	to := l + 1
	if t, ok := nextTop(); ok {
		to = max(to, t.End)
	}
	table := strings.TrimSuffix(tableBlock, "\n")
	p("replace %d-%d %t %t %t", l, to, mdoc.ReplaceFitsAt(src, l, to, table), mdoc.ReplaceFitsAt(src, l, to, chartBlock), mdoc.ReplaceFitsAt(src, l, to+1, table))

	// 붙여넣기: 그 줄과 다음 줄을 통째로, 그 줄과 줄바꿈까지, 두 줄의 가운데끼리
	if l < 1 || l >= len(lines) {
		p("paste %d %t", l, mdoc.TabPasteSpot(src, "a\tb\nc", l, l+1))
		return b.String()
	}
	one, two := lines[l-1], lines[l]
	p("tsv %d %s %s", l, tabText(one+"\n"+two), tabText(strings.Join(lines[l-1:min(l+3, len(lines))], "\n")))
	last := l + 1
	if two == "" {
		last = l // 줄바꿈으로 끝나는 글이다
	}
	mid := two[:len(two)/2]
	midLast := l + 1
	if mid == "" {
		midLast = l
	}
	p("paste %d %t %t %t", l, mdoc.TabPasteSpot(src, one+"\n"+two, l, last), mdoc.TabPasteSpot(src, one+"\n", l, l),
		mdoc.TabPasteSpot(src, one[len(one)/2:]+"\n"+mid, l, midLast))
	return b.String()
}
