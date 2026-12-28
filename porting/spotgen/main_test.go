package main

import "testing"

// Go 판의 자리 찾기나 표본의 글이 바뀌면 samples.tsv 도 다시 만들어야 한다. 큰 글의 지문은 `just spot-check` 만 다시 본다.
func TestSamples(t *testing.T) {
	t.Chdir("../..")
	if err := check(false); err != nil {
		t.Fatal(err)
	}
}
