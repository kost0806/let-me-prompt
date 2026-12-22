//! 사용자 언어: 본문 글꼴 후보의 순서와 글꼴 없음 경고를 정하는 데 쓴다 (CFG-4, D68).
//!
//! 화면 문구는 한국어 하나뿐이다. 여기서 보는 것은 사용자가 **입력하는** 글의 언어다:
//! 같은 한자라도 한국어·일본어·중국어 글꼴의 모양이 다르므로 그 언어의 글꼴을 먼저 고른다.

/// 글꼴을 따로 골라야 하는 글자 체계.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Korean,
    Japanese,
    ChineseSimplified,
    ChineseTraditional,
}

impl Script {
    /// 로캘 이름(`ja_JP.UTF-8`, `zh-Hant-TW`)의 글자 체계. 그 밖의 언어는 `None` (기본 글꼴 순서를 그대로 쓴다).
    pub fn from_locale(tag: &str) -> Option<Script> {
        let tag = tag
            .split(['.', '@'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let mut parts = tag.split(['_', '-']);
        match parts.next()? {
            "ko" => Some(Script::Korean),
            "ja" => Some(Script::Japanese),
            "zh" => {
                let rest: Vec<&str> = parts.collect();
                let has = |v: &[&str]| rest.iter().any(|p| v.contains(p));
                let traditional = has(&["hant"]) || !has(&["hans"]) && has(&["tw", "hk", "mo"]);
                Some(if traditional {
                    Script::ChineseTraditional
                } else {
                    Script::ChineseSimplified
                })
            }
            _ => None,
        }
    }

    /// 그 언어 글꼴이면 갖고 있을 글자 (글꼴 없음 확인).
    pub fn samples(self) -> [char; 2] {
        match self {
            Script::Korean => ['가', '한'],
            Script::Japanese => ['あ', '漢'],
            Script::ChineseSimplified => ['汉', '语'],
            Script::ChineseTraditional => ['漢', '語'],
        }
    }

    /// Pango 언어 이름.
    pub fn pango_tag(self) -> &'static str {
        match self {
            Script::Korean => "ko",
            Script::Japanese => "ja",
            Script::ChineseSimplified => "zh-cn",
            Script::ChineseTraditional => "zh-tw",
        }
    }

    pub fn english_name(self) -> &'static str {
        match self {
            Script::Korean => "Korean",
            Script::Japanese => "Japanese",
            Script::ChineseSimplified => "Simplified Chinese",
            Script::ChineseTraditional => "Traditional Chinese",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Script::Korean => "한글",
            Script::Japanese => "일본어",
            Script::ChineseSimplified => "중국어(간체)",
            Script::ChineseTraditional => "중국어(번체)",
        }
    }
}

/// 한글 자모·음절.
pub fn is_hangul(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{a960}'..='\u{a97f}' | '\u{ac00}'..='\u{d7ff}')
}

/// 이 사용자의 글자 체계 ([`crate::platform::locale::user_locale`]). 처음 부를 때 한 번 정한다.
pub fn user_script() -> Option<Script> {
    static S: std::sync::OnceLock<Option<Script>> = std::sync::OnceLock::new();
    *S.get_or_init(|| {
        crate::platform::locale::user_locale(&crate::paths::real_env)
            .and_then(|t| Script::from_locale(&t))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hangul() {
        assert!("ㅎ하한힣ㆍ".chars().all(is_hangul));
        assert!(!"aにほ漢你ệ1 ".chars().any(is_hangul));
    }

    #[test]
    fn scripts_from_locale_names() {
        let s = Script::from_locale;
        assert_eq!(s("ko_KR.UTF-8"), Some(Script::Korean));
        assert_eq!(s("ko"), Some(Script::Korean));
        assert_eq!(s("ja_JP.eucJP"), Some(Script::Japanese));
        assert_eq!(s("ja-JP"), Some(Script::Japanese));
        assert_eq!(s("zh_CN.UTF-8"), Some(Script::ChineseSimplified));
        assert_eq!(s("zh"), Some(Script::ChineseSimplified));
        assert_eq!(s("zh_SG"), Some(Script::ChineseSimplified));
        assert_eq!(s("zh_TW.UTF-8"), Some(Script::ChineseTraditional));
        assert_eq!(s("zh-Hant-HK"), Some(Script::ChineseTraditional));
        assert_eq!(s("zh-Hans-HK"), Some(Script::ChineseSimplified));
        for other in [
            "C",
            "C.UTF-8",
            "POSIX",
            "",
            "en_US.UTF-8",
            "kok_IN",
            "vi_VN",
        ] {
            assert_eq!(s(other), None, "{other}");
        }
    }
}
