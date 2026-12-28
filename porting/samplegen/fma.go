package main

import (
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
)

// Go 는 arm64 등에서 x*y+z 를 한 번만 반올림하는 명령(FMA)으로 합친다. 그래서 같은 소스도 amd64(GOAMD64=v1)·wasm 과 마지막 자리가
// 갈리고, 드물게 차트 좌표의 소수 첫째 자리가 다르다. 정답은 합치지 않는 쪽이다 — CI(amd64)·wasm 과 같고, Rust 도 스스로 합치지 않는다.
// 합치는 기계에서는 컴파일러의 디버그 값 fmahash 로 끄고 자신을 다시 띄운다(GSHS_LOGFILE 은 그 값이 내는 기록을 버린다).

const envUnfused = "ITDA_SAMPLES_UNFUSED"

//go:noinline
func mulAdd(x, y, z float64) float64 { return x*y + z }

// fused 는 이 프로그램이 곱셈·덧셈을 합치는 판으로 컴파일됐는지다.
func fused() bool {
	x := 1 + 1.0/(1<<30)
	return mulAdd(x, x, -float64(x*x)) != 0
}

// unfusedCommand 는 이 도구를 합치지 않는 판으로 돌리는 명령이다. 아래에서 도는 go test·go build 도 GOFLAGS 를 물려받는다.
func unfusedCommand(args ...string) (*exec.Cmd, error) {
	if os.Getenv(envUnfused) != "" {
		return nil, errors.New("곱셈·덧셈을 합치지 않게 컴파일하지 못함 — 이 Go 판에 -d=fmahash 가 없으면 GOARCH=amd64 로 돌린다")
	}
	root, err := repoRoot()
	if err != nil {
		return nil, err
	}
	tmp, err := os.MkdirTemp("", "samplegen-unfused")
	if err != nil {
		return nil, err
	}
	cleanups = append(cleanups, func() { os.RemoveAll(tmp) })
	bin := filepath.Join(tmp, "samplegen")
	env := append(os.Environ(), envUnfused+"=1", "GSHS_LOGFILE="+os.DevNull,
		"GOFLAGS="+strings.TrimSpace(os.Getenv("GOFLAGS")+" -gcflags=all=-d=fmahash=n"))
	build := []string{"build", "-o", bin}
	if o := os.Getenv("ITDA_MARKDOWN_TEST_OVERLAY"); o != "" {
		build = append(build, "-overlay", o)
	}
	// 빌드의 글은 실패했을 때만 보인다 — GSHS_LOGFILE 없이 만든 것이 빌드 캐시에 있으면 go 가 그때의 기록을 다시 낸다
	b := exec.Command("go", append(build, "./porting/samplegen")...)
	b.Dir, b.Env = root, env
	if out, err := b.CombinedOutput(); err != nil {
		return nil, fmt.Errorf("곱셈·덧셈을 합치지 않는 판을 만들지 못함: %w\n%s", err, out[max(0, len(out)-4000):])
	}
	cmd := exec.Command(bin, args...)
	cmd.Dir, cmd.Env = root, env
	return cmd, nil
}

var numberRe = regexp.MustCompile(`[0-9]+(?:\.[0-9]+)?`)

// sameButNumbers 는 두 결과가 수 말고는 같은지다 — 합치는 판에서 거칠게 볼 때 쓴다.
func sameButNumbers(a, b string) bool {
	return numberRe.ReplaceAllString(a, "0") == numberRe.ReplaceAllString(b, "0")
}
