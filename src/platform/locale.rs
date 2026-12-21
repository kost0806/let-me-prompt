//! 사용자 로캘 이름.

use crate::paths::EnvFn;

/// 글자 처리에 쓰는 로캘 이름 (`ko_KR.UTF-8` 등). C 라이브러리 규칙대로 `LC_ALL` → `LC_CTYPE` → `LANG` 가운데 비어 있지 않은
/// 첫 값. 유닉스 공통.
pub fn user_locale(env: EnvFn) -> Option<String> {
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
            user_locale(&move |k: &str| {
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
