//! Let Me Prompt (`lmp`) — 터미널 에이전트용 외부 마크다운 편집기.
//!
//! 순수 로직(파일 입출력, 기록 저장소, 경로, 마크다운 분석, 편집 규칙)은 GTK와
//! 분리된 모듈에 두고 단위 테스트한다. GTK 계층은 [`ui`]에만 있다.

pub mod args;
pub mod cli;
pub mod config;
pub mod counts;
pub mod document;
pub mod draft;
pub mod editing;
pub mod fallback;
pub mod files;
pub mod find;
pub mod history;
pub mod history_index;
pub mod images;
pub mod ime;
pub mod install;
pub mod lang;
pub mod locale;
pub mod logging;
pub mod markdown;
pub mod mention;
pub mod paths;
pub mod platform;
pub mod preview;
pub mod session;
pub mod sha256;
pub mod shortcut;
pub mod single;
pub mod storage;
pub mod syntax;
pub mod table;
pub mod table_edit;
#[cfg(test)]
mod testutil;
pub mod theme;
pub mod timeutil;
pub mod ui;
pub mod update;
pub mod update_cli;

use std::time::Instant;

/// 종료 코드 (INT-3).
pub mod exit_code {
    /// 정상 종료 (저장 종료, 버리고 종료 모두).
    pub const OK: i32 = 0;
    /// 시작할 때 파일을 읽지 못해 편집을 막은 상태에서 창을 닫음.
    pub const LOAD_FAILED: i32 = 1;
    /// 신호로 종료하는데 저장에 실패함 (내용은 기록에 남김).
    pub const SIGNAL_SAVE_FAILED: i32 = 2;
    /// 저장하다 실패했고 원본으로 되돌리지도 못한 채 버리고 닫음 (D31). 원본이 손상됐을 수 있다.
    pub const ORIGINAL_DAMAGED: i32 = 2;
}

/// 프로그램 전체 진입점. 종료 코드를 돌려준다.
pub fn run() -> i32 {
    let started = Instant::now();
    // D24: 기본 렌더러는 GTK 소프트웨어 렌더러(cairo). 사용자가 `GSK_RENDERER`를 정했으면(빈 값 포함) 그대로 둔다.
    // GTK가 처음 초기화될 때 읽으므로 그 전에, 그리고 환경 변수를 동시에 읽을 수 있는 다른 스레드가 생기기 전에 정해야 한다.
    let renderer_default = std::env::var_os("GSK_RENDERER").is_none();
    if renderer_default {
        // SAFETY: Rust 2024에서 `set_var`가 unsafe인 이유는 다른 스레드가 동시에 환경을 읽거나 쓰면
        // (libc `getenv`·`setenv`) 경쟁이 생기기 때문이다. 여기는 `main`에서 바로 불린 `run`의 첫 부분이라
        // 이 프로세스에는 아직 메인 스레드 하나뿐이다: GTK·GLib 초기화, 로그, 포털 조회, 설정 읽기 모두 이 뒤에 있고
        // 그 전에 스레드를 만드는 코드가 없다. 편집 창과 설정 창(`--settings`) 모두 이 경로를 지난다.
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }
    // INT-8: 무엇보다 먼저 표준 출력·표준 에러를 터미널에서 떼어 낸다.
    let saved_stdout = platform::stdio::detach_from_terminal(logging::log_path().as_deref());
    logging::init();
    logging::log(&format!("lmp {} 시작", env!("CARGO_PKG_VERSION")));
    logging::log(&format!(
        "렌더러: {} ({})",
        std::env::var("GSK_RENDERER").unwrap_or_default(),
        if renderer_default {
            "기본값 D24"
        } else {
            "사용자 지정"
        }
    ));

    let args = args::parse(std::env::args_os().skip(1));
    logging::log(&format!("인자: {args:?}"));

    // CFG-1/2: 작은 파일 하나를 읽어 해석한다 (없으면 기본값). 시작 시간에 거의 영향 없음.
    let config_path = paths::config_file(&paths::real_env);
    let loaded = config::load(config_path.as_deref());
    logging::log(&format!(
        "설정: {:?} 경고 {:?} 오류 {:?} ({:.2}ms)",
        config_path,
        loaded.warnings,
        loaded.error,
        started.elapsed().as_secs_f64() * 1000.0
    ));

    if args.settings {
        // SET-1: 설정 창만 연다 (별도 프로세스, D12).
        drop(saved_stdout);
        return ui::settings::run(args, loaded, config_path);
    }

    ui::run(args, loaded, config_path, saved_stdout, started)
}
