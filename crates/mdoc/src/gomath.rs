//! Go `math` 와 비트까지 같은 셈. 운영 체제의 `log10`·`pow`·`sin` 은 마지막 자리가 달라, 눈금 간격(`floor(log10(x))`)과
//! 반올림한 좌표가 갈릴 수 있다. Go 1.27.4 의 `log.go`·`log10.go`·`pow.go`·`sin.go`·`frexp.go`·`ldexp.go`·`dim.go` 에서 옮겼다.
//!
//! Go 에서 옮긴 부분(BSD-3-Clause, `licenses/go/LICENSE`): Copyright 2009 The Go Authors(`log.go`·`log10.go`·`pow.go`·`frexp.go`·`ldexp.go`),
//! Copyright 2010 The Go Authors(`dim.go`), Copyright 2011 The Go Authors(`sin.go`).
//! `log` 는 FreeBSD msun 의 `e_log.c` 가 뿌리다:
//!
//! > Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//! > Developed at SunPro, a Sun Microsystems, Inc. business.
//! > Permission to use, copy, modify, and distribute this software is freely granted, provided that this notice is preserved.
//!
//! `sin`·`cos` 는 Cephes Math Library Release 2.8(Copyright 1984, 1987, 1989, 1992, 2000 by Stephen L. Moshier)이 뿌리다.

use std::f64::consts::{FRAC_1_SQRT_2, LOG10_E, PI};

const SHIFT: u32 = 52;
const MASK: u64 = 0x7FF;
const BIAS: i32 = 1023;

/// Rust 의 `f64::max` 는 NaN 을 버리고 ±0 의 차례를 정하지 않는다.
pub fn max(a: f64, b: f64) -> f64 {
    if a == f64::INFINITY || b == f64::INFINITY {
        f64::INFINITY
    } else if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b || a == b && b.is_sign_negative() {
        a
    } else {
        b
    }
}

pub fn min(a: f64, b: f64) -> f64 {
    -max(-a, -b)
}

/// 비정규수를 정규수로 올리고, 올린 만큼의 지수를 돌려준다.
fn normalize(x: f64) -> (f64, i32) {
    if x.abs() < f64::MIN_POSITIVE { (x * (1u64 << 52) as f64, -52) } else { (x, 0) }
}

fn frexp(f: f64) -> (f64, i32) {
    if f == 0.0 || !f.is_finite() {
        return (f, 0);
    }
    let (f, exp) = normalize(f);
    let x = f.to_bits();
    let exp = exp + ((x >> SHIFT) & MASK) as i32 - BIAS + 1;
    (f64::from_bits(x & !(MASK << SHIFT) | ((BIAS - 1) as u64) << SHIFT), exp)
}

fn ldexp(frac: f64, exp: i32) -> f64 {
    if frac == 0.0 || !frac.is_finite() {
        return frac;
    }
    let (frac, e) = normalize(frac);
    let x = frac.to_bits();
    let mut exp = exp + e + ((x >> SHIFT) & MASK) as i32 - BIAS;
    if exp < -1075 {
        return 0f64.copysign(frac);
    }
    if exp > 1023 {
        return f64::INFINITY.copysign(frac);
    }
    let mut m = 1.0;
    if exp < -1022 {
        exp += 53;
        m = 1.0 / (1u64 << 53) as f64;
    }
    m * f64::from_bits(x & !(MASK << SHIFT) | ((exp + BIAS) as u64) << SHIFT)
}

fn log(x: f64) -> f64 {
    const LN2_HI: f64 = f64::from_bits(0x3FE6_2E42_FEE0_0000);
    const LN2_LO: f64 = f64::from_bits(0x3DEA_39EF_3579_3C76);
    const L1: f64 = f64::from_bits(0x3FE5_5555_5555_5593);
    const L2: f64 = f64::from_bits(0x3FD9_9999_9997_FA04);
    const L3: f64 = f64::from_bits(0x3FD2_4924_9422_9359);
    const L4: f64 = f64::from_bits(0x3FCC_71C5_1D8E_78AF);
    const L5: f64 = f64::from_bits(0x3FC7_4664_96CB_03DE);
    const L6: f64 = f64::from_bits(0x3FC3_9A09_D078_C69F);
    const L7: f64 = f64::from_bits(0x3FC2_F112_DF3E_5244);
    if x.is_nan() || x == f64::INFINITY {
        return x;
    }
    if x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    let (mut f1, mut ki) = frexp(x);
    if f1 < FRAC_1_SQRT_2 {
        f1 *= 2.0;
        ki -= 1;
    }
    let f = f1 - 1.0;
    let k = f64::from(ki);
    let s = f / (2.0 + f);
    let s2 = s * s;
    let s4 = s2 * s2;
    let t1 = s2 * (L1 + s4 * (L3 + s4 * (L5 + s4 * L7)));
    let t2 = s4 * (L2 + s4 * (L4 + s4 * L6));
    let r = t1 + t2;
    let hfsq = 0.5 * f * f;
    k * LN2_HI - ((hfsq - (s * (hfsq + r) + k * LN2_LO)) - f)
}

pub fn log10(x: f64) -> f64 {
    log(x) * LOG10_E
}

/// `math.Pow(10, y)`. `y` 는 정수이거나 유한하지 않은 수다(다른 값은 부르는 자리가 없다).
pub fn pow10(y: f64) -> f64 {
    if y == 0.0 {
        return 1.0;
    }
    if y == 1.0 {
        return 10.0;
    }
    if y.is_nan() {
        return f64::NAN;
    }
    if y.is_infinite() {
        return if y > 0.0 { f64::INFINITY } else { 0.0 };
    }
    debug_assert!(y.fract() == 0.0 && y.abs() < 1e9, "{y}");
    let mut a1 = 1.0;
    let mut ae = 0;
    let (mut x1, mut xe) = frexp(10.0);
    let mut i = y.abs() as i64;
    while i != 0 {
        if !(-(1 << 12)..=1 << 12).contains(&xe) {
            ae += xe;
            break;
        }
        if i & 1 == 1 {
            a1 *= x1;
            ae += xe;
        }
        x1 *= x1;
        xe <<= 1;
        if x1 < 0.5 {
            x1 += x1;
            xe -= 1;
        }
        i >>= 1;
    }
    if y < 0.0 {
        a1 = 1.0 / a1;
        ae = -ae;
    }
    ldexp(a1, ae)
}

/// x 를 π/4 로 나눈 팔분면과 나머지. 각도는 한 바퀴 안팎이라 큰 수의 갈래(Go `trigReduce`, 2²⁹ 이상)는 옮기지 않았다.
fn octant(x: f64) -> (u64, f64) {
    const PI4A: f64 = f64::from_bits(0x3FE9_21FB_4000_0000);
    const PI4B: f64 = f64::from_bits(0x3E64_442D_0000_0000);
    const PI4C: f64 = f64::from_bits(0x3CE8_4698_98CC_5170);
    debug_assert!(x < (1u64 << 29) as f64, "{x}");
    let mut j = (x * (4.0 / PI)) as u64;
    let mut y = j as f64;
    if j & 1 == 1 {
        j += 1;
        y += 1.0;
    }
    (j & 7, ((x - y * PI4A) - y * PI4B) - y * PI4C)
}

fn sin_poly(z: f64) -> f64 {
    const S: [f64; 6] = [
        f64::from_bits(0x3DE5_D8FD_1FD1_9CCD),
        f64::from_bits(0xBE5A_E5E5_A929_1F5D),
        f64::from_bits(0x3EC7_1DE3_567D_48A1),
        f64::from_bits(0xBF2A_01A0_19BF_DF03),
        f64::from_bits(0x3F81_1111_1110_F7D0),
        f64::from_bits(0xBFC5_5555_5555_5548),
    ];
    let zz = z * z;
    z + z * zz * (((((S[0] * zz + S[1]) * zz + S[2]) * zz + S[3]) * zz + S[4]) * zz + S[5])
}

fn cos_poly(z: f64) -> f64 {
    const C: [f64; 6] = [
        f64::from_bits(0xBDA8_FA49_A086_1A9B),
        f64::from_bits(0x3E21_EE9D_7B4E_3F05),
        f64::from_bits(0xBE92_7E4F_7EAC_4BC6),
        f64::from_bits(0x3EFA_01A0_19C8_44F5),
        f64::from_bits(0xBF56_C16C_16C1_4F91),
        f64::from_bits(0x3FA5_5555_5555_554B),
    ];
    let zz = z * z;
    1.0 - 0.5 * zz + zz * zz * (((((C[0] * zz + C[1]) * zz + C[2]) * zz + C[3]) * zz + C[4]) * zz + C[5])
}

pub fn cos(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let (mut j, z) = octant(x.abs());
    let mut neg = false;
    if j > 3 {
        j -= 4;
        neg = !neg;
    }
    if j > 1 {
        neg = !neg;
    }
    let y = if j == 1 || j == 2 { sin_poly(z) } else { cos_poly(z) };
    if neg { -y } else { y }
}

pub fn sin(x: f64) -> f64 {
    if x == 0.0 || x.is_nan() {
        return x;
    }
    if x.is_infinite() {
        return f64::NAN;
    }
    let mut neg = x < 0.0;
    let (mut j, z) = octant(x.abs());
    if j > 3 {
        neg = !neg;
        j -= 4;
    }
    let y = if j == 1 || j == 2 { cos_poly(z) } else { sin_poly(z) };
    if neg { -y } else { y }
}
