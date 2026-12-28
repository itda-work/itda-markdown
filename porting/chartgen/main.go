// chartgen 은 차트·KPI 의 정답을 Go 판에서 뽑는다. 문서 트리와의 경계(표의 칸 글·속성 → HTML·경고)와, 표본이 바로 닿지 않는
// 작은 함수(눈금·숫자·글자 줄이기)의 입력과 결과다. 적는 자리와 꼴은 porting/charts/README.md 에 있다.
//
//	go run ./porting/chartgen make               porting/charts/cases.jsonl 을 다시 만든다
//	go run ./porting/chartgen check              지금 Go 판으로 다시 만들어 저장소의 것과 견준다(go test ./... 에도 든다)
//	go run ./porting/chartgen fuzz <씨> <n> <폴더>  고친 문서 n 개의 것을 저장소 밖 폴더에 적는다
//
// 감싼 함수는 mdoc 안에 있어야 해서, 이 도구를 overlay 로 다시 컴파일해 돌린다(mdoc_rec.go.txt·gen.go). 그때 곱셈·덧셈을 합치지
// 않게 한다(까닭은 porting/samples/README.md 「소수 계산」).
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

const usage = "쓰는 법: chartgen make | check | fuzz <씨> <n> <폴더>"

// generate 는 다시 컴파일한 판에만 있다(gen.go).
var generate func(root string, args []string) error

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "chartgen:", err)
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

// rebuild 는 감싼 함수를 얹어 이 도구를 다시 컴파일해 돌린다.
func rebuild(root string, args []string) error {
	tmp, err := os.MkdirTemp("", "chartgen")
	if err != nil {
		return err
	}
	defer os.RemoveAll(tmp)
	overlay, err := writeOverlay(root, tmp)
	if err != nil {
		return err
	}
	bin := filepath.Join(tmp, "chartgen")
	env := append(os.Environ(), "GSHS_LOGFILE="+os.DevNull)
	b := exec.Command("go", "build", "-o", bin, "-tags", "chartgen", "-overlay", overlay, "-gcflags=all=-d=fmahash=n", "./porting/chartgen")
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

// writeOverlay 는 chart·kpi 의 이름을 바꾼 소스와 감싼 소스를 dir 에 적는다. ITDA_MARKDOWN_TEST_OVERLAY 의 바꿔 끼운 소스가 있으면 그 위에 얹는다.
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
	for _, f := range []struct{ file, from, to string }{
		{"chart.go", "func (st *state) chart(", "func (st *state) chartgenChart("},
		{"kpi.go", "func (st *state) kpi(", "func (st *state) chartgenKPI("},
	} {
		abs := filepath.Join(root, "mdoc", f.file)
		src := abs
		if p := o.Replace[abs]; p != "" {
			src = p
		}
		b, err := os.ReadFile(src)
		if err != nil {
			return "", err
		}
		if strings.Count(string(b), f.from) != 1 {
			return "", fmt.Errorf("%s 에 %q 가 하나가 아님", f.file, f.from)
		}
		to := filepath.Join(dir, f.file)
		if err := os.WriteFile(to, []byte(strings.Replace(string(b), f.from, f.to, 1)), 0o644); err != nil {
			return "", err
		}
		o.Replace[abs] = to
	}
	o.Replace[filepath.Join(root, "mdoc", "zz_chartgen.go")] = filepath.Join(root, "porting", "chartgen", "mdoc_rec.go.txt")
	b, err := json.Marshal(o)
	if err != nil {
		return "", err
	}
	p := filepath.Join(dir, "overlay.json")
	return p, os.WriteFile(p, b, 0o644)
}
