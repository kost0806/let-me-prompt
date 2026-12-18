//! 기록 저장소 (HIST-1, HIST-2, HIST-6, HIST-7, EXIT-7).
//!
//! 위치: `$XDG_DATA_HOME/lmp/history/` (폴더 0700, 파일 0600).
//!
//! **형식**: 항목 하나 = 파일 하나 `<id>.entry`.
//! 첫 줄은 메타데이터 JSON 한 줄([`EntryMeta`]), 줄바꿈 하나, 그 뒤는 원문 바이트 그대로
//! (저장했다면 파일에 쓴 바이트와 같다: BOM·CRLF 포함).
//! `id`는 `20261216T030405678Z-1a2b` 형태(UTC 시각 + 4자리 16진수)라서 파일 이름의
//! 사전순이 시간순이다. 뒷자리는 보통 무작위지만, 같은 밀리초에 앞선 항목이 있으면 그 + 1이라
//! 같은 밀리초 안에서도 생긴 순서대로 정렬된다 (D34). 쓰기는 같은 폴더의 임시 파일에 쓴 뒤 `rename`으로 바꿔치기한다.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const FORMAT_VERSION: u32 = 1;
pub const DEFAULT_LIMIT: usize = 200;
const EXT: &str = "entry";

/// 닫은 방식 (HIST-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClosedBy {
    /// 저장하고 닫음.
    Saved,
    /// 버리고 닫음 (EXIT-4).
    Discarded,
    /// 저장에 실패함 (EXIT-10, 또는 신호 종료 중 실패).
    SaveFailed,
    /// 비정상 종료: 주인 프로세스 없이 남은 복구 초안을 다음 실행이 옮긴 것 (D30).
    Crashed,
}

/// 닫기를 일으킨 것.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// 단축키·창 닫기·✕·[다시 시도].
    User,
    /// SIGTERM/SIGINT/SIGHUP (EXIT-6).
    Signal,
    /// 패닉 중 비상 저장 (NFR-8).
    Panic,
    /// 다음 실행이 복구 초안에서 옮김 (D30).
    Recovered,
}

/// 항목 메타데이터 (파일 첫 줄의 JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntryMeta {
    pub format: u32,
    pub id: String,
    /// 닫은 시각 (UTC, ISO 8601).
    pub closed_at: String,
    /// 닫은 시각 (유닉스 밀리초).
    pub closed_at_ms: i64,
    /// 원래 파일 이름 (표준 출력 모드면 없음).
    pub file_name: Option<String>,
    /// 원래 파일 전체 경로.
    pub file_path: Option<String>,
    pub closed_by: ClosedBy,
    pub trigger: Trigger,
    /// ★ 고정 (HIST-6). 고정한 항목은 정리에서 빠진다.
    pub pinned: bool,
    /// 본문이 참조하는 이미지 중 이미지 폴더 아래의 경로 (HIST-2, [`crate::markdown::image_refs`]).
    /// IMG-7 정리 때 고정 항목의 이미지를 남기고, 기록 목록의 "이미지 N"에 쓴다.
    pub images: Vec<String>,
    /// 본문 바이트 수.
    pub bytes: usize,
    /// 저장하다 실패했고 되돌리지도 못해 원본 파일이 손상됐을 수 있음 (D31). 거짓이면 쓰지 않는다.
    #[serde(default, skip_serializing_if = "is_false")]
    pub original_damaged: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// 새로 남길 항목.
#[derive(Debug, Clone)]
pub struct NewEntry<'a> {
    /// 원문 바이트 그대로.
    pub content: &'a [u8],
    /// 같은 내용의 문자열 (이미지 경로 추출용).
    pub text: &'a str,
    pub file_path: Option<&'a Path>,
    pub closed_by: ClosedBy,
    pub trigger: Trigger,
    pub now_ms: i64,
    /// D31: 원본이 손상됐을 수 있음.
    pub original_damaged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordOutcome {
    Written(String),
    SkippedEmpty,
    SkippedDuplicate,
    /// 설정에서 기록 남기기를 꺼서 남기지 않음 (HIST-7).
    SkippedDisabled,
}

#[derive(Debug, Clone)]
pub struct HistoryStore {
    dir: PathBuf,
    limit: usize,
    /// 이미지 폴더 (`$XDG_CACHE_HOME/lmp/images`, IMG-9면 작업 폴더의 `.lmp/images`도).
    /// 메타데이터 `images`는 이 아래 경로만 담는다.
    image_dirs: Vec<PathBuf>,
}

impl HistoryStore {
    pub fn new(dir: PathBuf, limit: usize) -> Self {
        Self {
            dir,
            limit,
            image_dirs: Vec::new(),
        }
    }

    /// 이미지 폴더를 알려 준다 (HIST-2: 이 아래를 가리키는 이미지 링크만 메타데이터에 남긴다).
    /// 여러 번 부르면 폴더가 더해진다 (IMG-9: 캐시 + 프로젝트).
    pub fn with_image_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.image_dirs.extend(dir);
        self
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn entry_path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.{EXT}"))
    }

    fn ensure_dir(&self) -> io::Result<()> {
        if let Some(parent) = self.dir.parent() {
            fs::create_dir_all(parent)?;
        }
        match DirBuilder::new().mode(0o700).create(&self.dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        let meta = fs::metadata(&self.dir)?;
        if meta.permissions().mode() & 0o777 != 0o700 {
            fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    /// 기록을 남긴다 (HIST-1). 빈 내용·바로 앞 기록과 같은 내용은 건너뛴다.
    /// 남긴 뒤 보관 개수를 정리한다 (HIST-7).
    pub fn record(&self, e: &NewEntry) -> io::Result<RecordOutcome> {
        let body = e
            .content
            .strip_prefix(crate::document::BOM)
            .unwrap_or(e.content);
        if String::from_utf8_lossy(body).trim().is_empty() {
            return Ok(RecordOutcome::SkippedEmpty);
        }
        self.ensure_dir()?;
        let latest = self.latest_id()?;
        // 원본이 손상됐을 수 있는 상태(D31)는 같은 내용이어도 남긴다: 그 사실(메타 `original_damaged`)이
        // 기록에 있어야 한다.
        if !e.original_damaged
            && let Some(latest) = &latest
            && let Ok((_, content)) = self.read(latest)
            && content == e.content
        {
            return Ok(RecordOutcome::SkippedDuplicate);
        }

        let images: Vec<String> = self
            .image_dirs
            .iter()
            .flat_map(|d| crate::markdown::image_refs(e.text, d))
            .collect();
        let mut attempt = 0u32;
        let id = loop {
            let id = new_id(e.now_ms, latest.as_deref(), attempt);
            let meta = EntryMeta {
                format: FORMAT_VERSION,
                id: id.clone(),
                closed_at: crate::timeutil::iso8601(e.now_ms),
                closed_at_ms: e.now_ms,
                file_name: e
                    .file_path
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned()),
                file_path: e.file_path.map(|p| p.to_string_lossy().into_owned()),
                closed_by: e.closed_by,
                trigger: e.trigger,
                pinned: false,
                images: images.clone(),
                bytes: e.content.len(),
                original_damaged: e.original_damaged,
            };
            // 저장에 실패했거나 버린 내용은 기록이 유일한 사본이라 디스크까지 내린다.
            match self.write_new(&id, &meta, e.content, e.closed_by != ClosedBy::Saved) {
                Ok(()) => break id,
                // D32: 같은 이름이 이미 있으면 덮지 않고 새 이름으로 다시.
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(err),
            }
            attempt += 1;
            if attempt > 64 {
                return Err(io::Error::other("기록 id를 만들지 못함"));
            }
        };
        // D32: 방금 쓴 항목은 정리에서 빼 둔다 (시계가 뒤로 가 가장 오래된 id가 돼도).
        let _ = self.prune_keeping(Some(&id));
        Ok(RecordOutcome::Written(id))
    }

    /// 새 항목 파일: 임시 파일에 쓰고, 같은 이름이 없을 때만 그 이름으로 옮긴 뒤 폴더를 fsync한다 (D32).
    /// 같은 이름이 있으면 `AlreadyExists`.
    fn write_new(&self, id: &str, meta: &EntryMeta, content: &[u8], sync: bool) -> io::Result<()> {
        let tmp = self.dir.join(format!(".{id}.tmp"));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
            .open(&tmp)?;
        let r = (|| -> io::Result<()> {
            write_entry(&mut file, meta, content)?;
            if sync {
                file.sync_all()?;
            }
            drop(file);
            rename_noreplace(&tmp, &self.entry_path(id))
        })();
        if r.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        r?;
        sync_dir(&self.dir);
        Ok(())
    }

    fn entry_ids(&self) -> io::Result<Vec<String>> {
        let rd = match fs::read_dir(&self.dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut ids: Vec<String> = rd
            .filter_map(|d| d.ok())
            .filter_map(|d| {
                let name = d.file_name().into_string().ok()?;
                let id = name.strip_suffix(&format!(".{EXT}"))?;
                (!id.starts_with('.')).then(|| id.to_string())
            })
            .collect();
        ids.sort();
        Ok(ids)
    }

    /// 가장 최근 항목 id.
    pub fn latest_id(&self) -> io::Result<Option<String>> {
        Ok(self.entry_ids()?.pop())
    }

    /// 메타데이터만 읽는다 (첫 줄).
    pub fn read_meta(&self, id: &str) -> io::Result<EntryMeta> {
        let f = File::open(self.entry_path(id))?;
        let mut line = Vec::new();
        BufReader::new(f).read_until(b'\n', &mut line)?;
        parse_header(&line)
    }

    /// 메타데이터와 원문 바이트.
    pub fn read(&self, id: &str) -> io::Result<(EntryMeta, Vec<u8>)> {
        let mut all = Vec::new();
        File::open(self.entry_path(id))?.read_to_end(&mut all)?;
        let nl = all
            .iter()
            .position(|&b| b == b'\n')
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "머리줄 없음"))?;
        let meta = parse_header(&all[..nl])?;
        Ok((meta, all[nl + 1..].to_vec()))
    }

    /// 기록 패널용 목록: 고정한 항목이 맨 위, 나머지는 최신순 (HIST-3).
    /// 읽지 못하는 파일은 건너뛴다.
    pub fn list(&self) -> io::Result<Vec<EntryMeta>> {
        let mut v: Vec<EntryMeta> = self
            .entry_ids()?
            .iter()
            .filter_map(|id| self.read_meta(id).ok())
            .collect();
        v.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.id.cmp(&a.id)));
        Ok(v)
    }

    /// 기록 패널용: 모든 항목의 메타데이터와 본문 (HIST-8: 패널을 열 때만 부른다).
    /// 읽지 못하는 파일은 건너뛴다. 순서는 id 순(오래된 것 먼저).
    pub fn read_all(&self) -> io::Result<Vec<(EntryMeta, Vec<u8>)>> {
        Ok(self
            .entry_ids()?
            .iter()
            .filter_map(|id| self.read(id).ok())
            .collect())
    }

    /// ★ 고정/해제 (HIST-6). 바로 디스크에 쓴다.
    pub fn set_pinned(&self, id: &str, pinned: bool) -> io::Result<()> {
        self.rewrite_meta(id, |m| m.pinned = pinned)
    }

    /// 닫은 방식을 고친다 (D20: 저장 실패 뒤 [다시 시도]로 저장에 성공하면 "저장"으로).
    pub fn set_closed_by(&self, id: &str, closed_by: ClosedBy) -> io::Result<()> {
        self.rewrite_meta(id, |m| m.closed_by = closed_by)
    }

    /// 저장 실패 항목을 "저장"으로 고친다 (D20: [다시 시도]로 저장에 성공). 저장에 성공했으니 원본은
    /// 더 이상 손상된 상태가 아니다 (D31 메타 `original_damaged`도 내린다).
    pub fn mark_saved(&self, id: &str) -> io::Result<()> {
        self.rewrite_meta(id, |m| {
            m.closed_by = ClosedBy::Saved;
            m.original_damaged = false;
        })
    }

    /// 메타데이터만 바꿔 다시 쓴다 (본문 바이트는 그대로). 바뀐 것이 없으면 쓰지 않는다.
    /// 임시 파일은 새로 만들 때만 연다 (O_EXCL·O_NOFOLLOW, 0600): 남이 미리 둔 파일·링크를 따라 쓰지 않는다 (D36).
    fn rewrite_meta(&self, id: &str, change: impl FnOnce(&mut EntryMeta)) -> io::Result<()> {
        let (mut meta, content) = self.read(id)?;
        let before = meta.clone();
        change(&mut meta);
        if meta == before {
            return Ok(());
        }
        let tmp = self.dir.join(format!(".{id}.meta.tmp"));
        let open = || {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
                .open(&tmp)
        };
        let mut f = match open() {
            // 앞선 실행이 남긴 임시 파일(또는 링크): 지우고 한 번 더. 지우기는 링크 자체를 지운다.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                fs::remove_file(&tmp)?;
                open()?
            }
            r => r?,
        };
        let r = (|| -> io::Result<()> {
            write_entry(&mut f, &meta, &content)?;
            f.sync_all()?;
            fs::rename(&tmp, self.entry_path(id))
        })();
        if r.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        r?;
        sync_dir(&self.dir);
        Ok(())
    }

    /// 항목 하나 지우기.
    pub fn remove(&self, id: &str) -> io::Result<()> {
        fs::remove_file(self.entry_path(id))
    }

    /// 보관 개수 정리 (HIST-7): 고정하지 않은 항목 중 최신 `limit`개만 남긴다.
    /// 머리줄을 읽지 못하는 파일은 지우지 않는다. 오래된(1시간 넘은) 임시 파일은 지운다.
    /// 돌려주는 값: 지운 항목 수.
    pub fn prune(&self) -> io::Result<usize> {
        self.prune_keeping(None)
    }

    /// [`prune`](Self::prune)과 같되 `keep` 항목은 지우지 않는다 (D32: 방금 쓴 항목).
    /// `keep`이 고정하지 않은 항목이면 한도 안의 한 자리를 차지하고, 나머지에서 오래된 것부터 지운다.
    pub fn prune_keeping(&self, keep: Option<&str>) -> io::Result<usize> {
        let mut unpinned: Vec<String> = Vec::new();
        let mut keep_counts = false;
        for id in self.entry_ids()? {
            if let Ok(m) = self.read_meta(&id)
                && !m.pinned
            {
                if Some(id.as_str()) == keep {
                    keep_counts = true;
                } else {
                    unpinned.push(id);
                }
            }
        }
        let room = self.limit.saturating_sub(usize::from(keep_counts));
        let mut removed = 0;
        if unpinned.len() > room {
            let excess = unpinned.len() - room;
            for id in &unpinned[..excess] {
                if self.remove(id).is_ok() {
                    removed += 1;
                }
            }
        }
        if let Ok(rd) = fs::read_dir(&self.dir) {
            for d in rd.filter_map(|d| d.ok()) {
                let name = d.file_name();
                let name = name.to_string_lossy();
                if name.starts_with('.') && name.ends_with(".tmp") {
                    let old = d
                        .metadata()
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .is_some_and(|age| age.as_secs() > 3600);
                    if old {
                        let _ = fs::remove_file(d.path());
                    }
                }
            }
        }
        Ok(removed)
    }
}

/// 폴더 fsync (rename을 디스크에 내림). 실패해도 기록 자체는 남아 있으므로 무시한다.
pub(crate) fn sync_dir(dir: &Path) {
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
}

/// 같은 이름이 없을 때만 옮긴다 (D32). `renameat2(RENAME_NOREPLACE)`, 파일 시스템이 지원하지 않으면
/// `link` + `unlink`(link는 대상이 있으면 실패). 대상이 있으면 `AlreadyExists`.
pub(crate) fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| {
        CString::new(p.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "경로에 NUL"))
    };
    let (f, t) = (c(from)?, c(to)?);
    // SAFETY: 유효한 C 문자열 두 개로 시스템 호출. glibc 래퍼 대신 syscall을 써서 libc 종류와 상관없게 한다.
    let r = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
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
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP) => {
            fs::hard_link(from, to)?;
            let _ = fs::remove_file(from);
            Ok(())
        }
        _ => Err(e),
    }
}

fn write_entry(f: &mut File, meta: &EntryMeta, content: &[u8]) -> io::Result<()> {
    let header = serde_json::to_vec(meta).map_err(io::Error::other)?;
    let mut buf = Vec::with_capacity(header.len() + 1 + content.len());
    buf.extend_from_slice(&header);
    buf.push(b'\n');
    buf.extend_from_slice(content);
    f.write_all(&buf)
}

fn parse_header(line: &[u8]) -> io::Result<EntryMeta> {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    serde_json::from_slice(line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// 새 항목 id: `<UTC 시각>-<4자리 16진수>`.
///
/// 같은 밀리초에 앞선 항목(`latest` = 지금 가장 큰 id)이 있으면 그 뒷자리 + 1을 써서, 사전순 = 생긴 순서가
/// 같은 밀리초 안에서도 지켜진다 (D34). 아니면 무작위 값(위쪽 절반은 비워 두어 + 1이 넘치지 않게).
/// `attempt`(같은 이름이 이미 있어 다시 만드는 횟수)만큼 더 뒤로 간다.
fn new_id(now_ms: i64, latest: Option<&str>, attempt: u32) -> String {
    let stamp = crate::timeutil::compact(now_ms);
    let next = latest
        .and_then(|l| l.strip_prefix(stamp.as_str()))
        .and_then(|rest| rest.strip_prefix('-'))
        .and_then(|hex| u16::from_str_radix(hex, 16).ok())
        .map(|n| u32::from(n) + 1);
    match next {
        Some(n) if n + attempt <= 0xffff => format!("{stamp}-{:04x}", n + attempt),
        // 뒷자리를 다 썼다 (같은 밀리초에 수만 개): 다음 밀리초로.
        Some(_) => new_id(now_ms + 1, None, attempt),
        None => format!(
            "{stamp}-{:04x}",
            (random16(attempt) & 0x7fff) as u32 + attempt
        ),
    }
}

/// 겹침 방지용 16비트 값 (암호용 아님).
fn random16(salt: u32) -> u16 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = nanos
        ^ ((std::process::id() as u64) << 32)
        ^ (salt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    // splitmix64
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    x as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    fn store(name: &str, limit: usize) -> HistoryStore {
        let d = std::env::temp_dir().join(format!("lmp-hist-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        HistoryStore::new(d.join("lmp").join("history"), limit)
    }

    fn entry<'a>(content: &'a str, ms: i64, by: ClosedBy) -> NewEntry<'a> {
        NewEntry {
            content: content.as_bytes(),
            text: content,
            file_path: Some(Path::new("/tmp/claude-prompt-1.md")),
            closed_by: by,
            trigger: Trigger::User,
            now_ms: ms,
            original_damaged: false,
        }
    }

    #[test]
    fn writes_with_permissions_and_metadata() {
        let s = store("perm", 200)
            .with_image_dir(Some(PathBuf::from("/x")))
            .with_image_dir(Some(PathBuf::from("/p/.lmp/images")));
        let out = s
            .record(&entry(
                "# 제목\n![a](/x/a.png) ![b](/y/b.png) ![c](/p/.lmp/images/c.png)\n",
                1_000,
                ClosedBy::Discarded,
            ))
            .unwrap();
        let RecordOutcome::Written(id) = out else {
            panic!("{out:?}")
        };
        assert_eq!(fs::metadata(s.dir()).unwrap().mode() & 0o777, 0o700);
        let p = s.dir().join(format!("{id}.entry"));
        assert_eq!(fs::metadata(&p).unwrap().mode() & 0o777, 0o600);
        let (meta, content) = s.read(&id).unwrap();
        assert_eq!(
            content,
            "# 제목\n![a](/x/a.png) ![b](/y/b.png) ![c](/p/.lmp/images/c.png)\n".as_bytes()
        );
        assert_eq!(meta.closed_by, ClosedBy::Discarded);
        assert_eq!(meta.file_name.as_deref(), Some("claude-prompt-1.md"));
        assert_eq!(meta.images, vec!["/x/a.png", "/p/.lmp/images/c.png"]);
        assert!(!meta.pinned);
        assert!(id.starts_with("19700101T000001000Z-"));
    }

    #[test]
    fn raw_bytes_kept() {
        let s = store("raw", 200);
        let bytes = b"\xEF\xBB\xBFa\r\nb\r\n";
        let e = NewEntry {
            content: bytes,
            text: "a\r\nb\r\n",
            file_path: None,
            closed_by: ClosedBy::Saved,
            trigger: Trigger::Signal,
            now_ms: 5,
            original_damaged: false,
        };
        let RecordOutcome::Written(id) = s.record(&e).unwrap() else {
            panic!()
        };
        assert_eq!(s.read(&id).unwrap().1, bytes);
        assert_eq!(s.read_meta(&id).unwrap().trigger, Trigger::Signal);
    }

    #[test]
    fn skips_empty_and_duplicate() {
        let s = store("skip", 200);
        assert_eq!(
            s.record(&entry("", 1, ClosedBy::Saved)).unwrap(),
            RecordOutcome::SkippedEmpty
        );
        assert_eq!(
            s.record(&entry(" \n\t\n", 1, ClosedBy::Saved)).unwrap(),
            RecordOutcome::SkippedEmpty
        );
        assert!(matches!(
            s.record(&entry("a", 1, ClosedBy::Saved)).unwrap(),
            RecordOutcome::Written(_)
        ));
        assert_eq!(
            s.record(&entry("a", 2, ClosedBy::Discarded)).unwrap(),
            RecordOutcome::SkippedDuplicate
        );
        assert!(matches!(
            s.record(&entry("b", 3, ClosedBy::Saved)).unwrap(),
            RecordOutcome::Written(_)
        ));
        // 바로 앞(b)과 다르면 예전(a)과 같아도 남긴다.
        assert!(matches!(
            s.record(&entry("a", 4, ClosedBy::Saved)).unwrap(),
            RecordOutcome::Written(_)
        ));
        assert_eq!(s.list().unwrap().len(), 3);
    }

    #[test]
    fn prune_keeps_pinned_and_newest() {
        let s = store("prune", 3);
        let mut ids = Vec::new();
        for i in 0..4 {
            let c = format!("item {i}");
            let RecordOutcome::Written(id) = s
                .record(&entry(&c, 1000 * (i + 1), ClosedBy::Saved))
                .unwrap()
            else {
                panic!()
            };
            ids.push(id);
        }
        // 한도 3이므로 가장 오래된 0번이 지워졌다.
        assert!(s.read_meta(&ids[0]).is_err());
        s.set_pinned(&ids[1], true).unwrap();
        for i in 4..8 {
            let c = format!("item {i}");
            s.record(&entry(&c, 1000 * (i + 1), ClosedBy::Saved))
                .unwrap();
        }
        let list = s.list().unwrap();
        // 고정 1개 + 고정 안 한 최신 3개.
        assert_eq!(list.len(), 4);
        assert_eq!(list[0].id, ids[1]);
        assert!(list[0].pinned);
        let rest: Vec<i64> = list[1..].iter().map(|m| m.closed_at_ms).collect();
        assert_eq!(rest, vec![8000, 7000, 6000]);
        // 고정을 풀면 다음 정리에서 빠진다.
        s.set_pinned(&ids[1], false).unwrap();
        assert_eq!(s.prune().unwrap(), 1);
        assert_eq!(s.list().unwrap().len(), 3);
    }

    #[test]
    fn prune_never_removes_just_written_even_if_clock_went_back() {
        // D32: 시계가 뒤로 가서 새 항목 id가 가장 오래된 것이 돼도 방금 쓴 항목은 남는다.
        let s = store("prune-clock", 3);
        for i in 0..3 {
            s.record(&entry(
                &format!("item {i}"),
                10_000 * (i + 1),
                ClosedBy::Saved,
            ))
            .unwrap();
        }
        let RecordOutcome::Written(id) = s.record(&entry("past", 5, ClosedBy::Saved)).unwrap()
        else {
            panic!()
        };
        let list = s.list().unwrap();
        assert_eq!(list.len(), 3);
        assert!(list.iter().any(|m| m.id == id), "방금 쓴 항목이 지워짐");
        // 대신 나머지 중 가장 오래된 것(10000)이 지워졌다.
        assert!(!list.iter().any(|m| m.closed_at_ms == 10_000));
        // 한도 1이어도 방금 쓴 것은 남는다.
        let s1 = store("prune-one", 1);
        s1.record(&entry("a", 2_000, ClosedBy::Saved)).unwrap();
        let RecordOutcome::Written(id) = s1.record(&entry("b", 1_000, ClosedBy::Saved)).unwrap()
        else {
            panic!()
        };
        let list = s1.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, id);
    }

    #[test]
    fn rename_noreplace_keeps_existing() {
        let s = store("noreplace", 200);
        fs::create_dir_all(s.dir()).unwrap();
        let a = s.dir().join("a");
        let b = s.dir().join("b");
        fs::write(&a, b"new").unwrap();
        fs::write(&b, b"old").unwrap();
        let e = rename_noreplace(&a, &b).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&b).unwrap(), b"old");
        fs::remove_file(&b).unwrap();
        rename_noreplace(&a, &b).unwrap();
        assert_eq!(fs::read(&b).unwrap(), b"new");
        assert!(!a.exists());
    }

    #[test]
    fn damaged_flag_round_trips_and_is_omitted_when_false() {
        let s = store("damaged", 200);
        let mut e = entry("x", 1, ClosedBy::Discarded);
        e.original_damaged = true;
        let RecordOutcome::Written(id) = s.record(&e).unwrap() else {
            panic!()
        };
        assert!(s.read_meta(&id).unwrap().original_damaged);
        let RecordOutcome::Written(id2) = s.record(&entry("y", 2, ClosedBy::Saved)).unwrap() else {
            panic!()
        };
        let raw = fs::read_to_string(s.dir().join(format!("{id2}.entry"))).unwrap();
        assert!(!raw.contains("original_damaged"));
    }

    #[test]
    fn closed_by_rewrite_keeps_body() {
        let s = store("closedby", 200);
        let RecordOutcome::Written(id) = s
            .record(&entry("글\r\n", 10, ClosedBy::SaveFailed))
            .unwrap()
        else {
            panic!()
        };
        s.set_closed_by(&id, ClosedBy::Saved).unwrap();
        let (m, body) = s.read(&id).unwrap();
        assert_eq!(m.closed_by, ClosedBy::Saved);
        assert_eq!(body, "글\r\n".as_bytes());
        assert_eq!(
            fs::metadata(s.dir().join(format!("{id}.entry")))
                .unwrap()
                .mode()
                & 0o777,
            0o600
        );
        // 임시 파일이 남지 않는다.
        let left: Vec<_> = fs::read_dir(s.dir())
            .unwrap()
            .filter_map(|d| d.ok())
            .filter(|d| d.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(left.is_empty());
        assert_eq!(s.read_all().unwrap().len(), 1);
    }

    #[test]
    fn corrupt_files_ignored_not_deleted() {
        let s = store("corrupt", 1);
        s.record(&entry("a", 1, ClosedBy::Saved)).unwrap();
        let bad = s.dir().join("00000000T000000000Z-0000.entry");
        fs::write(&bad, b"not json").unwrap();
        s.record(&entry("b", 2, ClosedBy::Saved)).unwrap();
        assert!(bad.exists());
        assert_eq!(s.list().unwrap().len(), 1);
    }

    #[test]
    fn same_ms_entries_sort_in_creation_order() {
        // D34: 같은 밀리초에 생긴 기록도 생긴 순서대로 (뒷자리가 무작위면 순서가 뒤바뀔 수 있었다).
        for round in 0..50 {
            let s = store(&format!("same-ms-{round}"), 200);
            let mut ids = Vec::new();
            for i in 0..5 {
                let c = format!("item {i}");
                let RecordOutcome::Written(id) =
                    s.record(&entry(&c, 7_000, ClosedBy::Saved)).unwrap()
                else {
                    panic!()
                };
                ids.push(id);
            }
            let mut sorted = ids.clone();
            sorted.sort();
            assert_eq!(ids, sorted, "생긴 순서와 정렬 순서가 다름");
            let list = s.list().unwrap();
            assert_eq!(list[0].id, ids[4]);
            assert_eq!(s.latest_id().unwrap().as_deref(), Some(ids[4].as_str()));
            let _ = fs::remove_dir_all(s.dir());
        }
        // 뒷자리를 다 쓴 경우: 다음 밀리초로 넘어가 여전히 뒤에 온다.
        let last = format!("{}-ffff", crate::timeutil::compact(7_000));
        let next = new_id(7_000, Some(&last), 0);
        assert!(next > last, "{next} <= {last}");
    }

    #[test]
    fn damaged_entry_is_not_deduplicated_and_mark_saved_clears_it() {
        // L7: 원본이 손상된 상태의 기록은 바로 앞과 같은 내용이어도 남긴다 (메타가 남아야 함).
        let s = store("damaged-dedupe", 200);
        s.record(&entry("same", 1, ClosedBy::SaveFailed)).unwrap();
        let mut e = entry("same", 2, ClosedBy::SaveFailed);
        e.original_damaged = true;
        let RecordOutcome::Written(id) = s.record(&e).unwrap() else {
            panic!("손상 상태인데 중복으로 건너뜀")
        };
        assert!(s.read_meta(&id).unwrap().original_damaged);
        // D20 다시 시도 성공: 닫은 방식은 저장, 손상 표시는 내림.
        s.mark_saved(&id).unwrap();
        let (m, body) = s.read(&id).unwrap();
        assert_eq!(m.closed_by, ClosedBy::Saved);
        assert!(!m.original_damaged);
        assert_eq!(body, b"same");
    }

    #[test]
    fn rewrite_meta_does_not_follow_planted_tmp_link() {
        // L10: 임시 파일 자리에 링크가 있어도 따라가 쓰지 않는다.
        let s = store("meta-link", 200);
        let RecordOutcome::Written(id) = s.record(&entry("x", 1, ClosedBy::SaveFailed)).unwrap()
        else {
            panic!()
        };
        let victim = s.dir().parent().unwrap().join("victim");
        fs::write(&victim, b"keep").unwrap();
        std::os::unix::fs::symlink(&victim, s.dir().join(format!(".{id}.meta.tmp"))).unwrap();
        s.mark_saved(&id).unwrap();
        assert_eq!(fs::read(&victim).unwrap(), b"keep");
        assert_eq!(s.read_meta(&id).unwrap().closed_by, ClosedBy::Saved);
        let p = s.dir().join(format!("{id}.entry"));
        assert!(!fs::symlink_metadata(&p).unwrap().is_symlink());
        assert_eq!(fs::metadata(&p).unwrap().mode() & 0o777, 0o600);
    }

    #[test]
    fn fixes_loose_dir_permissions() {
        let s = store("loose", 200);
        fs::create_dir_all(s.dir()).unwrap();
        fs::set_permissions(s.dir(), fs::Permissions::from_mode(0o755)).unwrap();
        s.record(&entry("x", 1, ClosedBy::Saved)).unwrap();
        assert_eq!(fs::metadata(s.dir()).unwrap().mode() & 0o777, 0o700);
    }
}
