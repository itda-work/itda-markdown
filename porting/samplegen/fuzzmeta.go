package main

import (
	"encoding/json"
	"math/rand/v2"
	"slices"
	"strings"

	"github.com/itda-work/itda-markdown/mdoc"
	"github.com/itda-work/itda-markdown/porting/rec"
)

// 고친 글에 다는 머리말과 폴더 기본값. 값의 갈래 하나하나는 edgegen fuzz(just meta-fuzz)가 보므로, 여기서는 본문을 그리는 데 닿는 키를 많이 둔다.

var fuzzMetaLines = []string{
	"title: 제목", "title: [a, b]", "subtitle: 부제", "author: [홍길동, {name: 김철수}]", "date: 2026-10-02", "lang: ko", "lang: en",
	"toc: true", "toc: false", "toc: 네", "toc-depth: 1", "toc-depth: 2", "toc-depth: 6", "toc-depth: 9", "number-sections: true", "number-sections: false",
	"papersize: a4-landscape", "papersize: letter", "theme: classic", "cover: true", "list-style: gongmun", "list-style: gaejosik", "list-style: [plain, gongmun]", "list-style: x",
	"image-margin: 12pt 6", "image-margin: 10%", "image-padding: 1em", "Image-Padding: 2pt",
	"slides: true", "slides: false", "slides:", "slides: 발표", "slides: {level: 1}", "slides: {level: 2, incremental: true}", "slides:\n  level: 3\n  font-scale: 0.8", "slides:\n  font-scale: 9\n  size: big",
	"code: true", "code: false", "code: {line-numbers: true}", "code: {line-numbers: false}", "code:\n  wrap: 1",
	"수신: 각 부서장", "참조: [재무팀, 법무팀]", "결재:\n  담당: 홍길동", "slide: true", "toc_depth: 2", "title: <b>&\"'", "title: '# 제목'", "x: |\n  :::speaker\n  글\n  :::", "x: \"\\u0000\"",
	"# 주석", "", "a: [", "- a", "\tb: 1", "x: *없음", "x: &a 1\ny: *a", ":::notes", "글",
}

func fuzzMetaText(r *rand.Rand) string {
	n := 1 + r.IntN(5)
	if r.IntN(12) == 0 {
		n = 0
	}
	var b strings.Builder
	for range n {
		b.WriteString(fuzzMetaLines[r.IntN(len(fuzzMetaLines))] + "\n")
	}
	return b.String()
}

// fuzzFront 는 둘에 하나꼴로 글 앞에 머리말을 단다. 가끔 여닫는 줄·줄 끝·바이트를 망가뜨린다.
func fuzzFront(r *rand.Rand, src string) string {
	if r.IntN(2) == 0 {
		return src
	}
	pick := func(l ...string) string { return l[r.IntN(len(l))] }
	head := pick("---\n", "---\n", "---\n", "---\n", "--- \n", "\ufeff---\n", "----\n", "\n---\n")
	head += fuzzMetaText(r) + pick("---\n", "---\n", "---\n", "---\n", "---\n", "...\n", "---\t\n", "---", "")
	switch r.IntN(12) {
	case 0:
		at := r.IntN(len(head))
		head = head[:at] + head[min(len(head), at+1+r.IntN(4)):]
	case 1:
		at := r.IntN(len(head) + 1)
		head = head[:at] + fuzzPieces[r.IntN(len(fuzzPieces))] + head[at:]
	case 2:
		head = strings.ReplaceAll(head, "\n", pick("\r\n", "\r"))
	}
	return head + src
}

// fuzzFolder 는 넷에 하나꼴로 Options 의 폴더 기본값을 지어낸 것으로 바꾼다.
func fuzzFolder(r *rand.Rand, opt json.RawMessage) (json.RawMessage, error) {
	if r.IntN(4) > 0 {
		return opt, nil
	}
	folder := make([]mdoc.FolderMeta, 1+r.IntN(2))
	for i, rel := range []string{"_metadata.yml", "../_metadata.yml"}[:len(folder)] {
		folder[i] = mdoc.FolderMeta{Rel: rel, YAML: []byte(fuzzMetaText(r))}
		if r.IntN(10) == 0 {
			folder[i] = mdoc.FolderMeta{Rel: rel, Err: "읽지 못함"}
		}
	}
	slices.Reverse(folder) // 먼 폴더부터
	b, err := rec.Encode(folder)
	if err != nil {
		return nil, err
	}
	fields := map[string]json.RawMessage{}
	if err := json.Unmarshal(opt, &fields); err != nil {
		return nil, err
	}
	fields["FolderMeta"] = b
	return json.Marshal(fields)
}
