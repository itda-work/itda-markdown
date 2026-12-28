//! 수식 안내서(`spec/math.md`).

use mdoc::WARN_MATH;
use testkit::{at, cut, marked, re};

use crate::{assert_limits, backticked, render, spec};

/// 지원 범위 표의 칸 하나를 그릴 수식으로. 환경 이름만 적힌 칸은 그 환경으로 감싼다.
fn support_src(class: &str, code: &str) -> String {
    let body = match code {
        _ if !code.bytes().all(|b| b.is_ascii_lowercase()) => return code.replace(" … ", " x ").replace('…', "x"),
        "gather" | "multline" | "equation" if class == "정렬" => "a = b",
        _ if class == "정렬" => r"a &= b \\ c &= d",
        _ => r"a & b \\ c & d",
    };
    format!("\\begin{{{code}}}{body}\\end{{{code}}}")
}

#[test]
fn support() {
    let guide = spec("math.md");
    let mut n = 0;
    for line in marked(&guide, "math-support").lines() {
        if !line.starts_with("| ") || line.starts_with("| 분류") {
            continue;
        }
        let cells: Vec<_> = line.split('|').collect();
        let class = cells[1].trim();
        for code in backticked(cells[2]) {
            let tex = support_src(class, code);
            let r = render(&format!("$$\n{tex}\n$$"));
            assert!(r.warnings.is_empty() && r.has("<math"), "{class} 의 {tex:?} 를 그리지 못함: {:?}", r.warnings);
            n += 1;
        }
    }
    assert!(n >= 60, "지원 범위 예가 {n} 개뿐");
}

/// 5장 표의 명령마다 막는다. 표 뒤의 글은 미지원·문법 오류의 예라 보지 않는다.
#[test]
fn blocked() {
    let guide = spec("math.md");
    let mut n = 0;
    for cmd in backticked(cut(&guide, "## 5. 쓰지 않는 명령", "모르는 명령(")) {
        if !cmd.starts_with('\\') {
            continue;
        }
        let args = if cmd == r"\tiny" { " x" } else { "{a}{b}{c}" };
        let r = render(&format!("${cmd}{args}$"));
        let told = |w: &[(usize, &str, String)]| w.len() == 1 && w[0].2.contains(&format!("쓰지 않는 명령 {cmd}"));
        assert!(!r.has("<math") && told(&r.warnings), "{cmd} 가 막히지 않음: {:?}", r.warnings);
        n += 1;
    }
    assert!(n >= 20, "쓰지 않는 명령 {n} 개뿐");
    assert!(render("$$\n\\begin{CD}A @>>> B\\end{CD}\n$$").codes().contains(WARN_MATH), "CD 환경이 막히지 않음");
}

/// 2장: 역빗금 뒤의 `$$`. 닫지 않는 예는 뒤에 온 `$$` 까지가 수식 하나다.
#[test]
fn backslash_before_close() {
    let guide = spec("math.md");
    for (src, closes) in [(r"$$x\$$", false), (r"$$x\backslash$$", true), (r"$$x\\$$", true)] {
        assert!(guide.contains(&format!("`{src}`")), "안내서에 {src} 가 없음");
        let r = render(src);
        if closes {
            assert!(r.warnings.is_empty() && r.html.matches("<math").count() == 1, "{src}: {:?}\n{}", r.warnings, r.html);
        } else {
            assert!(r.warnings.len() == 1 && r.warnings[0].2.contains("닫는 $$ 가 없어"), "{src}: {:?}", r.warnings);
            let r = render(&format!("글 {src} y$$ 끝"));
            assert!(r.has(&format!("글 <span class=\"math-error\">{src} y$$</span> 끝")), "{}", r.html);
        }
    }
}

#[test]
fn limits_and_example() {
    let guide = spec("math.md");
    // 문서 하나의 수식 수는 크레이트 밖에 나오지 않는 상수라, 명세의 수보다 하나 많은 수식을 그려 본다
    let row = "| 문서 하나의 수식 수 | ";
    let per_doc: usize = guide[at(&guide, row) + row.len()..].split(' ').next().unwrap().parse().unwrap();
    let r = render(&"$x$ ".repeat(per_doc + 1));
    assert_eq!(r.html.matches("<math").count(), per_doc, "문서 하나의 수식 수");
    let code = [
        ("수식 하나의 길이(바이트)", texmath::MAX_INPUT_BYTES),
        ("괄호·환경의 중첩", texmath::MAX_DEPTH as usize),
        ("매크로 확장 횟수", texmath::MAX_EXPAND as usize),
        ("간격·크기(em)", texmath::MAX_LENGTH_EM as usize),
        ("문서 하나의 수식 수", per_doc),
    ];
    assert_limits(&guide, "math-limits", &code);

    let example = re("(?s)<!-- math-example -->\n```markdown\n(.*?)```").captures(&guide).expect("math-example 이 없음");
    let r = render(&example[1]);
    assert!(r.warnings.is_empty() && r.html.matches("<math").count() == 2, "1장 예제: {:?}\n{}", r.warnings, r.html);
}
