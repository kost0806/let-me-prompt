//! 윈도우 설치 (D69). 관리자 권한이 필요 없다.
//!
//! - `%LOCALAPPDATA%\Programs\lmp\bin\lmp.exe`와 같은 내용의 `lmp-notepad.exe` (D50: Claude Code가 GUI 에디터로 알아보는
//!   이름. 심볼릭 링크는 개발자 모드가 있어야 만들 수 있어 복사한다)
//! - 묶음(zip)에서 실행했으면 묶음의 GTK DLL과 데이터: 묶음의 [`MANIFEST`]에 적힌 파일만 같은 자리로
//! - `%LOCALAPPDATA%\Programs\lmp\cmd\lmp.cmd`: `PATH`에 넣을 폴더. `bin`을 `PATH`에 넣으면 그 안의 DLL이 다른 프로그램에
//!   섞여 들어갈 수 있어 따로 둔다
//! - 시작 메뉴의 "Let Me Prompt" (설정 창)
//! - 원하면 사용자 환경 변수 `VISUAL`과 `PATH` (`HKCU\Environment`)
//!
//! 실행 중인 exe와 올라와 있는 DLL은 덮어쓰거나 지울 수 없지만 옮길 수는 있다. 그래서 바꾸거나 지울 때 막히면
//! `%LOCALAPPDATA%\Programs\lmp\.old-<pid>`로 옮겨 두고, 다음 설치나 삭제 때 지운다.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use super::{
    GUI_LINK_NAME, Opts, Ui, disp, gtk_version_step, is_lmp_binary, purge_step,
    remove_file_reported, same_file, write_atomic, write_record,
};
use crate::paths::EnvFn;
use crate::platform::user_env::{self, Value};

/// 묶음에 든 파일 목록 (`tools/package_windows.sh`가 만든다): 묶음 맨 위에서 본 경로가 한 줄에 하나, 구분자는 `/`.
const MANIFEST: &str = "lmp-files.txt";
const OLD_PREFIX: &str = ".old-";
const GTK_DLL: &str = "libgtk-4-1.dll";
const SHIM: &str = "@\"%~dp0..\\bin\\lmp.exe\" %*\r\n";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub home: PathBuf,
    /// `%LOCALAPPDATA%\Programs\lmp`
    pub app: PathBuf,
    pub bin: PathBuf,
    pub gui_link: PathBuf,
    pub shim: PathBuf,
    pub start_menu: PathBuf,
}

impl Layout {
    pub fn from_env(env: EnvFn) -> Option<Layout> {
        let abs = |k: &str| env(k).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = crate::paths::home(env)?;
        let local = abs("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"));
        let roaming = abs("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"));
        let app = local.join("Programs").join("lmp");
        Some(Layout {
            bin: app.join("bin").join("lmp.exe"),
            gui_link: app.join("bin").join(format!("{GUI_LINK_NAME}.exe")),
            shim: app.join("cmd").join("lmp.cmd"),
            start_menu: roaming
                .join(r"Microsoft\Windows\Start Menu\Programs")
                .join("Let Me Prompt.lnk"),
            app,
            home,
        })
    }
}

// --- 묶음 -----------------------------------------------------------------------

/// 목록 파일의 경로들. 묶음 밖을 가리키는 것(`..`, 절대 경로, 드라이브)은 뺀다.
fn parse_manifest(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains(':'))
        .map(PathBuf::from)
        .filter(|p| p.components().all(|c| matches!(c, Component::Normal(_))))
        .collect()
}

/// `exe`가 묶음의 `bin`에 있으면 그 묶음의 맨 위 폴더와 파일 목록.
fn bundle_of(exe: &Path) -> Option<(PathBuf, Vec<PathBuf>)> {
    let bin = exe.parent()?;
    if !bin.file_name()?.eq_ignore_ascii_case("bin") {
        return None;
    }
    let root = bin.parent()?;
    let text = fs::read_to_string(root.join(MANIFEST)).ok()?;
    Some((root.to_path_buf(), parse_manifest(&text)))
}

// --- 쓰고 있는 파일 ----------------------------------------------------------------

/// `p`를 앱 폴더의 `.old-<pid>`로 옮긴다 (쓰고 있어 덮어쓰거나 지울 수 없는 exe·DLL).
fn move_aside(l: &Layout, p: &Path) -> io::Result<()> {
    let dir = l.app.join(format!("{OLD_PREFIX}{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    (0..100)
        .find_map(|n| {
            let to = dir.join(format!("{n}-{name}"));
            (!to.exists()).then(|| fs::rename(p, to))
        })
        .unwrap_or_else(|| Err(io::ErrorKind::AlreadyExists.into()))
}

/// 전에 옮겨 둔 것 지우기. 아직 쓰고 있으면 남고 다음에 다시 한다.
fn clean_old(l: &Layout) {
    for e in fs::read_dir(&l.app).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(OLD_PREFIX) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

/// `dest`를 `data`로. 쓰고 있는 파일이면 옛것을 옮기고 그 자리에 쓴다.
fn put(l: &Layout, dest: &Path, data: &[u8]) -> io::Result<()> {
    if fs::read(dest).is_ok_and(|old| old == data) {
        return Ok(());
    }
    match write_atomic(dest, data, 0o755) {
        Err(_) if dest.is_file() => {
            move_aside(l, dest)?;
            write_atomic(dest, data, 0o755)
        }
        r => r,
    }
}

/// 지운다. 쓰고 있으면 옮긴다. 없으면 한 것으로 본다.
fn remove(l: &Layout, p: &Path) -> io::Result<()> {
    match fs::remove_file(p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => move_aside(l, p),
        Ok(()) => Ok(()),
    }
}

/// `files`가 있던 폴더 가운데 빈 것을 안쪽부터 지운다.
fn remove_empty_dirs(root: &Path, files: &[PathBuf]) {
    let dirs: BTreeSet<&Path> = files
        .iter()
        .flat_map(|f| f.ancestors().skip(1))
        .filter(|d| !d.as_os_str().is_empty())
        .collect();
    for d in dirs.iter().rev() {
        let _ = fs::remove_dir(root.join(d));
    }
}

// --- 환경 변수 -----------------------------------------------------------------------

/// `VISUAL`에 넣을 값. 프로그램마다 값을 다르게 읽어 어디서나 통하는 모양으로 쓴다:
/// 빈칸이 있으면 잘리므로 짧은 폴더 이름으로, 셸(git은 `sh`로 실행한다)이 `\`를 지우므로 `/`로.
fn visual_value(l: &Layout) -> String {
    let dir = l.gui_link.parent().unwrap_or(&l.app);
    let dir = if dir.to_string_lossy().contains(' ') {
        user_env::short_path(dir)
    } else {
        dir.to_path_buf()
    };
    let name = l.gui_link.file_name().unwrap_or_default();
    crate::paths::text(&dir.join(name))
}

/// 우리가 넣은 `VISUAL`인가 (짧은 이름이든 긴 이름이든 설치한 실행 파일을 가리킴).
fn is_our_visual(l: &Layout, value: &str) -> bool {
    let v = Path::new(value.trim().trim_matches('"'));
    value == visual_value(l)
        || same_file(v, &l.gui_link)
        || same_file(v, &l.bin)
        || v == l.gui_link
        || v == l.bin
}

fn same_dir_text(a: &str, b: &Path) -> bool {
    let norm = |s: &str| {
        s.trim_matches('"')
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    norm(a) == norm(&b.to_string_lossy())
}

/// `PATH` 값에 `dir`을 끝에 붙인다. 이미 있으면 `None`. 끝이 `;`이던 값은 그대로 `;`로 끝낸다: 뺄 때 원래 값으로 돌아간다.
fn path_with(old: &str, dir: &Path) -> Option<String> {
    if old.split(';').any(|p| same_dir_text(p, dir)) {
        return None;
    }
    let dir = dir.display();
    Some(match old {
        "" => dir.to_string(),
        _ if old.ends_with(';') => format!("{old}{dir};"),
        _ => format!("{old};{dir}"),
    })
}

/// `PATH` 값에서 `dir`을 뺀다. 없으면 `None`.
fn path_without(old: &str, dir: &Path) -> Option<String> {
    let keep: Vec<&str> = old.split(';').filter(|p| !same_dir_text(p, dir)).collect();
    (keep.len() != old.split(';').count()).then(|| keep.join(";"))
}

/// 사용자 환경 변수 `VISUAL`과 `PATH`를 물어보고 넣는다. 실패하면 `false`.
fn env_step(ui: &mut Ui, env: EnvFn, l: &Layout, o: &Opts) -> bool {
    let want = visual_value(l);
    ui.say("");
    ui.say("에디터 등록 (VISUAL)");
    ui.say("  Claude Code·Codex는 VISUAL → EDITOR 순서로 에디터를 찾습니다. 사용자 환경 변수에 넣을 값:");
    ui.say(&format!("    VISUAL={want}"));
    ui.say(&format!(
        "  이름이 {GUI_LINK_NAME}인 까닭: Claude Code가 GUI 에디터로 알아보고 편집하는 동안 대화를 가리지 않습니다."
    ));
    ui.say("  VISUAL은 git 커밋 메시지 등 다른 프로그램도 씁니다. Claude Code에서만 쓰려면 사용자 폴더의 .claude\\settings.json에:");
    ui.say(&format!("    \"env\": {{ \"VISUAL\": \"{want}\" }}"));
    if o.no_shell {
        ui.say("  환경 변수는 건드리지 않았습니다 (--no-shell).");
        return true;
    }
    let mut ok = true;
    let old = user_env::get("VISUAL").unwrap_or_default();
    match &old {
        Some(v) if v.text == want => ui.say("  이미 있습니다. 건너뜁니다."),
        _ => {
            let q = match &old {
                Some(v) if !is_our_visual(l, &v.text) => {
                    ui.say(&format!("  참고: 지금 VISUAL은 다른 값입니다: {}", v.text));
                    "  VISUAL을 위 값으로 바꿀까요?"
                }
                _ => "  사용자 환경 변수에 VISUAL을 추가할까요?",
            };
            if ui.ask(q) {
                let v = Value {
                    text: want,
                    expand: false,
                };
                match user_env::set("VISUAL", Some(&v)) {
                    Ok(()) => ui.say(
                        "  추가했습니다. 새로 여는 터미널부터 적용됩니다 (lmp --uninstall이 지웁니다).",
                    ),
                    Err(e) => {
                        ok = false;
                        ui.say(&format!("  추가하지 못했습니다: {e}"));
                    }
                }
            } else {
                ui.say("  추가하지 않았습니다.");
            }
        }
    }

    let dir = l.shim.parent().unwrap_or(&l.app);
    let old = user_env::get("PATH").unwrap_or_default().unwrap_or(Value {
        text: String::new(),
        expand: true,
    });
    if let Some(text) = path_with(&old.text, dir) {
        ui.say("");
        if ui.ask(&format!(
            "터미널에서 `lmp`로 실행하게 사용자 PATH에 {}을 추가할까요?",
            disp(env, dir)
        )) {
            match user_env::set("PATH", Some(&Value { text, ..old })) {
                Ok(()) => ui.say("  추가했습니다. 새로 여는 터미널부터 적용됩니다."),
                Err(e) => {
                    ok = false;
                    ui.say(&format!("  추가하지 못했습니다: {e}"));
                }
            }
        } else {
            ui.say(&format!(
                "  추가하지 않았습니다. 전체 경로로 실행하세요: {}",
                disp(env, &l.shim)
            ));
        }
    }
    ok
}

// --- 시작 메뉴 ----------------------------------------------------------------------

/// 시작 메뉴의 바로 가기 (설정 창). 만드는 일은 윈도우에 든 PowerShell에 맡긴다. 값은 환경 변수로 넘긴다 (따옴표 문제 없음).
fn write_shortcut(l: &Layout) -> io::Result<()> {
    const SCRIPT: &str = "$ErrorActionPreference='Stop'; \
        $s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:LMP_LNK); \
        $s.TargetPath=$env:LMP_EXE; $s.Arguments='--settings'; $s.WorkingDirectory=$env:LMP_DIR; \
        $s.IconLocation=$env:LMP_EXE+',0'; $s.Description='Let Me Prompt'; $s.WindowStyle=7; $s.Save()";
    if let Some(d) = l.start_menu.parent() {
        fs::create_dir_all(d)?;
    }
    let st = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("LMP_LNK", &l.start_menu)
        .env("LMP_EXE", &l.bin)
        .env("LMP_DIR", &l.home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if st.success() && l.start_menu.is_file() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "PowerShell이 실패했습니다 ({st})"
        )))
    }
}

/// 시작 메뉴 항목을 쓴다. 없어도 쓰는 데 지장이 없으므로 실패는 알리기만 한다.
pub(crate) fn write_desktop_icon(ui: &mut Ui, env: EnvFn, l: &Layout) -> bool {
    match write_shortcut(l) {
        Ok(()) => ui.say(&format!("  시작 메뉴 항목: {}", disp(env, &l.start_menu))),
        Err(e) => ui.say(&format!("  참고: 시작 메뉴 항목을 만들지 못했습니다: {e}")),
    }
    true
}

// --- 설치·삭제 -----------------------------------------------------------------------

/// 실행 파일(과 묶음)을 설치 자리로 복사한다.
fn copy_files(ui: &mut Ui, env: EnvFn, l: &Layout, exe: &Path) -> io::Result<()> {
    let me = fs::read(exe)?;
    let installed = fs::read_to_string(l.app.join(MANIFEST)).unwrap_or_default();
    if let Some((root, files)) = bundle_of(exe) {
        for f in &files {
            put(l, &l.app.join(f), &fs::read(root.join(f))?)?;
        }
        // 예전 묶음에만 있던 파일은 지운다.
        let keep: BTreeSet<&PathBuf> = files.iter().collect();
        let gone: Vec<PathBuf> = parse_manifest(&installed)
            .into_iter()
            .filter(|f| !keep.contains(f))
            .collect();
        for f in &gone {
            let _ = remove(l, &l.app.join(f));
        }
        remove_empty_dirs(&l.app, &gone);
        put(l, &l.app.join(MANIFEST), &fs::read(root.join(MANIFEST))?)?;
        ui.say(&format!(
            "  GTK 묶음: {} (파일 {}개)",
            disp(env, &l.app),
            files.len()
        ));
    }
    put(l, &l.bin, &me)?;
    put(l, &l.gui_link, &me)?;
    put(l, &l.shim, SHIM.as_bytes())
}

pub(super) fn run_install(ui: &mut Ui, env: EnvFn, l: &Layout, o: &Opts) -> i32 {
    ui.say(&format!("Let Me Prompt {} 설치", env!("CARGO_PKG_VERSION")));
    gtk_version_step(ui);
    clean_old(l);

    let Ok(exe) = std::env::current_exe() else {
        ui.say("  오류: 지금 실행 파일 위치를 알 수 없습니다");
        return 1;
    };
    if same_file(&exe, &l.bin) {
        ui.say(&format!(
            "  실행 파일: {} (이미 이 위치에서 실행 중이라 복사하지 않음)",
            disp(env, &l.bin)
        ));
    } else {
        if l.bin.exists() && !is_lmp_binary(&l.bin) {
            ui.say(&format!(
                "  오류: {}에 Let Me Prompt가 아닌 다른 프로그램이 있습니다. 덮어쓰지 않습니다. 그 파일을 옮긴 뒤 다시 실행하세요.",
                disp(env, &l.bin)
            ));
            return 1;
        }
        if let Err(e) = copy_files(ui, env, l, &exe) {
            ui.say(&format!(
                "  오류: {}에 복사하지 못했습니다: {e}",
                disp(env, &l.app)
            ));
            return 1;
        }
        ui.say(&format!("  실행 파일: {}", disp(env, &l.bin)));
        ui.say(&format!(
            "  Claude Code용 이름: {} (Claude Code가 GUI 에디터로 알아보는 이름)",
            disp(env, &l.gui_link)
        ));
    }
    // 묶음이 아니면(소스로 빌드) GTK DLL은 빌드 환경(MSYS2 등)의 것이다.
    let bin_dir = l.bin.parent().unwrap_or(&l.app);
    if !bin_dir.join(GTK_DLL).is_file()
        && let Some(dir) =
            user_env::loaded_dll(GTK_DLL).and_then(|p| Some(p.parent()?.to_path_buf()))
    {
        ui.say(&format!(
            "  참고: GTK는 {}의 것을 씁니다. 그 폴더가 PATH에 없는 곳에서는 lmp가 뜨지 않습니다.",
            dir.display()
        ));
    }
    write_desktop_icon(ui, env, l);
    write_record(ui, env, l, false);
    let ok = env_step(ui, env, l, o);

    ui.say("");
    if ok {
        ui.say("설치를 마쳤습니다. 시작 메뉴의 Let Me Prompt는 설정 창을 엽니다.");
        0
    } else {
        ui.say("일부를 설치하지 못했습니다.");
        1
    }
}

/// `lmp --install --refresh`: 시작 메뉴 항목·설치 기록만 다시 쓴다.
pub(super) fn run_refresh(ui: &mut Ui, env: EnvFn, l: &Layout) -> i32 {
    ui.say(&format!(
        "Let Me Prompt {} 시작 메뉴 항목 갱신",
        env!("CARGO_PKG_VERSION")
    ));
    write_desktop_icon(ui, env, l);
    write_record(ui, env, l, true);
    0
}

pub(super) fn run_uninstall(ui: &mut Ui, env: EnvFn, l: &Layout, o: &Opts) -> i32 {
    ui.say("Let Me Prompt 삭제");
    clean_old(l);
    let mut ok = true;

    if l.bin.exists() && !is_lmp_binary(&l.bin) {
        ui.say(&format!(
            "  {} 파일은 Let Me Prompt가 아니라서 두었습니다.",
            disp(env, &l.bin)
        ));
    } else {
        let list = l.app.join(MANIFEST);
        let mut files = parse_manifest(&fs::read_to_string(&list).unwrap_or_default());
        files.extend(
            [&l.bin, &l.gui_link, &l.shim, &list]
                .iter()
                .filter_map(|p| p.strip_prefix(&l.app).ok())
                .map(Path::to_path_buf),
        );
        let mut failed = None;
        for f in &files {
            if let Err(e) = remove(l, &l.app.join(f)) {
                failed.get_or_insert((f.clone(), e));
            }
        }
        remove_empty_dirs(&l.app, &files);
        match failed {
            None => ui.say(&format!("  지움: {} (실행 파일)", disp(env, &l.app))),
            Some((f, e)) => {
                ok = false;
                ui.say(&format!(
                    "  오류: {} 파일을 지우지 못했습니다: {e}",
                    disp(env, &l.app.join(f))
                ));
            }
        }
        if remove_leftovers_later(l) {
            ui.say("  참고: 쓰고 있는 파일은 잠시 뒤 지웁니다. 편집 창이 열려 있어 폴더가 남으면 창을 닫고 지우세요.");
        }
    }
    ok &= remove_file_reported(ui, env, &l.start_menu, "시작 메뉴 항목");
    if let Some(p) = crate::update::record_path(env) {
        ok &= remove_file_reported(ui, env, &p, "설치 기록");
    }
    // 설치 기록만 있던 폴더면 비었으니 지운다 (기록이 있으면 비어 있지 않아 그대로).
    if let Some(d) = crate::paths::data_dir(env) {
        let _ = fs::remove_dir(d);
    }

    let mut env_var =
        |ui: &mut Ui, name: &str, new: Option<Value>| match user_env::set(name, new.as_ref()) {
            Ok(()) => ui.say(&format!("  지움: 사용자 환경 변수 {name}의 lmp")),
            Err(e) => {
                ok = false;
                ui.say(&format!(
                    "  오류: 사용자 환경 변수 {name}을 고치지 못했습니다: {e}"
                ));
            }
        };
    if let Ok(Some(v)) = user_env::get("VISUAL")
        && is_our_visual(l, &v.text)
    {
        env_var(ui, "VISUAL", None);
    }
    if let Ok(Some(v)) = user_env::get("PATH")
        && let Some(text) = path_without(&v.text, l.shim.parent().unwrap_or(&l.app))
    {
        // 우리 것뿐이었으면 변수째 지운다.
        env_var(
            ui,
            "PATH",
            (!text.is_empty()).then_some(Value { text, ..v }),
        );
    }

    ok &= purge_step(ui, env, o);
    ui.say("");
    if ok {
        ui.say("삭제를 마쳤습니다. 열려 있는 터미널의 VISUAL 값은 새 터미널부터 바뀝니다.");
        0
    } else {
        ui.say("일부를 지우지 못했습니다.");
        1
    }
}

/// 지금 실행 중인 lmp.exe와 DLL을 옮겨 둔 폴더를, 이 프로그램이 끝난 뒤 지운다 (`cmd`가 2초쯤 기다렸다가).
/// 옮겨 둔 폴더와, 비었으면 앱 폴더만 지운다. 나중에 지울 것이 있으면 `true`.
fn remove_leftovers_later(l: &Layout) -> bool {
    let old = l.app.join(format!("{OLD_PREFIX}{}", std::process::id()));
    if !old.exists() {
        let _ = fs::remove_dir(&l.app);
        return false;
    }
    let mut cmd = Command::new("cmd.exe");
    cmd.args([
        "/d",
        "/c",
        "ping -n 3 127.0.0.1 >nul & rd /s /q %LMP_OLD% & rd %LMP_APP%",
    ])
    .env("LMP_OLD", quoted(&old))
    .env("LMP_APP", quoted(&l.app))
    .current_dir(std::env::temp_dir());
    let _ = crate::platform::process::spawn_detached(&mut cmd);
    true
}

/// 따옴표로 감싼 경로 (윈도우 파일 이름에는 `"`가 없다).
fn quoted(p: &Path) -> String {
    format!("\"{}\"", p.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn layout(local: &str) -> Layout {
        let env = |k: &str| {
            let v = match k {
                "USERPROFILE" => r"C:\Users\me",
                "LOCALAPPDATA" => local,
                "APPDATA" => r"C:\Users\me\AppData\Roaming",
                _ => return None,
            };
            Some(OsString::from(v))
        };
        Layout::from_env(&env).unwrap()
    }

    #[test]
    fn layout_paths() {
        let l = layout(r"C:\Users\me\AppData\Local");
        let app = PathBuf::from(r"C:\Users\me\AppData\Local\Programs\lmp");
        assert_eq!(l.bin, app.join(r"bin\lmp.exe"));
        assert_eq!(l.gui_link, app.join(r"bin\lmp-notepad.exe"));
        assert_eq!(l.shim, app.join(r"cmd\lmp.cmd"));
        assert_eq!(
            visual_value(&l),
            "C:/Users/me/AppData/Local/Programs/lmp/bin/lmp-notepad.exe"
        );
        assert!(is_our_visual(&l, &visual_value(&l)));
        assert!(is_our_visual(
            &l,
            r"C:\Users\me\AppData\Local\Programs\lmp\bin\lmp.exe"
        ));
        assert!(!is_our_visual(&l, "code --wait"));
        assert!(!is_our_visual(&l, ""));
    }

    #[test]
    fn manifest_stays_inside() {
        let v = parse_manifest("bin/libgtk-4-1.dll\r\n\n../x\n/abs\nC:/y\nC:z\nshare/a b/c.txt\n");
        let want = ["bin/libgtk-4-1.dll", "share/a b/c.txt"];
        assert_eq!(v, want.map(PathBuf::from));
    }

    #[test]
    fn path_edit() {
        let d = Path::new(r"C:\L\Programs\lmp\cmd");
        let add = |s| path_with(s, d);
        assert_eq!(add("").as_deref(), Some(r"C:\L\Programs\lmp\cmd"));
        assert_eq!(
            add(r"%USERPROFILE%\x;C:\y;").as_deref(),
            Some(r"%USERPROFILE%\x;C:\y;C:\L\Programs\lmp\cmd;")
        );
        assert_eq!(add(r"C:\y").as_deref(), Some(r"C:\y;C:\L\Programs\lmp\cmd"));
        assert_eq!(add(r"C:\y;c:/l/programs/LMP/cmd/"), None);
        let del = |s: &str| path_without(s, d);
        assert_eq!(
            del(r"C:\y;C:\L\Programs\lmp\cmd;D:\z").as_deref(),
            Some(r"C:\y;D:\z")
        );
        assert_eq!(del(r"C:\y"), None);
        // 넣었다 빼면 원래 값 그대로.
        for old in ["", r"C:\y", r"C:\y;", r"C:\y;;", r"C:\y;;D:\z"] {
            let added = add(old).unwrap();
            assert_eq!(del(&added).as_deref(), Some(old));
        }
    }

    /// 묶음에서 설치 → 다시 설치(파일이 줄고, 쓰고 있는 파일이 있음) → 지우기.
    #[test]
    fn bundle_copy_and_remove() {
        let t = std::env::temp_dir().join(format!("lmp-winst-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let l = layout(t.join("local dir").to_str().unwrap());
        let src = t.join("zip");
        let write = |p: &str, d: &str| {
            let p = src.join(p);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, d).unwrap();
        };
        write("bin/lmp.exe", "StartupWMClass=lmp 1");
        write("bin/a.dll", "a1");
        write("share/x/y.txt", "y");
        write(MANIFEST, "bin/a.dll\nshare/x/y.txt\n");
        write("bin/other.dll", "목록에 없음");
        let env = |_: &str| None;
        let (mut out, mut input) = (Vec::new(), io::empty());
        let mut ui = Ui {
            out: &mut out,
            input: &mut input,
            interactive: false,
            yes: false,
        };
        copy_files(&mut ui, &env, &l, &src.join("bin/lmp.exe")).unwrap();
        assert_eq!(fs::read(l.app.join("bin/a.dll")).unwrap(), b"a1");
        assert!(l.app.join("share/x/y.txt").is_file());
        assert!(!l.app.join("bin/other.dll").exists());
        assert!(l.gui_link.is_file() && l.shim.is_file() && is_lmp_binary(&l.bin));

        write("bin/a.dll", "a2");
        write(MANIFEST, "bin/a.dll\n");
        copy_files(&mut ui, &env, &l, &src.join("bin/lmp.exe")).unwrap();
        assert_eq!(fs::read(l.app.join("bin/a.dll")).unwrap(), b"a2");
        assert!(!l.app.join("share").exists());

        move_aside(&l, &l.bin).unwrap();
        assert!(!l.bin.exists());
        clean_old(&l);
        assert_eq!(
            fs::read_dir(&l.app).unwrap().count(),
            3, // bin, cmd, 목록
        );
        fs::remove_dir_all(&t).unwrap();
    }
}
