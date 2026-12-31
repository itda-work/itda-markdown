package mdoc

import (
	"encoding/json"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"testing"
)

// 프로파일 명세(spec/profile.md)의 표를 코드와 맞춘다 — CommonMark 예제와 다른 곳(3.3)은 렌더 결과와, 상한(3.2)은 상수와.

// profileRows 는 <!-- name:begin --> … end 사이 표의 본문 행(칸 목록)이다.
func profileRows(t *testing.T, name string) [][]string {
	t.Helper()
	_, rest, ok := strings.Cut(readDoc(t, "profile.md"), "<!-- "+name+":begin -->")
	body, _, ok2 := strings.Cut(rest, "<!-- "+name+":end -->")
	if !ok || !ok2 {
		t.Fatalf("profile.md 에 %s 표지가 없음", name)
	}
	var rows [][]string
	for line := range strings.SplitSeq(strings.TrimSpace(body), "\n") {
		cells := strings.Split(strings.Trim(line, "|"), "|")
		for i := range cells {
			cells[i] = strings.TrimSpace(cells[i])
		}
		if len(cells) != 3 {
			t.Fatalf("%s 표의 칸이 셋이 아님: %q", name, line)
		}
		rows = append(rows, cells)
	}
	if len(rows) < 3 {
		t.Fatalf("%s 표가 비었음", name)
	}
	return rows[2:]
}

// profileNorm 은 견주기 전에 빼는 것이다(profile.md 3.3 에 적음).
var profileNorm = []struct {
	re *regexp.Regexp
	to string
}{
	{regexp.MustCompile(` data-(line|table-line|words)="[^"]*"`), ""},
	{regexp.MustCompile(`(<h[1-6]) id="[^"]*"`), "$1"},
	{regexp.MustCompile(` />`), ">"},
	{regexp.MustCompile(`<span class="hl-[^"]*">|</span>`), ""},
	{regexp.MustCompile(`>\s+<`), "><"},
}

func normProfileHTML(h string) string {
	for _, n := range profileNorm {
		h = n.re.ReplaceAllString(h, n.to)
	}
	return strings.TrimSpace(h)
}

func TestProfileCommonMark(t *testing.T) {
	raw, err := os.ReadFile(filepath.Join(goldmarkDir(t), "_test", "spec.json"))
	if err != nil {
		skipOrFatalf(t, "spec.json 없음: %v", err)
	}
	total, diff := checkProfileExamples(t, raw, "profile-commonmark")
	checkProfileCounts(t, "3.3",
		"예제 "+strconv.Itoa(total)+"개 가운데 "+strconv.Itoa(total-diff)+"개는 결과가 같고, 다른 "+strconv.Itoa(diff)+"개")
}

// TestProfileGFM 은 GFM 0.29 명세의 예제 가운데 CommonMark 예제로 볼 수 없는 것(testdata/gfm-spec.json)을 견준다 —
// 확장의 예제와, 입력이 CommonMark 0.31.2 예제에 없거나 정답이 다른 예제다. 출처와 사용권은 THIRD-PARTY.md 에 있다.
func TestProfileGFM(t *testing.T) {
	raw, err := os.ReadFile("testdata/gfm-spec.json")
	if err != nil {
		t.Fatal(err)
	}
	total, diff := checkProfileExamples(t, raw, "profile-gfm")
	checkProfileCounts(t, "3.4",
		"나머지 "+strconv.Itoa(total)+"개 가운데 "+strconv.Itoa(total-diff)+"개는 결과가 같고, 다른 "+strconv.Itoa(diff)+"개")
}

// checkProfileCounts 는 본문에 적은 수를 본다.
func checkProfileCounts(t *testing.T, section, want string) {
	t.Helper()
	if !strings.Contains(readDoc(t, "profile.md"), want) {
		t.Errorf("profile.md %s 에 %q 가 없음", section, want)
	}
}

// checkProfileExamples 는 결과가 다른 예제가 표 table 에 적은 번호와 꼭 같은지 보고, 예제 수와 다른 수를 돌려준다.
func checkProfileExamples(t *testing.T, raw []byte, table string) (total, diff int) {
	t.Helper()
	var examples []specExample
	if err := json.Unmarshal(raw, &examples); err != nil {
		t.Fatal(err)
	}
	var want, got []int
	for _, row := range profileRows(t, table) {
		for part := range strings.SplitSeq(row[2], ",") {
			a, b, isRange := strings.Cut(strings.TrimSpace(part), "–")
			if !isRange {
				b = a
			}
			lo, err1 := strconv.Atoi(a)
			hi, err2 := strconv.Atoi(b)
			if err1 != nil || err2 != nil || lo > hi {
				t.Fatalf("예제 번호 %q", part)
			}
			for n := lo; n <= hi; n++ {
				if slices.Contains(want, n) {
					t.Errorf("예제 %d 가 표에 두 번 있음", n)
				}
				want = append(want, n)
			}
		}
	}
	for _, ex := range examples {
		r, err := Render([]byte(ex.Markdown), Options{})
		if err != nil {
			t.Fatalf("예제 %d: %v", ex.Example, err)
		}
		out := r.HTML
		if normProfileHTML(out) == normProfileHTML(ex.HTML) {
			continue
		}
		got = append(got, ex.Example)
		if !slices.Contains(want, ex.Example) {
			t.Errorf("예제 %d 가 다른데 표에 없음\n입력 %q\n명세 %q\n렌더 %q", ex.Example, ex.Markdown, ex.HTML, out)
		}
	}
	for _, n := range want {
		if !slices.Contains(got, n) {
			t.Errorf("예제 %d 는 표에 있으나 결과가 같음", n)
		}
	}
	return len(examples), len(got)
}

func TestProfileLimits(t *testing.T) {
	var got []string
	for _, row := range profileRows(t, "profile-limits") {
		got = append(got, row[1])
	}
	want := []string{strconv.Itoa(MaxNestingDepth), strconv.Itoa(MaxDelimitersPerBlock), strconv.Itoa(MaxLinkClosersPerBlock)}
	if !slices.Equal(got, want) {
		t.Errorf("상한 표 %v, 상수 %v", got, want)
	}
}
