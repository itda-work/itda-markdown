package main

import (
	"fmt"
	"strings"
)

// edges 는 표본과 문서에 없는 경계의 글이다. 틀리게 옮겨도 다른 입력으로는 드러나지 않던 곳을 묶는다.
func edges() []input {
	var ret []input
	add := func(name, src string) { ret = append(ret, input{"edge:" + name, []byte(src)}) }

	add("task-upper-x", "- [X] a\n- [x] b\n- [ ] c\n")
	add("crlf-hard-break", "a  \r\nb\r\n")
	add("crlf-hard-breaks", "a   \r\nb\\\r\nc \r\nd\r\n\r\n`e  \r\nf`\r\n")
	// 탭을 쪼갠 자리(padding)
	add("tab-code-lines", "\ta\n\t \n\t>")
	add("tab-fence-end", "  ```\n\t")
	add("tab-quote-definition", ">\t[a]:/u\n\n[a]\n")
	add("tab-quote-title", "> [a](/u \"x\n>\ty\n>\t\tz\")\n")
	add("tab-list-title", "-\t[a](/u \"x\n\ty\n\t  z\")\n")
	add("www-email", "www.x@y.1a www.x@y.a\n")
	add("data-urls", "![a](data:image/webp;base64,AA) ![b](data:image/png;x) ![c](data:image/gif;x) ![d](data:image/jpeg;x)\n"+
		"![e](data:image/svg+xml;x) [f](DATA:IMAGE/WEBP;x) [g](data:image/webp)\n")
	add("url-unicode-digit", "http://a.co:٣/x http://a.co:3/x\n")
	// full 조만 panic 한다
	add("heading-id-number", "# a {id=1}\n\nb\n")
	// 이름 999 바이트 상한. 겹친 [ 는 바깥 [ 부터 안쪽 [ 까지를 센다
	for n := 995; n <= 1000; n++ {
		add(fmt.Sprintf("label-nested-%d", n), "["+strings.Repeat("x", n)+"[ c [b](/u) d")
	}
	for n := 998; n <= 1001; n++ {
		name := strings.Repeat("y", n)
		add(fmt.Sprintf("label-full-%d", n), "[a]["+name+"]\n\n["+name+"]: /u\n")
	}
	// Rust 판은 128 겹까지만 읽는다. 그 위는 원본과 다르다(crates/goldmark/README.md)
	for _, n := range []int{65, 127, 128} {
		add(fmt.Sprintf("attribute-depth-%d", n), "# a {a="+strings.Repeat("[", n)+"1"+strings.Repeat("]", n)+"}\n")
	}
	return ret
}
