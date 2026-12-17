//! 사용자 폴더 설치·삭제 (INS-1~5). `lmp --install`, `lmp --uninstall`.
//!
//! 이 모드에서만 터미널에 안내를 출력한다 (INT-8은 편집 모드 규칙).
//! root가 필요 없다. 설치하는 것:
//! - `~/.local/bin/lmp` (지금 실행 파일을 임시 파일 + rename으로 복사, 0755)
//! - `$XDG_DATA_HOME/applications/lmp.desktop` (`Exec`는 설치한 절대 경로)
//! - `$XDG_DATA_HOME/icons/hicolor/scalable/apps/lmp.svg`
//! - `~/.local/bin/lmp-notepad` → `lmp` 상대 심볼릭 링크 (D50: Claude Code가 GUI 에디터로 알아보는 이름)
//! - 원하면 셸 설정에 `VISUAL` 줄 (표식 주석으로 감싸 `--uninstall`이 그 부분만 지운다)
//!
//! 판단은 순수 함수(경로 계산, 표식 블록 추가·삭제, `.desktop` 내용, 버전 비교)로 두고 단위 테스트한다.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::paths::EnvFn;

/// 내장 파일 (WIN-8).
pub const DESKTOP_FILE: &str = include_str!("../data/lmp.desktop");
pub const ICON_SVG: &[u8] = include_bytes!("../data/lmp.svg");

/// 실행 파일이 lmp인지 알아보는 표식. `.desktop` 내용이 실행 파일에 들어 있으므로 그 한 줄을 쓴다.
/// (`~/.local/bin/lmp`가 LAMMPS일 수 있다, D9.)
const BINARY_MARKER: &[u8] = b"StartupWMClass=lmp";

/// INS-5: 최소 GTK 버전. 근거는 docs/DEV.md "설치·배포".
pub const MIN_GTK: (u32, u32, u32) = (4, 14, 0);

pub const BLOCK_BEGIN: &str = "# >>> lmp (Let Me Prompt) >>>";
pub const BLOCK_END: &str = "# <<< lmp (Let Me Prompt) <<<";

/// D50: Claude Code는 `VISUAL` 첫 낱말의 파일 이름에 GUI 에디터 이름(`code`, `subl`, `gedit`, `notepad` 등)이
/// 들어 있을 때만 GUI 에디터로 보고, 편집하는 동안 대화를 그대로 둔 채 "Save and close the editor to continue…"를
/// 보인다. 아니면 터미널 에디터로 보고 화면을 비운 대체 화면으로 바꾼 뒤 에디터를 띄운다 (`lmp`는 이쪽).
/// `notepad`는 파일 경로 하나만 넘겨받는 이름이다 (`code`는 `-g 파일:줄`, `subl`은 `파일:줄`을 받는다).
pub const GUI_LINK_NAME: &str = "lmp-notepad";
/// 링크가 가리키는 곳: 같은 폴더의 `lmp` (상대 경로라 `lmp update`가 바꾼 실행 파일을 그대로 따라간다).
pub const GUI_LINK_TARGET: &str = "lmp";

pub const CENTER_ON: &str = "gsettings set org.gnome.mutter center-new-windows true";
pub const CENTER_OFF: &str = "gsettings set org.gnome.mutter center-new-windows false";

// --- 옵션 ---------------------------------------------------------------------

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Opts {
    pub yes: bool,
    pub no_shell: bool,
    pub no_gnome: bool,
    pub purge: bool,
    /// 숨은 비대화형 모드 (`lmp update`가 교체 뒤 새 실행 파일로 부른다, UPD-4): `.desktop`·아이콘·설치 기록만 다시 쓴다.
    pub refresh: bool,
}

/// 설치·삭제 모드 옵션. 이 모드에서는 모르는 옵션을 오류로 본다 (편집 모드와 달리 사람이 직접 친다).
pub fn parse_opts(args: &[OsString], uninstall: bool) -> Result<Opts, String> {
    let mut o = Opts::default();
    for a in args {
        let s = a.to_string_lossy();
        match s.as_ref() {
            "--install" if !uninstall => {}
            "--uninstall" if uninstall => {}
            "-y" | "--yes" => o.yes = true,
            "--no-shell" => o.no_shell = true,
            "--no-gnome" => o.no_gnome = true,
            "--purge" if uninstall => o.purge = true,
            "--refresh" if !uninstall => o.refresh = true,
            "--purge" => return Err("--purge는 --uninstall과 함께 씁니다".into()),
            _ => return Err(format!("알 수 없는 인자: {s} (lmp --help 참고)")),
        }
    }
    Ok(o)
}

// --- 경로 -----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub home: PathBuf,
    pub bin: PathBuf,
    /// `~/.local/bin/lmp-notepad` (D50).
    pub gui_link: PathBuf,
    pub desktop: PathBuf,
    pub icon: PathBuf,
    pub bashrc: PathBuf,
    pub zshrc: PathBuf,
    pub fish: PathBuf,
}

fn abs_env(env: EnvFn, k: &str) -> Option<PathBuf> {
    env(k).map(PathBuf::from).filter(|p| p.is_absolute())
}

impl Layout {
    pub fn from_env(env: EnvFn) -> Option<Layout> {
        let home = abs_env(env, "HOME")?;
        let data = abs_env(env, "XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
        let config = abs_env(env, "XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let zdot = abs_env(env, "ZDOTDIR").unwrap_or_else(|| home.clone());
        Some(Layout {
            bin: home.join(".local/bin/lmp"),
            gui_link: home.join(".local/bin").join(GUI_LINK_NAME),
            desktop: data.join("applications/lmp.desktop"),
            icon: data.join("icons/hicolor/scalable/apps/lmp.svg"),
            bashrc: home.join(".bashrc"),
            zshrc: zdot.join(".zshrc"),
            fish: config.join("fish/conf.d/lmp.fish"),
            home,
        })
    }

    pub fn shell_file(&self, sh: Shell) -> &Path {
        match sh {
            Shell::Bash => &self.bashrc,
            Shell::Zsh => &self.zshrc,
            Shell::Fish => &self.fish,
        }
    }
}

/// `--purge`가 지우는 폴더 (있는 것만은 호출하는 쪽이 거른다).
pub fn purge_dirs(env: EnvFn) -> Vec<PathBuf> {
    let mut v = Vec::new();
    v.extend(crate::paths::data_dir(env)); // 기록
    v.extend(crate::paths::image_dir(env).and_then(|p| p.parent().map(Path::to_path_buf))); // 이미지 (캐시)
    v.extend(crate::paths::config_file(env).and_then(|p| p.parent().map(Path::to_path_buf))); // 설정
    v.extend(crate::paths::state_dir(env)); // 상태
    v
}

// --- 셸 --------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
}

impl Shell {
    pub const ALL: [Shell; 3] = [Shell::Bash, Shell::Zsh, Shell::Fish];

    /// `$SHELL`의 마지막 이름으로.
    pub fn from_env(env: EnvFn) -> Option<Shell> {
        let s = env("SHELL")?;
        match Path::new(&s).file_name()?.to_str()? {
            "bash" => Some(Shell::Bash),
            "zsh" => Some(Shell::Zsh),
            "fish" => Some(Shell::Fish),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
        }
    }

    /// 셸 설정에 넣을 줄 (INS-3). `~/.local/bin/lmp` 절대 경로 (D9: LAMMPS `lmp`와 겹치지 않게).
    ///
    /// `gui`(D50, `lmp-notepad` 링크가 있음)면 화면이 있을 때만 `VISUAL`을 그 링크로 바꾼다. 화면 판단은
    /// `fallback::has_display`와 같다 (`WAYLAND_DISPLAY`·`DISPLAY` 중 하나라도 비어 있지 않음). 화면이 없으면(SSH)
    /// lmp가 `vi`로 넘기는데(INS-6), Claude Code가 GUI 에디터로 보면 터미널을 넘겨주지 않아(키보드 모드·대체 화면을
    /// 되돌리지 않음) `vi`가 끝난 뒤 Claude Code 화면이 깨지므로 그때는 `lmp` 이름 그대로 둔다.
    /// `gui`가 아니면 예전(v0.1.x)과 같은 한 줄.
    pub fn visual_lines(self, gui: bool) -> Vec<&'static str> {
        let mut v = vec![match self {
            Shell::Bash | Shell::Zsh => "export VISUAL=\"$HOME/.local/bin/lmp\"",
            Shell::Fish => "set -gx VISUAL \"$HOME/.local/bin/lmp\"",
        }];
        if gui {
            v.push(GUI_COMMENT);
            v.push(match self {
                Shell::Bash | Shell::Zsh => {
                    "if [ -n \"$WAYLAND_DISPLAY$DISPLAY\" ]; then VISUAL=\"$HOME/.local/bin/lmp-notepad\"; fi"
                }
                Shell::Fish => {
                    "if test -n \"$WAYLAND_DISPLAY$DISPLAY\"; set -gx VISUAL \"$HOME/.local/bin/lmp-notepad\"; end"
                }
            });
        }
        v
    }

    /// Claude Code·Codex에서만 쓰는 예시. Claude Code는 `visual_lines`와 같은 기준으로 `lmp-notepad`를 쓴다
    /// (Codex는 에디터 이름을 보지 않는다).
    pub fn alias_lines(self, gui: bool) -> [&'static str; 2] {
        match (self, gui) {
            (Shell::Bash | Shell::Zsh, true) => [
                "if [ -n \"$WAYLAND_DISPLAY$DISPLAY\" ]; then alias claude='VISUAL=\"$HOME/.local/bin/lmp-notepad\" claude'; \
                 else alias claude='VISUAL=\"$HOME/.local/bin/lmp\" claude'; fi",
                "alias codex='VISUAL=\"$HOME/.local/bin/lmp\" codex'",
            ],
            (Shell::Bash | Shell::Zsh, false) => [
                "alias claude='VISUAL=\"$HOME/.local/bin/lmp\" claude'",
                "alias codex='VISUAL=\"$HOME/.local/bin/lmp\" codex'",
            ],
            (Shell::Fish, true) => [
                "function claude; if test -n \"$WAYLAND_DISPLAY$DISPLAY\"; VISUAL=$HOME/.local/bin/lmp-notepad command claude $argv; \
                 else; VISUAL=$HOME/.local/bin/lmp command claude $argv; end; end",
                "function codex; VISUAL=$HOME/.local/bin/lmp command codex $argv; end",
            ],
            (Shell::Fish, false) => [
                "function claude; VISUAL=$HOME/.local/bin/lmp command claude $argv; end",
                "function codex; VISUAL=$HOME/.local/bin/lmp command codex $argv; end",
            ],
        }
    }

    pub fn block(self, gui: bool) -> String {
        let mut s = format!("{BLOCK_BEGIN}\n");
        for l in self.visual_lines(gui) {
            s.push_str(l);
            s.push('\n');
        }
        s.push_str(BLOCK_END);
        s.push('\n');
        s
    }

    /// 표식 사이가 이 버전이 넣는 줄(어느 쪽이든)과 같은가. 같으면 `lmp --install`이 바꿔도 되는 블록이다
    /// (사용자가 손으로 고친 블록은 건드리지 않는다).
    pub fn is_known_body(self, body: &[String]) -> bool {
        [false, true]
            .iter()
            .any(|&g| body.iter().map(String::as_str).eq(self.visual_lines(g)))
    }
}

/// 블록 안 설명 줄 (D50). 셸 설정을 연 사용자가 `lmp-notepad`가 무엇인지 알 수 있게.
const GUI_COMMENT: &str = "# 화면이 있으면 lmp-notepad: Claude Code가 GUI 에디터로 보고 편집하는 동안 대화를 가리지 않는 이름";

/// 표식 블록이 있는가.
pub fn has_block(text: &str) -> bool {
    text.lines().any(|l| l == BLOCK_BEGIN)
}

/// 첫 블록의 표식 사이 줄들 (줄 끝 `\r`은 뺀다). 블록이 없거나 끝 표식이 없으면 `None`.
pub fn block_body(text: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    let start = lines.iter().position(|l| *l == BLOCK_BEGIN)?;
    let len = lines[start + 1..].iter().position(|l| *l == BLOCK_END)?;
    Some(
        lines[start + 1..start + 1 + len]
            .iter()
            .map(|s| s.to_string())
            .collect(),
    )
}

/// 첫 블록(시작 표식 ~ 끝 표식)을 그 자리에서 `block`으로 바꾼 내용. 뒤에 블록이 더 있으면(손으로 복사)
/// 그것들은 지운다 (뒤의 예전 줄이 바꾼 줄을 다시 덮지 않게). 블록이 없거나 끝 표식이 없으면 `None`.
pub fn replace_block(text: &str, block: &str) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let bare = |l: &str| l.trim_end_matches('\n').trim_end_matches('\r').to_string();
    let start = lines.iter().position(|l| bare(l) == BLOCK_BEGIN)?;
    let end = start + lines[start..].iter().position(|l| bare(l) == BLOCK_END)?;
    let mut out: String = lines[..start].concat();
    out.push_str(block);
    let rest = lines[end + 1..].concat();
    out.push_str(&remove_block(&rest).unwrap_or(rest));
    Some(out)
}

/// 블록 밖에서 `VISUAL`을 정하는 줄이 있는가 (안내용).
pub fn other_visual_lines(text: &str) -> Vec<String> {
    let mut inside = false;
    let mut out = Vec::new();
    for l in text.lines() {
        if l == BLOCK_BEGIN {
            inside = true;
        } else if l == BLOCK_END {
            inside = false;
        } else if !inside {
            let t = l.trim_start();
            if !t.starts_with('#')
                && (t.contains("VISUAL=") || t.contains("VISUAL ") && t.starts_with("set "))
            {
                out.push(l.to_string());
            }
        }
    }
    out
}

/// 블록을 끝에 붙인 내용. 이미 있으면 `None`.
pub fn add_block(text: &str, block: &str) -> Option<String> {
    if has_block(text) {
        return None;
    }
    let mut s = text.to_string();
    if !s.is_empty() {
        if !s.ends_with('\n') {
            s.push('\n');
        }
        s.push('\n');
    }
    s.push_str(block);
    Some(s)
}

/// 블록(시작 표식 ~ 끝 표식)과 그 앞에 붙였던 빈 줄 하나를 지운 내용.
/// 블록이 없거나 끝 표식이 없으면(누가 고쳤음) `None`: 아무것도 지우지 않는다.
pub fn remove_block(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let bare = |l: &str| l.trim_end_matches('\n').trim_end_matches('\r').to_string();
    let start = lines.iter().position(|l| bare(l) == BLOCK_BEGIN)?;
    let end = start + lines[start..].iter().position(|l| bare(l) == BLOCK_END)?;
    let mut from = start;
    if from > 0 && bare(lines[from - 1]).is_empty() {
        from -= 1;
    }
    let mut out: String = lines[..from].concat();
    out.push_str(&lines[end + 1..].concat());
    // 블록이 두 개 이상이면(손으로 복사) 나머지도 지운다.
    if has_block(&out) {
        return remove_block(&out).or(Some(out));
    }
    Some(out)
}

// --- .desktop ------------------------------------------------------------------

/// `.desktop` `Exec` 값으로 쓸 실행 파일 경로 (Desktop Entry 명세의 인용 규칙).
pub fn desktop_exec_arg(p: &Path) -> String {
    let s = p.to_string_lossy();
    let reserved = |c: char| " \t\n\"'\\><~|&;$*?#()`".contains(c);
    let mut out = String::new();
    if s.chars().any(reserved) {
        // 큰따옴표 안에서 " ` $ \ 는 백슬래시로, 그리고 문자열 값이라 백슬래시를 한 번 더.
        out.push('"');
        for c in s.chars() {
            match c {
                '"' | '`' | '$' => {
                    out.push_str("\\\\");
                    out.push(c);
                }
                '\\' => out.push_str("\\\\\\\\"),
                '%' => out.push_str("%%"),
                _ => out.push(c),
            }
        }
        out.push('"');
    } else {
        out = s.replace('%', "%%");
    }
    out
}

/// 설치할 `.desktop` 내용: `Exec`를 설치한 절대 경로로 (WIN-8: `lmp --settings`).
pub fn desktop_contents(exec: &Path) -> String {
    let mut out = String::new();
    for l in DESKTOP_FILE.lines() {
        if let Some(rest) = l.strip_prefix("Exec=") {
            let args = rest.split_once(' ').map(|(_, a)| a).unwrap_or("");
            out.push_str("Exec=");
            out.push_str(&desktop_exec_arg(exec));
            if !args.is_empty() {
                out.push(' ');
                out.push_str(args);
            }
        } else {
            out.push_str(l);
        }
        out.push('\n');
    }
    out
}

// --- GTK 버전 (INS-5) ----------------------------------------------------------

pub fn version_ok(have: (u32, u32, u32), min: (u32, u32, u32)) -> bool {
    have >= min
}

pub fn runtime_gtk() -> (u32, u32, u32) {
    (
        gtk::major_version(),
        gtk::minor_version(),
        gtk::micro_version(),
    )
}

// --- GNOME (INS-2) ---------------------------------------------------------------

pub fn is_gnome(env: EnvFn) -> bool {
    env("XDG_CURRENT_DESKTOP")
        .and_then(|v| v.into_string().ok())
        .is_some_and(|v| v.split(':').any(|d| d.eq_ignore_ascii_case("gnome")))
}

/// `gsettings get` 결과: `Some(true|false)`, 알 수 없으면 `None`.
pub fn parse_bool_output(s: &str) -> Option<bool> {
    match s.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn gsettings(args: &[&str]) -> Result<String, String> {
    match std::process::Command::new("gsettings")
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
    {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).into_owned()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

// --- 파일 쓰기 --------------------------------------------------------------------

/// 같은 폴더의 임시 파일에 쓰고 rename (원자적).
/// 임시 파일은 새로 만들 때만 연다 (O_EXCL·O_NOFOLLOW, 처음엔 0600, 다 쓴 뒤 `mode`): 미리 놓아 둔
/// 파일·링크를 따라 쓰지 않는다 (D36).
pub(crate) fn write_atomic(path: &Path, data: &[u8], mode: u32) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("상위 폴더 없음"))?;
    fs::create_dir_all(dir)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut attempt = 0u32;
    let (tmp, mut f) = loop {
        let tmp = dir.join(format!(".{name}.lmp-tmp.{}.{attempt}", std::process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&tmp)
        {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && attempt < 16 => attempt += 1,
            Err(e) => return Err(e),
        }
    };
    let res = (|| {
        f.write_all(data)?;
        f.set_permissions(fs::Permissions::from_mode(mode))?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    drop(f);
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// 셸 설정 파일 고치기 (INS-3·4, D36). 권한을 유지한다 (기존 파일이 있으면 그 모드).
/// - 심볼릭 링크(stow 등 dotfile 관리 도구)면 링크는 그대로 두고 링크가 가리키는 실제 파일을 고친다.
///   끊긴 링크면 고치지 않는다 (링크를 일반 파일로 바꾸지 않게).
/// - 하드 링크가 있는 파일(nlink > 1)은 inode를 바꾸지 않게 제자리에 덮어쓴다 (실패하면 원래 바이트로 되돌림).
/// - 그 밖에는 임시 파일 + rename.
fn rewrite_keep_mode(path: &Path, text: &str) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let real = match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => fs::canonicalize(path).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "심볼릭 링크가 가리키는 파일이 없습니다 (링크는 그대로 둡니다)",
                )
            } else {
                e
            }
        })?,
        _ => path.to_path_buf(),
    };
    match fs::metadata(&real) {
        Ok(m) if !m.is_file() => Err(io::Error::other("일반 파일이 아닙니다")),
        Ok(m) if m.nlink() > 1 => {
            let orig = fs::read(&real)?;
            crate::document::write_in_place(&real, text.as_bytes(), Some(&orig))
                .map_err(|e| e.error)
        }
        Ok(m) => write_atomic(&real, text.as_bytes(), m.permissions().mode() & 0o7777),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            write_atomic(&real, text.as_bytes(), 0o644)
        }
        Err(e) => Err(e),
    }
}

pub(crate) fn is_lmp_binary(path: &Path) -> bool {
    fs::read(path).is_ok_and(|b| is_lmp_bytes(&b))
}

/// 실행 파일 내용에 lmp 표식이 있는가 (D29의 판별, `lmp update`도 쓴다).
pub(crate) fn is_lmp_bytes(b: &[u8]) -> bool {
    b.windows(BINARY_MARKER.len()).any(|w| w == BINARY_MARKER)
}

pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// D50: `~/.local/bin/lmp-notepad` 자리의 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiLink {
    /// 설치가 만든 링크 (`lmp` 또는 `~/.local/bin/lmp`를 가리킴). 가리키는 곳이 없어도 (삭제 뒤 등).
    Ours,
    /// 아무것도 없음.
    Missing,
    /// 다른 파일·다른 곳을 가리키는 링크. 건드리지 않는다.
    Other,
}

pub fn gui_link_state(l: &Layout) -> GuiLink {
    match fs::symlink_metadata(&l.gui_link) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => GuiLink::Missing,
        Ok(m) if m.file_type().is_symlink() => match fs::read_link(&l.gui_link) {
            Ok(t) if t == Path::new(GUI_LINK_TARGET) || t == l.bin => GuiLink::Ours,
            _ => GuiLink::Other,
        },
        _ => GuiLink::Other,
    }
}

/// 링크가 없으면 만든다. 쓸 수 있는 링크(설치가 만든 것)가 있으면 `Ok(true)`, 다른 파일이 있어 두었으면 `Ok(false)`.
pub fn ensure_gui_link(l: &Layout) -> io::Result<bool> {
    match gui_link_state(l) {
        GuiLink::Ours => Ok(true),
        GuiLink::Other => Ok(false),
        GuiLink::Missing => {
            std::os::unix::fs::symlink(GUI_LINK_TARGET, &l.gui_link)?;
            Ok(true)
        }
    }
}

/// 설치 모드에서 링크를 맞추고 한 줄로 알린다. `VISUAL`에 링크를 써도 되면 `true`.
/// 만들다 실패하면 `failed`를 세운다 (다른 파일이 있어 둔 것은 실패가 아님).
fn gui_link_step(ui: &mut Ui, env: EnvFn, l: &Layout, failed: &mut bool) -> bool {
    let link = disp(env, &l.gui_link);
    match ensure_gui_link(l) {
        Ok(true) => {
            ui.say(&format!(
                "  Claude Code용 링크: {link} → {GUI_LINK_TARGET} (Claude Code가 GUI 에디터로 알아보는 이름)"
            ));
            true
        }
        Ok(false) => {
            ui.say(&format!(
                "  참고: {link}에 Let Me Prompt가 만들지 않은 파일이 있어 두었습니다. VISUAL은 lmp 그대로 씁니다 \
                 (Claude Code에서 편집하는 동안 대화가 가려집니다)."
            ));
            false
        }
        Err(e) => {
            *failed = true;
            ui.say(&format!("  오류: 링크 {link}를 만들지 못했습니다: {e}"));
            false
        }
    }
}

// --- 대화 ---------------------------------------------------------------------------

pub(crate) struct Ui<'a> {
    pub(crate) out: &'a mut dyn Write,
    pub(crate) input: &'a mut dyn BufRead,
    pub(crate) interactive: bool,
    pub(crate) yes: bool,
}

impl Ui<'_> {
    pub(crate) fn say(&mut self, s: &str) {
        let _ = writeln!(self.out, "{s}");
    }

    /// y/N 질문 (기본 아니요). `--yes`면 예, 터미널이 아니면 묻지 않고 아니요.
    pub(crate) fn ask(&mut self, q: &str) -> bool {
        if self.yes {
            self.say(&format!("{q} [y/N] y (--yes)"));
            return true;
        }
        if !self.interactive {
            self.say(&format!(
                "{q} → 묻지 않음 (표준 입력이 터미널이 아님): 아니요"
            ));
            return false;
        }
        let _ = write!(self.out, "{q} [y/N] ");
        let _ = self.out.flush();
        let mut line = String::new();
        if self.input.read_line(&mut line).unwrap_or(0) == 0 {
            let _ = writeln!(self.out);
            return false;
        }
        matches!(
            line.trim().to_lowercase().as_str(),
            "y" | "yes" | "예" | "네" | "ㅛ"
        )
    }
}

pub(crate) fn stdin_is_tty() -> bool {
    // SAFETY: isatty는 fd만 본다.
    unsafe { libc::isatty(0) == 1 }
}

/// `lmp --install` / `lmp --uninstall` 진입점. 종료 코드를 돌려준다.
pub fn main(args: &[OsString], uninstall: bool) -> i32 {
    let opts = match parse_opts(args, uninstall) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("lmp: {e}");
            return 2;
        }
    };
    let env = crate::paths::real_env;
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut ui = Ui {
        out: &mut out,
        input: &mut input,
        interactive: stdin_is_tty(),
        yes: opts.yes,
    };
    let Some(layout) = Layout::from_env(&env) else {
        eprintln!("lmp: HOME이 없거나 절대 경로가 아닙니다");
        return 1;
    };
    if uninstall {
        run_uninstall(&mut ui, &env, &layout, &opts)
    } else if opts.refresh {
        run_refresh(&mut ui, &env, &layout)
    } else {
        run_install(&mut ui, &env, &layout, &opts)
    }
}

fn disp(env: EnvFn, p: &Path) -> String {
    crate::paths::display(env, p)
}

fn run_install(ui: &mut Ui, env: EnvFn, l: &Layout, o: &Opts) -> i32 {
    ui.say(&format!("Let Me Prompt {} 설치", env!("CARGO_PKG_VERSION")));
    let mut failed = false;

    // INS-5: GTK 버전.
    let gtk = runtime_gtk();
    if version_ok(gtk, MIN_GTK) {
        ui.say(&format!(
            "  GTK {}.{}.{} (최소 {}.{})",
            gtk.0, gtk.1, gtk.2, MIN_GTK.0, MIN_GTK.1
        ));
    } else {
        ui.say(&format!(
            "  경고: 시스템 GTK가 {}.{}.{}입니다. Let Me Prompt는 GTK {}.{} 이상이 필요합니다. \
             배포판을 올리거나 GTK를 업데이트하세요.",
            gtk.0, gtk.1, gtk.2, MIN_GTK.0, MIN_GTK.1
        ));
    }

    // INS-1: 실행 파일.
    let exe = std::env::current_exe().ok();
    match exe {
        Some(ref exe) if same_file(exe, &l.bin) => ui.say(&format!(
            "  실행 파일: {} (이미 이 위치에서 실행 중이라 복사하지 않음)",
            disp(env, &l.bin)
        )),
        Some(ref exe) => {
            if l.bin.exists() && !is_lmp_binary(&l.bin) {
                ui.say(&format!(
                    "  오류: {}에 Let Me Prompt가 아닌 다른 프로그램이 있습니다 (LAMMPS의 lmp일 수 있음). \
                     덮어쓰지 않습니다. 그 파일을 옮긴 뒤 다시 실행하세요.",
                    disp(env, &l.bin)
                ));
                return 1;
            }
            match fs::read(exe).and_then(|b| write_atomic(&l.bin, &b, 0o755)) {
                Ok(()) => ui.say(&format!("  실행 파일: {}", disp(env, &l.bin))),
                Err(e) => {
                    ui.say(&format!(
                        "  오류: 실행 파일을 {}에 복사하지 못했습니다: {e}",
                        disp(env, &l.bin)
                    ));
                    return 1;
                }
            }
        }
        None => {
            ui.say("  오류: 지금 실행 파일 위치를 알 수 없습니다");
            return 1;
        }
    }

    // D50: Claude Code가 GUI 에디터로 알아보는 이름의 링크.
    let gui = gui_link_step(ui, env, l, &mut failed);
    // 앱 목록 항목과 아이콘 (WIN-8).
    failed |= !write_desktop_icon(ui, env, l);
    // UPD-2: 설치 방식·버전·경로 (lmp update가 읽는다). 못 써도 설치는 된 것이라 알리기만.
    write_record(ui, env, l, false);

    // PATH 안내 (VISUAL은 절대 경로라 PATH와 상관없다).
    let bin_dir = l.bin.parent().unwrap_or(Path::new("/"));
    let in_path = env("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d == bin_dir));
    if !in_path {
        ui.say(&format!(
            "  참고: {} 폴더가 PATH에 없습니다. `lmp`로 바로 실행하려면 PATH에 넣으세요 (VISUAL은 절대 경로라 상관없음).",
            disp(env, bin_dir)
        ));
    }

    // INS-2: GNOME center-new-windows. D29: 화면이 없으면(SSH 등) 세션 D-Bus가 없을 수 있어
    // gsettings를 묻지도 실행하지도 않고 한 줄만 알린다.
    if !o.no_gnome && !crate::fallback::has_display(env) {
        ui.say("");
        ui.say(&format!(
            "화면이 없어(WAYLAND_DISPLAY·DISPLAY 없음) GNOME 창 배치 확인을 건너뜁니다. GNOME이면 그래픽 세션에서: {CENTER_ON}"
        ));
    } else if !o.no_gnome && is_gnome(env) {
        ui.say("");
        ui.say("GNOME 창 배치 (org.gnome.mutter center-new-windows)");
        match gsettings(&["get", "org.gnome.mutter", "center-new-windows"]) {
            Ok(s) => match parse_bool_output(&s) {
                Some(true) => ui.say("  켜져 있음: 새 창이 화면 가운데에 뜹니다."),
                Some(false) => {
                    ui.say(
                        "  꺼져 있음: Let Me Prompt 창이 화면 가운데가 아닌 곳에 뜰 수 있습니다.",
                    );
                    ui.say("  이 설정은 모든 앱의 새 창에 적용되는 GNOME 전역 설정입니다.");
                    if ui.ask("  켤까요?") {
                        match gsettings(&["set", "org.gnome.mutter", "center-new-windows", "true"])
                        {
                            Ok(_) => ui.say(&format!("  켰습니다. 되돌리려면: {CENTER_OFF}")),
                            Err(e) => {
                                ui.say(&format!("  켜지 못했습니다: {e}"));
                                ui.say(&format!("  직접: {CENTER_ON}"));
                            }
                        }
                    } else {
                        ui.say(&format!("  바꾸지 않았습니다. 나중에 켜려면: {CENTER_ON}"));
                    }
                }
                None => ui.say(&format!("  값을 알 수 없습니다 ({}).", s.trim())),
            },
            Err(e) => ui.say(&format!(
                "  확인하지 못했습니다 (gsettings: {e}). 켜려면: {CENTER_ON}"
            )),
        }
    }

    // INS-3: 에디터 등록.
    ui.say("");
    ui.say("에디터 등록 (VISUAL)");
    let shell = Shell::from_env(env);
    ui.say("  Claude Code·Codex는 VISUAL → EDITOR 순서로 에디터를 찾습니다. 셸 설정에 넣을 줄:");
    match shell {
        Some(sh) => {
            for line in sh.visual_lines(gui) {
                ui.say(&format!("    {line}"));
            }
        }
        None => {
            for sh in Shell::ALL {
                ui.say(&format!("    {}:", sh.name()));
                for line in sh.visual_lines(gui) {
                    ui.say(&format!("      {line}"));
                }
            }
        }
    }
    if gui {
        ui.say(&format!(
            "  화면이 있을 때만 {GUI_LINK_NAME} 링크를 씁니다. lmp 이름 그대로면 Claude Code가 터미널 에디터로 보고"
        ));
        ui.say("  창을 닫을 때까지 대화 화면을 비웁니다. 화면이 없으면(SSH) 대체 에디터가 터미널을 써야 하므로 lmp 그대로 둡니다.");
    }
    ui.say("  VISUAL은 git 커밋 메시지 등 다른 프로그램도 씁니다. Claude Code·Codex에서만 쓰려면 VISUAL 대신 별칭을:");
    for a in shell.unwrap_or(Shell::Bash).alias_lines(gui) {
        ui.say(&format!("    {a}"));
    }
    ui.say("  (`lmp` 대신 절대 경로를 씁니다: 분자동역학 프로그램 LAMMPS의 실행 파일도 이름이 lmp입니다.)");

    if o.no_shell {
        ui.say("  셸 설정은 건드리지 않았습니다 (--no-shell).");
    } else if let Some(sh) = shell {
        let file = l.shell_file(sh);
        let text = match fs::read_to_string(file) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                ui.say(&format!(
                    "  {} 파일을 읽지 못했습니다: {e}",
                    disp(env, file)
                ));
                return 1;
            }
        };
        let want = sh.block(gui);
        if has_block(&text) {
            match block_body(&text) {
                Some(body) if body.iter().map(String::as_str).eq(sh.visual_lines(gui)) => {
                    ui.say(&format!(
                        "  {}에 이미 있습니다. 건너뜁니다.",
                        disp(env, file)
                    ));
                }
                // 예전 버전이 넣은 줄 (D50 전의 한 줄 등): 같은 질문으로 바꾼다.
                Some(body) if sh.is_known_body(&body) => {
                    ui.say(&format!(
                        "  {}의 lmp 줄이 지금 넣을 줄과 다릅니다 (예전 버전이 넣은 줄).",
                        disp(env, file)
                    ));
                    if ui.ask(&format!("  {}의 VISUAL 줄을 바꿀까요?", disp(env, file))) {
                        let new = replace_block(&text, &want).unwrap_or(text);
                        match rewrite_keep_mode(file, &new) {
                            Ok(()) => ui.say("  바꿨습니다. 새 터미널부터 적용됩니다."),
                            Err(e) => {
                                failed = true;
                                ui.say(&format!("  바꾸지 못했습니다: {e}"));
                            }
                        }
                    } else {
                        ui.say("  바꾸지 않았습니다. 표식 사이를 위 줄로 직접 바꾸세요.");
                    }
                }
                Some(_) => ui.say(&format!(
                    "  {}의 lmp 표식 사이를 직접 고친 것 같아 건드리지 않습니다. 위 줄과 비교해 보세요.",
                    disp(env, file)
                )),
                None => ui.say(&format!(
                    "  {}의 lmp 표식이 짝이 맞지 않아 건드리지 않습니다. 위 줄과 비교해 보세요.",
                    disp(env, file)
                )),
            }
        } else {
            for other in other_visual_lines(&text) {
                ui.say(&format!(
                    "  참고: {}에 VISUAL을 정하는 다른 줄이 있습니다: {other}",
                    disp(env, file)
                ));
            }
            if ui.ask(&format!("  {}에 VISUAL 줄을 추가할까요?", disp(env, file))) {
                let new = add_block(&text, &want).unwrap_or(text);
                match rewrite_keep_mode(file, &new) {
                    Ok(()) => ui.say("  추가했습니다. 새 터미널부터 적용됩니다 (lmp --uninstall이 이 부분만 지웁니다)."),
                    Err(e) => {
                        failed = true;
                        ui.say(&format!("  추가하지 못했습니다: {e}"));
                    }
                }
            } else {
                ui.say("  추가하지 않았습니다. 위 줄을 직접 넣으세요.");
            }
        }
    } else {
        ui.say(
            "  쓰는 셸을 알 수 없어(SHELL) 설정 파일은 건드리지 않았습니다. 위 줄을 직접 넣으세요.",
        );
    }

    ui.say("");
    if failed {
        ui.say("일부를 설치하지 못했습니다.");
        1
    } else {
        ui.say("설치를 마쳤습니다. 앱 목록의 Let Me Prompt 아이콘은 설정 창을 엽니다.");
        0
    }
}

/// `.desktop`·아이콘을 이 실행 파일에 든 것으로 쓴다. 모두 썼으면 `true`.
pub(crate) fn write_desktop_icon(ui: &mut Ui, env: EnvFn, l: &Layout) -> bool {
    let mut ok = true;
    for (path, data, what) in [
        (
            &l.desktop,
            desktop_contents(&l.bin).into_bytes(),
            "앱 목록 항목",
        ),
        (&l.icon, ICON_SVG.to_vec(), "아이콘"),
    ] {
        match write_atomic(path, &data, 0o644) {
            Ok(()) => ui.say(&format!("  {what}: {}", disp(env, path))),
            Err(e) => {
                ok = false;
                ui.say(&format!(
                    "  오류: {what} 파일을 쓰지 못했습니다 ({}): {e}",
                    disp(env, path)
                ));
            }
        }
    }
    ok
}

/// UPD-2: `$XDG_DATA_HOME/lmp/install.toml`에 설치 방식·버전·설치 경로. 방식은 이 실행 파일의 빌드 방식,
/// `keep_method`(갱신 모드)면 이미 있는 기록의 방식을 그대로 둔다 (D42 ⑧: 업데이트가 방식을 바꾸지 않음).
fn write_record(ui: &mut Ui, env: EnvFn, l: &Layout, keep_method: bool) {
    use crate::update;
    let Some(p) = update::record_path(env) else {
        return;
    };
    let method = keep_method
        .then(|| update::read_record(env).and_then(|r| r.method))
        .flatten()
        .unwrap_or_else(update::build_method);
    let text = update::record_contents(method, env!("CARGO_PKG_VERSION"), &l.bin);
    match update::write_private(&p, text.as_bytes(), 0o644) {
        Ok(()) => ui.say(&format!(
            "  설치 기록: {} (방식 {}, lmp update가 씁니다)",
            disp(env, &p),
            method.as_str()
        )),
        Err(e) => ui.say(&format!(
            "  참고: 설치 기록을 남기지 못했습니다 ({}): {e}",
            disp(env, &p)
        )),
    }
}

/// `lmp --install --refresh` (숨은 비대화형 모드, UPD-4): `lmp update`가 교체한 새 실행 파일로 부른다.
/// `.desktop`·아이콘·설치 기록을 다시 쓰고 (기록의 방식은 그대로), `lmp-notepad` 링크가 없으면 만든다 (D50).
/// 실행 파일 복사·셸 설정·gsettings는 건드리지 않는다: 셸 설정에 예전 줄이 있으면 `lmp --install`을 안내만 한다.
fn run_refresh(ui: &mut Ui, env: EnvFn, l: &Layout) -> i32 {
    ui.say(&format!(
        "Let Me Prompt {} 앱 목록 항목·아이콘 갱신",
        env!("CARGO_PKG_VERSION")
    ));
    let ok = write_desktop_icon(ui, env, l);
    write_record(ui, env, l, true);
    let gui = match gui_link_state(l) {
        GuiLink::Ours => true,
        GuiLink::Other => false,
        GuiLink::Missing => match ensure_gui_link(l) {
            Ok(made) => {
                ui.say(&format!(
                    "  Claude Code용 링크: {} → {GUI_LINK_TARGET}",
                    disp(env, &l.gui_link)
                ));
                made
            }
            Err(e) => {
                ui.say(&format!(
                    "  참고: 링크 {}를 만들지 못했습니다: {e}",
                    disp(env, &l.gui_link)
                ));
                false
            }
        },
    };
    if gui {
        for sh in Shell::ALL {
            let file = l.shell_file(sh);
            let Some(body) = fs::read_to_string(file).ok().and_then(|t| block_body(&t)) else {
                continue;
            };
            if sh.is_known_body(&body) && !body.iter().map(String::as_str).eq(sh.visual_lines(true))
            {
                ui.say(&format!(
                    "  참고: {}의 VISUAL 줄이 예전 것입니다. `lmp --install`을 다시 실행해 바꾸면 \
                     Claude Code에서 편집하는 동안 대화가 가려지지 않습니다.",
                    disp(env, file)
                ));
            }
        }
    }
    if ok { 0 } else { 1 }
}

fn remove_file_reported(ui: &mut Ui, env: EnvFn, p: &Path, what: &str) -> bool {
    match fs::remove_file(p) {
        Ok(()) => {
            ui.say(&format!("  지움: {} ({what})", disp(env, p)));
            true
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => true,
        Err(e) => {
            ui.say(&format!(
                "  오류: {} 파일을 지우지 못했습니다: {e}",
                disp(env, p)
            ));
            false
        }
    }
}

fn run_uninstall(ui: &mut Ui, env: EnvFn, l: &Layout, o: &Opts) -> i32 {
    ui.say("Let Me Prompt 삭제");
    let mut ok = true;

    if l.bin.exists() && !is_lmp_binary(&l.bin) {
        ui.say(&format!(
            "  {} 파일은 Let Me Prompt가 아니라서 두었습니다.",
            disp(env, &l.bin)
        ));
    } else {
        ok &= remove_file_reported(ui, env, &l.bin, "실행 파일");
    }
    // D50: 설치가 만든 링크만 (다른 파일은 그대로).
    match gui_link_state(l) {
        GuiLink::Ours => ok &= remove_file_reported(ui, env, &l.gui_link, "Claude Code용 링크"),
        GuiLink::Other => ui.say(&format!(
            "  {} 파일은 Let Me Prompt가 만든 링크가 아니라서 두었습니다.",
            disp(env, &l.gui_link)
        )),
        GuiLink::Missing => {}
    }
    let desktop_ours = fs::read_to_string(&l.desktop)
        .map(|t| t.contains("StartupWMClass=lmp"))
        .unwrap_or(true);
    if desktop_ours {
        ok &= remove_file_reported(ui, env, &l.desktop, "앱 목록 항목");
    } else {
        ui.say(&format!(
            "  {} 파일은 Let Me Prompt가 설치한 것이 아니라서 두었습니다.",
            disp(env, &l.desktop)
        ));
    }
    ok &= remove_file_reported(ui, env, &l.icon, "아이콘");
    // UPD-2·4: 설치 기록과 되돌리기용 이전 실행 파일 (기록·설정과 달리 설치가 만든 것).
    if let Some(p) = crate::update::record_path(env) {
        ok &= remove_file_reported(ui, env, &p, "설치 기록");
    }
    if let Some(p) = crate::update::prev_path(env) {
        ok &= remove_file_reported(ui, env, &p, "업데이트 전 실행 파일");
    }
    // 그 둘만 있던 폴더면 비었으니 지운다 (기록이 있으면 비어 있지 않아 그대로).
    if let Some(d) = crate::paths::data_dir(env) {
        let _ = fs::remove_dir(d);
    }

    // INS-3이 넣은 줄 (표식 사이)만.
    for sh in Shell::ALL {
        let file = l.shell_file(sh);
        let Ok(text) = fs::read_to_string(file) else {
            continue;
        };
        if !has_block(&text) {
            continue;
        }
        match remove_block(&text) {
            Some(new) => {
                let res = if sh == Shell::Fish && new.trim().is_empty() {
                    fs::remove_file(file)
                } else {
                    rewrite_keep_mode(file, &new)
                };
                match res {
                    Ok(()) => ui.say(&format!("  지움: {}의 VISUAL 줄", disp(env, file))),
                    Err(e) => {
                        ok = false;
                        ui.say(&format!(
                            "  오류: {} 파일을 고치지 못했습니다: {e}",
                            disp(env, file)
                        ));
                    }
                }
            }
            None => {
                ok = false;
                ui.say(&format!(
                    "  {}의 lmp 표식이 짝이 맞지 않아 건드리지 않았습니다. 직접 지우세요.",
                    disp(env, file)
                ));
            }
        }
    }

    if !o.no_gnome {
        ui.say(&format!(
            "  GNOME center-new-windows는 그대로 둡니다. 설치할 때 켰다면, 되돌리는 명령: {CENTER_OFF}"
        ));
    }

    let dirs: Vec<PathBuf> = purge_dirs(env).into_iter().filter(|d| d.exists()).collect();
    if o.purge {
        if dirs.is_empty() {
            ui.say("  지울 기록·이미지·설정·상태 폴더가 없습니다.");
        } else {
            ui.say("  --purge: 다음 폴더를 통째로 지웁니다 (기록·이미지·설정·상태):");
            for d in &dirs {
                ui.say(&format!("    {}", disp(env, d)));
            }
            if ui.ask("  지울까요?") {
                for d in &dirs {
                    match fs::remove_dir_all(d) {
                        Ok(()) => ui.say(&format!("  지움: {}", disp(env, d))),
                        Err(e) => {
                            ok = false;
                            ui.say(&format!(
                                "  오류: {} 폴더를 지우지 못했습니다: {e}",
                                disp(env, d)
                            ));
                        }
                    }
                }
            } else {
                ui.say("  폴더는 지우지 않았습니다.");
            }
        }
    } else if !dirs.is_empty() {
        ui.say("  기록·이미지·설정은 남겨 두었습니다. 함께 지우려면: lmp --uninstall --purge");
        for d in &dirs {
            ui.say(&format!("    {}", disp(env, d)));
        }
    }

    ui.say("");
    if ok {
        ui.say("삭제를 마쳤습니다. 열려 있는 터미널의 VISUAL 값은 새 터미널부터 바뀝니다.");
        0
    } else {
        ui.say("일부를 지우지 못했습니다.");
        1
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

    #[test]
    fn layout_default_and_xdg() {
        let l = Layout::from_env(&env_of(&[("HOME", "/h")])).unwrap();
        assert_eq!(l.bin, PathBuf::from("/h/.local/bin/lmp"));
        assert_eq!(l.gui_link, PathBuf::from("/h/.local/bin/lmp-notepad"));
        assert_eq!(
            l.desktop,
            PathBuf::from("/h/.local/share/applications/lmp.desktop")
        );
        assert_eq!(
            l.icon,
            PathBuf::from("/h/.local/share/icons/hicolor/scalable/apps/lmp.svg")
        );
        assert_eq!(l.bashrc, PathBuf::from("/h/.bashrc"));
        assert_eq!(l.zshrc, PathBuf::from("/h/.zshrc"));
        assert_eq!(l.fish, PathBuf::from("/h/.config/fish/conf.d/lmp.fish"));

        let l = Layout::from_env(&env_of(&[
            ("HOME", "/h"),
            ("XDG_DATA_HOME", "/d"),
            ("XDG_CONFIG_HOME", "/c"),
            ("ZDOTDIR", "/z"),
        ]))
        .unwrap();
        assert_eq!(l.bin, PathBuf::from("/h/.local/bin/lmp"));
        assert_eq!(l.desktop, PathBuf::from("/d/applications/lmp.desktop"));
        assert_eq!(
            l.icon,
            PathBuf::from("/d/icons/hicolor/scalable/apps/lmp.svg")
        );
        assert_eq!(l.zshrc, PathBuf::from("/z/.zshrc"));
        assert_eq!(l.fish, PathBuf::from("/c/fish/conf.d/lmp.fish"));

        // 상대 XDG 값은 무시, HOME 없음은 None.
        let l = Layout::from_env(&env_of(&[("HOME", "/h"), ("XDG_DATA_HOME", "rel")])).unwrap();
        assert_eq!(
            l.desktop,
            PathBuf::from("/h/.local/share/applications/lmp.desktop")
        );
        assert!(Layout::from_env(&env_of(&[])).is_none());
    }

    #[test]
    fn purge_dir_list() {
        let d = purge_dirs(&env_of(&[("HOME", "/h"), ("XDG_CACHE_HOME", "/cache")]));
        assert_eq!(
            d,
            vec![
                PathBuf::from("/h/.local/share/lmp"),
                PathBuf::from("/cache/lmp"),
                PathBuf::from("/h/.config/lmp"),
                PathBuf::from("/h/.local/state/lmp"),
            ]
        );
    }

    #[test]
    fn opts() {
        assert_eq!(
            parse_opts(&a(&["--install", "-y", "--no-shell"]), false).unwrap(),
            Opts {
                yes: true,
                no_shell: true,
                ..Default::default()
            }
        );
        assert!(parse_opts(&a(&["--install", "--purge"]), false).is_err());
        assert!(parse_opts(&a(&["--install", "--bogus"]), false).is_err());
        assert!(
            parse_opts(&a(&["--uninstall", "--purge"]), true)
                .unwrap()
                .purge
        );
        assert!(parse_opts(&a(&["--uninstall", "--install"]), true).is_err());
    }

    #[test]
    fn shell_detect() {
        assert_eq!(
            Shell::from_env(&env_of(&[("SHELL", "/usr/bin/zsh")])),
            Some(Shell::Zsh)
        );
        assert_eq!(
            Shell::from_env(&env_of(&[("SHELL", "/bin/bash")])),
            Some(Shell::Bash)
        );
        assert_eq!(
            Shell::from_env(&env_of(&[("SHELL", "/usr/bin/fish")])),
            Some(Shell::Fish)
        );
        assert_eq!(Shell::from_env(&env_of(&[("SHELL", "/bin/tcsh")])), None);
        assert_eq!(Shell::from_env(&env_of(&[])), None);
    }

    /// 절대 경로(D9)와 별칭이 lmp를 다시 부르지 않게.
    #[test]
    fn shell_lines_use_absolute_path() {
        for sh in Shell::ALL {
            for gui in [false, true] {
                assert!(sh.visual_lines(gui)[0].contains("$HOME/.local/bin/lmp\""));
                for a in sh.alias_lines(gui) {
                    assert!(a.contains("$HOME/.local/bin/lmp"));
                }
            }
        }
    }

    /// D50: 링크를 쓰는 줄은 화면 판단(fallback::has_display와 같은 두 변수)이 있을 때만 링크 이름을 쓴다.
    /// 링크가 없으면 예전(v0.1.x)과 같은 한 줄.
    #[test]
    fn gui_lines() {
        assert_eq!(
            Shell::Bash.visual_lines(false),
            ["export VISUAL=\"$HOME/.local/bin/lmp\""]
        );
        assert_eq!(
            Shell::Fish.visual_lines(false),
            ["set -gx VISUAL \"$HOME/.local/bin/lmp\""]
        );
        for sh in Shell::ALL {
            let v = sh.visual_lines(true);
            assert_eq!(v.len(), 3);
            assert!(v[1].starts_with('#'));
            assert!(v[2].contains("\"$WAYLAND_DISPLAY$DISPLAY\""));
            assert!(v[2].contains(&format!("$HOME/.local/bin/{GUI_LINK_NAME}\"")));
            // Claude Code 별칭만 링크를 쓴다.
            let [claude, codex] = sh.alias_lines(true);
            assert!(claude.contains(GUI_LINK_NAME) && claude.contains("$WAYLAND_DISPLAY$DISPLAY"));
            assert!(!codex.contains(GUI_LINK_NAME));
            assert!(
                !sh.alias_lines(false)
                    .iter()
                    .any(|a| a.contains(GUI_LINK_NAME))
            );
        }
        // Claude Code가 GUI 에디터로 보는 이름(파일 이름에 notepad)이고, 파일 경로 하나만 받는 이름이어야 한다
        // (code·cursor·windsurf·codium은 -g 파일:줄, subl은 파일:줄을 받는다).
        assert!(GUI_LINK_NAME.contains("notepad"));
        for other in ["code", "cursor", "windsurf", "codium", "subl"] {
            assert!(!GUI_LINK_NAME.contains(other), "{other}");
        }
    }

    /// 예전 한 줄 블록을 그 자리에서 바꾼다. 뒤에 블록이 더 있으면 지우고, 손으로 고친 블록은 알아본다.
    #[test]
    fn replace_old_block() {
        for sh in Shell::ALL {
            let old = sh.block(false);
            let new = sh.block(true);
            let text = format!("a\n\n{old}export VISUAL=vim\n");
            let body = block_body(&text).unwrap();
            assert!(sh.is_known_body(&body));
            let replaced = replace_block(&text, &new).unwrap();
            assert_eq!(replaced, format!("a\n\n{new}export VISUAL=vim\n"));
            assert_eq!(
                block_body(&replaced).unwrap(),
                sh.visual_lines(true)
                    .iter()
                    .map(|s| s.to_string())
                    .collect::<Vec<_>>()
            );
            // 지우면 원래대로 (블록 앞 빈 줄 하나까지).
            assert_eq!(remove_block(&replaced).unwrap(), "a\nexport VISUAL=vim\n");
            // 두 번 들어간 예전 블록: 첫 자리만 남는다.
            let twice = format!("{old}x\n\n{old}");
            assert_eq!(replace_block(&twice, &new).unwrap(), format!("{new}x\n"));
        }
        // 손으로 고친 블록, 짝이 맞지 않는 표식.
        let edited = format!("{BLOCK_BEGIN}\nexport VISUAL=\"$HOME/bin/lmp\"\n{BLOCK_END}\n");
        assert!(!Shell::Bash.is_known_body(&block_body(&edited).unwrap()));
        assert_eq!(block_body(&format!("{BLOCK_BEGIN}\nx\n")), None);
        assert_eq!(replace_block(&format!("{BLOCK_BEGIN}\nx\n"), "y"), None);
        assert_eq!(block_body("a\n"), None);
        // CRLF 파일의 예전 블록도 알아본다.
        let crlf =
            format!("{BLOCK_BEGIN}\r\nexport VISUAL=\"$HOME/.local/bin/lmp\"\r\n{BLOCK_END}\r\n");
        assert!(Shell::Zsh.is_known_body(&block_body(&crlf).unwrap()));
        // 빈 블록은 아는 것이 아니다.
        assert!(!Shell::Bash.is_known_body(&[]));
    }

    #[test]
    fn block_add_remove_roundtrip() {
        for b in [Shell::Bash.block(false), Shell::Bash.block(true)] {
            for orig in ["", "alias ll='ls -l'\n", "x=1\n\n", "no newline"] {
                let added = add_block(orig, &b).unwrap();
                assert!(has_block(&added));
                assert!(added.contains("export VISUAL=\"$HOME/.local/bin/lmp\"\n"));
                // 중복 방지.
                assert_eq!(add_block(&added, &b), None);
                let removed = remove_block(&added).unwrap();
                let expect = if orig.is_empty() || orig.ends_with('\n') {
                    orig.to_string()
                } else {
                    format!("{orig}\n")
                };
                assert_eq!(removed, expect, "{orig:?}");
            }
        }
    }

    /// 블록 뒤에 사용자가 덧붙인 줄과 블록 밖 VISUAL은 그대로.
    #[test]
    fn remove_only_between_markers() {
        let text = format!("a\nexport VISUAL=vim\n\n{}after\n", Shell::Zsh.block(true));
        assert_eq!(other_visual_lines(&text), vec!["export VISUAL=vim"]);
        assert_eq!(
            remove_block(&text).unwrap(),
            "a\nexport VISUAL=vim\nafter\n"
        );
        assert_eq!(remove_block("a\n"), None);
        // 끝 표식이 없으면 건드리지 않는다.
        assert_eq!(
            remove_block(&format!("{BLOCK_BEGIN}\nexport VISUAL=x\n")),
            None
        );
        // CRLF 파일.
        let crlf = format!("a\r\n\r\n{BLOCK_BEGIN}\r\nx\r\n{BLOCK_END}\r\nb\r\n");
        assert_eq!(remove_block(&crlf).unwrap(), "a\r\nb\r\n");
        // 두 번 들어간 경우 모두.
        let twice = format!("{}{}", Shell::Bash.block(false), Shell::Bash.block(true));
        assert_eq!(remove_block(&twice).unwrap(), "");
    }

    #[test]
    fn fish_block() {
        for gui in [false, true] {
            let b = Shell::Fish.block(gui);
            assert!(b.contains("set -gx VISUAL \"$HOME/.local/bin/lmp\"\n"));
            assert_eq!(remove_block(&add_block("", &b).unwrap()).unwrap(), "");
        }
    }

    #[test]
    fn desktop_exec_is_absolute() {
        let d = desktop_contents(Path::new("/home/u/.local/bin/lmp"));
        assert!(d.contains("\nExec=/home/u/.local/bin/lmp --settings\n"));
        assert!(d.contains("StartupWMClass=lmp"));
        assert!(d.contains("Icon=lmp"));
        assert_eq!(d.matches("Exec=").count(), 1);
        // 이름 줄 등 나머지는 그대로.
        for l in DESKTOP_FILE.lines().filter(|l| !l.starts_with("Exec=")) {
            assert!(d.contains(l));
        }
    }

    #[test]
    fn desktop_exec_quoting() {
        assert_eq!(desktop_exec_arg(Path::new("/a/b")), "/a/b");
        assert_eq!(desktop_exec_arg(Path::new("/a b/lmp")), "\"/a b/lmp\"");
        assert_eq!(desktop_exec_arg(Path::new("/a$b/lmp")), "\"/a\\\\$b/lmp\"");
        assert_eq!(desktop_exec_arg(Path::new("/100%/lmp")), "/100%%/lmp");
    }

    #[test]
    fn gtk_version_compare() {
        assert!(version_ok((4, 14, 5), MIN_GTK));
        assert!(version_ok(MIN_GTK, MIN_GTK));
        assert!(!version_ok((4, 10, 9), (4, 12, 0)));
        assert!(!version_ok((3, 99, 0), (4, 12, 0)));
        assert!(version_ok((5, 0, 0), (4, 12, 0)));
        // 이 기계(빌드 기준)의 GTK는 통과해야 한다.
        assert!(version_ok(runtime_gtk(), MIN_GTK));
    }

    #[test]
    fn gnome_detect() {
        assert!(is_gnome(&env_of(&[(
            "XDG_CURRENT_DESKTOP",
            "ubuntu:GNOME"
        )])));
        assert!(is_gnome(&env_of(&[("XDG_CURRENT_DESKTOP", "GNOME")])));
        assert!(!is_gnome(&env_of(&[("XDG_CURRENT_DESKTOP", "KDE")])));
        assert!(!is_gnome(&env_of(&[])));
        assert_eq!(parse_bool_output("true\n"), Some(true));
        assert_eq!(parse_bool_output("false"), Some(false));
        assert_eq!(parse_bool_output("No such schema"), None);
    }

    #[test]
    fn embedded_marker_in_desktop() {
        assert!(DESKTOP_FILE.contains(std::str::from_utf8(BINARY_MARKER).unwrap()));
        assert!(ICON_SVG.starts_with(b"<svg") || ICON_SVG.starts_with(b"<?xml"));
    }

    #[test]
    fn gui_link_states() {
        let dir = std::env::temp_dir().join(format!("lmp-inst-gui-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".local/bin")).unwrap();
        let pairs = [("HOME", dir.to_str().unwrap())];
        let env = env_of(&pairs);
        let l = Layout::from_env(&env).unwrap();
        fs::write(&l.bin, "lmp").unwrap();
        // 없으면 상대 링크를 만든다. 다시 불러도 그대로.
        assert_eq!(gui_link_state(&l), GuiLink::Missing);
        assert!(ensure_gui_link(&l).unwrap());
        assert_eq!(fs::read_link(&l.gui_link).unwrap(), Path::new("lmp"));
        assert_eq!(fs::read_to_string(&l.gui_link).unwrap(), "lmp");
        assert_eq!(gui_link_state(&l), GuiLink::Ours);
        assert!(ensure_gui_link(&l).unwrap());
        // 가리키는 곳이 지워져도 (삭제 순서) 설치가 만든 링크다.
        fs::remove_file(&l.bin).unwrap();
        assert_eq!(gui_link_state(&l), GuiLink::Ours);
        // 절대 경로로 ~/.local/bin/lmp를 가리켜도.
        fs::remove_file(&l.gui_link).unwrap();
        std::os::unix::fs::symlink(&l.bin, &l.gui_link).unwrap();
        assert_eq!(gui_link_state(&l), GuiLink::Ours);
        // 다른 곳을 가리키는 링크, 일반 파일: 건드리지 않는다.
        fs::remove_file(&l.gui_link).unwrap();
        std::os::unix::fs::symlink("/usr/bin/true", &l.gui_link).unwrap();
        assert_eq!(gui_link_state(&l), GuiLink::Other);
        assert!(!ensure_gui_link(&l).unwrap());
        assert_eq!(
            fs::read_link(&l.gui_link).unwrap(),
            Path::new("/usr/bin/true")
        );
        fs::remove_file(&l.gui_link).unwrap();
        fs::write(&l.gui_link, "other").unwrap();
        assert_eq!(gui_link_state(&l), GuiLink::Other);
        assert!(!ensure_gui_link(&l).unwrap());
        assert_eq!(fs::read_to_string(&l.gui_link).unwrap(), "other");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rewrite_follows_symlink_and_keeps_hard_links() {
        use std::os::unix::fs::MetadataExt;
        let dir = std::env::temp_dir().join(format!("lmp-inst-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("dotfiles")).unwrap();
        // 심볼릭 링크 (stow): 링크는 그대로, 실제 파일 내용·권한이 바뀐다.
        let real = dir.join("dotfiles/bashrc");
        fs::write(&real, "a\n").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        let link = dir.join(".bashrc");
        std::os::unix::fs::symlink("dotfiles/bashrc", &link).unwrap();
        rewrite_keep_mode(&link, "a\nb\n").unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_link(&link).unwrap(), Path::new("dotfiles/bashrc"));
        assert_eq!(fs::read_to_string(&real).unwrap(), "a\nb\n");
        assert_eq!(fs::metadata(&real).unwrap().mode() & 0o777, 0o640);
        // 끊긴 링크: 고치지 않고 링크도 그대로.
        let dangling = dir.join(".zshrc");
        std::os::unix::fs::symlink("dotfiles/missing", &dangling).unwrap();
        assert!(rewrite_keep_mode(&dangling, "x").is_err());
        assert!(
            fs::symlink_metadata(&dangling)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(!dir.join("dotfiles/missing").exists());
        // 하드 링크: inode 그대로, 두 이름 모두 새 내용.
        let other = dir.join("hard");
        fs::hard_link(&real, &other).unwrap();
        let ino = fs::metadata(&real).unwrap().ino();
        rewrite_keep_mode(&real, "c\n").unwrap();
        assert_eq!(fs::metadata(&real).unwrap().ino(), ino);
        assert_eq!(fs::read_to_string(&other).unwrap(), "c\n");
        // 임시 파일이 남지 않는다.
        let left: Vec<_> = fs::read_dir(dir.join("dotfiles"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("lmp-tmp"))
            .collect();
        assert!(left.is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn atomic_write_ignores_planted_tmp_link() {
        // 임시 파일 자리에 링크를 미리 둬도 따라가 쓰지 않는다 (O_EXCL·O_NOFOLLOW).
        let dir = std::env::temp_dir().join(format!("lmp-inst-tmp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim");
        fs::write(&victim, "keep").unwrap();
        let p = dir.join("f");
        std::os::unix::fs::symlink(
            &victim,
            dir.join(format!(".f.lmp-tmp.{}.0", std::process::id())),
        )
        .unwrap();
        write_atomic(&p, b"new", 0o644).unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
        assert_eq!(fs::read(&p).unwrap(), b"new");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn atomic_write_mode() {
        let dir = std::env::temp_dir().join(format!("lmp-inst-test-{}", std::process::id()));
        let p = dir.join("sub/f");
        write_atomic(&p, b"hi", 0o755).unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"hi");
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o755
        );
        write_atomic(&p, b"again", 0o644).unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"again");
        // 임시 파일이 남지 않는다.
        assert_eq!(fs::read_dir(dir.join("sub")).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
