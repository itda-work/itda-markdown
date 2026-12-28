//! 소수를 Go `strconv.FormatFloat(f, 꼴, -1, 64)` 와 같은 글로 적는다. 되읽으면 같은 수가 되는 가장 짧은 십진수다.
//!
//! 가장 짧은 십진수가 둘이고 수가 그 한가운데면 Go 는 끝자리가 짝수인 쪽을, Rust 의 `{}`·`{:e}` 는 큰 쪽을 고른다
//! (`159908602069901.625` → Go `…62`, Rust `…63`). 그래서 소수를 가장 짧은 꼴로 적는 자리는 모두 이 모듈을 쓴다. 자릿수를 정한 꼴(`{:.2}`)은
//! 한가운데를 Rust 도 짝수로 올려 Go 와 같다(`tests/samples.rs` 의 `floats` 가 견준다).

/// 'f' 꼴 — 지수 없이 적는다.
pub fn format_f(f: f64) -> String {
    match shortest(f) {
        Ok(d) => d.plain(),
        Err(s) => s.to_owned(),
    }
}

/// 'g' 꼴 — 지수가 -4 보다 작거나 6 이상이면 지수로 적는다.
pub fn format_g(f: f64) -> String {
    match shortest(f) {
        Ok(d) if (-4..6).contains(&d.exp) => d.plain(),
        Ok(d) => {
            let (first, rest) = d.digits.split_at(1);
            let dot = if rest.is_empty() { "" } else { "." };
            let sign = if d.exp < 0 { '-' } else { '+' };
            format!("{}{first}{dot}{rest}e{sign}{:02}", d.sign, d.exp.abs())
        }
        Err(s) => s.to_owned(),
    }
}

/// 십진수 `sign digits[0].digits[1..] × 10^exp`.
struct Decimal {
    sign: &'static str,
    digits: String,
    exp: i32,
}

/// 유한한 수의 가장 짧은 십진수. 아니면 Go 가 적는 글이다.
fn shortest(f: f64) -> Result<Decimal, &'static str> {
    if f.is_nan() {
        return Err("NaN");
    }
    if f.is_infinite() {
        return Err(if f > 0.0 { "+Inf" } else { "-Inf" });
    }
    let v = f.abs();
    let mut d = decimal(&format!("{v:e}"));
    // 15자리까지의 십진수는 서로 다른 수라, 한가운데는 가장 짧은 꼴이 15자리 이상일 때만 있다
    if d.digits.len() >= 15 {
        // 같은 자릿수로 정확히 반올림한 것(한가운데는 짝수로)이 되읽어 같은 수면 그것이 Go 의 답이다. 2의 거듭제곱은 아래쪽 이웃이 가까워
        // 되읽은 수가 다를 수 있고, 그때는 처음 것이 맞다
        let even = format!("{v:.*e}", d.digits.len() - 1);
        if even.parse() == Ok(v) {
            d = decimal(&even);
        }
    }
    d.sign = if f.is_sign_negative() { "-" } else { "" };
    Ok(d)
}

/// `{:e}` 꼴의 글을 가른다.
fn decimal(s: &str) -> Decimal {
    let (m, exp) = s.split_once('e').unwrap_or((s, "0"));
    Decimal { sign: "", digits: m.replace('.', ""), exp: exp.parse().unwrap_or(0) }
}

impl Decimal {
    fn plain(&self) -> String {
        let (sign, d) = (self.sign, &self.digits);
        let Ok(point) = usize::try_from(self.exp + 1) else {
            return format!("{sign}0.{}{d}", "0".repeat(self.exp.unsigned_abs() as usize - 1));
        };
        match d.split_at_checked(point) {
            Some(("", frac)) => format!("{sign}0.{frac}"),
            Some((int, "")) => format!("{sign}{int}"),
            Some((int, frac)) => format!("{sign}{int}.{frac}"),
            None => format!("{sign}{d}{}", "0".repeat(point - d.len())),
        }
    }
}
