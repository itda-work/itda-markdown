// Package rec 는 시험이 도는 동안 공개 함수에 들어간 입력과 나온 결과를 적는다(porting/samplegen 이 쓴다).
//
// 제품 코드는 이 패키지를 부르지 않는다. samplegen 이 go test -overlay 로 얹는 소스만 부르고, 환경 변수 EnvDir 이 없으면 아무것도
// 적지 않는다. 값을 적고 되돌리는 규칙(encode.go·decode.go)은 표본을 만들고 견주는 쪽도 함께 쓴다.
package rec

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io/fs"
	"maps"
	"math"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"runtime"
	"slices"
	"sort"
	"strconv"
	"strings"
	"sync"

	"github.com/itda-work/itda-markdown/themes"
)

const (
	EnvDir  = "ITDA_SAMPLES_REC"  // 기록 파일을 둘 폴더
	EnvMax  = "ITDA_SAMPLES_MAX"  // 시험·함수마다 남길 입력 수
	EnvArgs = "ITDA_SAMPLES_ARGS" // 거둘 입력 하나의 바이트 상한(비면 MaxArgs)
	EnvRoot = "ITDA_SAMPLES_ROOT" // 저장소 폴더(온 곳을 상대 경로로 적는다)
	EnvFull = "ITDA_SAMPLES_FULL" // EnvMax 를 걸지 않는 시험들("파일:시험", 쉼표로 잇는다)
	// OverlayFile 은 감싼 함수가 든 파일 이름이다. 호출 스택에서 이 파일이 두 번 나오면 다른 기록 안의 호출이다.
	OverlayFile = "zz_samples_rec.go"
	// DocDir 은 문서 경로의 폴더 자리표다.
	DocDir = "/samples/"

	module = "github.com/itda-work/itda-markdown/"
	// MaxArgs 를 넘는 입력(바이트)은 수와 크기만 센다(상한·시간 시험의 큰 입력).
	MaxArgs = 64 << 10
)

// Line 은 입력 하나다.
type Line struct {
	Key   string               `json:"k"`
	Args  []json.RawMessage    `json:"args"`
	Calls map[string][]CallLog `json:"calls,omitempty"`
	Hash  string               `json:"hash"` // 시험 안에서 나온 결과의 지문
}

// Bucket 은 시험 하나가 함수 하나에 넣은 입력들이다. 기록 파일 한 줄이다.
type Bucket struct {
	Fn    string           `json:"fn"`
	From  string           `json:"from"`  // "파일:시험"
	Total int              `json:"total"` // 서로 다른 입력 수
	Drops map[string]*Drop `json:"drops,omitempty"`
	Lines []*Line          `json:"lines"` // 열쇠 순으로 앞의 것 EnvMax 개

	seen map[string]bool
}

// Drop 은 표본으로 쓰지 못한 입력들이다(까닭마다).
type Drop struct {
	N        int `json:"n"`
	MaxBytes int `json:"max_bytes"`
}

// IsModuleType 은 이 모듈이 정한 타입인지다.
func IsModuleType(t reflect.Type) bool { return strings.HasPrefix(t.PkgPath(), module) }

// Hash 는 적은 값의 지문이다.
func Hash(b []byte) string {
	s := sha256.Sum256(b)
	return hex.EncodeToString(s[:])[:16]
}

// Key 는 함수와 입력의 지문이다. 표본의 id 다.
func Key(fn string, args []json.RawMessage, calls map[string][]CallLog) string {
	h := sha256.New()
	h.Write([]byte(fn))
	for _, a := range args {
		h.Write([]byte{0})
		h.Write(a)
	}
	for _, name := range slices.Sorted(maps.Keys(calls)) {
		for _, c := range calls[name] {
			h.Write([]byte("\x01" + name))
			for _, v := range slices.Concat(c.In, c.Out) {
				h.Write([]byte{0})
				h.Write(v)
			}
		}
	}
	return hex.EncodeToString(h.Sum(nil))[:16]
}

// Size 는 적은 입력의 바이트 수다.
func Size(args []json.RawMessage, calls map[string][]CallLog) int {
	n := 0
	for _, a := range args {
		n += len(a)
	}
	for _, l := range calls {
		for _, c := range l {
			for _, v := range slices.Concat(c.In, c.Out) {
				n += len(v)
			}
		}
	}
	return n
}

var (
	mu      sync.Mutex
	buckets = map[[2]string]*Bucket{}
	maxAll  = sync.OnceValue(func() int { n, _ := strconv.Atoi(os.Getenv(EnvMax)); return n })
	full    = sync.OnceValue(func() []string { return strings.Split(os.Getenv(EnvFull), ",") })
	maxArgs = sync.OnceValue(func() int {
		if n, err := strconv.Atoi(os.Getenv(EnvArgs)); err == nil {
			return n
		}
		return MaxArgs
	})

	wrapped sync.Map // Call.wrap 이 끼운 함수의 코드 주소(reflect.MakeFunc 는 모두 한 주소다)

	themesMu sync.Mutex
	themesOf = map[any][]byte{}
)

// maxKeep 은 그 시험이 함수마다 남길 입력 수다.
func maxKeep(from string) int {
	if slices.Contains(full(), from) {
		return math.MaxInt
	}
	return maxAll()
}

// Main 은 시험을 돌리고 거둔 것을 파일에 적는다. samplegen 이 패키지마다 얹는 TestMain 이 부른다.
func Main(run func() int) {
	code := run()
	if dir := os.Getenv(EnvDir); dir != "" {
		if err := flush(dir); err != nil {
			fmt.Fprintln(os.Stderr, "기록을 적지 못함:", err)
			code = 1
		}
	}
	os.Exit(code)
}

func flush(dir string) error {
	mu.Lock()
	defer mu.Unlock()
	f, err := os.CreateTemp(dir, "rec-*.jsonl")
	if err != nil {
		return err
	}
	e := json.NewEncoder(f)
	e.SetEscapeHTML(false)
	for _, b := range buckets {
		if err := e.Encode(b); err != nil {
			f.Close()
			return err
		}
	}
	return f.Close()
}

// Call 은 적고 있는 호출 하나다.
type Call struct {
	fn, from string
	args     []json.RawMessage
	calls    map[string][]CallLog
	bad      string
	mu       sync.Mutex
}

// Begin 은 기록을 연다. 기록하지 않는 때(환경 변수 없음, 다른 기록 안의 호출)면 nil 이다.
func Begin(fn string) *Call { return begin(fn, false) }

// BeginDirect 는 Begin 과 같되 시험 파일이 바로 부른 것만 기록한다 — 제품 코드가 디스크 경로 등으로 거듭 부르는 함수에 쓴다.
func BeginDirect(fn string) *Call { return begin(fn, true) }

func begin(fn string, direct bool) *Call {
	if os.Getenv(EnvDir) == "" {
		return nil
	}
	pcs := make([]uintptr, 1024)
	frames := runtime.CallersFrames(pcs[:runtime.Callers(3, pcs)]) // 감싼 함수부터
	depth, from := 0, ""
	for i := 0; ; i++ {
		f, more := frames.Next()
		if i == 1 && direct && !strings.HasSuffix(f.File, "_test.go") {
			return nil
		}
		if strings.HasSuffix(f.File, OverlayFile) {
			if depth++; depth > 1 {
				return nil
			}
		}
		if strings.HasSuffix(f.File, "_test.go") { // 가장 바깥의 시험 함수
			from = place(f.File, f.Function)
		}
		if !more {
			break
		}
	}
	if !testRe.MatchString(from) {
		// 하위 시험·고루틴은 새 스택이라 시험 함수가 없다 — 부모 고루틴의 스택에서 찾는다(samplegen 이 GODEBUG 로 켠다)
		if p := ancestorTest(); p != "" {
			from = p
		}
	}
	return &Call{fn: fn, from: from}
}

var (
	testRe  = regexp.MustCompile(`:(Test|Fuzz|Example)[^:]*$`)
	frameRe = regexp.MustCompile(`(?m)^(\S+)\(.*\n\t(\S+_test\.go):\d+`)
)

func place(file, function string) string {
	name := function[strings.LastIndexByte(function, '/')+1:]
	_, name, _ = strings.Cut(name, ".")
	name, _, _ = strings.Cut(name, ".")
	if rel, err := filepath.Rel(os.Getenv(EnvRoot), file); err == nil {
		file = rel
	}
	return filepath.ToSlash(file) + ":" + name
}

func ancestorTest() string {
	buf := make([]byte, 256<<10)
	for _, m := range frameRe.FindAllStringSubmatch(string(buf[:runtime.Stack(buf, false)]), -1) {
		if p := place(m[2], m[1]); testRe.MatchString(p) {
			return p
		}
	}
	return ""
}

// Arg 는 인자 하나를 부르기 전 값으로 적는다. p 는 인자의 주소다 — 콜백 칸은 받은 값·돌려준 값을 적는 함수로 바꿔 끼운다.
func (c *Call) Arg(p any) {
	v := reflect.ValueOf(p).Elem()
	if v.Kind() == reflect.Pointer && !v.IsNil() && v.Elem().Kind() == reflect.Struct && hasFunc(v.Elem()) {
		n := reflect.New(v.Type().Elem()) // 부른 쪽의 값을 건드리지 않는다
		n.Elem().Set(v.Elem())
		v.Set(n)
		c.wrap(n.Elem())
	} else if v.Kind() == reflect.Struct {
		c.wrap(v)
	}
	b, err := Encode(v.Interface())
	if err != nil {
		c.bad = err.Error()
	}
	c.args = append(c.args, b)
}

// New 는 시험 밖에서 부르는 함수 하나를 적는다(End 대신 Input 으로 받는다).
func New(fn, from string) *Call { return &Call{fn: fn, from: from} }

// Input 은 적은 인자와 콜백 기록이다. bad 는 적지 못한 까닭이다.
func (c *Call) Input() (args []json.RawMessage, calls map[string][]CallLog, bad string) {
	return c.args, c.calls, c.bad
}

// Raw 는 이미 적은 값을 인자로 넣는다. bad 는 적지 못한 까닭이다.
func (c *Call) Raw(b []byte, bad string) {
	if bad != "" {
		c.bad = bad
	}
	c.args = append(c.args, b)
}

// Path 는 문서 경로를 적는다 — 폴더는 자리표로 바꾸고 파일 이름만 남긴다.
func (c *Call) Path(p string) {
	if p != "" {
		p = DocDir + filepath.Base(p)
	}
	c.Arg(&p)
}

func hasFunc(v reflect.Value) bool {
	for i := range v.NumField() {
		if v.Type().Field(i).IsExported() && v.Field(i).Kind() == reflect.Func && !v.Field(i).IsNil() {
			return true
		}
	}
	return false
}

func (c *Call) wrap(v reflect.Value) {
	for i := range v.NumField() {
		f, name := v.Field(i), v.Type().Field(i).Name
		if f.Kind() != reflect.Func || !f.CanSet() || f.IsNil() {
			continue
		}
		orig := reflect.ValueOf(f.Interface())
		f.Set(reflect.MakeFunc(f.Type(), func(in []reflect.Value) []reflect.Value {
			var l CallLog
			for _, a := range in {
				l.In = append(l.In, c.value(a))
			}
			res := orig.Call(in)
			for _, r := range res {
				l.Out = append(l.Out, c.value(r))
			}
			c.log(name, l)
			return res
		}))
		wrapped.Store(f.UnsafePointer(), true)
	}
}

func (c *Call) value(v reflect.Value) json.RawMessage {
	b, err := encodeValue(v)
	if err != nil {
		c.mu.Lock()
		c.bad = "콜백 값: " + err.Error()
		c.mu.Unlock()
		return json.RawMessage("null")
	}
	return b
}

// log 는 같은 인자의 호출을 하나로 합친다. 같은 인자에 다른 값을 돌려준 콜백은 다시 틀 수 없다.
func (c *Call) log(name string, l CallLog) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.calls == nil {
		c.calls = map[string][]CallLog{}
	}
	for _, o := range c.calls[name] {
		if reflect.DeepEqual(o.In, l.In) {
			if !reflect.DeepEqual(o.Out, l.Out) {
				c.bad = "콜백이 같은 인자에 다른 값을 돌려줌"
			}
			return
		}
	}
	c.calls[name] = append(c.calls[name], l)
}

// End 는 결과의 지문과 함께 입력을 넣는다. 시험마다 열쇠가 작은 것 maxKeep 개만 남긴다 — 열쇠는 입력의 지문이라 도는 차례·병렬에
// 흔들리지 않고, 무작위 시험의 수십만 입력에서 한쪽으로 몰리지 않는다.
func (c *Call) End(results ...any) {
	size := Size(c.args, c.calls)
	if c.bad == "" && size > maxArgs() {
		c.bad = "입력이 큼"
	}
	if c.bad == "" && hasLocalPath(c.args) {
		c.bad = "이 기계의 경로가 든 입력"
	}
	key := Key(c.fn, c.args, c.calls)

	mu.Lock()
	defer mu.Unlock()
	id := [2]string{c.fn, c.from}
	b := buckets[id]
	if b == nil {
		b = &Bucket{Fn: c.fn, From: c.from, Drops: map[string]*Drop{}, seen: map[string]bool{}}
		buckets[id] = b
	}
	if b.seen[key] {
		return
	}
	b.seen[key] = true
	b.Total++
	hash := ""
	if c.bad == "" {
		if n := len(b.Lines); n >= maxKeep(c.from) && (n == 0 || b.Lines[n-1].Key < key) {
			return
		}
		var err error
		if hash, err = HashAll(results); err != nil {
			c.bad = "결과: " + err.Error()
		}
	}
	if c.bad != "" {
		d := b.Drops[c.bad]
		if d == nil {
			d = &Drop{}
			b.Drops[c.bad] = d
		}
		d.N++
		d.MaxBytes = max(d.MaxBytes, size)
		return
	}
	i := sort.Search(len(b.Lines), func(i int) bool { return b.Lines[i].Key > key })
	b.Lines = slices.Insert(b.Lines, i, &Line{Key: key, Args: c.args, Calls: c.calls, Hash: hash})
	b.Lines = b.Lines[:min(len(b.Lines), maxKeep(c.from))]
}

// localPaths 는 표본에 적지 않는 이 기계의 폴더들이다(임시 폴더·저장소·홈).
var localPaths = sync.OnceValue(func() [][]byte {
	home, _ := os.UserHomeDir()
	var out [][]byte
	for _, p := range []string{os.TempDir(), os.Getenv(EnvRoot), home} {
		if p = filepath.Clean(p); len(p) > 4 {
			out = append(out, []byte(p))
		}
	}
	return out
})

func hasLocalPath(args []json.RawMessage) bool {
	for _, a := range args {
		for _, p := range localPaths() {
			if bytes.Contains(a, p) {
				return true
			}
		}
	}
	return false
}

// HashAll 은 결과들의 지문이다.
func HashAll(results []any) (string, error) {
	var all []byte
	for _, r := range results {
		b, err := Encode(r)
		if err != nil {
			return "", err
		}
		all = append(append(all, b...), '\n')
	}
	return Hash(all), nil
}

// ---- 테마 묶음 — 값 대신 불러온 재료를 적는다

func themesSpec(ts any) ([]byte, bool) {
	themesMu.Lock()
	defer themesMu.Unlock()
	b, ok := themesOf[ts]
	return b, ok
}

// SetThemes 는 불러온 묶음(*page.Themes)의 재료를 기억한다. spec 이 비면(적을 수 없는 재료) 기억하지 않는다.
func SetThemes(ts any, spec []byte) {
	if len(spec) == 0 {
		return
	}
	themesMu.Lock()
	defer themesMu.Unlock()
	themesOf[ts] = spec
}

// ThemesSpec 은 {"builtin": "repo" 또는 파일들, "user": 파일들} 이다. "repo" 는 저장소의 내장 테마 그대로, "missing" 은 없는 폴더다.
func ThemesSpec(builtin fs.FS, userDir string) ([]byte, string) {
	b := []byte(`{"builtin":`)
	if maps.Equal(hashFiles(builtin), repoFiles()) {
		b = append(b, `"repo"`...)
	} else {
		files, bad := FilesSpec(builtin)
		if bad != "" {
			return nil, "내장 테마 자리의 파일: " + bad
		}
		b = append(b, files...)
	}
	if _, err := os.Stat(userDir); userDir != "" && os.IsNotExist(err) {
		b = append(b, `,"user":"missing"`...)
	} else if userDir != "" {
		files, bad := FilesSpec(os.DirFS(userDir))
		if bad != "" {
			return nil, "사용자 테마 폴더: " + bad
		}
		b = append(append(b, `,"user":`...), files...)
	}
	return append(b, '}'), ""
}

// FilesSpec 은 폴더의 파일들이다(경로 → 내용, 빈 폴더는 "이름/" → null). 보통 파일·폴더가 아닌 것이 있으면 까닭을 돌려준다.
func FilesSpec(fsys fs.FS) ([]byte, string) {
	files := map[string]any{}
	total := 0
	err := fs.WalkDir(fsys, ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return errBad("읽지 못함")
		}
		if d.IsDir() {
			if es, err := fs.ReadDir(fsys, p); err == nil && len(es) == 0 && p != "." {
				files[p+"/"] = nil
			}
			return nil
		}
		if !d.Type().IsRegular() {
			return errBad("보통 파일이 아닌 것이 있음")
		}
		b, err := fs.ReadFile(fsys, p)
		if err != nil {
			return errBad("읽지 못함")
		}
		if total += len(b); total > MaxArgs {
			return errBad("파일이 큼")
		}
		files[p] = string(b)
		return nil
	})
	if err != nil {
		return nil, err.Error()
	}
	b, err := Encode(files)
	if err != nil {
		return nil, err.Error()
	}
	return b, ""
}

var repoFiles = sync.OnceValue(func() map[string]string { return hashFiles(themes.FS) })

func hashFiles(fsys fs.FS) map[string]string {
	m := map[string]string{}
	err := fs.WalkDir(fsys, ".", func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		b, err := fs.ReadFile(fsys, p)
		m[p] = Hash(b)
		return err
	})
	if err != nil {
		return nil
	}
	return m
}
