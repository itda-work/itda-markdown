//go:build ignore

// clusters 는 표준 입력의 글 목록(JSON)을 go.mod 가 고른 uax29 로 글자 묶음마다 나눠 표준 출력에 적는다. edgegen 이 부른다.
package main

import (
	"encoding/json"
	"fmt"
	"os"

	"github.com/clipperhouse/uax29/v2/graphemes"
)

func main() {
	var texts []string
	err := json.NewDecoder(os.Stdin).Decode(&texts)
	out := make([][]string, len(texts))
	for i, t := range texts {
		for it := graphemes.FromString(t); it.Next(); {
			out[i] = append(out[i], it.Value())
		}
	}
	if err == nil {
		err = json.NewEncoder(os.Stdout).Encode(out)
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
