use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::{re, repo};

/// node 로 돌릴 한 번. `None` 이면 node 가 없어 건너뛰어야 한다. Go 판의 시험처럼 `ITDA_MARKDOWN_STRICT=1` 이면 건너뛰지 않고 실패한다.
pub fn node() -> Option<Node> {
    static FOUND: OnceLock<bool> = OnceLock::new();
    let found = FOUND.get_or_init(|| {
        Command::new("node").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    });
    if !found {
        assert!(std::env::var("ITDA_MARKDOWN_STRICT").as_deref() != Ok("1"), "node 가 없어 실행 검사를 할 수 없다");
        eprintln!("node 가 없어 실행 검사를 건너뜀");
        return None;
    }
    // 폴더는 저장소의 web/ — 스크립트가 소스를 이름만으로 읽는 것이 있다
    let mut cmd = Command::new("node");
    cmd.current_dir(repo("web"));
    Some(Node { cmd, temp: Vec::new() })
}

/// 인자를 더해 돌린다. 만든 임시 파일은 끝나면 지운다.
pub struct Node {
    cmd: Command,
    temp: Vec<PathBuf>,
}

impl Node {
    pub fn arg(mut self, a: impl AsRef<OsStr>) -> Self {
        self.cmd.arg(a);
        self
    }

    /// `web/` 안의 파일들을 차례로 넘긴다.
    pub fn web(self, files: &[&str]) -> Self {
        files.iter().fold(self, |n, f| n.arg(repo("web").join(f)))
    }

    pub fn env(mut self, k: &str, v: impl AsRef<OsStr>) -> Self {
        self.cmd.env(k, v);
        self
    }

    /// 글을 임시 파일에 적고 그 자리를 돌려준다.
    pub fn temp(&mut self, text: &str) -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("itda-testkit-{}-{n}.js", std::process::id()));
        std::fs::write(&p, text).unwrap();
        self.temp.push(p.clone());
        p
    }

    /// 소스 조각을 임시 파일로 넘긴다.
    pub fn part(mut self, text: &str) -> Self {
        let p = self.temp(text);
        self.arg(p)
    }

    /// 돌려서 표준 출력과 표준 오류를 이은 글을 낸다. 종료 코드가 0 이 아니면 실패다.
    #[track_caller]
    pub fn run(mut self) -> String {
        let out = self.cmd.output().unwrap();
        let all = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        assert!(out.status.success(), "실행 검사 실패: {}\n{all}", out.status);
        all
    }

    /// 출력이 이 글과 같다.
    #[track_caller]
    pub fn prints(self, want: &str) {
        let out = self.run();
        assert!(out == want, "{want} 가 아님\n{out}");
    }

    /// 출력이 `<이름> DONE cases=<수> failed=0` 으로 끝나고 돈 사례가 있다. 사례 수를 돌려준다.
    #[track_caller]
    pub fn done(self, name: &str) -> usize {
        let out = self.run();
        let last = re(&format!(r"{} DONE cases=(\d+) failed=0\s*$", regex::escape(name)));
        let n = last.captures(&out).map_or(0, |m| m[1].parse().unwrap());
        assert!(n > 0, "실패가 있거나 끝나지 않음\n{out}");
        n
    }

    /// [`Node::done`] 이고 사례 수까지 같다.
    #[track_caller]
    pub fn cases(self, name: &str, want: usize) {
        let n = self.done(name);
        assert!(n == want, "{name}: 사례 {want} 개를 모두 마치지 않았다({n})");
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        for p in &self.temp {
            _ = std::fs::remove_file(p);
        }
    }
}
