package rec

import (
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"reflect"
	"strconv"
	"strings"
)

// 적은 값 → Go 값(표본을 다시 틀 때 쓴다). v 는 json.Decoder.UseNumber 로 읽은 값이다.

// CallLog 는 콜백 하나가 받은 값과 돌려준 값이다.
type CallLog struct {
	In  []json.RawMessage `json:"in"`
	Out []json.RawMessage `json:"out"`
}

// Decoder 는 표본 하나의 값을 되돌린다.
type Decoder struct {
	Calls  map[string][]CallLog
	Errors map[string]reflect.Type // 오류의 Go 타입 이름 → 타입(콜백이 돌려준 오류)
	// Themes 는 테마 묶음 자리(*page.Themes)를 만든다.
	Themes func(spec any) (any, error)
	// Unknown 은 표본에 없는 값으로 콜백을 부른 자리다.
	Unknown []string
}

// ParseJSON 은 수를 글자 그대로 두고 읽는다.
func ParseJSON(b []byte) (any, error) {
	d := json.NewDecoder(strings.NewReader(string(b)))
	d.UseNumber()
	var v any
	err := d.Decode(&v)
	return v, err
}

// Bytes 는 적은 글자(문자열, {"$base64": …}, {"$repeat": [[글자, 횟수], …]})다.
func Bytes(v any) (string, error) {
	switch v := v.(type) {
	case string:
		return v, nil
	case map[string]any:
		if l, ok := v["$repeat"].([]any); ok {
			var b strings.Builder
			for _, p := range l {
				p, ok := p.([]any)
				if !ok || len(p) != 2 {
					return "", errors.New("$repeat 의 조각이 [글자, 횟수] 가 아님")
				}
				s, err := Bytes(p[0])
				if err != nil {
					return "", err
				}
				n, err := strconv.Atoi(fmt.Sprint(p[1]))
				if err != nil || n < 0 {
					return "", fmt.Errorf("$repeat 의 횟수 %v", p[1])
				}
				b.WriteString(strings.Repeat(s, n))
			}
			return b.String(), nil
		}
		if s, ok := v["$base64"].(string); ok {
			b, err := base64.StdEncoding.DecodeString(s)
			return string(b), err
		}
	}
	return "", fmt.Errorf("글자가 아님: %T", v)
}

// Decode 는 v 를 dst(주소를 얻을 수 있는 값)에 넣는다.
func (d *Decoder) Decode(v any, dst reflect.Value) error {
	t := dst.Type()
	if v == nil {
		dst.SetZero()
		return nil
	}
	if t == errorType {
		return d.decodeError(v, dst)
	}
	switch t.Kind() {
	case reflect.Pointer:
		if t.String() == "*page.Themes" {
			ts, err := d.Themes(v)
			if err != nil {
				return err
			}
			dst.Set(reflect.ValueOf(ts))
			return nil
		}
		dst.Set(reflect.New(t.Elem()))
		return d.Decode(v, dst.Elem())
	case reflect.String:
		s, err := Bytes(v)
		dst.SetString(s)
		return err
	case reflect.Bool:
		b, ok := v.(bool)
		if !ok {
			return fmt.Errorf("참·거짓이 아님: %v", v)
		}
		dst.SetBool(b)
		return nil
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		n, err := strconv.ParseInt(fmt.Sprint(v), 10, 64)
		dst.SetInt(n)
		return err
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64:
		n, err := strconv.ParseUint(fmt.Sprint(v), 10, 64)
		dst.SetUint(n)
		return err
	case reflect.Float32, reflect.Float64:
		s := fmt.Sprint(v)
		if m, ok := v.(map[string]any); ok {
			s = fmt.Sprint(m["$float"])
		}
		f, err := strconv.ParseFloat(s, 64)
		dst.SetFloat(f)
		return err
	case reflect.Slice:
		if t.Elem().Kind() == reflect.Uint8 {
			s, err := Bytes(v)
			dst.SetBytes([]byte(s))
			return err
		}
		l, ok := v.([]any)
		if !ok {
			return fmt.Errorf("목록이 아님: %T", v)
		}
		dst.Set(reflect.MakeSlice(t, len(l), len(l)))
		return d.decodeList(l, dst)
	case reflect.Array:
		l, ok := v.([]any)
		if !ok || len(l) != t.Len() {
			return fmt.Errorf("%d칸 목록이 아님", t.Len())
		}
		return d.decodeList(l, dst)
	case reflect.Map:
		m, ok := v.(map[string]any)
		if !ok {
			return fmt.Errorf("map 이 아님: %T", v)
		}
		dst.Set(reflect.MakeMap(t))
		for k, e := range m {
			ev := reflect.New(t.Elem()).Elem()
			if err := d.Decode(e, ev); err != nil {
				return err
			}
			dst.SetMapIndex(reflect.ValueOf(k).Convert(t.Key()), ev)
		}
		return nil
	case reflect.Struct:
		m, ok := v.(map[string]any)
		if !ok {
			return fmt.Errorf("칸 묶음이 아님: %T", v)
		}
		for k, e := range m {
			f := dst.FieldByName(k)
			if !f.IsValid() {
				return fmt.Errorf("%s 에 없는 칸 %s", t, k)
			}
			if err := d.Decode(e, f); err != nil {
				return fmt.Errorf("%s: %w", k, err)
			}
		}
		return nil
	case reflect.Func:
		m, _ := v.(map[string]any)
		name, ok := m["$calls"].(string)
		if !ok {
			return errors.New("콜백 자리에 $calls 가 없음")
		}
		dst.Set(d.callback(name, t))
		return nil
	}
	return fmt.Errorf("되돌릴 수 없는 타입 %s", t)
}

func (d *Decoder) decodeList(l []any, dst reflect.Value) error {
	for i, e := range l {
		if err := d.Decode(e, dst.Index(i)); err != nil {
			return fmt.Errorf("[%d]: %w", i, err)
		}
	}
	return nil
}

func (d *Decoder) decodeError(v any, dst reflect.Value) error {
	m, ok := v.(map[string]any)
	if !ok {
		return fmt.Errorf("오류가 아님: %T", v)
	}
	if name, ok := m["type"].(string); ok {
		t, ok := d.Errors[name]
		if !ok {
			return fmt.Errorf("모르는 오류 타입 %s", name)
		}
		p := reflect.New(t)
		if err := d.Decode(m["value"], p.Elem()); err != nil {
			return err
		}
		dst.Set(p)
		return nil
	}
	s, err := Bytes(m["$error"])
	dst.Set(reflect.ValueOf(errors.New(s)))
	return err
}

// callback 은 적어 둔 대로 답하는 함수다. 받은 값을 같은 규칙으로 적어 견준다.
func (d *Decoder) callback(name string, t reflect.Type) reflect.Value {
	return reflect.MakeFunc(t, func(in []reflect.Value) []reflect.Value {
		out := make([]reflect.Value, t.NumOut())
		for i := range out {
			out[i] = reflect.New(t.Out(i)).Elem()
		}
		key := ""
		for _, v := range in {
			key += string(encode(nil, v)) + "\n"
		}
		for _, c := range d.Calls[name] {
			k := ""
			for _, r := range c.In {
				k += string(r) + "\n"
			}
			if k != key {
				continue
			}
			for i, r := range c.Out {
				v, err := ParseJSON(r)
				if err == nil {
					err = d.Decode(v, out[i])
				}
				if err != nil {
					d.Unknown = append(d.Unknown, name+": "+err.Error())
				}
			}
			return out
		}
		d.Unknown = append(d.Unknown, name+"("+strings.TrimSpace(key)+")")
		return out
	})
}
