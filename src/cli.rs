//! 실행 모드 판별과 터미널 출력이 허용되는 모드 (`--help`, `--version`, `--install`, `--uninstall`, `update`).
//!
//! 편집 모드에서는 터미널에 아무것도 쓰지 않는다 (INT-8). 여기 있는 모드만 예외다 (INS-1).
//! `main`에서 GTK를 건드리기 전에 호출한다.

use std::ffi::OsString;

/// 명령줄로 정해지는 실행 모드.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// 파일 편집 (또는 인자 없는 파이프 모드, INT-10).
    Edit,
    /// `--settings` (SET-1).
    Settings,
    /// `--install` (INS-1~3, INS-5).
    Install,
    /// `--uninstall` (INS-4).
    Uninstall,
    /// `--help`, `-h`.
    Help,
    /// `--version`, `-V`.
    Version,
    /// `lmp update`, `lmp --update` (UPD-1, D37).
    Update,
}

/// 인자로 모드를 정한다. `--` 뒤는 위치 인자라 보지 않는다.
/// 여러 개가 같이 오면 도움말 > 버전 > 업데이트 > 삭제 > 설치 > 설정 순서로 하나만 고른다.
/// D37: 첫 인자가 `update`면 업데이트 명령이다. 단 인자가 그것 하나뿐이고 현재 폴더에 `update`라는
/// 파일·폴더가 있으면 그 파일을 편집한다 (`$VISUAL` 계약 우선).
pub fn mode(args: &[OsString]) -> Mode {
    mode_in(args, &|p| p.symlink_metadata().is_ok())
}

/// [`mode`]의 순수 부분 (`exists`: 현재 폴더 기준 상대 경로가 있는가).
pub fn mode_in(args: &[OsString], exists: &dyn Fn(&std::path::Path) -> bool) -> Mode {
    let (mut help, mut version, mut install, mut uninstall, mut settings, mut update) =
        (false, false, false, false, false, false);
    if args.first().is_some_and(|a| a == "update")
        && !(args.len() == 1 && exists(std::path::Path::new("update")))
    {
        update = true;
    }
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let Some(s) = a.to_str() else { continue };
        match s {
            "--" => break,
            // 값을 받는 유일한 옵션 (args.rs와 같게): 올바른 값일 때만 건너뛴다 (D32).
            "--theme" => {
                if it
                    .clone()
                    .next()
                    .and_then(|v| v.to_str())
                    .and_then(crate::theme::ThemeChoice::parse)
                    .is_some()
                {
                    it.next();
                }
            }
            "--help" | "-h" => help = true,
            "--version" | "-V" => version = true,
            "--install" => install = true,
            "--uninstall" => uninstall = true,
            "--settings" => settings = true,
            "--update" => update = true,
            _ => {}
        }
    }
    if help {
        Mode::Help
    } else if version {
        Mode::Version
    } else if update {
        Mode::Update
    } else if uninstall {
        Mode::Uninstall
    } else if install {
        Mode::Install
    } else if settings {
        Mode::Settings
    } else {
        Mode::Edit
    }
}

/// 도움말의 설치 옵션·설치하는 것·화면이 없을 때 (OS마다 다르다, D69).
struct OsHelp {
    install: &'static str,
    update: &'static str,
    no_screen: &'static str,
}

const LINUX: OsHelp = OsHelp {
    install: "\
설치·삭제 옵션:
  -y, --yes       모든 질문에 '예'로 답한다 (center-new-windows 켜기, 셸 설정에 VISUAL 추가,
                  --purge 확인)
  --no-shell      셸 설정 파일을 건드리지 않는다 (넣을 줄만 보여 준다)
  --no-gnome      GNOME center-new-windows를 확인하지 않는다
  --purge         (--uninstall과 함께) 기록·이미지·설정·상태 폴더도 지운다
  표준 입력이 터미널이 아니면 아무것도 묻지 않고 '아니요'로 본다 (안내만 출력).

설치하는 것:
  ~/.local/bin/lmp
  ~/.local/bin/lmp-notepad → lmp                     (Claude Code가 GUI 에디터로 알아보는 이름)
  $XDG_DATA_HOME/applications/lmp.desktop            (기본 ~/.local/share/...)
  $XDG_DATA_HOME/icons/hicolor/scalable/apps/lmp.svg
  원하면: ~/.bashrc, ~/.zshrc 또는 ~/.config/fish/conf.d/lmp.fish 에 VISUAL 줄
          (화면이 있으면 lmp-notepad, 없으면 lmp)
",
    update: UNIX_UPDATE,
    no_screen: "\
화면이 없을 때 (WAYLAND_DISPLAY·DISPLAY 둘 다 없음, 예: SSH):
  편집은 LMP_FALLBACK_EDITOR(없으면 vi)로 넘긴다. 값에 인자를 넣어도 된다 (예: \"nano -w\").
  --settings는 오류로 끝난다. --install·--uninstall·update는 그대로 동작한다 (GNOME 창 배치 확인만 건너뜀).
",
};

const MAC: OsHelp = OsHelp {
    install: "\
설치·삭제 옵션:
  -y, --yes       모든 질문에 '예'로 답한다 (셸 설정에 VISUAL 추가, --purge 확인)
  --no-shell      셸 설정 파일을 건드리지 않는다 (넣을 줄만 보여 준다)
  --purge         (--uninstall과 함께) 기록·이미지·설정·상태 폴더도 지운다
  표준 입력이 터미널이 아니면 아무것도 묻지 않고 '아니요'로 본다 (안내만 출력).

설치하는 것:
  ~/.local/bin/lmp
  ~/.local/bin/lmp-notepad → lmp      (Claude Code가 GUI 에디터로 알아보는 이름)
  원하면: ~/.zshrc, ~/.bash_profile 또는 ~/.config/fish/conf.d/lmp.fish 에 VISUAL 줄
          (화면이 있으면 lmp-notepad, SSH로 들어왔으면 lmp)
  GTK는 Homebrew의 것을 쓴다 (brew install gtk4).
",
    update: UNIX_UPDATE,
    no_screen: "\
SSH로 들어왔을 때 (SSH_CONNECTION이 있음):
  편집은 LMP_FALLBACK_EDITOR(없으면 vi)로 넘긴다. 값에 인자를 넣어도 된다 (예: \"nano -w\").
  --settings는 오류로 끝난다. --install·--uninstall·update는 그대로 동작한다.
",
};

const UNIX_UPDATE: &str = "\
업데이트 옵션 (lmp update):
  --check         확인만 한다
  --rollback      바로 전 실행 파일로 되돌린다 ($XDG_DATA_HOME/lmp/lmp.prev)
  -y, --yes       묻지 않고 바꾼다
  --skip-attestation  빌드 출처 증명(gh attestation verify)이 실패해도 바꾼다 (sha256은 늘 확인)
  설치 방식(GitHub Releases 실행 파일 또는 cargo 소스 설치)에 맞게 바꾼다. curl 또는 wget이 필요하다.
  받은 파일은 sha256과 --version 실행으로 확인하고, gh 2.49 이상이 있으면 빌드 출처 증명
  (이 저장소의 release.yml이 그 태그로 빌드했는지)도 확인한다. 실패하면 바꾸지 않는다.
  ~/.local/bin/lmp가 다른 도구(stow 등)가 만든 링크면 묻기 전에 그만두고 되돌리지도 않는다
  (cargo가 설치한 lmp를 가리키는 링크는 그 대상을 바꾸고 되돌린다. 링크는 그대로).
";

const WINDOWS: OsHelp = OsHelp {
    install: "\
설치·삭제 옵션:
  -y, --yes       모든 질문에 '예'로 답한다 (사용자 환경 변수 VISUAL·PATH, --purge 확인)
  --no-shell      사용자 환경 변수를 건드리지 않는다 (넣을 값만 보여 준다)
  --purge         (--uninstall과 함께) 기록·이미지·설정·상태 폴더도 지운다
  표준 입력이 터미널이 아니면 아무것도 묻지 않고 '아니요'로 본다 (안내만 출력).

설치하는 것 (%LOCALAPPDATA%\\Programs\\lmp 아래):
  bin\\lmp.exe, bin\\lmp-notepad.exe    (뒤엣것은 Claude Code가 GUI 에디터로 알아보는 이름, 내용은 같음)
  bin\\*.dll, lib, share              (묶음에서 설치했을 때의 GTK)
  cmd\\lmp.cmd                        (PATH에 넣는 폴더)
  시작 메뉴의 Let Me Prompt          (설정 창)
  원하면: 사용자 환경 변수 VISUAL(lmp-notepad.exe)과 PATH
",
    update: "\
업데이트 옵션 (lmp update):
  --check         확인만 한다
  새 버전이 있으면 받아서 다시 설치하는 방법을 알려 준다 (curl이 필요하다. 윈도우에 들어 있음).
",
    no_screen: "\
SSH로 들어왔을 때 (SSH_CONNECTION이 있음):
  편집은 LMP_FALLBACK_EDITOR(없으면 edit)로 넘긴다. 값에 인자를 넣어도 된다.
  --settings는 오류로 끝난다. --install·--uninstall·update는 그대로 동작한다.
",
};

const OS_HELP: &OsHelp = if cfg!(windows) {
    &WINDOWS
} else if cfg!(target_os = "macos") {
    &MAC
} else {
    &LINUX
};

/// `lmp --help` 문구.
pub fn help_text() -> String {
    help_for(OS_HELP)
}

fn help_for(os: &OsHelp) -> String {
    format!(
        "\
Let Me Prompt (lmp) {ver} — 터미널 에이전트용 마크다운 프롬프트 편집기

사용법:
  lmp <파일>              파일을 편집한다. 창을 닫으면 끝난다 (Claude Code·Codex의 VISUAL/EDITOR용)
  lmp                     빈 창을 띄우고, 저장하고 닫으면 내용을 표준 출력으로 낸다
  lmp --settings          설정 창
  lmp --install [옵션]    사용자 폴더에 설치 (root 불필요)
  lmp --uninstall [옵션]  설치한 것을 지운다
  lmp update [옵션]       새 버전이 있으면 받아서 바꾼다 (같은 뜻: lmp --update)
  lmp --help | -h         이 도움말
  lmp --version | -V      버전

편집 옵션:
  --theme light|dark|system   테마를 강제한다
  모르는 옵션은 무시한다. 편집 중에는 터미널에 아무것도 출력하지 않는다.

{install}
{update}  현재 폴더에 update라는 파일이 있으면 `lmp update`는 그 파일을 편집한다 (lmp --update는 늘 업데이트).
  편집 창은 3시간에 한 번 새 버전을 확인해 상태 표시줄에 알린다. 끄기: 설정 창 또는 config.toml [update] check = false

{no_screen}
환경 변수:
  LMP_FALLBACK_EDITOR   화면이 없을 때 쓸 에디터
  LMP_LOG               로그 파일 경로 (편집 모드 로그는 이 파일에만 쓴다)
  LMP_UPDATE_CHECK=0    편집 창의 자동 업데이트 확인을 끈다
",
        ver = env!("CARGO_PKG_VERSION"),
        install = os.install,
        update = os.update,
        no_screen = os.no_screen,
    )
}

/// 터미널 출력이 허용되는 모드를 처리한다. 그 모드가 아니면 `None` (편집·설정은 `lmp::run`으로).
pub fn run_terminal_mode() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match mode(&args) {
        Mode::Help => {
            print!("{}", help_text());
            Some(0)
        }
        Mode::Version => {
            println!("lmp {}", env!("CARGO_PKG_VERSION"));
            Some(0)
        }
        Mode::Install => Some(crate::install::main(&args, false)),
        Mode::Uninstall => Some(crate::install::main(&args, true)),
        Mode::Update => Some(crate::update_cli::main(&args)),
        Mode::Edit | Mode::Settings => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(v: &[&str]) -> Mode {
        let a: Vec<OsString> = v.iter().map(OsString::from).collect();
        mode(&a)
    }

    #[test]
    fn modes() {
        assert_eq!(m(&[]), Mode::Edit);
        assert_eq!(m(&["f.md"]), Mode::Edit);
        assert_eq!(m(&["--theme", "dark", "f.md"]), Mode::Edit);
        assert_eq!(m(&["--settings"]), Mode::Settings);
        assert_eq!(m(&["--install", "--yes"]), Mode::Install);
        assert_eq!(m(&["--uninstall", "--purge"]), Mode::Uninstall);
        assert_eq!(m(&["-h"]), Mode::Help);
        assert_eq!(m(&["--install", "--help"]), Mode::Help);
        assert_eq!(m(&["-V"]), Mode::Version);
    }

    /// `--` 뒤와 `--theme` 값은 모드가 아니다.
    #[test]
    fn positional_not_mode() {
        assert_eq!(m(&["--", "--install"]), Mode::Edit);
        assert_eq!(m(&["--theme", "dark", "f.md"]), Mode::Edit);
        // D32: 올바른 값이 아니면 다음 인자를 먹지 않는다 (args.rs와 같게).
        assert_eq!(m(&["--theme", "--install", "f.md"]), Mode::Install);
    }

    /// D37: `update` 하위 명령과 현재 폴더의 `update` 파일.
    #[test]
    fn update_mode() {
        let mi = |v: &[&str], exists: bool| {
            let a: Vec<OsString> = v.iter().map(OsString::from).collect();
            mode_in(&a, &|_| exists)
        };
        assert_eq!(mi(&["update"], false), Mode::Update);
        assert_eq!(mi(&["update"], true), Mode::Edit);
        assert_eq!(mi(&["update", "--check"], true), Mode::Update);
        assert_eq!(mi(&["--update"], true), Mode::Update);
        assert_eq!(mi(&["--update", "--rollback"], false), Mode::Update);
        assert_eq!(mi(&["f.md", "update"], false), Mode::Edit);
        assert_eq!(mi(&["--", "update"], false), Mode::Edit);
        assert_eq!(mi(&["/tmp/update"], false), Mode::Edit);
        assert_eq!(mi(&["update.md"], false), Mode::Edit);
        assert_eq!(mi(&["update", "--help"], false), Mode::Help);
        assert_eq!(mi(&["--", "--update"], false), Mode::Edit);
    }

    #[test]
    fn help_mentions_options() {
        let h = help_for(&LINUX);
        for o in [
            "--install",
            "--uninstall",
            "--yes",
            "--no-shell",
            "--no-gnome",
            "--purge",
            "update",
            "--check",
            "--rollback",
            "--skip-attestation",
            "LMP_UPDATE_CHECK",
        ] {
            assert!(h.contains(o), "{o}");
        }
        // 다른 OS의 도움말에는 그 OS에 없는 것이 없다 (D69).
        for os in [&MAC, &WINDOWS] {
            let h = help_for(os);
            for o in [
                "--install",
                "--no-shell",
                "--purge",
                "--check",
                "SSH_CONNECTION",
            ] {
                assert!(h.contains(o), "{o}");
            }
            for o in ["GNOME", "gsettings", ".desktop", "WAYLAND_DISPLAY"] {
                assert!(!h.contains(o), "{o}");
            }
        }
    }
}
