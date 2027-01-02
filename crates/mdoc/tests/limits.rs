//! 상한과 선형 시간의 시험이다 — 입력이 커서 표본(`porting/samples`)에 넣지 않은 Go 시험을 옮겼다.
//!
//! 시간 판정은 Go 의 `internal/timingtest` 를 따른다: 크기를 두 배씩 키워 비용이 세 배를 넘지 않는지 본다(이차면 네 배다). 실패로 보이면 모든
//! 크기를 다시 재어 가장 작은 값으로 다시 판정한다. Go 는 CPU 시간을 재지만 여기서는 벽시계라 이 파일의 시험은 하나씩 돈다. 최적화하지 않은
//! 빌드에서는 크기를 1/8 로 줄이고 절대 상한은 보지 않는다.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use mdoc::*;

const DEBUG: bool = cfg!(debug_assertions);

fn alone() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

struct Out {
    html: String,
    warnings: Vec<(usize, &'static str, String)>,
    speaker: Vec<(usize, String)>,
    tokens: usize,
}

impl Out {
    fn count(&self, s: &str) -> usize {
        self.html.matches(s).count()
    }

    fn codes(&self) -> Vec<&str> {
        self.warnings.iter().map(|w| w.1).collect()
    }

    fn is_raw(&self) -> bool {
        self.html.starts_with("<pre class=\"raw-source\"")
    }
}

fn render_with(src: &str, opts: &Options) -> Out {
    let text = |b: &[u8]| String::from_utf8(b.to_vec()).unwrap();
    let r = render(src.as_bytes(), opts).unwrap();
    Out {
        html: text(&r.html),
        warnings: r.warnings.iter().map(|w| (w.line, w.code, text(&w.message))).collect(),
        speaker: r.speaker.iter().flatten().map(|s| (s.line, text(&s.html))).collect(),
        tokens: r.editor_tokens.len(),
    }
}

fn html(src: &str) -> Out {
    render_with(src, &Options::default())
}

fn speaker_on() -> Options {
    Options { speaker: true, ..Options::default() }
}

/// 두 배 판정이다. 크기 셋 이하는 쌍마다, 넷 이상은 수열 전체와 연속한 두 쌍을 본다(timingtest `judge`).
fn grows_too_fast(ds: &[f64], slack: f64) -> bool {
    let over: Vec<bool> = ds.windows(2).map(|w| w[1] > 3.0 * w[0] + slack).collect();
    if ds.len() <= 3 {
        return over.contains(&true);
    }
    let k = over.len();
    ds[k] > 3_f64.powi(k as i32) * ds[0] + k as f64 * slack || over.windows(2).any(|w| w[0] && w[1])
}

fn doubling(name: &str, sizes: &[usize], opts: &Options, limit: Duration, make: impl Fn(usize) -> String) {
    doubling_of(name, sizes, limit, make, |src| drop(render(src, opts).unwrap()));
}

fn doubling_of(name: &str, sizes: &[usize], limit: Duration, make: impl Fn(usize) -> String, run: impl Fn(&[u8])) {
    let srcs: Vec<String> = sizes.iter().map(|&n| make(n)).collect();
    let mut ds = vec![f64::INFINITY; sizes.len()];
    for _ in 0..6 {
        for (d, src) in ds.iter_mut().zip(&srcs) {
            let t = Instant::now();
            run(src.as_bytes());
            *d = d.min(t.elapsed().as_secs_f64());
        }
        if !grows_too_fast(&ds, 0.005) && (DEBUG || ds.iter().all(|&d| d <= limit.as_secs_f64())) {
            return;
        }
    }
    panic!("{name:?}: 크기 {sizes:?} 비용 {ds:?}초, 상한 {limit:?}");
}

fn sizes() -> [usize; 4] {
    [64_000, 128_000, 256_000, 512_000].map(|n| if DEBUG { n / 8 } else { n })
}

fn linear(name: &str, limit_ms: u64, make: impl Fn(usize) -> String) {
    doubling(name, &sizes(), &Options::default(), Duration::from_millis(limit_ms), make);
}

fn linear_units(limit_ms: u64, units: &[&str]) {
    for unit in units {
        linear(unit, limit_ms, |n| unit.repeat(n / unit.len() + 1));
    }
}

/// 판정이 이차를 잡고 선형과 한 구간의 계단은 통과시킨다.
#[test]
fn judge() {
    assert!(!grows_too_fast(&[1.0, 2.0, 4.0, 8.0], 0.0));
    assert!(!grows_too_fast(&[1.0, 2.0, 10.0, 20.0], 0.0));
    assert!(grows_too_fast(&[1.0, 4.0, 16.0, 64.0], 0.0));
    assert!(grows_too_fast(&[1.0, 1.0, 4.0, 16.0], 0.0));
    assert!(grows_too_fast(&[1.0, 2.0, 8.0], 0.0));
    // Go `timingtest` 의 사례(ms, 여유 5ms·10ms). 넷 가운데 마지막 쌍만 튀는 꼴은 계단과 가르지 못해 통과한다
    for ds in [
        &[6.0, 12.0, 60.0, 120.0][..],
        &[10.0, 20.0, 40.0, 80.0],
        &[4.814, 11.567, 25.675, 42.951], // 실측
        &[1.439, 3.846, 17.661, 21.499],  // 실측
        &[10.0, 20.0, 40.0],
        &[500.0],
        &[14.0, 26.0, 74.0, 266.0],
    ] {
        assert!(!grows_too_fast(ds, 5.0), "{ds:?}");
    }
    for (ds, slack) in [
        (&[4.0, 16.0, 64.0, 256.0][..], 5.0),
        (&[10.0, 10.0, 40.0, 160.0], 5.0),
        (&[20.0, 20.0, 80.0], 10.0),
        (&[18.0, 42.0, 138.0], 10.0),
    ] {
        assert!(grows_too_fast(ds, slack), "{ds:?}");
    }
}

#[test]
fn delimiter_limit() {
    let _one = alone();
    linear_units(600, &["_a*", "*a_", "~# *", "#_1*", "*a", "_a", "~a*"]);
    // 상한까지는 그대로 강조, 넘는 것은 글자 + 경고 한 번
    let r = html(&"*a* ".repeat(1000));
    assert_eq!(r.count("<em>a</em>"), 500);
    assert!(r.html.contains("*a* *a*"));
    assert_eq!(r.codes(), [WARN_TOO_COMPLEX]);
    // 문단마다 센다
    assert!(html(&("*a* ".repeat(1000) + "\n\n*b*")).html.contains("<em>b</em>"));
    assert!(html(&"**굵게** 와 *기울임* 과 ~~취소~~ ".repeat(100)).warnings.is_empty());
}

#[test]
fn quote_depth_limit() {
    let _one = alone();
    linear_units(300, &[">", "> ", ">>x\n", "1. ", "- ", "* ", "+ ", ":::a\n", "> - ", "- > ", "[^a]: ", "> :::a\n"]);
    let r = html(&(">".repeat(MAX_NESTING_DEPTH + 10) + " 끝"));
    assert!(r.is_raw() && !r.html.contains("<blockquote"));
    assert!(r.html.contains(&("&gt;".repeat(MAX_NESTING_DEPTH + 10) + " 끝</span>")));
    assert_eq!((r.codes(), r.warnings[0].0), (vec![WARN_TOO_COMPLEX], 1));
}

#[test]
fn heading_ids_linear() {
    let _one = alone();
    linear_units(600, &["# 제목\n"]);
}

/// 서로 다른 src 경로가 많아도 겹침 검사가 제곱이 되지 않는다. 이차면 경로가 많을 때만 드러나 크기를 크게 잡는다.
#[test]
fn code_src_paths_linear() {
    let _one = alone();
    let make = |n: usize| (0..n / 24).map(|i| format!("```src=d/f{i}.py\n```\n")).collect::<String>();
    let sizes = [1, 2, 4, 8].map(|k| k * if DEBUG { 128_000 } else { 256_000 });
    doubling_of("src 경로", &sizes, Duration::from_millis(1000), make, |src| {
        assert_eq!(code_src_paths(src).len(), src.iter().filter(|&&b| b == b'=').count());
    });
}

/// 불러오는 파일은 256KB 까지다. 넘으면 오류 칸과 경고 하나다(Go 의 `TestCodeSrcRejects` 가운데 표본에 없는 큰 파일).
#[test]
fn include_bytes_limit() {
    let _one = alone();
    let include = |n: usize| {
        let read: ReadInclude = std::rc::Rc::new(move |_| Ok(vec![b'a'; n]));
        render_with("앞\n\n```sh src=\"big.txt\"\n```\n", &Options { read_include: Some(read), ..Options::default() })
    };
    assert!(include(MAX_INCLUDE_BYTES).warnings.is_empty());
    let r = include(MAX_INCLUDE_BYTES + 1);
    assert_eq!((r.codes(), r.warnings[0].0), (vec![WARN_CODE_SRC_TOO_LARGE], 3));
    assert!(r.warnings[0].2.contains("256KB"), "{}", r.warnings[0].2);
    assert!(r.html.contains(r#"<div class="code-src-error" data-line="3""#) && !r.html.contains("<pre"));
    assert!(r.html.contains(&format!(r#"data-code="{WARN_CODE_SRC_TOO_LARGE}""#)), "{}", r.html);
    assert!(code_src_error_code(WARN_CODE_SRC_TOO_LARGE));
}

/// 색칠은 블록 64KB·1000줄, 문서 256KB 까지다. 넘는 블록은 색 없이 그린다(Go 의 `TestHighlightFallbackAndLimits`).
#[test]
fn highlight_limits() {
    let _one = alone();
    let colored = |code: &str, times: usize| {
        let r = html(&format!("```go\n{code}```\n\n").repeat(times));
        assert_eq!(r.count("<code class=\"language-go\">"), times, "색이 없어도 블록은 모두 그린다");
        r.count("<code class=\"language-go\"><span")
    };
    let long = "x".repeat((64 << 10) - 1);
    assert_eq!(colored(&format!("{long}\n"), 1), 1);
    assert_eq!(colored(&format!("{long}x\n"), 1), 0);
    assert_eq!(colored(&"x\n".repeat(1000), 1), 1);
    assert_eq!(colored(&"x\n".repeat(1001), 1), 0);
    assert_eq!(colored(&format!("{long}\n"), 5), 4);
}

/// 판서는 64KB 까지 받는다(Go 의 `TestWbFormatLimits`).
#[test]
fn wb_bytes_limit() {
    let _one = alone();
    let run = |n: usize| wb_format("code", b"go", "x".repeat(n).as_bytes());
    assert!(run(WB_FORMAT_MAX_BYTES).is_ok());
    assert!(matches!(run(WB_FORMAT_MAX_BYTES + 1), Err(WbFormatError::TooLarge)));
}

/// 판서의 모르는 언어 펜스는 등록부를 훑지 않는다 — 펜스 수천 개를 넣어도 아는 언어만큼 걸린다.
#[test]
fn wb_unknown_languages() {
    let _one = alone();
    let time = |lang: &str| {
        let src = format!("```{lang}\nx\n```\n").repeat(if DEBUG { 500 } else { 3000 });
        let once = || {
            let t = Instant::now();
            wb_format("md", b"", src.as_bytes()).unwrap();
            t.elapsed().as_secs_f64()
        };
        (0..6).map(|_| once()).fold(f64::INFINITY, f64::min)
    };
    let (known, unknown) = (time("json"), time("mermaid"));
    assert!(unknown < 3.0 * known + 0.005, "아는 언어 {known}초, 모르는 언어 {unknown}초");
}

#[test]
fn link_closer_limit() {
    let _one = alone();
    linear_units(1000, &["[a](", "[a]", "![a](", "[", "]("]);
    let r = html(&"[x](#u) ".repeat(250));
    assert_eq!(r.count(r##"<a href="#u">x</a>"##), 200);
    assert!(r.html.contains("[x](#u) [x](#u)"));
    assert_eq!(r.codes(), [WARN_TOO_COMPLEX]);
    assert!(html(&"[링크](https://a.example) 와 ![그림](a.png) ".repeat(40)).warnings.is_empty());
}

#[test]
fn delimiter_runs_linear() {
    let _one = alone();
    for (c, limit) in [("~", 300), ("=", 600)] {
        linear("긴 묶음 하나", limit, |n| format!("a {} b", c.repeat(n)));
        linear("글자 사이 긴 묶음", limit, |n| format!("가{}나", c.repeat(n)));
        linear("* 과 긴 묶음", limit, |n| c.repeat(n / 2) + &"*".repeat(n / 2));
    }
    // 줄 머리의 ~~~ 는 펜스라 앞에 글자를 둔다 — 펜스의 여는 줄은 fence_info_linear 가 잰다
    for unit in ["~~~a", "~~~~ "] {
        linear(unit, 600, |n| format!("a {}", unit.repeat(n / unit.len() + 1)));
    }
    linear_units(600, &["==a", "==a ", "===a", "_a=="]);
}

/// 펜스의 여는 줄이 아주 길어도 읽는 시간은 선형이다(itda-markdown#211, Go 시험 `TestFenceInfoLinear`).
#[test]
fn fence_info_linear() {
    let _one = alone();
    for unit in ["~~~~ ", "~~~a", "mark=a ", "dim=1 ", "title=\"a\" ", "{1} "] {
        let make = |n: usize| format!("~~~ {}", unit.repeat(n / unit.len() + 1));
        let got = html(&make(40)).html;
        assert!(got.starts_with("<pre "), "{unit}: 코드 블록이 아님: {got}");
        linear(&format!("여는 줄 {unit}"), 1000, make);
    }
}

#[test]
fn linkify_linear() {
    let _one = alone();
    let units =
        ["a_b", "a*b", "a~b", "a(b", "a_b.", "$a+b", "a_b@", "www.1_", "www.1*", "www.a_", "http://1_", "http://a.b_", "ftp:1~"];
    linear_units(500, &units);
}

#[test]
fn math_scan() {
    let _one = alone();
    for unit in ["$\\text{", "$\\text{$ ", "$$\\text{a $$ ", "$a $ ", "$30 와 "] {
        let r = html(&unit.repeat(112_000 / unit.len()));
        assert!(r.warnings.len() <= 1, "{unit:?}: 경고 {}개", r.warnings.len());
        assert!(r.html.contains(&unit.repeat(10)), "{unit:?}: 원문 글자가 남지 않음");
        linear_units(500, &[unit]);
    }
    // 예산은 보통 문서의 수식을 막지 않는다: 금액 $ 가 많은 긴 문단의 끝 수식도 그린다
    let prices: String = (0..300).map(|i| format!("항목 {i} 은 ${} 와 ", i + 10)).collect();
    let r = html(&(prices + "끝으로 $x^2$ 이다."));
    assert_eq!((r.count("<math"), r.warnings.len()), (1, 0));
}

#[test]
fn math_long_inline() {
    let text = "\\text{*강조*}";
    for n in [4001, 4017, 4020, 10_000, 100_000] {
        for form in ["$", "$$"] {
            let body = "x".repeat(n - text.len()) + text;
            let r = html(&format!("앞 {form}{body}{form} 뒤 *기울임*"));
            let want = format!("<span class=\"math-error\">{form}{body}{form}</span> 뒤 <em>기울임</em>");
            assert!(r.html.contains(&want) && !r.html.contains("<em>강조</em>"), "{form} {n}");
            assert!(r.warnings.len() == 1 && r.warnings[0].2.contains("수식이 너무 김"), "{form} {n}: {:?}", r.warnings);
        }
    }
    let r = html(&format!("${}$", "x".repeat(4000)));
    assert_eq!((r.count("<math"), r.warnings.len()), (1, 0));
}

#[test]
fn math_prop_linear() {
    let _one = alone();
    #[rustfmt::skip]
    const ATOMS: &[&str] = &[
        "$", "$$", "\\$", "\\\\", "\\text{", "{", "}", "%", "\\%", " ", "  ", "x", "1", "+", "*", "_", "|", "`", "\\frac{a}{b}", "가", "\\foo",
        "\\color{red}", "\t", "#", ">", "-", "a@b.c", "www.", "~",
    ];
    // 되풀이하면 블록 중첩이 깊어지는 조각은 뺀다
    let nests = regex::Regex::new(r">|(?:^|[ \t]|[-+*])[-+*][ \t]|[0-9][.)][ \t]").unwrap();
    let mut seed = 1163_u64;
    let mut rnd = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut done = 0;
    while done < 40 {
        let unit: String = (0..2 + rnd(6)).map(|_| ATOMS[rnd(ATOMS.len())]).collect();
        if !nests.is_match(&unit.repeat(2)) {
            linear_units(60_000, &[&unit]);
            done += 1;
        }
    }
    // k 개의 여는 꼴이 저마다 같은 긴 구간을 읽고 실패한다 — k ∝ √n 이면 예산 없이 k·n 이다
    for (open, close, fill) in
        [("$\\text{", "}", " "), ("$x", "", " "), ("$\\text{%", "", "y"), ("$\\text{", "", "$"), ("$$\\text{", "}", " ")]
    {
        linear(open, 60_000, |n| {
            let k = n.isqrt();
            open.repeat(k) + &close.repeat(k) + &fill.repeat(n) + "$"
        });
    }
    // 실제로 읽은 양이 예산을 넘으므로 예산 경고가 꼭 한 번 난다 — 긴 구간을 세지 않으면 나지 않는다
    for (open, close, fill) in [("$\\text{", "}", " "), ("$\\text{%", "", "y"), ("$\\text{", "", "$"), ("$\\text{", "", " ")] {
        let (n, k) = (256_000_usize, 256_000_usize.isqrt() / 4);
        let r = html(&(open.repeat(k) + &close.repeat(k) + &fill.repeat(n) + "$"));
        let budget = r.warnings.iter().filter(|w| w.2.contains("닫히지 않은 $ 가 너무 많아")).count();
        assert_eq!(budget, 1, "{open:?} {fill:?}");
    }
}

#[test]
fn nesting_linear() {
    let _one = alone();
    let long_attr = format!(":::{{{} ", "a".repeat(50));
    #[rustfmt::skip]
    linear_units(600, &[
        "- :::box\n# 제목\n", "> :::box\n\n", ":::box\n```\n:::x\n```\n", ":::box\n<!--\n", "[^[^[^", "[^a]: [^a]: [^", &long_attr,
        "   :::box\n", "    :::box\n", ":::box\n:::\n", "```\n:::box\n", "- a\n  :::box\n  ", "\t> \t- ", "1. 2. 3) ", ": : ", "~~~~\n",
        ":::a\n```\n:::b\n", "<!--\n:::a\n```\n-->\n:::b\n:::c\n", "- $$\n  x\n", "     ```\n", "1. 1. ```\n", "> :::a\n>   $$\n",
        "- :::a\n  ```\n  :::b\n",
        // 닫는 줄을 안쪽에 넘기는 길
        ":::a\n- :::b\n  :::\n", ":::a\n- :::b\n  x\n:::\n", ":::a\n> - ```\n>   :::\n", "1. :::a\n   - :::b\n     :::\n",
    ]);
    // 깊이를 꽉 채운 큰 문서도 선형이다
    let d = MAX_NESTING_DEPTH;
    let indented: String = (0..d).map(|k| "  ".repeat(k) + "- 단계\n").collect();
    for (name, head, unit) in [
        ("64겹 ::: 안 본문", ":::a\n".repeat(d), "본문 글 **굵게**\n\n".to_owned()),
        ("64겹 인용 줄 반복", String::new(), "> ".repeat(d) + "글\n"),
        ("64겹 들여쓴 목록 안 본문", indented, "  ".repeat(d) + "이어진 글\n"),
    ] {
        let make = |n: usize| head.clone() + &unit.repeat((n.saturating_sub(head.len()) / unit.len()).max(1));
        assert!(!html(&make(64_000)).is_raw(), "{name}: 64겹인데 안전 모드");
        linear(name, 600, make);
    }
    // 앞에 무엇이 오든 깊은 ::: 는 안전 모드다(실제로 연 겹만 센다)
    for pre in ["", "> ```\n\n", "    ```\n\n", "```\n```\n\n", "$$\n$$\n\n", "<div>\n\n", "> :::box\n\n", "- a\n\n  ```\n\n"] {
        let make = |n: usize| format!("{pre}{}KEEP\n{}", ":::box\n".repeat(n / 11), ":::\n".repeat(n / 11));
        let r = html(&make(64_000));
        assert!(r.is_raw() && r.html.contains("KEEP") && r.codes().contains(&WARN_TOO_COMPLEX), "{pre:?}: 안전 모드가 아님");
        linear(pre, 300, make);
    }
}

#[test]
fn no_math_worst_case() {
    let mut src = String::new();
    let mut i = 0;
    while src.len() < 64 << 10 {
        src += "$$\n";
        for j in 0..40_u8 {
            let (a, b) = (char::from(b'a' + j % 26), char::from(b'a' + (j + 1) % 26));
            src += &format!("\\def\\m{a}{i}{{\\m{b}{i}\\m{b}{i}}}");
        }
        let (open, close) = ("{".repeat(20), "}".repeat(20));
        let fracs = "\\frac{1}{".repeat(10) + "2" + &"}".repeat(10);
        src += &format!("\n$$\n\n글 $x_{{{i}}}^{{{open}y{close}}}$ 와 ${fracs}$\n\n");
        i += 1;
    }
    let r = render_with(&src, &Options { no_math: true, ..Options::default() });
    assert!(!r.codes().contains(&WARN_MATH) && !r.html.contains("<math"));
}

#[test]
fn speaker_bytes_per_doc() {
    let long = "가나다 ".repeat(10_000);
    let src = format!("본문\n\n{}> :::speaker\n> 끝\n> :::\n\n[^a]: {long}\n", ":::speaker\n글[^a] <&\n:::\n\n".repeat(200));
    let r = render_with(&src, &speaker_on());
    let drawn = r.speaker.iter().take_while(|s| s.1.contains(long.trim_end())).count();
    let (size, sum) = (r.speaker[0].1.len(), r.speaker.iter().map(|s| s.1.len()).sum::<usize>());
    let most = MAX_SPEAKER_BYTES_PER_DOC / size;
    assert!(r.speaker.len() == 201 && (most - 1..=most).contains(&drawn), "노트 {} 그린 것 {drawn}", r.speaker.len());
    assert!(sum <= MAX_SPEAKER_BYTES_PER_DOC + src.len());
    for (i, s) in r.speaker.iter().enumerate().skip(drawn) {
        let body = if i == 200 { "&gt; 끝" } else { "글[^a] &lt;&amp;" };
        assert_eq!(s.1, format!("<pre class=\"raw-source\"><code>{body}\n</code></pre>\n"), "노트 {i}");
    }
    assert_eq!((r.codes(), r.warnings[0].0), (vec![WARN_TOO_COMPLEX], r.speaker[drawn].0));
    let off = html(&src);
    assert!(off.html == r.html && off.warnings.is_empty());

    let head: String = long.chars().take(120).collect();
    let one = format!("{}\n:::speaker\n{}:::\n", format!("# {head}\n").repeat(200), "[TOC]\n\n".repeat(200));
    let r = render_with(&one, &speaker_on());
    assert!(r.speaker.len() == 1 && r.speaker[0].1.starts_with("<pre class=\"raw-source\"><code>[TOC]\n"));
    assert_eq!(r.codes(), [WARN_TOO_COMPLEX]);
}

#[test]
fn speaker_linear() {
    let _one = alone();
    for unit in [
        ":::speaker\n<b x>a\n:::\n",
        ":::speaker\n```\nx\n```\n:::\n",
        "글\n:::speaker\n글\n:::\n\n",
        ":::speaker\n글\n:::box\n글\n:::\n글\n:::\n\n",
    ] {
        doubling(unit, &sizes(), &speaker_on(), Duration::from_secs(1), |n| unit.repeat(n / unit.len() + 1));
    }
    // 두 노트가 함께 쓰는 각주 안의 경고·코드는 한 번만 센다
    let src = ":::speaker\n글[^a]\n:::\n\n:::speaker\n글[^a]\n\n[^a]: 각주 $\\zzz$\n\n    ```go\n    x\n    ```\n:::\n";
    let r = render_with(src, &speaker_on());
    assert_eq!((r.codes(), r.warnings[0].0, r.tokens), (vec![WARN_MATH], 8, 1));
}

/// 각주가 많아도 그 수에 거의 비례하는 시간에 그린다. 크기는 각주의 수다. 이차면 수가 많을 때만 드러나 크기를 크게 잡는다.
#[test]
fn footnotes_linear() {
    let _one = alone();
    let sizes = [1, 2, 4, 8].map(|k| k * if DEBUG { 2000 } else { 4000 });
    // 증가율만 본다. 절대 상한을 두면 느린 기계에서 선형인 구현도 실패한다
    let run = |name: &str, opts: &Options, make: &dyn Fn(usize) -> String| {
        doubling(name, &sizes, opts, Duration::MAX, make);
    };
    let each = |n: usize, f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<String>();
    let defs = |n: usize| each(n, &|i| format!("[^{i}]: 글\n"));
    // 크기가 모두 2 와 5 의 곱이라 7 은 서로소다: 모든 각주를 띄엄띄엄 한 번씩 부른다
    let mixed = |n: usize| each(n, &|i| format!("x[^{}]\n\n", i * 7 % n)) + &defs(n);
    let chain = |n: usize| "x[^0]\n\n".to_owned() + &each(n, &|i| format!("[^{i}]: 글[^{}]\n", i + 1));
    let note = |body: String| format!(":::speaker\n{body}:::\n");

    let off = Options::default();
    run("참조와 정의", &off, &|n| each(n, &|i| format!("x[^{i}]\n\n")) + &defs(n));
    run("한 문단의 참조", &off, &|n| "x[^a]\n".repeat(8 * n) + "\n[^a]: 글\n");
    run("없는 이름", &off, &|n| each(n, &|i| format!("x[^z{i}]\n\n")) + &defs(n));
    run("섞어 부름", &off, &mixed);
    run("사슬", &off, &chain);
    let drop = Options { drop_notes: true, ..Options::default() };
    run("노트 뺌", &drop, &|n| ":::notes\n글[^0]\n:::\n\n".to_owned() + &mixed(n));
    run("발표자 노트에서 섞어 부름", &speaker_on(), &|n| note(mixed(n)));
    let last = |n: usize| each(n, &|i| format!("x[^{i}]\n")) + &format!("x[^{}]\n", n - 1).repeat(8 * n) + "\n" + &defs(n);
    run("발표자 노트에서 마지막 각주를 되풀이해 부름", &speaker_on(), &|n| note(last(n)));
    run("발표자 노트의 사슬", &speaker_on(), &|n| note(chain(n)));
    run("정의를 함께 쓰는 발표자 노트", &speaker_on(), &|n| {
        (note("x[^a]\n".into()) + "\n").repeat(n) + "[^a]: 글\n\n" + &each(n, &|i| format!("    [r{i}]: /u\n\n"))
    });
}

/// 이름이 같은 각주는 먼저 닫힌 정의를 쓰고, 이름은 바이트로 견준다.
#[test]
fn footnote_names() {
    let r = html("x[^a] y[^A] z[^가]\n\n[^a]: 하나\n[^a]: 둘\n[^A]: 셋\n");
    assert!(
        r.html.contains("하나") && !r.html.contains("둘") && r.html.contains("셋") && r.html.contains("z[^가]"),
        "{}",
        r.html
    );
    // 깨진 UTF-8 은 결과에서 같은 글자가 되어도 다른 이름이다
    let r = render(b"x[^\xff]\n\n[^\xfe]: one\n[^\xff]: two\n", &Options::default()).unwrap();
    let s = String::from_utf8_lossy(&r.html).into_owned();
    assert!(s.contains("two") && !s.contains("one"), "{s}");
}

#[test]
fn diagrams_linear() {
    let _one = alone();
    let opts = Options::default();
    let limit = Duration::from_secs(2);
    doubling("서로 다른 그림", &[12, 24, 48], &opts, limit, |n| {
        let edges: String = (0..12).map(|k| format!("  n{k}[단계 {k}] -->|조건 {k}| n{}\n", (k * 5 + 3) % 12)).collect();
        (0..n).map(|i| format!("```mermaid\nflowchart TD\n%% {n}-{i}\n{edges}```\n\n문단 글.\n\n")).collect()
    });
    doubling("상한 넘는 블록", &[12, 24, 48], &opts, limit, |n| "```mermaid\ngraph TD\nA-->B\n```\n\n".repeat(n * 4));
    doubling("그리지 못하는 블록", &[12, 24, 48], &opts, limit, |n| {
        format!("```mermaid\ngraph TD\nA[\"{}\n```\n\n", "가".repeat(300)).repeat(n)
    });
}

#[test]
fn diagrams_per_doc() {
    const MAX: usize = 50;
    let src: String = (0..MAX + 5).map(|i| format!("```mermaid\ngraph LR\nA{i}[그림 {i}] --> B{i}\n```\n\n")).collect();
    let r = html(&src);
    assert_eq!((r.count("<svg"), r.count("class=\"language-mermaid\"")), (MAX, 5));
    assert_eq!((r.warnings.len(), r.warnings[0].0), (1, MAX * 5 + 1));
    assert!(!r.html.contains(" id="), "그림이 id 를 씀");
    // 바이트 합 상한: 큰 그림을 여럿
    let edges: String = (0..300).map(|i| format!("n{}[노드 {i}] -->|간선| n{}\n", i * 37 % 150, (i * 91 + 7) % 150)).collect();
    let big = |i: usize| format!("```mermaid\ngraph TD\n%% {i}\n{edges}```\n\n");
    let n = (4 << 20) / html(&big(0)).html.len() + 3;
    let r = html(&(0..n).map(big).collect::<String>());
    let got = r.count("<svg");
    assert!((n - 4..n).contains(&got), "그림 {got}/{n}");
    assert!(r.warnings.len() == 1 && r.warnings[0].2.contains("MB"), "{:?}", r.warnings);
}

/// 발표자 노트의 글이 본문에 나가면 경고가 있고, 경고가 있으면 `speaker` 를 끈 결과에는 그 글이 없다. 조합 전부는 최적화한 빌드에서만 보고,
/// 아닌 빌드에서는 띄엄띄엄 고른다.
#[test]
fn speaker_never_leaks_silently() {
    const MARK: &str = "SECRETMARK";
    #[rustfmt::skip]
    const BEFORES: &[&str] = &[
        "", "글\n\n", "글\n", "# 제목\n", "- 항목\n", "- 항목\n\n", "1. 항목\n", "> 인용\n", "| 가 |\n|---|\n| 나 |\n", "![그림](a.png)\n",
        "용어\n: 뜻\n", "[^a]: 각주\n", "글[^a]\n\n[^a]: 각주\n", "[r]: /u\n", "---\n", "***\n", "$$\nx\n$$\n", "$$\nx\n", "```\nx\n```\n",
        "```\nx\n", "<div>\n", "<div>\n\n", "    코드\n", "`가\n", ":::box\n가\n:::\n", ":::box\n", "글 \\\n",
    ];
    // 앞의 일곱은 노트를 열고, 뒤의 것은 잘못 적은 꼴이다
    #[rustfmt::skip]
    const OPENS: &[&str] = &[
        ":::speaker", "::: speaker :::", "::::speaker", "::: {.speaker}", ":::box {.speaker}", ":::speaker {.x}", "   :::speaker",
        ":::speaker 첫 장", ":::speaker <!-- 가 -->", "    :::speaker", "\t:::speaker", "::speaker", "::: {class=speaker}",
        "::: {class='x speaker'}", ":::speaker {a=\"b}", ":::speaker {a=b c}", ":::{.speaker}{.b}", ":::speaker\u{200b}", ":::\u{a0}speaker",
        ":::speaker.", ":::speaker,", ":::**speaker**", "::: {#a.speaker}", "::: {.box,.speaker}", ":::notes speaker", ":::speakr", ":::Speaker",
        "::: {.x .speakr}", ":::box {.speakr}", "::: {class=\"speakr\"}", "::: {class=speakr 첫장}",
    ];
    #[rustfmt::skip]
    const INNERS: &[&str] = &[
        "S\n", "S\n\nS\n", "- S\n\n  S\n", ":::box\nS\n:::\nS\n", "가\n:::box\nS\n:::\nS\n", "가\n:::notes\nS\n:::\nS\n",
        "- 가\n:::box\nS\n:::\n\nS\n", "가\n:::box 제목\nS\n:::\nS\n", "- 가\n\n  :::box\n  S\n\nS\n:::\nS\n", "```\n:::\nS\n```\nS\n",
        "S\n```sh\nS\n```\nS\n", "가\n    :::box\n:::\nS\n", "<div>\n:::box\nS\n:::\nS\n", "    :::box\n    S\n    :::\nS\n", "S\n    :::\nS\n",
    ];
    const CLOSES: &[&str] = &[":::\n", "", "    :::\n", ":::\u{200b}\n"];
    const FRAMES: &[(&str, &str)] = &[("", ""), ("- ", "  "), ("> ", "> "), ("1. ", "  "), ("- ", "")];

    let total = BEFORES.len() * OPENS.len() * INNERS.len() * CLOSES.len() * FRAMES.len();
    let check = |mut i: usize| -> bool {
        let mut pick = |n: usize| {
            let k = i % n;
            i /= n;
            k
        };
        let (fi, ci, ii, oi, bi) =
            (pick(FRAMES.len()), pick(CLOSES.len()), pick(INNERS.len()), pick(OPENS.len()), pick(BEFORES.len()));
        let (before, (first, rest)) = (BEFORES[bi], FRAMES[fi]);
        let body = format!("{before}{}\n{}{}", OPENS[oi], INNERS[ii].replace('S', MARK), CLOSES[ci]);
        let mut src = String::new();
        for (k, line) in body.strip_suffix('\n').unwrap_or(&body).split('\n').enumerate() {
            src += if k == 0 {
                first
            } else if !line.is_empty() || rest == "> " {
                rest
            } else {
                ""
            };
            src += line;
            src.push('\n');
        }
        src += if before == "```\nx\n" { "\n```sh\nx\n```\n" } else { "\n끝\n" };
        let r = render_with(&src, &speaker_on());
        let (leak, warned) = (r.html.contains(MARK), r.codes().contains(&WARN_SPEAKER_EXPOSED));
        assert!(!leak || warned, "노트 글이 경고 없이 나감\n{src}\n{}", r.html);
        if warned {
            let off = render(src.as_bytes(), &Options::default()).unwrap();
            assert!(!format!("{off:?}").contains(MARK) && !String::from_utf8_lossy(&off.html).contains(MARK), "{src}");
        }
        let good = oi < 7 && ii < 4 && ci == 0 && fi < 3 && (before == "글\n\n" || before == "# 제목\n");
        assert!(!good || !leak && !warned, "제대로 쓴 노트가 나가거나 경고가 남\n{src}\n{}", r.html);
        leak
    };
    let step = if DEBUG { 97 } else { 1 };
    let threads = 4;
    let leaks: usize = std::thread::scope(|s| {
        let run = |t: usize| (t * step..total).step_by(step * threads).filter(|&i| check(i)).count();
        let all: Vec<_> = (0..threads).map(|t| s.spawn(move || run(t))).collect();
        all.into_iter().map(|h| h.join().unwrap()).sum()
    });
    assert!(leaks >= total / step / 10, "글이 나간 원문이 {leaks}개뿐 — 조합이 틀렸다");
}
