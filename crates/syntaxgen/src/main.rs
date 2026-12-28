//! 안내서(`spec/*.md`)의 syntax 구간을 모아 `mdsyntax/topics/*.md` 를, 표지 표에서 뽑은 편집기 자동 완성 후보를 `mdsyntax/completions.json` 으로 다시
//! 쓴다(`just rs-syntax`, Go 판은 `just syntax`). 저장소 맨 위에서 돈다. 제품 크레이트는 이 도구를 쓰지 않는다.

mod completions;
mod guide;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::process::ExitCode;

use guide::Guides;

/// 만들 파일들이다(`mdsyntax/` 아래의 경로, 내용).
fn outputs(spec: &Path) -> Result<Vec<(String, String)>, String> {
    let guides = Guides::read(spec)?;
    let topics = guides.build()?;
    let mut out: Vec<_> = topics.into_iter().map(|(t, body)| (format!("topics/{t}.md"), body)).collect();
    out.push(("completions.json".to_owned(), completions::to_json(&guides.completions()?)));
    Ok(out)
}

fn run() -> Result<(), String> {
    for (name, body) in outputs(Path::new("spec"))? {
        let path = Path::new("mdsyntax").join(name);
        std::fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("syntaxgen: {e}");
            ExitCode::FAILURE
        }
    }
}
