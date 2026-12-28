// clicmp 는 지어낸 인자로 명령줄 도구의 Go 판과 Rust 판을 나란히 돌려 표준 출력·표준 오류·끝난 꼴(종료 코드나 신호)을 견준다.
//
//	clicmp <씨> <수> <저장소 밖 폴더> <Go 실행 파일> <Rust 실행 파일>
//
// 폴더에 문서·테마·링크·권한 없는 파일을 만들고, 두 실행 파일을 같은 폴더·같은 환경 변수로 돌린다. 실행 파일은 아무것도 쓰지 않으므로 한 폴더를
// 함께 쓴다(just cli-fuzz).
package main

import (
	"bytes"
	"errors"
	"fmt"
	"io"
	"math/rand/v2"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/itda-work/itda-markdown/page"
)

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "clicmp:", err)
		os.Exit(1)
	}
}

// one 은 한 번 돌릴 거리다.
type one struct {
	kind string
	args []string
	dir  string // 돌릴 폴더
	env  []string
	out  string // 표준 출력을 받는 꼴: "" 모두 읽음, closed 닫힌 파이프, early 조금 읽고 닫음, readonly 쓸 수 없는 파일, errclosed 표준 오류가 닫힌 파이프
}

type result struct {
	stdout, stderr []byte
	end            string
}

func run(args []string) error {
	if len(args) != 5 {
		return errors.New("쓰는 법: clicmp <씨> <수> <저장소 밖 폴더> <Go 실행 파일> <Rust 실행 파일>")
	}
	seed, err1 := strconv.ParseUint(args[0], 10, 64)
	n, err2 := strconv.Atoi(args[1])
	base, err3 := filepath.Abs(args[2])
	goBin, err4 := filepath.Abs(args[3])
	rsBin, err5 := filepath.Abs(args[4])
	if err := errors.Join(err1, err2, err3, err4, err5); err != nil {
		return err
	}
	cwd, err := os.Getwd()
	if err != nil {
		return err
	}
	if rel, err := filepath.Rel(cwd, base); err == nil && filepath.IsLocal(rel) {
		return fmt.Errorf("%s 는 저장소 안이다", base)
	}
	root, err := os.MkdirTemp(base, "clicmp-")
	if err != nil {
		return err
	}
	if root, err = filepath.EvalSymlinks(root); err != nil {
		return err
	}
	defer func() {
		_ = os.Chmod(filepath.Join(root, "locked"), 0o755)
		for i, p := range locks {
			_ = os.Chmod(filepath.Join(root, "perm", strconv.Itoa(i), p.path), 0o755)
		}
		_ = os.RemoveAll(root)
	}()
	g := &gen{r: rand.New(rand.NewPCG(seed, 11)), root: root}
	if err := g.files(cwd); err != nil {
		return err
	}

	jobs := make(chan one)
	var mu sync.Mutex
	count, ends, bad := map[string]int{}, map[string]int{}, 0
	var wg sync.WaitGroup
	for range max(2, runtime.NumCPU()/2) {
		wg.Go(func() {
			for o := range jobs {
				want, err1 := do(goBin, o)
				got, err2 := do(rsBin, o)
				mu.Lock()
				count[o.kind]++
				ends[want.end]++
				if err := errors.Join(err1, err2); err != nil || !same(want, got) {
					if bad++; bad <= 12 {
						fmt.Printf("== 다름 %s %q (폴더 %s, 환경 %q, 출력 %q) %v\n  Go   %s\n  Rust %s\n", o.kind, o.args, o.dir, o.env, o.out, err, show(want, got), show(got, want))
					}
				}
				mu.Unlock()
			}
		})
	}
	for range n {
		jobs <- g.one()
	}
	close(jobs)
	wg.Wait()
	fmt.Println("견준 수:", table(count))
	fmt.Println("끝난 꼴:", table(ends))
	if bad > 0 {
		return fmt.Errorf("%d개가 다름", bad)
	}
	return nil
}

func table(m map[string]int) string {
	var out []string
	for k, v := range m {
		out = append(out, fmt.Sprintf("%s %d", k, v))
	}
	slices.Sort(out)
	return strings.Join(out, ", ")
}

func same(goRes, rsRes result) bool {
	// 읽는 쪽이 닫히면 Go 판은 SIGPIPE 로, Rust 판은 141 로 끝난다 — 신호를 되돌리는 일은 unsafe 라 셸에서 보는 값만 맞췄다
	end := goRes.end == rsRes.end || goRes.end == "signal: broken pipe" && rsRes.end == "exit status 141"
	return end && bytes.Equal(goRes.stdout, rsRes.stdout) && bytes.Equal(goRes.stderr, rsRes.stderr)
}

// show 는 a 가 b 와 갈리는 첫 자리 둘레를 보인다.
func show(a, b result) string {
	near := func(x, y []byte) string {
		i := 0
		for i < len(x) && i < len(y) && x[i] == y[i] {
			i++
		}
		return fmt.Sprintf("%d바이트 …%q", len(x), x[max(0, i-60):min(len(x), i+100)])
	}
	return fmt.Sprintf("%s\n    stdout %s\n    stderr %s", a.end, near(a.stdout, b.stdout), near(a.stderr, b.stderr))
}

// do 는 한 번 돌린다. 30초 안에 끝나지 않으면 멈추고 그 꼴로 적는다.
func do(bin string, o one) (result, error) {
	c := exec.Command(bin, o.args...)
	c.Args[0] = "itda-markdown"
	c.Dir, c.Env = o.dir, o.env
	var out, errOut bytes.Buffer
	c.Stdout, c.Stderr = &out, &errOut
	var after []io.Closer
	var early *os.File
	switch o.out {
	case "closed", "errclosed":
		r, w, err := os.Pipe()
		if err != nil {
			return result{}, err
		}
		r.Close()
		after = append(after, w)
		if o.out == "closed" {
			c.Stdout = w
		} else {
			c.Stderr = w
		}
	case "early":
		r, w, err := os.Pipe()
		if err != nil {
			return result{}, err
		}
		c.Stdout, early = w, r
		after = append(after, w)
	case "readonly":
		f, err := os.Open(os.DevNull)
		if err != nil {
			return result{}, err
		}
		c.Stdout = f
		after = append(after, f)
	}
	if err := c.Start(); err != nil {
		return result{}, err
	}
	for _, f := range after {
		f.Close()
	}
	timer := time.AfterFunc(30*time.Second, func() { _ = c.Process.Kill() })
	defer timer.Stop()
	if early != nil {
		b := make([]byte, 10)
		n, _ := io.ReadFull(early, b)
		out.Write(b[:n])
		early.Close()
	}
	err := c.Wait()
	var exit *exec.ExitError
	if err != nil && !errors.As(err, &exit) {
		return result{}, err
	}
	return result{out.Bytes(), errOut.Bytes(), c.ProcessState.String()}, nil
}

type gen struct {
	r      *rand.Rand
	root   string
	docs   []string // 문서로 줄 이름들(읽히지 않는 것도 섞인다)
	locked []string // 권한을 줄인 테마 폴더들
}

// locks 는 테마 폴더 안에서 권한을 줄일 자리다.
var locks = []struct {
	path string
	mode os.FileMode
}{
	{".", 0o444}, {".", 0o111}, {".", 0}, {"t0", 0o444}, {"t0", 0o111}, {"t0", 0},
	{"t0/assets", 0o444}, {"t0/assets", 0o111}, {"t0/theme.json", 0}, {"t0/assets/a.png", 0o200},
}

func (g *gen) pick(l ...string) string { return l[g.r.IntN(len(l))] }

func (g *gen) files(repo string) error {
	read := func(p string) string {
		b, err := os.ReadFile(filepath.Join(repo, p))
		if err != nil {
			panic(err) // 저장소에 있는 파일이다
		}
		return string(b)
	}
	limit := page.MaxCheckBytes
	files := map[string]string{
		"a.md":                "# 가\n\n글\n",
		"경고.md":               ":::note\n가\n:::\n\n> [!TODO] 할 일\n\n![](https://a.b/c.png)\n",
		"빈.md":                "",
		"띄어 쓴 이름.md":          "---\ntitle: \"<b> & '제목'\"\nlang: en\"x\nlist-style: gongmun\n---\n\n- 가\n",
		"bytes.md":            "---\ntitle: a\n---\n# 제\xff목\n\n글\x00자\n\n:::\xffbox\n글\n:::\n",
		"테마.md":               "---\ntheme: acme\n---\n\n:::speakers\n연사\n:::\n",
		"모르는 테마.md":           "---\ntheme: nope\n---\n\n글\n",
		"깨진 테마.md":            "---\ntheme: broken\ncover: true\n---\n\n글 $x^2$ $\\foo$\n",
		"report.md":           read("mdoc/testdata/report.md"),
		"charts.md":           read("spec/samples/charts-guide.md"),
		"겹.md":                strings.Repeat("> ", 70) + "글\n",
		"꼭 4MB.md":            strings.Repeat("글 abc\n\n", limit/9) + strings.Repeat("a", limit%9),
		"4MB 넘음.md":           strings.Repeat("a", limit+1),
		"-page":               "# 옵션 같은 이름\n",
		"--":                  "# 줄 둘\n",
		"docs/_metadata.yml":  "number-sections: true\ntheme: mono\nauthor: 가\n",
		"docs/deep/b.md":      "# 가\n\n## 나\n",
		"docs/deep/깨짐.md":     "---\ntheme: [\n---\n# 가\n",
		"other/_metadata.yml": "theme: [\n",
		"other/c.md":          "# 다\n",
		"t/acme/theme.json":   `{"title":"견본 <b>","description":"설명","extends":"classic","group":"Vivid"}`,
		"t/acme/theme.css":    ".speakers { color: red }\n",
		"t/broken/theme.json": "{",
		"t/나쁨/theme.json":     "{}",
		"t/url/theme.json":    `{"extends":"mono"}`,
		"t/url/theme.css":     ".a { background: url(https://evil.example/a.png) }\n",
		"noperm.md":           "# 가\n",
		"locked/a.md":         "# 가\n",
	}
	for p, s := range files {
		p = filepath.Join(g.root, p)
		if err := errors.Join(os.MkdirAll(filepath.Dir(p), 0o755), os.WriteFile(p, []byte(s), 0o644)); err != nil {
			return err
		}
	}
	// 이름이 UTF-8 이 아닌 파일은 만들 수 없는 파일 시스템이 있다(APFS) — 그때는 없는 파일로 부른다
	_ = os.WriteFile(filepath.Join(g.root, "이\xff름.md"), []byte(files["경고.md"]), 0o644)
	at := func(p string) string { return filepath.Join(g.root, p) }
	if err := errors.Join(
		os.Symlink("docs/deep", at("link")), os.Symlink("a.md", at("link.md")), os.Symlink("loop.md", at("loop.md")), os.Symlink("없음", at("dangling.md")),
		os.Chmod(at("noperm.md"), 0), os.Chmod(at("locked"), 0),
	); err != nil {
		return err
	}
	// 권한을 줄인 테마 폴더. 뿌리·테마·그 안의 폴더·파일 가운데 하나만 줄인다
	for i, p := range locks {
		dir := filepath.Join("perm", strconv.Itoa(i))
		g.locked = append(g.locked, dir)
		for f, s := range map[string]string{"t0/theme.json": `{"extends":"mono"}`, "t0/assets/a.png": "그림", "t1/theme.json": `{"extends":"mono"}`} {
			f = at(filepath.Join(dir, f))
			if err := errors.Join(os.MkdirAll(filepath.Dir(f), 0o755), os.WriteFile(f, []byte(s), 0o644)); err != nil {
				return err
			}
		}
		if err := os.Chmod(at(filepath.Join(dir, p.path)), p.mode); err != nil {
			return err
		}
	}
	g.docs = []string{
		"a.md", "a.md", "a.md", "경고.md", "경고.md", "빈.md", "띄어 쓴 이름.md", "bytes.md", "bytes.md", "테마.md", "테마.md", "모르는 테마.md", "깨진 테마.md", "report.md", "charts.md", "겹.md",
		"docs/deep/b.md", "docs/deep/깨짐.md", "other/c.md", "./docs/../a.md", "docs//deep/./b.md", at("a.md"), at("docs/../docs/deep/b.md"), "link/b.md", "link/../deep/b.md", "link.md", "../a.md", "b.md",
		"없음.md", "없는 폴더/a.md", "이\xff름.md", "", "-", ".", "docs", "docs/", "a.md/", "a.md/b.md", "loop.md", "dangling.md", "noperm.md", "locked/a.md", "locked", "/dev/null", strings.Repeat("가", 100) + ".md",
		"4MB 넘음.md", "-page", "--",
	}
	return nil
}

func (g *gen) doc() string {
	if g.r.IntN(150) == 0 {
		return "꼭 4MB.md" // 그리는 데 오래 걸린다
	}
	return g.pick(g.docs...)
}

// flags 는 옵션 몇 개다. 있는 것·모르는 것·꼴이 틀린 것을 섞는다.
func (g *gen) flags() (out []string) {
	for range g.pick("", "", "x", "x", "xx", "xxx") {
		dash := g.pick("-", "-", "--")
		theme := g.pick("mono", "bold", "acme", "broken", "nope", "", "none", "클래식", "\xff", "MONO", "a\nb\"", "-page")
		dir := g.pick("t", "t", "t", "./t/", "없음", "", "a.md", "docs", "locked", "\xff", "noperm.md", g.pick(g.locked...), g.pick(g.locked...), g.pick(g.locked...))
		switch g.r.IntN(14) {
		case 0, 1, 2:
			out = append(out, dash+"page")
		case 3:
			out = append(out, dash+"page="+g.pick("1", "t", "T", "true", "TRUE", "True", "0", "f", "F", "false", "FALSE", "False", "", "tRUE", "yes", "예", "\xff", "=", "a\tb", "1 "))
		case 4, 5:
			out = append(out, dash+"theme", theme)
		case 6:
			out = append(out, dash+"theme="+theme)
		case 7, 8, 9:
			out = append(out, dash+"themes", dir)
		case 10:
			out = append(out, dash+"themes="+dir)
		case 11:
			out = append(out, g.pick("-h", "--help", "-help", "--h", "-h=1", "-help=", "-H", "-theme", "--themes", "-page"))
		case 12:
			out = append(out, g.pick("-", "--", "---", "---page", "-=", "--=x", "-=page", "-\xff", "-가=나", "-page ", "-pag", "-themess=x", "- page", "-nope", "-nope=1", "--\n"))
		default:
			out = append(out, "--")
		}
	}
	return out
}

func (g *gen) one() one {
	o := one{dir: g.root, kind: g.pick("render", "render", "render", "check", "check", "themes", "syntax", "그 밖")}
	switch o.kind {
	case "render":
		o.args = append([]string{"render"}, g.flags()...)
		for range g.pick("x", "x", "x", "x", "x", "x", "", "xx") {
			o.args = append(o.args, g.doc())
		}
	case "check":
		o.args = append([]string{"check"}, g.flags()...)
		for range g.pick("x", "x", "xx", "xxx", "xxxxx", "") {
			o.args = append(o.args, g.doc())
		}
	case "themes":
		o.args = append([]string{"themes"}, g.flags()...)
		if g.r.IntN(5) == 0 {
			o.args = append(o.args, g.doc())
		}
	case "syntax":
		o.args = append([]string{"syntax"}, g.flags()...)
		for range g.pick("x", "x", "x", "", "xx") {
			o.args = append(o.args, g.pick("core", "all", "math", "index", "charts", "slides", "diagrams", " CORE ", "", "nope", "\xff", "\x85core\u00a0", "MATH\u3000", "İndex", "coRE\xff", "가\n나", "\u212a", "ALL"))
		}
	default:
		o.args = [][]string{nil, {"help"}, {"-h"}, {"--help"}, {"-help"}, {"--h"}, {"help", "x"}, {""}, {"RENDER"}, {"\xff"}, {"--", "render"}, {"-page", "render", "a.md"}, {"가\t나\u2028"}}[g.r.IntN(13)]
	}
	if g.r.IntN(6) == 0 {
		o.dir = filepath.Join(g.root, g.pick("docs/deep", "link", "other", "docs"))
	}
	// PWD: 맞는 값, 링크를 지난 다른 이름, 틀린 값, 상대 경로, 없음
	switch pwd := g.pick("맞음", "맞음", "맞음", "링크", "틀림", "상대", "없음"); pwd {
	case "맞음":
		o.env = append(o.env, "PWD="+o.dir)
	case "링크":
		o.env = append(o.env, "PWD="+filepath.Join(g.root, "link"))
	case "틀림":
		o.env = append(o.env, "PWD="+g.pick("/", "/없음", g.root+"/other"))
	case "상대":
		o.env = append(o.env, "PWD="+g.pick("", ".", "docs"))
	}
	switch g.r.IntN(6) {
	case 0:
		o.env = append(o.env, "HOME="+filepath.Join(g.root, "docs"))
	case 1:
		o.env = append(o.env, g.pick("HOME=", "HOME=없음", "XHOME=x"))
	default:
		o.env = append(o.env, "HOME="+g.root)
	}
	if g.r.IntN(5) == 0 {
		o.out = g.pick("closed", "closed", "early", "readonly", "errclosed")
		if o.out == "early" && o.kind != "render" {
			o.out = "closed" // 여러 번 나눠 쓰는 명령은 닫히기 전에 얼마나 썼는지가 돌릴 때마다 다르다
		}
	}
	return o
}
