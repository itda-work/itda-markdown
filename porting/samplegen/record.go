package main

import (
	"archive/tar"
	"bufio"
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"maps"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"sync"

	"github.com/itda-work/itda-markdown/porting/rec"
)

const modulePath = "github.com/itda-work/itda-markdown"

// parallelTests 는 함께 도는 go test 수다. 시간 기준 시험이 서로 밀리지 않게 적게 둔다.
const parallelTests = 3

// shardAt 보다 시험이 많은 패키지(mdoc)는 parallelTests 조각으로 나눠 돈다.
const shardAt = 300

// recordTests 는 시험 전체를 기록 코드와 함께 돌려 시험·함수마다 입력을 거둔다. tests 는 저장소의 시험 모두("파일:이름")다.
// 하나라도 실패하면 거둔 것을 쓰지 않는다. 결과는 도는 차례·나누는 법과 상관없다 — 고르기를 시험마다 따로 한다(rec.Call.End).
//
// 시험은 정답 커밋을 tmp 에 푼 것으로 돈다. 저장소의 .md 를 모두 읽는 시험이 있어서, 작업본에서 돌리면 표본의 README 나 AGENTS.md 를
// 고칠 때마다 표본이 바뀐다.
func recordTests(repo, commit, tmp string, maxPer int) (buckets []*rec.Bucket, tests []string, sigs map[string]string, err error) {
	if tests, err = listTests(repo); err != nil {
		return nil, nil, nil, err
	}
	root, err := exportCommit(repo, commit, filepath.Join(tmp, "src"))
	if err != nil {
		return nil, nil, nil, err
	}
	byPkg := map[string][]string{}
	for _, t := range tests {
		file, name, _ := strings.Cut(t, ":")
		byPkg[path.Dir(file)] = append(byPkg[path.Dir(file)], name)
	}
	names, err := testPackages(root, sortedKeys(byPkg))
	if err != nil {
		return nil, nil, nil, err
	}
	overlay, sigs, err := writeOverlay(root, tmp, names)
	if err != nil {
		return nil, nil, nil, err
	}
	recDir := filepath.Join(tmp, "rec")
	if err := os.MkdirAll(recDir, 0o755); err != nil {
		return nil, nil, nil, err
	}

	var runs [][]string
	rest := []string{"-p", "2"}
	for _, p := range sortedKeys(names) {
		if len(byPkg[p]) < shardAt {
			rest = append(rest, "./"+p)
			continue
		}
		shards := make([][]string, parallelTests)
		for i, n := range byPkg[p] {
			shards[i%parallelTests] = append(shards[i%parallelTests], n)
		}
		for _, s := range shards {
			runs = append(runs, []string{"-run", "^(" + strings.Join(s, "|") + ")$", "./" + p})
		}
	}
	runs = append(runs, rest)
	errs := make([]error, len(runs))
	sem := make(chan struct{}, parallelTests)
	var wg sync.WaitGroup
	for i, r := range runs {
		wg.Go(func() {
			sem <- struct{}{}
			defer func() { <-sem }()
			cmd := exec.Command("go", append([]string{"test", "-count=1", "-overlay", overlay}, r...)...)
			cmd.Dir = root
			// tracebackancestors: 하위 시험의 스택에서 부모 시험을 찾는다(rec.ancestorTest)
			cmd.Env = append(os.Environ(), rec.EnvDir+"="+recDir, rec.EnvRoot+"="+root, rec.EnvMax+"="+strconv.Itoa(maxPer),
				rec.EnvFull+"="+strings.Join(fullTests, ","),
				"ITDA_MARKDOWN_STRICT=1", "GODEBUG=tracebackancestors=8")
			if out, err := cmd.CombinedOutput(); err != nil {
				errs[i] = fmt.Errorf("기록하며 돌린 시험이 실패함: %w\n%s", err, out[max(0, len(out)-4000):])
			}
		})
	}
	wg.Wait()
	if err := errors.Join(errs...); err != nil {
		return nil, nil, nil, err
	}
	buckets, err = readBuckets(recDir)
	return buckets, tests, sigs, err
}

// exportCommit 은 commit 의 파일을 dir 에 풀고 기록 코드(porting/rec)를 작업본의 것으로 바꿔 둔다. 돌려주는 것은 링크를 푼 dir 이다.
func exportCommit(repo, commit, dir string) (string, error) {
	b, err := exec.Command("git", "-C", repo, "archive", "--format=tar", commit).Output()
	if err != nil {
		return "", fmt.Errorf("git archive %s: %w", commit, err)
	}
	for r := tar.NewReader(bytes.NewReader(b)); ; {
		h, err := r.Next()
		if err == io.EOF {
			break
		} else if err != nil {
			return "", err
		}
		if !filepath.IsLocal(filepath.FromSlash(h.Name)) && h.Typeflag != tar.TypeXGlobalHeader {
			return "", fmt.Errorf("폴더 밖 경로 %q", h.Name)
		}
		p := filepath.Join(dir, filepath.FromSlash(h.Name))
		switch h.Typeflag {
		case tar.TypeXGlobalHeader:
		case tar.TypeDir:
			err = os.MkdirAll(p, 0o755)
		case tar.TypeReg:
			var data []byte
			if data, err = io.ReadAll(r); err == nil {
				err = errors.Join(os.MkdirAll(filepath.Dir(p), 0o755), os.WriteFile(p, data, h.FileInfo().Mode().Perm()))
			}
		default:
			err = fmt.Errorf("%s: 풀 수 없는 종류 %c", h.Name, h.Typeflag)
		}
		if err != nil {
			return "", err
		}
	}
	recDir := filepath.Join(dir, "porting", "rec")
	if err := os.RemoveAll(recDir); err != nil {
		return "", err
	}
	if err := os.CopyFS(recDir, os.DirFS(filepath.Join(repo, "porting", "rec"))); err != nil {
		return "", err
	}
	return filepath.EvalSymlinks(dir)
}

// testPackages 는 표본 함수에 닿는 시험 패키지(폴더 → 패키지 이름)다. 렌더러를 부르지 않는 시험(web 등)은 기록하지 않는다.
func testPackages(root string, dirs []string) (map[string]string, error) {
	args := []string{"list", "-test", "-f", `{{.ForTest}} {{.ImportPath}} {{.Name}} {{join .Deps ","}}`}
	for _, d := range dirs {
		args = append(args, "./"+d)
	}
	cmd := exec.Command("go", args...)
	cmd.Dir = root
	out, err := cmd.Output()
	if err != nil {
		return nil, fmt.Errorf("go list: %w", err)
	}
	pkgs := map[string]bool{}
	for _, t := range targets {
		if !t.tool {
			pkgs[modulePath+"/"+t.pkg] = true
		}
	}
	names, reach := map[string]string{}, map[string]bool{}
	rel := func(p string) string { return strings.TrimPrefix(p, modulePath+"/") }
	for l := range strings.Lines(string(out)) {
		// 시험 실행 파일("x.test")의 의존이 시험이 쓰는 모든 패키지다
		f := strings.Split(strings.TrimRight(l, "\n"), " ")
		if len(f) == 0 {
			continue
		}
		if f[0] == "" && len(f) >= 4 && strings.HasSuffix(f[1], ".test") {
			p := strings.TrimSuffix(f[1], ".test")
			for d := range strings.SplitSeq(strings.Join(f[3:], " "), ",") {
				d, _, _ = strings.Cut(d, " ")
				reach[rel(p)] = reach[rel(p)] || pkgs[d]
			}
		} else if f[0] == "" && len(f) >= 3 {
			names[rel(f[1])] = f[2]
		}
	}
	maps.DeleteFunc(names, func(p, _ string) bool { return !reach[p] })
	return names, nil
}

var testFuncRe = regexp.MustCompile(`(?m)^func ((?:Test|Fuzz)(?:[^a-z(][^( ]*)?)\(\w+ \*testing\.[TF]\)`)

// listTests 는 저장소의 시험 함수를 모두 센다(porting/ 은 빼고).
func listTests(root string) ([]string, error) {
	files, err := trackedFiles(root, "*_test.go")
	if err != nil {
		return nil, err
	}
	var out []string
	for _, f := range files {
		if strings.HasPrefix(f, "porting/") {
			continue
		}
		b, err := os.ReadFile(filepath.Join(root, f))
		if err != nil {
			return nil, err
		}
		for _, m := range testFuncRe.FindAllSubmatch(b, -1) {
			out = append(out, f+":"+string(m[1]))
		}
	}
	slices.Sort(out)
	return out, nil
}

// trackedFiles 는 git 이 아는 파일이다(경로 순).
func trackedFiles(root string, patterns ...string) ([]string, error) {
	out, err := exec.Command("git", append([]string{"-C", root, "ls-files", "-z", "--"}, patterns...)...).Output()
	if err != nil {
		return nil, fmt.Errorf("git ls-files: %w", err)
	}
	files := strings.Split(strings.TrimSuffix(string(out), "\x00"), "\x00")
	slices.Sort(files)
	return files, nil
}

// readBuckets 는 기록 파일들을 읽는다. 차례는 시험·함수 순이다.
func readBuckets(dir string) ([]*rec.Bucket, error) {
	files, err := filepath.Glob(filepath.Join(dir, "rec-*.jsonl"))
	if err != nil {
		return nil, err
	}
	byID := map[string]*rec.Bucket{}
	for _, p := range files {
		f, err := os.Open(p)
		if err != nil {
			return nil, err
		}
		d := json.NewDecoder(bufio.NewReaderSize(f, 1<<20))
		for {
			b := &rec.Bucket{}
			err := d.Decode(b)
			if err == io.EOF {
				break
			}
			if err != nil {
				f.Close()
				return nil, err
			}
			id := b.From + "\t" + b.Fn
			if o := byID[id]; o != nil {
				b = mergeBuckets(o, b)
			}
			byID[id] = b
		}
		f.Close()
	}
	var out []*rec.Bucket
	for _, k := range sortedKeys(byID) {
		out = append(out, byID[k])
	}
	return out, nil
}

// mergeBuckets 는 자기를 다시 띄우는 시험(부모·자식 프로세스)의 기록을 합친다. 자식은 부모와 같은 입력을 넣는다고 보고 수는 큰 쪽을 쓰되,
// 합친 표본보다 적게 세지는 않는다.
func mergeBuckets(a, b *rec.Bucket) *rec.Bucket {
	if b.Total > a.Total {
		a, b = b, a
	}
	a.Lines = append(a.Lines, b.Lines...)
	slices.SortFunc(a.Lines, func(x, y *rec.Line) int { return strings.Compare(x.Key+x.Hash, y.Key+y.Hash) })
	a.Lines = slices.CompactFunc(a.Lines, func(x, y *rec.Line) bool { return x.Key == y.Key })
	a.Total = max(a.Total, len(a.Lines))
	return a
}

func sortedKeys[V any](m map[string]V) []string { return slices.Sorted(maps.Keys(m)) }
