//! `lmp update` / `lmp --update` (UPD-1~4, D37). 터미널 모드라 안내를 출력한다 (INS-1처럼, INT-8은 편집 모드 규칙).
//!
//! - `lmp update`            새 버전이 있으면 받아서 바꾼다 (묻는다. `--yes`면 묻지 않음)
//! - `lmp update --check`    확인만
//! - `lmp update --rollback` 바로 전 실행 파일로 되돌린다
//!
//! 종료 코드: 0 = 바꿈 또는 이미 최신(확인만이면 확인 성공), 1 = 실패(지금 버전 그대로), 2 = 잘못된 옵션.
//! 화면이 없어도 된다 (SSH). 받는 흐름: 최신 공개 릴리스 확인 → 실행 파일·`.sha256` 받기 → sha256 확인 →
//! (`gh`가 있으면) 출처 증명 확인 → `~/.local/bin`에 임시 파일(O_EXCL, 0700)로 쓰고 fsync → 그 파일을 `--version`으로
//! 실행해 버전 확인 → 지금 파일을 `$XDG_DATA_HOME/lmp/lmp.prev`로 남김 → 0755 + rename → 새 실행 파일로
//! `--install --refresh`(.desktop·아이콘·설치 기록만).

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::install::{self, Layout, Ui};
use crate::paths::EnvFn;
use crate::update::{self, Client, Method, Release, Version};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Opts {
    pub check: bool,
    pub rollback: bool,
    pub yes: bool,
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
            _ => return Err(format!("알 수 없는 인자: {s} (lmp --help 참고)")),
        }
    }
    if o.check && o.rollback {
        return Err("--check와 --rollback은 같이 쓸 수 없습니다".into());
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
        update(&mut ui, &env, &layout, opts.check)
    };
    let _ = ui.out.flush();
    code
}

fn disp(env: EnvFn, p: &Path) -> String {
    crate::paths::display(env, p)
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

/// `cargo install`이 실행 파일을 두는 폴더: `$CARGO_INSTALL_ROOT/bin` > `$CARGO_HOME/bin` > `~/.cargo/bin`.
fn cargo_bin_dir(env: EnvFn) -> Option<PathBuf> {
    let abs = |k: &str| env(k).map(PathBuf::from).filter(|p| p.is_absolute());
    abs("CARGO_INSTALL_ROOT")
        .or_else(|| abs("CARGO_HOME"))
        .or_else(|| abs("HOME").map(|h| h.join(".cargo")))
        .map(|d| d.join("bin"))
}

fn find_cargo(env: EnvFn) -> Option<PathBuf> {
    update::find_in_path(env, "cargo").or_else(|| {
        cargo_bin_dir(env)
            .map(|d| d.join("cargo"))
            .filter(|p| p.is_file())
    })
}

/// 실행 파일을 `--version`으로 한 번 실행해 본다.
fn run_version(bin: &Path) -> Result<Version, String> {
    let dir = update::TempDir::new().map_err(|e| e.to_string())?;
    let out_p = dir.0.join("out");
    let out = fs::File::create(&out_p).map_err(|e| e.to_string())?;
    let mut child = Command::new(bin)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("실행하지 못했습니다: {e}"))?;
    let st = update::wait_with_deadline(&mut child, RUN_TIMEOUT)?;
    let text = fs::read_to_string(&out_p).unwrap_or_default();
    if !st.success() {
        return Err(format!("--version이 실패했습니다 ({st})"));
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

fn update(ui: &mut Ui, env: EnvFn, l: &Layout, check_only: bool) -> i32 {
    let (method, why) = method(env, l);
    let current = installed_version(l);
    ui.say(&format!(
        "Let Me Prompt 업데이트{} (지금 {current})",
        if check_only { " 확인" } else { "" }
    ));
    ui.say(&format!("  설치 방식: {} ({why})", method.label()));
    let (url, test) = update::latest_url(env);
    if test {
        ui.say(&format!("  확인 주소: {url} ({} 시험용)", update::ENV_URL));
    }
    let Some(client) = Client::new(env, test) else {
        ui.say("  오류: curl 또는 wget이 필요합니다. 설치한 뒤 다시 실행하세요 (예: sudo apt install curl).");
        return 1;
    };
    let release = match update::fetch_latest(&client, &url, CHECK_TIMEOUT) {
        Ok(Some(r)) => r,
        Ok(None) => {
            ui.say("  공개된 릴리스가 아직 없습니다 (GitHub Releases). 지금 버전을 그대로 씁니다.");
            return 1;
        }
        Err(e) => {
            ui.say(&format!("  오류: 새 버전을 확인하지 못했습니다: {e}"));
            return 1;
        }
    };
    if release.version <= current {
        ui.say(&format!(
            "  이미 최신입니다 (최신 공개 릴리스 {}).",
            release.version
        ));
        return 0;
    }
    if check_only {
        ui.say(&format!(
            "  새 버전 {}가 있어요. 바꾸려면: lmp update",
            release.version
        ));
        return 0;
    }
    if !ui.ask(&format!("  {current} → {}로 바꿀까요?", release.version)) {
        ui.say("  바꾸지 않았습니다. 묻지 않고 바꾸려면: lmp update --yes");
        return 1;
    }
    let res = match method {
        Method::Release => update_release(ui, env, &client, l, &release),
        Method::Cargo => update_cargo(ui, env, l, &release),
    };
    match res {
        Ok(()) => {
            ui.say("");
            ui.say(&format!(
                "{current} → {}로 바꿨습니다. 이미 떠 있는 창은 닫을 때까지 이전 버전으로 동작합니다.",
                release.version
            ));
            ui.say("되돌리려면: lmp update --rollback");
            0
        }
        Err(e) => {
            ui.say(&format!("  오류: {e}"));
            ui.say("지금 버전을 그대로 둡니다.");
            1
        }
    }
}

/// 바꿀 자리(`~/.local/bin/lmp`)가 있고 lmp인가 (D29).
fn check_target(env: EnvFn, l: &Layout) -> Result<(), String> {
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
) -> Result<(), String> {
    check_target(env, l)?;
    if std::env::consts::ARCH != "x86_64" {
        return Err(format!(
            "이 컴퓨터({})용 미리 빌드한 실행 파일이 없습니다. 소스로 설치하세요",
            std::env::consts::ARCH
        ));
    }
    let asset = r
        .asset_url
        .as_deref()
        .ok_or_else(|| format!("릴리스 {}에 {}이 없습니다", r.tag, update::ASSET))?;
    let sha_url = r
        .sha_url
        .as_deref()
        .ok_or_else(|| format!("릴리스 {}에 {}이 없습니다", r.tag, update::ASSET_SHA))?;
    ui.say(&format!("  받는 중: {asset}"));
    let bytes = client
        .get(asset, "application/octet-stream", ASSET_TIMEOUT, ASSET_MAX)?
        .ok_or("실행 파일이 없습니다 (404)")?;
    if let Some(n) = r.asset_size
        && n != bytes.len() as u64
    {
        return Err(format!(
            "받은 크기가 다릅니다 ({}바이트, 릴리스 {n}바이트)",
            bytes.len()
        ));
    }
    let sha_text = client
        .get(sha_url, "application/octet-stream", CHECK_TIMEOUT, 4096)?
        .ok_or("sha256 파일이 없습니다 (404)")?;
    let want = update::parse_sha256_file(&String::from_utf8_lossy(&sha_text))?;
    let got = crate::sha256::hex(&bytes);
    if got != want {
        return Err(format!(
            "sha256이 맞지 않습니다 (받는 중 손상되었을 수 있음). 받은 파일 {got}, 릴리스 {want}"
        ));
    }
    ui.say(&format!("  sha256 확인: {got}"));
    if !install::is_lmp_bytes(&bytes) {
        return Err("받은 파일이 Let Me Prompt 실행 파일이 아닙니다".into());
    }
    verify_attestation(ui, env, &bytes)?;
    replace(ui, env, l, &bytes, &r.version)
}

/// `gh`가 있으면 빌드 출처 증명 확인 (D35). 없으면 건너뛰었다고 알린다.
fn verify_attestation(ui: &mut Ui, env: EnvFn, bytes: &[u8]) -> Result<(), String> {
    let Some(gh) = update::find_in_path(env, "gh") else {
        ui.say("  빌드 출처 증명: gh가 없어 건너뜀 (확인하려면 GitHub CLI를 설치하세요)");
        return Ok(());
    };
    let dir = update::TempDir::new().map_err(|e| e.to_string())?;
    let f = dir.0.join(update::ASSET);
    fs::write(&f, bytes).map_err(|e| e.to_string())?;
    let log = dir.0.join("gh.log");
    let lf = fs::File::create(&log).map_err(|e| e.to_string())?;
    let lf2 = lf.try_clone().map_err(|e| e.to_string())?;
    let mut child = Command::new(&gh)
        .args(["attestation", "verify"])
        .arg(&f)
        .args(["--repo", update::REPO])
        .stdin(Stdio::null())
        .stdout(lf)
        .stderr(lf2)
        .spawn()
        .map_err(|e| format!("gh를 실행하지 못했습니다: {e}"))?;
    let st = update::wait_with_deadline(&mut child, Duration::from_secs(120))?;
    let text = fs::read_to_string(&log).unwrap_or_default();
    if st.success() {
        ui.say(&format!(
            "  빌드 출처 증명: 확인함 (gh attestation verify --repo {})",
            update::REPO
        ));
        return Ok(());
    }
    let lower = text.to_lowercase();
    if lower.contains("gh auth login") || lower.contains("authenticat") {
        ui.say("  빌드 출처 증명: gh에 로그인돼 있지 않아 건너뜀 (gh auth login 뒤 확인됩니다)");
        return Ok(());
    }
    Err(format!(
        "빌드 출처 증명을 확인하지 못했습니다 (gh attestation verify): {}",
        text.lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim()
    ))
}

/// 같은 폴더 임시 파일(0700) → fsync → `--version` 확인 → 이전 파일을 lmp.prev로 → 0755 → rename → 갱신.
fn replace(
    ui: &mut Ui,
    env: EnvFn,
    l: &Layout,
    bytes: &[u8],
    want: &Version,
) -> Result<(), String> {
    let dir = l.bin.parent().ok_or("설치 폴더 없음")?;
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
        Ok(v) if &v == want => ui.say(&format!("  새 실행 파일 실행 확인: lmp {v}")),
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
    // 이전 실행 파일을 남긴다 (되돌리기용).
    let prev = update::prev_path(env).ok_or_else(|| cleanup("HOME 없음".into()))?;
    let old =
        fs::read(&l.bin).map_err(|e| cleanup(format!("지금 실행 파일을 읽지 못했습니다: {e}")))?;
    update::write_private(&prev, &old, 0o700).map_err(|e| {
        cleanup(format!(
            "이전 실행 파일을 {}에 남기지 못했습니다: {e}",
            disp(env, &prev)
        ))
    })?;
    ui.say(&format!("  이전 실행 파일: {}", disp(env, &prev)));
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))
        .and_then(|_| fs::rename(&tmp, &l.bin))
        .map_err(|e| cleanup(format!("바꾸지 못했습니다: {e}")))?;
    if let Ok(d) = fs::File::open(dir) {
        let _ = d.sync_all();
    }
    ui.say(&format!("  바꿈: {}", disp(env, &l.bin)));
    refresh(ui, env, l);
    Ok(())
}

/// 새 실행 파일로 `.desktop`·아이콘·설치 기록만 갱신 (`--install --refresh`). 그 버전이 모르는 옵션이면
/// (예: 이 기능 전 버전으로 되돌림) 이 실행 파일에 든 것으로 쓴다.
fn refresh(ui: &mut Ui, env: EnvFn, l: &Layout) {
    let out = Command::new(&l.bin)
        .args(["--install", "--refresh"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() => {
            for line in String::from_utf8_lossy(&o.stdout).lines().skip(1) {
                ui.say(&format!("  {}", line.trim_start()));
            }
        }
        _ => {
            ui.say(
                "  새 실행 파일이 갱신 모드를 몰라 이 실행 파일에 든 앱 목록 항목·아이콘을 씁니다:",
            );
            install::write_desktop_icon(ui, env, l);
        }
    }
}

fn update_cargo(ui: &mut Ui, env: EnvFn, l: &Layout, r: &Release) -> Result<(), String> {
    let Some(cargo) = find_cargo(env) else {
        return Err(format!(
            "cargo를 찾을 수 없습니다. Rust를 설치하거나(https://rustup.rs) 미리 빌드한 실행 파일로 바꾸세요: \
             {} 에서 {}을 받아 chmod +x 뒤 ./{} --install",
            "https://github.com/kost0806/popup-editor/releases/latest",
            update::ASSET,
            update::ASSET
        ));
    };
    if l.bin.exists() && !install::is_lmp_binary(&l.bin) {
        return Err(format!(
            "{}에 Let Me Prompt가 아닌 다른 프로그램이 있어(LAMMPS의 lmp일 수 있음) 건드리지 않습니다",
            disp(env, &l.bin)
        ));
    }
    ui.say(&format!(
        "  실행: cargo install --git {} --tag {} --locked --force",
        update::GIT_URL,
        r.tag
    ));
    let st = Command::new(&cargo)
        .args([
            "install",
            "--git",
            update::GIT_URL,
            "--tag",
            &r.tag,
            "--locked",
            "--force",
        ])
        .stdin(Stdio::null())
        .status()
        .map_err(|e| format!("cargo를 실행하지 못했습니다: {e}"))?;
    if !st.success() {
        return Err(format!("cargo install이 실패했습니다 ({st})"));
    }
    let built = cargo_bin_dir(env)
        .map(|d| d.join("lmp"))
        .filter(|p| p.is_file())
        .ok_or("cargo install이 만든 실행 파일을 찾지 못했습니다")?;
    let v = run_version(&built)?;
    if v != r.version {
        return Err(format!(
            "cargo가 만든 실행 파일의 버전이 {v}입니다 (릴리스 {})",
            r.version
        ));
    }
    ui.say(&format!("  새 실행 파일: {} (lmp {v})", disp(env, &built)));
    if !l.bin.exists() {
        ui.say(&format!(
            "  {}가 없어 cargo 설치만 바꿨습니다 (lmp --install로 설치할 수 있음).",
            disp(env, &l.bin)
        ));
        return Ok(());
    }
    if install::same_file(&built, &l.bin) {
        refresh(ui, env, l);
        return Ok(());
    }
    let bytes = fs::read(&built).map_err(|e| e.to_string())?;
    replace(ui, env, l, &bytes, &r.version)
}

fn rollback(ui: &mut Ui, env: EnvFn, l: &Layout) -> i32 {
    ui.say("Let Me Prompt 되돌리기");
    match rollback_inner(ui, env, l) {
        Ok(Some((from, to))) => {
            ui.say("");
            ui.say(&format!(
                "{from} → {to}로 되돌렸습니다. 다시 바꾸려면: lmp update"
            ));
            0
        }
        Ok(None) => {
            ui.say("  되돌리지 않았습니다. 묻지 않고 되돌리려면: lmp update --rollback --yes");
            1
        }
        Err(e) => {
            ui.say(&format!("  오류: {e}"));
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
    if !ui.ask(&format!("  {from} → {to}로 되돌릴까요?")) {
        return Ok(None);
    }
    let bytes = fs::read(&prev).map_err(|e| e.to_string())?;
    // replace가 지금 파일을 lmp.prev로 남기므로 한 번 더 되돌리면 다시 새 버전이 된다.
    replace(ui, env, l, &bytes, &to)?;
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
    }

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
