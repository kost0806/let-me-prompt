//! 터미널 출력 차단 (INT-8).
//!
//! CLI의 TUI 화면이 깨지지 않도록 시작하자마자 fd 1·2를 `/dev/null`
//! (또는 `LMP_LOG` 로그 파일)로 돌린다. GTK·GLib·Mesa 등 라이브러리가 표준 에러에
//! 직접 쓰는 경고까지 모두 막으려면 fd 수준에서 바꿔야 한다.
//! 원래 표준 출력은 복제해 두고, 인자 없이 실행한 파이프 모드(INT-10)에서만 쓴다.

use std::fs::{File, OpenOptions};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// fd 1·2를 터미널에서 떼고, 원래 표준 출력을 복제한 파일을 돌려준다.
pub fn detach_from_terminal(log_path: Option<&Path>) -> Option<File> {
    // SAFETY: fd 1을 CLOEXEC로 복제할 뿐이다.
    let saved = unsafe { libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 3) };
    let saved = if saved >= 0 {
        // SAFETY: 방금 만든, 우리만 가진 fd다.
        Some(unsafe { File::from_raw_fd(saved) })
    } else {
        None
    };

    let target = log_path
        .and_then(|p| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .mode(0o600)
                .custom_flags(libc::O_CLOEXEC)
                .open(p)
                .ok()
        })
        .or_else(|| OpenOptions::new().write(true).open("/dev/null").ok());

    if let Some(t) = target {
        // SAFETY: 유효한 fd끼리의 dup2.
        unsafe {
            libc::dup2(t.as_raw_fd(), 1);
            libc::dup2(t.as_raw_fd(), 2);
        }
    } else {
        // 어떤 파일도 못 열면 그냥 닫는다. 쓰기는 EBADF로 실패하고 터미널엔 아무것도 안 간다.
        unsafe {
            libc::close(1);
            libc::close(2);
        }
    }
    saved
}
