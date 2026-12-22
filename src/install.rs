//! 사용자 폴더 설치·삭제 (INS-1~5, D69). `lmp --install`, `lmp --uninstall`.
//!
//! 이 모드에서만 터미널에 안내를 출력한다 (INT-8은 편집 모드 규칙). root·관리자 권한이 필요 없다.
//! 설치하는 것은 OS마다 다르다: 리눅스·맥은 [`unix`], 윈도우는 [`windows`]. 둘은 같은 이름의 것을 내놓는다:
//! `Layout`(설치 자리), `run_install`, `run_refresh`, `run_uninstall`, `write_desktop_icon`.
//! 여기는 함께 쓰는 것: 옵션, 대화, 원자적 쓰기, lmp 실행 파일 알아보기, 설치 기록, `--purge`.
//!
//! 판단은 순수 함수(경로 계산, 표식 블록 추가·삭제, `.desktop` 내용, 버전 비교)로 두고 단위 테스트한다.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use crate::paths::EnvFn;
use crate::platform;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::Layout;
#[cfg(unix)]
pub(crate) use unix::write_desktop_icon;
#[cfg(unix)]
use unix::{run_install, run_refresh, run_uninstall};
#[cfg(windows)]
pub use windows::Layout;
#[cfg(windows)]
pub(crate) use windows::write_desktop_icon;
#[cfg(windows)]
use windows::{run_install, run_refresh, run_uninstall};

/// 실행 파일이 lmp인지 알아보는 표식 (`~/.local/bin/lmp`가 LAMMPS일 수 있다, D9). 리눅스 실행 파일에 든 `.desktop`의
/// 한 줄과 같다. 어느 OS의 실행 파일에나 그대로 들어 있게 남겨 둔다 (`used`).
const MARKER_LEN: usize = 18;
#[used]
static BINARY_MARKER: [u8; MARKER_LEN] = *b"StartupWMClass=lmp";

/// INS-5: 최소 GTK 버전. 근거는 docs/DEV.md "설치·배포".
pub const MIN_GTK: (u32, u32, u32) = (4, 14, 0);

/// D50: Claude Code는 `VISUAL` 첫 낱말의 파일 이름에 GUI 에디터 이름(`code`, `subl`, `gedit`, `notepad` 등)이
/// 들어 있을 때만 GUI 에디터로 보고, 편집하는 동안 대화를 그대로 둔 채 "Save and close the editor to continue…"를
/// 보인다. 아니면 터미널 에디터로 보고 화면을 비운 대체 화면으로 바꾼 뒤 에디터를 띄운다 (`lmp`는 이쪽).
/// `notepad`는 파일 경로 하나만 넘겨받는 이름이다 (`code`는 `-g 파일:줄`, `subl`은 `파일:줄`을 받는다).
pub const GUI_LINK_NAME: &str = "lmp-notepad";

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

/// `--purge`가 지우는 폴더 (있는 것만은 호출하는 쪽이 거른다).
pub fn purge_dirs(env: EnvFn) -> Vec<PathBuf> {
    let mut v = Vec::new();
    v.extend(crate::paths::data_dir(env)); // 기록
    v.extend(crate::paths::image_dir(env).and_then(|p| p.parent().map(Path::to_path_buf))); // 이미지 (캐시)
    v.extend(crate::paths::config_file(env).and_then(|p| p.parent().map(Path::to_path_buf))); // 설정
    v.extend(crate::paths::state_dir(env)); // 상태
    // 윈도우에서는 기록·이미지·상태가 같은 폴더에 있다.
    let mut out: Vec<PathBuf> = Vec::new();
    for d in v {
        if !out.iter().any(|o| d.starts_with(o)) {
            out.push(d);
        }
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

// --- 파일 쓰기 --------------------------------------------------------------------

/// 같은 폴더의 임시 파일에 쓰고 rename (원자적).
/// 임시 파일은 새로 만들 때만 연다 (O_EXCL·O_NOFOLLOW, 처음엔 0600, 다 쓴 뒤 `mode`): 미리 놓아 둔
/// 파일·링크를 따라 쓰지 않는다 (D36).
pub(crate) fn write_atomic(path: &Path, data: &[u8], mode: u32) -> io::Result<()> {
    use crate::platform::fs::OpenOptionsExt as _;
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
            .create_mode(0o600)
            .no_follow()
            .open(&tmp)
        {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && attempt < 16 => attempt += 1,
            Err(e) => return Err(e),
        }
    };
    let res = (|| {
        f.write_all(data)?;
        platform::fs::set_file_mode(&f, mode)?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    drop(f);
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

pub(crate) fn is_lmp_binary(path: &Path) -> bool {
    fs::read(path).is_ok_and(|b| is_lmp_bytes(&b))
}

/// 실행 파일 내용에 lmp 표식이 있는가 (D29의 판별, `lmp update`도 쓴다).
pub(crate) fn is_lmp_bytes(b: &[u8]) -> bool {
    b.windows(MARKER_LEN).any(|w| w == BINARY_MARKER)
}

pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    match (platform::fs::canonicalize(a), platform::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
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
    use std::io::IsTerminal;
    io::stdin().is_terminal()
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

/// 설치 첫 단계: GTK 버전 (INS-5).
fn gtk_version_step(ui: &mut Ui) {
    let gtk = runtime_gtk();
    if version_ok(gtk, MIN_GTK) {
        ui.say(&format!(
            "  GTK {}.{}.{} (최소 {}.{})",
            gtk.0, gtk.1, gtk.2, MIN_GTK.0, MIN_GTK.1
        ));
    } else {
        let how = if cfg!(target_os = "macos") {
            "Homebrew로 업데이트하세요 (brew upgrade gtk4)"
        } else if cfg!(windows) {
            "새 Let Me Prompt 묶음을 받거나 GTK를 업데이트하세요"
        } else {
            "배포판을 올리거나 GTK를 업데이트하세요"
        };
        ui.say(&format!(
            "  경고: 시스템 GTK가 {}.{}.{}입니다. Let Me Prompt는 GTK {}.{} 이상이 필요합니다. {how}.",
            gtk.0, gtk.1, gtk.2, MIN_GTK.0, MIN_GTK.1
        ));
    }
}

/// 삭제 마지막 단계: 기록·이미지·설정·상태 폴더. `--purge`면 물어보고 지우고, 아니면 남겨 두었다고 알린다.
/// 지우다 실패하면 `false`.
fn purge_step(ui: &mut Ui, env: EnvFn, o: &Opts) -> bool {
    let mut ok = true;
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
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::collections::HashMap;

    #[cfg(unix)]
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

    #[cfg(unix)]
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
    fn gtk_version_compare() {
        assert!(version_ok((4, 14, 5), MIN_GTK));
        assert!(version_ok(MIN_GTK, MIN_GTK));
        assert!(!version_ok((4, 10, 9), (4, 12, 0)));
        assert!(!version_ok((3, 99, 0), (4, 12, 0)));
        assert!(version_ok((5, 0, 0), (4, 12, 0)));
        // 이 기계(빌드 기준)의 GTK는 통과해야 한다.
        assert!(version_ok(runtime_gtk(), MIN_GTK));
    }

    #[cfg(unix)]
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

    #[cfg(unix)]
    #[test]
    fn atomic_write_mode() {
        let dir = std::env::temp_dir().join(format!("lmp-inst-test-{}", std::process::id()));
        let p = dir.join("sub/f");
        write_atomic(&p, b"hi", 0o755).unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"hi");
        assert_eq!(
            crate::platform::fs::mode(&fs::metadata(&p).unwrap()) & 0o777,
            0o755
        );
        write_atomic(&p, b"again", 0o644).unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"again");
        // 임시 파일이 남지 않는다.
        assert_eq!(fs::read_dir(dir.join("sub")).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
