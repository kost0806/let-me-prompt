//! 편집 세션: 닫기 규칙과 종료 코드 결정 (INT-3, EXIT-1·4·6·7·10, HIST-1).
//!
//! GTK 계층은 "닫기 요청 + 지금 버퍼 문자열"만 넘기고, 무엇을 저장하고 무엇을 기록하고
//! 어떤 코드로 끝낼지는 모두 여기서 정한다.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::document::{self, Document, FileState, LoadError, SaveError};
use crate::draft::DraftWriter;
use crate::exit_code;
use crate::history::{ClosedBy, HistoryStore, NewEntry, RecordOutcome, Trigger};

/// 편집 대상.
#[derive(Debug)]
pub enum Target {
    File(Document),
    /// 인자 없이 실행: 저장 종료 시 내용을 표준 출력으로 (INT-10).
    Stdout(StdoutSink),
}

/// 파이프 모드의 표준 출력 (INT-10). 쓰다가 실패하면 이미 내보낸 바이트를 기억해 두고,
/// [다시 시도]는 같은 내용이면 나머지부터 이어 쓴다 (내보낸 바이트는 되돌릴 수 없으므로).
pub struct StdoutSink {
    file: Option<Box<dyn Write>>,
    /// 지금까지 실제로 내보낸 바이트.
    sent: Vec<u8>,
}

impl std::fmt::Debug for StdoutSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StdoutSink")
            .field("open", &self.file.is_some())
            .field("sent", &self.sent.len())
            .finish()
    }
}

impl StdoutSink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let Some(f) = self.file.as_mut() else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "표준 출력을 열지 못함",
            ));
        };
        let Some(rest) = bytes.strip_prefix(self.sent.as_slice()) else {
            return Err(io::Error::other(
                "앞선 시도에서 내용 일부를 이미 내보내서, 바뀐 내용을 이어 쓸 수 없음",
            ));
        };
        let mut rest = rest;
        while !rest.is_empty() {
            match f.write(rest) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero)),
                Ok(n) => {
                    self.sent.extend_from_slice(&rest[..n]);
                    rest = &rest[n..];
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        f.flush()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseRequest {
    /// `Ctrl+Enter`, 창 닫기, ✕, [다시 시도].
    Save,
    /// `Shift+Esc`.
    Discard,
    /// SIGTERM/SIGINT/SIGHUP.
    Signal,
    /// 패닉 중 비상 저장.
    Panic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseOutcome {
    /// 이 코드로 프로세스를 끝낸다.
    Exit(i32),
    /// 저장 실패: 창을 닫지 않고 안내 줄 오류 상태로 (EXIT-10).
    Stay { message: String },
}

pub struct Session {
    target: Result<Target, (PathBuf, LoadError)>,
    history: Option<HistoryStore>,
    /// 설정 "기록 남기기" (HIST-7). 꺼져 있어도 저장 실패·신호·패닉 종료는 기록한다 (D11).
    history_enabled: bool,
    /// 저장에 실패해 남긴 기록 (id, 그때 바이트). [다시 시도]로 같은 내용을 저장하면 그 항목을
    /// "저장"으로 고친다 (D20).
    failed_record: Option<(String, Vec<u8>)>,
    /// 덮다가 실패했고 되돌리기에도 실패해 원본이 손상됐을 수 있다 (D31).
    original_damaged: bool,
    /// 비정상 종료 대비 복구 초안 (D30). 기록이 꺼져 있거나 기록 폴더가 없으면 없음.
    draft: Option<DraftWriter>,
    /// 종료가 정해졌다 (초안을 더 쓰지 않는다).
    closed: bool,
}

impl Session {
    /// `file`이 `None`이면 표준 출력 모드.
    pub fn open(file: Option<&Path>, stdout: Option<File>, history: Option<HistoryStore>) -> Self {
        let target = match file {
            Some(p) => Document::load(p)
                .map(Target::File)
                .map_err(|e| (p.to_owned(), e)),
            None => Ok(Target::Stdout(StdoutSink {
                file: stdout.map(|f| Box::new(f) as Box<dyn Write>),
                sent: Vec::new(),
            })),
        };
        let draft = history
            .as_ref()
            .filter(|_| target.is_ok())
            .map(|h| DraftWriter::new(h.dir()));
        Self {
            target,
            history,
            history_enabled: true,
            failed_record: None,
            original_damaged: false,
            draft,
            closed: false,
        }
    }

    /// 설정 "기록 남기기"를 끈다/켠다 (HIST-7). 꺼져 있으면 복구 초안도 쓰지 않는다 (D30).
    /// 열린 편집 창에서 다시 켜면(SET-7) 복구 초안을 다시 쓰기 시작한다 (다음 편집 뒤 2초 무입력부터).
    pub fn set_history_enabled(&mut self, on: bool) {
        self.history_enabled = on;
        if !on && let Some(mut d) = self.draft.take() {
            d.remove();
        }
        if on && self.draft.is_none() && !self.closed && self.target.is_ok() {
            self.draft = self.history.as_ref().map(|h| DraftWriter::new(h.dir()));
        }
    }

    /// 보관 개수를 바꾼다 (설정, 열린 편집 창 SET-7).
    pub fn set_history_limit(&mut self, limit: usize) {
        if let Some(h) = self.history.as_mut() {
            h.set_limit(limit);
        }
    }

    /// 기록 메타데이터에 남길 이미지 폴더를 더한다 (이미지 저장 위치를 바꿨을 때, SET-7).
    pub fn add_history_image_dir(&mut self, dir: Option<PathBuf>) {
        if let Some(h) = self.history.as_mut() {
            h.add_image_dir(dir);
        }
    }

    /// 덮다가 실패해 원본이 손상됐을 수 있는가 (D31).
    pub fn original_damaged(&self) -> bool {
        self.original_damaged
    }

    /// 복구 초안을 지금 버퍼 문자열로 갱신한다 (D30, 편집 뒤 2초 무입력에 부름).
    /// 마지막 초안과 내용이 같으면 쓰지 않는다.
    pub fn update_draft(&mut self, text: &str) {
        if self.closed || self.target.is_err() {
            return;
        }
        let bytes = self.encode(text);
        let path = self.file_path().map(Path::to_path_buf);
        if let Some(d) = self.draft.as_mut() {
            match d.update(&bytes, path.as_deref(), crate::timeutil::now_ms()) {
                Ok(true) => crate::logging::log(&format!("복구 초안 갱신 {}바이트", bytes.len())),
                Ok(false) => {}
                Err(e) => crate::logging::log(&format!("복구 초안을 쓰지 못함: {e}")),
            }
        }
    }

    pub fn history_enabled(&self) -> bool {
        self.history_enabled
    }

    /// 기록 저장소 (기록 패널 HIST-3이 쓴다). `HOME`을 못 정했으면 없음.
    pub fn history(&self) -> Option<&HistoryStore> {
        self.history.as_ref()
    }

    /// 버퍼에 넣을 처음 문자열. 읽기 실패면 빈 문자열.
    pub fn initial_text(&self) -> &str {
        match &self.target {
            Ok(Target::File(d)) => &d.text,
            _ => "",
        }
    }

    /// 시작할 때 파일을 읽지 못했으면 안내 줄에 보여줄 문장.
    pub fn load_error_message(&self) -> Option<String> {
        self.target.as_ref().err().map(|(_, e)| {
            format!(
                "파일을 열지 못했어요 ({}). 창을 닫아도 파일은 그대로 둡니다.",
                e.reason_ko()
            )
        })
    }

    pub fn is_editable(&self) -> bool {
        self.target.is_ok()
    }

    /// 상단 바에 보여줄 이름.
    pub fn display_name(&self) -> String {
        match &self.target {
            Ok(Target::File(d)) => d.file_name(),
            Ok(Target::Stdout(_)) => "표준 출력".into(),
            Err((p, _)) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.to_string_lossy().into_owned()),
        }
    }

    /// 편집 중인 파일 경로 (표준 출력 모드면 `None`). 편집 모드 판별(INT-11)에 쓴다.
    pub fn file_path(&self) -> Option<&Path> {
        match &self.target {
            Ok(Target::File(d)) => Some(&d.path),
            _ => None,
        }
    }

    fn encode(&self, text: &str) -> Vec<u8> {
        match &self.target {
            Ok(Target::File(d)) => d.encode(text),
            _ => text.as_bytes().to_vec(),
        }
    }

    fn record(
        &self,
        bytes: &[u8],
        text: &str,
        closed_by: ClosedBy,
        trigger: Trigger,
    ) -> io::Result<RecordOutcome> {
        let must_keep = closed_by == ClosedBy::SaveFailed || trigger != Trigger::User;
        if !self.history_enabled && !must_keep {
            crate::logging::log("기록 남기기 꺼짐: 기록하지 않음");
            return Ok(RecordOutcome::SkippedDisabled);
        }
        let Some(h) = &self.history else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "기록 폴더를 정하지 못함 (HOME 없음)",
            ));
        };
        let r = h.record(&NewEntry {
            content: bytes,
            text,
            file_path: self.file_path(),
            closed_by,
            trigger,
            now_ms: crate::timeutil::now_ms(),
            original_damaged: self.original_damaged,
        });
        crate::logging::log(&format!("기록 {closed_by:?}/{trigger:?}: {r:?}"));
        r
    }

    fn write_target(&mut self, bytes: &[u8]) -> Result<(), SaveError> {
        match &mut self.target {
            // D31: 원본이 손상된 채면 내용이 처음과 같아도 다시 쓴다 ("같으면 쓰지 않음"을 건너뜀).
            Ok(Target::File(d)) if self.original_damaged => {
                d.write(bytes)?;
                crate::logging::log("손상된 원본에 다시 씀");
                Ok(())
            }
            Ok(Target::File(d)) => d.save(bytes).map(|wrote| {
                crate::logging::log(if wrote {
                    "파일 저장함"
                } else {
                    "내용이 같아 쓰지 않음"
                });
            }),
            // INT-10: [다시 시도]는 실제로 다시 쓴다 (앞에서 내보낸 부분 다음부터).
            Ok(Target::Stdout(sink)) => sink.write(bytes).map_err(SaveError::from),
            Err(_) => Ok(()),
        }
    }

    /// 종료가 정해졌다: 복구 초안을 지운다 (D30: 정상 종료 경로 모두).
    fn exit(&mut self, code: i32) -> CloseOutcome {
        self.closed = true;
        if let Some(d) = self.draft.as_mut() {
            d.remove();
        }
        CloseOutcome::Exit(code)
    }

    /// 종료가 정해졌는데 글이 원본에도 기록에도 남지 않았을 수 있다 (D34: 원본 저장 실패 또는 버림 +
    /// 기록 실패). `kept`가 거짓이면 복구 초안을 지우지 않고 마지막 내용으로 한 번 더 갱신해 둔다:
    /// 다음 실행이 "비정상 종료"로 기록에 옮긴다. 갱신에 실패하면(디스크 가득 등) 그 전 초안(최대 2초 늦음)이 남는다.
    fn exit_keeping(&mut self, code: i32, kept: bool, bytes: &[u8]) -> CloseOutcome {
        if kept {
            return self.exit(code);
        }
        let path = self.file_path().map(Path::to_path_buf);
        self.closed = true;
        if let Some(d) = self.draft.as_mut() {
            let r = d.update(bytes, path.as_deref(), crate::timeutil::now_ms());
            crate::logging::log(&format!(
                "원본·기록 모두 남기지 못해 복구 초안을 남김 ({r:?})"
            ));
        }
        CloseOutcome::Exit(code)
    }

    /// 닫기를 처리한다. `text`는 지금 버퍼 문자열(조합 중인 글자를 확정한 뒤).
    pub fn close(&mut self, req: CloseRequest, text: &str) -> CloseOutcome {
        if self.target.is_err() {
            // INT-3 ①: 파일은 건드리지 않는다. 편집을 막았으므로 기록할 내용도 없다.
            return self.exit(exit_code::LOAD_FAILED);
        }
        let bytes = self.encode(text);
        let trigger = match req {
            CloseRequest::Signal => Trigger::Signal,
            CloseRequest::Panic => Trigger::Panic,
            _ => Trigger::User,
        };
        if req == CloseRequest::Discard {
            // D31: 덮다가 실패해 원본이 손상된 채라면 한 번 더 원본 바이트로 되돌려 본다.
            if self.original_damaged
                && let Ok(Target::File(d)) = &self.target
            {
                let r = d.restore_original();
                crate::logging::log(&format!("버리기 전 원본 되돌리기: {r:?}"));
                if r.is_ok() {
                    self.original_damaged = false;
                }
            }
            // EXIT-4: 원본은 그대로, 버린 내용은 기록에. 기록에 실패하면 복구 초안으로 (D34).
            let r = self.record(&bytes, text, ClosedBy::Discarded, trigger);
            // D31: 원본을 지키지 못했으면 0으로 끝내지 않는다.
            let code = if self.original_damaged {
                exit_code::ORIGINAL_DAMAGED
            } else {
                exit_code::OK
            };
            return self.exit_keeping(code, r.is_ok(), &bytes);
        }
        // HIST-1: 원본을 먼저 저장하고 기록은 그 뒤에.
        match self.write_target(&bytes) {
            Ok(()) => {
                self.original_damaged = false;
                match self.failed_record.take() {
                    // D20: 실패 때 남긴 항목과 같은 내용을 저장했다 → 그 항목을 "저장"으로 고친다
                    // (손상 표시도 내린다: 지금 원본은 제대로 저장됐다).
                    Some((id, failed)) if failed == bytes => {
                        let r = self.history.as_ref().map(|h| h.mark_saved(&id));
                        crate::logging::log(&format!(
                            "다시 시도 성공: 기록 {id}를 저장으로 ({r:?})"
                        ));
                    }
                    _ => {
                        let _ = self.record(&bytes, text, ClosedBy::Saved, trigger);
                    }
                }
                self.exit(exit_code::OK)
            }
            Err(SaveError { error: e, state }) => {
                crate::logging::log(&format!("저장 실패: {e} ({state:?})"));
                match state {
                    // 건드리기 전에 실패: 파일은 그 전 상태 그대로 (손상돼 있었으면 여전히).
                    FileState::Untouched => {}
                    FileState::RolledBack => self.original_damaged = false,
                    FileState::Damaged => self.original_damaged = true,
                }
                let r = self.record(&bytes, text, ClosedBy::SaveFailed, trigger);
                if let Ok(RecordOutcome::Written(id)) = &r {
                    self.failed_record = Some((id.clone(), bytes.clone()));
                }
                let recorded = r.is_ok();
                match req {
                    CloseRequest::Save => CloseOutcome::Stay {
                        message: save_failed_message(
                            &document::save_error_reason(&e),
                            recorded,
                            self.original_damaged,
                        ),
                    },
                    // D34: 기록도 못 남겼으면 복구 초안을 남긴다.
                    _ => self.exit_keeping(exit_code::SIGNAL_SAVE_FAILED, recorded, &bytes),
                }
            }
        }
    }
}

/// 원본이 손상됐을 수 있을 때 안내 줄 경고 (D31).
pub const DAMAGED_WARNING: &str =
    "원본 파일이 손상됐을 수 있어요. 다시 저장하거나 기록에서 내용을 되살리세요.";

pub fn save_failed_message(reason: &str, recorded: bool, damaged: bool) -> String {
    let damaged = if damaged {
        " 원본 파일이 손상됐을 수 있어요."
    } else {
        ""
    };
    if recorded {
        format!("저장하지 못했어요 ({reason}).{damaged} 내용은 기록에 남겨 두었어요.")
    } else {
        format!("저장하지 못했어요 ({reason}).{damaged} 기록에도 남기지 못했어요.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Env {
        dir: PathBuf,
    }

    impl Env {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("lmp-sess-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Env { dir }
        }
        fn store(&self) -> HistoryStore {
            HistoryStore::new(self.dir.join("history"), 200)
        }
        fn history(&self) -> Vec<(crate::history::EntryMeta, Vec<u8>)> {
            let s = self.store();
            s.list()
                .unwrap()
                .into_iter()
                .map(|m| s.read(&m.id).unwrap())
                .collect()
        }
    }

    #[test]
    fn save_writes_then_records() {
        let env = Env::new("save");
        let p = env.dir.join("p.md");
        fs::write(&p, b"a\r\n").unwrap();
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        assert_eq!(s.initial_text(), "a\r\n");
        assert_eq!(
            s.close(CloseRequest::Save, "a\r\nb\nc"),
            CloseOutcome::Exit(0)
        );
        assert_eq!(fs::read(&p).unwrap(), b"a\r\nb\r\nc");
        let h = env.history();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].0.closed_by, ClosedBy::Saved);
        assert_eq!(h[0].1, b"a\r\nb\r\nc");
    }

    #[test]
    fn discard_leaves_file_and_records() {
        let env = Env::new("discard");
        let p = env.dir.join("p.md");
        fs::write(&p, b"orig").unwrap();
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        assert_eq!(
            s.close(CloseRequest::Discard, "orig + typed"),
            CloseOutcome::Exit(0)
        );
        assert_eq!(fs::read(&p).unwrap(), b"orig");
        let h = env.history();
        assert_eq!(h[0].0.closed_by, ClosedBy::Discarded);
        assert_eq!(h[0].1, b"orig + typed");
    }

    #[test]
    fn load_failure_exits_1_without_touching() {
        let env = Env::new("loadfail");
        let p = env.dir.join("bin.md");
        fs::write(&p, b"\xff\xfe").unwrap();
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        assert!(!s.is_editable());
        assert!(s.load_error_message().unwrap().contains("UTF-8"));
        for req in [
            CloseRequest::Save,
            CloseRequest::Discard,
            CloseRequest::Signal,
        ] {
            assert_eq!(s.close(req, ""), CloseOutcome::Exit(exit_code::LOAD_FAILED));
        }
        assert_eq!(fs::read(&p).unwrap(), b"\xff\xfe");
        assert!(env.history().is_empty());
    }

    #[test]
    fn save_failure_stays_open_and_records() {
        let env = Env::new("savefail");
        // 없는 폴더 안의 파일: 읽기는 "없음 → 빈 문서"로 성공하고, 쓰기는 실패한다.
        let p = env.dir.join("gone").join("p.md");
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        match s.close(CloseRequest::Save, "소중한 글") {
            CloseOutcome::Stay { message } => {
                assert!(message.contains("폴더를 찾을 수 없음"), "{message}");
                assert!(message.contains("기록에 남겨"));
            }
            o => panic!("{o:?}"),
        }
        let h = env.history();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].0.closed_by, ClosedBy::SaveFailed);
        // 다시 시도 성공.
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        assert_eq!(
            s.close(CloseRequest::Save, "소중한 글"),
            CloseOutcome::Exit(0)
        );
        assert_eq!(fs::read(&p).unwrap(), "소중한 글".as_bytes());
        // 같은 내용이라 두 번째 기록은 생략되고, 실패 항목이 "저장"으로 고쳐진다 (D20).
        let h = env.history();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].0.closed_by, ClosedBy::Saved);
        assert_eq!(h[0].1, "소중한 글".as_bytes());
    }

    #[test]
    fn retry_with_changed_text_keeps_failed_entry() {
        // D20은 "그 항목"만 고친다: 실패 뒤 글을 더 쓰고 저장하면 실패 항목은 그대로, 새 항목은 저장.
        let env = Env::new("retry-changed");
        let p = env.dir.join("gone").join("p.md");
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        assert!(matches!(
            s.close(CloseRequest::Save, "첫 글"),
            CloseOutcome::Stay { .. }
        ));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        assert_eq!(
            s.close(CloseRequest::Save, "첫 글 + 더"),
            CloseOutcome::Exit(0)
        );
        let h = env.history();
        assert_eq!(h.len(), 2);
        // 순서가 아니라 닫은 방식으로 찾는다 (L3: 같은 밀리초에 생길 수 있음).
        let saved: Vec<_> = h
            .iter()
            .filter(|e| e.0.closed_by == ClosedBy::Saved)
            .collect();
        let failed: Vec<_> = h
            .iter()
            .filter(|e| e.0.closed_by == ClosedBy::SaveFailed)
            .collect();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].1, "첫 글 + 더".as_bytes());
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].1, "첫 글".as_bytes());
        // 같은 밀리초여도 생긴 순서대로 정렬된다 (D34): 최신(맨 앞)이 저장 항목.
        assert_eq!(h[0].0.closed_by, ClosedBy::Saved);
    }

    #[test]
    fn retry_success_with_history_disabled_still_fixes_entry() {
        // 기록을 꺼도 실패는 남는다 (D11). 다시 시도에 성공하면 그 항목도 "저장"으로 (D20).
        let env = Env::new("retry-off");
        let p = env.dir.join("gone").join("p.md");
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        s.set_history_enabled(false);
        assert!(matches!(
            s.close(CloseRequest::Save, "x"),
            CloseOutcome::Stay { .. }
        ));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        assert_eq!(s.close(CloseRequest::Save, "x"), CloseOutcome::Exit(0));
        let h = env.history();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].0.closed_by, ClosedBy::Saved);
    }

    #[test]
    fn signal_save_failure_exits_2() {
        let env = Env::new("sigfail");
        let p = env.dir.join("gone").join("p.md");
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        assert_eq!(
            s.close(CloseRequest::Signal, "x"),
            CloseOutcome::Exit(exit_code::SIGNAL_SAVE_FAILED)
        );
        let h = env.history();
        assert_eq!(h[0].0.trigger, Trigger::Signal);
        assert_eq!(h[0].0.closed_by, ClosedBy::SaveFailed);
    }

    #[test]
    fn signal_save_success_exits_0() {
        let env = Env::new("sigok");
        let p = env.dir.join("p.md");
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        assert_eq!(s.close(CloseRequest::Signal, "x"), CloseOutcome::Exit(0));
        assert_eq!(fs::read(&p).unwrap(), b"x");
    }

    #[test]
    fn stdout_mode_writes_to_sink() {
        let env = Env::new("stdout");
        let out = env.dir.join("out");
        let f = File::create(&out).unwrap();
        let mut s = Session::open(None, Some(f), Some(env.store()));
        assert_eq!(s.display_name(), "표준 출력");
        assert_eq!(
            s.close(CloseRequest::Save, "piped\n"),
            CloseOutcome::Exit(0)
        );
        assert_eq!(fs::read(&out).unwrap(), b"piped\n");
    }

    #[test]
    fn stdout_mode_discard_prints_nothing() {
        let env = Env::new("stdout-discard");
        let out = env.dir.join("out");
        let f = File::create(&out).unwrap();
        let mut s = Session::open(None, Some(f), Some(env.store()));
        assert_eq!(s.close(CloseRequest::Discard, "x"), CloseOutcome::Exit(0));
        assert_eq!(fs::read(&out).unwrap(), b"");
    }

    #[test]
    fn history_disabled_keeps_only_failures_and_signals() {
        let env = Env::new("histoff");
        let p = env.dir.join("p.md");
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        s.set_history_enabled(false);
        assert_eq!(s.close(CloseRequest::Save, "a"), CloseOutcome::Exit(0));
        assert_eq!(s.close(CloseRequest::Discard, "b"), CloseOutcome::Exit(0));
        assert!(env.history().is_empty());
        // 신호 종료는 기록한다 (D11).
        assert_eq!(s.close(CloseRequest::Signal, "c"), CloseOutcome::Exit(0));
        assert_eq!(env.history().len(), 1);
        // 저장 실패도 기록한다.
        let q = env.dir.join("gone").join("q.md");
        let mut s = Session::open(Some(&q), None, Some(env.store()));
        s.set_history_enabled(false);
        assert!(matches!(
            s.close(CloseRequest::Save, "d"),
            CloseOutcome::Stay { .. }
        ));
        let h = env.history();
        assert_eq!(h.len(), 2);
        assert!(h.iter().any(|e| e.0.closed_by == ClosedBy::SaveFailed));
    }

    /// 처음 `fail_after` 바이트까지만 받고 한 번 실패하는 출력 (파이프가 잠깐 막힌 경우 흉내).
    struct Flaky {
        out: std::rc::Rc<std::cell::RefCell<Vec<u8>>>,
        fail_after: Option<usize>,
    }

    impl Write for Flaky {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if let Some(n) = self.fail_after {
                let room = n.saturating_sub(self.out.borrow().len());
                if room == 0 {
                    self.fail_after = None;
                    return Err(io::Error::from(io::ErrorKind::BrokenPipe));
                }
                let k = room.min(buf.len());
                self.out.borrow_mut().extend_from_slice(&buf[..k]);
                return Ok(k);
            }
            self.out.borrow_mut().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn flaky_session(
        env: &Env,
        fail_after: usize,
    ) -> (Session, std::rc::Rc<std::cell::RefCell<Vec<u8>>>) {
        let out = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut s = Session::open(None, None, Some(env.store()));
        s.target = Ok(Target::Stdout(StdoutSink {
            file: Some(Box::new(Flaky {
                out: out.clone(),
                fail_after: Some(fail_after),
            })),
            sent: Vec::new(),
        }));
        (s, out)
    }

    #[test]
    fn stdout_retry_really_writes_rest() {
        // 리뷰 1: 표준 출력 쓰기 실패 뒤 [다시 시도]가 쓰지 않고 성공으로 보고하던 문제.
        let env = Env::new("stdout-retry");
        let (mut s, out) = flaky_session(&env, 3);
        assert!(matches!(
            s.close(CloseRequest::Save, "piped text\n"),
            CloseOutcome::Stay { .. }
        ));
        assert_eq!(*out.borrow(), b"pip");
        assert_eq!(
            s.close(CloseRequest::Save, "piped text\n"),
            CloseOutcome::Exit(0)
        );
        // 앞에서 내보낸 부분은 다시 쓰지 않는다: 정확히 한 번.
        assert_eq!(*out.borrow(), b"piped text\n");
    }

    #[test]
    fn stdout_retry_with_changed_prefix_fails() {
        let env = Env::new("stdout-changed");
        let (mut s, out) = flaky_session(&env, 3);
        assert!(matches!(
            s.close(CloseRequest::Save, "abcdef"),
            CloseOutcome::Stay { .. }
        ));
        // 이미 "abc"를 내보냈는데 내용이 바뀌었다: 이어 쓸 수 없으니 성공이라 하지 않는다.
        assert!(matches!(
            s.close(CloseRequest::Save, "xyz"),
            CloseOutcome::Stay { .. }
        ));
        // 뒤에 덧붙이기만 했으면 이어 쓴다.
        assert_eq!(
            s.close(CloseRequest::Save, "abcdef + more"),
            CloseOutcome::Exit(0)
        );
        assert_eq!(*out.borrow(), b"abcdef + more");
    }

    #[test]
    fn damaged_original_discard_exits_2_unless_restored() {
        // D31: 되돌리기에 실패한 상태에서 버리고 닫으면 원본을 한 번 더 되돌려 보고, 못 하면 코드 2.
        let env = Env::new("damaged");
        let dir = env.dir.join("sub");
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("p.md");
        fs::write(&p, b"original").unwrap();
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        s.original_damaged = true;
        fs::remove_dir_all(&dir).unwrap(); // 되돌릴 수 없게
        assert_eq!(
            s.close(CloseRequest::Discard, "typed"),
            CloseOutcome::Exit(exit_code::ORIGINAL_DAMAGED)
        );
        let h = env.history();
        assert_eq!(h[0].0.closed_by, ClosedBy::Discarded);
        assert!(h[0].0.original_damaged);
        // 되돌릴 수 있으면 원본 바이트로 되돌리고 0.
        fs::create_dir_all(&dir).unwrap();
        fs::write(&p, b"orig").unwrap(); // 일부만 덮인 상태
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        fs::write(&p, b"half-written junk").unwrap();
        s.original_damaged = true;
        assert_eq!(
            s.close(CloseRequest::Discard, "typed 2"),
            CloseOutcome::Exit(0)
        );
        assert_eq!(fs::read(&p).unwrap(), b"orig");
    }

    #[test]
    fn damaged_original_is_rewritten_even_if_text_is_unchanged() {
        let env = Env::new("damaged-same");
        let p = env.dir.join("p.md");
        fs::write(&p, b"orig").unwrap();
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        fs::write(&p, b"or").unwrap(); // 일부만 덮인 상태
        s.original_damaged = true;
        assert_eq!(s.close(CloseRequest::Save, "orig"), CloseOutcome::Exit(0));
        assert_eq!(fs::read(&p).unwrap(), b"orig");
    }

    #[test]
    fn draft_written_and_removed_on_exit() {
        // D30: 초안은 기록 폴더 안 drafts/에, 정상 종료하면 지운다. 기록을 끄면 쓰지 않는다.
        // D34: 지우는 것은 글이 원본이나 기록에 남았을 때다 (아래 경우는 모두 남음). 둘 다 실패하면
        // draft_kept_when_save_and_history_both_fail.
        let env = Env::new("draft");
        let p = env.dir.join("p.md");
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        s.update_draft("작성 중");
        let drafts = env.dir.join("history").join(crate::draft::DIR);
        assert_eq!(fs::read_dir(&drafts).unwrap().count(), 1);
        assert_eq!(
            s.close(CloseRequest::Save, "작성 중"),
            CloseOutcome::Exit(0)
        );
        assert_eq!(fs::read_dir(&drafts).unwrap().count(), 0);
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        s.set_history_enabled(false);
        s.update_draft("꺼짐");
        assert_eq!(fs::read_dir(&drafts).unwrap().count(), 0);
        // 신호(원본 저장 성공)·버리기(기록 성공)도 지운다.
        for req in [CloseRequest::Signal, CloseRequest::Discard] {
            let mut s = Session::open(Some(&p), None, Some(env.store()));
            s.update_draft(&format!("{req:?}"));
            assert_eq!(fs::read_dir(&drafts).unwrap().count(), 1);
            assert!(matches!(s.close(req, "x"), CloseOutcome::Exit(_)));
            assert_eq!(fs::read_dir(&drafts).unwrap().count(), 0, "{req:?}");
            // 닫은 뒤에는 다시 쓰지 않는다.
            s.update_draft("late");
            assert_eq!(fs::read_dir(&drafts).unwrap().count(), 0);
        }
    }

    #[test]
    fn history_settings_change_while_open() {
        // SET-7: 열린 편집 창에서 기록 남기기를 끄면 초안을 지우고, 다시 켜면 다음 갱신부터 다시 쓴다. 보관 개수도 바뀐다.
        let env = Env::new("toggle");
        let p = env.dir.join("p.md");
        let drafts = env.dir.join("history").join(crate::draft::DIR);
        let count = || fs::read_dir(&drafts).map(|d| d.count()).unwrap_or(0);
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        s.update_draft("a");
        assert_eq!(count(), 1);
        s.set_history_enabled(false);
        assert_eq!(count(), 0);
        s.update_draft("b");
        assert_eq!(count(), 0);
        s.set_history_enabled(true);
        s.update_draft("c");
        assert_eq!(count(), 1);
        s.set_history_limit(10);
        assert_eq!(s.history().map(HistoryStore::limit), Some(10));
        assert_eq!(s.close(CloseRequest::Save, "c"), CloseOutcome::Exit(0));
        assert_eq!(count(), 0);
        // 닫은 뒤에는 다시 켜도 초안을 쓰지 않는다.
        s.set_history_enabled(true);
        s.update_draft("late");
        assert_eq!(count(), 0);
    }

    /// 기록 쓰기가 실패하는 저장소로 바꾼다 (초안 폴더는 그대로): 기록 폴더 자리의 상위가 일반 파일.
    fn break_history(env: &Env, s: &mut Session) {
        let blocker = env.dir.join("not-a-dir");
        fs::write(&blocker, b"").unwrap();
        s.history = Some(HistoryStore::new(blocker.join("history"), 200));
    }

    fn draft_files(env: &Env) -> Vec<PathBuf> {
        let d = env.dir.join("history").join(crate::draft::DIR);
        fs::read_dir(&d)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "draft"))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn draft_body(p: &Path) -> Vec<u8> {
        let all = fs::read(p).unwrap();
        let nl = all.iter().position(|&b| b == b'\n').unwrap();
        all[nl + 1..].to_vec()
    }

    #[test]
    fn draft_kept_when_save_and_history_both_fail() {
        // D34 (최종 리뷰 H1): 신호·패닉 종료에서 원본 저장도 기록도 실패하면 초안을 지우지 않고
        // 마지막 내용으로 갱신해 둔다. 다음 실행이 "비정상 종료"로 옮긴다.
        for req in [CloseRequest::Signal, CloseRequest::Panic] {
            let env = Env::new(&format!("draft-keep-{req:?}"));
            let p = env.dir.join("gone").join("p.md");
            let mut s = Session::open(Some(&p), None, Some(env.store()));
            s.update_draft("2초 전 내용");
            assert_eq!(draft_files(&env).len(), 1);
            break_history(&env, &mut s);
            assert_eq!(
                s.close(req, "2초 전 내용 + 마지막 글자"),
                CloseOutcome::Exit(exit_code::SIGNAL_SAVE_FAILED)
            );
            let d = draft_files(&env);
            assert_eq!(d.len(), 1, "{req:?}: 초안이 지워짐");
            assert_eq!(draft_body(&d[0]), "2초 전 내용 + 마지막 글자".as_bytes());
            // 닫은 뒤에는 더 쓰지 않는다.
            s.update_draft("late");
            assert_eq!(draft_body(&d[0]), "2초 전 내용 + 마지막 글자".as_bytes());
            // 다음 실행의 복구 대상이다 (주인 = 이 프로세스라 아직은 살아 있음: 파일 존재만 확인).
        }
    }

    #[test]
    fn draft_kept_when_discard_after_failure_cannot_record() {
        // D34: 저장 실패 뒤 Shift+Esc로 버리는데 기록도 실패하는 경우도 같은 규칙.
        let env = Env::new("draft-keep-discard");
        let p = env.dir.join("gone").join("p.md");
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        s.update_draft("글");
        break_history(&env, &mut s);
        match s.close(CloseRequest::Save, "글 더") {
            CloseOutcome::Stay { message } => assert!(message.contains("기록에도 남기지 못했어요")),
            o => panic!("{o:?}"),
        }
        assert_eq!(
            s.close(CloseRequest::Discard, "글 더 많이"),
            CloseOutcome::Exit(0)
        );
        let d = draft_files(&env);
        assert_eq!(d.len(), 1);
        assert_eq!(draft_body(&d[0]), "글 더 많이".as_bytes());
    }

    #[test]
    fn draft_removed_when_only_history_fails_but_save_succeeds() {
        // 원본에 저장했으면 기록이 실패해도 초안은 지운다 (글은 원본에 있다).
        let env = Env::new("draft-save-ok");
        let p = env.dir.join("p.md");
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        s.update_draft("x");
        break_history(&env, &mut s);
        assert_eq!(s.close(CloseRequest::Signal, "xy"), CloseOutcome::Exit(0));
        assert_eq!(fs::read(&p).unwrap(), b"xy");
        assert!(draft_files(&env).is_empty());
    }

    #[test]
    fn damaged_save_then_discard_exits_2_with_warning_and_meta() {
        // D31 경로 전체: 덮다가 실패 + 되돌리기도 실패(가짜 쓰기 실패) → 창 유지·손상 안내 → Shift+Esc는
        // 원본을 한 번 더 되돌려 보다 실패 → 코드 2, 기록 메타에 손상 표시. 같은 내용이어도 기록한다 (L7).
        let env = Env::new("damaged-path");
        let p = env.dir.join("p.md");
        fs::write(&p, b"original prompt\n").unwrap();
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        crate::document::FAIL_WRITES.with(|c| c.set(true));
        let out = s.close(CloseRequest::Save, "original prompt\nnew line");
        let CloseOutcome::Stay { message } = out else {
            crate::document::FAIL_WRITES.with(|c| c.set(false));
            panic!("{out:?}")
        };
        assert!(
            message.contains("원본 파일이 손상됐을 수 있어요"),
            "{message}"
        );
        assert!(message.contains("기록에 남겨"), "{message}");
        assert!(s.original_damaged());
        // 같은 내용으로 다시 실패해도 손상 상태라 기록이 하나 더 생긴다 (중복으로 건너뛰지 않음).
        assert!(matches!(
            s.close(CloseRequest::Save, "original prompt\nnew line"),
            CloseOutcome::Stay { .. }
        ));
        let out = s.close(CloseRequest::Discard, "original prompt\nnew line");
        crate::document::FAIL_WRITES.with(|c| c.set(false));
        assert_eq!(out, CloseOutcome::Exit(exit_code::ORIGINAL_DAMAGED));
        let h = env.history();
        assert_eq!(
            h.len(),
            3,
            "{:?}",
            h.iter().map(|e| e.0.closed_by).collect::<Vec<_>>()
        );
        assert!(h.iter().all(|e| e.0.original_damaged));
        assert_eq!(h[0].0.closed_by, ClosedBy::Discarded);
        assert_eq!(h[0].1, b"original prompt\nnew line");
    }

    #[test]
    fn damaged_then_retry_success_clears_meta() {
        // L7 + D20: 손상 상태에서 남긴 실패 항목은 [다시 시도] 성공 때 "저장"이 되고 손상 표시도 내린다.
        let env = Env::new("damaged-retry");
        let p = env.dir.join("p.md");
        fs::write(&p, b"orig").unwrap();
        let mut s = Session::open(Some(&p), None, Some(env.store()));
        crate::document::FAIL_WRITES.with(|c| c.set(true));
        let out = s.close(CloseRequest::Save, "orig + new");
        crate::document::FAIL_WRITES.with(|c| c.set(false));
        assert!(matches!(out, CloseOutcome::Stay { .. }), "{out:?}");
        assert!(env.history()[0].0.original_damaged);
        assert_eq!(
            s.close(CloseRequest::Save, "orig + new"),
            CloseOutcome::Exit(0)
        );
        assert_eq!(fs::read(&p).unwrap(), b"orig + new");
        let h = env.history();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].0.closed_by, ClosedBy::Saved);
        assert!(!h[0].0.original_damaged);
    }

    #[test]
    fn no_history_dir_still_saves() {
        let env = Env::new("nohist");
        let p = env.dir.join("p.md");
        let mut s = Session::open(Some(&p), None, None);
        assert_eq!(s.close(CloseRequest::Save, "x"), CloseOutcome::Exit(0));
        assert_eq!(fs::read(&p).unwrap(), b"x");
    }
}
