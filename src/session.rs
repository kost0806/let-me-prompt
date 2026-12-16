//! 편집 세션: 닫기 규칙과 종료 코드 결정 (INT-3, EXIT-1·4·6·7·10, HIST-1).
//!
//! GTK 계층은 "닫기 요청 + 지금 버퍼 문자열"만 넘기고, 무엇을 저장하고 무엇을 기록하고
//! 어떤 코드로 끝낼지는 모두 여기서 정한다.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::document::{self, Document, LoadError};
use crate::exit_code;
use crate::history::{ClosedBy, HistoryStore, NewEntry, RecordOutcome, Trigger};

/// 편집 대상.
#[derive(Debug)]
pub enum Target {
    File(Document),
    /// 인자 없이 실행: 저장 종료 시 내용을 표준 출력으로 (INT-10).
    Stdout(Option<File>),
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
}

impl Session {
    /// `file`이 `None`이면 표준 출력 모드.
    pub fn open(file: Option<&Path>, stdout: Option<File>, history: Option<HistoryStore>) -> Self {
        let target = match file {
            Some(p) => Document::load(p)
                .map(Target::File)
                .map_err(|e| (p.to_owned(), e)),
            None => Ok(Target::Stdout(stdout)),
        };
        Self {
            target,
            history,
            history_enabled: true,
            failed_record: None,
        }
    }

    /// 설정 "기록 남기기"를 끈다/켠다 (HIST-7).
    pub fn set_history_enabled(&mut self, on: bool) {
        self.history_enabled = on;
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
        });
        crate::logging::log(&format!("기록 {closed_by:?}/{trigger:?}: {r:?}"));
        r
    }

    fn write_target(&mut self, bytes: &[u8]) -> io::Result<()> {
        match &mut self.target {
            Ok(Target::File(d)) => d.save(bytes).map(|wrote| {
                crate::logging::log(if wrote {
                    "파일 저장함"
                } else {
                    "내용이 같아 쓰지 않음"
                });
            }),
            Ok(Target::Stdout(sink)) => match sink.take() {
                Some(mut f) => {
                    f.write_all(bytes)?;
                    f.flush()
                }
                None => Ok(()),
            },
            Err(_) => Ok(()),
        }
    }

    /// 닫기를 처리한다. `text`는 지금 버퍼 문자열(조합 중인 글자를 확정한 뒤).
    pub fn close(&mut self, req: CloseRequest, text: &str) -> CloseOutcome {
        if self.target.is_err() {
            // INT-3 ①: 파일은 건드리지 않는다. 편집을 막았으므로 기록할 내용도 없다.
            return CloseOutcome::Exit(exit_code::LOAD_FAILED);
        }
        let bytes = self.encode(text);
        let trigger = match req {
            CloseRequest::Signal => Trigger::Signal,
            CloseRequest::Panic => Trigger::Panic,
            _ => Trigger::User,
        };
        if req == CloseRequest::Discard {
            // EXIT-4: 원본은 그대로, 버린 내용은 기록에.
            let _ = self.record(&bytes, text, ClosedBy::Discarded, trigger);
            return CloseOutcome::Exit(exit_code::OK);
        }
        // HIST-1: 원본을 먼저 저장하고 기록은 그 뒤에.
        match self.write_target(&bytes) {
            Ok(()) => {
                match self.failed_record.take() {
                    // D20: 실패 때 남긴 항목과 같은 내용을 저장했다 → 그 항목을 "저장"으로 고친다.
                    Some((id, failed)) if failed == bytes => {
                        let r = self
                            .history
                            .as_ref()
                            .map(|h| h.set_closed_by(&id, ClosedBy::Saved));
                        crate::logging::log(&format!(
                            "다시 시도 성공: 기록 {id}를 저장으로 ({r:?})"
                        ));
                    }
                    _ => {
                        let _ = self.record(&bytes, text, ClosedBy::Saved, trigger);
                    }
                }
                CloseOutcome::Exit(exit_code::OK)
            }
            Err(e) => {
                crate::logging::log(&format!("저장 실패: {e}"));
                let r = self.record(&bytes, text, ClosedBy::SaveFailed, trigger);
                if let Ok(RecordOutcome::Written(id)) = &r {
                    self.failed_record = Some((id.clone(), bytes.clone()));
                }
                let recorded = r.is_ok();
                match req {
                    CloseRequest::Save => CloseOutcome::Stay {
                        message: save_failed_message(&document::save_error_reason(&e), recorded),
                    },
                    _ => CloseOutcome::Exit(exit_code::SIGNAL_SAVE_FAILED),
                }
            }
        }
    }
}

pub fn save_failed_message(reason: &str, recorded: bool) -> String {
    if recorded {
        format!("저장하지 못했어요 ({reason}). 내용은 기록에 남겨 두었어요.")
    } else {
        format!("저장하지 못했어요 ({reason}). 기록에도 남기지 못했어요.")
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
        assert_eq!(h[0].0.closed_by, ClosedBy::Saved);
        assert_eq!(h[0].1, "첫 글 + 더".as_bytes());
        assert_eq!(h[1].0.closed_by, ClosedBy::SaveFailed);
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

    #[test]
    fn no_history_dir_still_saves() {
        let env = Env::new("nohist");
        let p = env.dir.join("p.md");
        let mut s = Session::open(Some(&p), None, None);
        assert_eq!(s.close(CloseRequest::Save, "x"), CloseOutcome::Exit(0));
        assert_eq!(fs::read(&p).unwrap(), b"x");
    }
}
