//! 표준 출력·표준 오류에 바이트를 그대로 쓴다. 모으지 않고 부를 때마다 쓴다 — 뒤에서 오류가 나도 앞에 낸 것은 이미 나가 있다.
//!
//! `println!` 은 쓰지 않는다: UTF-8 만 받고, 읽는 쪽이 닫히면 panic 한다.

use std::io;

/// 표준 출력에 쓴다. 오류는 Go 의 문구다.
pub fn stdout(b: &[u8]) -> Result<(), Vec<u8>> {
    write(io::stdout().lock(), b).map_err(|e| page::path_error("write", b"/dev/stdout", &e))
}

/// 표준 오류에 쓴다. 쓰지 못하면 알릴 곳이 없어 넘어간다.
pub fn stderr(b: &[u8]) {
    _ = write(io::stderr().lock(), b);
}

/// 표준 라이브러리의 `Stdout` 은 쓰지 못한 오류 하나(EBADF)를 삼키므로 파일로 쓴다.
#[cfg(unix)]
fn write(to: impl std::os::fd::AsFd, b: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::from(to.as_fd().try_clone_to_owned()?);
    // Go 는 빈 글도 한 번 쓴다 — 읽는 쪽이 닫혔는지가 거기서 드러난다
    let done = if b.is_empty() { f.write(b).map(|_| ()) } else { f.write_all(b) };
    match done {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => die_of_broken_pipe(),
        done => done,
    }
}

/// 읽는 쪽이 닫혔으면 Go 프로그램은 SIGPIPE 로 끝난다(`os` 의 epipecheck). Rust 는 시작할 때 SIGPIPE 를 무시하게 해 두고, 되돌리는 일은
/// `unsafe` 다. 자신을 셸로 갈아 끼우면(`exec`) 표준 라이브러리가 그 신호를 되돌려 놓으므로, 같은 pid 가 그 신호로 끝난다.
#[cfg(unix)]
fn die_of_broken_pipe() -> ! {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let null = Stdio::null;
    let _failed = Command::new("/bin/sh").args(["-c", "kill -PIPE $$"]).stdin(null()).stdout(null()).stderr(null()).exec();
    std::process::exit(128 + 13) // 셸이 없으면 셸이 SIGPIPE 를 적는 값으로 끝난다
}

/// 콘솔에는 UTF-8 이 아닌 글을 쓸 수 없어 깨진 바이트를 U+FFFD 로 바꾼다.
#[cfg(not(unix))]
fn write(mut to: impl io::Write + io::IsTerminal, b: &[u8]) -> io::Result<()> {
    if to.is_terminal() {
        to.write_all(String::from_utf8_lossy(b).as_bytes())?
    } else {
        to.write_all(b)?
    }
    to.flush()
}
