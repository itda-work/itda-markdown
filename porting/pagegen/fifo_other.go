//go:build !unix

package main

import "errors"

// 이 도구는 Unix 에서만 돌린다.
func mkfifo(string) error { return errors.New("FIFO 를 만들 수 없는 운영 체제") }
