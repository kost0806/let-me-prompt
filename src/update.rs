//! 업데이트의 공통 부분 (UPD-1~6, D37, D38). GTK 없음.
//!
//! - 버전 비교(semver), GitHub `releases/latest` 응답 읽기, `.sha256` 파일 읽기, 받는 곳(호스트) 검사.
//! - API가 오류 상태 코드(요청 한도의 403·429 등)로 답하면 API를 쓰지 않는 `github.com/<저장소>/releases/latest`의
//!   리다이렉트로 최신 태그를 다시 확인한다 ([`fetch_latest`], D56).
//! - 설치 기록 `$XDG_DATA_HOME/lmp/install.toml` (UPD-2)과 자동 확인 상태 `$XDG_STATE_HOME/lmp/update-check.toml` (UPD-5).
//! - HTTP: 시스템 `curl`(없으면 `wget`)을 실행한다 (D38, docs/DEV.md "업데이트"의 비교 표).
//!   셸을 거치지 않고 인자 배열로 넘기며(`Command`), 리다이렉트는 도구가 따라가지 않게 하고 여기서 한 단계씩
//!   호스트를 검사한 뒤 따라간다. 사용자 설정 파일(`~/.curlrc`, `~/.wgetrc`)은 읽지 않게 한다.
//! - 편집 창의 3시간에 한 번 확인 ([`background_check`])은 백그라운드 스레드에서 부르고, 터미널에 아무것도 쓰지 않는다 (INT-8).
//!
//! `lmp update` 명령의 흐름(받기·확인·교체·되돌리기)은 [`crate::update_cli`].

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::paths::EnvFn;
use crate::platform;
use crate::platform::fs::{DirBuilderExt as _, OpenOptionsExt as _};

/// 릴리스를 내는 저장소 `<owner>/<name>`. 확인 주소, 자산 주소 검사(D42 ④), 빌드 출처 증명(`--repo`·`--cert-identity`),
/// cargo 설치 주소가 모두 이것으로 만들어진다. 저장소 이름이 바뀌면 여기만 고친다 (D54). 옛 이름 주소도 GitHub가 새 이름으로
/// 넘겨 주지만, 릴리스가 알리는 자산 주소와 출처 증명 인증서에는 새 이름이 들어가 옛 이름으로는 맞지 않는다.
macro_rules! repo {
    () => {
        "kost0806/let-me-prompt"
    };
}
pub const REPO: &str = repo!();
pub const GIT_URL: &str = concat!("https://github.com/", repo!());
pub const LATEST_URL: &str = concat!("https://api.github.com/repos/", repo!(), "/releases/latest");
/// 사람에게 안내하는 최신 릴리스 페이지.
pub const LATEST_PAGE_URL: &str = concat!("https://github.com/", repo!(), "/releases/latest");
/// 이 OS의 릴리스 자산 이름 (D29, D69, release.yml)과 그 자산이 도는 CPU. 윈도우 것은 GTK DLL까지 든 묶음이라
/// `lmp update`가 바꾸지 않고 받는 방법만 알려 준다.
pub const ASSET: &str = if cfg!(target_os = "macos") {
    "lmp-aarch64-macos"
} else if cfg!(windows) {
    "lmp-x86_64-windows.zip"
} else {
    "lmp-x86_64-linux"
};
pub const ASSET_SHA: &str = if cfg!(target_os = "macos") {
    "lmp-aarch64-macos.sha256"
} else if cfg!(windows) {
    "lmp-x86_64-windows.zip.sha256"
} else {
    "lmp-x86_64-linux.sha256"
};
pub const ASSET_ARCH: &str = if cfg!(target_os = "macos") {
    "aarch64"
} else {
    "x86_64"
};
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
/// 자동 확인 간격 (3시간, D63).
pub const CHECK_INTERVAL_S: i64 = 3 * 3600;
/// 같은 버전 알림 간격 (하루).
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
        String::from("# lmp 편집 창의 업데이트 자동 확인 기록 (3시간에 한 번). 지워도 된다.\n");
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

/// 확인할 때가 됐는가 (3시간에 한 번). 시계가 뒤로 갔으면(미래 시각) 확인한다.
pub fn check_due(s: &CheckState, now: i64) -> bool {
    match s.last_check {
        Some(t) => now - t >= CHECK_INTERVAL_S || t > now,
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
    match fs::DirBuilder::new().create_mode(0o700).create(dir) {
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
            .create_mode(mode)
            .no_follow()
            .open(&tmp)
        {
            Ok(f) => {
                // umask와 상관없이 정한 권한으로.
                platform::fs::set_file_mode(&f, mode)?;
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
    let version = check_tag(&tag)?;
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

/// 태그 모양과 그 버전. 태그는 cargo 인자와 자산 주소에도 쓰므로 모양을 좁힌다 (영숫자·`.-_+`, `-`로 시작 안 함).
pub fn check_tag(tag: &str) -> Result<Version, String> {
    if tag.is_empty()
        || tag.starts_with('-')
        || !tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
    {
        return Err(format!("태그 이름이 이상합니다: {tag}"));
    }
    Version::parse(tag).ok_or_else(|| format!("태그가 버전 형식이 아닙니다: {tag}"))
}

/// `sha256sum` 형식(`<64자리 16진수>  <자산 이름>`)에서 값. 파일 이름이 있으면 자산 이름과 같아야 한다.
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
        .map(|d| d.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .find(|p| fs::metadata(p).is_ok_and(|m| platform::fs::is_executable(&m)))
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

/// 0700 임시 폴더 `$TMPDIR/lmp-update.<pid>.<ms>.<n>` (없어질 때 지움). 프로세스가 신호로 끝나 남으면
/// 다음 실행의 [`clean_stale_all`]이 지운다 (D42 ③).
pub struct TempDir(pub PathBuf);

const TMP_PREFIX: &str = "lmp-update.";

impl TempDir {
    pub fn new() -> io::Result<TempDir> {
        let base = std::env::temp_dir();
        for n in 0..32u32 {
            let p = base.join(format!(
                "{TMP_PREFIX}{}.{}.{n}",
                std::process::id(),
                crate::timeutil::now_ms()
            ));
            match fs::DirBuilder::new().create_mode(0o700).create(&p) {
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

/// 남은 임시 파일의 이름 모양 (D44 ⑤): 접두어 뒤에 `.`으로 나뉜 숫자 `fields`개(첫째가 pid), 그리고 종류.
#[derive(Clone, Copy)]
pub struct Stale {
    pub prefix: &'static str,
    pub fields: usize,
    /// `true`면 0700 폴더([`TempDir`]), `false`면 일반 파일([`create_staged`]).
    pub dir: bool,
}

/// [`create_staged`]가 `dir`에 만드는 `.{name}.lmp-tmp.<pid>.<n>`.
const fn staged(prefix: &'static str) -> Stale {
    Stale {
        prefix,
        fields: 2,
        dir: false,
    }
}

/// [`TempDir`]의 `lmp-update.<pid>.<ms>.<n>`.
const TMP_STALE: Stale = Stale {
    prefix: TMP_PREFIX,
    fields: 3,
    dir: true,
};

/// 이보다 새것은 지우지 않는다 (D44 ⑤: HOME을 여러 컴퓨터가 공유하면 pid만으로는 다른 컴퓨터의 진행 중인 것을 모른다).
pub const STALE_AGE: Duration = Duration::from_secs(3600);

/// 남은 임시 파일·폴더 정리 (D42 ③, D44 ⑤). 모두 맞을 때만 지운다: 이름이 `shapes` 중 하나와 정확히 같은 모양,
/// 그 pid의 프로세스가 없음, 지금 사용자 것, 링크가 아님(따라가지도 않음), 종류가 맞음(폴더는 0700),
/// 마지막으로 바뀐 지 [`STALE_AGE`] 이상. 지운 개수.
pub fn clean_stale(dir: &Path, shapes: &[Stale]) -> usize {
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    let uid = platform::fs::my_uid();
    let now = std::time::SystemTime::now();
    let mut n = 0;
    for e in rd.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        let Some((shape, pid)) = shapes.iter().find_map(|s| {
            let rest = name.strip_prefix(s.prefix)?;
            stale_pid(rest, s.fields).map(|pid| (s, pid))
        }) else {
            continue;
        };
        if pid_alive(pid) {
            continue;
        }
        let p = e.path();
        let Ok(m) = fs::symlink_metadata(&p) else {
            continue;
        };
        let kind_ok = if shape.dir {
            m.is_dir() && platform::fs::mode(&m) & 0o777 == 0o700
        } else {
            m.is_file()
        };
        let old = m
            .modified()
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age >= STALE_AGE);
        if platform::fs::owner(&m) != uid || !kind_ok || !old {
            continue;
        }
        let removed = if shape.dir {
            fs::remove_dir_all(&p).is_ok()
        } else {
            fs::remove_file(&p).is_ok()
        };
        n += usize::from(removed);
    }
    n
}

/// `<pid>.<숫자>…`(숫자 `fields`개, 모두 비어 있지 않은 십진수)에서 pid.
fn stale_pid(rest: &str, fields: usize) -> Option<i32> {
    let parts: Vec<&str> = rest.split('.').collect();
    if parts.len() != fields
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    parts[0].parse::<i32>().ok().filter(|&p| p > 0)
}

/// 그 pid의 프로세스가 있는가 (다른 사용자 것이라 신호를 못 보내도 있음으로 본다. 0 이하는 있다고 본다).
pub fn pid_alive(pid: i32) -> bool {
    u32::try_from(pid).map_or(true, platform::process::pid_exists)
}

/// `lmp update`·편집 창 확인이 남길 수 있는 임시 파일 전부 (D42 ③, 리뷰 M2·L3): `$TMPDIR/lmp-update.*`(gh 확인용),
/// 설치 폴더의 `.lmp.lmp-tmp.*`(교체 중. `bin`이 링크면 그 대상 폴더도), 데이터 폴더의 `lmp.prev`·`install.toml`,
/// 상태 폴더의 확인 기록 임시 파일.
pub fn clean_stale_all(env: EnvFn, bin: Option<&Path>) -> usize {
    let mut n = clean_stale(&std::env::temp_dir(), &[TMP_STALE]);
    if let Some(b) = bin {
        let mut dirs: Vec<PathBuf> = b.parent().map(Path::to_path_buf).into_iter().collect();
        if let Some(r) = platform::fs::canonicalize(b)
            .ok()
            .and_then(|r| r.parent().map(Path::to_path_buf))
            && !dirs.contains(&r)
        {
            dirs.push(r);
        }
        for d in &dirs {
            n += clean_stale(d, &[staged(".lmp.lmp-tmp.")]);
        }
    }
    if let Some(d) = crate::paths::data_dir(env) {
        n += clean_stale(
            &d,
            &[
                staged(".lmp.prev.lmp-tmp."),
                staged(".install.toml.lmp-tmp."),
            ],
        );
    }
    if let Some(d) = crate::paths::state_dir(env) {
        n += clean_stale(&d, &[staged(".update-check.toml.lmp-tmp.")]);
    }
    n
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
                kill_wait(child);
                return Err(format!("시간 초과 ({}초)", limit.as_secs_f32()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn kill_wait(child: &mut std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// [`run_capture`]가 받은 것.
pub struct Captured {
    pub status: std::process::ExitStatus,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

/// 표준 오류는 앞의 이만큼만 남긴다 (나머지는 읽어서 버림).
const ERR_KEEP: usize = 64 << 10;

/// 자식을 실행하고 표준 출력·오류를 파이프로 받으며 시간 한도 안에서 기다린다 (임시 파일 없음, D42 ③).
/// 표준 출력이 `max_out`바이트를 넘으면 그 자리에서 자식을 끝내고 오류 (D42 ①: 큰 응답을 끝까지 받지 않고,
/// 메모리에는 한도 + 읽기 한 번(64KiB)까지만). 표준 입력은 `/dev/null`, 자식은 lmp와 함께 끝난다.
pub fn run_capture(
    cmd: &mut Command,
    what: &str,
    limit: Duration,
    max_out: u64,
) -> Result<Captured, String> {
    use std::io::Read;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    platform::process::die_with_parent(cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{what}을(를) 실행하지 못했습니다: {e}"))?;
    let start = Instant::now();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut buf = vec![0u8; 64 << 10];
    let mut exited = None;
    loop {
        if stdout.is_none() && stderr.is_none() {
            break;
        }
        let left = limit.saturating_sub(start.elapsed());
        if left.is_zero() {
            kill_wait(&mut child);
            return Err(format!("시간 초과 ({:.1}초)", limit.as_secs_f64()));
        }
        // 자식이 끝난 뒤에는 이미 파이프에 있는 것만 읽는다 (기다리지 않음).
        let wait = if exited.is_some() {
            Duration::ZERO
        } else {
            Duration::from_millis(left.as_millis().clamp(1, 100) as u64)
        };
        let (out_ready, err_ready) =
            match platform::process::poll_output(stdout.as_ref(), stderr.as_ref(), wait) {
                Ok(r) => r,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    kill_wait(&mut child);
                    return Err(format!("{what}: {e}"));
                }
            };
        if !out_ready && !err_ready {
            // 자식은 끝났는데 (손자가) 파이프를 쥐고 있으면 더 기다리지 않는다. 끝난 것을 본 뒤 한 번 더
            // 읽어 끝나기 직전에 쓴 것까지 받는다 (poll과 try_wait 사이에 쓰고 끝났을 수 있음).
            if exited.is_some() {
                break;
            }
            if let Ok(Some(st)) = child.try_wait() {
                exited = Some(st);
            }
            continue;
        }
        for is_out in [true, false] {
            if !(if is_out { out_ready } else { err_ready }) {
                continue;
            }
            let res = if is_out {
                stdout.as_mut().map(|s| s.read(&mut buf))
            } else {
                stderr.as_mut().map(|s| s.read(&mut buf))
            };
            match res {
                Some(Ok(n)) if n > 0 => {
                    if is_out {
                        out.extend_from_slice(&buf[..n]);
                        if out.len() as u64 > max_out {
                            kill_wait(&mut child);
                            return Err(format!("응답이 너무 큽니다 (한도 {max_out}바이트)"));
                        }
                    } else {
                        let room = ERR_KEEP.saturating_sub(err.len());
                        err.extend_from_slice(&buf[..n.min(room)]);
                    }
                }
                Some(Err(e)) if e.kind() == io::ErrorKind::Interrupted => {}
                _ => {
                    if is_out {
                        stdout = None;
                    } else {
                        stderr = None;
                    }
                }
            }
        }
    }
    let status = match exited {
        Some(st) => st,
        None => wait_with_deadline(
            &mut child,
            limit
                .saturating_sub(start.elapsed())
                .max(Duration::from_millis(100)),
        )?,
    };
    Ok(Captured { status, out, err })
}

pub struct Client {
    pub tool: Tool,
    /// 시험용 주소(`LMP_UPDATE_URL`)를 쓰는 중: loopback http 허용.
    pub test: bool,
}

/// [`Client::get`]이 실패한 까닭.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetError {
    /// 서버가 2xx·3xx·404가 아닌 상태 코드로 답했다 (`url`은 리다이렉트를 따라간 뒤의 주소).
    Status { code: u16, url: String },
    /// 그 밖: 주소 검사, 연결, 시간 초과, 크기 한도, 리다이렉트.
    Other(String),
}

/// GitHub API 요청 한도 안내 (D56). 편집 창 확인의 로그에 한 줄로 쓴다 (`lmp update`의 실패 안내는 [`crate::update_cli`]).
pub const RATE_LIMIT_HINT: &str = "GitHub API 요청 한도에 걸렸을 수 있습니다 \
     (인증 없는 요청은 IP마다 시간당 60번이라, 프록시·회사망처럼 여럿이 한 IP를 쓰면 금방 넘습니다)";

impl GetError {
    /// GitHub API의 요청 한도로 보이는 응답: 403·429 (D56). 인증 없는 요청은 IP마다 시간당 60번이고,
    /// 넘으면 GitHub은 403(`x-ratelimit-remaining: 0`) 또는 429로 답한다. lmp는 토큰을 보내지 않으므로
    /// 공개 저장소의 `releases/latest`에서 다른 까닭의 403은 거의 없다.
    pub fn rate_limited(&self) -> bool {
        matches!(
            self,
            GetError::Status {
                code: 403 | 429,
                ..
            }
        )
    }

    /// 주소를 뺀 까닭: `서버 응답 403`, `시간 초과 (20초)` 등 (`lmp update`의 실패 안내, D62).
    pub fn reason(&self) -> String {
        match self {
            GetError::Status { code, .. } => format!("서버 응답 {code}"),
            GetError::Other(s) => s.clone(),
        }
    }

    /// 서버가 오류 상태 코드로 답했으면 답한 주소 (리다이렉트를 따라간 뒤).
    pub fn url(&self) -> Option<&str> {
        match self {
            GetError::Status { url, .. } => Some(url),
            GetError::Other(_) => None,
        }
    }
}

impl fmt::Display for GetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GetError::Status { code, url } => write!(f, "서버 응답 {code} ({url})"),
            GetError::Other(s) => f.write_str(s),
        }
    }
}

impl From<String> for GetError {
    fn from(s: String) -> GetError {
        GetError::Other(s)
    }
}

impl From<GetError> for String {
    fn from(e: GetError) -> String {
        e.to_string()
    }
}

/// curl `-w`가 표준 오류 끝에 쓰는 줄의 머리 (`%{stderr}`, curl 7.63 이상).
const CURL_MARK: &str = "lmp-http: ";

impl Client {
    pub fn new(env: EnvFn, test: bool) -> Option<Client> {
        find_tool(env).map(|tool| Client { tool, test })
    }

    /// GET. 리다이렉트는 최대 5번, 한 단계마다 [`check_url`]. 2xx·404가 아니면 오류. 404는 `Ok(None)`.
    /// 본문이 `max_bytes`를 넘으면 받는 도중에 끊고 오류 (D42 ①).
    pub fn get(
        &self,
        url: &str,
        accept: &str,
        limit: Duration,
        max_bytes: u64,
    ) -> Result<Option<Vec<u8>>, GetError> {
        let start = Instant::now();
        let mut url = url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            check_url(&url, self.test)?;
            let left = limit.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(format!("시간 초과 ({}초)", limit.as_secs()).into());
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
                code => return Err(GetError::Status { code, url }),
            }
        }
        Err("리다이렉트가 너무 많습니다".to_string().into())
    }

    /// 리다이렉트를 따라가지 않고 한 번만 받아, 넘겨 주는 주소(`Location`)를 절대 주소로 (D56: github.com의
    /// `releases/latest`). 본문은 버린다. 3xx가 아니면 오류 (404·5xx 등은 [`GetError::Status`]).
    pub fn redirect_location(&self, url: &str, limit: Duration) -> Result<String, GetError> {
        check_url(url, self.test)?;
        if limit.is_zero() {
            return Err("시간 초과".to_string().into());
        }
        let r = self.fetch_once(url, "text/html", limit, 64 << 10)?;
        match r.status {
            301 | 302 | 303 | 307 | 308 => Ok(r
                .location
                .as_deref()
                .and_then(|l| resolve_location(url, l))
                .ok_or_else(|| format!("리다이렉트 주소가 없습니다 ({url})"))?),
            200..=299 => Err(format!(
                "최신 릴리스 주소로 넘겨 주지 않았습니다 (HTTP {}, {url})",
                r.status
            )
            .into()),
            code => Err(GetError::Status {
                code,
                url: url.to_string(),
            }),
        }
    }

    /// 요청 하나. 본문은 도구의 표준 출력(파이프)으로 받는다: 임시 파일이 없고, 한도를 넘으면 그 자리에서 끊는다.
    fn fetch_once(
        &self,
        url: &str,
        accept: &str,
        limit: Duration,
        max_bytes: u64,
    ) -> Result<Response, String> {
        // 남은 시간 그대로 (curl·wget 모두 소수 초를 받는다).
        let secs = format!("{:.1}", limit.as_secs_f64().max(0.1));
        let ua = user_agent();
        let loopback = is_loopback_url(url);
        let mut cmd;
        match &self.tool {
            Tool::Curl(p) => {
                cmd = Command::new(p);
                // -q는 맨 앞이어야 한다: ~/.curlrc를 읽지 않는다. -g: 주소의 {}·[]를 묶음으로 풀지 않는다.
                cmd.args(["-q", "-g", "--silent", "--show-error", "--proto"])
                    .arg(if self.test { "=http,https" } else { "=https" })
                    .args(["--max-time", &secs, "--connect-timeout", &secs])
                    .args(["--max-filesize", &max_bytes.to_string()])
                    .args(["-H", &format!("Accept: {accept}"), "-A", &ua])
                    .args([
                        "-w",
                        &format!("%{{stderr}}\n{CURL_MARK}%{{http_code}} %{{redirect_url}}\n"),
                    ]);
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
                    .args(["-O", "-"]);
                if loopback {
                    cmd.arg("--no-proxy");
                }
                cmd.arg("--").arg(url);
            }
        }
        // 도구 자체 한도 + 여유 1초.
        let c = run_capture(
            &mut cmd,
            self.tool.name(),
            limit + Duration::from_secs(1),
            max_bytes,
        )?;
        let stderr = String::from_utf8_lossy(&c.err);
        let too_big = || format!("응답이 너무 큽니다 (한도 {max_bytes}바이트)");
        match &self.tool {
            Tool::Curl(_) => {
                let mark = stderr
                    .lines()
                    .rev()
                    .find_map(|l| l.strip_prefix(CURL_MARK))
                    .unwrap_or("");
                let (code, redirect) = mark.split_once(' ').unwrap_or((mark.trim(), ""));
                let status_code: u16 = code.trim().parse().unwrap_or(0);
                match c.status.code() {
                    Some(28) => return Err(format!("시간 초과 ({secs}초)")),
                    Some(63) => return Err(too_big()),
                    _ => {}
                }
                if !c.status.success() || status_code == 0 {
                    let msg = stderr
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty() && !l.starts_with(CURL_MARK.trim_end()))
                        .unwrap_or("연결하지 못했습니다");
                    return Err(format!(
                        "curl: {}",
                        msg.strip_prefix("curl: ").unwrap_or(msg)
                    ));
                }
                Ok(Response {
                    status: status_code,
                    location: Some(redirect.trim().to_string()).filter(|s| !s.is_empty()),
                    body: c.out,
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
                // 2xx인데 0이 아니면 잘린 응답 등 (리뷰 L2). 3xx·4xx·5xx는 8(서버 오류 응답)이 보통이다.
                let rc = c.status.code();
                let ok = if (200..300).contains(&code) {
                    rc == Some(0)
                } else {
                    matches!(rc, Some(0) | Some(8))
                };
                if !ok {
                    return Err(format!(
                        "wget: 응답을 끝까지 받지 못했습니다 (HTTP {code}, 종료 코드 {}): {}",
                        rc.map_or("신호".to_string(), |r| r.to_string()),
                        last_line(&stderr).unwrap_or("")
                    ));
                }
                Ok(Response {
                    status: code,
                    location,
                    body: if (200..300).contains(&code) {
                        c.out
                    } else {
                        Vec::new()
                    },
                })
            }
        }
    }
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

/// 최신 공개 릴리스를 확인한 결과 (UPD-3, D56).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Latest {
    /// 공개 릴리스가 없으면 `None`.
    pub release: Option<Release>,
    /// API가 오류 상태 코드로 답해 github.com 주소로 확인했으면 그 API 오류 ([`fallback_note`]).
    pub api_error: Option<GetError>,
}

/// 최신 릴리스를 물은 곳의 이름: GitHub API (`releases/latest`, 시험 모드면 `LMP_UPDATE_URL`).
pub const API_NAME: &str = "GitHub API";
/// API를 쓰지 않는 github.com의 최신 릴리스 주소 ([`latest_web_url`], D56).
pub const WEB_NAME: &str = "github.com";

/// 최신 릴리스를 물은 한 곳의 실패 (D56·D62): 어디에 물었고 왜 안 됐는지.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tried {
    /// [`API_NAME`] 또는 [`WEB_NAME`].
    pub name: &'static str,
    /// 물은 주소.
    pub url: String,
    pub error: GetError,
}

impl Tried {
    /// 알릴 주소: 서버가 오류 상태 코드로 답했으면 답한 주소, 아니면 물은 주소.
    pub fn url(&self) -> &str {
        self.error.url().unwrap_or(&self.url)
    }

    /// GitHub API가 요청 한도로 보이는 응답(403·429)을 했다 (github.com 주소의 403은 아님).
    pub fn rate_limited(&self) -> bool {
        self.name == API_NAME && self.error.rate_limited()
    }
}

/// 최신 릴리스를 확인하지 못함 (D56·D62): 물은 순서대로 (API, 그리고 API가 오류 상태 코드로 답했으면 github.com).
/// `Display`는 편집 창 확인의 로그에 쓰는 한 줄이고, `lmp update`는 [`LatestError::tried`]로 나눠 출력한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestError {
    pub tried: Vec<Tried>,
}

impl fmt::Display for LatestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, t) in self.tried.iter().enumerate() {
            if i > 0 {
                f.write_str(". ")?;
            }
            write!(f, "{}: {} ({})", t.name, t.error.reason(), t.url())?;
            if t.rate_limited() {
                write!(f, ": {RATE_LIMIT_HINT}")?;
            }
        }
        Ok(())
    }
}

/// 최신 공개 릴리스 (UPD-3). 먼저 GitHub API(`url`)로 묻고, API가 오류 상태 코드(요청 한도의 403·429, 5xx 등)로
/// 답하면 API를 쓰지 않는 github.com 주소로 다시 확인한다 ([`fetch_latest_web`], D56). 공개 릴리스가 없으면
/// `release`가 `None`. 주소 검사·연결·시간 초과·크기 한도의 실패와 응답 내용의 오류는 그대로 오류다:
/// 서버가 답한 것이 아니거나, 답이 이상하면 다른 길로 돌아가지 않는다. 시간 한도 `limit`은 둘을 합친 것.
/// `origin`은 [`download_origin`] (시험 모드면 가짜 서버).
pub fn fetch_latest(
    client: &Client,
    url: &str,
    origin: &str,
    limit: Duration,
) -> Result<Latest, LatestError> {
    let start = Instant::now();
    let api = |error: GetError| Tried {
        name: API_NAME,
        url: url.to_string(),
        error,
    };
    let api_error = match client.get(url, ACCEPT_JSON, limit, 2 << 20) {
        Ok(Some(body)) => {
            let release = parse_release(&body).map_err(|e| LatestError {
                tried: vec![api(e.into())],
            })?;
            return Ok(Latest {
                release: Some(release),
                api_error: None,
            });
        }
        Ok(None) => {
            return Ok(Latest {
                release: None,
                api_error: None,
            });
        }
        Err(e @ GetError::Status { .. }) => e,
        Err(e) => {
            return Err(LatestError {
                tried: vec![api(e)],
            });
        }
    };
    match fetch_latest_web(client, origin, limit.saturating_sub(start.elapsed())) {
        Ok(release) => Ok(Latest {
            release,
            api_error: Some(api_error),
        }),
        Err(e) => Err(LatestError {
            tried: vec![
                api(api_error),
                Tried {
                    name: WEB_NAME,
                    url: latest_web_url(origin),
                    error: e,
                },
            ],
        }),
    }
}

/// API 오류와, 요청 한도로 보이면 그 안내.
fn api_error_text(e: &GetError) -> String {
    if e.rate_limited() {
        format!("{e}: {RATE_LIMIT_HINT}")
    } else {
        e.to_string()
    }
}

/// API 대신 github.com 주소로 확인했다는 한 줄 안내 (편집 창 확인의 로그, D56. `lmp update`는 확인에 성공하면 알리지 않는다, D62).
pub fn fallback_note(api_error: &GetError) -> String {
    format!(
        "GitHub API로 확인하지 못해 github.com의 최신 릴리스 주소로 확인함: {}",
        api_error_text(api_error)
    )
}

/// API를 쓰지 않는 최신 릴리스 주소 `<origin>/<REPO>/releases/latest` (D56). 사람에게 안내하는
/// [`LATEST_PAGE_URL`]과 같은 주소다 (시험 모드면 앞부분이 가짜 서버).
pub fn latest_web_url(origin: &str) -> String {
    format!("{origin}/{REPO}/releases/latest")
}

/// API 없이 최신 공개 릴리스 (D56). GitHub은 `…/releases/latest`를 최신 공개 릴리스(초안·사전 릴리스 제외,
/// API의 `releases/latest`와 같은 것)의 태그 페이지 `…/releases/tag/<태그>`로 넘겨 주고, 공개 릴리스가 없으면
/// `…/releases`로 넘겨 준다. 이 주소는 API가 아니어서 API 요청 한도(인증 없이 IP마다 시간당 60번)를 받지 않는다.
/// 넘겨 주는 주소만 읽고(태그 페이지는 받지 않음) 자산 주소는 [`expected_asset_url`]로 만든다. 크기는 모른다
/// (받는 크기 한도는 실행 파일 한도 그대로, 받은 뒤 sha256으로 확인).
pub fn fetch_latest_web(
    client: &Client,
    origin: &str,
    limit: Duration,
) -> Result<Option<Release>, GetError> {
    let loc = client.redirect_location(&latest_web_url(origin), limit)?;
    let Some(tag) = tag_from_location(origin, &loc)? else {
        return Ok(None);
    };
    let version = check_tag(&tag)?;
    Ok(Some(Release {
        asset_url: Some(expected_asset_url(origin, &tag, ASSET)),
        sha_url: Some(expected_asset_url(origin, &tag, ASSET_SHA)),
        asset_size: None,
        tag,
        version,
    }))
}

/// `…/releases/latest`가 넘겨 준 주소에서 태그 (D56). `<origin>/<REPO>/releases`(공개 릴리스 없음)면 `None`.
/// 이 저장소의 태그 페이지가 아니면 오류 (다른 저장소·호스트, 뒤에 붙은 경로·`?`·`#`).
pub fn tag_from_location(origin: &str, loc: &str) -> Result<Option<String>, String> {
    let base = format!("{origin}/{REPO}/releases");
    if loc == base || loc.strip_prefix(&base) == Some("/") {
        return Ok(None);
    }
    let tag = loc
        .strip_prefix(&base)
        .and_then(|r| r.strip_prefix("/tag/"))
        .filter(|t| !t.is_empty())
        .ok_or_else(|| format!("최신 릴리스 주소가 이 저장소의 태그가 아닙니다: {loc}"))?;
    check_tag(tag)?;
    Ok(Some(tag.to_string()))
}

/// 자동 확인이 꺼져 있나 (환경 변수).
pub fn disabled_by_env(env: EnvFn) -> bool {
    env(ENV_CHECK).is_some_and(|v| v == "0")
}

/// 편집 창의 3시간에 한 번 확인 (UPD-5). 백그라운드 스레드에서 부른다. 터미널에 쓰지 않고 로그만.
/// 알릴 새 버전이 있으면 `Some` (상태 파일에 알렸다고 적은 뒤).
pub fn background_check(env: EnvFn, now: i64) -> Option<Version> {
    let log = crate::logging::log;
    let current = Version::current();
    let mut st = read_state(env);
    if !check_due(&st, now) {
        // 3시간 안에 이미 확인했다: 받아 둔 최신 버전으로만 판단 (같은 버전은 하루 한 번까지).
        let v = st.latest.as_deref().and_then(Version::parse)?;
        if should_notify(&st, &v, &current, now) {
            st.notified_version = Some(v.to_string());
            st.notified_at = Some(now);
            let _ = write_state(env, &st);
            log(&format!(
                "업데이트 확인: 3시간 안에 이미 확인함, 새 버전 {v} 알림"
            ));
            return Some(v);
        }
        log("업데이트 확인: 3시간 안에 이미 확인함");
        return None;
    }
    // 지난번에 끝나지 못한 lmp가 남긴 임시 파일 (D42 ③). 확인할 때마다(3시간에 한 번), 이 작업 스레드에서.
    let bin = crate::install::Layout::from_env(env).map(|l| l.bin);
    let cleaned = clean_stale_all(env, bin.as_deref());
    if cleaned > 0 {
        log(&format!("업데이트 확인: 남은 임시 파일 {cleaned}개 지움"));
    }
    // D42 ②: 받기 전에 시도 시각을 남긴다 (창을 닫아 확인이 중간에 끝나도 "3시간에 한 번"에 센다).
    st.last_check = Some(now);
    if let Err(e) = write_state(env, &st) {
        log(&format!("업데이트 확인 기록을 쓰지 못함: {e}"));
    }
    let (url, test) = latest_url(env);
    let Some(client) = Client::new(env, test) else {
        log("업데이트 확인: curl·wget이 없어 건너뜀");
        return None;
    };
    let t = Instant::now();
    let res = fetch_latest(
        &client,
        &url,
        &download_origin(&url, test),
        BACKGROUND_TIMEOUT,
    );
    if let Ok(Latest {
        api_error: Some(e), ..
    }) = &res
    {
        log(&format!("업데이트 확인: {}", fallback_note(e)));
    }
    let out = match res.map(|l| l.release) {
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

/// 새 버전 알림의 명령 (UPD-5): [명령 복사]가 복사한다.
pub const UPDATE_COMMAND: &str = "lmp update";

/// 편집 창 새 버전 알림의 문구와 [명령 복사]의 명령 (UPD-5, D47). `foreign_link`는 설치 자리가 다른 도구가 만든
/// 링크인가([`crate::update_cli::is_foreign_link`], `lmp update`가 거절하는 규칙)이고, 그러면 거절될 명령을 권하지 않고
/// 명령도 없다 (버튼을 숨김).
pub fn notice(v: &Version, foreign_link: bool) -> (String, Option<&'static str>) {
    if foreign_link {
        (
            format!("새 버전 {v}가 있어요 · 설치한 도구(stow 등)로 업데이트하세요"),
            None,
        )
    } else {
        (format!("새 버전 {v}가 있어요"), Some(UPDATE_COMMAND))
    }
}

/// 편집 창 알림의 판단 전체 (D47): 설치 자리(`$HOME/.local/bin/lmp`)가 외부 링크인지 보고 [`notice`]로 문구를 고른다.
/// 링크를 끝까지 따라가 정규화하고 cargo 설치 기록(`.crates.toml`·`.crates2.json`)을 읽으므로 작업 스레드에서 부른다.
/// HOME이 없으면 외부 링크가 아닌 것으로 본다.
pub fn notice_for(env: EnvFn, v: &Version) -> (String, Option<&'static str>) {
    let foreign = crate::install::Layout::from_env(env)
        .is_some_and(|l| crate::update_cli::is_foreign_link(&l));
    notice(v, foreign)
}

/// 실행 파일을 받는 곳의 앞부분: `https://github.com`. 시험용 `LMP_UPDATE_URL`이 loopback이면 그 주소의
/// `http://127.0.0.1:<포트>` (가짜 서버가 같은 경로 모양으로 준다).
pub fn download_origin(latest: &str, test: bool) -> String {
    if test
        && is_loopback_url(latest)
        && let Some((scheme, rest)) = latest.split_once("://")
    {
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        return format!("{scheme}://{}", &rest[..end]);
    }
    DOWNLOAD_ORIGIN.to_string()
}

pub const DOWNLOAD_ORIGIN: &str = "https://github.com";

/// D42 ④: 이 저장소·이 태그의 자산 주소.
pub fn expected_asset_url(origin: &str, tag: &str, name: &str) -> String {
    format!("{origin}/{REPO}/releases/download/{tag}/{name}")
}

/// 릴리스의 실행 파일·`.sha256` 주소가 [`expected_asset_url`]과 정확히 같은지 (리뷰 L5). 맞으면 (실행 파일, sha256).
pub fn checked_asset_urls(r: &Release, origin: &str) -> Result<(String, String), String> {
    let one = |got: Option<&str>, name: &str| -> Result<String, String> {
        let got = got.ok_or_else(|| format!("릴리스 {}에 {name}이 없습니다", r.tag))?;
        let want = expected_asset_url(origin, &r.tag, name);
        if got != want {
            return Err(format!(
                "릴리스의 {name} 주소가 이 저장소·태그의 것이 아닙니다: {got} (기대 {want})"
            ));
        }
        Ok(want)
    };
    Ok((
        one(r.asset_url.as_deref(), ASSET)?,
        one(r.sha_url.as_deref(), ASSET_SHA)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn notice_text() {
        assert_eq!(
            notice(&v("1.2.3"), false),
            ("새 버전 1.2.3가 있어요".to_string(), Some("lmp update"))
        );
        assert_eq!(
            notice(&v("1.2.3"), true),
            (
                "새 버전 1.2.3가 있어요 · 설치한 도구(stow 등)로 업데이트하세요".to_string(),
                None
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn notice_for_layouts() {
        use std::os::unix::fs::symlink;
        let d = std::env::temp_dir().join(format!("lmp-notice-for-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let home = d.join("home");
        let bin = home.join(".local/bin/lmp");
        fs::create_dir_all(bin.parent().unwrap()).unwrap();
        let lmp_line =
            "\"lmp 0.1.0 (git+https://github.com/kost0806/let-me-prompt?tag=v0.1.0#ab)\"";
        // cargo 설치 폴더 둘: .crates.toml만, .crates2.json만.
        fs::create_dir_all(home.join(".cargo/bin")).unwrap();
        fs::write(home.join(".cargo/bin/lmp"), b"x").unwrap();
        fs::write(
            home.join(".cargo/.crates.toml"),
            format!("[v1]\n{lmp_line} = [\"lmp\"]\n"),
        )
        .unwrap();
        fs::create_dir_all(d.join("c2/bin")).unwrap();
        fs::write(d.join("c2/bin/lmp"), b"x").unwrap();
        fs::write(
            d.join("c2/.crates2.json"),
            format!("{{\"installs\":{{{lmp_line}:{{}}}}}}"),
        )
        .unwrap();
        // stow 패키지 (cargo 폴더 아님).
        fs::create_dir_all(home.join("stow/lmp/bin")).unwrap();
        fs::write(home.join("stow/lmp/bin/lmp"), b"x").unwrap();
        let h = home.clone();
        let env = move |k: &str| match k {
            "HOME" => Some(h.clone().into_os_string()),
            _ => None,
        };
        let ver = v("9.9.9");
        let plain = ("새 버전 9.9.9가 있어요".to_string(), Some(UPDATE_COMMAND));
        let foreign = (
            "새 버전 9.9.9가 있어요 · 설치한 도구(stow 등)로 업데이트하세요".to_string(),
            None,
        );
        let set = |target: Option<&Path>| {
            let _ = fs::remove_file(&bin);
            match target {
                Some(t) => symlink(t, &bin).unwrap(),
                None => fs::write(&bin, b"x").unwrap(),
            }
        };
        // 설치 자리가 없음: lmp update가 다른 이유로 거절하더라도 D47 대상이 아님.
        assert_eq!(notice_for(&env, &ver), plain);
        // 일반 파일.
        set(None);
        assert_eq!(notice_for(&env, &ver), plain, "일반 파일");
        // cargo 링크: 절대, 상대, 사슬, .crates2.json만 있는 폴더.
        set(Some(&home.join(".cargo/bin/lmp")));
        assert_eq!(notice_for(&env, &ver), plain, "cargo 절대 링크");
        set(Some(Path::new("../../.cargo/bin/lmp")));
        assert_eq!(notice_for(&env, &ver), plain, "cargo 상대 링크");
        symlink(home.join(".cargo/bin/lmp"), d.join("mid")).unwrap();
        set(Some(&d.join("mid")));
        assert_eq!(notice_for(&env, &ver), plain, "cargo 링크 사슬");
        set(Some(&d.join("c2/bin/lmp")));
        assert_eq!(notice_for(&env, &ver), plain, ".crates2.json만");
        // 외부 링크: 절대, 상대, 사슬, 없는 곳, 사슬 끝이 없는 곳.
        set(Some(&home.join("stow/lmp/bin/lmp")));
        assert_eq!(notice_for(&env, &ver), foreign, "stow 절대 링크");
        set(Some(Path::new("../../stow/lmp/bin/lmp")));
        assert_eq!(notice_for(&env, &ver), foreign, "stow 상대 링크");
        symlink(home.join("stow/lmp/bin/lmp"), d.join("mid2")).unwrap();
        set(Some(&d.join("mid2")));
        assert_eq!(notice_for(&env, &ver), foreign, "외부 링크 사슬");
        set(Some(&d.join("없음/lmp")));
        assert_eq!(notice_for(&env, &ver), foreign, "없는 곳 링크");
        symlink(d.join("없음/lmp"), d.join("mid3")).unwrap();
        set(Some(&d.join("mid3")));
        assert_eq!(notice_for(&env, &ver), foreign, "끝이 없는 사슬");
        // HOME이 없음.
        let none = |_: &str| None;
        assert_eq!(notice_for(&none, &ver), plain);
        fs::remove_dir_all(&d).unwrap();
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

    /// 시험 글의 리눅스 자산 이름을 이 OS의 것으로.
    fn named(s: &str) -> String {
        s.replace("lmp-x86_64-linux", ASSET)
    }

    #[test]
    fn release_json() {
        let j = named(
            r#"{"tag_name":"v0.2.0","draft":false,"prerelease":false,"name":"x",
            "assets":[{"name":"lmp-x86_64-linux.sha256","browser_download_url":"https://github.com/a/b/s","size":83},
                      {"name":"lmp-x86_64-linux","browser_download_url":"https://github.com/a/b/l","size":2000000},
                      {"name":"other","browser_download_url":"https://x"}],"extra":{"k":1}}"#,
        );
        let r = parse_release(j.as_bytes()).unwrap();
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
        assert_eq!(parse_sha256_file(&format!("{h}  {ASSET}\n")).unwrap(), h);
        assert_eq!(parse_sha256_file(&format!("{h} *{ASSET}")).unwrap(), h);
        assert_eq!(parse_sha256_file(&h.to_uppercase()).unwrap(), h);
        assert!(parse_sha256_file(&format!("{h}  other")).is_err());
        assert!(parse_sha256_file("abc  lmp-x86_64-linux").is_err());
        assert!(parse_sha256_file("").is_err());
    }

    #[test]
    fn hosts() {
        for ok in [
            "https://api.github.com/repos/kost0806/let-me-prompt/releases/latest",
            "https://github.com/kost0806/let-me-prompt/releases/download/v1/lmp-x86_64-linux",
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
    fn repo_urls() {
        // D54: 저장소 이름이 바뀐 뒤 확인·받기·출처 증명·cargo 설치가 모두 새 이름을 쓴다.
        assert_eq!(REPO, "kost0806/let-me-prompt");
        assert_eq!(
            LATEST_URL,
            "https://api.github.com/repos/kost0806/let-me-prompt/releases/latest"
        );
        assert_eq!(GIT_URL, "https://github.com/kost0806/let-me-prompt");
        assert_eq!(
            LATEST_PAGE_URL,
            "https://github.com/kost0806/let-me-prompt/releases/latest"
        );
        assert_eq!(
            expected_asset_url(DOWNLOAD_ORIGIN, "v0.1.2", ASSET),
            named(
                "https://github.com/kost0806/let-me-prompt/releases/download/v0.1.2/lmp-x86_64-linux"
            )
        );
        // D56: API를 쓰지 않는 확인 주소는 안내하는 최신 릴리스 페이지와 같다.
        assert_eq!(latest_web_url(DOWNLOAD_ORIGIN), LATEST_PAGE_URL);
        assert_eq!(
            latest_web_url("http://127.0.0.1:8080"),
            "http://127.0.0.1:8080/kost0806/let-me-prompt/releases/latest"
        );
    }

    #[test]
    fn web_latest_location() {
        // D56: github.com의 releases/latest가 넘겨 주는 주소에서 태그.
        let o = DOWNLOAD_ORIGIN;
        assert_eq!(
            tag_from_location(
                o,
                "https://github.com/kost0806/let-me-prompt/releases/tag/v0.2.0"
            ),
            Ok(Some("v0.2.0".to_string()))
        );
        assert_eq!(
            tag_from_location(
                "http://127.0.0.1:9",
                "http://127.0.0.1:9/kost0806/let-me-prompt/releases/tag/v9.9.9"
            ),
            Ok(Some("v9.9.9".to_string()))
        );
        // 공개 릴리스가 없으면 GitHub은 릴리스 목록으로 넘겨 준다.
        for none in [
            "https://github.com/kost0806/let-me-prompt/releases",
            "https://github.com/kost0806/let-me-prompt/releases/",
        ] {
            assert_eq!(tag_from_location(o, none), Ok(None), "{none}");
        }
        // 다른 저장소(옛 이름 포함)·호스트·대소문자·태그 아닌 곳·뒤에 붙은 것·이상한 태그: 거절.
        for bad in [
            "https://github.com/attacker/x/releases/tag/v0.2.0",
            "https://github.com/kost0806/popup-editor/releases/tag/v0.2.0",
            "https://evil.example.com/kost0806/let-me-prompt/releases/tag/v0.2.0",
            "http://github.com/kost0806/let-me-prompt/releases/tag/v0.2.0",
            "https://github.com/Kost0806/let-me-prompt/releases/tag/v0.2.0",
            "https://github.com/kost0806/let-me-prompt/releasesx/tag/v0.2.0",
            "https://github.com/kost0806/let-me-prompt/releases/latest",
            "https://github.com/kost0806/let-me-prompt/releases/tag/",
            "https://github.com/kost0806/let-me-prompt/releases/tag/v0.2.0/x",
            "https://github.com/kost0806/let-me-prompt/releases/tag/v0.2.0?x",
            "https://github.com/kost0806/let-me-prompt/releases/tag/v0.2.0#x",
            "https://github.com/kost0806/let-me-prompt/releases/tag/v0.2.0%2Fx",
            "https://github.com/kost0806/let-me-prompt/releases/tag/--upload-pack=x",
            "https://github.com/kost0806/let-me-prompt/releases/tag/nightly",
        ] {
            assert!(tag_from_location(o, bad).is_err(), "{bad}");
        }
        assert_eq!(check_tag("v1.2.3"), Ok(v("1.2.3")));
        assert!(check_tag("").is_err());
    }

    #[test]
    fn get_errors() {
        let s = |code| GetError::Status {
            code,
            url: "https://api.github.com/x".into(),
        };
        assert_eq!(
            s(403).to_string(),
            "서버 응답 403 (https://api.github.com/x)"
        );
        // D56: 403·429만 요청 한도로 본다.
        assert!(s(403).rate_limited() && s(429).rate_limited());
        assert!(!s(500).rate_limited() && !s(401).rate_limited());
        let other: GetError = "시간 초과 (3초)".to_string().into();
        assert!(!other.rate_limited());
        assert_eq!(String::from(other), "시간 초과 (3초)");
        let n = fallback_note(&s(403));
        assert!(n.contains("github.com의 최신 릴리스 주소로 확인") && n.contains("서버 응답 403"));
        assert!(n.contains("시간당 60번"), "{n}");
        assert!(!fallback_note(&s(502)).contains("시간당 60번"));
        // D62: lmp update의 실패 안내는 까닭과 주소를 나눠 쓴다.
        assert_eq!(s(403).reason(), "서버 응답 403");
        assert_eq!(s(403).url(), Some("https://api.github.com/x"));
        let other: GetError = "시간 초과 (3초)".to_string().into();
        assert_eq!(other.reason(), "시간 초과 (3초)");
        assert_eq!(other.url(), None);
        // 확인 실패: 서버가 답했으면 답한 주소, 아니면 물은 주소. 요청 한도는 API의 403·429만.
        let e = LatestError {
            tried: vec![
                Tried {
                    name: API_NAME,
                    url: "https://api.github.com/latest".into(),
                    error: s(403),
                },
                Tried {
                    name: WEB_NAME,
                    url: "https://github.com/r/releases/latest".into(),
                    error: GetError::Status {
                        code: 403,
                        url: "https://github.com/r/releases/latest".into(),
                    },
                },
            ],
        };
        assert_eq!(e.tried[0].url(), "https://api.github.com/x");
        assert!(e.tried[0].rate_limited() && !e.tried[1].rate_limited());
        let line = e.to_string();
        assert!(
            line.starts_with(
                "GitHub API: 서버 응답 403 (https://api.github.com/x): GitHub API 요청 한도"
            ),
            "{line}"
        );
        assert!(
            line.ends_with(". github.com: 서버 응답 403 (https://github.com/r/releases/latest)"),
            "{line}"
        );
        let e = LatestError {
            tried: vec![Tried {
                name: API_NAME,
                url: "https://api.github.com/latest".into(),
                error: other,
            }],
        };
        assert_eq!(
            e.to_string(),
            "GitHub API: 시간 초과 (3초) (https://api.github.com/latest)"
        );
    }

    #[test]
    fn asset_urls() {
        let o = DOWNLOAD_ORIGIN;
        let base = "https://github.com/kost0806/let-me-prompt/releases/download/v0.2.0";
        let rel = |a: &str, s: &str| Release {
            tag: "v0.2.0".into(),
            version: v("0.2.0"),
            asset_url: Some(a.into()),
            asset_size: Some(10),
            sha_url: Some(s.into()),
        };
        let good = rel(
            &format!("{base}/{ASSET}"),
            &format!("{base}/{ASSET}.sha256"),
        );
        assert_eq!(
            checked_asset_urls(&good, o).unwrap(),
            (format!("{base}/{ASSET}"), format!("{base}/{ASSET}.sha256"))
        );
        // 다른 저장소(옛 이름 포함, D54)·다른 태그·다른 이름·다른 호스트(허용 호스트여도)·대소문자·뒤에 붙은 것:
        // 모두 거절 (리뷰 L5).
        for bad in [
            "https://github.com/attacker/x/releases/download/v0.2.0/lmp-x86_64-linux",
            "https://github.com/kost0806/popup-editor/releases/download/v0.2.0/lmp-x86_64-linux",
            "https://github.com/kost0806/let-me-prompt/releases/download/v9/lmp-x86_64-linux",
            "https://github.com/kost0806/let-me-prompt/releases/download/v0.2.0/other",
            "https://objects.githubusercontent.com/kost0806/let-me-prompt/releases/download/v0.2.0/lmp-x86_64-linux",
            "https://github.com/Kost0806/let-me-prompt/releases/download/v0.2.0/lmp-x86_64-linux",
            "https://github.com/kost0806/let-me-prompt/releases/download/v0.2.0/lmp-x86_64-linux?x",
            "http://github.com/kost0806/let-me-prompt/releases/download/v0.2.0/lmp-x86_64-linux",
        ]
        .map(named)
        {
            let e = checked_asset_urls(&rel(&bad, &format!("{base}/{ASSET}.sha256")), o)
                .unwrap_err();
            assert!(e.contains(&format!("{ASSET} 주소가")), "{bad}: {e}");
            let e =
                checked_asset_urls(&rel(&format!("{base}/{ASSET}"), &bad), o).unwrap_err();
            assert!(e.contains(&format!("{ASSET_SHA} 주소가")), "{bad}: {e}");
        }
        let mut none = good.clone();
        none.sha_url = None;
        assert!(
            checked_asset_urls(&none, o)
                .unwrap_err()
                .contains("없습니다")
        );
        // 시험 모드: loopback 시험 주소면 같은 경로 모양의 loopback 주소. 그 밖에는 늘 github.com.
        assert_eq!(
            download_origin("http://127.0.0.1:4567/latest", true),
            "http://127.0.0.1:4567"
        );
        assert_eq!(
            download_origin("http://localhost:9/x?y", true),
            "http://localhost:9"
        );
        assert_eq!(download_origin("http://127.0.0.1:4567/latest", false), o);
        assert_eq!(download_origin(LATEST_URL, false), o);
        assert_eq!(download_origin("https://api.github.com/x", true), o);
        let lo = rel(
            &named(
                "http://127.0.0.1:4567/kost0806/let-me-prompt/releases/download/v0.2.0/lmp-x86_64-linux",
            ),
            &named(
                "http://127.0.0.1:4567/kost0806/let-me-prompt/releases/download/v0.2.0/lmp-x86_64-linux.sha256",
            ),
        );
        assert!(checked_asset_urls(&lo, "http://127.0.0.1:4567").is_ok());
        assert!(checked_asset_urls(&lo, "http://127.0.0.1:4568").is_err());
        assert!(checked_asset_urls(&lo, o).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn stale_temp_cleanup() {
        use std::os::unix::fs::{DirBuilderExt as _, symlink};
        use std::time::SystemTime;
        let dir = std::env::temp_dir().join(format!("lmp-upd-stale-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // 끝난 프로세스의 pid.
        let mut c = Command::new("true").spawn().unwrap();
        let dead = c.id();
        c.wait().unwrap();
        assert!(!pid_alive(dead as i32));
        let me = std::process::id();
        assert!(pid_alive(me as i32));
        assert!(pid_alive(1)); // 다른 사용자(또는 init)라도 있음으로 본다
        // 마지막으로 바뀐 때를 `secs`초 전으로 (D44 ⑤의 나이 시험).
        let age = |n: &str, secs: u64| {
            let t = SystemTime::now() - Duration::from_secs(secs);
            fs::File::open(dir.join(n))
                .unwrap()
                .set_modified(t)
                .unwrap();
        };
        let f = |n: String| {
            fs::write(dir.join(&n), b"x").unwrap();
            age(&n, 2 * 3600);
            n
        };
        let d = |n: String, mode: u32| {
            fs::DirBuilder::new()
                .mode(mode)
                .create(dir.join(&n))
                .unwrap();
            fs::write(dir.join(&n).join("lmp-x86_64-linux"), b"x").unwrap();
            age(&n, 2 * 3600);
            n
        };
        let dead_file = f(format!(".lmp.lmp-tmp.{dead}.0"));
        let dead_dir = d(format!("lmp-update.{dead}.123.0"), 0o700);
        // 지우지 않는 것: 살아 있는 pid, 다른 접두어, 모양이 다름(숫자 개수·숫자 아님·빈 칸), 폴더가 아니거나 0700이 아님,
        // 1시간이 안 됨, 링크.
        let keep = [
            f(format!(".lmp.lmp-tmp.{me}.0")),
            f(format!(".other.lmp-tmp.{dead}.0")),
            f(format!(".lmp.lmp-tmp.{dead}")),
            f(format!(".lmp.lmp-tmp.{dead}.0.1")),
            f(format!(".lmp.lmp-tmp.{dead}.0x")),
            f(format!(".lmp.lmp-tmp.{dead}..0")),
            f(".lmp.lmp-tmp.12a.0".into()),
            f(format!("lmp-update.{dead}.123")),
            f(format!("lmp-update.{dead}.1.2.3")),
            d(format!("lmp-update.{dead}.123.1"), 0o755),
            d(format!(".lmp.lmp-tmp.{dead}.9"), 0o700),
        ];
        let fresh = f(format!(".lmp.lmp-tmp.{dead}.2"));
        age(&fresh, 3500);
        let fresh_dir = d(format!("lmp-update.{dead}.123.2"), 0o700);
        age(&fresh_dir, 60);
        let target = f("target".into());
        let link = format!(".lmp.lmp-tmp.{dead}.1");
        symlink(dir.join(&target), dir.join(&link)).unwrap();
        let shapes = [staged(".lmp.lmp-tmp."), TMP_STALE];
        assert_eq!(clean_stale(&dir, &shapes), 2);
        assert!(!dir.join(&dead_file).exists());
        assert!(!dir.join(&dead_dir).exists());
        for k in keep.iter().chain([&fresh, &fresh_dir, &target]) {
            assert!(dir.join(k).exists(), "{k}");
        }
        assert!(fs::symlink_metadata(dir.join(&link)).is_ok());
        // 1시간이 지나면 지운다.
        age(&fresh, 3601);
        age(&fresh_dir, 3601);
        assert_eq!(clean_stale(&dir, &shapes), 2);
        assert_eq!(stale_pid("123.0", 2), Some(123));
        assert_eq!(stale_pid("123.4.5", 3), Some(123));
        assert_eq!(stale_pid("123.4.5", 2), None);
        assert_eq!(stale_pid("123", 2), None);
        assert_eq!(stale_pid("0.1", 2), None);
        assert_eq!(stale_pid("-5.1", 2), None);
        assert_eq!(stale_pid("+5.1", 2), None);
        assert_eq!(stale_pid("99999999999.1", 2), None);
        assert_eq!(clean_stale(&dir.join("없음"), &shapes), 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn capture_limits() {
        // 표준 출력·오류를 따로 받는다.
        let c = run_capture(
            Command::new("sh").args(["-c", "printf out; printf err >&2; exit 3"]),
            "sh",
            Duration::from_secs(10),
            100,
        )
        .unwrap();
        assert_eq!(
            (c.out.as_slice(), c.err.as_slice()),
            (&b"out"[..], &b"err"[..])
        );
        assert_eq!(c.status.code(), Some(3));
        // 한도를 넘으면 받는 도중에 끝낸다 (끝까지 읽지 않음, D42 ①).
        let t = Instant::now();
        let e = run_capture(
            Command::new("sh").args(["-c", "head -c 100000 /dev/zero; sleep 20"]),
            "sh",
            Duration::from_secs(30),
            1000,
        )
        .err()
        .unwrap();
        assert!(e.contains("너무 큽니다") && e.contains("1000"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
        // 딱 한도까지는 된다.
        let c = run_capture(
            Command::new("head").args(["-c", "1000", "/dev/zero"]),
            "head",
            Duration::from_secs(10),
            1000,
        )
        .unwrap();
        assert_eq!(c.out.len(), 1000);
        // 시간 한도.
        let t = Instant::now();
        let e = run_capture(
            Command::new("sleep").arg("20"),
            "sleep",
            Duration::from_millis(300),
            10,
        )
        .err()
        .unwrap();
        assert!(e.starts_with("시간 초과"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(5));
        // 자식은 끝났는데 손자가 파이프를 쥐고 있어도 기다리지 않는다.
        let t = Instant::now();
        let c = run_capture(
            Command::new("sh").args(["-c", "sleep 3 & echo hi"]),
            "sh",
            Duration::from_secs(10),
            100,
        )
        .unwrap();
        assert_eq!(c.out, b"hi\n");
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        assert!(
            run_capture(
                &mut Command::new("/없는/명령"),
                "없는 명령",
                Duration::from_secs(1),
                1
            )
            .err()
            .unwrap()
            .contains("실행하지 못했습니다")
        );
    }

    /// 맥·윈도우에는 이 장치가 없거나 다르다 (`platform::process::die_with_parent`).
    #[cfg(target_os = "linux")]
    #[test]
    fn child_dies_with_parent_thread() {
        use std::os::unix::process::ExitStatusExt;
        // PR_SET_PDEATHSIG: 자식을 만든 스레드가 (기다리지 않고) 끝나면 자식도 SIGKILL로 끝난다.
        let mut child = std::thread::spawn(|| {
            let mut cmd = Command::new("sleep");
            cmd.arg("30").stdin(Stdio::null());
            platform::process::die_with_parent(&mut cmd);
            cmd.spawn().unwrap()
        })
        .join()
        .unwrap();
        let st = wait_with_deadline(&mut child, Duration::from_secs(5)).unwrap();
        assert_eq!(st.signal(), Some(libc::SIGKILL));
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
        let path = if cfg!(windows) {
            r"C:\사용자\a b\lmp.exe"
        } else {
            "/h/a \"b\"/lmp"
        };
        let s = record_contents(Method::Release, "0.2.0", Path::new(path));
        let r = parse_record(&s);
        assert_eq!(r.method, Some(Method::Release));
        assert_eq!(r.version.as_deref(), Some("0.2.0"));
        assert_eq!(r.path, Some(PathBuf::from(path)));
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
        // 3시간에 한 번.
        assert!(check_due(&CheckState::default(), 0));
        assert!(!check_due(&s, 1000 + CHECK_INTERVAL_S - 1));
        assert!(check_due(&s, 1000 + CHECK_INTERVAL_S));
        assert!(check_due(&s, 999)); // 시계가 뒤로
        // 같은 버전은 하루 한 번까지(확인 간격이 지나도), 새 버전은 바로.
        let cur = v("0.1.0");
        assert!(!should_notify(&s, &v("0.2.0"), &cur, 2000));
        assert!(!should_notify(
            &s,
            &v("0.2.0"),
            &cur,
            1000 + CHECK_INTERVAL_S
        ));
        assert!(!should_notify(&s, &v("0.2.0"), &cur, 1000 + DAY_S - 1));
        assert!(should_notify(&s, &v("0.2.0"), &cur, 1000 + DAY_S));
        assert!(should_notify(&s, &v("0.3.0"), &cur, 2000));
        assert!(!should_notify(&CheckState::default(), &v("0.1.0"), &cur, 0));
        assert!(!should_notify(&CheckState::default(), &v("0.0.9"), &cur, 0));
        assert!(should_notify(&CheckState::default(), &v("0.1.1"), &cur, 0));
    }

    #[test]
    fn private_state_file() {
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
        assert_eq!(
            crate::platform::fs::mode(&fs::metadata(&p).unwrap()) & 0o777,
            0o600
        );
        assert_eq!(
            crate::platform::fs::mode(&fs::metadata(dir.join("lmp")).unwrap()) & 0o777,
            0o700
        );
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

    /// `PATH`에서 찾는 도구는 실행 비트(누구든)가 있는 일반 파일이어야 한다. 폴더와 상대 경로 항목은 건너뛴다.
    #[cfg(unix)]
    #[test]
    fn find_in_path_needs_exec_bit() {
        let dir = std::env::temp_dir().join(format!("lmp-upd-path-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
        fs::create_dir_all(c.join("tool")).unwrap(); // 이름이 같은 폴더
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join("tool"), b"x").unwrap();
        fs::set_permissions(a.join("tool"), fs::Permissions::from_mode(0o644)).unwrap();
        fs::write(b.join("tool"), b"x").unwrap();
        fs::set_permissions(b.join("tool"), fs::Permissions::from_mode(0o610)).unwrap();
        let path = std::env::join_paths([Path::new("b"), &c, &a, &b]).unwrap();
        let env = |k: &str| (k == "PATH").then(|| path.clone());
        assert_eq!(find_in_path(&env, "tool"), Some(b.join("tool")));
        let only_a = std::env::join_paths([&a]).unwrap();
        let env = |k: &str| (k == "PATH").then(|| only_a.clone());
        assert_eq!(find_in_path(&env, "tool"), None);
        assert_eq!(find_in_path(&|_| None, "tool"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    /// `gh` 확인용 임시 폴더는 0700으로 만들고, 없어질 때 지운다.
    #[test]
    fn temp_dir_is_private_and_removed() {
        let t = TempDir::new().unwrap();
        let m = fs::symlink_metadata(&t.0).unwrap();
        assert!(m.is_dir());
        assert_eq!(platform::fs::mode(&m) & 0o777, 0o700);
        let name = t.0.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with(&format!("lmp-update.{}.", std::process::id())));
        let p = t.0.clone();
        drop(t);
        assert!(!p.exists());
    }
}
