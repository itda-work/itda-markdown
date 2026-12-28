package main

import (
	"math"
	"math/rand"
	"strconv"
)

const floatFn = "strconv.FormatFloat"

// floatPrecs 는 정한 자릿수로 적는 자리('f' 꼴)에서 견주는 자릿수다. mdoc 은 0~6 을 쓴다.
var floatPrecs = []int{0, 1, 2, 3, 4, 5, 6}

// float 의 답은 가장 짧은 'f'·'g' 꼴과, floatPrecs 의 자릿수마다의 'f' 꼴이다.
func (s *set) float(from string, f float64) {
	out := []any{strconv.FormatFloat(f, 'f', -1, 64), strconv.FormatFloat(f, 'g', -1, 64)}
	for _, p := range floatPrecs {
		out = append(out, strconv.FormatFloat(f, 'f', p, 64))
	}
	s.add(floatFn, from, []any{f}, out)
}

// tieFloats 는 가장 짧은 자릿수의 두 십진수 한가운데에 있는 수다. 되읽으면 둘 다 그 수라, 어느 쪽을 적는지가 구현마다 다르다.
// 첫 수가 리뷰에서 찾은 입력이다.
var tieFloats = []float64{
	159908602069901.625, 100000000000000.125, 100000000000000.375, 562949953421312.125, 1000000000000000.25, 1000000000000000.75, 2251799813685247.75,
	9007199254740993 * 2, 1<<60 + 256, 1 << 62, 5e-324, 1.5e-323, 0x1p-1022, 0x1p-1021, 0x1.fffffffffffffp-1022, 0x1p-24, 0x1p89, 0x1p122,
}

func addFloats(s *set) {
	for _, f := range tieFloats {
		s.float("float-tie", f)
		s.float("float-tie", -f)
	}
	for _, f := range []float64{0, math.Copysign(0, -1), 0.5, 1.5, 2.5, 0.25, 0.75, 0.125, 0.375, 0.05, 0.15, 0.35, 1.005, 2.675, 0.0000005, 0.0000015, 999.95, 999.5, 0.0001, 0.00001, 100000, 999999.5, 1e6, 1e15, 1e20, 1e21, 1e22, 1e23, 123456789012345680, math.MaxFloat64, math.Inf(1), math.Inf(-1), math.NaN()} {
		s.float("float", f)
	}
	for e := -1074; e < 1024; e += 7 { // 2의 거듭제곱은 아래쪽 이웃이 더 가깝다
		s.float("float-pow2", math.Ldexp(1, e))
	}
	rng := rand.New(rand.NewSource(121))
	for range 300 {
		s.float("float-random", randomFloat(rng))
	}
}

// randomFloat 는 비트를 아무렇게나 고른 수, 한가운데가 잦은 1e14~1e19 의 2진 분수, 사람이 적는 크기의 수를 섞는다.
func randomFloat(rng *rand.Rand) float64 {
	switch rng.Intn(8) {
	case 0, 1:
		for {
			if f := math.Float64frombits(rng.Uint64()); !math.IsNaN(f) && !math.IsInf(f, 0) {
				return f
			}
		}
	case 2, 3, 4:
		m := float64(1<<52 | rng.Int63n(1<<52))
		return math.Ldexp(m, rng.Intn(18)-6) // 7e13 ~ 2e19
	case 5:
		return math.Ldexp(1+float64(rng.Intn(3)-1)*0x1p-52, rng.Intn(2090)-1070)
	case 6:
		return float64(rng.Intn(1<<20)) / float64(int(1)<<rng.Intn(12))
	default:
		return math.Round(rng.Float64()*1e7) / math.Pow(10, float64(rng.Intn(7)))
	}
}
