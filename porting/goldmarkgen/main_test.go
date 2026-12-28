package main

import "testing"

// goldmark 판을 올리거나 표본이 바뀌면 samples.tsv·testdata 도 다시 만들어야 한다.
func TestSamples(t *testing.T) {
	t.Chdir("../..")
	if err := check(); err != nil {
		t.Fatal(err)
	}
}
