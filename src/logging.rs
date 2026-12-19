//! 디버그 로그 (INT-8). 환경 변수 `LMP_LOG=/경로/파일`을 주면 그 파일에 쓰고,
//! 없으면 아무 데도 쓰지 않는다. [`crate::platform::stdio::detach_from_terminal`]이
//! fd 2를 그 파일(또는 `/dev/null`)로 돌려 두므로, 여기서는 fd 2에 쓰기만 한다.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn log_path() -> Option<PathBuf> {
    std::env::var_os("LMP_LOG")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn init() {
    ENABLED.store(log_path().is_some(), Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn log(msg: &str) {
    if !enabled() {
        return;
    }
    let ts = crate::timeutil::iso8601(crate::timeutil::now_ms());
    let pid = std::process::id();
    let _ = writeln!(std::io::stderr(), "{ts} lmp[{pid}] {msg}");
}
