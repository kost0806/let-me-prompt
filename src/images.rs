//! 이미지 (IMG-1~7) — GTK와 무관한 부분: 파일 이름, 링크 문자열, 순번, 넣을 글 모양,
//! 형식 판별, 이미지 폴더에 저장·복사, 보관 기간 정리.
//!
//! 디코딩과 클립보드·끌어다 놓기·파일 선택은 GTK 계층(`ui/image_*.rs`)에 있다.

use std::collections::HashSet;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::history::HistoryStore;

/// 받아들이는 형식 (IMG-5: PNG, JPEG, GIF, WebP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl Format {
    /// 파일 머리 바이트로 판별한다 (확장자는 보지 않는다).
    pub fn sniff(head: &[u8]) -> Option<Format> {
        if head.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Format::Png)
        } else if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Format::Jpeg)
        } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
            Some(Format::Gif)
        } else if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
            Some(Format::Webp)
        } else {
            None
        }
    }

    pub fn ext(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Gif => "gif",
            Format::Webp => "webp",
        }
    }
}

/// 이미지 후보 파일을 연다. 일반 파일(심볼릭 링크면 그 대상)만 받는다.
///
/// 클립보드 파일 목록·끌어다 놓기는 아무 경로나 줄 수 있다. FIFO·장치를 그냥 열면 `open`이나 `read`가
/// 영원히 막히므로(작업 스레드·메인 스레드가 멈춤) 먼저 `symlink_metadata`로 보고, `O_NONBLOCK`으로 열어
/// 연 핸들의 `fstat`이 일반 파일이고 미리 본 파일과 같은지(장치·inode) 확인한다. 판별과 복사는 이 핸들
/// 하나로 한다 (경로를 다시 열지 않음 → 그사이 경로가 바뀌어도 판별한 그 파일을 복사).
/// 일반 파일이 아니면 `InvalidData`.
pub fn open_regular(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::MetadataExt;
    let not_file = || io::Error::new(io::ErrorKind::InvalidData, "일반 파일이 아님");
    let lm = fs::symlink_metadata(path)?;
    let m = if lm.file_type().is_symlink() {
        fs::metadata(path)?
    } else {
        lm
    };
    if !m.is_file() {
        return Err(not_file());
    }
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC | libc::O_NOCTTY)
        .open(path)?;
    let fm = f.metadata()?;
    if !fm.is_file() || fm.dev() != m.dev() || fm.ino() != m.ino() {
        return Err(not_file());
    }
    Ok(f)
}

/// 연 파일의 머리를 읽어 형식을 판별한다.
pub fn sniff_open(f: &mut File) -> io::Result<Option<Format>> {
    let mut head = [0u8; 16];
    let mut n = 0;
    while n < head.len() {
        match f.read(&mut head[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(Format::sniff(&head[..n]))
}

/// 파일 머리를 읽어 형식을 판별한다. 읽지 못하거나, 일반 파일이 아니거나(FIFO 등), 모르는 형식이면 `None`.
pub fn sniff_file(path: &Path) -> Option<Format> {
    let mut f = open_regular(path).ok()?;
    sniff_open(&mut f).ok()?
}

/// 지역 시각 (파일 이름용).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
}

impl Stamp {
    /// 지금 지역 시각 (`localtime_r`). 실패하면 UTC 0시 기준 값.
    pub fn now_local() -> Stamp {
        let t = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs() as libc::time_t)
            .unwrap_or(0);
        // SAFETY: tm은 평범한 C 구조체이고 localtime_r은 넘긴 버퍼에만 쓴다.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
        if !ok {
            return Stamp {
                year: 1970,
                month: 1,
                day: 1,
                hour: 0,
                min: 0,
                sec: 0,
            };
        }
        Stamp {
            year: tm.tm_year + 1900,
            month: (tm.tm_mon + 1) as u32,
            day: tm.tm_mday as u32,
            hour: tm.tm_hour as u32,
            min: tm.tm_min as u32,
            sec: tm.tm_sec as u32,
        }
    }
}

/// IMG-2: `YYYYMMDD-HHMMSS-xxxx.확장자` (ASCII, 공백 없음, `xxxx`는 무작위 16진 4자리).
pub fn file_name(t: Stamp, rand: u16, ext: &str) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}-{:04x}.{ext}",
        t.year, t.month, t.day, t.hour, t.min, t.sec, rand
    )
}

/// lmp가 만든 이름인가 (정리 대상은 이것만, IMG-7).
pub fn is_our_file_name(name: &str) -> bool {
    let b = name.as_bytes();
    if b.len() < 21 {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    let hex = b[16..20]
        .iter()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c));
    // 바이트 20 앞까지는 위에서 ASCII인지 본다. 비ASCII 이름에서 글자 중간을 자르지 않게 `get`으로.
    let Some(ext) = name.get(20..) else {
        return false;
    };
    digits(0..8)
        && b[8] == b'-'
        && digits(9..15)
        && b[15] == b'-'
        && hex
        && matches!(ext, ".png" | ".jpg" | ".gif" | ".webp")
}

/// 무작위 16비트 (getrandom, 실패하면 시각·pid 섞기).
pub fn random_u16() -> u16 {
    let mut buf = [0u8; 2];
    // SAFETY: buf에 2바이트까지만 쓴다.
    let n = unsafe { libc::getrandom(buf.as_mut_ptr().cast(), 2, 0) };
    if n == 2 {
        return u16::from_le_bytes(buf);
    }
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    (nanos ^ (std::process::id() << 7)) as u16
}

/// 링크 대상 (IMG-2). 공백·괄호가 있으면 `<...>`로 감싼다 (안의 `<`·`>`·`\`는 역슬래시로).
pub fn link_dest(path: &str) -> String {
    let needs = path
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>'));
    if !needs {
        return path.to_string();
    }
    let mut s = String::with_capacity(path.len() + 2);
    s.push('<');
    for c in path.chars() {
        if matches!(c, '<' | '>' | '\\') {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('>');
    s
}

/// 마크다운 이미지 링크 `![설명](경로)`. 설명 안의 `[`·`]`·`\`는 역슬래시로.
pub fn link(alt: &str, path: &str) -> String {
    let mut a = String::with_capacity(alt.len());
    for c in alt.chars() {
        if matches!(c, '[' | ']' | '\\') {
            a.push('\\');
        }
        a.push(c);
    }
    format!("![{a}]({})", link_dest(path))
}

/// IMG-2 `N`: 새 이미지의 순번. 문서에 있는 이미지 수와 `이미지 N` 설명의 가장 큰 N 중 큰 값 + 1
/// (이미지를 지웠다가 다시 넣어도 같은 이름이 둘 생기지 않게).
pub fn next_number(text: &str) -> usize {
    use pulldown_cmark::{Event, Parser, Tag, TagEnd};
    let mut count = 0;
    let mut max_n = 0;
    let mut alt: Option<String> = None;
    for ev in Parser::new_ext(text, crate::markdown::parser_options()) {
        match ev {
            Event::Start(Tag::Image { .. }) => {
                count += 1;
                alt = Some(String::new());
            }
            Event::Text(t) | Event::Code(t) => {
                if let Some(a) = alt.as_mut() {
                    a.push_str(&t);
                }
            }
            Event::End(TagEnd::Image) => {
                if let Some(a) = alt.take()
                    && let Some(n) = a
                        .trim()
                        .strip_prefix("이미지")
                        .and_then(|r| r.trim().parse::<usize>().ok())
                {
                    max_n = max_n.max(n);
                }
            }
            _ => {}
        }
    }
    count.max(max_n) + 1
}

/// 커서 자리에 넣을 글. 이미지 줄이 썸네일로 보이도록(IMG-5) 링크마다 한 줄을 차지하게 한다:
/// 커서 앞(같은 줄)에 글자가 있으면 앞에 줄바꿈, 뒤에 글자가 있으면 뒤에 줄바꿈.
/// 돌려주는 값: (넣을 글, 넣은 뒤 커서를 둘 위치 = 넣을 글 시작부터 센 글자 수).
pub fn insertion(before_on_line: &str, after_on_line: &str, links: &[String]) -> (String, usize) {
    let mut s = String::new();
    if !before_on_line.trim().is_empty() {
        s.push('\n');
    }
    s.push_str(&links.join("\n"));
    let cursor = s.chars().count();
    if !after_on_line.trim().is_empty() {
        s.push('\n');
    }
    (s, cursor)
}

/// 썸네일 크기 (IMG-5): 비율을 유지하며 `max_w × max_h` 안에 들게 줄인다. 키우지는 않는다. 최소 1px.
pub fn thumb_size(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (1, 1);
    }
    let k = (max_w as f64 / w as f64)
        .min(max_h as f64 / h as f64)
        .min(1.0);
    let tw = ((w as f64 * k).round() as u32).max(1);
    let th = ((h as f64 * k).round() as u32).max(1);
    (tw, th)
}

/// 용량 표시 (IMG-6): `512B`, `96KB`, `1.2MB`.
pub fn human_size(bytes: u64) -> String {
    const K: u64 = 1024;
    if bytes < K {
        format!("{bytes}B")
    } else if bytes < K * K {
        format!("{}KB", ((bytes as f64) / K as f64).round().max(1.0) as u64)
    } else {
        let mb = bytes as f64 / (K * K) as f64;
        if mb < 10.0 {
            format!("{mb:.1}MB")
        } else {
            format!("{}MB", mb.round() as u64)
        }
    }
}

/// [`human_size`]와 같은 단위·자릿수로, 반올림 대신 올림 (한도를 넘은 크기를 보일 때: 262,145B가 "256KB"로 보이지 않게).
pub fn human_size_ceil(bytes: u64) -> String {
    const K: u64 = 1024;
    if bytes < K {
        format!("{bytes}B")
    } else if bytes < K * K {
        let kb = bytes.div_ceil(K);
        if kb < K {
            format!("{kb}KB")
        } else {
            "1.0MB".to_string()
        }
    } else {
        let tenths = bytes.saturating_mul(10).div_ceil(K * K);
        if tenths < 100 {
            format!("{}.{}MB", tenths / 10, tenths % 10)
        } else {
            format!("{}MB", bytes.div_ceil(K * K))
        }
    }
}

/// 퍼센트 인코딩 풀기 (`file://` URL용). 잘못된 인코딩은 그대로 둔다.
fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (
                (b[i + 1] as char).to_digit(16),
                (b[i + 2] as char).to_digit(16),
            )
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

/// 링크 대상 → 읽을 로컬 파일 경로. `http:` 같은 다른 스킴은 `None` (썸네일을 만들지 않음).
/// `file://`는 퍼센트 인코딩을 풀고, `~/`는 홈, 상대 경로는 `base`(편집 중인 파일의 폴더) 기준.
pub fn local_path(url: &str, base: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    if url.is_empty() {
        return None;
    }
    if let Some(rest) = url.strip_prefix("file://") {
        // file:///경로 또는 file://localhost/경로.
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        if !rest.starts_with('/') {
            return None;
        }
        let bytes = percent_decode(rest);
        return Some(PathBuf::from(std::ffi::OsStr::from_bytes(&bytes)));
    }
    // 스킴이 있는 URL (`http:`, `data:` …): 글자·숫자·+-. 뒤에 `:`.
    if let Some(i) = url.find(':') {
        let scheme = &url[..i];
        if !scheme.is_empty()
            && scheme
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            && !url.starts_with('/')
        {
            return None;
        }
    }
    if let Some(rest) = url.strip_prefix("~/") {
        return home.map(|h| h.join(rest));
    }
    let p = Path::new(url);
    if p.is_absolute() {
        Some(p.to_path_buf())
    } else {
        base.map(|b| b.join(p))
    }
}

/// 문서가 참조하는 로컬 이미지 파일. 코드 블록 안은 빼고, 순서대로, 겹침 없이.
///
/// 이미지 링크를 뽑는 곳은 모두 이 함수를 거친다: 기록 메타데이터 `images`(HIST-2, [`image_dir_refs`] →
/// `markdown::image_refs`), IMG-7 보호 목록(지금 문서·고정한 기록, [`cleanup_with_protection`]).
pub fn referenced_files(text: &str, base: Option<&Path>, home: Option<&Path>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for url in crate::markdown::image_paths(text) {
        if let Some(p) = local_path(&url, base, home)
            && !out.contains(&p)
        {
            out.push(p);
        }
    }
    out
}

/// 경로가 이미지 폴더 `dir` **바로 아래** 파일이면 그 파일 이름. 비교는 경로 구성 요소 단위라
/// `images-old/`는 아니고, `..`가 든 경로·상대 경로·폴더 자신도 아니다 (`//`는 하나로 본다).
/// lmp는 이미지 폴더 안에 하위 폴더를 만들지 않는다.
pub fn name_in_dir<'a>(p: &'a Path, dir: &Path) -> Option<&'a str> {
    use std::path::Component;
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    let clean = |p: &Path| p.components().collect::<PathBuf>();
    if p.parent().map(clean) != Some(clean(dir)) {
        return None;
    }
    p.file_name()?.to_str()
}

/// 문서가 참조하는 이미지 중 이미지 폴더 바로 아래 파일 (HIST-2 기록 메타데이터 `images`).
/// 상대 경로·`~/`는 기준 폴더 없이 보므로 빠진다. `file://` 주소는 풀어서 경로로.
pub fn image_dir_refs(text: &str, dir: &Path) -> Vec<PathBuf> {
    referenced_files(text, None, None)
        .into_iter()
        .filter(|p| name_in_dir(p, dir).is_some())
        .collect()
}

/// 이미지 폴더를 만든다 (0700, 이미 있으면 권한만 맞춤).
pub fn ensure_dir(dir: &Path) -> io::Result<()> {
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent)?;
    }
    match DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let m = fs::metadata(dir)?;
    if !m.is_dir() {
        return Err(io::Error::other("이미지 폴더 자리에 파일이 있음"));
    }
    if m.permissions().mode() & 0o777 != 0o700 {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// 새 이름으로 파일을 만들어 `write`로 채운다 (0600, 이름이 겹치면 다른 무작위 값으로 다시).
/// 쓰다 실패하면 만든 파일을 지운다.
/// `ready`면 폴더는 이미 준비됐다고 보고 만들거나 권한을 맞추지 않는다 (프로젝트 폴더, [`ImageDir`]).
fn create_new(
    dir: &Path,
    ready: bool,
    ext: &str,
    mut write: impl FnMut(&mut File) -> io::Result<()>,
) -> io::Result<PathBuf> {
    if !ready {
        ensure_dir(dir)?;
    }
    let stamp = Stamp::now_local();
    for _ in 0..16 {
        let path = dir.join(file_name(stamp, random_u16(), ext));
        let mut f = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let r = write(&mut f).and_then(|_| f.flush());
        if let Err(e) = r {
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        // umask가 0600보다 좁아도 0600을 넘지 않는다. 혹시 넓으면 맞춘다.
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        return Ok(path);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "새 파일 이름을 정하지 못함",
    ))
}

/// 저장할 이미지 폴더 ([`SaveTarget::save`]가 넘김). 캐시 폴더는 저장할 때 만들고 권한을 0700으로 맞춘다 (IMG-7).
/// 프로젝트 폴더는 [`prepare_project_dir`]가 이미 판정·준비했으므로 다시 만지지 않는다 (남의 폴더 권한을 바꾸지 않게).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageDir {
    path: PathBuf,
    ready: bool,
}

impl ImageDir {
    /// 저장할 때 만들고 권한을 맞추는 폴더 (캐시).
    pub fn ensure(path: PathBuf) -> Self {
        Self { path, ready: false }
    }
    fn ready(path: PathBuf) -> Self {
        Self { path, ready: true }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// IMG-1: PNG 바이트를 이미지 폴더에 새 파일로 저장한다.
pub fn save_png(dir: &Path, png: &[u8]) -> io::Result<PathBuf> {
    save_png_to(&ImageDir::ensure(dir.to_path_buf()), png)
}

/// [`save_png`]를 [`ImageDir`]에.
pub fn save_png_to(dir: &ImageDir, png: &[u8]) -> io::Result<PathBuf> {
    create_new(&dir.path, dir.ready, "png", |f| f.write_all(png))
}

/// IMG-3: 이미지 파일을 이미지 폴더로 **복사**한다 (원본을 옮기거나 지워도 링크가 깨지지 않게).
/// 형식은 내용으로 판별하고 확장자는 형식에 맞춘다. 이미지가 아니면 `InvalidData`.
pub fn copy_in(dir: &Path, src: &Path) -> io::Result<(PathBuf, Format, u64)> {
    let mut input = open_regular(src)?;
    let fmt = sniff_open(&mut input)?
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "이미지 파일이 아님"))?;
    copy_open(dir, &mut input, fmt).map(|(p, n)| (p, fmt, n))
}

/// 이미 열어 형식을 판별한 파일([`open_regular`] + [`sniff_open`])을 이미지 폴더로 복사한다 (처음부터).
/// 파일 넣기(FILE-1)가 이미지와 텍스트를 한 핸들로 가를 때 쓴다.
pub fn copy_open(dir: &Path, input: &mut File, fmt: Format) -> io::Result<(PathBuf, u64)> {
    copy_open_to(&ImageDir::ensure(dir.to_path_buf()), input, fmt)
}

/// [`copy_open`]을 [`ImageDir`]에.
pub fn copy_open_to(dir: &ImageDir, input: &mut File, fmt: Format) -> io::Result<(PathBuf, u64)> {
    use std::io::{Seek, SeekFrom};
    input.seek(SeekFrom::Start(0))?;
    let mut n = 0;
    let path = create_new(&dir.path, dir.ready, fmt.ext(), |f| {
        n = io::copy(input, f)?;
        Ok(())
    })?;
    Ok((path, n))
}

/// 이미지 저장 위치 (IMG-9, `[images] location`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location {
    /// `$XDG_CACHE_HOME/lmp/images` (기본, IMG-1).
    Cache,
    /// lmp의 작업 폴더 아래 `.lmp/images` (IMG-9).
    Project,
}

impl Location {
    pub const ALL: [Location; 2] = [Location::Cache, Location::Project];

    pub fn as_str(self) -> &'static str {
        match self {
            Location::Cache => "cache",
            Location::Project => "project",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "cache" => Some(Location::Cache),
            "project" => Some(Location::Project),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Location::Cache => "캐시 폴더",
            Location::Project => "프로젝트 폴더",
        }
    }
}

/// 프로젝트 폴더 안 lmp 폴더 이름 (`.lmp`)과 그 안 이미지 폴더 이름.
pub const PROJECT_DIR: &str = ".lmp";
pub const PROJECT_IMAGES: &str = "images";

/// `작업 폴더/.lmp/images`.
pub fn project_image_dir(cwd: &Path) -> PathBuf {
    cwd.join(PROJECT_DIR).join(PROJECT_IMAGES)
}

/// 작업 폴더를 프로젝트 폴더로 쓰면 안 되는 이유 (IMG-9). 쓸 수 있으면 `None`.
/// `/`와 홈 폴더 그 자체는 프로젝트가 아니다 (홈에 `.lmp`를 만들지 않음). 상대 경로는 기준을 모른다.
/// 두 경로는 부르는 쪽이 정규화해서 준다 (`current_dir`는 이미 실제 경로, 홈은 `canonicalize`).
pub fn project_problem(cwd: &Path, home: Option<&Path>) -> Option<&'static str> {
    let clean = |p: &Path| p.components().collect::<PathBuf>();
    if !cwd.is_absolute() {
        return Some("작업 폴더를 알 수 없음");
    }
    // 링크는 문자열로 넣으므로 UTF-8이 아니면 파일을 가리키지 못한다 (U+FFFD로 바뀜).
    if cwd.to_str().is_none() {
        return Some("작업 폴더 이름이 UTF-8이 아님");
    }
    if clean(cwd) == Path::new("/") {
        return Some("작업 폴더가 /");
    }
    if home.is_some_and(|h| clean(h) == clean(cwd)) {
        return Some("작업 폴더가 홈 폴더");
    }
    None
}

/// `.lmp`를 새로 만들었을 때 그 안에 쓰는 `.gitignore`: `.lmp` 전체를 git이 무시한다.
pub const PROJECT_GITIGNORE: &str = "*\n";

/// `작업 폴더/.lmp/images`를 만든다 (IMG-9). `.lmp`를 **새로 만들었을 때만** `.gitignore`(`*`)를 쓴다.
/// 이미 있던 `.lmp`·`.gitignore`는 건드리지 않는다 (권한도). 새 폴더는 0700.
/// `.lmp`·`images`가 [`dir_trust`]에 걸리면(심볼릭 링크, 폴더 아님, 주인 판정) 오류 (정리도 같은 판정, 부르는 쪽이 캐시로).
/// 프로세스마다 첫 호출 때 남은 임시 폴더(`.lmp.tmp-<pid>-<xxxx>`, 주인 프로세스 없음 + 1시간 넘게 지남)를 지운다 (비정상 종료로 남은 것).
/// 돌려주는 값: (이미지 폴더, `.lmp`를 새로 만들었는가).
///
/// 새 `.lmp`는 옆 임시 폴더에 `.gitignore`까지 다 만든 뒤 `renameat2(RENAME_NOREPLACE)`로 한 번에 바꿔 넣는다.
/// 그래서 `.gitignore` 없는 `.lmp`가 남는 일이 없다: 쓰다 실패하면(디스크 가득 등) 임시 폴더를 지우고 `.lmp`는 생기지 않으며,
/// 창 두 개가 동시에 처음 저장해도 진 쪽은 이긴 쪽이 완성해 둔 `.lmp`를 쓴다.
pub fn prepare_project_dir(cwd: &Path) -> io::Result<(PathBuf, bool)> {
    // 남은 임시 폴더 찾기(작업 폴더 전체 read_dir)는 프로세스(창)마다 첫 저장 때 한 번만.
    static SWEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !SWEPT.swap(true, std::sync::atomic::Ordering::Relaxed) {
        remove_stale_tmp(cwd, SystemTime::now());
    }
    prepare_project_dir_with(cwd, |dir| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .open(dir.join(".gitignore"))?;
        f.write_all(PROJECT_GITIGNORE.as_bytes())?;
        f.sync_all()
    })
}

/// [`prepare_project_dir`]의 본체. `fill`이 새 `.lmp`(임시 폴더)의 내용(`.gitignore`)을 쓴다 (시험에서 실패를 흉내 냄).
fn prepare_project_dir_with(
    cwd: &Path,
    fill: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<(PathBuf, bool)> {
    let lmp = cwd.join(PROJECT_DIR);
    let created = match fs::symlink_metadata(&lmp) {
        Ok(m) => {
            usable_dir(&m, ".lmp")?;
            false
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let tmp = cwd.join(tmp_name(std::process::id(), random_u16()));
            DirBuilder::new().mode(0o700).create(&tmp)?;
            let r = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o700))
                .and_then(|_| fill(&tmp))
                .and_then(|_| rename_noreplace(&tmp, &lmp));
            match r {
                Ok(()) => true,
                Err(e) => {
                    let _ = fs::remove_dir_all(&tmp);
                    if e.kind() != io::ErrorKind::AlreadyExists {
                        return Err(e);
                    }
                    // 다른 창이 먼저 만들었다: 그것을 쓴다.
                    usable_dir(&fs::symlink_metadata(&lmp)?, ".lmp")?;
                    false
                }
            }
        }
        Err(e) => return Err(e),
    };
    let dir = lmp.join(PROJECT_IMAGES);
    let owned = match fs::symlink_metadata(&dir) {
        Ok(m) => usable_dir(&m, ".lmp/images")?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            match DirBuilder::new().mode(0o700).create(&dir) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
            usable_dir(&fs::symlink_metadata(&dir)?, ".lmp/images")?
        }
        Err(e) => return Err(e),
    };
    // 링크가 아닌 내 폴더일 때만 권한을 0700으로 맞춘다 (주인이 다르면 바꿀 수도 없고 바꾸지도 않는다).
    if owned {
        ensure_dir(&dir)?;
    }
    Ok((dir, created))
}

/// 새 `.lmp`를 만드는 임시 폴더 이름: `.lmp.tmp-<pid>-<xxxx>`.
fn tmp_name(pid: u32, rand: u16) -> String {
    format!("{PROJECT_DIR}.tmp-{pid}-{rand:04x}")
}

/// [`tmp_name`] 모양이면 그 pid.
fn tmp_pid(name: &str) -> Option<u32> {
    let rest = name.strip_prefix(PROJECT_DIR)?.strip_prefix(".tmp-")?;
    let (pid, rand) = rest.split_once('-')?;
    // lmp가 만드는 모양과 똑같이: 앞자리 0 없는 십진수 pid, 소문자 16진수 4자리.
    let ok = !pid.is_empty()
        && !pid.starts_with('0')
        && pid.bytes().all(|b| b.is_ascii_digit())
        && rand.len() == 4
        && rand
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
    if ok { pid.parse().ok() } else { None }
}

/// 남은 임시 폴더로 볼 나이. `kill(pid, 0)`은 같은 pid 공간 안에서만 뜻이 있어서(NFS 홈, 호스트와 컨테이너가 같이
/// 마운트한 프로젝트에서는 다른 기계의 살아 있는 lmp가 만드는 중일 수 있다) 수정 시각이 이만큼 지난 것만 지운다.
/// 만드는 데는 밀리초면 끝나므로 시계 차이를 넉넉히 둔 값이다.
const STALE_TMP_AGE: Duration = Duration::from_secs(3600);

/// 비정상 종료로 남은 임시 폴더(우리 이름 모양, 주인 프로세스가 없고, 수정 시각이 [`STALE_TMP_AGE`]보다 오래된,
/// 링크 아닌 내 폴더)를 지운다. 시각이 미래면(시계 차이) 남긴다.
fn remove_stale_tmp(cwd: &Path, now: SystemTime) {
    let Ok(rd) = fs::read_dir(cwd) else { return };
    for ent in rd.flatten() {
        let name = ent.file_name();
        let Some(pid) = name.to_str().and_then(tmp_pid) else {
            continue;
        };
        if pid == std::process::id() || pid_alive(pid) {
            continue;
        }
        let p = ent.path();
        let old = |m: &fs::Metadata| {
            m.modified()
                .is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age >= STALE_TMP_AGE))
        };
        if fs::symlink_metadata(&p)
            .is_ok_and(|m| usable_dir(&m, "tmp").is_ok_and(|own| own) && old(&m))
        {
            crate::logging::log(&format!("남은 임시 폴더를 지움: {}", p.display()));
            let _ = fs::remove_dir_all(&p);
        }
    }
}

/// 그 pid의 프로세스가 있는가 (`kill(pid, 0)`; 권한이 없어도 있는 것으로 본다).
fn pid_alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return true;
    }
    // SAFETY: 신호 0은 보내지 않고 있는지만 본다.
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

/// 프로젝트 폴더(`.lmp`, `.lmp/images`)로 써도 되는가 (저장·정리 같은 판정, IMG-9). 되면 내 것인지(`true`)를 돌려준다.
///
/// - 심볼릭 링크나 폴더가 아닌 것은 안 된다 (다른 곳을 가리킬 수 있음).
/// - 주인이 나이면 된다.
/// - 주인이 달라도, 내가 root가 아니고 그룹·다른 사용자 쓰기 비트(`0o022`)가 없으면 된다. 주인을 마운트 옵션으로 정하는 파일 시스템
///   (id 매핑 없는 sshfs, NFS all_squash, `uid=`로 마운트한 vfat·CIFS)에서는 내가 만든 폴더도 주인이 달라 보이기 때문이다.
///   남이 만든 폴더에 내가 쓸 수 있으려면 보통 그 비트가 있어야 하므로 공유 `/tmp`에 남이 둔 `.lmp`는 여전히 막힌다.
/// - root는 주인이 다른 폴더를 쓰지 않는다 (컨테이너 안 root가 호스트 사용자의 폴더를 지우거나 채우지 않게).
pub fn dir_trust(
    is_symlink: bool,
    is_dir: bool,
    uid: u32,
    mode: u32,
    euid: u32,
) -> Result<bool, &'static str> {
    if is_symlink {
        return Err("심볼릭 링크");
    }
    if !is_dir {
        return Err("자리에 파일이 있음");
    }
    if uid == euid {
        return Ok(true);
    }
    if euid != 0 && mode & 0o022 == 0 {
        return Ok(false);
    }
    Err("주인이 내가 아님")
}

/// [`dir_trust`]를 메타데이터(`symlink_metadata`)로.
fn usable_dir(m: &fs::Metadata, what: &str) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid는 인자 없고 실패하지 않는다.
    let euid = unsafe { libc::geteuid() };
    dir_trust(
        m.file_type().is_symlink(),
        m.is_dir(),
        m.uid(),
        m.mode(),
        euid,
    )
    .map_err(|why| io::Error::other(format!("{what}: {why}")))
}

/// `from`을 `to`로 바꾼다. `to`가 있으면 `AlreadyExists` (빈 폴더도 덮어쓰지 않음).
/// 파일 시스템이 `RENAME_NOREPLACE`를 모르면(EINVAL) 있는지 본 뒤 `rename` (그 사이 틈은 남음).
fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| {
        CString::new(p.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "경로에 NUL"))
    };
    let (f, t) = (c(from)?, c(to)?);
    // SAFETY: 두 경로는 NUL로 끝나는 C 문자열이고 호출 동안 살아 있다.
    let r = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            f.as_ptr(),
            libc::AT_FDCWD,
            t.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if r == 0 {
        return Ok(());
    }
    rename_fallback(io::Error::last_os_error(), from, to)
}

/// `renameat2`가 실패했을 때: 파일 시스템이 `RENAME_NOREPLACE`를 모르면(EINVAL·ENOSYS) 있는지 본 뒤 `rename`,
/// 그 밖의 오류는 그대로.
fn rename_fallback(e: io::Error, from: &Path, to: &Path) -> io::Result<()> {
    match e.raw_os_error() {
        Some(libc::EINVAL) | Some(libc::ENOSYS) => {
            if fs::symlink_metadata(to).is_ok() {
                return Err(io::Error::from(io::ErrorKind::AlreadyExists));
            }
            fs::rename(from, to)
        }
        _ => Err(e),
    }
}

/// 이미지를 저장할 곳 (작업 스레드로 넘김, IMG-1·3·9).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveTarget {
    /// 캐시 이미지 폴더 (`paths::image_dir`). `None`이면 HOME을 모름.
    pub cache: Option<PathBuf>,
    /// `Location::Project`일 때 프로젝트 폴더(작업 폴더). 쓸 수 없는 이유가 있으면 그 이유.
    pub project: Option<Result<PathBuf, String>>,
}

/// 저장한 결과: 쓴 값과, 프로젝트 폴더 대신 캐시에 썼으면 그 이유.
#[derive(Debug)]
pub struct Saved<T> {
    pub value: T,
    pub fallback: Option<String>,
}

impl SaveTarget {
    /// 위치 설정과 작업 폴더·홈으로 정한다 (파일 시스템은 건드리지 않음).
    pub fn new(
        location: Location,
        cache: Option<PathBuf>,
        cwd: Option<&Path>,
        home: Option<&Path>,
    ) -> Self {
        let project = match location {
            Location::Cache => None,
            Location::Project => Some(match cwd {
                None => Err("작업 폴더를 알 수 없음".to_string()),
                Some(c) => match project_problem(c, home) {
                    Some(why) => Err(why.to_string()),
                    None => Ok(c.to_path_buf()),
                },
            }),
        };
        Self { cache, project }
    }

    /// 프로젝트 이미지 폴더 (쓸 수 있는 작업 폴더일 때만, 만들지는 않음). HIST-2 메타데이터·정리가 쓴다.
    pub fn project_dir(&self) -> Option<PathBuf> {
        match &self.project {
            Some(Ok(c)) => Some(project_image_dir(c)),
            _ => None,
        }
    }

    /// 로그 한 줄: "project /x/.lmp/images", "cache /y", "캐시로 (이유)".
    pub fn describe(&self) -> String {
        let cache = || {
            self.cache
                .as_ref()
                .map_or("(없음)".to_string(), |d| d.display().to_string())
        };
        match &self.project {
            None => format!("cache {}", cache()),
            Some(Ok(c)) => format!("project {}", project_image_dir(c).display()),
            Some(Err(why)) => format!("캐시로 ({why}) {}", cache()),
        }
    }

    /// `save(폴더)`로 저장한다. 프로젝트 폴더면 먼저 `.lmp/images`를 만들고, 만들 수 없거나 저장이 실패하면
    /// 캐시 폴더에 다시 저장한다 (이유를 `fallback`에). `InvalidData`(이미지가 아님 등)는 다시 하지 않는다.
    pub fn save<T>(
        &self,
        mut save: impl FnMut(&ImageDir) -> io::Result<T>,
    ) -> io::Result<Saved<T>> {
        let no_cache = || io::Error::other("이미지 폴더를 정할 수 없음 (HOME 없음)");
        let fallback = match &self.project {
            None => None,
            Some(Err(why)) => Some(why.clone()),
            Some(Ok(cwd)) => match prepare_project_dir(cwd) {
                Err(e) => Some(format!("{}: {e}", cwd.join(PROJECT_DIR).display())),
                Ok((dir, created)) => {
                    if created {
                        crate::logging::log(&format!(
                            "프로젝트 이미지 폴더를 만듦: {} (.gitignore *)",
                            dir.display()
                        ));
                    }
                    match save(&ImageDir::ready(dir.clone())) {
                        Ok(value) => {
                            return Ok(Saved {
                                value,
                                fallback: None,
                            });
                        }
                        Err(e) if e.kind() == io::ErrorKind::InvalidData => return Err(e),
                        Err(e) => Some(format!("{}: {e}", dir.display())),
                    }
                }
            },
        };
        if let Some(why) = &fallback {
            crate::logging::log(&format!("이미지 저장 위치: 캐시로 ({why})"));
        }
        let Some(dir) = self.cache.as_deref() else {
            return Err(match &fallback {
                // 프로젝트 쪽 실패 이유도 보이게 (캐시도 정할 수 없을 때).
                Some(why) => io::Error::other(format!(
                    "이미지 폴더를 정할 수 없음 (HOME 없음, 프로젝트 폴더: {why})"
                )),
                None => no_cache(),
            });
        };
        save(&ImageDir::ensure(dir.to_path_buf())).map(|value| Saved { value, fallback })
    }
}

/// 정리할 이미지 폴더 목록 (IMG-7·9): 캐시 폴더, 그리고 위치가 프로젝트이고 지금 작업 폴더의
/// `.lmp/images`가 저장에 쓸 수 있는 폴더([`dir_trust`])일 때 그것. 심볼릭 링크(다른 프로젝트를 가리킬 수 있음)나
/// 주인 판정에 걸리는 폴더(컨테이너 안 root가 호스트 사용자의 이미지를 지우지 않게)는 넣지 않는다. 폴더를 만들지 않는다.
pub fn cleanup_dirs(target: &SaveTarget) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = target.cache.iter().cloned().collect();
    if let Some(Ok(cwd)) = &target.project {
        let lmp = cwd.join(PROJECT_DIR);
        let dir = lmp.join(PROJECT_IMAGES);
        let real_dir = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| usable_dir(&m, "").is_ok());
        if real_dir(&lmp) && real_dir(&dir) && !out.contains(&dir) {
            out.push(dir);
        }
    }
    out
}

/// 정리 대상인가 (IMG-7): lmp가 만든 이름이고, 수정 시각이 보관 기간보다 오래됐고, 보호 목록에 없음.
pub fn should_remove(
    name: &str,
    mtime: SystemTime,
    now: SystemTime,
    keep_days: u32,
    protected: &HashSet<String>,
) -> bool {
    if !is_our_file_name(name) || protected.contains(name) {
        return false;
    }
    let keep = Duration::from_secs(keep_days as u64 * 86_400);
    now.duration_since(mtime).is_ok_and(|age| age > keep)
}

/// 보호할 이미지 파일 이름 (이미지 폴더 안의 것만): `paths` 중 부모가 `dir`인 것.
pub fn names_in_dir(dir: &Path, paths: &[PathBuf]) -> HashSet<String> {
    paths
        .iter()
        .filter_map(|p| name_in_dir(p, dir).map(str::to_string))
        .collect()
}

/// 고정한 기록(HIST-6)이 참조하는 이미지 경로: 메타데이터의 `images`와 기록 원문의 링크([`referenced_files`]).
/// 메타데이터만으로는 모자랄 수 있어 원문도 본다: 이미지 폴더를 모르는 저장소(`with_image_dir` 없이)로 남긴 항목은
/// `images`가 비어 있고, 3단계까지 남긴 항목은 원래 링크 문자열(상대 경로 포함)을 담고 있다.
pub fn pinned_history_images(store: &HistoryStore, home: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(list) = store.list() else {
        return out;
    };
    for meta in list.into_iter().filter(|m| m.pinned) {
        let base = meta
            .file_path
            .as_deref()
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        for u in &meta.images {
            if let Some(p) = local_path(u, base.as_deref(), home) {
                out.push(p);
            }
        }
        if let Ok((_, body)) = store.read(&meta.id) {
            let text = String::from_utf8_lossy(&body);
            out.extend(referenced_files(&text, base.as_deref(), home));
        }
    }
    out
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CleanupReport {
    pub removed: usize,
    pub kept_protected: usize,
    pub kept_recent: usize,
}

/// IMG-7 정리: 이미지 폴더에서 보관 기간이 지난 lmp 이미지를 지운다. `protected`(이름)는 남긴다.
/// 폴더가 없으면 아무것도 안 한다. 일반 파일만 본다 (심볼릭 링크·폴더는 건드리지 않음).
pub fn cleanup(
    dir: &Path,
    keep_days: u32,
    protected: &HashSet<String>,
    now: SystemTime,
) -> io::Result<CleanupReport> {
    let mut rep = CleanupReport::default();
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(rep),
        Err(e) => return Err(e),
    };
    for ent in rd.flatten() {
        let Ok(ft) = ent.file_type() else { continue };
        if !ft.is_file() {
            continue;
        }
        let name = ent.file_name();
        let Some(name) = name.to_str() else { continue };
        if !is_our_file_name(name) {
            continue;
        }
        let Ok(mtime) = ent.metadata().and_then(|m| m.modified()) else {
            continue;
        };
        if should_remove(name, mtime, now, keep_days, protected) {
            if fs::remove_file(ent.path()).is_ok() {
                rep.removed += 1;
            }
        } else if protected.contains(name) {
            rep.kept_protected += 1;
        } else {
            rep.kept_recent += 1;
        }
    }
    Ok(rep)
}

/// 보호할 글 하나: 원문과 상대 경로의 기준 폴더 (복구 초안·방금 복구한 기록, D33).
#[derive(Debug, Clone)]
pub struct ProtectedText {
    pub text: String,
    pub base: Option<PathBuf>,
}

/// IMG-7 정리 전체 (작업 스레드에서 부른다): 보호 목록 = 고정한 기록이 참조하는 이미지 + 지금 문서가 참조하는 이미지
/// + `extra`(복구 초안 전부와 이번 실행에서 복구한 기록, D33)가 참조하는 이미지.
pub fn cleanup_with_protection(
    dir: &Path,
    keep_days: u32,
    history: Option<&HistoryStore>,
    current_text: &str,
    doc_dir: Option<&Path>,
    home: Option<&Path>,
    extra: &[ProtectedText],
) -> io::Result<CleanupReport> {
    let paths = protected_paths(history, current_text, doc_dir, home, extra);
    cleanup(
        dir,
        keep_days,
        &names_in_dir(dir, &paths),
        SystemTime::now(),
    )
}

/// 정리에서 남길 이미지 경로 전부 ([`cleanup_with_protection`]의 보호 목록). 폴더마다 [`names_in_dir`]로 가른다.
pub fn protected_paths(
    history: Option<&HistoryStore>,
    current_text: &str,
    doc_dir: Option<&Path>,
    home: Option<&Path>,
    extra: &[ProtectedText],
) -> Vec<PathBuf> {
    let mut paths = referenced_files(current_text, doc_dir, home);
    if let Some(h) = history {
        paths.extend(pinned_history_images(h, home));
    }
    for t in extra {
        paths.extend(referenced_files(&t.text, t.base.as_deref(), home));
    }
    paths
}

/// 여러 이미지 폴더를 정리한다 (IMG-9: 캐시 + 지금 작업 폴더의 `.lmp/images`, [`cleanup_dirs`]).
/// 보호 목록은 한 번만 모으고 폴더마다 그 폴더 안 이름으로 비교한다. 폴더는 지우지 않는다.
pub fn cleanup_all(
    dirs: &[PathBuf],
    keep_days: u32,
    protected: &[PathBuf],
    now: SystemTime,
) -> Vec<(PathBuf, io::Result<CleanupReport>)> {
    dirs.iter()
        .map(|d| {
            let r = cleanup(d, keep_days, &names_in_dir(d, protected), now);
            (d.clone(), r)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp() -> Stamp {
        Stamp {
            year: 2026,
            month: 12,
            day: 6,
            hour: 4,
            min: 3,
            sec: 9,
        }
    }

    #[test]
    fn names() {
        let n = file_name(stamp(), 0xa1f3, "png");
        assert_eq!(n, "20261206-040309-a1f3.png");
        assert!(n.is_ascii() && !n.contains(' '));
        assert_eq!(
            file_name(stamp(), 0x000b, "jpg"),
            "20261206-040309-000b.jpg"
        );
        assert!(is_our_file_name(&n));
        assert!(is_our_file_name("20261206-040309-000b.webp"));
        assert!(!is_our_file_name("20261206-040309-A1F3.png"));
        assert!(!is_our_file_name("20261206-040309-a1f3.txt"));
        assert!(!is_our_file_name("내 사진.png"));
        assert!(!is_our_file_name("20261206_040309-a1f3.png"));
        assert!(!is_our_file_name(".20261206-040309-a1f3.png"));
    }

    #[test]
    fn links() {
        assert_eq!(
            link(
                "이미지 1",
                "/home/u/.cache/lmp/images/20261216-143512-a1f3.png"
            ),
            "![이미지 1](/home/u/.cache/lmp/images/20261216-143512-a1f3.png)"
        );
        // 공백이 있으면 <...>.
        assert_eq!(
            link("이미지 2", "/home/My User/.cache/lmp/images/a.png"),
            "![이미지 2](</home/My User/.cache/lmp/images/a.png>)"
        );
        assert_eq!(link_dest("/a(b)/c.png"), "</a(b)/c.png>");
        assert_eq!(link_dest("/a b/<c>.png"), r"</a b/\<c\>.png>");
        assert_eq!(link("[x]", "/a.png"), r"![\[x\]](/a.png)");
        // 만든 링크를 다시 읽으면 같은 경로 (pulldown-cmark).
        for p in [
            "/home/My User/.cache/lmp/images/a.png",
            "/a(b)/c.png",
            "/a b/<c>.png",
            r"/a\b c.png",
            "/홈/사용자/그림.png",
        ] {
            let t = link("이미지 1", p);
            assert_eq!(crate::markdown::image_paths(&t), vec![p.to_string()], "{t}");
        }
    }

    #[test]
    fn numbering() {
        assert_eq!(next_number(""), 1);
        assert_eq!(next_number("글\n![이미지 1](/a.png)\n"), 2);
        assert_eq!(next_number("![a](/a.png) ![b](/b.png)"), 3);
        // 이미지 1을 지우고 이미지 2만 남아도 다음은 3.
        assert_eq!(next_number("![이미지 2](/b.png)"), 3);
        assert_eq!(next_number("![이미지 7](/b.png) ![x](/c.png)"), 8);
        // 코드 블록 안은 세지 않는다.
        assert_eq!(next_number("```\n![이미지 5](/a.png)\n```\n"), 1);
    }

    #[test]
    fn insert_shape() {
        let l = vec!["![이미지 1](/a.png)".to_string()];
        assert_eq!(insertion("", "", &l), ("![이미지 1](/a.png)".into(), 16));
        assert_eq!(
            insertion("글", "", &l),
            ("\n![이미지 1](/a.png)".into(), 17)
        );
        assert_eq!(
            insertion("", "뒤", &l),
            ("![이미지 1](/a.png)\n".into(), 16)
        );
        assert_eq!(
            insertion("앞 ", " 뒤", &l),
            ("\n![이미지 1](/a.png)\n".into(), 17)
        );
        assert_eq!(insertion("  ", "", &l).0, "![이미지 1](/a.png)");
        let two = vec!["![a](/a.png)".to_string(), "![b](/b.png)".to_string()];
        assert_eq!(insertion("", "", &two).0, "![a](/a.png)\n![b](/b.png)");
    }

    #[test]
    fn thumb_sizes() {
        // 높이 제한 (비율 유지).
        assert_eq!(thumb_size(1280, 720, 560, 108), (192, 108));
        assert_eq!(thumb_size(390, 844, 560, 108), (50, 108));
        // 작은 이미지는 키우지 않는다.
        assert_eq!(thumb_size(40, 30, 560, 108), (40, 30));
        // 아주 넓은 이미지는 너비 제한.
        assert_eq!(thumb_size(4000, 200, 400, 108), (400, 20));
        assert_eq!(thumb_size(10000, 1, 400, 108), (400, 1));
        assert_eq!(thumb_size(0, 10, 400, 108), (1, 1));
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(512), "512B");
        assert_eq!(human_size(96 * 1024 + 100), "96KB");
        assert_eq!(human_size(1024), "1KB");
        assert_eq!(human_size(1_258_291), "1.2MB");
        assert_eq!(human_size(25 * 1024 * 1024), "25MB");
        assert_eq!(human_size_ceil(512), "512B");
        assert_eq!(human_size_ceil(256 * 1024), "256KB");
        assert_eq!(human_size_ceil(256 * 1024 + 1), "257KB");
        assert_eq!(human_size_ceil(1024 * 1024 - 1), "1.0MB");
        assert_eq!(human_size_ceil(1024 * 1024), "1.0MB");
        assert_eq!(human_size_ceil(1024 * 1024 + 1), "1.1MB");
        assert_eq!(human_size_ceil(10 * 1024 * 1024 - 1), "10MB");
        assert_eq!(human_size_ceil(16 * 1024 * 1024 + 1), "17MB");
    }

    #[test]
    fn sniffing() {
        assert_eq!(
            Format::sniff(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"),
            Some(Format::Png)
        );
        assert_eq!(Format::sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(Format::Jpeg));
        assert_eq!(Format::sniff(b"GIF89a...."), Some(Format::Gif));
        assert_eq!(Format::sniff(b"RIFF\x10\0\0\0WEBPVP8 "), Some(Format::Webp));
        assert_eq!(Format::sniff(b"RIFF\x10\0\0\0WAVEfmt "), None);
        assert_eq!(Format::sniff(b"<svg"), None);
        assert_eq!(Format::sniff(b""), None);
    }

    #[test]
    fn local_paths() {
        let base = Path::new("/w/proj");
        let home = Path::new("/home/u");
        let lp = |u: &str| local_path(u, Some(base), Some(home));
        assert_eq!(lp("/a/b.png"), Some(PathBuf::from("/a/b.png")));
        assert_eq!(lp("img/b.png"), Some(PathBuf::from("/w/proj/img/b.png")));
        assert_eq!(lp("~/x.png"), Some(PathBuf::from("/home/u/x.png")));
        assert_eq!(
            lp("file:///a%20b/%ED%95%9C.png"),
            Some(PathBuf::from("/a b/한.png"))
        );
        assert_eq!(lp("file://localhost/a.png"), Some(PathBuf::from("/a.png")));
        assert_eq!(lp("https://example.com/a.png"), None);
        assert_eq!(lp("data:image/png;base64,AAAA"), None);
        assert_eq!(lp("C:a.png"), None);
        assert_eq!(lp(""), None);
        assert_eq!(local_path("x.png", None, None), None);
        assert_eq!(
            referenced_files(
                "![a](/i/a.png) ![b](</i/b c.png>) ![c](http://x/c.png) ![a2](/i/a.png)\n```\n![d](/i/d.png)\n```",
                Some(base),
                Some(home)
            ),
            vec![PathBuf::from("/i/a.png"), PathBuf::from("/i/b c.png")]
        );
    }

    #[test]
    fn removal_rule() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * 86_400);
        let day = |d: u64| now - Duration::from_secs(d * 86_400);
        let keep: HashSet<String> = ["20261201-000000-0001.png".to_string()].into();
        let old = "20261101-000000-abcd.png";
        assert!(should_remove(old, day(8), now, 7, &HashSet::new()));
        assert!(!should_remove(old, day(6), now, 7, &HashSet::new()));
        // 보관 기간 설정 (30일).
        assert!(!should_remove(old, day(8), now, 30, &HashSet::new()));
        // 고정 기록·현재 문서가 참조하면 남김.
        assert!(!should_remove(
            "20261201-000000-0001.png",
            day(40),
            now,
            7,
            &keep
        ));
        // lmp가 만든 이름이 아니면 남김.
        assert!(!should_remove(
            "내 그림.png",
            day(40),
            now,
            7,
            &HashSet::new()
        ));
        // 미래 시각(시계가 돌아감)이면 남김.
        assert!(!should_remove(
            old,
            now + Duration::from_secs(60),
            now,
            7,
            &HashSet::new()
        ));
    }

    #[test]
    fn protected_names() {
        let dir = Path::new("/c/lmp/images");
        let n = names_in_dir(
            dir,
            &[
                PathBuf::from("/c/lmp/images/a.png"),
                PathBuf::from("/c/lmp/images//b.png"),
                PathBuf::from("/c/lmp/other/c.png"),
                PathBuf::from("/elsewhere/d.png"),
            ],
        );
        assert_eq!(n, ["a.png".to_string(), "b.png".to_string()].into());
        // 한 함수(name_in_dir)가 기록 메타데이터(image_dir_refs)와 정리 보호 목록을 같이 정한다.
        let nd = |p: &str| name_in_dir(Path::new(p), dir).map(str::to_string);
        assert_eq!(nd("/c/lmp/images/x.png").as_deref(), Some("x.png"));
        assert_eq!(nd("/c/lmp/images/../images/x.png"), None);
        assert_eq!(nd("/c/lmp/images-old/x.png"), None);
        assert_eq!(nd("/c/lmp/images/sub/x.png"), None);
        assert_eq!(nd("/c/lmp/images"), None);
        assert_eq!(nd("images/x.png"), None);
        assert_eq!(
            image_dir_refs(
                "![a](/c/lmp/images/a.png) ![b](file:///c/lmp/images/b%20c.png) ![r](rel.png) ![o](/o/x.png)",
                dir
            ),
            vec![
                PathBuf::from("/c/lmp/images/a.png"),
                PathBuf::from("/c/lmp/images/b c.png")
            ]
        );
    }

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "lmp-images-test-{tag}-{}-{}",
            std::process::id(),
            random_u16()
        ));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn save_and_copy_permissions() {
        let root = tmpdir("save");
        let dir = root.join("cache/lmp/images");
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        let p = save_png(&dir, &png).unwrap();
        assert_eq!(fs::read(&p).unwrap(), png);
        assert!(is_our_file_name(p.file_name().unwrap().to_str().unwrap()));
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // 복사: 원본 권한(0644)과 상관없이 0600, 확장자는 내용 형식대로.
        let src = root.join("사진 원본.png");
        fs::write(&src, b"GIF89a-data").unwrap();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o644)).unwrap();
        let (c, fmt, n) = copy_in(&dir, &src).unwrap();
        assert_eq!((fmt, n), (Format::Gif, 11));
        assert!(c.to_str().unwrap().ends_with(".gif"));
        assert_eq!(
            fs::metadata(&c).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::remove_file(&src).unwrap();
        assert_eq!(fs::read(&c).unwrap(), b"GIF89a-data");
        // 이미지가 아니면 거절하고 아무것도 만들지 않는다.
        let txt = root.join("a.txt");
        fs::write(&txt, b"hello").unwrap();
        let before = fs::read_dir(&dir).unwrap().count();
        assert_eq!(
            copy_in(&dir, &txt).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), before);
        // 폴더 권한이 넓으면 고친다.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        save_png(&dir, &png).unwrap();
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn cleanup_dir() {
        let root = tmpdir("clean");
        let dir = root.join("images");
        ensure_dir(&dir).unwrap();
        let now = SystemTime::now();
        let old = now - Duration::from_secs(10 * 86_400);
        let mk = |name: &str, t: SystemTime| {
            let p = dir.join(name);
            fs::write(&p, b"x").unwrap();
            File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(t)
                .unwrap();
        };
        mk("20261101-000000-0001.png", old); // 지움
        mk("20261101-000000-0002.png", old); // 보호
        mk("20261215-000000-0003.png", now); // 최근
        mk("notes.txt", old); // lmp 이름 아님
        let prot: HashSet<String> = ["20261101-000000-0002.png".to_string()].into();
        let r = cleanup(&dir, 7, &prot, now).unwrap();
        assert_eq!(
            r,
            CleanupReport {
                removed: 1,
                kept_protected: 1,
                kept_recent: 1
            }
        );
        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            vec![
                "20261101-000000-0002.png",
                "20261215-000000-0003.png",
                "notes.txt"
            ]
        );
        assert_eq!(
            cleanup(&root.join("없음"), 7, &prot, now).unwrap(),
            CleanupReport::default()
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn pinned_history_protects() {
        use crate::history::{ClosedBy, NewEntry, Trigger};
        let root = tmpdir("hist");
        let store = HistoryStore::new(root.join("history"), 200);
        let rec = |text: &str, ms: i64| {
            store
                .record(&NewEntry {
                    content: text.as_bytes(),
                    text,
                    file_path: Some(Path::new("/w/p.md")),
                    closed_by: ClosedBy::Saved,
                    trigger: Trigger::User,
                    now_ms: ms,
                    original_damaged: false,
                })
                .unwrap()
        };
        rec("![a](/c/images/pinned.png) ![r](rel.png)", 1_000);
        rec("![b](/c/images/unpinned.png)", 2_000);
        let list = store.list().unwrap();
        // 최신순: 먼저 남긴 항목(pinned.png)이 끝에 있다.
        let pinned_id = list.last().unwrap().id.clone();
        store.set_pinned(&pinned_id, true).unwrap();
        let mut got = pinned_history_images(&store, None);
        got.sort();
        got.dedup();
        assert_eq!(
            got,
            vec![
                PathBuf::from("/c/images/pinned.png"),
                PathBuf::from("/w/rel.png")
            ]
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn non_ascii_name_does_not_panic() {
        // 바이트 20이 한글 글자 중간 (L5): 자르기 전에 판정해 패닉 없이 거짓.
        assert!(!is_our_file_name("20261216-120000-ab가.png"));
        assert!(!is_our_file_name("20261216-120000-abc가.png"));
        assert!(!is_our_file_name("20261216-120000-abcd가"));
        assert!(!is_our_file_name("가나다라마바사아자차카.png"));
        assert!(is_our_file_name("20261216-120000-abcd.png"));
    }

    #[test]
    fn fifo_and_symlink_inputs() {
        use std::os::unix::fs::symlink;
        let root = tmpdir("fifo");
        let dir = root.join("images");
        fs::create_dir_all(&root).unwrap();
        // FIFO: 막히지 않고 바로 거절 (L11). 쓰는 쪽이 없는 FIFO를 그냥 열면 영원히 기다린다.
        let fifo = root.join("pipe.png");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        // SAFETY: 경로 문자열은 NUL로 끝난다.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let t = std::time::Instant::now();
        assert_eq!(sniff_file(&fifo), None);
        assert_eq!(
            copy_in(&dir, &fifo).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        // FIFO를 가리키는 심볼릭 링크도.
        let to_fifo = root.join("to-fifo.png");
        symlink(&fifo, &to_fifo).unwrap();
        assert_eq!(sniff_file(&to_fifo), None);
        assert_eq!(
            copy_in(&dir, &to_fifo).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(t.elapsed() < Duration::from_secs(2));
        // 폴더·장치도 거절.
        assert_eq!(sniff_file(&root), None);
        assert_eq!(sniff_file(Path::new("/dev/null")), None);
        // 일반 이미지 파일을 가리키는 심볼릭 링크는 그 파일 (전과 같음), 내용은 대상 파일의 것.
        let real = root.join("real.png");
        fs::write(&real, b"\x89PNG\r\n\x1a\nbody").unwrap();
        let link = root.join("link.png");
        symlink(&real, &link).unwrap();
        assert_eq!(sniff_file(&link), Some(Format::Png));
        let (p, fmt, n) = copy_in(&dir, &link).unwrap();
        assert_eq!((fmt, n), (Format::Png, 12));
        assert_eq!(fs::read(&p).unwrap(), b"\x89PNG\r\n\x1a\nbody");
        assert!(!fs::symlink_metadata(&p).unwrap().file_type().is_symlink());
        // 끊어진 링크는 NotFound (붙여넣기에서 "이미지가 아님"으로 셈).
        let dangling = root.join("dangling.png");
        symlink(root.join("없음.png"), &dangling).unwrap();
        assert_eq!(sniff_file(&dangling), None);
        assert_eq!(
            copy_in(&dir, &dangling).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn extra_protected_texts() {
        // 복구 초안·방금 복구한 기록이 참조하는 이미지는 지우지 않는다 (D33, L1).
        let root = tmpdir("extra");
        let dir = root.join("images");
        ensure_dir(&dir).unwrap();
        let old = SystemTime::now() - Duration::from_secs(10 * 86_400);
        for n in [
            "20261101-000000-0001.png",
            "20261101-000000-0002.png",
            "20261101-000000-0003.png",
        ] {
            let p = dir.join(n);
            fs::write(&p, b"x").unwrap();
            File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        let extra = vec![
            ProtectedText {
                text: format!("초안 ![a]({}/20261101-000000-0001.png)", dir.display()),
                base: None,
            },
            // 상대 경로는 초안의 원본 파일 폴더 기준.
            ProtectedText {
                text: "![b](images/20261101-000000-0002.png)".into(),
                base: Some(root.clone()),
            },
        ];
        let r = cleanup_with_protection(&dir, 7, None, "", None, None, &extra).unwrap();
        assert_eq!((r.removed, r.kept_protected), (1, 2));
        assert!(dir.join("20261101-000000-0001.png").exists());
        assert!(dir.join("20261101-000000-0002.png").exists());
        assert!(!dir.join("20261101-000000-0003.png").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn location_parse_and_problem() {
        assert_eq!(Location::parse(" Project "), Some(Location::Project));
        assert_eq!(Location::parse("cache"), Some(Location::Cache));
        assert_eq!(Location::parse("repo"), None);
        for l in Location::ALL {
            assert_eq!(Location::parse(l.as_str()), Some(l));
        }
        let home = Path::new("/home/u");
        assert_eq!(project_problem(Path::new("/home/u/proj"), Some(home)), None);
        assert_eq!(project_problem(Path::new("/srv/x"), None), None);
        assert!(project_problem(Path::new("/"), Some(home)).is_some());
        assert!(project_problem(Path::new("/home/u"), Some(home)).is_some());
        assert!(project_problem(Path::new("/home/u/"), Some(home)).is_some());
        assert!(project_problem(Path::new("rel"), Some(home)).is_some());
        assert_eq!(
            project_image_dir(Path::new("/p")),
            PathBuf::from("/p/.lmp/images")
        );
        let t = SaveTarget::new(
            Location::Project,
            Some("/c".into()),
            Some(Path::new("/p")),
            Some(home),
        );
        assert_eq!(t.project_dir(), Some(PathBuf::from("/p/.lmp/images")));
        assert_eq!(t.describe(), "project /p/.lmp/images");
        let t = SaveTarget::new(Location::Project, Some("/c".into()), Some(home), Some(home));
        assert_eq!(t.project_dir(), None);
        assert!(
            t.describe().starts_with("캐시로 (작업 폴더가 홈 폴더)"),
            "{}",
            t.describe()
        );
        let t = SaveTarget::new(
            Location::Cache,
            Some("/c".into()),
            Some(Path::new("/p")),
            None,
        );
        assert_eq!(
            (t.project_dir(), t.describe()),
            (None, "cache /c".to_string())
        );
    }

    #[test]
    fn project_dir_created_with_gitignore() {
        let root = tmpdir("proj");
        let cwd = root.join("work");
        fs::create_dir_all(&cwd).unwrap();
        let cache = root.join("cache/lmp/images");
        let t = SaveTarget::new(Location::Project, Some(cache.clone()), Some(&cwd), None);
        // 정리 대상: 아직 .lmp가 없으면 캐시만 (만들지 않음).
        assert_eq!(cleanup_dirs(&t), vec![cache.clone()]);
        assert!(!cwd.join(".lmp").exists());
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        let s = t.save(|d| save_png_to(d, &png)).unwrap();
        assert!(s.fallback.is_none());
        assert_eq!(s.value.parent().unwrap(), cwd.join(".lmp/images"));
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&cwd.join(".lmp")), 0o700);
        assert_eq!(mode(&cwd.join(".lmp/images")), 0o700);
        assert_eq!(mode(&s.value), 0o600);
        assert_eq!(
            fs::read_to_string(cwd.join(".lmp/.gitignore")).unwrap(),
            "*\n"
        );
        assert_eq!(
            cleanup_dirs(&t),
            vec![cache.clone(), cwd.join(".lmp/images")]
        );
        // 이미 있던 .lmp: .gitignore를 다시 만들지 않고, 사용자가 바꾼 것도 건드리지 않는다.
        let other = root.join("other");
        fs::create_dir_all(other.join(".lmp")).unwrap();
        fs::set_permissions(other.join(".lmp"), fs::Permissions::from_mode(0o755)).unwrap();
        let (d, created) = prepare_project_dir(&other).unwrap();
        assert!(!created);
        assert_eq!(d, other.join(".lmp/images"));
        assert!(!other.join(".lmp/.gitignore").exists());
        assert_eq!(mode(&other.join(".lmp")), 0o755);
        fs::write(cwd.join(".lmp/.gitignore"), "mine\n").unwrap();
        prepare_project_dir(&cwd).unwrap();
        assert_eq!(
            fs::read_to_string(cwd.join(".lmp/.gitignore")).unwrap(),
            "mine\n"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn project_dir_falls_back_to_cache() {
        let root = tmpdir("fallback");
        let cwd = root.join("work");
        fs::create_dir_all(&cwd).unwrap();
        // .lmp 자리에 파일이 있어 폴더를 만들 수 없다 → 캐시에.
        fs::write(cwd.join(".lmp"), b"x").unwrap();
        let cache = root.join("cache/lmp/images");
        let t = SaveTarget::new(Location::Project, Some(cache.clone()), Some(&cwd), None);
        let png = b"\x89PNG\r\n\x1a\nrest".to_vec();
        let s = t.save(|d| save_png_to(d, &png)).unwrap();
        assert!(s.fallback.is_some());
        assert_eq!(s.value.parent().unwrap(), cache);
        assert_eq!(cleanup_dirs(&t), vec![cache.clone()]);
        // .lmp/images 자리에 파일.
        fs::remove_file(cwd.join(".lmp")).unwrap();
        fs::create_dir_all(cwd.join(".lmp")).unwrap();
        fs::write(cwd.join(".lmp/images"), b"x").unwrap();
        let s = t.save(|d| save_png_to(d, &png)).unwrap();
        assert_eq!(s.value.parent().unwrap(), cache);
        // 저장이 실패해도 캐시에 다시 (InvalidData는 다시 하지 않음).
        fs::remove_file(cwd.join(".lmp/images")).unwrap();
        let mut calls = 0;
        let s = t
            .save(|d| {
                calls += 1;
                if d.path().starts_with(&cwd) {
                    Err(io::Error::from(io::ErrorKind::PermissionDenied))
                } else {
                    Ok(d.path().to_path_buf())
                }
            })
            .unwrap();
        assert_eq!(
            (calls, s.value, s.fallback.is_some()),
            (2, cache.clone(), true)
        );
        let mut calls = 0;
        let e = t
            .save(|_| -> io::Result<()> {
                calls += 1;
                Err(io::Error::from(io::ErrorKind::InvalidData))
            })
            .unwrap_err();
        assert_eq!((calls, e.kind()), (1, io::ErrorKind::InvalidData));
        // 홈 그 자체: 만들지 않고 캐시에.
        let t = SaveTarget::new(
            Location::Project,
            Some(cache.clone()),
            Some(&cwd),
            Some(&cwd),
        );
        let s = t.save(|d| save_png_to(d, &png)).unwrap();
        assert_eq!(s.value.parent().unwrap(), cache);
        assert!(s.fallback.is_some());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn cleanup_project_dir_too() {
        let root = tmpdir("projclean");
        let cwd = root.join("work");
        fs::create_dir_all(&cwd).unwrap();
        let cache = root.join("cache");
        ensure_dir(&cache).unwrap();
        let (pdir, _) = prepare_project_dir(&cwd).unwrap();
        let old = SystemTime::now() - Duration::from_secs(10 * 86_400);
        let put = |d: &Path, n: &str| {
            let p = d.join(n);
            fs::write(&p, b"x").unwrap();
            File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(old)
                .unwrap();
        };
        put(&cache, "20261101-000000-0001.png");
        put(&pdir, "20261101-000000-0002.png");
        put(&pdir, "20261101-000000-0003.png");
        put(&pdir, "keep-me.png");
        let t = SaveTarget::new(Location::Project, Some(cache.clone()), Some(&cwd), None);
        let dirs = cleanup_dirs(&t);
        let protected = protected_paths(
            None,
            &format!("![a]({}/20261101-000000-0003.png)", pdir.display()),
            None,
            None,
            &[],
        );
        let r = cleanup_all(&dirs, 7, &protected, SystemTime::now());
        assert_eq!(r.len(), 2);
        assert_eq!(r[1].1.as_ref().unwrap().removed, 1);
        assert!(!cache.join("20261101-000000-0001.png").exists());
        assert!(!pdir.join("20261101-000000-0002.png").exists());
        assert!(pdir.join("20261101-000000-0003.png").exists());
        assert!(pdir.join("keep-me.png").exists());
        // 비어도 폴더와 .gitignore는 남는다.
        fs::remove_file(pdir.join("20261101-000000-0003.png")).unwrap();
        fs::remove_file(pdir.join("keep-me.png")).unwrap();
        cleanup_all(&dirs, 7, &[], SystemTime::now());
        assert!(pdir.is_dir() && cwd.join(".lmp/.gitignore").exists());
        // 심볼릭 링크인 .lmp/images는 정리하지 않는다 (다른 프로젝트 폴더일 수 있음).
        let elsewhere = root.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::remove_dir(&pdir).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &pdir).unwrap();
        assert_eq!(cleanup_dirs(&t), vec![cache.clone()]);
        // 위치가 캐시면 프로젝트 폴더는 보지 않는다.
        let t = SaveTarget::new(Location::Cache, Some(cache.clone()), Some(&cwd), None);
        assert_eq!(cleanup_dirs(&t), vec![cache]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn project_dir_partial_failure_leaves_nothing() {
        let root = tmpdir("partial");
        let cwd = root.join("work");
        fs::create_dir_all(&cwd).unwrap();
        // .gitignore 쓰기가 실패하면(디스크 가득 등) .lmp도 임시 폴더도 남지 않는다.
        let e = prepare_project_dir_with(&cwd, |d| {
            fs::write(d.join(".gitignore"), b"")?;
            Err(io::Error::other("ENOSPC 흉내"))
        })
        .unwrap_err();
        assert!(e.to_string().contains("ENOSPC"));
        assert_eq!(fs::read_dir(&cwd).unwrap().count(), 0, "남은 것이 있음");
        // 다음 저장은 .gitignore와 함께 새로 만든다.
        let (d, created) = prepare_project_dir(&cwd).unwrap();
        assert!(created && d.is_dir());
        assert_eq!(
            fs::read_to_string(cwd.join(".lmp/.gitignore")).unwrap(),
            "*\n"
        );
        assert_eq!(fs::read_dir(&cwd).unwrap().count(), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn project_dir_race_uses_winner() {
        let root = tmpdir("race");
        let cwd = root.join("work");
        fs::create_dir_all(&cwd).unwrap();
        // 내 임시 폴더를 채우는 사이 다른 창이 .lmp(.gitignore 포함)를 먼저 만들었다.
        let (d, created) = prepare_project_dir_with(&cwd, |_| {
            let w = cwd.join(".lmp");
            fs::create_dir(&w)?;
            fs::write(w.join(".gitignore"), b"*\n")?;
            Ok(())
        })
        .unwrap();
        assert!(!created);
        assert_eq!(d, cwd.join(".lmp/images"));
        // 빈 .lmp도 덮어쓰지 않는다 (RENAME_NOREPLACE).
        let names: Vec<_> = fs::read_dir(&cwd)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from(".lmp")]);
        let empty = root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        let (_, created) =
            prepare_project_dir_with(&empty, |_| fs::create_dir(empty.join(".lmp"))).unwrap();
        assert!(!created);
        assert!(!empty.join(".lmp/.gitignore").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn project_dir_refuses_symlinks() {
        let root = tmpdir("plink");
        let cwd = root.join("work");
        let target = root.join("target");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        // .lmp가 링크: 쓰지 않고 대상 권한도 바꾸지 않는다.
        std::os::unix::fs::symlink(&target, cwd.join(".lmp")).unwrap();
        assert!(prepare_project_dir(&cwd).is_err());
        assert_eq!(mode(&target), 0o755);
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        // .lmp/images가 링크.
        fs::remove_file(cwd.join(".lmp")).unwrap();
        fs::create_dir(cwd.join(".lmp")).unwrap();
        std::os::unix::fs::symlink(&target, cwd.join(".lmp/images")).unwrap();
        assert!(prepare_project_dir(&cwd).is_err());
        assert_eq!(mode(&target), 0o755);
        // 저장은 캐시로 대체된다.
        let cache = root.join("cache");
        let t = SaveTarget::new(Location::Project, Some(cache.clone()), Some(&cwd), None);
        let s = t.save(|d| save_png_to(d, b"\x89PNG\r\n\x1a\n")).unwrap();
        assert!(s.fallback.unwrap().contains("심볼릭 링크"));
        assert_eq!(s.value.parent().unwrap(), cache);
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn project_dir_refuses_foreign_owner() {
        use std::os::unix::fs::MetadataExt;
        // root일 때만: 남의 uid로 바꾼 .lmp는 쓰지 않는다 (공유 /tmp 같은 곳).
        if unsafe { libc::geteuid() } != 0 {
            return;
        }
        let root = tmpdir("owner");
        let cwd = root.join("work");
        fs::create_dir_all(cwd.join(".lmp")).unwrap();
        std::os::unix::fs::chown(cwd.join(".lmp"), Some(65534), Some(65534)).unwrap();
        assert_eq!(fs::metadata(cwd.join(".lmp")).unwrap().uid(), 65534);
        let e = prepare_project_dir(&cwd).unwrap_err();
        assert!(e.to_string().contains("주인"), "{e}");
        assert!(!cwd.join(".lmp/images").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn non_utf8_cwd_and_no_cache_reason() {
        use std::os::unix::ffi::OsStrExt;
        let bad = Path::new(std::ffi::OsStr::from_bytes(b"/srv/\xff"));
        assert!(project_problem(bad, None).unwrap().contains("UTF-8"));
        // HOME이 없어 캐시도 없으면 프로젝트 쪽 이유도 오류에 보인다.
        let t = SaveTarget::new(Location::Project, None, Some(Path::new("/")), None);
        let e = t.save(|_| Ok(())).unwrap_err();
        assert!(
            e.to_string().contains("HOME 없음") && e.to_string().contains("작업 폴더가 /"),
            "{e}"
        );
    }

    #[test]
    fn dir_trust_rules() {
        // (링크, 폴더, 주인, 권한, 나) → 결과
        assert_eq!(dir_trust(false, true, 1000, 0o700, 1000), Ok(true));
        assert_eq!(dir_trust(false, true, 1000, 0o777, 1000), Ok(true));
        assert!(dir_trust(true, true, 1000, 0o700, 1000).is_err());
        assert!(dir_trust(false, false, 1000, 0o600, 1000).is_err());
        // 주인을 마운트 옵션으로 정하는 파일 시스템: 주인이 달라도 남이 쓸 수 없는 폴더면 쓴다.
        assert_eq!(dir_trust(false, true, 0, 0o755, 1000), Ok(false));
        assert_eq!(dir_trust(false, true, 65534, 0o700, 1000), Ok(false));
        // 공유 /tmp에 남이 둔 쓰기 열린 폴더는 안 된다.
        assert!(dir_trust(false, true, 2000, 0o777, 1000).is_err());
        assert!(dir_trust(false, true, 2000, 0o770, 1000).is_err());
        assert!(dir_trust(false, true, 2000, 0o1733, 1000).is_err());
        // root는 남의 폴더를 쓰지 않는다.
        assert!(dir_trust(false, true, 1000, 0o700, 0).is_err());
        assert_eq!(dir_trust(false, true, 0, 0o700, 0), Ok(true));
    }

    #[test]
    fn cleanup_skips_foreign_dir_as_root() {
        // root일 때만: nobody 소유 .lmp/images는 정리 대상이 아니다 (저장과 같은 판정).
        if unsafe { libc::geteuid() } != 0 {
            return;
        }
        let root = tmpdir("cforeign");
        let cwd = root.join("work");
        fs::create_dir_all(cwd.join(".lmp/images")).unwrap();
        let t = SaveTarget::new(Location::Project, Some(root.join("c")), Some(&cwd), None);
        assert_eq!(cleanup_dirs(&t).len(), 2);
        std::os::unix::fs::chown(cwd.join(".lmp/images"), Some(65534), Some(65534)).unwrap();
        assert_eq!(cleanup_dirs(&t), vec![root.join("c")]);
        std::os::unix::fs::chown(cwd.join(".lmp/images"), Some(0), Some(0)).unwrap();
        std::os::unix::fs::chown(cwd.join(".lmp"), Some(65534), Some(65534)).unwrap();
        assert_eq!(cleanup_dirs(&t), vec![root.join("c")]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn stale_tmp_dirs_removed() {
        assert_eq!(tmp_pid(".lmp.tmp-123-0a1f"), Some(123));
        assert_eq!(tmp_pid(".lmp.tmp-123-0A1F"), None);
        assert_eq!(tmp_pid(".lmp.tmp-12x-0a1f"), None);
        assert_eq!(tmp_pid(".lmp.tmp--0a1f"), None);
        assert_eq!(tmp_pid(".lmp.tmp-1-0a1"), None);
        assert_eq!(tmp_pid(".lmp"), None);
        assert_eq!(tmp_name(7, 0xab), ".lmp.tmp-7-00ab");
        assert_eq!(tmp_pid(".lmp.tmp-0999-abcd"), None);
        assert_eq!(tmp_pid(".lmp.tmp-0-abcd"), None);
        let root = tmpdir("stale");
        let cwd = root.join("work");
        let dead = cwd.join(tmp_name(999_999_999, 1));
        let dead_new = cwd.join(tmp_name(999_999_998, 3));
        let dead_future = cwd.join(tmp_name(999_999_997, 4));
        let live = cwd.join(tmp_name(1, 2));
        let other = cwd.join(".lmp.tmp-old");
        for d in [&dead, &dead_new, &dead_future, &live, &other] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(dead.join(".gitignore"), "*\n").unwrap();
        let now = SystemTime::now();
        let set = |d: &Path, t: SystemTime| File::open(d).unwrap().set_modified(t).unwrap();
        let two_h = Duration::from_secs(2 * 3600);
        for d in [&dead, &live, &other] {
            set(d, now - two_h);
        }
        set(&dead_future, now + two_h);
        // 없는 pid이고 오래된 것만 지운다. pid가 없어도 최근(다른 기계·컨테이너의 lmp가 만드는 중일 수 있음)·
        // 미래 시각(시계 차이)은 남기고, 살아 있는 pid·다른 이름도 남긴다.
        remove_stale_tmp(&cwd, now);
        assert!(!dead.exists());
        for d in [&dead_new, &dead_future, &live, &other] {
            assert!(d.exists(), "{d:?}");
        }
        // 한 시간이 지나면 그것도 지운다.
        remove_stale_tmp(&cwd, now + two_h);
        assert!(!dead_new.exists() && dead_future.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rename_fallback_without_noreplace() {
        let root = tmpdir("rfb");
        fs::create_dir_all(root.join("a")).unwrap();
        let einval = || io::Error::from_raw_os_error(libc::EINVAL);
        // 대상이 없으면 rename.
        rename_fallback(einval(), &root.join("a"), &root.join("b")).unwrap();
        assert!(root.join("b").is_dir() && !root.join("a").exists());
        // 대상이 있으면(빈 폴더라도) AlreadyExists, 바꾸지 않는다.
        fs::create_dir_all(root.join("a")).unwrap();
        let e = rename_fallback(
            io::Error::from_raw_os_error(libc::ENOSYS),
            &root.join("a"),
            &root.join("b"),
        )
        .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert!(root.join("a").is_dir());
        // 다른 오류는 그대로.
        let e = rename_fallback(
            io::Error::from_raw_os_error(libc::EACCES),
            &root.join("a"),
            &root.join("c"),
        )
        .unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EACCES));
        assert!(!root.join("c").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn ready_dir_is_not_touched() {
        // 준비된 프로젝트 폴더는 저장할 때 권한을 다시 맞추지 않는다 (남의 폴더에 chmod하지 않게).
        // 캐시 폴더(ensure)는 지금처럼 0700으로 맞춘다.
        let root = tmpdir("ready");
        let dir = root.join("images");
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let p = save_png_to(&ImageDir::ready(dir.clone()), b"\x89PNG\r\n\x1a\n").unwrap();
        assert_eq!((mode(&dir), mode(&p)), (0o755, 0o600));
        save_png_to(&ImageDir::ensure(dir.clone()), b"\x89PNG\r\n\x1a\n").unwrap();
        assert_eq!(mode(&dir), 0o700);
        // 프로젝트 저장은 ready로 넘긴다.
        let cwd = root.join("work");
        fs::create_dir_all(&cwd).unwrap();
        let t = SaveTarget::new(Location::Project, Some(root.join("c")), Some(&cwd), None);
        let s = t.save(|d| Ok(d.clone())).unwrap();
        assert_eq!(s.value, ImageDir::ready(cwd.join(".lmp/images")));
        fs::remove_dir_all(&root).unwrap();
    }

    /// 파일 이름의 시각(IMG-2)은 C 라이브러리의 지역 시각이다: `date`가 보이는 값과 같다.
    #[test]
    fn stamp_is_local_time() {
        let date = || {
            let o = std::process::Command::new("date")
                .arg("+%Y %m %d %H %M")
                .output()
                .unwrap();
            String::from_utf8(o.stdout).unwrap()
        };
        for _ in 0..5 {
            let before = date();
            let s = Stamp::now_local();
            if date() != before {
                continue; // 그사이 분이 바뀜: 다시
            }
            assert_eq!(
                format!(
                    "{:04} {:02} {:02} {:02} {:02}\n",
                    s.year, s.month, s.day, s.hour, s.min
                ),
                before
            );
            assert!(s.sec <= 60);
            return;
        }
        panic!("분이 계속 바뀜");
    }

    /// 파일 이름의 무작위 4자리는 부를 때마다 달라진다.
    #[test]
    fn random_u16_varies() {
        let v: std::collections::HashSet<u16> = (0..64).map(|_| random_u16()).collect();
        assert!(v.len() > 1, "64번 모두 같은 값: {v:?}");
    }

    /// 남은 임시 폴더 정리의 pid 확인: 0은 있다고 보고(지우지 않음), pid_t를 넘으면 없다고 본다.
    /// 다른 사용자 프로세스(pid 1)도 있다고 본다.
    #[test]
    fn pid_alive_rules() {
        assert!(pid_alive(std::process::id()));
        assert!(pid_alive(0));
        assert!(pid_alive(1));
        assert!(!pid_alive(u32::MAX));
        assert!(!pid_alive(i32::MAX as u32 + 1));
        let mut c = std::process::Command::new("true").spawn().unwrap();
        let dead = c.id();
        c.wait().unwrap();
        assert!(!pid_alive(dead));
    }

    /// 이미지 폴더: 위 폴더까지 만들고 0700. 넓으면 좁히고, 자리에 파일이 있으면 오류.
    #[test]
    fn ensure_dir_tightens_and_rejects_file() {
        let root = tmpdir("ensure");
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let d = root.join("a").join("images");
        ensure_dir(&d).unwrap();
        assert_eq!(mode(&d), 0o700);
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        ensure_dir(&d).unwrap();
        assert_eq!(mode(&d), 0o700);
        fs::write(root.join("file"), b"x").unwrap();
        assert!(ensure_dir(&root.join("file")).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
