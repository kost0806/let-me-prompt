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
fn create_new(
    dir: &Path,
    ext: &str,
    mut write: impl FnMut(&mut File) -> io::Result<()>,
) -> io::Result<PathBuf> {
    ensure_dir(dir)?;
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

/// IMG-1: PNG 바이트를 이미지 폴더에 새 파일로 저장한다.
pub fn save_png(dir: &Path, png: &[u8]) -> io::Result<PathBuf> {
    create_new(dir, "png", |f| f.write_all(png))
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
    use std::io::{Seek, SeekFrom};
    input.seek(SeekFrom::Start(0))?;
    let mut n = 0;
    let path = create_new(dir, fmt.ext(), |f| {
        n = io::copy(input, f)?;
        Ok(())
    })?;
    Ok((path, n))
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
    let mut paths = referenced_files(current_text, doc_dir, home);
    if let Some(h) = history {
        paths.extend(pinned_history_images(h, home));
    }
    for t in extra {
        paths.extend(referenced_files(&t.text, t.base.as_deref(), home));
    }
    let protected = names_in_dir(dir, &paths);
    cleanup(dir, keep_days, &protected, SystemTime::now())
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
}
