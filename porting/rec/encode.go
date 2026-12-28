package rec

import (
	"encoding/base64"
	"fmt"
	"math"
	"reflect"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"unicode/utf8"
)

// 값 → JSON. 규칙은 porting/samples/README.md 「값 적는 법」 과 같다 — 고치면 함께 고친다.
// encoding/json 을 쓰지 않는 까닭: UTF-8 이 아닌 글자를 U+FFFD 로 바꾸고, nil 과 빈 목록·0 값 칸의 구분이 태그에 달려 있다.

// Placeholders 는 값에서 빼는 칸이다(타입 → 칸). 시계·프로세스마다 다른 값이거나 다른 표본에 이미 있는 값이다.
var Placeholders = map[string][]string{
	"page.View": {"Path", "Version", "ThemeRev", "Themes"},
}

// Rev 는 테마 파일 주소에 붙은 판(?v=<불러온 차례>)을 ?v=REV 로 바꾼다. 판은 프로세스가 묶음을 불러온 차례라 돌 때마다 다르다.
func Rev(s string, rev int64) string {
	old := fmt.Sprintf("?v=%d", rev)
	if !strings.Contains(s, old) {
		return s
	}
	return themeURLRe.ReplaceAllStringFunc(s, func(u string) string {
		if p, ok := strings.CutSuffix(u, old); ok {
			return p + "?v=REV"
		}
		return u
	})
}

var themeURLRe = regexp.MustCompile(`/_theme/[^\s"'()<>?]+\?v=\d+`)

// errBad 는 적을 수 없는 값이다.
type errBad string

func (e errBad) Error() string { return string(e) }

// Encode 는 값 하나를 JSON 으로 적는다. 적을 수 없는 값(이름 없는 함수 등)이면 오류다.
func Encode(v any) ([]byte, error) { return encodeValue(reflect.ValueOf(v)) }

func encodeValue(v reflect.Value) (out []byte, err error) {
	defer func() {
		if r := recover(); r != nil {
			b, ok := r.(errBad)
			if !ok {
				panic(r)
			}
			err = b
		}
	}()
	return encode(nil, v), nil
}

var errorType = reflect.TypeFor[error]()

func encode(b []byte, v reflect.Value) []byte {
	if !v.IsValid() {
		return append(b, "null"...)
	}
	if v.Type().Implements(errorType) && v.Kind() != reflect.Struct {
		if v.IsNil() {
			return append(b, "null"...)
		}
		return encodeError(b, v)
	}
	switch v.Kind() {
	case reflect.Interface:
		if v.IsNil() {
			return append(b, "null"...)
		}
		return encode(b, v.Elem())
	case reflect.Pointer:
		if v.IsNil() {
			return append(b, "null"...)
		}
		if v.Type().String() == "*page.Themes" {
			spec, ok := themesSpec(v.Interface())
			if !ok {
				panic(errBad("테마 묶음을 어떻게 불렀는지 모름"))
			}
			return append(b, spec...)
		}
		return encode(b, v.Elem())
	case reflect.Bool:
		return strconv.AppendBool(b, v.Bool())
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		return strconv.AppendInt(b, v.Int(), 10)
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64:
		return strconv.AppendUint(b, v.Uint(), 10)
	case reflect.Float32, reflect.Float64:
		f := v.Float()
		if math.IsNaN(f) || math.IsInf(f, 0) {
			return append(appendString(append(b, `{"$float":`...), fmt.Sprint(f)), '}')
		}
		return strconv.AppendFloat(b, f, 'g', -1, 64)
	case reflect.String:
		return AppendString(b, v.String())
	case reflect.Slice:
		if v.IsNil() {
			return append(b, "null"...)
		}
		if v.Type().Elem().Kind() == reflect.Uint8 {
			return AppendString(b, string(v.Bytes()))
		}
		return encodeList(b, v)
	case reflect.Array:
		return encodeList(b, v)
	case reflect.Map:
		return encodeMap(b, v)
	case reflect.Struct:
		return encodeStruct(b, v)
	}
	panic(errBad("적을 수 없는 값 " + v.Type().String()))
}

func encodeList(b []byte, v reflect.Value) []byte {
	b = append(b, '[')
	for i := range v.Len() {
		if i > 0 {
			b = append(b, ',')
		}
		b = encode(b, v.Index(i))
	}
	return append(b, ']')
}

func encodeMap(b []byte, v reflect.Value) []byte {
	if v.IsNil() {
		return append(b, "null"...)
	}
	if v.Type().Key().Kind() != reflect.String {
		panic(errBad("열쇠가 글자가 아닌 map " + v.Type().String()))
	}
	keys := v.MapKeys()
	sort.Slice(keys, func(i, j int) bool { return keys[i].String() < keys[j].String() })
	b = append(b, '{')
	for i, k := range keys {
		s := k.String()
		if !utf8.ValidString(s) || (s != "" && s[0] == '$') {
			panic(errBad("JSON 열쇠로 적을 수 없는 map 열쇠"))
		}
		if i > 0 {
			b = append(b, ',')
		}
		b = append(appendString(b, s), ':')
		b = encode(b, v.MapIndex(k))
	}
	return append(b, '}')
}

func encodeStruct(b []byte, v reflect.Value) []byte {
	t := v.Type()
	b = append(b, '{')
	first := true
field:
	for i := range t.NumField() {
		f := t.Field(i)
		if !f.IsExported() || v.Field(i).IsZero() && !hasNegZero(v.Field(i)) {
			continue
		}
		for _, skip := range Placeholders[t.String()] {
			if f.Name == skip {
				continue field
			}
		}
		if !first {
			b = append(b, ',')
		}
		first = false
		b = append(appendString(b, f.Name), ':')
		if f.Type.Kind() == reflect.Func {
			if _, ok := wrapped.Load(v.Field(i).UnsafePointer()); !ok {
				// Call.Arg 가 감싼 콜백만 받은 값·돌려준 값이 남는다
				panic(errBad("기록하지 않는 콜백 " + t.String() + "." + f.Name))
			}
			b = append(appendString(append(b, `{"$calls":`...), f.Name), '}')
			continue
		}
		b = encode(b, v.Field(i))
	}
	return append(b, '}')
}

// hasNegZero 는 IsZero 인 값에 음의 0 이 들었는지다 — reflect 는 음의 0 도 0 값으로 보지만 여기서는 다른 값이다.
func hasNegZero(v reflect.Value) bool {
	switch v.Kind() {
	case reflect.Float32, reflect.Float64:
		return math.Signbit(v.Float())
	case reflect.Array:
		for i := range v.Len() {
			if hasNegZero(v.Index(i)) {
				return true
			}
		}
	case reflect.Struct:
		for i := range v.NumField() {
			if v.Type().Field(i).IsExported() && hasNegZero(v.Field(i)) {
				return true
			}
		}
	}
	return false
}

// encodeError 는 오류를 {"$error": 문장, "type": Go 타입, "value": 칸} 으로 적는다. 표준 라이브러리의 오류는 문장만 적는다.
func encodeError(b []byte, v reflect.Value) []byte {
	e := v.Interface().(error)
	for v.Kind() == reflect.Interface {
		v = v.Elem()
	}
	b = AppendString(append(b, `{"$error":`...), e.Error())
	if v.Kind() == reflect.Pointer && v.Elem().Kind() == reflect.Struct && IsModuleType(v.Type().Elem()) {
		b = appendString(append(b, `,"type":`...), v.Type().Elem().String())
		b = encodeStruct(append(b, `,"value":`...), v.Elem())
	}
	return append(b, '}')
}

// AppendString 은 글자(바이트 열)를 적는다 — UTF-8 이면 JSON 문자열, 아니면 {"$base64": …}.
func AppendString(b []byte, s string) []byte {
	if !utf8.ValidString(s) {
		b = append(b, `{"$base64":"`...)
		b = base64.StdEncoding.AppendEncode(b, []byte(s))
		return append(b, `"}`...)
	}
	return appendString(b, s)
}

func appendString(b []byte, s string) []byte {
	b = append(b, '"')
	skip := 0
	for i := range len(s) {
		if skip > 0 {
			skip--
			continue
		}
		switch c := s[i]; {
		case c == '"' || c == '\\':
			b = append(b, '\\', c)
		case c == '\n':
			b = append(b, `\n`...)
		case c == '\t':
			b = append(b, `\t`...)
		case c == '\r':
			b = append(b, `\r`...)
		case c < 0x20 || c == 0x7f:
			b = fmt.Appendf(b, `\u%04x`, c)
		case c == 0xe2 && (strings.HasPrefix(s[i:], "\u2028") || strings.HasPrefix(s[i:], "\u2029")):
			// 줄 단위로 읽는 쪽이 줄 끝으로 볼 수 있는 글자다. encoding/json 도 이 꼴로 적는다
			b = fmt.Appendf(b, `\u20%02x`, s[i+2]-0x80)
			skip = 2
		default:
			b = append(b, c)
		}
	}
	return append(b, '"')
}
