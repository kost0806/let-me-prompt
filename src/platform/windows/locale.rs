//! 사용자 로캘 이름 (윈도우).

use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;

use crate::paths::EnvFn;

/// `LOCALE_NAME_MAX_LENGTH` (끝의 NUL 포함).
const MAX_LEN: usize = 85;

/// 사용자의 지역 설정 이름 (`ko-KR` 등).
pub fn user_locale(_env: EnvFn) -> Option<String> {
    let mut buf = [0u16; MAX_LEN];
    // SAFETY: buf에 그 길이까지만 쓴다. 돌려주는 값은 NUL을 넣은 길이, 실패하면 0.
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    let n = usize::try_from(n).ok()?.checked_sub(1)?;
    String::from_utf16(&buf[..n]).ok().filter(|s| !s.is_empty())
}
