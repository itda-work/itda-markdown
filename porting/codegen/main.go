// codegen 은 코드 블록과 판서 색칠의 정답을 Go 판에서 뽑는다. 문서 전체가 아니라 코드 블록 하나하나의 HTML·경고·편집기 토큰과, 표본이 바로
// 닿지 않는 작은 함수(펜스 줄 가르기·줄 목록·경로 검사)의 입력과 결과다. 적는 자리와 꼴은 porting/codes/README.md 에 있다.
//
//	go run ./porting/codegen make               porting/codes/cases.jsonl 을 다시 만든다
//	go run ./porting/codegen check              지금 Go 판으로 다시 만들어 저장소의 것과 견준다(go test ./... 에도 든다)
//	go run ./porting/codegen fuzz <씨> <n> <폴더>  되는대로 만든 입력 n 묶음의 것을 저장소 밖 폴더에 적는다
//
// 밖에서 부를 수 없는 함수는 mdoc 안에 있어야 해서, 이 도구를 overlay 로 다시 컴파일해 돌린다(mdoc_rec.go.txt·gen.go).
package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
)

const usage = "쓰는 법: codegen make | check | fuzz <씨> <n> <폴더>"

// generate 는 다시 컴파일한 판에만 있다(gen.go).
var generate func(root string, args []string) error

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "codegen:", err)
		os.Exit(1)
	}
}

func run(args []string) error {
	if !(len(args) == 1 && (args[0] == "make" || args[0] == "check") || len(args) == 4 && args[0] == "fuzz") {
		return errors.New(usage)
	}
	out, err := exec.Command("go", "list", "-m", "-f", "{{.Dir}}").Output()
	if err != nil {
		return fmt.Errorf("go list -m: %w", err)
	}
	root := strings.TrimSpace(string(out))
	if generate != nil {
		return generate(root, args)
	}
	return rebuild(root, args)
}

// rebuild 는 mdoc_rec.go.txt 를 mdoc 에 얹어 이 도구를 다시 컴파일해 돌린다. 그림의 소수가 기계마다 같게 곱셈·덧셈을 합치지 않는다
// (porting/samples/README.md 「소수 계산」).
func rebuild(root string, args []string) error {
	tmp, err := os.MkdirTemp("", "codegen")
	if err != nil {
		return err
	}
	defer os.RemoveAll(tmp)
	overlay, err := writeOverlay(root, tmp)
	if err != nil {
		return err
	}
	bin := filepath.Join(tmp, "codegen")
	env := append(os.Environ(), "GSHS_LOGFILE="+os.DevNull)
	b := exec.Command("go", "build", "-o", bin, "-tags", "codegen", "-overlay", overlay, "-gcflags=all=-d=fmahash=n", "./porting/codegen")
	b.Dir, b.Env = root, env
	if out, err := b.CombinedOutput(); err != nil {
		return fmt.Errorf("다시 컴파일하지 못함: %w\n%s", err, out[max(0, len(out)-4000):])
	}
	c := exec.Command(bin, args...)
	c.Env = env
	if out, err := c.CombinedOutput(); err != nil {
		return fmt.Errorf("%w\n%s", err, out[max(0, len(out)-8000):])
	}
	return nil
}

// writeOverlay 는 얹을 파일의 목록을 dir 에 적는다. ITDA_MARKDOWN_TEST_OVERLAY 의 바꿔 끼운 소스가 있으면 그 위에 얹는다.
func writeOverlay(root, dir string) (string, error) {
	var o struct{ Replace map[string]string }
	if p := os.Getenv("ITDA_MARKDOWN_TEST_OVERLAY"); p != "" {
		b, err := os.ReadFile(p)
		if err != nil {
			return "", err
		}
		if err := json.Unmarshal(b, &o); err != nil {
			return "", err
		}
	}
	if o.Replace == nil {
		o.Replace = map[string]string{}
	}
	o.Replace[filepath.Join(root, "mdoc", "zz_codegen.go")] = filepath.Join(root, "porting", "codegen", "mdoc_rec.go.txt")
	b, err := json.Marshal(o)
	if err != nil {
		return "", err
	}
	p := filepath.Join(dir, "overlay.json")
	return p, os.WriteFile(p, b, 0o644)
}
