package main

import "strings"

// readCases 는 그림 시험 가운데 읽개만 부르는 것의 원문이다. samplegen 은 `Render` 를 부른 입력만 거두므로 여기에 적는다.
// 읽은 값 가운데 SVG 에 드러나지 않는 것은 Rust 의 단위 시험이 따로 본다(crates/diagram/src 의 종류마다의 시험).
var readCases = []struct {
	kind, test string
	srcs       []string
}{
	{"classdiag", "TestParseStatements", []string{
		"classDiagram\nA <|-- B",
		"classDiagram\nA --|> B",
		"classDiagram\nA *-- B\nC o-- D\nE <.. F\nG ..> H",
		"classDiagram\nA <|--|> B\nA *--o B\nA <--> B",
		"classDiagram\nA -- B : 잇는다\nA .. B",
		"classDiagram\n고객 \"1\" --> \"*\" 주문 : 주문한다",
		"classDiagram\nA \"0..1\" -- B\nA -- \" 1..* \" B",
		"classDiagram\nAo--B\nA o--B\nA --o B",
		"classDiagram\nA --> A : 자기",
		"classDiagram\nclass 고객",
		"classDiagram\nclass 고객 {\n  +이름 String\n  -전화$\n  +주문하기(상품) 주문\n  +합계()* \n}",
		"classDiagram\nclass A {}\nclass B { }\nclass C { +x }",
		"classDiagram\nclass A2\n<<abstract>> A2\nclass B <<service>>\nclass C {\n<<interface>>\n+f()\n}",
		"classDiagram\nA : +a\nA : -b\nA : #c\nA : ~d\nA : e$\nA : f*\nA : + g",
		"classDiagram\nA : f() int\nA : g(a, b) List$\nA : h()$\nA : + i( x )",
		"classDiagram\nA : 값 = 1\nA : 경로/이름\nA : #35;태그\nA : x#59;y",
		"classDiagram\ndirection LR\nclass A\ndirection  RL",
		"classDiagram\naccTitle: 제목\naccDescr {\n  둘째\n}\nclass A",
		"classDiagram\nclass 목록~T~",
		"classDiagram\nclass 목록~T~\n목록~T~ <|-- 구현\n목록 : +크기() int",
		"classDiagram\nclass A\nA~T~ --> B~U~\nclass B~V~\nB~W~ : +x",
		"classDiagram\nA~T~ \"1\" --> \"*\" B~K, V~ : 담는다\nA~X~ .. B",
		"classDiagram\nA~T~o--B\nA~T~--o B1",
		"classDiagram\nclass Map~K,V~ {\n+목록 List~int~\n+찾기(키 List~K~) Map~K, V~\n}",
		"classDiagram\nclass A~T~ <<interface>>\nclass B~가나_다~:::hot\nclass C~T1, T2~ { +x }\n<<service>> B~Z~",
		"classDiagram\nclass 고객~linker~\nclass 상품~notes, hrefs~",
		"classDiagram\nA : ~목록 List~int~\nA : 행렬 Array~Array~int~~$\nA : +f(a List~T~, b Map~K, V~) Map~K, V~*\nA : ~g~T~(x) T",
		"classDiagram\nA : 값 List~#35;~\nA : #35;~T~ x",
		"classDiagram-v2\nclass A",
	}},
	{"classdiag", "TestDirectiveLines", []string{
		"classDiagram\nclass A {\n  %% 메모\n  +x\n}",
	}},
	{"er", "TestParseStatements", []string{
		"erDiagram\nA",
		"erDiagram\nA[별칭]",
		"erDiagram\nA[\"고객 계정\"]",
		"erDiagram\nA {\n  string id PK \"번호\"\n  int? qty\n}",
		"erDiagram\nA {}\nB { }\nC[c] {\n}",
		"erDiagram\nA {\n t1 a\n t2 b\n t3 c\n}\nA {\n t4 d\n}",
		"erDiagram\nA\nA[첫째]\nA[둘째]",
		"erDiagram\nA ||--o{ B : places",
		"erDiagram\nA |o..o| B : \"선택 관계\"",
		"erDiagram\nA }|--|{ B : x\nA }o..|| B : \"\"",
		"erDiagram\nA ||--o{ A : self",
		"erDiagram\nB ||--|| A : r\nA[에이]",
		"erDiagram\ndirection LR\nA\ndirection rl",
		"erDiagram\nDirection Bt\nA",
		"erDiagram\nA:::c1,c2\nB[b]:::c {\n s x\n}\nA:::c ||--o{ B:::d : r",
		"erDiagram\naccTitle: 이름\naccDescr: 설명 #35; ; #\nA",
		"erDiagram\naccDescr: 앞\naccDescr {\n}\nA",
		"erDiagram\naccDescr {\n  첫 줄\n  둘째 줄\n}\nA",
		"erDiagram\n%% 주석\nA {\n  %% 블록 안 주석\n  string a\n}",
		"erDiagram\nA[\"비율 #35; #quot;x#quot;\"]",
		"erDiagram\n고객_정보 {\n  문자열 이름_1 FK \"설명 a_b\"\n}",
		"erDiagram\nA {\n  decimal(10,2) price PK,FK , UK\n  string[] tags\n}",
		"erDiagram\nA {\n  string pkey\n  string fk_x\n}",
		"%%{init: {\"theme\": \"dark\"}}%%\nerDiagram\nA",
		"erDiagram\n  A  \r\n\tB\t",
		"erDiagram\nA {\n  PKey x\n}",
	}},
	{"state", "TestParseStatements", []string{
		"stateDiagram\nA",
		"stateDiagram-v2\nA",
		"stateDiagram-v2\n  A : 첫째  \nA : 둘째\nA: 셋째",
		"stateDiagram-v2\nstate \"보이는 이름\" as A\nA : 덧붙임",
		"stateDiagram-v2\n[*] --> A\nA --> B : 다음\nB --> [*]\n[*] --> B",
		"stateDiagram-v2\nA-->B\nA-->A\nA --> B:x\n[*]-->[*]",
		"stateDiagram-v2\nstate 갈래 <<fork>>\nstate 합류 <<JOIN>>\nstate 고름 <<choice>>\n갈래 --> 합류",
		"stateDiagram-v2\ndirection LR\nA\ndirection bt",
		"stateDiagram-v2\n접수 --> 포장\nstate 배송 {\n  [*] --> 포장\n  포장 --> 출고\n  출고 --> [*]\n}\n출고 --> 완료",
		"stateDiagram-v2\nstate \"배송 단계\" as 배송 {\n  가\n}\nstate 나머지 {\nB\n}",
		"stateDiagram-v2\nA:::강조 --> B:::x : 라벨\nC:::y\nD:::z : 설명",
		"stateDiagram-v2\nA : 비율 #35; 와 #quot;\nA --> B : a : b",
		"stateDiagram-v2\naccTitle: 제목 ; # 끝\naccDescr {\n 첫 줄\n %% 메모\n 둘째 }\nA",
		"---\ntitle: 캡션\n---\nstateDiagram-v2\n%% 주석\n%%\nA\n  %%  ",
		"stateDiagram-v2\nstate 묶음 {\n%%\nA\n}",
		"stateDiagram-v2\nA : #lt;#gt;#amp;#apos;#num;#semi; #169; #8364;\naccTitle: 기호 #169;",
	}},
	{"gantt", "TestReviewR1", []string{
		"gantt\ndateFormat YYYY-MM-DD HH:mm\ninclusiveEndDates\na :2026-01-01 09:00, 2026-01-01 09:30\nb :1h",
	}},
	{"gantt", "TestReviewR2", []string{
		"gantt\ntickInterval 2week\na :1500-01-05, 12w",
		"gantt\na :1500-01-05, 12w",
		"gantt\ntickInterval 2week\na :0001-01-05, 12w",
		"gantt\na :0001-01-05, 12w",
		"gantt\ntickInterval 2week\na :2500-01-05, 12w",
		"gantt\na :2500-01-05, 12w",
		"gantt\ntickInterval 2week\na :9999-01-05, 12w",
		"gantt\na :9999-01-05, 12w",
		"gantt\ntickInterval 2week\na :1969-01-05, 12w",
		"gantt\na :1969-01-05, 12w",
		"gantt\ntickInterval 2week\na :2026-01-05, 12w",
		"gantt\na :2026-01-05, 12w",
		"%% 메모\ngantt\na :1900-01-01, 100y",
		"gantt\na :a, 0000-01-01, 1d\nb :after a, 1d\nc :c, 0000-12-30, 1d\nd :d, 0000-06-01, 1d\ne :after d c, 1d\nf :f, 0000-12-31, 2d\ng :after d f, 1d\nh :after d, 1d",
	}},
	{"gantt", "TestReviewR3", []string{
		"gantt\ninclusiveEndDates\na :2026-01-05, 2026-01-10",
		"gantt\na :2026-01-05, 2026-01-10\ninclusiveEndDates",
		"gantt\na :2026/01/05, 5d\ndateFormat YYYY/MM/DD",
	}},
	{"sequence", "TestParseStatements", []string{
		"sequenceDiagram\nX->>Y: 가\nY->>Z: 나",
		"sequenceDiagram\nparticipant A as 앨리스\nparticipant A\nA->>A: x",
		"sequenceDiagram\nparticipant A\nparticipant A as 밥\nA->>A: x",
		"sequenceDiagram\nparticipant AlS as Alice Smith\nAlS->>B: x",
	}},
	{"sequence", "TestReviewR1", []string{
		"sequenceDiagram\nparticipant A\nbox one\nparticipant A\nparticipant B\nend\nA->>B: x",
		"sequenceDiagram\nbox " + strings.Repeat("가", 100) + "\nparticipant A\nend\nA->>A: x",
		"sequenceDiagram\nbox transparent Team\nparticipant A\nend\nA->>A: x",
		"sequenceDiagram\nbox NotAColor Team\nparticipant A\nend\nA->>A: x",
		"sequenceDiagram\nautonumber 9999 33\nA->>A: x\nA->>A: y\nA->>A: z",
	}},
	{"sequence", "TestReviewR2", []string{
		"sequenceDiagram\nbox red-team Title\nparticipant A\nend",
		"sequenceDiagram\nparticipant A\naccTitle: description; A-xB: phantom",
		"sequenceDiagram\nparticipant A\naccDescr: 설명; activate B; # 메모",
	}},
	{"sequence", "TestReviewR3", []string{
		"sequenceDiagram\naccDescr { 설명 }\nA->>B: x",
		"sequenceDiagram\naccDescr {\n설명\n}  \nA->>B: x",
	}},
	{"sequence", "TestReviewR4", []string{
		"sequenceDiagram\nparticipant A\nbreaK check\nA->>A: ok\nend",
		"sequenceDiagram\nbox Canvas Team\nparticipant A\nend",
		"sequenceDiagram\nbox ButtonText Team\nparticipant A\nend",
		"sequenceDiagram\nbox canvastext Team\nparticipant A\nend",
		"sequenceDiagram\nbox ThreeDFace Team\nparticipant A\nend",
		"sequenceDiagram\nbox Team A\nparticipant A\nend",
		"sequenceDiagram\nrect Canvas\nA->>A: x\nend",
		"sequenceDiagram\nrect AccentColor\nA->>A: x\nend",
		"sequenceDiagram\nrect WindowText\nA->>A: x\nend",
		"sequenceDiagram\nrect revert-layer\nA->>A: x\nend",
	}},
	{"sequence", "TestReviewR5", []string{
		"sequenceDiagram\naccDescr {\n앞\n}\naccDescr {  }\nA->>A: x",
	}},
	{"timeline", "TestReviewR1", []string{
		"timeline\nTITLE 연혁\nSECTION 성장기\n2026 : 사건",
	}},
	{"timeline", "TestReviewR2", []string{
		"timeline\n2026 : 첫째\nsection B\n: 둘째",
	}},
	{"timeline", "TestReviewR3", []string{
		"timeline\naccDescr { style:x#35; }\n2026 : 사건",
		"timeline\naccDescr {\nstyle:x#35;\n}\n2026 : 사건",
		"timeline\ntitle 제목 style:x#35;\n2026 : style:x#35;\n: classDef:y#ff0000;",
		"timeline\naccDescr: classDef:z#00ff00;\n2026 : 사건",
	}},
}

// addReads 는 읽개만 부르는 시험의 원문을 그린 표본이다. 받지 않는 원문은 오류가 답이다.
func addReads(s *set) {
	for _, c := range readCases {
		for _, src := range c.srcs {
			r, err := renders[c.kind](src)
			s.add("diagram/"+c.kind+".Render", "read:"+c.test, []any{src}, []any{r, err})
		}
	}
}
