package main

import (
	"fmt"
	"hash/fnv"
	"strings"

	"github.com/itda-work/itda-markdown/mdoc"
)

// 넣어 보는 글. 표는 줄바꿈으로 끝나고 차트는 그렇지 않다.
const (
	tableBlock = "<!-- itda-data {\"v\":1} -->\n| 지점 | 매출(원) |\n| :-- | --: |\n| 강남 | 100 |\n\nTable: 지점 매출 · 판1 기준\n"
	chartBlock = "<!-- itda-data -->\n:::chart{type=bar}\n\n| a | b |\n|---|--:|\n| x | 1 |\n\n: 캡\n\n:::"
)

func fnv64(s string) string {
	h := fnv.New64a()
	h.Write([]byte(s))
	return fmt.Sprintf("%016x", h.Sum64())
}

// hash 는 dump 의 지문이다. Go 판이 죽는 글이면 panic 이다.
func hash(src string) (h string) {
	defer func() {
		if recover() != nil {
			h = "panic"
		}
	}()
	return fnv64(dump([]byte(src)))
}

// dump 는 글의 모든 줄과 그 바깥(-1·0·줄 수 + 1·+ 2)에서 자리 찾기 함수를 부른 결과를 한 줄에 하나씩 적는다.
// crates/mdoc/src/spot_samples.rs 의 dump 와 같은 글을 낸다.
func dump(src []byte) string {
	var b strings.Builder
	p := func(format string, args ...any) { fmt.Fprintf(&b, format+"\n", args...) }
	lf := strings.ReplaceAll(strings.ReplaceAll(strings.TrimPrefix(string(src), "\ufeff"), "\r\n", "\n"), "\r", "\n")
	lines := strings.Split(lf, "\n")

	cell, brs, dropped := mdoc.EscapeCell(string(src))
	p("cell %s %d %d", fnv64(cell), brs, dropped)
	for l := -1; l <= len(lines)+2; l++ {
		if t, ok := mdoc.TopBlockAt(src, l); ok {
			attrs := ""
			for _, kv := range t.ChartAttrs {
				attrs += kv[0] + "=" + kv[1] + "\x00"
			}
			p("top %d %s %d-%d %t %t %s", l, t.Kind, t.Start, t.End, t.Closed, t.HasTable, fnv64(attrs))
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
		pos, text, tail := mdoc.InsertText(string(src), l, tableBlock)
		p("text %d %d %s %d", l, pos, fnv64(text), tail)

		// 바꾸기: 다음 줄의 최상위 블록 끝까지, 그리고 한 줄 더. 다음 줄에 블록이 없으면 다음 줄까지
		to := l + 1
		if t, ok := mdoc.TopBlockAt(src, l+1); ok {
			to = max(to, t.End)
		}
		table := strings.TrimSuffix(tableBlock, "\n")
		p("replace %d-%d %t %t %t", l, to, mdoc.ReplaceFitsAt(src, l, to, table), mdoc.ReplaceFitsAt(src, l, to, chartBlock), mdoc.ReplaceFitsAt(src, l, to+1, table))

		// 붙여넣기: 그 줄과 다음 줄을 통째로, 그 줄과 줄바꿈까지, 두 줄의 가운데끼리
		if l < 1 || l >= len(lines) {
			p("paste %d %t", l, mdoc.TabPasteSpot(src, "a\tb\nc", l, l+1))
			continue
		}
		one, two := lines[l-1], lines[l]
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
	}
	return b.String()
}
