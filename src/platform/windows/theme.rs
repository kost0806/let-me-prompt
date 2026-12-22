//! 시스템 라이트/다크 (윈도우).

use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};

use super::wide;

/// 시스템이 다크 모드인가 (설정 → 개인 설정 → 색의 "기본 앱 모드"). 값이 없는 옛 윈도우면 없음.
pub fn system_dark() -> Option<bool> {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let (mut v, mut len) = (0u32, size_of::<u32>() as u32);
    // SAFETY: NUL로 끝나는 이름 둘과 4바이트 지역 변수. REG_DWORD만 받는다.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut v).cast(),
            &mut len,
        )
    };
    (r == 0).then_some(v == 0)
}
