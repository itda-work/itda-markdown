// samplegen 은 렌더러를 Rust 로 옮기는 동안 정답으로 쓸 Go 판의 입력·출력 표본을 만들고 견준다.
//
//	samplegen make [-commit SHA] [-out DIR] [-max N] [-bytes N]   시험·파일의 입력을 거둬 표본을 만든다
//	samplegen check [DIR]                                         표본의 입력으로 지금 Go 판을 다시 불러 견준다
//	samplegen dir IN OUT                                          폴더 IN 의 .md 를 같은 형식으로 OUT(저장소 밖)에 적는다
//	samplegen fuzz SEED N OUT                                     표본의 글을 임의로 고친 글 N 개의 mdoc 표본을 OUT(저장소 밖)에 적는다
//	samplegen large SEED N OUT                                    저장소의 문서를 이어 붙인 큰 글(64KB~1MB) N 개의 mdoc 표본을 OUT 에 적는다
//	samplegen large-plain SEED N OUT                              같은 것을 차트·KPI·코드 언어를 지운 글로 적는다(갈래를 합치는 동안만)
//	samplegen plain FROM IN OUT                                   폴더 IN 에서 온 곳에 FROM 이 든 표본의 글을 그렇게 지워 OUT 에 다시 적는다
//	samplegen bench FILE SEC                                      mdoc.Render 의 첫 시간과 가장 짧은 시간(ns). Rust 쪽은 crates/mdoc/examples/measure.rs
//
// 형식은 porting/samples/README.md 에 있다.
package main

import (
	"errors"
	"flag"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"

	"github.com/itda-work/itda-markdown/mdoc"
	"github.com/itda-work/itda-markdown/page"
	"github.com/itda-work/itda-markdown/porting/rec"
)

const samplesDir = "porting/samples"

func main() {
	err := run(os.Args[1:])
	for _, f := range cleanups {
		f()
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, "samplegen:", err)
		os.Exit(1)
	}
}

func run(args []string) error {
	if len(args) == 0 {
		return errors.New("하위 명령이 없음(make · check · dir · fuzz)")
	}
	if fused() {
		// 상대 경로 인자가 그대로 통하게 절대 경로로 바꿔 넘긴다(다시 띄운 것은 저장소 뿌리에서 돈다)
		args, err := absArgs(args)
		if err != nil {
			return err
		}
		cmd, err := unfusedCommand(args...)
		if err != nil {
			return err
		}
		cmd.Stdout, cmd.Stderr = os.Stdout, os.Stderr
		return cmd.Run()
	}
	switch args[0] {
	case "make":
		return cmdMake(args[1:])
	case "check":
		dir := ""
		if len(args) > 1 {
			dir = args[1]
		} else if root, err := repoRoot(); err != nil {
			return err
		} else {
			dir = filepath.Join(root, samplesDir)
		}
		n, failed, err := checkSet(dir, false, func(s string) { fmt.Println(s) })
		if err != nil {
			return err
		}
		if failed > 0 {
			return fmt.Errorf("표본 %d개 가운데 %d개가 다름", n, failed)
		}
		fmt.Printf("표본 %d개가 모두 같음\n", n)
		return nil
	case "dir":
		if len(args) != 3 {
			return errors.New("dir 은 읽을 폴더와 저장소 밖의 적을 폴더를 받는다")
		}
		return makeDir(args[1], args[2])
	case "bench":
		if len(args) != 3 {
			return errors.New("bench 는 파일과 초를 받는다")
		}
		return cmdBench(args[1], args[2])
	case "plain":
		if len(args) != 4 {
			return errors.New("plain 은 온 곳의 글자·표본 폴더·저장소 밖의 적을 폴더를 받는다")
		}
		return cmdPlain(args[2], args[1], args[3])
	case "fuzz", "large", "large-plain":
		if len(args) != 4 {
			return fmt.Errorf("%s 는 씨·개수·저장소 밖의 적을 폴더를 받는다", args[0])
		}
		seed, err := strconv.ParseUint(args[1], 10, 64)
		if err != nil {
			return err
		}
		n, err := strconv.Atoi(args[2])
		if err != nil {
			return err
		}
		if args[0] != "fuzz" {
			return cmdLarge(seed, n, args[3], args[0] == "large-plain")
		}
		return cmdFuzz(seed, n, args[3])
	}
	return fmt.Errorf("모르는 하위 명령 %q", args[0])
}

// absArgs 는 경로 인자(check·dir 의 폴더, make 의 -out)를 절대 경로로 바꾼다.
func absArgs(args []string) ([]string, error) {
	out := slices.Clone(args)
	for i := 1; i < len(out); i++ {
		p, prefix := out[i], ""
		if slices.Contains([]string{"fuzz", "large", "large-plain"}, args[0]) && i < 3 || args[0] == "plain" && i < 2 || args[0] == "bench" && i == 2 {
			continue
		}
		if args[0] == "make" {
			if before, after, ok := strings.Cut(p, "="); ok && strings.TrimLeft(before, "-") == "out" {
				p, prefix = after, before+"="
			} else if strings.TrimLeft(args[i-1], "-") != "out" || !strings.HasPrefix(args[i-1], "-") {
				continue
			}
		}
		if p == "" {
			continue
		}
		abs, err := filepath.Abs(p)
		if err != nil {
			return nil, err
		}
		out[i] = prefix + abs
	}
	return out, nil
}

// repoRoot 는 지금 폴더가 든 이 모듈의 뿌리다.
func repoRoot() (string, error) {
	wd, err := os.Getwd()
	if err != nil {
		return "", err
	}
	if r := enclosingRepo(wd); r != "" {
		return r, nil
	}
	return "", errors.New("itda-markdown 저장소 안에서 돌린다")
}

var moduleRe = regexp.MustCompile(`(?m)^module\s+` + regexp.QuoteMeta(modulePath) + `\s*$`)

// enclosingRepo 는 dir 이 든 itda-markdown 저장소(이 작업본만이 아니라 어느 복제본·워크트리든)의 뿌리다. 아니면 "".
func enclosingRepo(dir string) string {
	for {
		if b, err := os.ReadFile(filepath.Join(dir, "go.mod")); err == nil && moduleRe.Match(b) {
			return dir
		}
		up := filepath.Dir(dir)
		if up == dir {
			return ""
		}
		dir = up
	}
}

// outsideRepo 는 out 의 실제 자리(심볼릭 링크를 푼 것)다. 저장소 안이면 오류다.
func outsideRepo(out string) (string, error) {
	abs, err := filepath.Abs(out)
	if err != nil {
		return "", err
	}
	// 아직 없는 부분은 남겨 두고 있는 부분까지만 링크를 푼다. 끊긴 링크는 어디를 가리키는지 알 수 없어 거부한다
	rest := ""
	for cur := abs; ; cur = filepath.Dir(cur) {
		if _, err := os.Lstat(cur); err == nil {
			real, err := filepath.EvalSymlinks(cur)
			if err != nil {
				return "", err
			}
			abs = filepath.Join(real, rest)
			break
		}
		rest = filepath.Join(filepath.Base(cur), rest)
		if filepath.Dir(cur) == cur {
			break
		}
	}
	if r := enclosingRepo(abs); r != "" {
		return "", fmt.Errorf("%s 는 저장소(%s) 안이다 — 저장소 밖 문서의 표본은 저장소에 적지 않는다", out, r)
	}
	return abs, nil
}

func makeDir(in, out string) error {
	out, err := outsideRepo(out)
	if err != nil {
		return err
	}
	in, err = filepath.Abs(in)
	if err != nil {
		return err
	}
	ts, err := page.BuiltinThemes()
	if err != nil {
		return err
	}
	rec.SetThemes(ts, []byte(`{"builtin":"repo"}`))
	var inputs []input
	err = filepath.WalkDir(in, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			if p != in && strings.HasPrefix(d.Name(), ".") {
				return filepath.SkipDir
			}
			return nil
		}
		if !d.Type().IsRegular() || !strings.EqualFold(filepath.Ext(p), ".md") {
			return nil
		}
		rel, err := filepath.Rel(in, p)
		if err != nil {
			return err
		}
		folder := page.FindFolderMetas(p)
		if folder == nil {
			folder = []mdoc.FolderMeta{} // 찾았는데 없음 — nil 이면 렌더가 자리표 경로에서 다시 찾는다
		}
		l, err := docInputs("doc:"+filepath.ToSlash(rel), p, folder, ts)
		inputs = append(inputs, l...)
		return err
	})
	if err != nil {
		return err
	}
	if len(inputs) == 0 {
		return fmt.Errorf("%s 에 .md 가 없음", in)
	}
	samples, err := evaluate(inputs)
	if err != nil {
		return err
	}
	root, err := repoRoot()
	if err != nil {
		return err
	}
	commit, err := git(root, "rev-parse", "HEAD")
	if err != nil {
		return err
	}
	if dirty, err := git(root, append([]string{"status", "--porcelain", "--"}, productPaths...)...); err != nil {
		return err
	} else if dirty != "" {
		commit += "-dirty"
	}
	m := versions(commit)
	m.Docs = true
	if err := writeSet(out, samples, m, nil); err != nil {
		return err
	}
	fmt.Printf("%s: 표본 %d개\n", out, len(samples))
	return nil
}

func git(root string, args ...string) (string, error) {
	b, err := exec.Command("git", append([]string{"-C", root}, args...)...).Output()
	if err != nil {
		return "", fmt.Errorf("git %s: %w", args[0], err)
	}
	return strings.TrimSpace(string(b)), nil
}

// productPaths 는 결과를 정하는 파일이다 — 이 도구와 사람이 읽는 글을 뺀 저장소 전부.
var productPaths = []string{".", ":!porting", ":!justfile", ":!.github", ":!.claude", ":!README.md", ":!AGENTS.md", ":!CLAUDE.md", ":!THIRD-PARTY.md"}

// atCommit 은 작업본의 제품 파일이 commit 그대로인지 본다 — 표본에 적는 커밋이 사실이게.
func atCommit(root, commit string) (string, error) {
	full, err := git(root, "rev-parse", "--verify", commit+"^{commit}")
	if err != nil {
		return "", err
	}
	diff, err := git(root, append([]string{"diff", "--name-only", full, "--"}, productPaths...)...)
	if err != nil {
		return "", err
	}
	fresh, err := git(root, append([]string{"ls-files", "--others", "--exclude-standard", "--"}, productPaths...)...)
	if err != nil {
		return "", err
	}
	if s := strings.TrimSpace(diff + "\n" + fresh); s != "" {
		return "", fmt.Errorf("제품 파일이 %s 와 다름 — 고친 것을 커밋하고 -commit 으로 그 커밋을 준다:\n%s", full[:12], s)
	}
	return full, nil
}

func cmdMake(args []string) error {
	fl := flag.NewFlagSet("make", flag.ContinueOnError)
	commit := fl.String("commit", "", "정답 커밋(비면 지금 표본의 것)")
	out := fl.String("out", "", "적을 폴더(비면 저장소의 "+samplesDir+")")
	maxPer := fl.Int("max", 300, "시험·함수마다 남길 표본 수")
	maxBytes := fl.Int("bytes", 50_000, "시험·함수마다 남길 표본의 바이트 합")
	maxArgs := fl.Int("args", rec.MaxArgs, "거둘 입력 하나의 바이트 상한")
	if err := fl.Parse(args); err != nil {
		return err
	}
	if err := os.Setenv(rec.EnvArgs, strconv.Itoa(*maxArgs)); err != nil { // 시험은 이 환경을 물려받는다
		return err
	}
	root, err := repoRoot()
	if err != nil {
		return err
	}
	if *out == "" {
		*out = filepath.Join(root, samplesDir)
	}
	if *commit == "" {
		m, err := readManifest(filepath.Join(root, samplesDir))
		if err != nil {
			return fmt.Errorf("정답 커밋을 모름 — -commit 으로 준다: %w", err)
		}
		*commit = m.Commit
	}
	full, err := atCommit(root, *commit)
	if err != nil {
		return err
	}
	tmp, err := os.MkdirTemp("", "itda-samples-make")
	if err != nil {
		return err
	}
	cleanups = append(cleanups, func() { os.RemoveAll(tmp) })
	inputs, err := repoInputs(root)
	if err != nil {
		return err
	}
	samples, err := evaluate(inputs)
	if err != nil {
		return err
	}
	buckets, tests, sigs, err := recordTests(root, full, tmp, *maxPer)
	if err != nil {
		return err
	}
	have := map[string]bool{}
	for _, s := range samples {
		have[s.ID] = true
	}
	fromTests, rows, err := selectSamples(buckets, *maxBytes, have)
	if err != nil {
		return err
	}
	samples = merge(append(samples, fromTests...))
	if err := writeSet(*out, samples, versions(full), sigs); err != nil {
		return err
	}
	return writeFile(*out, "tests.tsv", testsTable(tests, rows))
}

// evaluate 는 입력마다 결과를 붙인다. 부르지 못하는 입력이 있으면 실패한다.
func evaluate(inputs []input) ([]*sample, error) {
	out := make([]*sample, len(inputs))
	err := each(len(inputs), func(r *replayer, i int) error {
		in := inputs[i]
		_, res, err := r.call(in.Fn, in.Args, in.Calls)
		if err != nil {
			return fmt.Errorf("%s (%s): %w", in.Fn, in.From, err)
		}
		out[i] = &sample{ID: rec.Key(in.Fn, in.Args, in.Calls), From: []string{in.From}, Args: in.Args, Calls: in.Calls, Out: res, fn: in.Fn}
		return nil
	})
	return merge(out), err
}

// merge 는 같은 입력을 하나로 합치고 온 곳을 모은다.
func merge(l []*sample) []*sample {
	byID := map[string]*sample{}
	var out []*sample
	for _, s := range l {
		if s == nil {
			continue
		}
		if o := byID[s.ID]; o != nil {
			o.From = append(o.From, s.From...)
			slices.Sort(o.From)
			o.From = slices.Compact(o.From)
			continue
		}
		byID[s.ID] = s
		out = append(out, s)
	}
	return out
}

// row 는 tests.tsv 의 한 줄이다 — 시험 하나가 함수 하나에 넣은 입력.
type row struct {
	from, fn             string
	total, kept, dropped int
	drops                []string // dropped 의 까닭
}

// selectSamples 는 거둔 입력마다 결과를 붙이고, 시험·함수마다 바이트 상한 안에서 열쇠 순으로 고른다. have 는 파일에서 온 표본이다 —
// 이미 싣는 것이라 상한에 세지 않고 온 곳만 더한다.
func selectSamples(buckets []*rec.Bucket, maxBytes int, have map[string]bool) ([]*sample, []row, error) {
	kept := make([][]*sample, len(buckets))
	rows := make([]row, len(buckets))
	err := each(len(buckets), func(r *replayer, i int) error {
		b := buckets[i]
		rows[i] = row{from: b.From, fn: b.Fn, total: b.Total}
		bad, size := 0, 0
		var smallest *sample
		smallestSize := 0
		for _, l := range b.Lines {
			hash, out, err := r.call(b.Fn, l.Args, l.Calls)
			if err != nil || hash != l.Hash {
				bad++
				continue
			}
			s := &sample{ID: l.Key, From: []string{b.From}, Args: l.Args, Calls: l.Calls, Out: out, fn: b.Fn}
			if have[s.ID] {
				kept[i] = append(kept[i], s)
				continue
			}
			if targetByID[b.Fn].few && len(kept[i]) >= fewPer {
				continue
			}
			n := len(s.append(nil))
			if smallest == nil || n < smallestSize {
				smallest, smallestSize = s, n
			}
			if size+n > maxBytes {
				continue
			}
			size += n
			kept[i] = append(kept[i], s)
		}
		if kept[i] == nil && smallest != nil && smallestSize <= 5*maxBytes {
			kept[i] = append(kept[i], smallest) // 모두 큰 시험도 하나는 남긴다
		}
		rows[i].kept = len(kept[i])
		for _, why := range sortedKeys(b.Drops) {
			d := b.Drops[why]
			rows[i].dropped += d.N
			rows[i].drops = append(rows[i].drops, fmt.Sprintf("%s %d개(가장 큰 것 %d바이트)", why, d.N, d.MaxBytes))
		}
		if bad > 0 {
			rows[i].dropped += bad
			rows[i].drops = append(rows[i].drops, fmt.Sprintf("입력만으로 부르면 시험 안의 결과와 다름 %d개", bad))
		}
		return nil
	})
	return slices.Concat(kept...), rows, err
}

func testsTable(tests []string, rows []row) []byte {
	byTest := map[string][]row{}
	for _, t := range tests {
		byTest[t] = nil
	}
	for _, r := range rows {
		byTest[r.from] = append(byTest[r.from], r)
	}
	b := []byte("시험\t함수\t서로 다른 입력\t표본\t뺀 까닭\n")
	for _, t := range sortedKeys(byTest) {
		if len(byTest[t]) == 0 {
			b = append(b, t+"\t-\t0\t0\t\n"...)
		}
		for _, r := range byTest[t] {
			drops := r.drops
			if left := r.total - r.kept - r.dropped; left > 0 {
				drops = append(drops, fmt.Sprintf("상한을 넘어 고르지 않음 %d개", left))
			}
			b = fmt.Appendf(b, "%s\t%s\t%d\t%d\t%s\n", r.from, r.fn, r.total, r.kept, strings.Join(drops, "; "))
		}
	}
	return b
}
