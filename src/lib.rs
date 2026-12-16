//! Let Me Prompt (`lmp`) — 터미널 에이전트용 외부 마크다운 편집기.
//!
//! 순수 로직(파일 입출력, 기록 저장소, 경로, 마크다운 분석, 편집 규칙)은 GTK와
//! 분리된 모듈에 두고 단위 테스트한다. GTK 계층은 [`ui`]에만 있다.

pub mod args;
pub mod config;
pub mod document;
pub mod editing;
pub mod history;
pub mod logging;
pub mod markdown;
pub mod paths;
pub mod preview;
pub mod session;
pub mod shortcut;
pub mod stdio;
pub mod storage;
pub mod theme;
pub mod timeutil;
pub mod ui;

use std::time::Instant;

/// 종료 코드 (INT-3).
pub mod exit_code {
    /// 정상 종료 (저장 종료, 버리고 종료 모두).
    pub const OK: i32 = 0;
    /// 시작할 때 파일을 읽지 못해 편집을 막은 상태에서 창을 닫음.
    pub const LOAD_FAILED: i32 = 1;
    /// 신호로 종료하는데 저장에 실패함 (내용은 기록에 남김).
    pub const SIGNAL_SAVE_FAILED: i32 = 2;
}

/// 프로그램 전체 진입점. 종료 코드를 돌려준다.
pub fn run() -> i32 {
    let started = Instant::now();
    // INT-8: 무엇보다 먼저 표준 출력·표준 에러를 터미널에서 떼어 낸다.
    let saved_stdout = stdio::detach_from_terminal(logging::log_path().as_deref());
    logging::init();
    logging::log(&format!("lmp {} 시작", env!("CARGO_PKG_VERSION")));

    let args = args::parse(std::env::args_os().skip(1));
    logging::log(&format!("인자: {args:?}"));

    if args.settings {
        // SET-1: 설정 창은 다음 단계에서 만든다. 지금은 아무것도 하지 않고 끝낸다.
        logging::log("--settings: 설정 창은 아직 없음");
        return exit_code::OK;
    }

    ui::run(args, saved_stdout, started)
}
