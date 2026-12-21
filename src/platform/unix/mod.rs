//! 리눅스·맥 구현. 둘이 다른 것만 함수 안에서 `target_os`로 나눈다.

#[cfg(target_os = "macos")]
pub mod clipboard;
pub mod dylib;
pub mod fs;
pub mod ipc;
pub mod locale;
#[cfg(target_os = "macos")]
mod mac_prefs;
pub mod process;
pub mod random;
pub mod stdio;
pub mod theme;
pub mod time;
