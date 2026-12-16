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
    let home = env("HOME").map(PathBuf::from).filter(|p| p.is_absolute())?;
    Some(home.join(fallback_under_home))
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
    if let Some(home) = env("HOME").map(PathBuf::from).filter(|h| h.is_absolute())
        && let Ok(rest) = p.strip_prefix(&home)
    {
        return format!("~/{}", rest.display());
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

    #[test]
    fn no_home() {
        let e = env_of(&[]);
        assert_eq!(history_dir(&e), None);
    }
}
