//! 업데이트의 공통 부분 (UPD-1~6, D37, D38). GTK 없음.
//!
//! - 버전 비교(semver), GitHub `releases/latest` 응답 읽기, `.sha256` 파일 읽기, 받는 곳(호스트) 검사.
//! - 설치 기록 `$XDG_DATA_HOME/lmp/install.toml` (UPD-2)과 자동 확인 상태 `$XDG_STATE_HOME/lmp/update-check.toml` (UPD-5).
//! - HTTP: 시스템 `curl`(없으면 `wget`)을 실행한다 (D38, docs/DEV.md "업데이트"의 비교 표).
//!   셸을 거치지 않고 인자 배열로 넘기며(`Command`), 리다이렉트는 도구가 따라가지 않게 하고 여기서 한 단계씩
//!   호스트를 검사한 뒤 따라간다. 사용자 설정 파일(`~/.curlrc`, `~/.wgetrc`)은 읽지 않게 한다.
//! - 편집 창의 하루 한 번 확인 ([`background_check`])은 백그라운드 스레드에서 부르고, 터미널에 아무것도 쓰지 않는다 (INT-8).
//!
//! `lmp update` 명령의 흐름(받기·확인·교체·되돌리기)은 [`crate::update_cli`].

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::paths::EnvFn;

pub const REPO: &str = "kost0806/popup-editor";
pub const GIT_URL: &str = "https://github.com/kost0806/popup-editor";
pub const LATEST_URL: &str = "https://api.github.com/repos/kost0806/popup-editor/releases/latest";
/// 릴리스 자산 이름 (D29, release.yml).
pub const ASSET: &str = "lmp-x86_64-linux";
pub const ASSET_SHA: &str = "lmp-x86_64-linux.sha256";
/// 받는 곳 (UPD-3). 리다이렉트도 이 안에서만 따라간다.
pub const ALLOWED_HOSTS: [&str; 4] = [
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
/// 시험용 확인 주소 (UPD-5). `http://127.0.0.1`·`http://localhost`만 http를 허용한다.
pub const ENV_URL: &str = "LMP_UPDATE_URL";
/// `0`이면 편집 창의 자동 확인을 끈다 (시험·CI).
pub const ENV_CHECK: &str = "LMP_UPDATE_CHECK";
pub const RECORD_FILE: &str = "install.toml";
pub const PREV_FILE: &str = "lmp.prev";
pub const STATE_FILE: &str = "update-check.toml";
/// 자동 확인 간격, 같은 버전 알림 간격 (하루).
pub const DAY_S: i64 = 24 * 3600;
/// 편집 창 자동 확인의 시간 한도 (UPD-5).
pub const BACKGROUND_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_REDIRECTS: usize = 5;

/// 이 실행 파일을 빌드한 방식. release.yml이 빌드 단계에서 `LMP_BUILD_SOURCE=release`를 준다 (UPD-2).
pub const BUILD_SOURCE: Option<&str> = option_env!("LMP_BUILD_SOURCE");

pub fn user_agent() -> String {
    format!("lmp/{}", env!("CARGO_PKG_VERSION"))
}

// --- 버전 ------------------------------------------------------------------------

/// semver 버전 (`1.2.3`, `1.2.3-rc.1`). 앞의 `v`와 뒤의 `+빌드`는 무시한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<String>,
}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let num = |p: &str| -> Option<u64> {
            if p.is_empty()
                || !p.bytes().all(|b| b.is_ascii_digit())
                || (p.len() > 1 && p.starts_with('0'))
            {
                return None;
            }
            p.parse().ok()
        };
        let mut it = core.split('.');
        let v = Version {
            major: num(it.next()?)?,
            minor: num(it.next()?)?,
            patch: num(it.next()?)?,
            pre: match pre {
                Some(p) => {
                    let ids: Vec<String> = p.split('.').map(str::to_string).collect();
                    if ids.iter().any(|i| {
                        i.is_empty() || !i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    }) {
                        return None;
                    }
                    ids
                }
                None => Vec::new(),
            },
        };
        if it.next().is_some() {
            return None;
        }
        Some(v)
    }

    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo.toml 버전")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    /// semver 2.0 우선순위: 사전 릴리스는 같은 번호의 정식보다 낮다.
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        (self.major, self.minor, self.patch)
            .cmp(&(o.major, o.minor, o.patch))
            .then_with(|| match (self.pre.is_empty(), o.pre.is_empty()) {
                (true, true) => Equal,
                (true, false) => Greater,
                (false, true) => Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&o.pre) {
                        let c = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Less,
                            (Err(_), Ok(_)) => Greater,
                            (Err(_), Err(_)) => a.cmp(b),
                        };
                        if c != Equal {
                            return c;
                        }
                    }
                    self.pre.len().cmp(&o.pre.len())
                }
            })
    }
}

/// `lmp --version` 출력(`lmp 1.2.3`)에서 버전.
pub fn parse_version_output(out: &str) -> Option<Version> {
    let line = out.lines().next()?.trim();
    Version::parse(line.strip_prefix("lmp ")?)
}

// --- 설치 방식과 기록 (UPD-2) ------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// GitHub Releases의 미리 빌드한 실행 파일.
    Release,
    /// 소스 설치 (`cargo install --git` 또는 직접 빌드).
    Cargo,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Release => "release",
            Method::Cargo => "cargo",
        }
    }
    pub fn parse(s: &str) -> Option<Method> {
        match s {
            "release" => Some(Method::Release),
            "cargo" => Some(Method::Cargo),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Method::Release => "GitHub Releases 실행 파일",
            Method::Cargo => "소스 설치 (cargo)",
        }
    }
}

/// 이 실행 파일의 빌드 방식 (`option_env!`, 없으면 소스 빌드).
pub fn build_method() -> Method {
    match BUILD_SOURCE {
        Some("release") => Method::Release,
        _ => Method::Cargo,
    }
}

/// `install.toml`. 모르는 키·잘못된 값은 무시한다 (UPD-6).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallRecord {
    pub method: Option<Method>,
    pub version: Option<String>,
    pub path: Option<PathBuf>,
}

pub fn record_path(env: EnvFn) -> Option<PathBuf> {
    crate::paths::data_dir(env).map(|d| d.join(RECORD_FILE))
}

pub fn prev_path(env: EnvFn) -> Option<PathBuf> {
    crate::paths::data_dir(env).map(|d| d.join(PREV_FILE))
}

pub fn state_path(env: EnvFn) -> Option<PathBuf> {
    crate::paths::state_dir(env).map(|d| d.join(STATE_FILE))
}

fn toml_doc(src: &str) -> Option<toml_edit::DocumentMut> {
    src.parse::<toml_edit::DocumentMut>().ok()
}

fn toml_str(doc: &toml_edit::DocumentMut, k: &str) -> Option<String> {
    doc.get(k)?.as_str().map(str::to_string)
}

fn toml_int(doc: &toml_edit::DocumentMut, k: &str) -> Option<i64> {
    doc.get(k)?.as_integer()
}

fn toml_quote(s: &str) -> String {
    toml_edit::Value::from(s).to_string().trim().to_string()
}

pub fn parse_record(src: &str) -> InstallRecord {
    let Some(doc) = toml_doc(src) else {
        return InstallRecord::default();
    };
    InstallRecord {
        method: toml_str(&doc, "method").and_then(|s| Method::parse(&s)),
        version: toml_str(&doc, "version"),
        path: toml_str(&doc, "path")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute()),
    }
}

pub fn record_contents(method: Method, version: &str, path: &Path) -> String {
    format!(
        "# lmp --install이 남긴 설치 기록. lmp update가 설치 방식을 고를 때 읽는다.\n\
         method = {}  # release | cargo\nversion = {}\npath = {}\n",
        toml_quote(method.as_str()),
        toml_quote(version),
        toml_quote(&path.to_string_lossy())
    )
}

pub fn read_record(env: EnvFn) -> Option<InstallRecord> {
    let p = record_path(env)?;
    let s = fs::read_to_string(p).ok()?;
    Some(parse_record(&s))
}

// --- 자동 확인 상태 (UPD-5) ----------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckState {
    /// 마지막으로 확인한(시도한) 때, 유닉스 초.
    pub last_check: Option<i64>,
    /// 그때 본 최신 버전.
    pub latest: Option<String>,
    /// 마지막으로 알린 버전과 때.
    pub notified_version: Option<String>,
    pub notified_at: Option<i64>,
}

pub fn parse_state(src: &str) -> CheckState {
    let Some(doc) = toml_doc(src) else {
        return CheckState::default();
    };
    CheckState {
        last_check: toml_int(&doc, "last_check"),
        latest: toml_str(&doc, "latest"),
        notified_version: toml_str(&doc, "notified_version"),
        notified_at: toml_int(&doc, "notified_at"),
    }
}

pub fn state_contents(s: &CheckState) -> String {
    let mut out =
        String::from("# lmp 편집 창의 업데이트 자동 확인 기록 (하루 한 번). 지워도 된다.\n");
    if let Some(t) = s.last_check {
        out.push_str(&format!("last_check = {t}\n"));
    }
    if let Some(v) = &s.latest {
        out.push_str(&format!("latest = {}\n", toml_quote(v)));
    }
    if let Some(v) = &s.notified_version {
        out.push_str(&format!("notified_version = {}\n", toml_quote(v)));
    }
    if let Some(t) = s.notified_at {
        out.push_str(&format!("notified_at = {t}\n"));
    }
    out
}

/// 확인할 때가 됐는가 (하루 한 번). 시계가 뒤로 갔으면(미래 시각) 확인한다.
pub fn check_due(s: &CheckState, now: i64) -> bool {
    match s.last_check {
        Some(t) => now - t >= DAY_S || t > now,
        None => true,
    }
}

/// 이 버전을 지금 알릴까 (같은 버전은 하루 한 번까지).
pub fn should_notify(s: &CheckState, latest: &Version, current: &Version, now: i64) -> bool {
    if latest <= current {
        return false;
    }
    let same = s
        .notified_version
        .as_deref()
        .and_then(Version::parse)
        .is_some_and(|v| &v == latest);
    match (same, s.notified_at) {
        (true, Some(t)) => now - t >= DAY_S || t > now,
        _ => true,
    }
}

pub fn now_s() -> i64 {
    crate::timeutil::now_ms() / 1000
}

/// 0700 폴더를 만든다 (이미 있으면 그대로).
pub fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    if let Some(p) = dir.parent() {
        fs::create_dir_all(p)?;
    }
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

/// 같은 폴더에 새로 만든 임시 파일(O_EXCL·O_NOFOLLOW, `mode`) → fsync → rename. 폴더는 0700으로 만든다.
pub fn write_private(path: &Path, data: &[u8], mode: u32) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("상위 폴더 없음"))?;
    ensure_private_dir(dir)?;
    let (tmp, mut f) = create_staged(dir, path.file_name().unwrap_or_default(), mode)?;
    let res = (|| {
        f.write_all(data)?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// `dir`에 `.{name}.lmp-tmp.<pid>.<n>`을 새로 만든다 (O_EXCL·O_NOFOLLOW·O_CLOEXEC, `mode`).
pub fn create_staged(
    dir: &Path,
    name: &std::ffi::OsStr,
    mode: u32,
) -> io::Result<(PathBuf, fs::File)> {
    let name = name.to_string_lossy();
    let mut attempt = 0u32;
    loop {
        let tmp = dir.join(format!(".{name}.lmp-tmp.{}.{attempt}", std::process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&tmp)
        {
            Ok(f) => {
                // umask와 상관없이 정한 권한으로.
                f.set_permissions(fs::Permissions::from_mode(mode))?;
                return Ok((tmp, f));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && attempt < 16 => attempt += 1,
            Err(e) => return Err(e),
        }
    }
}

pub fn read_state(env: EnvFn) -> CheckState {
    state_path(env)
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| parse_state(&s))
        .unwrap_or_default()
}

pub fn write_state(env: EnvFn, s: &CheckState) -> io::Result<()> {
    let p = state_path(env).ok_or_else(|| io::Error::other("HOME 없음"))?;
    write_private(&p, state_contents(s).as_bytes(), 0o600)
}

// --- 주소 검사 (UPD-3) ---------------------------------------------------------------

/// `scheme://host[:port]/...`를 나눈다. 사용자 정보(`@`)가 있거나 형식이 이상하면 `None`.
pub fn split_url(url: &str) -> Option<(&str, &str, Option<u16>, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    if authority.is_empty() || authority.contains('@') || authority.contains('[') {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, Some(p.parse::<u16>().ok()?)),
        None => (authority, None),
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return None;
    }
    if url.bytes().any(|b| b.is_ascii_control() || b == b' ') {
        return None;
    }
    Some((scheme, host, port, path))
}

fn is_loopback_host(h: &str) -> bool {
    h == "127.0.0.1" || h.eq_ignore_ascii_case("localhost")
}

pub fn is_loopback_url(url: &str) -> bool {
    split_url(url).is_some_and(|(_, h, _, _)| is_loopback_host(h))
}

/// 받아도 되는 주소인가. `test`(시험용 `LMP_UPDATE_URL`을 쓸 때)면 `http://127.0.0.1`·`http://localhost`도 허용.
pub fn check_url(url: &str, test: bool) -> Result<(), String> {
    let Some((scheme, host, port, _)) = split_url(url) else {
        return Err(format!("주소 형식이 올바르지 않습니다: {url}"));
    };
    let host_l = host.to_ascii_lowercase();
    if scheme == "https"
        && ALLOWED_HOSTS.contains(&host_l.as_str())
        && port.is_none_or(|p| p == 443)
    {
        return Ok(());
    }
    if test && scheme == "http" && is_loopback_host(host) {
        return Ok(());
    }
    Err(format!(
        "허용하지 않는 주소입니다: {url} (https://로 시작하는 {} 만 받습니다)",
        ALLOWED_HOSTS.join(", ")
    ))
}

/// 리다이렉트 `Location`을 절대 주소로 (절대 주소 또는 `/`로 시작하는 경로만).
pub fn resolve_location(base: &str, loc: &str) -> Option<String> {
    let loc = loc.trim();
    if loc.starts_with("https://") || loc.starts_with("http://") {
        return Some(loc.to_string());
    }
    if loc.starts_with('/') && !loc.starts_with("//") {
        let (scheme, rest) = base.split_once("://")?;
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        return Some(format!("{scheme}://{}{loc}", &rest[..end]));
    }
    None
}

// --- 릴리스 응답 -------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
    pub sha_url: Option<String>,
}

/// `releases/latest` JSON. 초안·사전 릴리스는 받지 않는다 (API가 원래 주지 않지만 한 번 더).
pub fn parse_release(body: &[u8]) -> Result<Release, String> {
    let v: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| format!("응답을 읽지 못했습니다 ({e})"))?;
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or("응답에 tag_name이 없습니다")?
        .to_string();
    if v.get("draft").and_then(|d| d.as_bool()) == Some(true) {
        return Err("초안 릴리스입니다".into());
    }
    if v.get("prerelease").and_then(|d| d.as_bool()) == Some(true) {
        return Err("사전 릴리스입니다".into());
    }
    // 태그는 cargo 인자로도 쓰므로 모양을 좁힌다.
    if tag.starts_with('-')
        || !tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
    {
        return Err(format!("태그 이름이 이상합니다: {tag}"));
    }
    let version =
        Version::parse(&tag).ok_or_else(|| format!("태그가 버전 형식이 아닙니다: {tag}"))?;
    let mut r = Release {
        tag,
        version,
        asset_url: None,
        asset_size: None,
        sha_url: None,
    };
    for a in v
        .get("assets")
        .and_then(|a| a.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        let name = a.get("name").and_then(|n| n.as_str()).unwrap_or("");
        let url = a
            .get("browser_download_url")
            .and_then(|n| n.as_str())
            .map(str::to_string);
        if name == ASSET {
            r.asset_url = url;
            r.asset_size = a.get("size").and_then(|s| s.as_u64());
        } else if name == ASSET_SHA {
            r.sha_url = url;
        }
    }
    Ok(r)
}

/// `sha256sum` 형식(`<64자리 16진수>  lmp-x86_64-linux`)에서 값. 파일 이름이 있으면 자산 이름과 같아야 한다.
pub fn parse_sha256_file(text: &str) -> Result<String, String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut it = line.split_whitespace();
        let hash = it.next().unwrap_or("").to_ascii_lowercase();
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("sha256 파일 형식이 올바르지 않습니다".into());
        }
        if let Some(name) = it.next() {
            let name = name.trim_start_matches('*');
            if name != ASSET {
                return Err(format!("sha256 파일의 이름이 다릅니다: {name}"));
            }
        }
        return Ok(hash);
    }
    Err("sha256 파일이 비어 있습니다".into())
}

// --- HTTP (시스템 curl / wget) ------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tool {
    Curl(PathBuf),
    Wget(PathBuf),
}

impl Tool {
    pub fn name(&self) -> &'static str {
        match self {
            Tool::Curl(_) => "curl",
            Tool::Wget(_) => "wget",
        }
    }
}

/// `PATH`에서 실행할 수 있는 파일을 찾는다.
pub fn find_in_path(env: EnvFn, name: &str) -> Option<PathBuf> {
    let path = env("PATH")?;
    std::env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

pub fn find_tool(env: EnvFn) -> Option<Tool> {
    find_in_path(env, "curl")
        .map(Tool::Curl)
        .or_else(|| find_in_path(env, "wget").map(Tool::Wget))
}

/// 응답 하나 (리다이렉트를 따라가기 전).
#[derive(Debug, Clone, Default)]
pub struct Response {
    pub status: u16,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// 0700 임시 폴더 (없어질 때 지움).
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> io::Result<TempDir> {
        let base = std::env::temp_dir();
        for n in 0..32u32 {
            let p = base.join(format!(
                "lmp-update.{}.{}.{n}",
                std::process::id(),
                crate::timeutil::now_ms()
            ));
            match fs::DirBuilder::new().mode(0o700).create(&p) {
                Ok(()) => return Ok(TempDir(p)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("임시 폴더를 만들지 못했습니다"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 자식 프로세스를 시간 한도 안에서 기다린다. 넘으면 끝내고 오류.
pub fn wait_with_deadline(
    child: &mut std::process::Child,
    limit: Duration,
) -> Result<std::process::ExitStatus, String> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Ok(st),
            Ok(None) if start.elapsed() >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("시간 초과 ({}초)", limit.as_secs_f32()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

pub struct Client {
    pub tool: Tool,
    /// 시험용 주소(`LMP_UPDATE_URL`)를 쓰는 중: loopback http 허용.
    pub test: bool,
}

impl Client {
    pub fn new(env: EnvFn, test: bool) -> Option<Client> {
        find_tool(env).map(|tool| Client { tool, test })
    }

    /// GET. 리다이렉트는 최대 5번, 한 단계마다 [`check_url`]. 2xx·404가 아니면 오류. 404는 `Ok(None)`.
    pub fn get(
        &self,
        url: &str,
        accept: &str,
        limit: Duration,
        max_bytes: u64,
    ) -> Result<Option<Vec<u8>>, String> {
        let start = Instant::now();
        let mut url = url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            check_url(&url, self.test)?;
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(format!("시간 초과 ({}초)", limit.as_secs()));
            }
            let r = self.fetch_once(&url, accept, left, max_bytes)?;
            match r.status {
                200..=299 => return Ok(Some(r.body)),
                301 | 302 | 303 | 307 | 308 => {
                    let loc = r
                        .location
                        .as_deref()
                        .and_then(|l| resolve_location(&url, l))
                        .ok_or_else(|| format!("리다이렉트 주소가 없습니다 ({url})"))?;
                    url = loc;
                }
                404 => return Ok(None),
                s => return Err(format!("서버 응답 {s} ({url})")),
            }
        }
        Err("리다이렉트가 너무 많습니다".into())
    }

    fn fetch_once(
        &self,
        url: &str,
        accept: &str,
        limit: Duration,
        max_bytes: u64,
    ) -> Result<Response, String> {
        let dir = TempDir::new().map_err(|e| format!("임시 폴더: {e}"))?;
        let body_path = dir.0.join("body");
        let err_path = dir.0.join("err");
        let out_path = dir.0.join("out");
        // 남은 시간 그대로 (curl·wget 모두 소수 초를 받는다).
        let secs = format!("{:.1}", limit.as_secs_f64().max(0.1));
        let ua = user_agent();
        let loopback = is_loopback_url(url);
        let mut cmd;
        match &self.tool {
            Tool::Curl(p) => {
                cmd = Command::new(p);
                // -q는 맨 앞이어야 한다: ~/.curlrc를 읽지 않는다.
                cmd.arg("-q")
                    .args(["--silent", "--show-error", "--proto"])
                    .arg(if self.test { "=http,https" } else { "=https" })
                    .args(["--max-time", &secs, "--connect-timeout", &secs])
                    .args(["--max-filesize", &max_bytes.to_string()])
                    .args(["-H", &format!("Accept: {accept}"), "-A", &ua])
                    .arg("-o")
                    .arg(&body_path)
                    .args(["-w", "%{http_code} %{redirect_url}"]);
                if loopback {
                    cmd.args(["--noproxy", "*"]);
                }
                // URL은 옵션 값으로 넘긴다 (`-`로 시작해도 옵션이 되지 않게).
                cmd.arg("--url").arg(url);
            }
            Tool::Wget(p) => {
                cmd = Command::new(p);
                cmd.args(["--no-config", "--server-response", "--no-verbose"])
                    .args(["--max-redirect=0", "--tries=1"])
                    .arg(format!("--timeout={secs}"))
                    .arg(format!("--header=Accept: {accept}"))
                    .arg(format!("--user-agent={ua}"))
                    .arg("-O")
                    .arg(&body_path);
                if loopback {
                    cmd.arg("--no-proxy");
                }
                cmd.arg("--").arg(url);
            }
        }
        let out = fs::File::create(&out_path).map_err(|e| e.to_string())?;
        let err = fs::File::create(&err_path).map_err(|e| e.to_string())?;
        cmd.stdin(Stdio::null()).stdout(out).stderr(err);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("{}을(를) 실행하지 못했습니다: {e}", self.tool.name()))?;
        // 도구 자체 한도 + 여유 1초.
        let status = wait_with_deadline(&mut child, limit + Duration::from_secs(1))?;
        let stdout = fs::read_to_string(&out_path).unwrap_or_default();
        let stderr = fs::read_to_string(&err_path).unwrap_or_default();
        let body = || -> Result<Vec<u8>, String> {
            let b = fs::read(&body_path).unwrap_or_default();
            if b.len() as u64 > max_bytes {
                return Err(format!("응답이 너무 큽니다 ({}바이트)", b.len()));
            }
            Ok(b)
        };
        match &self.tool {
            Tool::Curl(_) => {
                let (code, redirect) = stdout.split_once(' ').unwrap_or((stdout.trim(), ""));
                let status_code: u16 = code.trim().parse().unwrap_or(0);
                if status.code() == Some(28) {
                    return Err(format!("시간 초과 ({secs}초)"));
                }
                if !status.success() || status_code == 0 {
                    let msg = first_line(&stderr).unwrap_or("연결하지 못했습니다");
                    return Err(format!(
                        "curl: {}",
                        msg.strip_prefix("curl: ").unwrap_or(msg)
                    ));
                }
                Ok(Response {
                    status: status_code,
                    location: Some(redirect.trim().to_string()).filter(|s| !s.is_empty()),
                    body: body()?,
                })
            }
            Tool::Wget(_) => {
                let (code, location) = parse_wget_headers(&stderr);
                let Some(code) = code else {
                    return Err(format!(
                        "wget: {}",
                        last_line(&stderr).unwrap_or("연결하지 못했습니다")
                    ));
                };
                Ok(Response {
                    status: code,
                    location,
                    body: if (200..300).contains(&code) {
                        body()?
                    } else {
                        Vec::new()
                    },
                })
            }
        }
    }
}

fn first_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).find(|l| !l.is_empty())
}

fn last_line(s: &str) -> Option<&str> {
    s.lines().map(str::trim).rfind(|l| !l.is_empty())
}

/// `wget --server-response` 출력에서 마지막 응답의 상태 코드와 `Location`.
/// (프록시 CONNECT 응답이 앞에 올 수 있어 마지막 것을 쓴다.)
pub fn parse_wget_headers(stderr: &str) -> (Option<u16>, Option<String>) {
    let mut code = None;
    let mut loc = None;
    for l in stderr.lines() {
        let t = l.trim();
        if let Some(rest) = t.strip_prefix("HTTP/") {
            if let Some(c) = rest.split_whitespace().nth(1).and_then(|c| c.parse().ok()) {
                code = Some(c);
                loc = None;
            }
        } else if let Some((k, v)) = t.split_once(':')
            && k.eq_ignore_ascii_case("location")
        {
            loc = Some(v.trim().to_string());
        }
    }
    (code, loc)
}

/// 확인 주소와 시험 모드 여부. `LMP_UPDATE_URL`이 있으면 그 주소 (형식은 [`check_url`]이 본다).
pub fn latest_url(env: EnvFn) -> (String, bool) {
    match env(ENV_URL).and_then(|v| v.into_string().ok()) {
        Some(u) if !u.is_empty() => (u, true),
        _ => (LATEST_URL.to_string(), false),
    }
}

pub const ACCEPT_JSON: &str = "application/vnd.github+json";

/// 최신 공개 릴리스. 공개 릴리스가 없으면(404) `Ok(None)`.
pub fn fetch_latest(
    client: &Client,
    url: &str,
    limit: Duration,
) -> Result<Option<Release>, String> {
    match client.get(url, ACCEPT_JSON, limit, 2 << 20)? {
        Some(body) => parse_release(&body).map(Some),
        None => Ok(None),
    }
}

/// 자동 확인이 꺼져 있나 (환경 변수).
pub fn disabled_by_env(env: EnvFn) -> bool {
    env(ENV_CHECK).is_some_and(|v| v == "0")
}

/// 편집 창의 하루 한 번 확인 (UPD-5). 백그라운드 스레드에서 부른다. 터미널에 쓰지 않고 로그만.
/// 알릴 새 버전이 있으면 `Some` (상태 파일에 알렸다고 적은 뒤).
pub fn background_check(env: EnvFn, now: i64) -> Option<Version> {
    let log = crate::logging::log;
    let current = Version::current();
    let mut st = read_state(env);
    if !check_due(&st, now) {
        // 하루 안에 이미 확인했다: 받아 둔 최신 버전으로만 판단 (같은 버전은 하루 한 번까지).
        let v = st.latest.as_deref().and_then(Version::parse)?;
        if should_notify(&st, &v, &current, now) {
            st.notified_version = Some(v.to_string());
            st.notified_at = Some(now);
            let _ = write_state(env, &st);
            log(&format!(
                "업데이트 확인: 오늘 이미 확인함, 새 버전 {v} 알림"
            ));
            return Some(v);
        }
        log("업데이트 확인: 오늘 이미 확인함");
        return None;
    }
    let (url, test) = latest_url(env);
    let Some(client) = Client::new(env, test) else {
        log("업데이트 확인: curl·wget이 없어 건너뜀");
        return None;
    };
    let t = Instant::now();
    let res = fetch_latest(&client, &url, BACKGROUND_TIMEOUT);
    st.last_check = Some(now);
    let out = match res {
        Ok(Some(r)) => {
            log(&format!(
                "업데이트 확인: 최신 {} (지금 {current}, {}, {:.0}ms)",
                r.version,
                client.tool.name(),
                t.elapsed().as_secs_f64() * 1000.0
            ));
            st.latest = Some(r.version.to_string());
            if should_notify(&st, &r.version, &current, now) {
                st.notified_version = Some(r.version.to_string());
                st.notified_at = Some(now);
                Some(r.version)
            } else {
                None
            }
        }
        Ok(None) => {
            log("업데이트 확인: 공개 릴리스 없음");
            None
        }
        Err(e) => {
            log(&format!("업데이트 확인 실패: {e}"));
            None
        }
    };
    if let Err(e) = write_state(env, &st) {
        log(&format!("업데이트 확인 기록을 쓰지 못함: {e}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn semver_parse_and_order() {
        assert_eq!(v("v1.2.3"), v("1.2.3"));
        assert_eq!(v("1.2.3+build.5"), v("1.2.3"));
        assert_eq!(v("0.10.0").to_string(), "0.10.0");
        assert_eq!(v("1.0.0-rc.1").to_string(), "1.0.0-rc.1");
        for bad in [
            "",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.x.3",
            "1.2.3-",
            "1.2.3-a..b",
            "lmp 1.2.3",
        ] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert!(v("0.1.1") > v("0.1.0"));
        // semver 2.0 예시 순서.
        let order = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
        ];
        for w in order.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
        }
        assert_eq!(parse_version_output("lmp 0.2.0\n"), Some(v("0.2.0")));
        assert_eq!(parse_version_output("LAMMPS 2023\n"), None);
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn release_json() {
        let j = br#"{"tag_name":"v0.2.0","draft":false,"prerelease":false,"name":"x",
            "assets":[{"name":"lmp-x86_64-linux.sha256","browser_download_url":"https://github.com/a/b/s","size":83},
                      {"name":"lmp-x86_64-linux","browser_download_url":"https://github.com/a/b/l","size":2000000},
                      {"name":"other","browser_download_url":"https://x"}],"extra":{"k":1}}"#;
        let r = parse_release(j).unwrap();
        assert_eq!(r.version, v("0.2.0"));
        assert_eq!(r.tag, "v0.2.0");
        assert_eq!(r.asset_url.as_deref(), Some("https://github.com/a/b/l"));
        assert_eq!(r.asset_size, Some(2_000_000));
        assert_eq!(r.sha_url.as_deref(), Some("https://github.com/a/b/s"));
        // 자산 없음은 읽기는 된다 (받을 때 오류).
        let r = parse_release(br#"{"tag_name":"v1.0.0"}"#).unwrap();
        assert!(r.asset_url.is_none());
        assert!(parse_release(br#"{"tag_name":"v1.0.0","draft":true}"#).is_err());
        assert!(parse_release(br#"{"tag_name":"v1.0.0-rc.1","prerelease":true}"#).is_err());
        assert!(parse_release(br#"{"tag_name":"nightly"}"#).is_err());
        assert!(parse_release(br#"{"tag_name":"--upload-pack=x"}"#).is_err());
        assert!(parse_release(br#"{"message":"Not Found"}"#).is_err());
        assert!(parse_release(b"<html>").is_err());
    }

    #[test]
    fn sha_file() {
        let h = "a".repeat(64);
        assert_eq!(
            parse_sha256_file(&format!("{h}  lmp-x86_64-linux\n")).unwrap(),
            h
        );
        assert_eq!(
            parse_sha256_file(&format!("{h} *lmp-x86_64-linux")).unwrap(),
            h
        );
        assert_eq!(parse_sha256_file(&h.to_uppercase()).unwrap(), h);
        assert!(parse_sha256_file(&format!("{h}  other")).is_err());
        assert!(parse_sha256_file("abc  lmp-x86_64-linux").is_err());
        assert!(parse_sha256_file("").is_err());
    }

    #[test]
    fn hosts() {
        for ok in [
            "https://api.github.com/repos/kost0806/popup-editor/releases/latest",
            "https://github.com/kost0806/popup-editor/releases/download/v1/lmp-x86_64-linux",
            "https://objects.githubusercontent.com/x?y=1",
            "https://release-assets.githubusercontent.com/x",
            "https://GitHub.com:443/x",
        ] {
            assert!(check_url(ok, false).is_ok(), "{ok}");
        }
        for bad in [
            "http://github.com/x",
            "https://github.com.evil.example/x",
            "https://evilgithub.com/x",
            "https://raw.githubusercontent.com/x",
            "https://github.com:8443/x",
            "https://user@github.com/x",
            "https://github.com@evil.example/x",
            "ftp://github.com/x",
            "https://github.com/a b",
            "http://127.0.0.1:8000/latest",
            "file:///etc/passwd",
            "github.com/x",
        ] {
            assert!(check_url(bad, false).is_err(), "{bad}");
        }
        // 시험 모드: loopback http만 더 허용.
        assert!(check_url("http://127.0.0.1:8000/latest", true).is_ok());
        assert!(check_url("http://localhost:1/x", true).is_ok());
        assert!(check_url("http://127.0.0.2/x", true).is_err());
        assert!(check_url("http://example.com/x", true).is_err());
        assert!(check_url("https://github.com/x", true).is_ok());
        assert!(is_loopback_url("http://127.0.0.1:9/x"));
        assert!(!is_loopback_url("https://github.com/x"));
    }

    #[test]
    fn locations() {
        assert_eq!(
            resolve_location(
                "https://github.com/a/b",
                "https://objects.githubusercontent.com/z"
            )
            .as_deref(),
            Some("https://objects.githubusercontent.com/z")
        );
        assert_eq!(
            resolve_location("http://127.0.0.1:5/a/b?q", "/c").as_deref(),
            Some("http://127.0.0.1:5/c")
        );
        assert_eq!(
            resolve_location("https://github.com/a", "//evil.example/x"),
            None
        );
        assert_eq!(resolve_location("https://github.com/a", "rel"), None);
    }

    #[test]
    fn wget_headers() {
        let s = "  HTTP/1.1 200 Connection established\n\n  HTTP/1.1 302 Found\n  Location: https://objects.githubusercontent.com/x\n  Content-Length: 0\n";
        assert_eq!(
            parse_wget_headers(s),
            (
                Some(302),
                Some("https://objects.githubusercontent.com/x".into())
            )
        );
        assert_eq!(
            parse_wget_headers("  HTTP/1.0 404 Not Found\n"),
            (Some(404), None)
        );
        assert_eq!(
            parse_wget_headers("failed: Connection refused.\n"),
            (None, None)
        );
    }

    #[test]
    fn record_roundtrip() {
        let s = record_contents(Method::Release, "0.2.0", Path::new("/h/a \"b\"/lmp"));
        let r = parse_record(&s);
        assert_eq!(r.method, Some(Method::Release));
        assert_eq!(r.version.as_deref(), Some("0.2.0"));
        assert_eq!(r.path, Some(PathBuf::from("/h/a \"b\"/lmp")));
        // 모르는 키·잘못된 값·문법 오류는 무시 (UPD-6).
        let r = parse_record("method = \"brew\"\nfuture = 1\n[x]\ny = 2\nversion = 3\n");
        assert_eq!(r, InstallRecord::default());
        assert_eq!(
            parse_record("method = \"cargo\"\nnew_key = true\n").method,
            Some(Method::Cargo)
        );
        assert_eq!(parse_record("= broken"), InstallRecord::default());
        assert_eq!(parse_record("path = \"rel/lmp\"").path, None);
    }

    #[test]
    fn state_and_schedule() {
        let s = CheckState {
            last_check: Some(1000),
            latest: Some("0.2.0".into()),
            notified_version: Some("0.2.0".into()),
            notified_at: Some(1000),
        };
        assert_eq!(parse_state(&state_contents(&s)), s);
        assert_eq!(parse_state("garbage ="), CheckState::default());
        assert_eq!(
            parse_state("last_check = 5\nunknown = \"x\"\n").last_check,
            Some(5)
        );
        // 하루 한 번.
        assert!(check_due(&CheckState::default(), 0));
        assert!(!check_due(&s, 1000 + DAY_S - 1));
        assert!(check_due(&s, 1000 + DAY_S));
        assert!(check_due(&s, 999)); // 시계가 뒤로
        // 같은 버전은 하루 한 번까지, 새 버전은 바로.
        let cur = v("0.1.0");
        assert!(!should_notify(&s, &v("0.2.0"), &cur, 2000));
        assert!(should_notify(&s, &v("0.2.0"), &cur, 1000 + DAY_S));
        assert!(should_notify(&s, &v("0.3.0"), &cur, 2000));
        assert!(!should_notify(&CheckState::default(), &v("0.1.0"), &cur, 0));
        assert!(!should_notify(&CheckState::default(), &v("0.0.9"), &cur, 0));
        assert!(should_notify(&CheckState::default(), &v("0.1.1"), &cur, 0));
    }

    #[test]
    fn private_state_file() {
        use std::os::unix::fs::MetadataExt;
        let dir = std::env::temp_dir().join(format!("lmp-upd-state-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let env = {
            let d = dir.clone();
            move |k: &str| match k {
                "HOME" => Some(OsString::from("/nonexistent")),
                "XDG_STATE_HOME" => Some(d.clone().into_os_string()),
                _ => None,
            }
        };
        let s = CheckState {
            last_check: Some(7),
            ..Default::default()
        };
        write_state(&env, &s).unwrap();
        assert_eq!(read_state(&env), s);
        let p = state_path(&env).unwrap();
        assert_eq!(p, dir.join("lmp/update-check.toml"));
        assert_eq!(fs::metadata(&p).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(dir.join("lmp")).unwrap().mode() & 0o777, 0o700);
        // 임시 파일이 남지 않는다.
        assert_eq!(fs::read_dir(dir.join("lmp")).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn build_source_default() {
        // 단위 테스트는 cargo로 빌드하므로 (release.yml도 test 단계에는 변수를 주지 않는다) 소스 빌드.
        if BUILD_SOURCE.is_none() {
            assert_eq!(build_method(), Method::Cargo);
        }
        assert!(user_agent().starts_with("lmp/"));
    }

    #[test]
    fn env_switch() {
        let off = |k: &str| (k == ENV_CHECK).then(|| OsString::from("0"));
        assert!(disabled_by_env(&off));
        let on = |k: &str| (k == ENV_CHECK).then(|| OsString::from("1"));
        assert!(!disabled_by_env(&on));
        assert!(!disabled_by_env(&|_| None));
        let u = |k: &str| (k == ENV_URL).then(|| OsString::from("http://127.0.0.1:1/x"));
        assert_eq!(latest_url(&u), ("http://127.0.0.1:1/x".to_string(), true));
        assert_eq!(latest_url(&|_| None), (LATEST_URL.to_string(), false));
    }
}
