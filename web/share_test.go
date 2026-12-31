package web

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

// 이 파일의 시험이 node 로 돌리는 글은 testdata/share_*.cjs 다 — Rust 시험(crates/web/tests)과 같은 파일을 돌린다.

// srcFile 은 node 가 읽을 소스를 임시 파일로 두고 경로를 돌려준다 — 환경 변수 하나로 넘기면 Linux 의 문자열 하나 상한
// (MAX_ARG_STRLEN 128KiB)에 걸린다(share.js 가 그보다 크다).
func srcFile(t *testing.T, src string) string {
	t.Helper()
	p := filepath.Join(t.TempDir(), "share-src.js")
	if err := os.WriteFile(p, []byte(src), 0o600); err != nil {
		t.Fatal(err)
	}
	return p
}

// 보기 화면의 확장 훅(itda-hyve#617 리뷰 3회차 [2]): 훅이 던져도 hook 은 던지지 않고(콘솔 오류 한 줄) 그리기 길이 이어진다. share.js 의
// ext·hook 정의를 그대로 떼어 node 로 돌린다 — 던지는 훅·없는 훅·인자 전달.
func TestShareHookContained(t *testing.T) {
	b, err := os.ReadFile("share.js")
	if err != nil {
		t.Fatal(err)
	}
	src := string(b)
	a := strings.Index(src, "  let ext = {};\n")
	z := strings.Index(src[max(a, 0):], "\n  };\n")
	if a < 0 || z < 0 {
		t.Fatal("share.js 에서 ext·hook 정의를 찾지 못함")
	}
	node, err := exec.LookPath("node")
	if err != nil {
		if os.Getenv("ITDA_MARKDOWN_STRICT") == "1" {
			t.Fatal("node 가 없어 실행 검사를 할 수 없다")
		}
		t.Skip("node 가 없어 실행 검사를 건너뜀")
	}
	js := src[a:a+z+len("\n  };\n")] + readText(t, "testdata/share_hook.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "HOOK OK" {
		t.Fatalf("훅이 던지면 그리기가 이어져야 함: %v\n%s", err, out)
	}
}

// 정식 이름과 옛 이름(itda-hyve#625): pager.js·slides.js·share.js 는 window.ItdaPager·ItdaSlides·ItdaShare 로 내보내고 옛 이름
// window.HyvePager·HyveSlides·HyveShare 는 같은 객체다(한 번에 대입 — 갈라지지 않는다). share.js 는 document 가 없으면 화면을
// 시작하지 않으므로 node 에서 셋을 차례로 실어 본다. 탭 제목: 앱 이름 자리가 채워지면 「제목 — 앱」, 비었거나 자리 글자 그대로면 제목만.
func TestGlobalNamesAndTitle(t *testing.T) {
	node, err := exec.LookPath("node")
	if err != nil {
		if os.Getenv("ITDA_MARKDOWN_STRICT") == "1" {
			t.Fatal("node 가 없어 실행 검사를 할 수 없다")
		}
		t.Skip("node 가 없어 실행 검사를 건너뜀")
	}
	js := readText(t, "testdata/share_names.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "NAMES OK" {
		t.Fatalf("전역 이름·탭 제목: %v\n%s", err, out)
	}
}

// 공유 화면 틀(itda-hyve#625): 모듈 글에 앱 이름을 박지 않는다 — share.html 은 앱 이름 자리(<meta name="application-name">)를 두고
// share.js 는 탭 제목을 docTitle 로만 만든다(「 — <앱 이름>」 글자를 직접 쓰지 않는다).
func TestShareNoAppName(t *testing.T) {
	for _, f := range []string{"share.html", "share.js"} {
		b, err := os.ReadFile(f)
		if err != nil {
			t.Fatal(err)
		}
		if strings.Contains(string(b), "Itda Hyve") {
			t.Errorf("%s 에 앱 이름이 박혀 있음", f)
		}
	}
	html, _ := os.ReadFile("share.html")
	if !strings.Contains(string(html), `<meta name="application-name" content="{{APP_NAME}}">`) {
		t.Error("share.html 에 앱 이름 자리가 없음")
	}
	js, _ := os.ReadFile("share.js")
	if n := strings.Count(string(js), "document.title = docTitle("); n != 2 {
		t.Errorf("share.js 의 탭 제목이 docTitle 을 지나지 않음(%d 곳)", n)
	}
}

// YouTube 블록(mdoc youtube.go)의 공유 화면 쪽: 따라가기 중 정지 문지기 ytFollowGate 는 발표 슬라이드(kind "slide")의 번호가 직전에
// 따라간 번호와 다를 때만 참이다 — 같은 번호 재적용(조각 넘김·다시 맞춤)·내용 위치(kind "pos")는 멈추지 않고, pos 는 기억한 번호도
// 바꾸지 않는다. 화면 배선은 글로 본다: 재생은 호스트 부품 YT(pick — ItdaYT·HyveYT)를 쓰고, 틀 주소는 youtube-nocookie·referrerpolicy
// strict-origin, 따라가기(scrollToFollow)는 문지기가 참일 때만, 다시 그리기(render)·끝난 화면(showEnded)은 늘 멈춘다.
func TestShareYouTubeFollowGate(t *testing.T) {
	node := needNode(t)
	js := readText(t, "testdata/share_ytgate.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "GATE OK" {
		t.Fatalf("ytFollowGate: %v\n%s", err, out)
	}
	b, err := os.ReadFile("share.js")
	if err != nil {
		t.Fatal(err)
	}
	src := string(b)
	for _, want := range []string{
		`const YT = hostPart("YT");`,
		`const YT_EMBED = "https://www.youtube-nocookie.com/embed/";`,
		`referrerPolicy: "strict-origin",`,
		`inScope: a => $("viewer").contains(a),`,
		"    if (ytFollowChanged(i, kind)) ytStop();",
		"    if (state.ended) return;\n    ytStop();",
		"    state.ended = true;\n    linked.stop();\n    ytStop();",
	} {
		if !strings.Contains(src, want) {
			t.Errorf("share.js 에 %q 없음", want)
		}
	}
	html, _ := os.ReadFile("share.html")
	if !strings.Contains(string(html), `<script src="{{BASE}}/_/yt.js"></script>`) {
		t.Error("share.html 이 호스트 부품 yt.js 자리를 싣지 않음")
	}
}

// 발표 꼴 따라가기의 화면 연결(itda-work/itda-hyve#362 리뷰 1회차 [2]): share.js 의 fol 선언(align·release)을 그대로 떼어 node 로
// 돌린다 — follower 는 받은 선택을 돌려주는 가짜이고 followAction 은 같은 파일의 진짜다. 보는 것 셋:
// 쪽 보기에서 발표 슬라이드를 맞추면 슬라이드로 다시 그리는지(state.chosen = "slides"), 이미 슬라이드면 다시 그리지 않고 맞추는지,
// 슬라이드 문서를 슬라이드로 보던 중 풀리면 다시 그리지 않는지(release).
func TestShareFollowerWiring(t *testing.T) {
	b, err := FS.ReadFile("share.js") // 내장 FS 로 읽어 go test -overlay 변이가 닿는다
	if err != nil {
		t.Fatal(err)
	}
	src := string(b)
	a := strings.Index(src, "  const fol = follower({\n")
	z := strings.Index(src[max(a, 0):], "\n  });\n")
	if a < 0 || z < 0 {
		t.Fatal("share.js 에서 fol 선언을 찾지 못함")
	}
	node, err := exec.LookPath("node")
	if err != nil {
		if os.Getenv("ITDA_MARKDOWN_STRICT") == "1" {
			t.Fatal("node 가 없어 실행 검사를 할 수 없다")
		}
		t.Skip("node 가 없어 실행 검사를 건너뜀")
	}
	decl := src[a : a+z+len("\n  });\n")]
	js := readText(t, "testdata/share_follower.cjs")
	cmd := exec.Command(node, "-e", js)
	cmd.Env = append(os.Environ(), "DECL="+decl, "SRC_FILE="+srcFile(t, src))
	out, err := cmd.CombinedOutput()
	if err != nil || string(out) != "FOL OK" {
		t.Fatalf("발표 꼴 따라가기 연결: %v\n%s", err, out)
	}
}

// 처음 보기 꼴(itda-hyve#673): 필드가 없으면 chosen 은 비어 지금처럼 폭으로 고르고, look 은 처음 값일 뿐이라 이미 고른 꼴(따라가기·이 탭에서 사람이 고른 꼴)이 이긴다.
// 폴더 공유: 상대 링크 풀기(docLink)·목록 그리기(fileTreeHTML)·목록이 없으면 사이드바를 건드리지 않음(mountFiles).
func TestShareFolderParts(t *testing.T) {
	node := needNode(t)
	js := readText(t, "testdata/share_folder.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "FOLDER OK" {
		t.Fatalf("폴더 공유 부품: %v\n%s", err, out)
	}
}

// 연결 복구는 공유 생존과 문서 가용성을 가른다: 끊길 때마다 지금 문서의 view 와 폴더면 목록을 다시 받고(resync), 문서 없음이면 오류 view 와 최신 목록을, 표시 없는 404·403 이면 끝남을
// 보인다. 문서 없음이면 스트림이 404 라 알림이 오지 않으므로 backoff 재시도가 목록과 본문을 잇는다. 단일 파일은 같은 절차에서 목록을 건드리지 않는다.
func TestShareFolderRecovery(t *testing.T) {
	node := needNode(t)
	js := readText(t, "testdata/share_recovery.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "RECOVERY OK" {
		t.Fatalf("연결 복구: %v\n%s", err, out)
	}
}

// 같은 주소 공유의 잠시 닫힘(itda-hyve#705 3절): stop 의 까닭 paused·hello 의 keep 뒤 끊김은 끝이 아니다. 404·망 실패는 재시도, 403 만 끝, 다시 붙으면 새로 고침 없이 띠가 사라지고
// 바뀐 문서를 받는다. 24시간 뒤 멈춘다. keep 이 아닌 공유는 그대로다(끊김 뒤 404 는 끝, TestShareFolderRecovery 도 본다).
func TestSharePausedResume(t *testing.T) {
	node := needNode(t)
	js := readText(t, "testdata/share_paused.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "PAUSED OK" {
		t.Fatalf("잠시 닫힘: %v\n%s", err, out)
	}
}

// 잠시 닫힘 띠: 문서를 지우는 끝난 화면을 부르지 않는다 — 띠는 share.css 에서 흐름 밖에 떠 있어 쪽 나눔·굴림 자리를 건드리지 않는다. 자리는 share.js 가 처음 쓸 때 .main 에 만든다.
func TestSharePauseBandParts(t *testing.T) {
	read := func(n string) string {
		b, err := os.ReadFile(n)
		if err != nil {
			t.Fatal(err)
		}
		return string(b)
	}
	css := read("share.css")
	if !strings.Contains(css, ".pause-band { position: absolute;") || !strings.Contains(css, ".pause-band[hidden] { display: none; }") {
		t.Error("띠가 흐름 밖에 있어야 함")
	}
	src := read("share.js")
	a := strings.Index(src, "    paused: (st, retry) => {\n")
	z := strings.Index(src[max(a, 0):], "\n    },\n")
	if a < 0 || z < 0 {
		t.Fatal("share.js 에서 paused 를 찾지 못함")
	}
	body := src[a : a+z]
	if strings.Contains(body, "showEnded") || strings.Contains(body, `"pages"`) {
		t.Errorf("띠가 문서를 건드림:\n%s", body)
	}
	// 「지금 다시 잇기」(itda-hyve#728 후속): 키보드로 닿는 button, 알림(role="status")은 글 칸에만, 띠가 누름을 흘려보내도 단추는 받는다
	if !strings.Contains(body, `createElement("button")`) || !strings.Contains(body, `msg.setAttribute("role", "status")`) || strings.Contains(body, `band.setAttribute("role"`) {
		t.Errorf("단추·알림 자리가 틀림:\n%s", body)
	}
	if !strings.Contains(css, ".pause-retry { pointer-events: auto;") {
		t.Error("단추가 누름을 받아야 함")
	}
}

// 글꼴을 받은 뒤 나누기(itda-markdown#62): share.js 의 render·draw·fontWait·fontsLate 정의를 그대로 떼어 node 로 돌린다. 화면 부품은 가짜(이름을 모르면 빈 함수)이고
// 나누기는 ItdaSlides.build 호출로 센다. 글꼴·타이머는 시험이 손으로 끝낸다.
func TestShareFontsBeforeSplit(t *testing.T) {
	b, err := FS.ReadFile("share.js") // 내장 FS 로 읽어 go test -overlay 변이가 닿는다
	if err != nil {
		t.Fatal(err)
	}
	src := string(b)
	cut := func(head, tail string) string {
		a := strings.Index(src, head)
		if a < 0 {
			t.Fatalf("share.js 에서 %q 를 찾지 못함", head)
		}
		z := strings.Index(src[a:], tail)
		if z < 0 {
			t.Fatalf("share.js 에서 %q 의 끝을 찾지 못함", head)
		}
		return src[a : a+z+len(tail)]
	}
	decl := cut("  const fontWait = fontGate(", ";\n") + cut("  function fontsLate() {", "\n  }\n") +
		cut("  async function render(v, sort) {", "\n  }\n") + cut("  async function draw(sort) {", "\n  }\n")
	node := needNode(t)
	js := readText(t, "testdata/share_fonts.cjs")
	cmd := exec.Command(node, "-e", js)
	cmd.Env = append(os.Environ(), "DECL="+decl, "SRC_FILE="+srcFile(t, src))
	out, err := cmd.CombinedOutput()
	if err != nil || string(out) != "FONTS OK" {
		t.Fatalf("글꼴을 받은 뒤 나누기: %v\n%s", err, out)
	}
}

// 호스트 꼴 적용(itda-hyve#748): lookFor 표, setLook·꼴 단추·release 의 forced 수명, 발표 흐름. share.js 의 fol 선언·setLook·꼴 단추 처리를 소스 그대로 떼어 진짜 follower·followAction·lookSwitchHidden 위에서 돌린다.
// draw 는 render 의 꼴 정하기만 한다(소스에서 render 가 state.forced 를 넘기는지는 글로 본다). 실제 화면은 미검증.
func TestShareForcedLook(t *testing.T) {
	b, err := FS.ReadFile("share.js") // 내장 FS 로 읽어 go test -overlay 변이가 닿는다
	if err != nil {
		t.Fatal(err)
	}
	src := string(b)
	cut := func(from, to string) string {
		t.Helper()
		a := strings.Index(src, from)
		z := strings.Index(src[max(a, 0):], to)
		if a < 0 || z < 0 {
			t.Fatalf("share.js 에서 %q 를 찾지 못함", from)
		}
		return src[a : a+z+len(to)]
	}
	for _, m := range []string{
		`state.look = lookFor(v, window.innerWidth, state.chosen, state.forced);`,
		`chosen: "", forced: false,`,
	} {
		if !strings.Contains(src, m) {
			t.Errorf("share.js 에 %s 가 없다", m)
		}
	}
	if !strings.Contains(cut("ext = extInit({", "})"), "setLook") {
		t.Error("확장 api 에 setLook 이 없다")
	}
	node := needNode(t)
	js := readText(t, "testdata/share_forced.cjs")
	cmd := exec.Command(node, "-e", js)
	cmd.Env = append(os.Environ(), "SRC_FILE="+srcFile(t, src),
		"DECL="+cut("  const fol = follower({\n", "\n  });\n"),
		"SET="+cut("  function setLook(name) {\n", "\n  }\n"),
		"CLICK="+cut("b.addEventListener(\"click\", () => {\n      state.chosen = b.dataset.look;", "\n    });"))
	out, err := cmd.CombinedOutput()
	if err != nil || string(out) != "FORCED OK" {
		t.Fatalf("호스트 꼴 적용: %v\n%s", err, out)
	}
}

// 다시 붙기 간격(itda-hyve#728 후속): 잠시 닫힘 동안은 1·2·4·5·5초(pauseBackoff), 잠시 닫힘이 아닌 끊김은 1·2·4·8·16·30·30초(backoff) 그대로다.
// retryNow 는 잠시 닫힘이 아니면(붙어 있음·잠시 닫힘 아닌 끊김·끝남) 아무것도 하지 않는다.
func TestSharePauseRetryDelay(t *testing.T) {
	node := needNode(t)
	js := readText(t, "testdata/share_delay.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "DELAY OK" {
		t.Fatalf("다시 붙기 간격: %v\n%s", err, out)
	}
}

// 재시도 경합(itda-hyve#728 리뷰 1회차 [1]): 늦은 probe A 도중 retryNow → 새 스트림도 실패해 probe B → A·B 가 차례로 돌아옴 → 다시 retryNow → 남은 타이머 실행 → end.
// 지난 세대의 probe(A)는 버려 타이머가 하나만 남고, 스트림은 늘 하나이며, end 뒤 열린 스트림은 0 이다. 첫 단추를 망 복귀(online — hostSource 의
// `if (conn.paused) conn.wake()`)가 대신해도 같다. A 의 답이 retryNow 의 Promise 를 엉뚱하게 풀지 않고, B 의 끝에서 false 로 풀린다.
func TestSharePauseRetryRace(t *testing.T) {
	node := needNode(t)
	js := readText(t, "testdata/share_race.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "RACE OK" {
		t.Fatalf("재시도 경합: %v\n%s", err, out)
	}
}

// 슬라이드 이동 굴림(itda-hyve#728 후속): 발표자가 다른 슬라이드로 옮기면 scrollTo smooth(목표는 요소의 자리), 첫 맞추기·같은 슬라이드·재정렬·
// prefers-reduced-motion 이면 scrollTop 을 바로 둔다. 화면은 fol 의 align 만 move 로 부른다 — 그리기·노트 배치·창 크기의 재정렬은 바로 간다.
func TestShareSlideGlide(t *testing.T) {
	node := needNode(t)
	js := readText(t, "testdata/share_glide.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "GLIDE OK" {
		t.Fatalf("슬라이드 굴림: %v\n%s", err, out)
	}
	b, err := os.ReadFile("share.js")
	if err != nil {
		t.Fatal(err)
	}
	src := string(b)
	// move 를 넘기는 곳은 fol 의 align 하나다 — 재정렬(render·relayoutNotes·afterResize)은 세 인자로 부른다
	if n := strings.Count(src, "scrollToFollow(i, kind, frac, true)"); n != 1 || !strings.Contains(src, `if (act === "scroll") scrollToFollow(i, kind, frac, true);`) {
		t.Errorf("align 만 move 로 불러야 함 (%d)", n)
	}
	if n := strings.Count(src, "scrollToFollow(fol.index, fol.kind, fol.frac)"); n != 2 || !strings.Contains(src, "afterResize(fol, applyZoom, scrollToFollow)") {
		t.Errorf("재정렬은 move 없이 불러야 함 (%d)", n)
	}
	if !strings.Contains(src, `"(prefers-reduced-motion: reduce)"`) {
		t.Error("prefers-reduced-motion 을 봐야 함")
	}
}

// 노트 칸 너비 끌기(itda-hyve#728 실기 후속): 너비는 240~640 으로 자르고, 끄는 동안의 상한은 오른쪽 배치가 유지되는 너비까지,
// 기억은 이 브라우저의 localStorage(hs-note-w — 틀린 값·없는 값이면 320), 두 번 누르면 기본 320, 아래 전환 문턱은 고른 너비로 잰다.
func TestShareNoteWidth(t *testing.T) {
	node := needNode(t)
	js := readText(t, "testdata/share_notew.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "NOTEW OK" {
		t.Fatalf("노트 칸 너비: %v\n%s", err, out)
	}
	b, err := os.ReadFile("share.js")
	if err != nil {
		t.Fatal(err)
	}
	src := string(b)
	// 화면 연결: 배율·칸 배치가 고른 너비를 쓰고, 손잡이를 붙이고, 터치 끌기가 따라가기를 풀지 않는다
	for _, want := range []string{
		"notesLayout(np.mode, state.hasNotes, state.look, viewer.clientWidth, gutter, noteW, NOTE_GAP, NOTE_NARROW)",
		"{ layout, zoom: z, noteW, gap: NOTE_GAP }",
		`into: $("notes"), grip: true }`,
		`canGrip: () => state.notesLayout === "right",`,
		`if (e.target && e.target.closest && e.target.closest(".sn-grip")) return;`,
		"bindNoteGrip();",
		// 끌기를 끝낼지: 배치를 정할 때(두 갈래 모두)와 칸을 다시 만들 때 gripDrag.check()
		"state.notesLayout = \"off\";\n      if (gripDrag) gripDrag.check();",
		"state.notesLayout = layout;\n    if (gripDrag) gripDrag.check();",
		"grip: true });\n    if (gripDrag) gripDrag.check();",
		// 상한은 지금 보기 폭으로, 자리는 슬라이드 안의 자리로
		"cap: () => { const w = $(\"viewer\").clientWidth; return noteWidthCap(w, gutterOf(w), NOTE_GAP, NOTE_NARROW); },",
		"scrollTop += anchorDelta(pg.getBoundingClientRect(), a.frac, viewerMid());",
	} {
		if !strings.Contains(src, want) {
			t.Errorf("share.js 에 %q 가 없음", want)
		}
	}
	if strings.Contains(src, "NOTE_W,") || strings.Contains(src, "noteW: NOTE_W") {
		t.Error("고정 너비 NOTE_W 가 남아 있음")
	}
}

// 노트 「오른쪽」 이 들어가지 않는 너비(itda-work/itda-markdown#84): 판정(notesRightFits)은 notesLayout 의 문턱과 같고, 단추 칠하기(notesSwitchState)는
// 실제 배치에 켜진 표시를 붙이며 좁으면 「오른쪽」 을 비활성으로 둔다. 고른 값은 그대로라 넓히면 오른쪽으로 돌아온다. 단추 칠하기(paintNotesButtons)는
// 가짜 단추로 실제로 돌린다. applyZoom·ResizeObserver 에서 paintNotesSwitch 로 오는 연결은 글로 본다.
func TestShareNotesRightFit(t *testing.T) {
	node := needNode(t)
	js := readText(t, "testdata/share_notesfit.cjs")
	out, err := exec.Command(node, "-e", js).CombinedOutput()
	if err != nil || string(out) != "NOTESFIT OK" {
		t.Fatalf("노트 오른쪽 판정: %v\n%s", err, out)
	}
	b, err := os.ReadFile("share.js")
	if err != nil {
		t.Fatal(err)
	}
	src := string(b)
	for _, want := range []string{
		// 판정은 notesLayout 안에서도 같은 함수로(식을 두 군데 따로 적지 않는다)
		`return mode === "right" && !notesRightFits(viewerW, gutter, noteW, gap, narrow) ? "below" : mode;`,
		// applyZoom 이 배치를 정한 뒤 판정을 재고 칠한다(두 갈래 모두) — 회전·창 크기(afterResize)·칸 끌기(resizer.apply)·보기 꼴 바꿈(draw)이 모두 지난다
		"state.notesRightFits = notesRightFits(viewer.clientWidth, gutter, noteW, NOTE_GAP, NOTE_NARROW);\n    paintNotesSwitch();",
		"layout: \"off\" });\n      paintNotesSwitch();\n      return;",
		// 칠하기: 실제 배치로 켜고, 오른쪽은 disabled·title
		`paintNotesButtons(document.querySelectorAll("[data-notes]"), notesSwitchState(np.mode, state.notesLayout, state.notesRightFits));`,
	} {
		if !strings.Contains(src, want) {
			t.Errorf("share.js 에 %q 가 없음", want)
		}
	}
	if strings.Contains(src, "b.dataset.notes === np.mode") {
		t.Error("켜진 표시가 아직 고른 값(np.mode)을 본다")
	}
	css, err := os.ReadFile(filepath.Join("viewer", "viewer.css"))
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(css), ".gbtn:disabled") || !strings.Contains(string(css), ".gbtn:hover:not(:disabled)") {
		t.Error("viewer.css 에 비활성 .gbtn 모양이 없음")
	}
	// 공유 화면은 viewer.css 를 읽지 않는다 — share.css 의 노트 컨트롤 범위에 비활성 모양·hover 제외가 있어야 한다(호스트 창 틀 CSS 에 기대지 않음)
	scss, err := os.ReadFile("share.css")
	if err != nil {
		t.Fatal(err)
	}
	for _, want := range []string{".share-view .notes-switch .gbtn:disabled { opacity: .45; cursor: default; }", ".share-view .notes-switch .gbtn:disabled:hover { background: var(--ui-panel); }"} {
		if !strings.Contains(string(scss), want) {
			t.Errorf("share.css 에 %q 가 없음", want)
		}
	}
}

// 낮은 보기 영역(폰 가로)의 슬라이드 맞춤(slideFit): 높이가 SHORT_VIEW_H 미만이면 높이를 보지 않고 너비를 여백 없이 채우고, 그 밖은
// slideZoom(⑥ — 너비·높이 둘 다)과 같다. applyZoom 이 slideZoom 대신 slideFit 을 부르는지는 글로 본다. 실제 화면은 Chrome 모바일 흉내(844×390) 실측.
func TestShareSlideFitShortView(t *testing.T) {
	b, err := FS.ReadFile("share.js")
	if err != nil {
		t.Fatal(err)
	}
	src := string(b)
	if !strings.Contains(src, "z = slideFit(viewer.clientWidth - side, viewer.clientHeight, sw, sh, gutter, fp.mode).z;") {
		t.Error("applyZoom 의 슬라이드 맞춤이 slideFit 을 부르지 않음")
	}
	node, err := exec.LookPath("node")
	if err != nil {
		if os.Getenv("ITDA_MARKDOWN_STRICT") == "1" {
			t.Fatal("node 가 없어 실행 검사를 할 수 없다")
		}
		t.Skip("node 가 없어 실행 검사를 건너뜀")
	}
	js := readText(t, "testdata/share_fit.cjs")
	cmd := exec.Command(node, "-e", js)
	cmd.Env = append(os.Environ(), "SRC_FILE="+srcFile(t, src))
	out, err := cmd.CombinedOutput()
	if err != nil || string(out) != "FIT OK" {
		t.Fatalf("낮은 보기 영역 맞춤: %v\n%s", err, out)
	}
}
