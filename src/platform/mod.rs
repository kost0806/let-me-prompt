//! 운영 체제에 닿는 코드 (GTK 없음).
//!
//! 다른 모듈은 `libc`·`std::os`·`/proc`을 직접 쓰지 않고 이 모듈의 함수만 부른다 (시험 코드는 예외).
//! 그래서 다른 OS를 지원할 때 바꿀 곳이 여기(와 창 시스템 쪽 `ui/platform.rs`, `ui/x11.rs`, `ui/win32.rs`)로 모인다.
//! 경계는 단위 시험 `platform::tests::os_calls_stay_in_platform`이 지킨다.
//!
//! 구현은 둘이다: [유닉스](unix)(리눅스·맥, 다른 것만 `target_os`로 나눔)와 [윈도우](windows). 같은 이름의 함수가 같은 뜻으로
//! 있고, 그 OS에 없는 개념(유닉스 권한 비트 등)을 어떻게 옮겼는지는 함수 설명에 적는다 (D69).
//!
//! - [`fs`]: 권한 비트·소유자·링크 수, 링크를 따라가지 않고 열기, 잠금, 같은 이름이 없을 때만 옮기기, 공간 확보
//! - [`process`]: pid 확인, 프로세스 시작 시각·부팅 id(`/proc`), exec, 떼어 낸 프로세스, 부모와 함께 끝나기, 파이프 기다리기
//! - [`stdio`]: 표준 fd 채우기, 터미널에서 떼기 (INT-8, D32)
//! - [`ipc`]: 설정 창 하나만 띄우기에 쓰는 로컬 소켓
//! - [`time`]: 지역 시각, [`random`]: 무작위 바이트, [`dylib`]: 공유 라이브러리 불러오기, [`locale`]: 사용자 로캘 이름,
//!   [`theme`]: 시스템 라이트/다크 (맥·윈도우), `clipboard`: 끝난 뒤에도 클립보드 남기기 (맥)

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
compile_error!(
    "Let Me Prompt는 리눅스·macOS·Windows만 지원합니다 (src/platform에 그 OS 구현이 없음)"
);

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

/// 시험에 쓰는 자식 프로세스 (`true`·`sleep`에 해당하는 것).
#[cfg(test)]
pub mod testing {
    use std::process::Command;

    /// 바로 끝나는 프로세스.
    pub fn exits() -> Command {
        if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/c", "exit"]);
            c
        } else {
            Command::new("true")
        }
    }

    /// `secs`초쯤 살아 있는 프로세스.
    pub fn sleeps(secs: u32) -> Command {
        let mut c;
        if cfg!(windows) {
            c = Command::new("ping");
            c.args(["-n", &(secs + 1).to_string(), "127.0.0.1"]);
            c.stdout(std::process::Stdio::null());
        } else {
            c = Command::new("sleep");
            c.arg(secs.to_string());
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// 이 모듈 밖 제품 코드에 있으면 안 되는 OS 호출.
    const FORBIDDEN: &[&str] = &[
        "libc::",
        "std::os::",
        "glib_unix",
        "gdk4_x11",
        "\"/proc",
        "\"/dev/null",
        "GdkWaylandDisplay",
        "GdkX11Display",
        "windows_sys",
    ];

    /// 예외: 이 모듈, 창 시스템 쪽 플랫폼 코드, X11 배치.
    fn allowed(rel: &Path, pattern: &str) -> bool {
        rel.starts_with("platform")
            || rel == Path::new("ui/platform.rs")
            || (rel == Path::new("ui/x11.rs") && matches!(pattern, "gdk4_x11" | "GdkX11Display"))
            || (rel == Path::new("ui/win32.rs") && pattern == "windows_sys")
    }

    fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                rs_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// 제품 코드(파일 끝 `#[cfg(test)] mod tests` 앞, 주석 줄 빼고)에서 OS 호출은 플랫폼 모듈에만 있다.
    #[test]
    fn os_calls_stay_in_platform() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rs_files(&src, &mut files);
        assert!(files.len() > 30, "src 아래 파일을 찾지 못함");
        let mut bad = Vec::new();
        for f in files {
            let rel = f.strip_prefix(&src).unwrap();
            let text = std::fs::read_to_string(&f).unwrap();
            let product = text
                .find("#[cfg(test)]\nmod tests")
                .map_or(text.as_str(), |i| &text[..i]);
            for (n, line) in product.lines().enumerate() {
                let code = line.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                for p in FORBIDDEN {
                    if code.contains(p) && !allowed(rel, p) {
                        bad.push(format!("{}:{}: {p}", rel.display(), n + 1));
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "플랫폼 모듈 밖의 OS 호출:\n{}",
            bad.join("\n")
        );
    }
}
