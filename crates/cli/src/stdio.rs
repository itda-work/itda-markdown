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
    let mut rest = b;
    loop {
        // Go 는 빈 글도 한 번 쓴다 — 읽는 쪽이 닫혔는지가 거기서 드러난다
        match f.write(rest) {
            Ok(n) if n == rest.len() => return Ok(()),
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => rest = &rest[n..],
            Err(e) => match e.kind() {
                io::ErrorKind::Interrupted => {}
                // 부모가 비차단으로 연 핸들을 물려받았고 지금은 찼다. 읽는 쪽이 비울 때까지 쉬었다가 이어 쓴다
                io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(1)),
                // 읽는 쪽이 닫혔다. Go 판은 SIGPIPE 로 끝나고, 여기서는 셸이 그것을 적는 값(128+13)으로 끝난다 — 신호를 되돌리는 일은
                // `unsafe` 다
                io::ErrorKind::BrokenPipe => std::process::exit(141),
                _ => return Err(e),
            },
        }
    }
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
