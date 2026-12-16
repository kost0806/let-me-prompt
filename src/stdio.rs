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

/// fd 0·1·2 중 닫힌 것을 `/dev/null`로 채운다 (D32). `main` 맨 앞에서 부른다.
///
/// 닫힌 채로 두면 나중에 여는 파일(편집 중인 원본, 기록 임시 파일, 로그 등)이 그 번호를 받아,
/// GTK·GLib이 표준 출력·에러에 쓰는 경고가 그 파일 안으로 들어가거나, [`detach_from_terminal`]이
/// 막 연 `/dev/null`을 스스로 닫아 버릴 수 있다 (`lmp f 2>&-`).
pub fn ensure_std_fds() {
    for fd in 0..=2 {
        // SAFETY: fd 상태 조회.
        if unsafe { libc::fcntl(fd, libc::F_GETFD) } != -1 {
            continue;
        }
        // 낮은 번호부터 채우므로 open은 보통 바로 그 번호를 준다. 아니면 옮긴다.
        // CLOEXEC 없음: 표준 fd는 자식(대체 에디터 exec 등)에게도 그대로 넘어가야 한다.
        // SAFETY: 상수 경로로 open, 그 결과 fd만 다룬다.
        unsafe {
            let n = libc::open(c"/dev/null".as_ptr(), libc::O_RDWR);
            if n >= 0 && n != fd {
                libc::dup2(n, fd);
                libc::close(n);
            }
        }
    }
}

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
