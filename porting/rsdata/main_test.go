package main

import (
	"fmt"
	"os"
	"os/exec"
	"strings"
	"sync"
	"testing"

	"github.com/alecthomas/chroma/v2"
	"github.com/alecthomas/chroma/v2/lexers"
)

// 적어 둔 표가 지금 Go 와 chroma 에서 뽑은 것과 같다. 다르면 just rs-data 를 다시 돌린다.
func TestDataIsFresh(t *testing.T) {
	for path, want := range map[string]string{
		"../../crates/texmath/src/tables.rs":   xmlTables(),
		"../../crates/highlight/src/rules.txt": chromaRules(),
		"../../crates/mdoc/src/tables.rs":      mdocTables(),
	} {
		got, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if string(got) != want {
			t.Errorf("%s 가 낡았다 — just rs-data", path)
		}
	}
}

// 견줄 글이 지금 견본·표본에서 모은 것과 같다. 다르면 just rs-lexers 를 다시 돌린다.
func TestInputsAreFresh(t *testing.T) {
	want, err := lexInputs("../samples")
	if err != nil {
		t.Fatal(err)
	}
	got := lexerInputs(t)
	if len(got) != len(want) {
		t.Fatalf("글 수 %d, 지금은 %d — just rs-lexers", len(got), len(want))
	}
	for i := range got {
		if got[i] != want[i] {
			t.Fatalf("%d 째 글이 다르다(%s) — just rs-lexers", i, want[i].Name)
		}
	}
}

func lexerInputs(t *testing.T) []lexInput {
	t.Helper()
	inputs, err := readInputs("../lexers/inputs.jsonl")
	if err != nil {
		t.Fatal(err)
	}
	return inputs
}

// skippedEndless 는 다시 뽑지 않는 endless 칸의 수다. 끝나지 않는 칸을 모두 다시 뽑으면 시험 시간의 절반을 넘게 쓰므로,
// 이 렉서들의 endless 칸은 손으로 만든 짧은 글(made:)만 다시 뽑는다. 수가 바뀌면 바뀐 칸이 정말 끝나지 않는지 보고 고친다.
var skippedEndless = map[string]int{"Jungle": 424, "JSONata": 113, "SquidConf": 10}

// tokens.tsv 의 지문이 지금 chroma 가 내는 것과 같다. skippedEndless 의 칸 말고는 모두 다시 뽑는다.
//
// chroma 의 렉서는 전역 규칙을 함께 쓰므로(restoreRules) 고루틴이 아니라 이 시험 파일을 프로세스 셋으로 띄워 나눠 돌린다.
func TestTokensAreFresh(t *testing.T) {
	const shards = 3
	shard := os.Getenv("RSDATA_TEST_SHARD")
	if shard == "" {
		t.Parallel()
		var wg sync.WaitGroup
		for k := range shards {
			wg.Go(func() {
				cmd := exec.Command(os.Args[0], "-test.run=^TestTokensAreFresh$")
				cmd.Env = append(os.Environ(), fmt.Sprintf("RSDATA_TEST_SHARD=%d", k))
				if out, err := cmd.CombinedOutput(); err != nil {
					t.Errorf("조각 %d: %v\n%s", k, err, out)
				}
			})
		}
		wg.Wait()
		return
	}

	inputs := lexerInputs(t)
	b, err := os.ReadFile("../lexers/tokens.tsv")
	if err != nil {
		t.Fatal(err)
	}
	rows := map[string][]string{}
	for line := range strings.Lines(string(b)) {
		name, cells, _ := strings.Cut(strings.TrimSuffix(line, "\n"), "\t")
		rows[name] = strings.Split(cells, " ")
	}
	all := lexers.GlobalLexerRegistry.Lexers
	if len(rows) != len(all) {
		t.Fatalf("렉서 수 %d, 지금은 %d — just rs-lexers", len(rows), len(all))
	}
	restoreRules()
	for i, l := range all {
		if fmt.Sprint(i%shards) != shard {
			continue
		}
		name := l.Config().Name
		cells := rows[name]
		if len(cells) != len(inputs) {
			t.Errorf("%s: 글 수 %d, 지금은 %d — just rs-lexers", name, len(cells), len(inputs))
			continue
		}
		want, skips := skippedEndless[name]
		skipped := 0
		for j, in := range inputs {
			if skips && cells[j] == "endless" && !strings.HasPrefix(in.Name, "made:") {
				skipped++
				continue
			}
			if now := lexResult(l, lexerText(l, in)); now != cells[j] {
				t.Errorf("%s: %s 가 %s, 지금은 %s — just rs-lexers", name, in.Name, cells[j], now)
			}
		}
		if skipped != want {
			t.Errorf("%s: 다시 뽑지 않은 endless 칸이 %d, skippedEndless 는 %d", name, skipped, want)
		}
	}
}

// names.tsv 가 지금 chroma 가 내는 것과 같다.
func TestNamesAreFresh(t *testing.T) {
	t.Parallel()
	want, err := lexNames(lexerInputs(t))
	if err != nil {
		t.Fatal(err)
	}
	got, err := os.ReadFile("../lexers/names.tsv")
	if err != nil {
		t.Fatal(err)
	}
	if string(got) != want {
		t.Error("names.tsv 가 낡았다 — just rs-lexers")
	}
}

// Go 판은 앞의 raku 글이 뒤의 raku 글의 색을 바꾼다. Rust 판과 알고 둔 차이다(porting/lexers/README.md).
func TestRakuLeak(t *testing.T) {
	const first, second = "=begin t\n=end te\ns<+<R-$:", "=begin c\n=end c>"
	restoreRules()
	defer restoreRules()
	l := lexers.Get("raku")
	last := func(text string) chroma.Token {
		it, err := l.Tokenise(nil, text)
		if err != nil {
			t.Fatal(err)
		}
		tokens := it.Tokens()
		return tokens[len(tokens)-1]
	}
	if got := last(second); got != (chroma.Token{Type: chroma.Operator, Value: ">"}) {
		t.Errorf("혼자: %v", got)
	}
	restoreRules()
	last(first)
	if got := last(second); got != (chroma.Token{Type: chroma.Punctuation, Value: ">"}) {
		t.Errorf("앞 글 다음: %v", got)
	}
}
