//! 남은 할 일 목록(`RenderResult::todos`).

use mdoc::{Options, RenderResult, Todo, render};

const DOC: &str = "\
- [ ] 제목 앞

# 준비

> [!TODO] 장소 **정하기**
> 본문

- [x] 끝난 일
- [ ] 첫 줄
  둘째 줄
  - [ ] 안쪽 `코드`

:::notes
- [ ] 노트 안
:::

:::speaker
> [!TODO] 발표자 노트 안
:::

글[^a]

[^a]: 각주
    - [ ] 각주 안

## 예산

> [!TODO]
> 견적 받기
";

fn draw(src: &str) -> RenderResult {
    render(src.as_bytes(), &Options::default()).unwrap()
}

fn todo(line: usize, alert: bool, text: &str, path: &[&str], id: &str) -> Todo {
    let path = path.iter().map(|p| p.as_bytes().to_vec()).collect();
    Todo { line, alert, text: text.into(), path, id: id.into() }
}

fn want(ids: bool) -> Vec<Todo> {
    let id = |k: usize| if ids { format!("todo-{k}") } else { String::new() };
    vec![
        todo(1, false, "제목 앞", &[], &id(1)),
        todo(5, true, "장소 정하기", &["준비"], &id(2)),
        todo(9, false, "첫 줄", &["준비"], &id(3)),
        todo(11, false, "안쪽 코드", &["준비"], &id(4)),
        todo(28, true, "견적 받기", &["준비", "예산"], &id(5)),
    ]
}

/// 노트·각주 안의 것과 끝난 것을 빼고 차례대로 나온다. 모음 자리가 있을 때만 id 가 있다.
#[test]
fn lists_what_is_left() {
    assert_eq!(draw(DOC).todos, want(false));
    let r = draw(&format!("{DOC}\n:::todos\n:::\n"));
    assert_eq!(r.todos, want(true));
    let html = String::from_utf8(r.html).unwrap();
    for t in &r.todos {
        assert!(html.contains(&format!("href=\"#{}\"", t.id)) && html.contains(&format!("id=\"{}\"", t.id)), "{t:?}");
    }
    assert_eq!(draw("- [x] 끝\n\n:::todos\n:::\n").todos, []);
}

/// 발표 문서는 모음을 그리지 않지만 목록은 채운다. 본문을 낼 수 없는 문서에는 목록도 없다.
#[test]
fn slides_and_withheld() {
    let got = draw("---\nslides: true\nnumber-sections: true\n---\n\n# 준비\n\n- [ ] 일\n\n:::todos\n:::\n");
    assert_eq!(got.todos, [todo(8, false, "일", &["1 준비"], "")]);
    assert!(!String::from_utf8(got.html).unwrap().contains("class=\"todos\""));
    assert_eq!(draw(&format!("- [ ] 일\n\n{} 깊은 글\n", "> ".repeat(2000))).todos, []);
}
