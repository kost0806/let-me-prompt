//! 시스템 라이트/다크.

/// 시스템이 다크 모드인가. 리눅스는 xdg-desktop-portal로 묻는다 (`ui/appearance.rs`): 늘 없음.
#[cfg(target_os = "linux")]
pub fn system_dark() -> Option<bool> {
    None
}

/// 시스템이 다크 모드인가 (사용자 기본 설정 `AppleInterfaceStyle`이 `Dark`. 라이트면 그 값이 없다).
#[cfg(target_os = "macos")]
pub fn system_dark() -> Option<bool> {
    Some(super::mac_prefs::global_string(c"AppleInterfaceStyle").is_some_and(|v| v == "Dark"))
}
