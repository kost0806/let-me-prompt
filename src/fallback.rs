//! 화면이 없을 때 대체 에디터로 넘기기 (INS-6).
//!
//! `WAYLAND_DISPLAY`·`DISPLAY`가 둘 다 비어 있으면(예: SSH) 편집 모드는 `LMP_FALLBACK_EDITOR`(없으면 `vi`)로
//! **프로세스를 바꿔 실행(exec)**한다. 포크하지 않으므로 호출한 CLI가 기다리는 프로세스가 곧 대체 에디터이고,
//! 종료 코드도 그대로 전달된다 (INT-2·INT-3).
//!
//! - `LMP_FALLBACK_EDITOR`에는 인자가 들어 있을 수 있다 (`"code --wait"`). git처럼
//!   `sh -c '<값> "$@"' '<값>' <파일>`로 실행한다.
//! - 무한 반복 막기: exec하기 전에 `LMP_FALLBACK_PID`(지금 pid)와 `LMP_FALLBACK_DEPTH`(몇 번째인지)를 남긴다.
//!   대체 에디터가 다시 lmp를 부르면 (그 lmp의 pid나 부모 pid가 표식과 같거나, 깊이가 한도를 넘으면)
//!   설정한 에디터 대신 `vi`를 바로 실행한다. vi 안에서 `:!git commit` 처럼 정상적으로 한 단계 더 들어간 경우는
//!   pid가 달라 설정한 에디터를 그대로 쓴다.
//! - `--settings`는 화면이 없으면 짧은 오류를 내고 1로 끝난다. `--install`·`--uninstall`은 화면이 없어도
//!   그대로 진행한다 (D29: SSH로 설치. GNOME 창 배치 확인만 설치 쪽에서 건너뜀).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::cli::Mode;
use crate::paths::EnvFn;

pub const ENV_EDITOR: &str = "LMP_FALLBACK_EDITOR";
pub const ENV_PID: &str = "LMP_FALLBACK_PID";
pub const ENV_DEPTH: &str = "LMP_FALLBACK_DEPTH";
pub const DEFAULT_EDITOR: &str = "vi";
/// 이 깊이 이상이면 반복으로 본다.
pub const MAX_DEPTH: u32 = 4;

fn non_empty(env: EnvFn, k: &str) -> bool {
    env(k).is_some_and(|v| !v.is_empty())
}

/// 화면(Wayland 또는 X11)이 있는가.
pub fn has_display(env: EnvFn) -> bool {
    non_empty(env, "WAYLAND_DISPLAY") || non_empty(env, "DISPLAY")
}

/// 대체 에디터가 다시 lmp를 부른 것인가.
pub fn is_loop(env: EnvFn, pid: u32, ppid: u32) -> bool {
    let num = |k: &str| {
        env(k)
            .and_then(|v| v.to_str().and_then(|s| s.trim().parse::<u32>().ok()))
            .unwrap_or(0)
    };
    let marker = num(ENV_PID);
    (marker != 0 && (marker == pid || marker == ppid)) || num(ENV_DEPTH) >= MAX_DEPTH
}

/// exec할 argv (0번이 실행할 프로그램, PATH에서 찾음).
pub fn command(editor: Option<&OsStr>, file: &Path, looped: bool) -> Vec<OsString> {
    // `-`로 시작하는 상대 경로는 에디터가 옵션으로 읽지 않게 `./`를 붙인다.
    let file: PathBuf = if file.as_os_str().to_string_lossy().starts_with('-') {
        Path::new(".").join(file)
    } else {
        file.to_path_buf()
    };
    match editor.filter(|e| !e.is_empty() && !looped) {
        Some(e) => {
            let mut script = e.to_os_string();
            script.push(" \"$@\"");
            vec![
                "sh".into(),
                "-c".into(),
                script,
                e.to_os_string(),
                file.into_os_string(),
            ]
        }
        None => vec![DEFAULT_EDITOR.into(), file.into_os_string()],
    }
}

/// 화면이 없을 때 할 일.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// 그대로 진행 (화면이 있거나 터미널 모드).
    Continue,
    /// 이 argv로 exec.
    Exec(Vec<OsString>),
    /// 이 문구로 오류 종료 (코드 1).
    Fail(String),
}

/// 순수 결정 함수 (테스트용).
pub fn decide(env: EnvFn, args: &[OsString], pid: u32, ppid: u32) -> Action {
    if has_display(env) {
        return Action::Continue;
    }
    match crate::cli::mode(args) {
        // D29: 설치·삭제는 화면이 없어도 된다 (gsettings 확인만 install.rs가 건너뜀).
        // UPD-1: `lmp update`도 화면 없이 (SSH).
        Mode::Help | Mode::Version | Mode::Install | Mode::Uninstall | Mode::Update => {
            Action::Continue
        }
        Mode::Settings => Action::Fail(
            "lmp: 화면이 없어 설정 창을 열 수 없습니다 (WAYLAND_DISPLAY·DISPLAY가 비어 있음)"
                .into(),
        ),
        Mode::Edit => {
            let parsed = crate::args::parse(args.iter().cloned());
            match parsed.file {
                Some(f) => Action::Exec(command(
                    env(ENV_EDITOR).as_deref(),
                    &f,
                    is_loop(env, pid, ppid),
                )),
                // 파이프 모드(INT-10)는 대체 에디터로 흉내 낼 수 없다 (에디터 화면이 표준 출력으로 나감).
                None => Action::Fail(
                    "lmp: 화면이 없어 파일 없는 모드(표준 출력)를 쓸 수 없습니다 (WAYLAND_DISPLAY·DISPLAY가 비어 있음)"
                        .into(),
                ),
            }
        }
    }
}

/// `main` 맨 앞(GTK 초기화 전)에서 부른다. 화면이 있으면 아무것도 하지 않는다.
/// 화면이 없으면 exec하거나 오류로 끝낸다 (돌아오지 않음).
pub fn exec_if_headless() {
    let env = crate::paths::real_env;
    if has_display(&env) {
        return;
    }
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let pid = std::process::id();
    let ppid = crate::platform::process::parent_id();
    match decide(&env, &args, pid, ppid) {
        Action::Continue => {}
        Action::Fail(msg) => {
            eprintln!("{msg}");
            std::process::exit(1);
        }
        Action::Exec(argv) => {
            let depth = env(ENV_DEPTH)
                .and_then(|v| v.to_str().and_then(|s| s.trim().parse::<u32>().ok()))
                .unwrap_or(0);
            let err = crate::platform::process::exec(
                std::process::Command::new(&argv[0])
                    .args(&argv[1..])
                    .env(ENV_PID, pid.to_string())
                    .env(ENV_DEPTH, (depth + 1).to_string()),
            );
            eprintln!(
                "lmp: 화면이 없어 대체 에디터를 실행하려 했지만 실패했습니다 ({}: {err}). \
                 LMP_FALLBACK_EDITOR를 확인하세요.",
                argv[0].to_string_lossy()
            );
            std::process::exit(127);
        }
    }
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

    fn a(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    fn strs(v: &[OsString]) -> Vec<String> {
        v.iter().map(|s| s.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn display_detection() {
        assert!(!has_display(&env_of(&[])));
        assert!(!has_display(&env_of(&[
            ("DISPLAY", ""),
            ("WAYLAND_DISPLAY", "")
        ])));
        assert!(has_display(&env_of(&[("DISPLAY", ":0")])));
        assert!(has_display(&env_of(&[("WAYLAND_DISPLAY", "wayland-0")])));
    }

    #[test]
    fn with_display_continue() {
        let e = env_of(&[("DISPLAY", ":1")]);
        assert_eq!(decide(&e, &a(&["f.md"]), 10, 1), Action::Continue);
        assert_eq!(decide(&e, &a(&["--settings"]), 10, 1), Action::Continue);
    }

    #[test]
    fn default_vi() {
        let e = env_of(&[]);
        let Action::Exec(v) = decide(&e, &a(&["--theme", "dark", "/tmp/p.md", "+3"]), 10, 1) else {
            panic!()
        };
        assert_eq!(strs(&v), ["vi", "/tmp/p.md"]);
    }

    /// git처럼 sh -c '<값> "$@"'.
    #[test]
    fn editor_with_args() {
        let e = env_of(&[(ENV_EDITOR, "code --wait")]);
        let Action::Exec(v) = decide(&e, &a(&["/tmp/a b.md"]), 10, 1) else {
            panic!()
        };
        assert_eq!(
            strs(&v),
            [
                "sh",
                "-c",
                "code --wait \"$@\"",
                "code --wait",
                "/tmp/a b.md"
            ]
        );
        // 빈 값은 vi.
        let e = env_of(&[(ENV_EDITOR, "")]);
        let Action::Exec(v) = decide(&e, &a(&["x"]), 10, 1) else {
            panic!()
        };
        assert_eq!(strs(&v), ["vi", "x"]);
    }

    #[test]
    fn dash_file_gets_dot_slash() {
        let v = command(None, Path::new("-x.md"), false);
        assert_eq!(strs(&v), ["vi", "./-x.md"]);
    }

    #[test]
    fn loop_detection() {
        let e = env_of(&[(ENV_EDITOR, "lmp"), (ENV_PID, "77"), (ENV_DEPTH, "1")]);
        // 대체 에디터가 exec한 lmp (같은 pid) 또는 포크한 lmp (부모 pid).
        assert!(is_loop(&e, 77, 5));
        assert!(is_loop(&e, 80, 77));
        let Action::Exec(v) = decide(&e, &a(&["f"]), 80, 77) else {
            panic!()
        };
        assert_eq!(strs(&v), ["vi", "f"]);
        // vi 안에서 git commit처럼 한 단계 더 들어간 경우는 반복이 아니다.
        assert!(!is_loop(&e, 90, 88));
        // 깊이 한도.
        let e = env_of(&[(ENV_PID, "77"), (ENV_DEPTH, "4")]);
        assert!(is_loop(&e, 90, 88));
        assert!(!is_loop(&env_of(&[]), 1, 0));
    }

    #[test]
    fn headless_errors() {
        let e = env_of(&[]);
        assert!(matches!(
            decide(&e, &a(&["--settings"]), 1, 0),
            Action::Fail(_)
        ));
        assert_eq!(decide(&e, &a(&["--install"]), 1, 0), Action::Continue);
        assert!(matches!(decide(&e, &a(&[]), 1, 0), Action::Fail(_)));
        assert_eq!(decide(&e, &a(&["--uninstall"]), 1, 0), Action::Continue);
        assert_eq!(decide(&e, &a(&["--help"]), 1, 0), Action::Continue);
        assert_eq!(decide(&e, &a(&["-V"]), 1, 0), Action::Continue);
        assert_eq!(
            decide(&e, &a(&["--update", "--check"]), 1, 0),
            Action::Continue
        );
    }
}
