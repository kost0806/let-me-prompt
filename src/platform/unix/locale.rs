//! 사용자 로캘 이름.

use crate::paths::EnvFn;

/// 글자 처리에 쓰는 로캘 이름 (`ko_KR.UTF-8` 등).
#[cfg(not(target_os = "macos"))]
pub fn user_locale(env: EnvFn) -> Option<String> {
    env_locale(env)
}

/// 글자 처리에 쓰는 로캘 이름. 맥에서는 환경 변수가 없거나(터미널 밖) 언어 없이 `UTF-8`뿐인 때가 흔하다:
/// 그때는 시스템 설정의 지역(`AppleLocale`, `ko_KR`)을 쓴다.
#[cfg(target_os = "macos")]
pub fn user_locale(env: EnvFn) -> Option<String> {
    let bare = |v: &String| v == "C" || v == "POSIX" || v == "UTF-8" || v.starts_with("C.");
    env_locale(env)
        .filter(|v| !bare(v))
        .or_else(|| super::mac_prefs::global_string(c"AppleLocale"))
}

/// C 라이브러리 규칙대로 `LC_ALL` → `LC_CTYPE` → `LANG` 가운데 비어 있지 않은 첫 값.
fn env_locale(env: EnvFn) -> Option<String> {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(|k| env(k))
        .find(|v| !v.is_empty())
        .and_then(|v| v.into_string().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn order_of_variables() {
        let get = |pairs: &'static [(&str, &str)]| {
            env_locale(&move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| OsString::from(v))
            })
        };
        assert_eq!(
            get(&[("LANG", "en_US.UTF-8"), ("LC_CTYPE", "ja_JP.UTF-8")]).as_deref(),
            Some("ja_JP.UTF-8")
        );
        assert_eq!(
            get(&[("LC_ALL", ""), ("LANG", "ko_KR.UTF-8")]).as_deref(),
            Some("ko_KR.UTF-8")
        );
        assert_eq!(get(&[]), None);
    }
}
