package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"

	"github.com/itda-work/itda-markdown/page"
)

// 명령줄 표본: 빈 폴더에 Files 를 풀고 거기서 itda-markdown Args… 를 돌린다. HOME 도 그 폴더다(폴더 기본값 찾기가 거기서 멈춘다).

type cliInput struct {
	Args  []string
	Files map[string]string
}

type cliOutput struct {
	Stdout, Stderr string
	Exit           int
}

// cliBinary 는 지금 소스로 만든 실행 파일이다. 저장소 규칙대로 ITDA_MARKDOWN_TEST_OVERLAY 가 있으면 그 overlay 로 만든다.
var cliBinary = sync.OnceValues(func() (string, error) {
	root, err := repoRoot()
	if err != nil {
		return "", err
	}
	dir, err := os.MkdirTemp("", "itda-samples-cli")
	if err != nil {
		return "", err
	}
	cleanups = append(cleanups, func() { os.RemoveAll(dir) })
	bin := filepath.Join(dir, "itda-markdown")
	args := []string{"build", "-o", bin}
	if o := os.Getenv("ITDA_MARKDOWN_TEST_OVERLAY"); o != "" {
		args = append(args, "-overlay", o)
	}
	cmd := exec.Command("go", append(args, "./cmd/itda-markdown")...)
	cmd.Dir = root
	if out, err := cmd.CombinedOutput(); err != nil {
		return "", fmt.Errorf("CLI 를 만들지 못함: %w\n%s", err, out)
	}
	return bin, nil
})

// cleanups 는 끝날 때 지울 임시 폴더다(main·시험의 끝에서 부른다).
var cleanups []func()

func runCLI(in cliInput) (cliOutput, error) {
	bin, err := cliBinary()
	if err != nil {
		return cliOutput{}, err
	}
	dir, err := os.MkdirTemp("", "itda-samples-run")
	if err != nil {
		return cliOutput{}, err
	}
	defer os.RemoveAll(dir)
	files := map[string]any{}
	for p, s := range in.Files {
		files[p] = s
	}
	if err := writeFiles(dir, files); err != nil {
		return cliOutput{}, err
	}
	cmd := exec.Command(bin, in.Args...)
	cmd.Dir = dir
	cmd.Env = []string{"HOME=" + dir, "USERPROFILE=" + dir, "PWD=" + dir}
	var out, errOut strings.Builder
	cmd.Stdout, cmd.Stderr = &out, &errOut
	err = cmd.Run()
	var exit *exec.ExitError
	if err != nil && !errors.As(err, &exit) {
		return cliOutput{}, err
	}
	return cliOutput{Stdout: out.String(), Stderr: errOut.String(), Exit: cmd.ProcessState.ExitCode()}, nil
}

func cliInputs(root string) []input {
	read := func(p string) string {
		b, err := os.ReadFile(filepath.Join(root, p))
		if err != nil {
			panic(err) // 저장소에 있는 파일이다
		}
		return string(b)
	}
	report, charts, math := read("mdoc/testdata/report.md"), read("spec/samples/charts-guide.md"), read("mdoc/testdata/math.md")
	acme := map[string]string{"t/acme/theme.json": `{"title":"견본","extends":"classic"}`, "t/acme/theme.css": ".speakers { color: red }\n", "t/broken/theme.json": "{"}
	with := func(m map[string]string, kv ...string) map[string]string {
		out := maps.Clone(m)
		for i := 0; i < len(kv); i += 2 {
			out[kv[i]] = kv[i+1]
		}
		return out
	}
	folder := map[string]string{"_metadata.yml": "number-sections: true\ntheme: mono\n", "docs/_metadata.yml": "author: 견본\n", "docs/a.md": "# 제목\n\n## 절\n\n글\n"}
	var out []input
	add := func(files map[string]string, args ...string) {
		in, err := newInput(cliID, "cli", cliInput{Args: args, Files: files})
		if err != nil {
			panic(err)
		}
		out = append(out, in)
	}
	add(nil)
	add(nil, "help")
	add(nil, "nope")
	add(nil, "render")
	add(nil, "render", "-h")
	add(nil, "render", "없음.md")
	add(nil, "render", "-nope", "a.md")
	add(map[string]string{"report.md": report}, "render", "report.md")
	add(map[string]string{"math.md": math}, "render", "math.md")
	add(map[string]string{"a.md": "# 제\xff목\n\n글\x00자\n"}, "render", "a.md")
	add(map[string]string{"a.md": ""}, "render", "a.md")
	add(map[string]string{"a.md": "# 가\n"}, "render", "-theme", "mono", "a.md")
	add(folder, "render", "docs/a.md")
	add(folder, "render", "-page", "docs/a.md")
	add(map[string]string{"charts.md": charts}, "render", "-page", "-theme", "bold", "charts.md")
	add(map[string]string{"a.md": "# 가\n"}, "render", "-page", "-theme", "nope", "a.md")
	add(with(acme, "a.md", ":::speakers\n연사 소개\n:::\n"), "render", "a.md")
	add(with(acme, "a.md", ":::speakers\n연사 소개\n:::\n"), "render", "-themes", "t", "a.md")
	add(nil, "check")
	add(map[string]string{"report.md": report, "charts.md": charts}, "check", "charts.md", "report.md")
	add(map[string]string{"charts.md": charts}, "check", "charts.md")
	add(with(acme, "a.md", ":::speakers\n연사 소개\n:::\n"), "check", "-themes", "t", "a.md")
	add(nil, "syntax")
	add(nil, "syntax", "math")
	add(nil, "syntax", "nope")
	add(nil, "syntax", "a", "b")
	add(nil, "themes")
	add(acme, "themes", "-themes", "t")
	add(nil, "themes", "-themes", "없음")
	add(nil, "themes", "x")
	// 원문 상한(4MB)을 한 바이트 넘는 파일
	big := append([]byte(`{"Args":["render","big.md"],"Files":{"big.md":`), repeat{"a", page.MaxCheckBytes + 1}.json()...)
	return append(out, input{Fn: cliID, From: "cli", Args: []json.RawMessage{append(big, "}}"...)}})
}
