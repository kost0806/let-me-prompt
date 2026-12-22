//! `lmp update` / `lmp --update` (UPD-1~4, D37). 터미널 모드라 안내를 출력한다 (INS-1처럼, INT-8은 편집 모드 규칙).
//!
//! - `lmp update`            새 버전이 있으면 받아서 바꾼다 (묻는다. `--yes`면 묻지 않음)
//! - `lmp update --check`    확인만
//! - `lmp update --rollback` 바로 전 실행 파일로 되돌린다
//!
//! 종료 코드: 0 = 바꿈 또는 이미 최신(확인만이면 확인 성공), 1 = 실패, 2 = 잘못된 옵션.
//! 화면이 없어도 된다 (SSH). 받는 흐름: 최신 공개 릴리스 확인(API가 오류 상태로 답하면 github.com 주소로, D56) →
//! 자산 주소가 이 저장소·태그의 것인지 → 실행 파일(API가 알린 크기까지만)·`.sha256` 받기 → sha256 확인 → (`gh` 2.49 이상이 있으면) `release.yml`·태그로
//! 묶은 출처 증명 확인 → `~/.local/bin`에 임시 파일(O_EXCL, 0700)로 쓰고 fsync → 그 파일을 `--version`으로
//! 실행해 버전 확인 → 지금 파일을 `$XDG_DATA_HOME/lmp/lmp.prev`로 남김 → 0755 + rename → 새 실행 파일로
//! `--install --refresh`(.desktop·아이콘·설치 기록만) → 설치 기록의 방식은 그대로 (D42·D44).
//!
//! 출력 (D62): 지금 버전, 진행 단계(`  받는 중…`), 결과(`업데이트 성공: 0.3.2 → 0.3.3`)만. 성공하면 어느 주소로
//! 확인·받았는지(API 대신 github.com으로 확인한 것 포함), 해시, 경로, 설치 방식, 건너뛴 출처 증명은 쓰지 않는다.
//! 실패하면 `업데이트 실패: <무엇>` 뒤에 물은 주소와 응답, 짐작되는 까닭(요청 한도 등), 할 일, 설치 방식,
//! 지금 버전이 그대로인지(cargo가 이미 바꿨으면 무엇이 바뀌었는지) 쓴다.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::install::{self, Layout, Ui};
use crate::paths::EnvFn;
use crate::platform;
use crate::update::{self, Client, Method, Release, Version};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Opts {
    pub check: bool,
    pub rollback: bool,
    pub yes: bool,
    /// 빌드 출처 증명이 실패해도 바꾼다 (D42 ⑤). sha256은 그대로 확인한다.
    pub skip_attestation: bool,
}

/// 이 모드에서는 모르는 옵션을 오류로 본다 (설치 모드와 같음).
pub fn parse_opts(args: &[OsString]) -> Result<Opts, String> {
    let mut o = Opts::default();
    for (i, a) in args.iter().enumerate() {
        let s = a.to_string_lossy();
        match s.as_ref() {
            "update" if i == 0 => {}
            "--update" => {}
            "--check" => o.check = true,
            "--rollback" => o.rollback = true,
            "-y" | "--yes" => o.yes = true,
            "--skip-attestation" => o.skip_attestation = true,
            _ => return Err(format!("알 수 없는 인자: {s} (lmp --help 참고)")),
        }
    }
    if o.check && o.rollback {
        return Err("--check와 --rollback은 같이 쓸 수 없습니다".into());
    }
    if o.rollback && o.skip_attestation {
        return Err("--rollback은 받지 않으므로 --skip-attestation과 같이 쓸 수 없습니다".into());
    }
    Ok(o)
}

const ASSET_MAX: u64 = 256 << 20;
const ASSET_TIMEOUT: Duration = Duration::from_secs(600);
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
const RUN_TIMEOUT: Duration = Duration::from_secs(20);

pub fn main(args: &[OsString]) -> i32 {
    let opts = match parse_opts(args) {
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
        interactive: install::stdin_is_tty(),
        yes: opts.yes,
    };
    let Some(layout) = Layout::from_env(&env) else {
        eprintln!("lmp: HOME이 없거나 절대 경로가 아닙니다");
        return 1;
    };
    let code = if opts.rollback {
        rollback(&mut ui, &env, &layout)
    } else {
        update(&mut ui, &env, &layout, &opts)
    };
    let _ = ui.out.flush();
    code
}

fn disp(env: EnvFn, p: &Path) -> String {
    crate::paths::display(env, p)
}

/// 진행 단계 한 줄 (`  받는 중…`).
fn step(ui: &mut Ui, s: &str) {
    ui.say(&format!("  {s}…"));
}

/// 실패 안내 (D62): `<머리>: <첫 줄>`, 나머지 줄은 들여 써서 (오류 글은 줄마다 한 가지: 까닭, 주소, 할 일).
fn say_fail(ui: &mut Ui, head: &str, e: &str) {
    let mut lines = e.lines();
    ui.say(&format!("{head}: {}", lines.next().unwrap_or("")));
    for l in lines {
        ui.say(&format!("  {l}"));
    }
}

/// 최신 버전 확인이 실패했을 때 GitHub API 요청 한도 안내 (D56·D62).
const RATE_LIMIT_ADVICE: [&str; 2] = [
    "요청 한도에 걸렸을 수 있습니다. 인증 없는 요청은 IP마다 시간당 60번이라 프록시·회사망처럼",
    "여럿이 한 IP를 쓰면 금방 넘습니다. 한 시간 안에 풀리니 잠시 뒤 다시 실행하세요.",
];

/// 최신 버전 확인의 실패: 물은 곳마다 까닭과 주소, API 요청 한도로 보이면 그 안내 (D62).
fn say_tried(ui: &mut Ui, e: &update::LatestError) {
    for t in &e.tried {
        ui.say(&format!("  {}: {}", t.name, t.error.reason()));
        ui.say(&format!("    {}", t.url()));
        if t.rate_limited() {
            for l in RATE_LIMIT_ADVICE {
                ui.say(&format!("    {l}"));
            }
        }
    }
}

/// 다른 단계(새 실행 파일의 `--install --refresh` 등)가 출력한 글에서 사용자가 볼 것(`참고:`·`오류:` 줄)만 (D62).
fn say_notes(ui: &mut Ui, text: &str) {
    for line in text.lines().map(str::trim) {
        if line.starts_with("참고:") || line.starts_with("오류:") {
            ui.say(&format!("  {line}"));
        }
    }
}

/// 릴리스 파일 하나를 받는다. 실패하면 까닭과 주소 (D62).
fn download(
    client: &Client,
    what: &str,
    url: &str,
    timeout: Duration,
    limit: u64,
) -> Result<Vec<u8>, String> {
    match client.get(url, "application/octet-stream", timeout, limit) {
        Ok(Some(b)) => Ok(b),
        Ok(None) => Err(format!("{what}이 없습니다 (서버 응답 404)\n주소: {url}")),
        Err(e) => Err(format!(
            "{what}을 받지 못했습니다: {}\n주소: {}",
            e.reason(),
            e.url().unwrap_or(url)
        )),
    }
}

/// 설치 방식과 그 근거 (UPD-2).
fn method(env: EnvFn, l: &Layout) -> (Method, String) {
    if let Some(rec) = update::read_record(env)
        && let Some(m) = rec.method
    {
        let p = update::record_path(env).unwrap_or_default();
        return (m, format!("설치 기록 {}", disp(env, &p)));
    }
    // 기록이 없음 (예전 설치): 실행 파일 위치로 짐작한다.
    let exe = std::env::current_exe().ok();
    if let Some(root) = exe.as_deref().and_then(cargo_root_of) {
        return (
            Method::Cargo,
            format!(
                "설치 기록이 없어 짐작: 실행 파일이 cargo 설치 폴더 {}에 있음",
                disp(env, &root.join("bin"))
            ),
        );
    }
    let cargo_bin = cargo_bin_dir(env);
    if let (Some(exe), Some(cb)) = (&exe, &cargo_bin)
        && exe.parent().is_some_and(|d| install::same_file(d, cb))
    {
        return (
            Method::Cargo,
            format!(
                "설치 기록이 없어 짐작: 실행 파일이 {}에 있음",
                disp(env, cb)
            ),
        );
    }
    if let Some(cb) = &cargo_bin {
        let c = cb.join("lmp");
        if c.is_file() && l.bin.is_file() && fs::read(&c).ok() == fs::read(&l.bin).ok() {
            return (
                Method::Cargo,
                format!(
                    "설치 기록이 없어 짐작: {}가 {}와 같은 파일",
                    disp(env, &l.bin),
                    disp(env, &c)
                ),
            );
        }
    }
    match update::build_method() {
        Method::Release => (
            Method::Release,
            "설치 기록이 없어 짐작: 이 실행 파일이 GitHub Releases 빌드".into(),
        ),
        Method::Cargo => (
            Method::Cargo,
            "설치 기록이 없어 짐작: 이 실행 파일이 소스 빌드 (Releases 빌드 표시 없음)".into(),
        ),
    }
}

/// cargo 기본 설치 폴더(`--root`): `$CARGO_INSTALL_ROOT` > `$CARGO_HOME` > `~/.cargo`. 실행 파일은 그 아래 `bin`.
/// (cargo 설정 파일의 `install.root`는 읽지 않는다: `lmp update`는 `--root`를 늘 주므로 상관없다.)
fn cargo_default_root(env: EnvFn) -> Option<PathBuf> {
    let abs = |k: &str| env(k).map(PathBuf::from).filter(|p| p.is_absolute());
    abs("CARGO_INSTALL_ROOT")
        .or_else(|| abs("CARGO_HOME"))
        .or_else(|| abs("HOME").map(|h| h.join(".cargo")))
}

fn cargo_bin_dir(env: EnvFn) -> Option<PathBuf> {
    cargo_default_root(env).map(|d| d.join("bin"))
}

/// `bin`(링크면 가리키는 파일)이 cargo가 설치한 lmp면 그 설치 폴더(`--root`): `<폴더>/bin/lmp`이고
/// `<폴더>/.crates.toml`(또는 `.crates2.json`)에 lmp 패키지가 적혀 있다.
fn cargo_root_of(bin: &Path) -> Option<PathBuf> {
    let real = platform::fs::canonicalize(bin).ok()?;
    let dir = real.parent()?;
    if dir.file_name()? != "bin" {
        return None;
    }
    let root = dir.parent()?;
    let listed = [".crates.toml", ".crates2.json"]
        .iter()
        .any(|f| fs::read_to_string(root.join(f)).is_ok_and(|s| s.contains("\"lmp ")));
    listed.then(|| root.to_path_buf())
}

/// `cargo install --root`에 줄 폴더와 근거 (리뷰 L7, docs/DEV.md "업데이트"): 설치한 lmp(링크면 대상) → 지금 실행 파일이
/// cargo 설치 폴더에 있으면 거기, 아니면 기본 폴더. 늘 `--root`를 주므로 cargo가 설치하는 곳과 여기서 읽는 곳이 같다.
fn cargo_root(env: EnvFn, l: &Layout) -> Option<(PathBuf, &'static str)> {
    if let Some(r) = cargo_root_of(&l.bin) {
        return Some((r, "설치한 lmp가 있는 곳"));
    }
    if let Some(r) = std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(cargo_root_of)
    {
        return Some((r, "지금 실행 파일이 있는 곳"));
    }
    cargo_default_root(env).map(|r| (r, "기본: CARGO_INSTALL_ROOT, CARGO_HOME, ~/.cargo 순서"))
}

fn find_cargo(env: EnvFn) -> Option<PathBuf> {
    update::find_in_path(env, "cargo").or_else(|| {
        cargo_bin_dir(env)
            .map(|d| d.join("cargo"))
            .filter(|p| p.is_file())
    })
}

/// 실행 파일을 `--version`으로 한 번 실행해 본다 (출력은 파이프, 임시 파일 없음).
fn run_version(bin: &Path) -> Result<Version, String> {
    let mut cmd = Command::new(bin);
    cmd.arg("--version");
    let c = update::run_capture(&mut cmd, "실행 파일", RUN_TIMEOUT, 4096)?;
    let text = String::from_utf8_lossy(&c.out);
    if !c.status.success() {
        return Err(format!("--version이 실패했습니다 ({})", c.status));
    }
    update::parse_version_output(&text)
        .ok_or_else(|| format!("--version 출력이 lmp 버전이 아닙니다: {}", text.trim()))
}

/// 지금 설치된 실행 파일의 버전: 이 프로그램이 바로 그 파일이면 내 버전, 아니면 실행해 본다.
fn installed_version(l: &Layout) -> Version {
    let me = std::env::current_exe().ok();
    // lmp가 아닌 파일(LAMMPS 등)은 실행하지 않는다 (D29).
    if l.bin.is_file()
        && install::is_lmp_binary(&l.bin)
        && !me.as_ref().is_some_and(|m| install::same_file(m, &l.bin))
        && let Ok(v) = run_version(&l.bin)
    {
        return v;
    }
    Version::current()
}

/// 실패 (리뷰 L7): 아무것도 바꾸지 않았는지, 이미 일부가 바뀌었는지.
enum Fail {
    /// 지금 버전 그대로.
    Kept(String),
    /// 오류와, 이미 바뀐 것 안내.
    Partial(String, String),
}

impl From<String> for Fail {
    fn from(e: String) -> Fail {
        Fail::Kept(e)
    }
}

/// 지난번에 끝나지 못한 lmp가 남긴 임시 파일을 지운다 (D42 ③).
fn clean_leftovers(ui: &mut Ui, env: EnvFn, l: &Layout) {
    let n = update::clean_stale_all(env, Some(&l.bin));
    if n > 0 {
        ui.say(&format!(
            "  지난번에 끝나지 못한 lmp가 남긴 임시 파일 {n}개를 지웠습니다."
        ));
    }
}

fn update(ui: &mut Ui, env: EnvFn, l: &Layout, o: &Opts) -> i32 {
    let (method, why) = method(env, l);
    let current = installed_version(l);
    let head = if o.check {
        "업데이트 확인 실패"
    } else {
        "업데이트 실패"
    };
    // 확인만 하면 바꾸지 않으므로 "그대로 둡니다"를 덧붙이지 않는다.
    let kept = |ui: &mut Ui| {
        if !o.check {
            ui.say(&format!("지금 버전({current})을 그대로 둡니다."));
        }
    };
    ui.say(&format!(
        "Let Me Prompt 업데이트{} (지금 {current})",
        if o.check { " 확인" } else { "" }
    ));
    clean_leftovers(ui, env, l);
    // D44 ⑥: 다른 도구가 만든 링크면 묻기 전에(받기 전에) 거절한다. --check는 확인하고 그 사실을 알린다.
    let blocked = foreign_link(env, l);
    if let Some(e) = &blocked
        && !o.check
    {
        say_fail(ui, head, e);
        kept(ui);
        return 1;
    }
    let (url, test) = update::latest_url(env);
    if test {
        ui.say(&format!("  확인 주소: {url} ({} 시험용)", update::ENV_URL));
    }
    let Some(client) = Client::new(env, test) else {
        say_fail(
            ui,
            head,
            "curl 또는 wget이 필요합니다. 설치한 뒤 다시 실행하세요 (예: sudo apt install curl)",
        );
        kept(ui);
        return 1;
    };
    let origin = update::download_origin(&url, test);
    // 확인 결과는 같은 줄에 잇는다: `  최신 버전 확인 중… 0.3.3`.
    let _ = write!(ui.out, "  최신 버전 확인 중… ");
    let _ = ui.out.flush();
    // D56·D62: API가 오류 상태 코드로 답해 github.com 주소로 확인했어도, 확인에 성공했으면 알리지 않는다.
    let latest = match update::fetch_latest(&client, &url, &origin, CHECK_TIMEOUT) {
        Ok(l) => l,
        Err(e) => {
            ui.say("실패");
            ui.say(&format!("{head}: 최신 버전을 확인하지 못했습니다"));
            say_tried(ui, &e);
            kept(ui);
            return 1;
        }
    };
    let Some(release) = latest.release else {
        ui.say("없음");
        say_fail(ui, head, "공개된 릴리스가 아직 없습니다 (GitHub Releases)");
        kept(ui);
        return 1;
    };
    ui.say(&release.version.to_string());
    let cannot = |ui: &mut Ui| {
        if let Some(e) = &blocked {
            ui.say(&format!(
                "이 설치는 lmp update로 업데이트할 수 없습니다: {e}"
            ));
        }
    };
    if release.version <= current {
        ui.say("이미 최신 버전입니다.");
        cannot(ui);
        return 0;
    }
    if o.check {
        ui.say(&format!("새 버전이 있습니다: {}", release.version));
        if blocked.is_some() {
            cannot(ui);
        } else {
            ui.say("업데이트하려면: lmp update");
        }
        return 0;
    }
    if cfg!(windows) {
        say_windows_steps(ui, method, &release);
        return 1;
    }
    if !ui.ask(&format!(
        "  업데이트할까요? ({current} → {})",
        release.version
    )) {
        ui.say("업데이트하지 않았습니다. 묻지 않고 업데이트하려면: lmp update --yes");
        return 1;
    }
    let res = match method {
        Method::Release => {
            update_release(ui, env, &client, l, &release, &origin, o).map_err(Fail::from)
        }
        Method::Cargo => update_cargo(ui, env, l, &release),
    };
    // 실패하면 어느 방식으로 바꾸려 했는지도 알린다 (기록이 없으면 짐작한 근거).
    let with_method = |e: &str| format!("{e}\n설치 방식: {} ({why})", method.label());
    match res {
        Ok(()) => {
            keep_method(ui, env, l, method, &release.version);
            ui.say(&format!("업데이트 성공: {current} → {}", release.version));
            ui.say("되돌리려면: lmp update --rollback");
            0
        }
        Err(Fail::Kept(e)) => {
            say_fail(ui, head, &with_method(&e));
            kept(ui);
            1
        }
        Err(Fail::Partial(e, changed)) => {
            say_fail(ui, head, &with_method(&e));
            ui.say(&changed);
            1
        }
    }
}

/// 윈도우에서는 GTK DLL까지 함께 바꿔야 하고 쓰고 있는 파일을 덮어쓸 수 없어, 새 묶음으로 다시 설치하게 안내한다 (D69).
fn say_windows_steps(ui: &mut Ui, method: Method, r: &Release) {
    ui.say(&format!("새 버전이 있습니다: {}", r.version));
    ui.say("윈도우에서는 새 버전을 받아 다시 설치하면 바뀝니다 (설정과 기록은 그대로):");
    match method {
        Method::Release => {
            ui.say(&format!(
                "  1. {} 에서 {}을 받아 풉니다",
                update::LATEST_PAGE_URL,
                update::ASSET
            ));
            ui.say("  2. 푼 폴더에서: .\\bin\\lmp.exe --install");
        }
        Method::Cargo => {
            ui.say(&format!(
                "  1. cargo install --git {} --tag {} --locked --force",
                update::GIT_URL,
                r.tag
            ));
            ui.say("  2. cargo가 설치한 실행 파일로: lmp.exe --install");
        }
    }
}

/// 설치 자리가 cargo가 설치한 lmp(`<cargo 설치 폴더>/bin/lmp`)를 가리키는 링크면 그 대상 (D44 ③).
fn cargo_link_target(l: &Layout) -> Option<PathBuf> {
    let m = fs::symlink_metadata(&l.bin).ok()?;
    if !m.file_type().is_symlink() {
        return None;
    }
    cargo_root_of(&l.bin)?;
    platform::fs::canonicalize(&l.bin).ok()
}

/// 실제로 바꿀 자리: 보통은 설치 자리, cargo 설치를 가리키는 링크면 그 대상 (링크는 그대로 둔다, D44 ③).
fn swap_path(l: &Layout) -> PathBuf {
    cargo_link_target(l).unwrap_or_else(|| l.bin.clone())
}

/// 설치 자리(`~/.local/bin/lmp`)가 다른 도구(stow·home-manager 등)가 만든 링크인가: 링크인데 cargo가 설치한 lmp를
/// 가리키지 않는다 (D42 ⑥, D44 ③). `lmp update`가 거절하는 규칙 그대로이고, 편집 창의 새 버전 알림도 이것으로
/// 문구를 고른다 (D47).
pub fn is_foreign_link(l: &Layout) -> bool {
    fs::symlink_metadata(&l.bin).is_ok_and(|m| m.file_type().is_symlink())
        && cargo_link_target(l).is_none()
}

/// D42 ⑥ (리뷰 L8): `lmp --install`은 링크를 만들지 않는다(실행 파일을 복사함). 설치 자리가 링크면 다른 도구
/// (stow·home-manager 등)가 만든 것이라 일반 파일로 바꿔 버리지 않는다. cargo가 설치한 lmp를 가리키는 링크는
/// 예외: 그 대상을 바꾼다 (cargo 방식 업데이트·되돌리기, D44 ③).
fn foreign_link(env: EnvFn, l: &Layout) -> Option<String> {
    if !is_foreign_link(l) {
        return None;
    }
    let target = fs::read_link(&l.bin)
        .map(|t| t.to_string_lossy().into_owned())
        .unwrap_or_default();
    Some(format!(
        "{}가 다른 곳을 가리키는 링크입니다 (→ {target}). lmp --install은 링크를 만들지 않으므로 \
         stow·home-manager 같은 도구가 만든 것으로 보고 건드리지 않습니다. 그 도구로 링크가 가리키는 파일을 \
         바꾸거나, 링크를 지운 뒤 새 실행 파일로 lmp --install 하세요",
        disp(env, &l.bin)
    ))
}

/// 바꿀 자리(`~/.local/bin/lmp`)가 있고, lmp이고(D29), 다른 도구가 만든 링크가 아닌가 (D42 ⑥, D44 ③).
fn check_target(env: EnvFn, l: &Layout) -> Result<(), String> {
    if let Some(e) = foreign_link(env, l) {
        return Err(e);
    }
    if !l.bin.exists() {
        return Err(format!(
            "{}가 없습니다. 먼저 lmp --install로 설치하세요",
            disp(env, &l.bin)
        ));
    }
    if !install::is_lmp_binary(&l.bin) {
        return Err(format!(
            "{}에 Let Me Prompt가 아닌 다른 프로그램이 있어(LAMMPS의 lmp일 수 있음) 건드리지 않습니다",
            disp(env, &l.bin)
        ));
    }
    Ok(())
}

fn update_release(
    ui: &mut Ui,
    env: EnvFn,
    client: &Client,
    l: &Layout,
    r: &Release,
    origin: &str,
    o: &Opts,
) -> Result<(), String> {
    check_target(env, l)?;
    if std::env::consts::ARCH != update::ASSET_ARCH {
        return Err(format!(
            "이 컴퓨터({})용 미리 빌드한 실행 파일이 없습니다. 소스로 설치하세요",
            std::env::consts::ARCH
        ));
    }
    // D42 ④: 자산 주소는 이 저장소·이 태그의 것이어야 한다.
    let (asset, sha_url) = update::checked_asset_urls(r, origin)?;
    // D42 ①: 받는 크기 한도는 API가 알린 크기 (없으면 ASSET_MAX: API 대신 github.com 주소로 확인했을 때, D56).
    // 넘으면 받는 도중에 끊는다.
    let limit = match r.asset_size {
        Some(n) if n > ASSET_MAX => {
            return Err(format!(
                "릴리스의 실행 파일이 너무 큽니다 ({n}바이트, 한도 {ASSET_MAX}바이트)"
            ));
        }
        Some(n) => n,
        None => ASSET_MAX,
    };
    step(ui, "받는 중");
    let bytes = download(client, "실행 파일", &asset, ASSET_TIMEOUT, limit)?;
    if let Some(n) = r.asset_size
        && n != bytes.len() as u64
    {
        return Err(format!(
            "받은 크기가 다릅니다 ({}바이트, 릴리스 {n}바이트)\n주소: {asset}",
            bytes.len()
        ));
    }
    let sha_text = download(client, "sha256 파일", &sha_url, CHECK_TIMEOUT, 4096)?;
    let want = update::parse_sha256_file(&String::from_utf8_lossy(&sha_text))
        .map_err(|e| format!("{e}\n주소: {sha_url}"))?;
    let got = crate::sha256::hex(&bytes);
    if got != want {
        return Err(format!(
            "sha256이 맞지 않습니다 (받는 중 손상되었을 수 있음)\n받은 파일: {got}\n릴리스:    {want}\n주소: {asset}"
        ));
    }
    if !install::is_lmp_bytes(&bytes) {
        return Err(format!(
            "받은 파일이 Let Me Prompt 실행 파일이 아닙니다\n주소: {asset}"
        ));
    }
    verify_attestation(env, &bytes, &r.tag, o.skip_attestation)?;
    step(ui, "설치 중");
    replace(ui, env, l, &bytes, &r.version, Prev::Copy)
}

const WORKFLOW: &str = ".github/workflows/release.yml";
const GH_TIMEOUT: Duration = Duration::from_secs(120);
/// `gh attestation verify --repo --cert-identity`가 있는 첫 버전 (D44 ①).
const GH_MIN: (u32, u32, u32) = (2, 49, 0);

/// `gh --version`의 첫 줄 `gh version 2.89.0 (2026-03-26)`에서 버전. 모르는 모양(개발 빌드 등)이면 `None`.
fn parse_gh_version(out: &str) -> Option<(u32, u32, u32)> {
    let v = out.lines().next()?.strip_prefix("gh version ")?;
    let v = v.split_whitespace().next()?;
    let mut it = v.strip_prefix('v').unwrap_or(v).splitn(3, '.');
    let num = |s: &str| -> Option<u32> {
        let d: String = s.chars().take_while(char::is_ascii_digit).collect();
        d.parse().ok()
    };
    Some((num(it.next()?)?, num(it.next()?)?, num(it.next()?)?))
}

fn gh_too_old(v: (u32, u32, u32)) -> bool {
    v < GH_MIN
}

/// gh가 명령이나 플래그를 모른다는 cobra 오류가 표준 오류의 첫 줄인가
/// (`unknown command "attestation" for "gh"`, `unknown flag: --cert-identity`. gh 2.89에서 본 그대로).
/// 첫 줄만 본다: 확인 실패 문구 안에 같은 말이 섞여도 건너뜀이 되지 않게.
fn gh_unknown(stderr: &str) -> bool {
    stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .is_some_and(|l| {
            l.starts_with("unknown command ")
                || l.starts_with("unknown flag: ")
                || l.starts_with("unknown shorthand flag: ")
        })
}

/// 빌드 출처 증명 (D35, D42 ⑤, D44 ①②). `--repo`와 `--cert-identity`(이 저장소 `release.yml`의 그 태그 실행, 정확히 같음)로
/// 묶고, 호스트는 자식 환경 `GH_HOST=github.com`으로 정한다. gh가 없거나 2.49보다 오래됐거나 명령·플래그를 모르면,
/// 또는 인증 정보가 아예 없으면(종료 코드 4) 말없이 건너뛴다 (sha256은 이미 확인함, D62). 확인에 성공해도 알리지 않는다.
/// 그 밖의 실패는 멈추고, `--skip-attestation`으로만 넘긴다.
fn verify_attestation(env: EnvFn, bytes: &[u8], tag: &str, skip: bool) -> Result<(), String> {
    if skip {
        return Ok(());
    }
    let Some(gh) = update::find_in_path(env, "gh") else {
        return Ok(());
    };
    let mut ver = Command::new(&gh);
    ver.arg("--version");
    let gh_ver = update::run_capture(&mut ver, "gh", GH_TIMEOUT, 64 << 10)
        .ok()
        .filter(|c| c.status.success())
        .and_then(|c| parse_gh_version(&String::from_utf8_lossy(&c.out)));
    if gh_ver.is_some_and(gh_too_old) {
        return Ok(());
    }
    let temp_err = |e: io::Error| format!("빌드 출처 증명에 쓸 임시 파일을 만들지 못했습니다: {e}");
    let dir = update::TempDir::new().map_err(temp_err)?;
    let f = dir.0.join(update::ASSET);
    fs::write(&f, bytes).map_err(temp_err)?;
    let identity = format!(
        "https://github.com/{}/{WORKFLOW}@refs/tags/{tag}",
        update::REPO
    );
    let mut cmd = Command::new(&gh);
    cmd.args(["attestation", "verify"])
        .arg(&f)
        .args(["--repo", update::REPO, "--cert-identity", &identity])
        .env("GH_HOST", "github.com");
    let fail = |why: &str| {
        format!(
            "빌드 출처 증명을 확인하지 못했습니다: {why}\n\
             명령: gh attestation verify {} --repo {} --cert-identity {identity}\n\
             gh 로그인이 만료됐으면 gh auth login 뒤 다시 실행하세요.\n\
             출처 확인 없이 업데이트하려면: lmp update --skip-attestation (sha256은 그대로 확인합니다)",
            update::ASSET,
            update::REPO
        )
    };
    let c = update::run_capture(&mut cmd, "gh", GH_TIMEOUT, 1 << 20).map_err(|e| fail(&e))?;
    if c.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&c.err).into_owned();
    if gh_unknown(&err) {
        return Ok(());
    }
    // gh: 종료 코드 4 = 인증 정보가 아예 없음 (토큰이 무효·만료면 API 오류로 1).
    if c.status.code() == Some(4) {
        return Ok(());
    }
    let text = err + &String::from_utf8_lossy(&c.out);
    let lines = || text.lines().map(str::trim).filter(|l| !l.is_empty());
    let why = lines()
        .find(|l| l.starts_with("Error:"))
        .or_else(|| lines().next_back())
        .map_or_else(
            || format!("gh가 실패했습니다 ({})", c.status),
            str::to_string,
        );
    Err(fail(&why))
}

/// 지금 실행 파일을 `lmp.prev`로 남긴다 (되돌리기용).
fn save_prev(env: EnvFn, l: &Layout) -> Result<(), String> {
    let prev = update::prev_path(env).ok_or("HOME 없음")?;
    let old = fs::read(&l.bin).map_err(|e| format!("지금 실행 파일을 읽지 못했습니다: {e}"))?;
    update::write_private(&prev, &old, 0o700).map_err(|e| {
        format!(
            "이전 실행 파일을 {}에 남기지 못했습니다: {e}",
            disp(env, &prev)
        )
    })?;
    Ok(())
}

/// 바꾸기 직전에 지금 실행 파일을 `lmp.prev`로 남기는 방법.
enum Prev<'a> {
    /// 지금 파일을 복사한다 (받은 실행 파일, 되돌리기).
    Copy,
    /// cargo 전에 써 둔 것을 옮긴다 (D44 ④).
    Staged(&'a mut StagedPrev),
}

/// cargo 방식의 `lmp.prev` 후보 (D44 ④): cargo 전에 지금 실행 파일을 같은 폴더의 임시 이름
/// (`.lmp.prev.lmp-tmp.<pid>.<n>`)으로 써 두고, 실행 파일이 실제로 바뀔 때만 [`StagedPrev::commit`]으로 `lmp.prev`가 된다.
/// 그러지 않고 없어지면 지운다 (신호로 끝나 남으면 다음 실행이 지움). 그동안 이전 `lmp.prev`는 그대로.
struct StagedPrev {
    tmp: PathBuf,
    dest: PathBuf,
    done: bool,
}

impl StagedPrev {
    fn new(env: EnvFn, l: &Layout) -> Result<StagedPrev, String> {
        let dest = update::prev_path(env).ok_or("HOME 없음")?;
        let err = |e: io::Error| {
            format!(
                "이전 실행 파일을 {}에 남기지 못했습니다: {e}",
                disp(env, &dest)
            )
        };
        let old = fs::read(&l.bin).map_err(|e| format!("지금 실행 파일을 읽지 못했습니다: {e}"))?;
        let dir = dest.parent().ok_or("데이터 폴더 없음")?;
        update::ensure_private_dir(dir).map_err(err)?;
        let (tmp, mut f) =
            update::create_staged(dir, std::ffi::OsStr::new(update::PREV_FILE), 0o700)
                .map_err(err)?;
        let staged = StagedPrev {
            tmp,
            dest: dest.clone(),
            done: false,
        };
        f.write_all(&old).and_then(|_| f.sync_all()).map_err(err)?;
        Ok(staged)
    }

    fn commit(&mut self, env: EnvFn) -> Result<(), String> {
        fs::rename(&self.tmp, &self.dest).map_err(|e| {
            format!(
                "이전 실행 파일을 {}에 남기지 못했습니다: {e}",
                disp(env, &self.dest)
            )
        })?;
        self.done = true;
        Ok(())
    }
}

impl Drop for StagedPrev {
    fn drop(&mut self) {
        if !self.done {
            let _ = fs::remove_file(&self.tmp);
        }
    }
}

/// 같은 폴더 임시 파일(0700) → fsync → `--version` 확인 → 이전 파일을 lmp.prev로 → 0755 → rename → 갱신.
/// 바꾸는 자리는 [`swap_path`] (cargo 설치를 가리키는 링크면 그 대상, 링크는 그대로).
fn replace(
    ui: &mut Ui,
    env: EnvFn,
    l: &Layout,
    bytes: &[u8],
    want: &Version,
    prev: Prev,
) -> Result<(), String> {
    let dest = swap_path(l);
    let dir = dest.parent().ok_or("설치 폴더 없음")?;
    let (tmp, mut f) = update::create_staged(dir, std::ffi::OsStr::new("lmp"), 0o700)
        .map_err(|e| format!("{}에 임시 파일을 만들지 못했습니다: {e}", disp(env, dir)))?;
    let cleanup = |e: String| {
        let _ = fs::remove_file(&tmp);
        e
    };
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|e| cleanup(format!("임시 파일에 쓰지 못했습니다: {e}")))?;
    drop(f);
    match run_version(&tmp) {
        Ok(v) if &v == want => {}
        Ok(v) => {
            return Err(cleanup(format!(
                "받은 실행 파일의 버전이 {v}입니다 (릴리스 {want})"
            )));
        }
        Err(e) => {
            return Err(cleanup(format!(
                "받은 실행 파일이 이 컴퓨터에서 실행되지 않습니다: {e}"
            )));
        }
    }
    match prev {
        Prev::Copy => save_prev(env, l).map_err(cleanup)?,
        Prev::Staged(s) => s.commit(env).map_err(cleanup)?,
    }
    platform::fs::set_mode(&tmp, 0o755)
        .and_then(|_| fs::rename(&tmp, &dest))
        .map_err(|e| {
            cleanup(format!(
                "{} 파일을 바꾸지 못했습니다: {e}",
                disp(env, &dest)
            ))
        })?;
    platform::fs::sync_dir(dir);
    refresh(ui, env, l);
    Ok(())
}

/// 새 실행 파일로 `.desktop`·아이콘·설치 기록만 갱신 (`--install --refresh`). 그 버전이 모르는 옵션이면
/// (예: 이 기능 전 버전으로 되돌림) 이 실행 파일에 든 것으로 쓴다. 어느 쪽이든 `참고:`·`오류:` 줄만 보여 준다 (D62).
fn refresh(ui: &mut Ui, env: EnvFn, l: &Layout) {
    let mut cmd = Command::new(&l.bin);
    cmd.args(["--install", "--refresh"]);
    let text = match update::run_capture(&mut cmd, "새 실행 파일", RUN_TIMEOUT, 1 << 20) {
        Ok(c) if c.status.success() => String::from_utf8_lossy(&c.out).into_owned(),
        _ => {
            let mut buf = Vec::new();
            let mut no_input = io::empty();
            let mut quiet = Ui {
                out: &mut buf,
                input: &mut no_input,
                interactive: false,
                yes: true,
            };
            install::write_desktop_icon(&mut quiet, env, l);
            String::from_utf8_lossy(&buf).into_owned()
        }
    };
    say_notes(ui, &text);
}

/// D42 ⑧ (리뷰 L6): 바꾼 뒤 설치 기록의 방식은 그대로 둔다. 새 실행 파일의 `--install --refresh`가 자기 빌드 표시로
/// 방식을 바꿨거나(릴리스 빌드에 표시가 빠진 경우 등) 기록을 쓰지 않았으면 여기서 다시 쓴다.
fn keep_method(ui: &mut Ui, env: EnvFn, l: &Layout, method: Method, v: &Version) {
    let Some(p) = update::record_path(env) else {
        return;
    };
    let rec = update::read_record(env).unwrap_or_default();
    let ver = v.to_string();
    if rec.method == Some(method) && rec.version.as_deref() == Some(ver.as_str()) {
        return;
    }
    let text = update::record_contents(method, &ver, &l.bin);
    if let Err(e) = update::write_private(&p, text.as_bytes(), 0o644) {
        ui.say(&format!(
            "  참고: 설치 기록을 고치지 못했습니다 ({}): {e}",
            disp(env, &p)
        ));
    }
}

fn update_cargo(ui: &mut Ui, env: EnvFn, l: &Layout, r: &Release) -> Result<(), Fail> {
    let Some(cargo) = find_cargo(env) else {
        return Err(Fail::Kept(format!(
            "cargo를 찾을 수 없습니다. Rust를 설치하거나(https://rustup.rs) 미리 빌드한 실행 파일로 바꾸세요: \
             {} 에서 {}을 받아 chmod +x 뒤 ./{} --install",
            update::LATEST_PAGE_URL,
            update::ASSET,
            update::ASSET
        )));
    };
    if l.bin.exists() && !install::is_lmp_binary(&l.bin) {
        return Err(Fail::Kept(format!(
            "{}에 Let Me Prompt가 아닌 다른 프로그램이 있어(LAMMPS의 lmp일 수 있음) 건드리지 않습니다",
            disp(env, &l.bin)
        )));
    }
    let (root, why) = cargo_root(env, l).ok_or("HOME 없음".to_string())?;
    let built = root.join("bin/lmp");
    // 다른 도구가 만든 링크는 건드리지 않는다 (D42 ⑥. update가 묻기 전에 이미 거절, 여기는 방어).
    // cargo가 설치한 그 lmp를 가리키는 링크는 cargo가 대상을 바꾸고 링크는 그대로 (D44 ③).
    if let Some(e) = foreign_link(env, l) {
        return Err(Fail::Kept(e));
    }
    // cargo가 덮어쓸 그 파일인가 (같은 파일, 또는 cargo 설치를 가리키는 링크).
    let inplace = l.bin.is_file() && built.is_file() && install::same_file(&built, &l.bin);
    // D42 ⑦·D44 ④: 지금 실행 파일을 미리 임시 이름으로 써 두고, 실제로 바뀔 때만 lmp.prev로 옮긴다
    // (cargo 실패·Ctrl-C면 이전 lmp.prev가 그대로).
    let mut staged = if l.bin.is_file() {
        Some(StagedPrev::new(env, l)?)
    } else {
        None
    };
    let root_s = root.to_string_lossy().into_owned();
    // D62: cargo의 진행 출력(Compiling …)은 --quiet로 숨긴다. 오류는 cargo가 그대로 표준 오류에 쓴다.
    let args = [
        "install",
        "--git",
        update::GIT_URL,
        "--tag",
        &r.tag,
        "--locked",
        "--force",
        "--quiet",
        "--root",
        &root_s,
    ];
    // 실패 안내에 붙이는 명령과 --root를 고른 근거.
    let with_cmd = |e: String| format!("{e}\n명령: cargo {}\n--root: {why}", args.join(" "));
    step(ui, "소스로 빌드 중 (cargo install, 몇 분 걸릴 수 있습니다)");
    let st = Command::new(&cargo)
        .args(args)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| with_cmd(format!("cargo를 실행하지 못했습니다: {e}")))?;
    if !st.success() {
        // cargo는 빌드에 성공한 뒤에만 실행 파일을 바꾼다.
        return Err(Fail::Kept(with_cmd(format!(
            "cargo install이 실패했습니다 ({st}). cargo가 출력한 오류는 위에 있습니다"
        ))));
    }
    // 여기부터는 cargo가 이미 실행 파일을 바꿨다: "지금 버전 그대로"라고 하지 않는다.
    // 설치 자리가 cargo의 그 파일이면 지금 바뀐 것이므로 lmp.prev로 옮긴다.
    let mut prev_note = String::new();
    if inplace && let Some(s) = staged.as_mut() {
        match s.commit(env) {
            Ok(()) => {
                prev_note = format!(
                    " 바꾸기 전 실행 파일은 {}에 있습니다 (lmp update --rollback).",
                    disp(env, &s.dest)
                );
            }
            Err(e) => ui.say(&format!("  참고: {e}")),
        }
    }
    let changed = format!(
        "cargo install은 끝났습니다: {}가 이미 바뀌었을 수 있습니다.{prev_note}",
        disp(env, &built)
    );
    if !built.is_file() {
        return Err(Fail::Partial(
            with_cmd(format!(
                "cargo install이 만든 실행 파일을 찾지 못했습니다 ({})",
                disp(env, &built)
            )),
            changed,
        ));
    }
    let v = run_version(&built).map_err(|e| Fail::Partial(with_cmd(e), changed.clone()))?;
    if v != r.version {
        return Err(Fail::Partial(
            with_cmd(format!(
                "cargo가 만든 실행 파일의 버전이 {v}입니다 (릴리스 {})",
                r.version
            )),
            changed,
        ));
    }
    if !l.bin.exists() {
        ui.say(&format!(
            "  참고: {}가 없어 cargo 설치만 바꿨습니다 (lmp --install로 설치할 수 있음).",
            disp(env, &l.bin)
        ));
        return Ok(());
    }
    step(ui, "설치 중");
    if install::same_file(&built, &l.bin) {
        refresh(ui, env, l);
        return Ok(());
    }
    // 따로 복사한 설치: 바꾸기 직전에 lmp.prev로 옮긴다.
    let bytes = fs::read(&built).map_err(|e| Fail::Partial(e.to_string(), changed.clone()))?;
    let prev = match staged.as_mut() {
        Some(s) => Prev::Staged(s),
        None => Prev::Copy,
    };
    replace(ui, env, l, &bytes, &r.version, prev).map_err(|e| {
        Fail::Partial(
            e,
            format!(
                "{}는 새 버전 {v}로 바뀌었고 {}는 그대로입니다. 다시 lmp update를 실행하세요.",
                disp(env, &built),
                disp(env, &l.bin)
            ),
        )
    })
}

fn rollback(ui: &mut Ui, env: EnvFn, l: &Layout) -> i32 {
    ui.say("Let Me Prompt 되돌리기");
    if cfg!(windows) {
        ui.say(&format!(
            "윈도우에서는 되돌리기가 없습니다. 이전 버전을 받아 다시 설치하세요: {}",
            update::GIT_URL.to_owned() + "/releases"
        ));
        return 1;
    }
    clean_leftovers(ui, env, l);
    let (method, _) = method(env, l);
    match rollback_inner(ui, env, l) {
        Ok(Some((from, to))) => {
            keep_method(ui, env, l, method, &to);
            ui.say(&format!("되돌리기 성공: {from} → {to}"));
            ui.say("다시 업데이트하려면: lmp update");
            0
        }
        Ok(None) => {
            ui.say("되돌리지 않았습니다. 묻지 않고 되돌리려면: lmp update --rollback --yes");
            1
        }
        Err(e) => {
            say_fail(ui, "되돌리기 실패", &e);
            1
        }
    }
}

fn rollback_inner(
    ui: &mut Ui,
    env: EnvFn,
    l: &Layout,
) -> Result<Option<(Version, Version)>, String> {
    let prev = update::prev_path(env).ok_or("HOME 없음")?;
    if !prev.is_file() {
        return Err(format!(
            "되돌릴 이전 실행 파일이 없습니다 ({}). lmp update로 바꾼 뒤에만 되돌릴 수 있습니다",
            disp(env, &prev)
        ));
    }
    if !install::is_lmp_binary(&prev) {
        return Err(format!(
            "{}가 Let Me Prompt 실행 파일이 아닙니다",
            disp(env, &prev)
        ));
    }
    check_target(env, l)?;
    let to = run_version(&prev).map_err(|e| format!("이전 실행 파일: {e}"))?;
    let from = installed_version(l);
    if !ui.ask(&format!("  되돌릴까요? ({from} → {to})")) {
        return Ok(None);
    }
    step(ui, "되돌리는 중");
    let bytes = fs::read(&prev).map_err(|e| e.to_string())?;
    // replace가 지금 파일을 lmp.prev로 남기므로 한 번 더 되돌리면 다시 새 버전이 된다.
    // cargo 설치를 가리키는 링크면 그 대상을 바꾸고 링크는 그대로 (D44 ③).
    replace(ui, env, l, &bytes, &to, Prev::Copy)?;
    Ok(Some((from, to)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    #[test]
    fn opts() {
        assert_eq!(parse_opts(&a(&["update"])).unwrap(), Opts::default());
        assert_eq!(parse_opts(&a(&["--update"])).unwrap(), Opts::default());
        let o = parse_opts(&a(&["update", "--check"])).unwrap();
        assert!(o.check && !o.rollback);
        let o = parse_opts(&a(&["--update", "--rollback", "-y"])).unwrap();
        assert!(o.rollback && o.yes);
        assert!(parse_opts(&a(&["update", "--check", "--rollback"])).is_err());
        assert!(parse_opts(&a(&["update", "--bogus"])).is_err());
        assert!(parse_opts(&a(&["update", "update"])).is_err());
        assert!(parse_opts(&a(&["update", "f.md"])).is_err());
        let o = parse_opts(&a(&["update", "--skip-attestation", "--yes"])).unwrap();
        assert!(o.skip_attestation && o.yes && !o.check);
        assert!(
            parse_opts(&a(&["update", "--check", "--skip-attestation"]))
                .unwrap()
                .skip_attestation
        );
        assert!(parse_opts(&a(&["update", "--rollback", "--skip-attestation"])).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn cargo_root_detect() {
        use std::os::unix::fs::symlink;
        let d = std::env::temp_dir().join(format!("lmp-upd-cargo-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("root/bin")).unwrap();
        fs::write(d.join("root/bin/lmp"), b"x").unwrap();
        // .crates.toml에 lmp가 없으면 cargo 설치 폴더로 보지 않는다.
        assert_eq!(cargo_root_of(&d.join("root/bin/lmp")), None);
        fs::write(
            d.join("root/.crates.toml"),
            "[v1]\n\"other 1.0.0 (registry+x)\" = [\"other\"]\n",
        )
        .unwrap();
        assert_eq!(cargo_root_of(&d.join("root/bin/lmp")), None);
        fs::write(
            d.join("root/.crates.toml"),
            "[v1]\n\"lmp 0.1.0 (git+https://github.com/kost0806/let-me-prompt?tag=v0.1.0#ab)\" = [\"lmp\"]\n",
        )
        .unwrap();
        let root = fs::canonicalize(d.join("root")).unwrap();
        assert_eq!(cargo_root_of(&d.join("root/bin/lmp")), Some(root.clone()));
        // 저장소 이름이 바뀌기 전(옛 이름 popup-editor)에 설치한 기록도 lmp로 본다 (D54. 주소는 보지 않음).
        fs::write(
            d.join("root/.crates.toml"),
            "[v1]\n\"lmp 0.1.0 (git+https://github.com/kost0806/popup-editor?tag=v0.1.0#ab)\" = [\"lmp\"]\n",
        )
        .unwrap();
        assert_eq!(cargo_root_of(&d.join("root/bin/lmp")), Some(root.clone()));
        // 링크면 가리키는 파일로 본다.
        fs::create_dir_all(d.join("home/.local/bin")).unwrap();
        symlink(d.join("root/bin/lmp"), d.join("home/.local/bin/lmp")).unwrap();
        assert_eq!(cargo_root_of(&d.join("home/.local/bin/lmp")), Some(root));
        // bin 폴더가 아니면 아니다.
        fs::create_dir_all(d.join("root/other")).unwrap();
        fs::write(d.join("root/other/lmp"), b"x").unwrap();
        assert_eq!(cargo_root_of(&d.join("root/other/lmp")), None);
        assert_eq!(cargo_root_of(&d.join("없음/bin/lmp")), None);
        // 기본 폴더 + 외부 링크 판별.
        let home = d.join("home");
        let env = |k: &str| match k {
            "HOME" => Some(home.clone().into_os_string()),
            _ => None,
        };
        let l = Layout::from_env(&env).unwrap();
        // cargo가 설치한 lmp를 가리키는 링크: 외부 링크가 아니고, 그 대상을 바꾼다 (D44 ③).
        assert!(foreign_link(&env, &l).is_none());
        assert!(!is_foreign_link(&l));
        let real = fs::canonicalize(d.join("root/bin/lmp")).unwrap();
        assert_eq!(swap_path(&l), real);
        assert_eq!(
            cargo_root(&env, &l).map(|(r, _)| r),
            Some(fs::canonicalize(d.join("root")).unwrap())
        );
        // cargo와 상관없는 곳을 가리키는 링크: 외부 링크, 바꿀 자리는 링크 자리 그대로(쓰지 않음).
        fs::remove_file(&l.bin).unwrap();
        symlink(d.join("root/other/lmp"), &l.bin).unwrap();
        assert!(foreign_link(&env, &l).unwrap().contains("링크"));
        assert!(is_foreign_link(&l));
        assert_eq!(swap_path(&l), l.bin);
        // 없는 곳을 가리키는 링크도 외부 링크 (lmp update가 거절한다).
        fs::remove_file(&l.bin).unwrap();
        symlink(d.join("없음/lmp"), &l.bin).unwrap();
        assert!(is_foreign_link(&l) && foreign_link(&env, &l).is_some());
        fs::remove_file(&l.bin).unwrap();
        fs::write(&l.bin, b"x").unwrap();
        assert!(foreign_link(&env, &l).is_none());
        assert!(!is_foreign_link(&l));
        assert_eq!(swap_path(&l), l.bin);
        // 설치한 lmp가 cargo 것이 아니면 (그리고 시험 실행 파일도 아님) 기본 폴더.
        assert_eq!(
            cargo_root(&env, &l).map(|(r, _)| r),
            Some(home.join(".cargo"))
        );
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn gh_version_and_errors() {
        assert_eq!(
            parse_gh_version(
                "gh version 2.89.0 (2026-03-26)\nhttps://github.com/cli/cli/releases/tag/v2.89.0\n"
            ),
            Some((2, 89, 0))
        );
        assert_eq!(
            parse_gh_version("gh version 2.49.0-rc.1 (2024-04-01)"),
            Some((2, 49, 0))
        );
        assert_eq!(parse_gh_version("gh version v2.45.0"), Some((2, 45, 0)));
        assert_eq!(parse_gh_version("gh version DEV"), None);
        assert_eq!(parse_gh_version("gh version 2.49"), None);
        assert_eq!(parse_gh_version("something else 2.89.0"), None);
        assert_eq!(parse_gh_version(""), None);
        for (v, old) in [
            ((2, 45, 0), true),
            ((2, 48, 9), true),
            ((1, 99, 0), true),
            ((2, 49, 0), false),
            ((2, 100, 0), false),
            ((3, 0, 0), false),
        ] {
            assert_eq!(gh_too_old(v), old, "{v:?}");
        }
        // gh 2.89에서 본 문구 그대로.
        assert!(gh_unknown(
            "unknown flag: --cert-identity\n\nUsage:  gh attestation verify ..."
        ));
        assert!(gh_unknown(
            "unknown command \"attestation\" for \"gh\"\n\nDid you mean this?\n\tapi\n"
        ));
        assert!(gh_unknown("unknown shorthand flag: 'i' in -i"));
        assert!(!gh_unknown("Error: failed to fetch attestations: HTTP 404"));
        assert!(!gh_unknown(
            "Error: verifying: no match\nunknown flag: --cert-identity"
        ));
        assert!(!gh_unknown(
            "To get started with GitHub CLI, please run:  gh auth login"
        ));
    }

    fn said(f: impl FnOnce(&mut Ui)) -> String {
        let mut out = Vec::new();
        let mut input = io::empty();
        let mut ui = Ui {
            out: &mut out,
            input: &mut input,
            interactive: false,
            yes: false,
        };
        f(&mut ui);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn output_shape() {
        // D62: 실패는 머리 + 첫 줄, 나머지 줄은 들여 쓴다.
        assert_eq!(
            said(|ui| say_fail(ui, "업데이트 실패", "까닭\n주소: https://x")),
            "업데이트 실패: 까닭\n  주소: https://x\n"
        );
        assert_eq!(
            said(|ui| say_fail(ui, "되돌리기 실패", "까닭")),
            "되돌리기 실패: 까닭\n"
        );
        // 새 실행 파일의 갱신 출력에서는 참고·오류 줄만.
        let refresh = "Let Me Prompt 9.9.9 앱 목록 항목·아이콘 갱신\n  앱 목록 항목: ~/a.desktop\n  \
                       참고: ~/.bashrc의 VISUAL 줄이 예전 것입니다.\n  오류: 아이콘을 쓰지 못했습니다\n";
        assert_eq!(
            said(|ui| say_notes(ui, refresh)),
            "  참고: ~/.bashrc의 VISUAL 줄이 예전 것입니다.\n  오류: 아이콘을 쓰지 못했습니다\n"
        );
        // 확인 실패: 물은 곳마다 까닭과 주소, API 요청 한도면 안내.
        let e = update::LatestError {
            tried: vec![
                update::Tried {
                    name: update::API_NAME,
                    url: "https://api.github.com/l".into(),
                    error: update::GetError::Status {
                        code: 429,
                        url: "https://api.github.com/l".into(),
                    },
                },
                update::Tried {
                    name: update::WEB_NAME,
                    url: "https://github.com/l".into(),
                    error: "시간 초과 (20초)".to_string().into(),
                },
            ],
        };
        let text = said(|ui| say_tried(ui, &e));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "  GitHub API: 서버 응답 429");
        assert_eq!(lines[1], "    https://api.github.com/l");
        assert!(lines[2].starts_with("    요청 한도에 걸렸을 수 있습니다"));
        assert!(lines[3].ends_with("잠시 뒤 다시 실행하세요."));
        assert_eq!(
            lines[4..],
            ["  github.com: 시간 초과 (20초)", "    https://github.com/l"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn cargo_dirs() {
        let e = |k: &str| match k {
            "HOME" => Some(OsString::from("/h")),
            _ => None,
        };
        assert_eq!(cargo_bin_dir(&e), Some(PathBuf::from("/h/.cargo/bin")));
        let e = |k: &str| match k {
            "HOME" => Some(OsString::from("/h")),
            "CARGO_HOME" => Some(OsString::from("/c")),
            _ => None,
        };
        assert_eq!(cargo_bin_dir(&e), Some(PathBuf::from("/c/bin")));
        let e = |k: &str| match k {
            "CARGO_HOME" => Some(OsString::from("/c")),
            "CARGO_INSTALL_ROOT" => Some(OsString::from("/r")),
            _ => None,
        };
        assert_eq!(cargo_bin_dir(&e), Some(PathBuf::from("/r/bin")));
    }
}
