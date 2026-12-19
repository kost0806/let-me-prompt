//! 다른 프로그램 띄우기: 설정 창 프로세스(SET-2), 기본 앱으로 파일·폴더 열기(SET-4, SET-6).

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use gtk::prelude::*;
use gtk::{gdk, gio};

/// `lmp --settings`를 **완전히 떨어진** 프로세스로 띄운다 (SET-2, D12).
///
/// - 표준 입출력은 `/dev/null`: 호출한 CLI의 터미널·파이프를 물려받지 않는다 (CLI는 편집기의 파이프가
///   닫히기를 기다릴 수 있다). 다른 fd는 Rust·GTK가 모두 CLOEXEC로 연다.
/// - 떨어진 프로세스([`crate::platform::process::spawn_detached`], 이중 fork + `setsid`): 설정 창은 편집기의 자식이
///   아니고(좀비·기다림 없음), 터미널 세션·프로세스 그룹도 따로라서 터미널의 SIGHUP/SIGINT나 편집기 종료에 묶이지 않는다.
/// - Wayland면 활성화 토큰(`XDG_ACTIVATION_TOKEN`)을 넘겨 새 창이 포커스를 받게 한다.
pub fn spawn_settings(display: &gdk::Display) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut cmd = Command::new(&exe);
    cmd.arg("--settings")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env_remove("DESKTOP_STARTUP_ID")
        .env_remove("XDG_ACTIVATION_TOKEN");
    if super::platform::is_wayland(display)
        && let Ok(info) = gio::AppInfo::create_from_commandline(
            format!("{} --settings", exe.display()),
            Some("Let Me Prompt"),
            gio::AppInfoCreateFlags::SUPPORTS_STARTUP_NOTIFICATION,
        )
    {
        let ctx = display.app_launch_context();
        if let Some(token) = ctx.startup_notify_id(Some(&info), &[]) {
            cmd.env("XDG_ACTIVATION_TOKEN", token.as_str());
        }
    }
    crate::platform::process::spawn_detached(&mut cmd)?;
    crate::logging::log("설정 창 프로세스를 띄움");
    Ok(())
}

/// 파일이나 폴더를 기본 앱으로 연다 (gio: 샌드박스면 OpenURI 포털, 아니면 기본 앱/`xdg-open`과 같은 연결).
pub fn open_path(path: &Path, parent: Option<&gtk::Window>) {
    let uri = gio::File::for_path(path).uri();
    let ctx = parent.map(|w| WidgetExt::display(w).app_launch_context());
    crate::logging::log(&format!("열기: {uri}"));
    gio::AppInfo::launch_default_for_uri_async(&uri, ctx.as_ref(), None::<&gio::Cancellable>, {
        let uri = uri.to_string();
        move |r| {
            if let Err(e) = r {
                crate::logging::log(&format!("열기 실패 {uri}: {e}"));
            }
        }
    });
}
