//! 비정상 종료 대비 복구 초안 (D30). GTK 없음.
//!
//! GTK의 C 수준 abort, 디스플레이 끊김, SIGKILL·OOM은 가로챌 수 없다. 그래서 편집 중에 미리 남겨 둔다:
//! 편집 뒤 2초 동안 입력이 없으면 기록 폴더 안 `drafts/`(0700)에 창마다 초안 파일 하나(0600)를
//! 임시 파일 + 이름 바꾸기로 갱신한다. 정상 종료(저장·버리기·신호·패닉 비상 저장)는 초안을 지운다.
//! 다음 실행이 주인 프로세스가 없는 초안을 찾으면 기록 항목(닫은 방식 "비정상 종료")으로 옮긴다.
//!
//! **형식**: `drafts/<pid>-<시작 시각>.draft`. 첫 줄은 메타데이터 JSON 한 줄([`DraftMeta`]), 그 뒤는
//! 저장할 바이트 그대로 (기록 항목과 같은 모양). 주인 확인은 pid만으로는 안 된다 (pid 재사용):
//! `/proc/<pid>/stat`의 프로세스 시작 시각(부팅 뒤 클록 틱)과 부팅 id까지 같아야 살아 있는 주인이다.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::history::{ClosedBy, HistoryStore, NewEntry, RecordOutcome, Trigger};

/// 기록 폴더 안 초안 폴더 이름.
pub const DIR: &str = "drafts";
const EXT: &str = "draft";
const FORMAT_VERSION: u32 = 1;

/// 초안 주인 프로세스.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub pid: u32,
    /// `/proc/<pid>/stat` 22번째 값 (부팅 뒤 클록 틱). 못 읽으면 없음.
    pub start_ticks: Option<u64>,
    /// `/proc/sys/kernel/random/boot_id`. 다시 부팅했으면 주인은 없다.
    pub boot_id: Option<String>,
}

/// `/proc/<pid>/stat`: (상태 글자, 시작 시각).
fn proc_stat(pid: u32) -> Option<(char, u64)> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(&stat)
}

/// `/proc/<pid>/stat` 한 줄에서 상태와 시작 시각. 실행 파일 이름(괄호 안)에 공백·괄호가 있어도 되게 마지막 `)` 뒤를 본다.
fn parse_stat(stat: &str) -> Option<(char, u64)> {
    let after = stat.get(stat.rfind(')')? + 2..)?;
    let mut f = after.split_whitespace();
    let state = f.next()?.chars().next()?;
    // 상태(3번째 값) 다음부터 세어 22번째 값 = 상태 뒤 19번째.
    let start = f.nth(18)?.parse().ok()?;
    Some((state, start))
}

fn boot_id() -> Option<String> {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

impl Owner {
    /// 이 프로세스.
    pub fn current() -> Owner {
        let pid = std::process::id();
        Owner {
            pid,
            start_ticks: proc_stat(pid).map(|(_, t)| t),
            boot_id: boot_id(),
        }
    }

    /// 아직 살아 있는가. 좀비(이미 끝났고 부모가 거두지 않음)는 죽은 것으로 본다.
    pub fn alive(&self) -> bool {
        if let (Some(b), Some(now)) = (&self.boot_id, boot_id())
            && *b != now
        {
            return false;
        }
        match proc_stat(self.pid) {
            Some((state, start)) => {
                !matches!(state, 'Z' | 'X') && self.start_ticks.is_none_or(|t| t == start)
            }
            None if Path::new("/proc/self/stat").exists() => false,
            // /proc가 없다: pid만으로 확인한다 (있으면 살아 있다고 보고 건드리지 않음).
            None => {
                // SAFETY: 신호 0은 보내지 않고 존재만 확인한다.
                let r = unsafe { libc::kill(self.pid as libc::pid_t, 0) };
                r == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
            }
        }
    }

    fn file_name(&self) -> String {
        format!("{}-{}.{EXT}", self.pid, self.start_ticks.unwrap_or(0))
    }
}

/// 초안 파일 첫 줄.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftMeta {
    pub format: u32,
    pub owner: Owner,
    /// 편집 중인 원본 파일 (파이프 모드면 없음).
    pub file_path: Option<String>,
    /// 마지막으로 갱신한 시각 (유닉스 밀리초). 기록으로 옮길 때 닫은 시각으로 쓴다.
    pub updated_ms: i64,
    pub bytes: usize,
}

fn private_dir(dir: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let m = fs::metadata(dir)?;
    if m.permissions().mode() & 0o777 != 0o700 {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// 창 하나의 초안.
#[derive(Debug)]
pub struct DraftWriter {
    dir: PathBuf,
    path: PathBuf,
    owner: Owner,
    /// 마지막으로 쓴 바이트. 같으면 다시 쓰지 않는다.
    last: Option<Vec<u8>>,
}

impl DraftWriter {
    /// `history_dir` = 기록 폴더. 아직 아무것도 만들지 않는다 (첫 갱신 때 만듦).
    pub fn new(history_dir: &Path) -> Self {
        let owner = Owner::current();
        let dir = history_dir.join(DIR);
        let path = dir.join(owner.file_name());
        Self {
            dir,
            path,
            owner,
            last: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 초안을 갱신한다. 돌려주는 값: 실제로 썼는가 (마지막 초안과 같으면 쓰지 않음).
    /// 내용이 비었으면(공백뿐) 초안을 지운다 (기록에도 남지 않을 내용).
    pub fn update(
        &mut self,
        bytes: &[u8],
        file_path: Option<&Path>,
        now_ms: i64,
    ) -> io::Result<bool> {
        if self.last.as_deref() == Some(bytes) && (bytes_blank(bytes) || self.path.exists()) {
            return Ok(false);
        }
        if bytes_blank(bytes) {
            self.remove();
            self.last = Some(bytes.to_vec());
            return Ok(true);
        }
        private_dir(&self.dir)?;
        let meta = DraftMeta {
            format: FORMAT_VERSION,
            owner: self.owner.clone(),
            file_path: file_path.map(|p| p.to_string_lossy().into_owned()),
            updated_ms: now_ms,
            bytes: bytes.len(),
        };
        let mut buf = serde_json::to_vec(&meta).map_err(io::Error::other)?;
        buf.push(b'\n');
        buf.extend_from_slice(bytes);
        let name = self.owner.file_name();
        let tmp = self.dir.join(format!(".{name}.tmp"));
        let r = (|| -> io::Result<()> {
            let mut f = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
                .open(&tmp)?;
            f.write_all(&buf)?;
            drop(f);
            // fsync는 하지 않는다: 대비하는 것은 프로세스가 죽는 경우라 커널 캐시에 있으면 충분하고,
            // 편집 중 2초마다 디스크를 기다리지 않게.
            fs::rename(&tmp, &self.path)
        })();
        if r.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        r?;
        self.last = Some(bytes.to_vec());
        Ok(true)
    }

    /// 초안을 지운다 (정상 종료).
    pub fn remove(&mut self) {
        match fs::remove_file(&self.path) {
            Ok(()) => crate::logging::log("복구 초안 지움"),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => crate::logging::log(&format!("복구 초안을 지우지 못함: {e}")),
        }
        self.last = None;
    }
}

fn bytes_blank(bytes: &[u8]) -> bool {
    let body = bytes.strip_prefix(crate::document::BOM).unwrap_or(bytes);
    String::from_utf8_lossy(body).trim().is_empty()
}

fn parse(all: &[u8]) -> io::Result<(DraftMeta, &[u8])> {
    let nl = all
        .iter()
        .position(|&b| b == b'\n')
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "머리줄 없음"))?;
    let meta: DraftMeta = serde_json::from_slice(&all[..nl])
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok((meta, &all[nl + 1..]))
}

/// 초안 폴더의 초안 내용을 모두 읽는다 (읽기만, 아무것도 바꾸지 않음). 다른 창이 옮기려고 차지해 둔
/// 초안(`.<이름>.claim-<pid>`)도 넣는다. 돌려주는 값: (원본 파일 경로, 본문 글). 이미지 정리가 초안이 참조하는
/// 이미지를 지우지 않게 쓴다 (D33). 읽지 못하거나 형식이 틀린 파일은 건너뛴다.
pub fn read_all(history_dir: &Path) -> Vec<(Option<PathBuf>, String)> {
    let Ok(rd) = fs::read_dir(history_dir.join(DIR)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for d in rd.filter_map(|d| d.ok()) {
        let name = d.file_name().to_string_lossy().into_owned();
        let draft = name.ends_with(&format!(".{EXT}"));
        let claimed = name.starts_with('.') && name.contains(&format!(".{EXT}.claim-"));
        if !(draft || claimed) || !d.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let Ok(all) = fs::read(d.path()) else {
            continue;
        };
        if let Ok((meta, content)) = parse(&all) {
            out.push((
                meta.file_path.map(PathBuf::from),
                String::from_utf8_lossy(content).into_owned(),
            ));
        }
    }
    out
}

/// 시작할 때: 주인 프로세스가 없는 초안을 기록 항목으로 옮기고 지운다 (D30).
/// 기록 설정이 꺼져 있어도 옮긴다 (글을 잃지 않게, D11과 같은 취지).
/// 돌려주는 값: 기록에 새로 남긴 항목 수.
pub fn recover(store: &HistoryStore) -> usize {
    let dir = store.dir().join(DIR);
    let rd = match fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(_) => return 0,
    };
    let me = std::process::id();
    let mut recovered = 0;
    for d in rd.filter_map(|d| d.ok()) {
        let name = d.file_name().to_string_lossy().into_owned();
        let path = d.path();
        if name.starts_with('.') {
            cleanup_leftover(&dir, &name, &path);
            continue;
        }
        if !name.ends_with(&format!(".{EXT}")) {
            continue;
        }
        let Ok(all) = fs::read(&path) else { continue };
        let meta = match parse(&all) {
            Ok((m, _)) => m,
            Err(e) => {
                crate::logging::log(&format!("복구 초안 {name}을 읽지 못함 (그대로 둠): {e}"));
                continue;
            }
        };
        if meta.owner.pid == me || meta.owner.alive() {
            continue;
        }
        // 다른 창이 같은 초안을 동시에 옮기지 않게 먼저 이름을 바꿔 차지한다.
        let claim = dir.join(format!(".{name}.claim-{me}"));
        if fs::rename(&path, &claim).is_err() {
            continue;
        }
        match recover_one(store, &claim) {
            Ok(out) => {
                crate::logging::log(&format!("복구 초안 {name} → 기록: {out:?}"));
                if matches!(out, RecordOutcome::Written(_)) {
                    recovered += 1;
                }
                let _ = fs::remove_file(&claim);
            }
            Err(e) => {
                crate::logging::log(&format!("복구 초안 {name}을 기록으로 옮기지 못함: {e}"));
                let _ = fs::rename(&claim, &path);
            }
        }
    }
    recovered
}

fn recover_one(store: &HistoryStore, claim: &Path) -> io::Result<RecordOutcome> {
    let all = fs::read(claim)?;
    let (meta, content) = parse(&all)?;
    let text = String::from_utf8_lossy(content);
    store.record(&NewEntry {
        content,
        text: &text,
        file_path: meta.file_path.as_deref().map(Path::new),
        closed_by: ClosedBy::Crashed,
        trigger: Trigger::Recovered,
        now_ms: meta.updated_ms,
        original_damaged: false,
    })
}

/// 남은 임시 파일(1시간 넘음)은 지우고, 옮기다 죽은 프로세스가 차지해 둔 초안은 원래 이름으로 돌린다.
fn cleanup_leftover(dir: &Path, name: &str, path: &Path) {
    if name.ends_with(".tmp") {
        let old = fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() > 3600);
        if old {
            let _ = fs::remove_file(path);
        }
        return;
    }
    let Some((orig, pid)) = name[1..].rsplit_once(".claim-") else {
        return;
    };
    let Ok(pid) = pid.parse::<u32>() else { return };
    if pid != std::process::id() && proc_stat(pid).is_none_or(|(s, _)| matches!(s, 'Z' | 'X')) {
        let _ = fs::rename(path, dir.join(orig));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lmp-draft-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d.join("lmp").join("history")
    }

    #[test]
    fn stat_parsing() {
        let line =
            "1234 (my (odd) prog) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 99887 20 21";
        assert_eq!(parse_stat(line), Some(('S', 99887)));
        assert_eq!(parse_stat("garbage"), None);
        let me = Owner::current();
        assert!(me.start_ticks.is_some());
        assert!(me.alive());
    }

    #[test]
    fn dead_and_reused_pids_are_not_alive() {
        let mut o = Owner::current();
        // 같은 pid라도 시작 시각이 다르면 (pid 재사용) 주인이 아니다.
        o.start_ticks = o.start_ticks.map(|t| t + 1);
        assert!(!o.alive());
        // 다른 부팅.
        let mut o = Owner::current();
        o.boot_id = Some("other-boot".into());
        assert!(!o.alive());
        // 끝나서 거둔 프로세스.
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        let start = proc_stat(pid).map(|(_, t)| t);
        child.wait().unwrap();
        let o = Owner {
            pid,
            start_ticks: start,
            boot_id: boot_id(),
        };
        assert!(!o.alive());
    }

    #[test]
    fn write_skip_same_and_remove() {
        let h = tmp("write");
        let mut w = DraftWriter::new(&h);
        assert!(w.update(b"hello", Some(Path::new("/tmp/p.md")), 5).unwrap());
        assert!(!w.update(b"hello", None, 6).unwrap());
        assert_eq!(fs::metadata(h.join(DIR)).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(w.path()).unwrap().mode() & 0o777, 0o600);
        let all = fs::read(w.path()).unwrap();
        let (m, body) = parse(&all).unwrap();
        assert_eq!(body, b"hello");
        assert_eq!(m.owner.pid, std::process::id());
        assert_eq!(m.file_path.as_deref(), Some("/tmp/p.md"));
        assert!(w.update(b"hello!", None, 7).unwrap());
        // 지운 뒤(모두 지우기 등) 같은 내용이면 다시 만든다.
        fs::remove_file(w.path()).unwrap();
        assert!(w.update(b"hello!", None, 8).unwrap());
        // 빈 내용이면 초안을 지운다.
        assert!(w.update(b"  \n", None, 9).unwrap());
        assert!(!w.path().exists());
        w.update(b"x", None, 10).unwrap();
        w.remove();
        assert!(!w.path().exists());
        // 임시 파일이 남지 않는다.
        assert_eq!(fs::read_dir(h.join(DIR)).unwrap().count(), 0);
    }

    /// 주인이 없는 초안 하나를 손으로 만든다.
    fn plant(h: &Path, owner: Owner, body: &[u8], ms: i64) -> PathBuf {
        let dir = h.join(DIR);
        private_dir(&dir).unwrap();
        let meta = DraftMeta {
            format: 1,
            owner: owner.clone(),
            file_path: Some("/tmp/claude-prompt-9.md".into()),
            updated_ms: ms,
            bytes: body.len(),
        };
        let mut buf = serde_json::to_vec(&meta).unwrap();
        buf.push(b'\n');
        buf.extend_from_slice(body);
        let p = dir.join(owner.file_name());
        fs::write(&p, buf).unwrap();
        p
    }

    #[test]
    fn recover_moves_dead_drafts_only() {
        let h = tmp("recover");
        let store = HistoryStore::new(h.clone(), 200);
        let mut dead = Owner::current();
        dead.pid = 999_999_999; // 없는 pid
        let dead_path = plant(&h, dead, "살아남은 글\r\n".as_bytes(), 1_000);
        // 살아 있는 주인(이 프로세스의 부모가 아니라 이 프로세스 자신은 건너뜀 → 다른 살아 있는 프로세스로).
        let mut child = std::process::Command::new("sleep")
            .arg("5")
            .spawn()
            .unwrap();
        let live = Owner {
            pid: child.id(),
            start_ticks: proc_stat(child.id()).map(|(_, t)| t),
            boot_id: boot_id(),
        };
        let live_path = plant(&h, live, b"other window", 2_000);
        assert_eq!(recover(&store), 1);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(!dead_path.exists());
        assert!(live_path.exists(), "살아 있는 창의 초안을 가져감");
        let list = store.list().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].closed_by, ClosedBy::Crashed);
        assert_eq!(list[0].trigger, Trigger::Recovered);
        assert_eq!(list[0].closed_at_ms, 1_000);
        assert_eq!(list[0].file_name.as_deref(), Some("claude-prompt-9.md"));
        assert_eq!(
            store.read(&list[0].id).unwrap().1,
            "살아남은 글\r\n".as_bytes()
        );
        // 이제 그 창도 끝났다 → 다음 실행이 옮긴다.
        assert_eq!(recover(&store), 1);
        assert!(!live_path.exists());
        assert_eq!(store.list().unwrap().len(), 2);
        // 남은 것이 없다.
        assert_eq!(recover(&store), 0);
        assert_eq!(fs::read_dir(h.join(DIR)).unwrap().count(), 0);
    }

    #[test]
    fn leftover_claim_of_dead_recoverer_is_restored() {
        let h = tmp("claim");
        let store = HistoryStore::new(h.clone(), 200);
        let mut dead = Owner::current();
        dead.pid = 999_999_998;
        let p = plant(&h, dead, b"claimed then died", 3_000);
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let claim = h.join(DIR).join(format!(".{name}.claim-999999997"));
        fs::rename(&p, &claim).unwrap();
        // 첫 실행이 차지 파일을 원래 이름으로 돌리고, (같은 readdir 안에서 못 봤으면) 다음 실행이 옮긴다.
        let n = recover(&store) + recover(&store);
        assert_eq!(n, 1);
        assert_eq!(store.list().unwrap().len(), 1);
    }

    #[test]
    fn read_all_reads_without_touching() {
        let h = tmp("readall");
        assert!(read_all(&h).is_empty());
        let mut dead = Owner::current();
        dead.pid = 999_999_998;
        let p = plant(&h, dead, "초안 글".as_bytes(), 1_000);
        // 다른 창이 차지해 둔 초안도 읽는다. 임시 파일·깨진 파일은 건너뛴다.
        fs::write(
            h.join(DIR).join(".1-2.draft.claim-3"),
            fs::read(&p).unwrap(),
        )
        .unwrap();
        fs::write(h.join(DIR).join(".1-2.draft.tmp"), b"x").unwrap();
        fs::write(h.join(DIR).join("bad.draft"), b"no header").unwrap();
        let got = read_all(&h);
        assert_eq!(got.len(), 2);
        for (fp, text) in &got {
            assert_eq!(fp.as_deref(), Some(Path::new("/tmp/claude-prompt-9.md")));
            assert_eq!(text, "초안 글");
        }
        assert!(p.exists());
        assert_eq!(fs::read_dir(h.join(DIR)).unwrap().count(), 4);
    }

    /// 초안 폴더가 0700보다 넓으면 0700으로 좁힌다.
    #[test]
    fn loose_dir_is_tightened() {
        let d = tmp("loose").join(DIR);
        fs::create_dir_all(&d).unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        private_dir(&d).unwrap();
        assert_eq!(fs::metadata(&d).unwrap().mode() & 0o777, 0o700);
    }
}
