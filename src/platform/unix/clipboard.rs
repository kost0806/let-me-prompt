//! 클립보드 남기기 (맥).

use std::io::Write;
use std::process::{Command, Stdio};

/// 시스템 클립보드에 글을 넣는다. 이 프로세스가 끝나도 남는다.
///
/// `pbcopy`는 로캘의 문자 집합으로 읽으므로 UTF-8로 정해 준다. 받은 글을 다 읽은 뒤 스스로 넣고 끝나므로 기다리지 않는다.
pub fn keep_text(text: &str) -> std::io::Result<()> {
    let mut child = Command::new("/usr/bin/pbcopy")
        .env_remove("LC_ALL")
        .env("LC_CTYPE", "UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    std::thread::spawn(move || child.wait());
    Ok(())
}
