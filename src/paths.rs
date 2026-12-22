//! XDG 경로 (HIST-1, CFG-2, IMG-1).

use std::ffi::OsString;
use std::path::PathBuf;

/// 환경 변수 조회 함수. 테스트에서 가짜 환경을 넣으려고 함수로 받는다.
pub type EnvFn<'a> = &'a dyn Fn(&str) -> Option<OsString>;

pub fn real_env(key: &str) -> Option<OsString> {
    std::env::var_os(key)
}

fn xdg(env: EnvFn, var: &str, fallback_under_home: &str) -> Option<PathBuf> {
    // XDG 규칙: 비어 있거나 상대 경로면 무시하고 기본값을 쓴다.
    if let Some(v) = env(var) {
        let p = PathBuf::from(v);
        if p.is_absolute() {
            return Some(p);
        }
    }
    default_base(env, var, fallback_under_home)
}

/// XDG 변수가 없을 때의 기준 폴더: 홈 아래 `fallback` (리눅스·맥 모두. 맥도 명령줄 도구는 `~/.config` 등을 쓴다).
#[cfg(unix)]
fn default_base(env: EnvFn, _var: &str, fallback: &str) -> Option<PathBuf> {
    Some(home(env)?.join(fallback))
}

/// XDG 변수가 없을 때의 기준 폴더: 설정은 `%APPDATA%`(다른 컴퓨터로 따라가는 것), 나머지는 `%LOCALAPPDATA%` (D69).
#[cfg(windows)]
fn default_base(env: EnvFn, var: &str, _fallback: &str) -> Option<PathBuf> {
    let (key, under_home) = if var == "XDG_CONFIG_HOME" {
        ("APPDATA", r"AppData\Roaming")
    } else {
        ("LOCALAPPDATA", r"AppData\Local")
    };
    env(key)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(home(env)?.join(under_home)))
}

/// 홈 폴더: `HOME`, 윈도우는 `USERPROFILE` 먼저 (Git Bash 등에서 띄우면 `HOME`이 다른 곳일 수 있다). 절대 경로일 때만.
pub fn home(env: EnvFn) -> Option<PathBuf> {
    let abs = |k| env(k).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(windows) {
        abs("USERPROFILE").or_else(|| abs("HOME"))
    } else {
        abs("HOME")
    }
}

/// 글로 넣거나 보일 경로. 윈도우는 `/`로 나눈다: 마크다운에서 `\`는 다음 글자를 이스케이프하고(`\.lmp`),
/// Claude Code·Codex와 윈도우 프로그램은 `/`도 받는다 (D69).
pub fn text(p: &std::path::Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) {
        s.replace('\\', "/")
    } else {
        s.into_owned()
    }
}

/// `$XDG_DATA_HOME/lmp` (기본 `~/.local/share/lmp`).
pub fn data_dir(env: EnvFn) -> Option<PathBuf> {
    xdg(env, "XDG_DATA_HOME", ".local/share").map(|p| p.join("lmp"))
}

/// `$XDG_DATA_HOME/lmp/history`.
pub fn history_dir(env: EnvFn) -> Option<PathBuf> {
    data_dir(env).map(|p| p.join("history"))
}

/// `$XDG_CONFIG_HOME/lmp/config.toml` (CFG-2).
pub fn config_file(env: EnvFn) -> Option<PathBuf> {
    xdg(env, "XDG_CONFIG_HOME", ".config").map(|p| p.join("lmp").join("config.toml"))
}

/// `$XDG_STATE_HOME/lmp` (기본 `~/.local/state/lmp`). 마지막 창 크기(WIN-9)를 둔다.
pub fn state_dir(env: EnvFn) -> Option<PathBuf> {
    xdg(env, "XDG_STATE_HOME", ".local/state").map(|p| p.join("lmp"))
}

/// `$XDG_CACHE_HOME/lmp/images` (IMG-1, 다음 단계).
pub fn image_dir(env: EnvFn) -> Option<PathBuf> {
    xdg(env, "XDG_CACHE_HOME", ".cache").map(|p| p.join("lmp").join("images"))
}

/// 사용자에게 보여줄 경로: 홈 폴더 아래면 `~/...`.
pub fn display(env: EnvFn, p: &std::path::Path) -> String {
    if let Some(home) = home(env)
        && let Ok(rest) = p.strip_prefix(&home)
    {
        return format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display());
    }
    p.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| m.get(k).map(OsString::from)
    }

    #[cfg(unix)]
    #[test]
    fn defaults_under_home() {
        let e = env_of(&[("HOME", "/home/u")]);
        assert_eq!(
            history_dir(&e),
            Some(PathBuf::from("/home/u/.local/share/lmp/history"))
        );
        assert_eq!(
            config_file(&e),
            Some(PathBuf::from("/home/u/.config/lmp/config.toml"))
        );
        assert_eq!(
            image_dir(&e),
            Some(PathBuf::from("/home/u/.cache/lmp/images"))
        );
        assert_eq!(
            state_dir(&e),
            Some(PathBuf::from("/home/u/.local/state/lmp"))
        );
    }

    /// 사용자에게 보여줄 때 홈 폴더를 `~`로 줄인다.
    #[cfg(unix)]
    #[test]
    fn tilde() {
        let e = env_of(&[("HOME", "/home/u")]);
        assert_eq!(
            display(&e, std::path::Path::new("/home/u/.config/lmp/config.toml")),
            "~/.config/lmp/config.toml"
        );
        assert_eq!(display(&e, std::path::Path::new("/etc/x")), "/etc/x");
        assert_eq!(
            display(&e, std::path::Path::new("/home/user2/x")),
            "/home/user2/x"
        );
    }

    #[cfg(unix)]
    #[test]
    fn xdg_override_and_relative_ignored() {
        let e = env_of(&[("HOME", "/home/u"), ("XDG_DATA_HOME", "/d")]);
        assert_eq!(history_dir(&e), Some(PathBuf::from("/d/lmp/history")));
        let e = env_of(&[("HOME", "/home/u"), ("XDG_DATA_HOME", "rel")]);
        assert_eq!(
            history_dir(&e),
            Some(PathBuf::from("/home/u/.local/share/lmp/history"))
        );
    }

    /// 윈도우: 설정은 `%APPDATA%`, 나머지는 `%LOCALAPPDATA%`. 홈은 `USERPROFILE`이 먼저.
    #[cfg(windows)]
    #[test]
    fn windows_folders() {
        let e = env_of(&[
            ("USERPROFILE", r"C:\Users\u"),
            ("HOME", r"D:\git-bash"),
            ("APPDATA", r"C:\R"),
            ("LOCALAPPDATA", r"C:\L"),
        ]);
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(config_file(&e), p(r"C:\R\lmp\config.toml"));
        assert_eq!(history_dir(&e), p(r"C:\L\lmp\history"));
        assert_eq!(image_dir(&e), p(r"C:\L\lmp\images"));
        assert_eq!(state_dir(&e), p(r"C:\L\lmp"));
        assert_eq!(
            display(&e, std::path::Path::new(r"C:\Users\u\x\y")),
            r"~\x\y"
        );
        let e = env_of(&[("USERPROFILE", r"C:\Users\u"), ("XDG_CONFIG_HOME", r"C:\c")]);
        assert_eq!(config_file(&e), p(r"C:\c\lmp\config.toml"));
        assert_eq!(history_dir(&e), p(r"C:\Users\u\AppData\Local\lmp\history"));
        assert_eq!(text(std::path::Path::new(r"C:\a\.lmp\x")), "C:/a/.lmp/x");
    }

    #[test]
    fn no_home() {
        let e = env_of(&[]);
        assert_eq!(history_dir(&e), None);
    }
}
