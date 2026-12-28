//! Go `math.Max`·`math.Min` 과 같은 최대·최소 — Rust 의 `f64::max` 는 NaN 을 버리고 ±0 의 차례를 정하지 않는다.

pub(crate) fn max(a: f64, b: f64) -> f64 {
    if a.is_infinite() && a > 0.0 || b.is_infinite() && b > 0.0 {
        f64::INFINITY
    } else if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b || a == b && b.is_sign_negative() {
        a
    } else {
        b
    }
}

pub(crate) fn min(a: f64, b: f64) -> f64 {
    -max(-a, -b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_go() {
        for (a, b, hi, lo) in [
            (1.0, 2.0, 2.0, 1.0),
            (0.0, -0.0, 0.0, -0.0),
            (-0.0, 0.0, 0.0, -0.0),
            (-0.0, -0.0, -0.0, -0.0),
            (f64::INFINITY, f64::NAN, f64::INFINITY, f64::NAN),
            (f64::NAN, f64::NEG_INFINITY, f64::NAN, f64::NEG_INFINITY),
        ] {
            for (got, want) in [(max(a, b), hi), (min(a, b), lo)] {
                assert!(got.to_bits() == want.to_bits() || got.is_nan() && want.is_nan(), "{a} {b}: {got} {want}");
            }
        }
    }
}
