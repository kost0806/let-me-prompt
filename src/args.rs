//! 명령줄 인자 해석 (INT-1, INT-9).
//!
//! GTK/GApplication에는 인자를 넘기지 않고 여기서 직접 해석한다.
//! 알 수 없는 옵션은 무시한다 (INT-9). 값을 받는 옵션은 아는 것(`--theme`)만
//! 다음 인자를 값으로 먹는다. 그것도 다음 인자가 올바른 값(light·dark·system)일 때만이다 (D32:
//! `lmp --theme /tmp/p.md`에서 파일 경로를 값으로 먹지 않게). 모르는 옵션은 값이 없는 플래그로 본다
//! (`--foo=bar` 형태는 그대로 무시된다).

use std::ffi::OsString;
use std::path::PathBuf;

use crate::theme::ThemeChoice;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Args {
    /// 첫 번째 위치 인자 (INT-1). 없으면 표준 출력 모드 (INT-10).
    pub file: Option<PathBuf>,
    /// `--settings`: 설정 창만 연다 (SET-1).
    pub settings: bool,
    /// `--theme light|dark|system` (CFG-3 강제 지정).
    pub theme: Option<ThemeChoice>,
    /// 무시한 인자 (로그용).
    pub ignored: Vec<String>,
}

pub fn parse<I>(args: I) -> Args
where
    I: IntoIterator<Item = OsString>,
{
    let mut out = Args::default();
    let mut it = args.into_iter().peekable();
    let mut only_positional = false;
    while let Some(arg) = it.next() {
        if !only_positional && let Some(s) = arg.to_str() {
            if s == "--" {
                only_positional = true;
                continue;
            }
            if s == "--settings" {
                out.settings = true;
                continue;
            }
            if s == "--theme" {
                // D32: 올바른 값일 때만 다음 인자를 먹는다. 아니면 `--theme`만 모르는 옵션처럼 무시하고
                // 다음 인자는 그대로 해석한다 (파일 경로일 수 있다).
                match it
                    .peek()
                    .and_then(|v| v.to_str())
                    .and_then(ThemeChoice::parse)
                {
                    Some(t) => {
                        out.theme = Some(t);
                        it.next();
                    }
                    None => out.ignored.push(s.to_string()),
                }
                continue;
            }
            if let Some(v) = s.strip_prefix("--theme=") {
                match ThemeChoice::parse(v) {
                    Some(t) => out.theme = Some(t),
                    None => out.ignored.push(s.to_string()),
                }
                continue;
            }
            // `-`로 시작하는 다른 모든 것은 모르는 옵션이다 (단독 `-` 포함).
            if s.starts_with('-') {
                out.ignored.push(s.to_string());
                continue;
            }
            // vi 관례의 `+줄번호`는 무시한다.
            if s.len() > 1 && s.starts_with('+') && s[1..].bytes().all(|b| b.is_ascii_digit()) {
                out.ignored.push(s.to_string());
                continue;
            }
        }
        if out.file.is_none() {
            out.file = Some(PathBuf::from(arg));
        } else {
            out.ignored.push(arg.to_string_lossy().into_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: &[&str]) -> Args {
        parse(v.iter().map(OsString::from))
    }

    #[test]
    fn first_positional_is_file() {
        let a = p(&["/tmp/claude-prompt-1.md", "extra"]);
        assert_eq!(a.file, Some(PathBuf::from("/tmp/claude-prompt-1.md")));
        assert_eq!(a.ignored, vec!["extra"]);
    }

    #[test]
    fn no_args_means_stdout_mode() {
        assert_eq!(p(&[]).file, None);
    }

    #[test]
    fn theme_option_with_value() {
        let a = p(&["--theme", "dark", "f.md"]);
        assert_eq!(a.theme, Some(ThemeChoice::Dark));
        assert_eq!(a.file, Some(PathBuf::from("f.md")));
        let a = p(&["--theme=light", "f.md"]);
        assert_eq!(a.theme, Some(ThemeChoice::Light));
    }

    #[test]
    fn theme_without_valid_value_does_not_eat_next() {
        // D32: 파일 경로를 값으로 먹지 않는다.
        let a = p(&["--theme", "/tmp/claude-prompt-1.md"]);
        assert_eq!(a.theme, None);
        assert_eq!(a.file, Some(PathBuf::from("/tmp/claude-prompt-1.md")));
        assert_eq!(a.ignored, vec!["--theme"]);
        let a = p(&["--theme", "blue", "f.md"]);
        assert_eq!(a.theme, None);
        assert_eq!(a.file, Some(PathBuf::from("blue")));
        assert_eq!(a.ignored, vec!["--theme", "f.md"]);
        let a = p(&["--theme", "--", "-x.md"]);
        assert_eq!(a.file, Some(PathBuf::from("-x.md")));
        let a = p(&["f.md", "--theme"]);
        assert_eq!(a.file, Some(PathBuf::from("f.md")));
        assert_eq!(a.ignored, vec!["--theme"]);
        let a = p(&["--theme", "system", "f.md"]);
        assert_eq!(a.theme, Some(ThemeChoice::System));
        assert_eq!(a.file, Some(PathBuf::from("f.md")));
    }

    #[test]
    fn unknown_options_ignored() {
        let a = p(&["--wait", "-n", "--foo=bar", "+12", "f.md"]);
        assert_eq!(a.file, Some(PathBuf::from("f.md")));
        assert_eq!(a.ignored.len(), 4);
    }

    #[test]
    fn double_dash_allows_dash_file() {
        let a = p(&["--", "-weird.md"]);
        assert_eq!(a.file, Some(PathBuf::from("-weird.md")));
    }

    #[test]
    fn settings_flag() {
        assert!(p(&["--settings"]).settings);
    }
}
