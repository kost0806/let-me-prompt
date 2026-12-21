//! 윈도우 구현 (`windows-sys`). 함수와 뜻은 [유닉스 쪽](../unix)과 같고, 다른 점은 함수 설명에 적는다.

pub mod dylib;
pub mod fs;
pub mod ipc;
pub mod locale;
pub mod process;
pub mod random;
pub mod stdio;
pub mod theme;
pub mod time;
pub mod user_env;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

/// NUL로 끝나는 UTF-16.
fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
