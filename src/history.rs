//! 기록 저장소 (HIST-1, HIST-2, HIST-6, HIST-7, EXIT-7).
//!
//! 위치: `$XDG_DATA_HOME/lmp/history/` (폴더 0700, 파일 0600).
//!
//! **형식**: 항목 하나 = 파일 하나 `<id>.entry`.
//! 첫 줄은 메타데이터 JSON 한 줄([`EntryMeta`]), 줄바꿈 하나, 그 뒤는 원문 바이트 그대로
//! (저장했다면 파일에 쓴 바이트와 같다: BOM·CRLF 포함).
//! `id`는 `20261216T030405678Z-1a2b` 형태(UTC 시각 + 무작위 4자리 16진수)라서 파일 이름의
//! 사전순이 시간순이다. 쓰기는 같은 폴더의 임시 파일에 쓴 뒤 `rename`으로 바꿔치기한다.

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
    /// 이미지 폴더 (`$XDG_CACHE_HOME/lmp/images`). 메타데이터 `images`는 이 아래 경로만 담는다.
    image_dir: Option<PathBuf>,
}

impl HistoryStore {
    pub fn new(dir: PathBuf, limit: usize) -> Self {
        Self {
            dir,
            limit,
            image_dir: None,
        }
    }

    /// 이미지 폴더를 알려 준다 (HIST-2: 이 아래를 가리키는 이미지 링크만 메타데이터에 남긴다).
    pub fn with_image_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.image_dir = dir;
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
        if let Some(latest) = self.latest_id()?
            && let Ok((_, content)) = self.read(&latest)
            && content == e.content
        {
            return Ok(RecordOutcome::SkippedDuplicate);
        }

        let mut attempt = 0u32;
        let (id, tmp_path, mut file) = loop {
            let id = format!(
                "{}-{:04x}",
                crate::timeutil::compact(e.now_ms),
                random16(attempt)
            );
            let tmp = self.dir.join(format!(".{id}.tmp"));
            if !self.entry_path(&id).exists() {
                match OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .custom_flags(libc::O_CLOEXEC)
                    .open(&tmp)
                {
                    Ok(f) => break (id, tmp, f),
                    Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(err) => return Err(err),
                }
            }
            attempt += 1;
            if attempt > 64 {
                return Err(io::Error::other("기록 id를 만들지 못함"));
            }
        };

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
            images: self
                .image_dir
                .as_deref()
                .map(|d| crate::markdown::image_refs(e.text, d))
                .unwrap_or_default(),
            bytes: e.content.len(),
        };
        let write = (|| -> io::Result<()> {
            write_entry(&mut file, &meta, e.content)?;
            // 저장에 실패했거나 버린 내용은 기록이 유일한 사본이라 디스크까지 내린다.
            if e.closed_by != ClosedBy::Saved {
                file.sync_all()?;
            }
            drop(file);
            fs::rename(&tmp_path, self.entry_path(&id))
        })();
        if let Err(err) = write {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        let _ = self.prune();
        Ok(RecordOutcome::Written(id))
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

    /// 메타데이터만 바꿔 다시 쓴다 (본문 바이트는 그대로). 바뀐 것이 없으면 쓰지 않는다.
    fn rewrite_meta(&self, id: &str, change: impl FnOnce(&mut EntryMeta)) -> io::Result<()> {
        let (mut meta, content) = self.read(id)?;
        let before = meta.clone();
        change(&mut meta);
        if meta == before {
            return Ok(());
        }
        let tmp = self.dir.join(format!(".{id}.meta.tmp"));
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        write_entry(&mut f, &meta, &content)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, self.entry_path(id))
    }

    /// 항목 하나 지우기.
    pub fn remove(&self, id: &str) -> io::Result<()> {
        fs::remove_file(self.entry_path(id))
    }

    /// 보관 개수 정리 (HIST-7): 고정하지 않은 항목 중 최신 `limit`개만 남긴다.
    /// 머리줄을 읽지 못하는 파일은 지우지 않는다. 오래된(1시간 넘은) 임시 파일은 지운다.
    /// 돌려주는 값: 지운 항목 수.
    pub fn prune(&self) -> io::Result<usize> {
        let mut unpinned: Vec<String> = Vec::new();
        for id in self.entry_ids()? {
            if let Ok(m) = self.read_meta(&id)
                && !m.pinned
            {
                unpinned.push(id);
            }
        }
        let mut removed = 0;
        if unpinned.len() > self.limit {
            let excess = unpinned.len() - self.limit;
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
        }
    }

    #[test]
    fn writes_with_permissions_and_metadata() {
        let s = store("perm", 200).with_image_dir(Some(PathBuf::from("/x")));
        let out = s
            .record(&entry(
                "# 제목\n![a](/x/a.png) ![b](/y/b.png)\n",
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
            "# 제목\n![a](/x/a.png) ![b](/y/b.png)\n".as_bytes()
        );
        assert_eq!(meta.closed_by, ClosedBy::Discarded);
        assert_eq!(meta.file_name.as_deref(), Some("claude-prompt-1.md"));
        assert_eq!(meta.images, vec!["/x/a.png"]);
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
    fn fixes_loose_dir_permissions() {
        let s = store("loose", 200);
        fs::create_dir_all(s.dir()).unwrap();
        fs::set_permissions(s.dir(), fs::Permissions::from_mode(0o755)).unwrap();
        s.record(&entry("x", 1, ClosedBy::Saved)).unwrap();
        assert_eq!(fs::metadata(s.dir()).unwrap().mode() & 0o777, 0o700);
    }
}
