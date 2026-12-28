// goldmarkgen 은 Go 판 goldmark 를 정답으로 삼아 crates/goldmark 의 표와 표본을 만든다(README.md).
package main

import (
	"bytes"
	"encoding/base64"
	"encoding/binary"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"time"
	"unicode"
)

const usage = `쓰는 법: go run ./porting/goldmarkgen <명령>
  tables               crates/goldmark/src/util/tables.rs 를 다시 만든다
  make                 porting/goldmarkgen/samples.tsv 를 다시 만든다
  testdata             goldmark 모듈의 시험 자료와 LICENSE 를 crates/goldmark 에 베낀다
  check                지금 goldmark 의 결과를 samples.tsv·tables.rs·testdata 와 견준다
  show <조> <파일>      파일 하나의 결과를 낸다(조: mdoc·full·tree)
  fuzz <씨> <수> <폴더>  고친 글을 만들어 <폴더>/in.bin 과 정답 지문 <폴더>/go.txt 를 적는다
  bench <파일> <초>     문서 하나를 파싱·렌더하는 가장 짧은 시간(ns)`

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func run(args []string) error {
	if len(args) == 0 {
		return fmt.Errorf("%s", usage)
	}
	switch {
	case args[0] == "tables" && len(args) == 1:
		b, err := tables()
		if err != nil {
			return err
		}
		return os.WriteFile(tablesPath, b, 0o644)
	case args[0] == "make" && len(args) == 1:
		in, err := inputs()
		if err != nil {
			return err
		}
		return os.WriteFile(samplesPath, samples(in), 0o644)
	case args[0] == "testdata" && len(args) == 1:
		files, err := testdata()
		if err != nil {
			return err
		}
		if err := os.MkdirAll(testdataPath, 0o755); err != nil {
			return err
		}
		for p, b := range files {
			if err := os.WriteFile(p, b, 0o644); err != nil {
				return err
			}
		}
		return nil
	case args[0] == "check" && len(args) == 1:
		return check()
	case args[0] == "show" && len(args) == 3:
		src, err := os.ReadFile(args[2])
		if err != nil {
			return err
		}
		b, err := show(args[1], src)
		if err != nil {
			return err
		}
		_, err = os.Stdout.Write(b)
		return err
	case args[0] == "fuzz" && len(args) == 4:
		seed, err := strconv.ParseUint(args[1], 10, 64)
		if err != nil {
			return err
		}
		n, err := strconv.Atoi(args[2])
		if err != nil {
			return err
		}
		return fuzz(seed, n, args[3])
	case args[0] == "bench" && len(args) == 3:
		src, err := os.ReadFile(args[1])
		if err != nil {
			return err
		}
		sec, err := strconv.ParseFloat(args[2], 64)
		if err != nil {
			return err
		}
		return bench(src, time.Duration(sec*float64(time.Second)))
	}
	return fmt.Errorf("%s", usage)
}

func check() error {
	want, err := os.ReadFile(samplesPath)
	if err != nil {
		return err
	}
	in, err := sampleInputs()
	if err != nil {
		return err
	}
	// 문서는 samples.tsv 에 적힌 글로 견준다. 저장소의 문서를 고쳐도 표본은 그대로다
	for l := range bytes.Lines(want) {
		f := strings.Split(strings.TrimSuffix(string(l), "\n"), "\t")
		if path, ok := strings.CutPrefix(f[0], "file:"); ok && len(f) == 5 {
			src, err := base64.StdEncoding.DecodeString(f[4])
			if err != nil {
				return fmt.Errorf("%s: %w", path, err)
			}
			in = append(in, input{f[0], src})
		}
	}
	if !bytes.Equal(want, samples(in)) {
		return fmt.Errorf("%s 가 지금 goldmark·표본과 다름 — just goldmark-samples 로 다시 만들고 바뀐 줄을 본다", samplesPath)
	}
	// 글자 표는 goldmark 와 이 도구를 돌리는 Go 의 유니코드 판에서 나온다
	t, err := tables()
	if err != nil {
		return err
	}
	if got, err := os.ReadFile(tablesPath); err != nil || !bytes.Equal(t, got) {
		return fmt.Errorf("%s 가 지금 goldmark·Go unicode %s 의 것과 다름(%v) — just goldmark-samples 로 다시 만든다", tablesPath, unicode.Version, err)
	}
	return checkTestdata()
}

const (
	testdataPath = "crates/goldmark/testdata"
	// 옮긴 코드와 시험 자료의 사용권. 크레이트와 함께 가도록 뿌리에 둔다
	licensePath = "crates/goldmark/LICENSE-goldmark"
)

// testdata 는 goldmark 모듈의 사용권과, 시험 자료 가운데 옮긴 것에 드는 파일이다(typographer 는 옮기지 않았다).
func testdata() (map[string][]byte, error) {
	dir, err := exec.Command("go", "list", "-m", "-f", "{{.Dir}}", "github.com/yuin/goldmark").Output()
	if err != nil {
		return nil, err
	}
	ret := map[string][]byte{}
	for _, p := range []string{
		"LICENSE", "_test/spec.json", "_test/extra.txt", "_test/options.txt",
		"extension/_test/definition_list.txt", "extension/_test/footnote.txt", "extension/_test/linkify.txt",
		"extension/_test/strikethrough.txt", "extension/_test/table.txt", "extension/_test/tasklist.txt",
	} {
		b, err := os.ReadFile(filepath.Join(strings.TrimSpace(string(dir)), p))
		if err != nil {
			return nil, err
		}
		to := filepath.Join(testdataPath, filepath.Base(p))
		if p == "LICENSE" {
			to = licensePath
		}
		ret[to] = b
	}
	return ret, nil
}

func checkTestdata() error {
	files, err := testdata()
	if err != nil {
		return err
	}
	for p, want := range files {
		if got, err := os.ReadFile(p); err != nil || !bytes.Equal(want, got) {
			return fmt.Errorf("%s 가 goldmark 모듈의 것과 다름(%v)", p, err)
		}
	}
	return nil
}

func writeDoc(w io.Writer, b []byte) error {
	var n [4]byte
	binary.LittleEndian.PutUint32(n[:], uint32(len(b)))
	if _, err := w.Write(n[:]); err != nil {
		return err
	}
	_, err := w.Write(b)
	return err
}

func bench(src []byte, d time.Duration) error {
	md := newMdoc()
	best := time.Duration(1 << 62)
	for start, n := time.Now(), 0; n < 3 || time.Since(start) < d; n++ {
		t := time.Now()
		var b bytes.Buffer
		if err := md.Convert(src, &b); err != nil {
			return err
		}
		best = min(best, time.Since(t))
	}
	fmt.Println(best.Nanoseconds())
	return nil
}
