package main

// edges 는 표본에 없는 경계의 글이다. 이름이 차례에서 나오므로 새 글은 끝에 더한다.
var edges = []string{
	"", "\n", "\n\n", "\r", "\r\n", "\ufeff", "\ufeff\ufeff글\n", " ", "\t\n", "\v\n", "\f", "\u00a0\n글\n", "\u3000",
	// 줄 끝이 섞인 글
	"가\r나\r\n다\n\r라", "- 가\r\n\r\n> 나\r\r다", "| a |\r\n|---|\r\n| 1 |\r\n\r\nTable: 캡\r\n끝", ":::notes\r가\r\n:::\n나",
	// 한글·이모지·깨진 바이트
	"가나😀다\n\n[^각주]: 😀 글\n    이어짐 😀\n\n끝[^각주] 😀", "\xff\n\n\xed\x95\n", "[^\xff]: 글\n\n본문[^\xff]\n", ":::notes\n\xed\x95 깨짐\n:::\n", "글\x00\n\n\x00\n",
	"👨‍👩‍👧\t표\n가\t나\n",
	// 머리말
	"---\n---\n", "---\n---", "---\ntitle: t\n---", "---\ntitle: t\n...\n글\n", "---\ntitle: t\n---\n\n\n글\n", "---\ntitle: t\n", "---\n: 깨짐 [\n---\n글\n",
	"---\r\ntitle: 가\r\n---\r\n\r\n[^a]: 글\r\n", "---\ntitle: t\n---\n    코드\n", "---\ntitle: t\n---\n: 정의\n", "---  \ntitle: 가나다\n--- \t\n| a |\n|---|\nTable: 캡\n",
	"\ufeff---\ntitle: t\n---\n글\n", "\n---\ntitle: t\n---\n글\n",
	// 각주 정의
	"[^a]: [^b]: 겹침\n\n끝\n", "[^a]:\n    [^b]:\n        글\n\n끝[^a][^b]\n", "> - [^a]: 글\n>       더\n\n끝\n", "[^a]: 글\n\n\n\n", "[^a]:", "[^a]:\n\n\n    늦은 글\n",
	"[^a]: ```\n    코드\n    ```\n끝\n", "[^a]: | a |\n    |---|\n    | 1 |\n\n끝\n", "본문\n[^a]: 하나\n[^a]: 둘\n    셋\n넷\n", "[^a]: 글\n: 정의\n", "용어\n: [^a]: 글\n    더\n\n끝\n",
	"[^a]: 글\n\t\t코드\n\n끝", "- 가\n\n    [^a]: 글\n\n        더\n\n끝[^a]\n", ":::box\n[^a]: 글\n    :::\n더\n:::\n끝\n",
	// 표와 캡션
	"| a |\n|---|\nTable: 캡\n이어짐\n뒤\n", "| a |\n|---|\n\n: 캡\n", "| a |\n|---|\n\n\n\ntable: 캡\n: 정의\n", "| a |\n|---|\n\n    Table: 코드\n", "글\n| a |\n|---|\n| 1 |\n글\n",
	"[a]: /u\n| a |\n|---|\n| 1 |\n", "  | a |\n  |---|\n  | 1 |\n\n  Table: 캡\n", "| a |\n|---|\n\nTable: 캡\n\n: 정의\n",
	// 차트
	":::chart\n", ":::chart\n:::", ":::chart{type=bar unit=\"원\" 가=나}\n글\n\n| a |\n|---|\n\n| b |\n|---|\n:::\n뒤\n", ":::chart\n| a |\n|---|\n\n뒤 문단\n\n# 제목\n",
	"> :::chart\n> | a |\n> |---|\n\n뒤\n", ":::chart\n:::box\n:::\n뒤\n", "::: {.chart}\n| a |\n|---|\n:::\n",
	// 기록 주석과 블록
	"<!-- a -->\n| a |\n|---|\n| 1 |", "<!-- a --> 뒤\n| a |\n|---|\n", "<!-- a\n-->\n| a |\n|---|\n", "<div>\n| a |\n|---|\n\n| b |\n|---|\n", "<!-- a -->\n\n| a |\n|---|\n",
	"<!-- a -->\n:::chart\n| a |\n|---|\n:::\n<!-- b -->\n| b |\n|---|\n\nTable: 캡\n\n[^a]: 글\n", "<!-- 닫히지 않음\n| a |\n|---|\n", "<script>\n\n</script>\n글\n", "<?a\n\n?>\n글",
	"가[^a]\n<!-- a -->\n| a |\n|---|\n\n[^a]: 글\n\n    <!-- b -->\n    | b |\n    |---|\n",
	// 노트
	":::notes\n:::notes\n가\n:::\n", "- :::notes\n  가\n  :::\n\n나\n", "> :::speaker\n> 가\n:::\n나\n", ":::notes\n가\n    :::\n나\n", ":::notes\n- 가\n:::\n나\n",
	":::notes {.box}\n가\n:::\n", ":::speaker\n:::notes\n가\n:::\n나\n:::\n", ":::notes\n", ":::notes", "[^a]: 글\n\n    :::notes\n    가\n    :::\n\n끝[^a]\n",
	// 닫히지 않은 끝
	"가\n\n```\n나\n\n\n", "가\n\n- ```\n  나\n", "가\n\n> ```\n> 나\n> ```\n", "$$\nx\n", "$$\nx\n$$", "- $$\n  x\n\n", ":::box\n```\n나\n:::\n", "~~~\n", "    코드\n\n    코드\n\n\n", "<div>\n\n",
	// 들여 쓴 이어짐과 정의 표지
	"[a]: /u\n     이어짐\n: 정의\n", "글\n\n   : 표지\n", "글\n\n    : 코드\n", "글\n:\n", "용어\n\n: 정의\n\n    더\n\n글\n", "글\n    이어짐\n\n    코드\n", "[a]: /u\n[b]: /v\n\t이어짐\n",
	// 탭 줄
	"a\tb\nc\td", "\ta\tb\n\tc\td\n", "글\n\n    코드\n\n\n    코드\n", ":::box\na\tb\nc\td\n:::\n", "- a\tb\n  c\td\n", "a\tb\n\t\nc\td\n", "# a\tb\nc\td\n", "`a\tb\nc`\td\n",
	// 붙은 블록
	"# 가\n## 나\n글\n***\n글\n===\n- 가\n> 나\n", "*\n\t$$0", "-\n\n  글\n", "1.\n2.\n", "***", "\\\n", "[a]: /u", "[a]: /u\n\n\n글\n",
	// 닫히지 않은 차트 뒤에 각주 목록이 오는 글, 끝의 빈 줄이 여럿인 닫히지 않은 수식, 뒤 글을 삼키는 글을 넣어 볼 글
	":::chart\n| a |\n|---|\n\n글[^a]\n\n[^a]: 정의\n", "$$\nx\n\n\n", "글\n\n뒤\n",
	// 따옴표 칸
	"a\t\"x\ty\"\nc\td\n", "a\t\"x\ny\"\nc\td\n", "\"가 \"\"나\"\"\"\tb\n\"c\"\t\"d\n",
}
