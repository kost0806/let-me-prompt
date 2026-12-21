//! GTK 계층 (얇게 유지). 결정은 [`crate::session`]이 하고, 여기서는 위젯을 만들고
//! 이벤트를 세션 호출로 바꾼다.
//!
//! - `gtk::Application`은 `NON_UNIQUE`이고 **application id를 주지 않는다.**
//!   id가 있으면 GTK가 Wayland `app_id`를 그 id로 정해 WIN-8의 고정 `app_id` `lmp`를
//!   못 지킨다. id가 없으면 GTK가 `g_get_prgname()`(= `lmp`)을 `app_id`/`WM_CLASS`로 쓴다.
//!   D-Bus 이름도 잡지 않으므로 두 번째 실행이 첫 실행에 넘기고 끝나는 일이 없다 (INT-2).
//! - GTK에는 명령줄 인자를 넘기지 않는다 (`run_with_args(&["lmp"])`).

mod appearance;
mod behavior;
mod blocks;
mod checks;
mod find;
mod hintbar;
mod history_panel;
mod icons;
mod image_decode;
mod image_input;
mod image_thumbs;
mod keys;
mod launch;
mod path_complete;
mod placement;
mod platform;
mod preview;
pub mod settings;
mod table_tools;
mod textview;
#[cfg(windows)]
mod win32;
#[cfg(target_os = "linux")]
mod x11;

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use crate::args::Args;
use crate::config::{self, Config};
use crate::history::HistoryStore;
use crate::paths;
use crate::session::{CloseOutcome, CloseRequest, Session};
use crate::shortcut::Action;
use crate::storage;
use crate::theme::{self, ThemeChoice};

use self::behavior::EditState;
use self::hintbar::HintBar;
use self::history_panel::{HistoryPanel, Reuse};
use self::icons::Icon;

/// 조합 중 저장 종료할 때 입력기의 확정을 기다리는 최대 시간 (EXIT-9).
/// 닫을 때 진행 중인 이미지 저장을 기다리는 최대 시간 (D33).
const IMAGE_SAVE_WAIT: Duration = Duration::from_secs(2);
/// 저장하고 닫으려는데 이미지 저장이 2초 안에 끝나지 않았을 때 (D33). 창은 닫지 않는다.
const IMAGE_SAVING_NOTICE: &str = "이미지·파일을 넣는 중이에요. 잠시 뒤 다시 닫아 주세요.";
/// 편집 뒤 이만큼 입력이 없으면 복구 초안을 갱신한다 (D30).
const DRAFT_IDLE: Duration = Duration::from_secs(2);
/// CFG-4 경고 문장. 이 경고가 뜨는 상황에서는 한글이 네모(□)로 보일 수 있으므로 읽을 수 있는 영어를 앞에 둔다.
/// 뒤의 한글은 시안 문장 그대로.
fn font_warning(script: crate::locale::Script) -> String {
    format!(
        "No {} font found. Set [appearance] font in config.toml · {} 글꼴을 찾지 못했어요. 설정 파일에서 글꼴을 지정하세요.",
        script.english_name(),
        script.name()
    )
}
/// 시스템 테마(포털) 응답을 기다려 창 표시를 미루는 최대 시간.
const THEME_WAIT: Duration = Duration::from_millis(50);
/// 설정 파일 변경 신호를 받고 이만큼 더 신호가 없으면 다시 읽는다 (SET-7: 한 번 저장에 신호가 여럿 온다).
const CONFIG_RELOAD_DELAY: Duration = Duration::from_millis(100);
/// 이미지 저장 안내(IMG-6)를 보이는 시간.
const IMAGE_NOTICE_TIME: Duration = Duration::from_secs(4);
/// 기록 패널이 열린 동안 이미지를 넣으려 할 때 (Ctrl+V 그림, 이미지 버튼).
const PANEL_IMAGE_NOTICE: &str = "기록 패널에서는 이미지를 넣을 수 없어요. 패널을 닫고 넣으세요.";
/// 기록 패널이 열린 동안 파일을 넣으려 할 때 (파일 넣기 버튼·단축키, [경로만 넣기]).
const PANEL_FILE_NOTICE: &str = "기록 패널에서는 파일을 넣을 수 없어요. 패널을 닫고 넣으세요.";
/// 기록 패널이 열린 동안 표 버튼을 눌렀을 때 (TBL-6).
const PANEL_TABLE_NOTICE: &str = "기록 패널에서는 표를 넣을 수 없어요. 패널을 닫고 넣으세요.";
/// 파일이 너무 커서 넣지 않았다는 안내(FILE-4)를 보이는 시간. [경로만 넣기]를 누를 수 있게 조금 길게.
const TOO_BIG_NOTICE_TIME: Duration = Duration::from_secs(8);

pub fn run(
    args: Args,
    loaded: config::Loaded,
    config_path: Option<PathBuf>,
    saved_stdout: Option<File>,
    started: Instant,
) -> i32 {
    glib::set_prgname(Some("lmp"));
    glib::set_application_name("Let Me Prompt");
    let notice = loaded.notice();
    let cfg = loaded.config;
    theme::set_fonts(theme::Fonts::new(
        cfg.font.as_deref(),
        cfg.mono_font.as_deref(),
        cfg.font_size,
    ));
    crate::logging::log(&format!("글꼴: {:?}", theme::fonts()));
    crate::syntax::set_enabled(cfg.syntax_highlight); // SYN-3

    // HIST-2: 이미지 폴더 아래를 가리키는 이미지 링크만 메타데이터에 남긴다 (IMG-9: 프로젝트 폴더도).
    let image_target = image_input::save_target(cfg.image_location);
    let history = paths::history_dir(&paths::real_env).map(|d| {
        HistoryStore::new(d, cfg.history_limit)
            .with_image_dir(image_target.cache.clone())
            .with_image_dir(image_target.project_dir())
    });
    // 표준 출력 사본은 파이프 모드(INT-10)에서만 쓴다. 아니면 바로 닫는다.
    let stdout = if args.file.is_none() {
        saved_stdout
    } else {
        None
    };
    let session = Rc::new(RefCell::new(Session::open(
        args.file.as_deref(),
        stdout,
        history,
    )));
    session
        .borrow_mut()
        .set_history_enabled(cfg.history_enabled);
    if let Some(m) = session.borrow().load_error_message() {
        crate::logging::log(&m);
    }

    // 시스템 테마 조회를 GTK 초기화와 겹치려고 가장 먼저 보낸다 (응답은 메인 루프에서 받음).
    // 명령줄 `--theme`이 설정 파일보다 우선한다.
    let theme = args.theme.unwrap_or(cfg.theme);
    let portal = if theme == ThemeChoice::System {
        appearance::PortalWatch::start()
    } else {
        None
    };

    let app = gtk::Application::builder()
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let exit = Rc::new(Cell::new(crate::exit_code::OK));
    {
        let exit = exit.clone();
        app.connect_activate(move |app| {
            // activate는 한 번만 온다 (NON_UNIQUE, id 없음).
            let ed = Editor::build(
                app,
                session.clone(),
                exit.clone(),
                Startup {
                    theme,
                    theme_override: args.theme,
                    portal: portal.clone(),
                    started,
                    config_path: config_path.clone(),
                },
                cfg.clone(),
                notice.clone(),
            );
            let w = Rc::downgrade(&ed);
            ed.appearance.when_settled(THEME_WAIT, move || {
                if let Some(ed) = w.upgrade() {
                    ed.window.present(); // WIN-4
                    ed.view.grab_focus();
                }
            });
        });
    }
    app.run_with_args(&["lmp"]);
    exit.get()
}

struct Editor {
    app: gtk::Application,
    window: gtk::ApplicationWindow,
    view: gtk::TextView,
    hint: HintBar,
    session: Rc<RefCell<Session>>,
    exit: Rc<Cell<i32>>,
    state: Rc<EditState>,
    /// 닫기 처리 중 (조합 확정·이미지 저장 대기). 중복 요청을 무시한다 (신호는 기억, 버리고 닫기는 바로).
    busy: Cell<bool>,
    /// 종료가 정해졌다. 이제 창을 정말 닫는다.
    finished: Cell<bool>,
    appearance: Rc<appearance::Appearance>,
    preview: Option<Rc<preview::Preview>>,
    /// 이미지·파일 붙여넣기·끌어다 놓기·파일 선택 (IMG-1·3·4, FILE-1~5).
    image_input: Rc<image_input::ImageInput>,
    /// 너무 커서 넣지 않은 파일 (FILE-4). 안내 줄 [경로만 넣기]가 쓴다.
    too_big: RefCell<Vec<std::path::PathBuf>>,
    /// 성능 측정 (로그를 켰을 때만): 마지막 키 입력 시각. 다음 프레임을 그린 뒤 지연을 로그에 남긴다 (NFR-3).
    key_at: Cell<Option<Instant>>,
    /// 지금 설정. 설정 파일이 바뀌면 다시 읽어 바꾼다 (SET-7, [`Editor::reload_config`]).
    config: RefCell<Config>,
    /// 설정 파일 (없으면 `HOME`을 못 정함: 지켜보지 않는다).
    config_path: Option<PathBuf>,
    /// 명령줄 `--theme`. 있으면 설정 파일의 테마보다 우선한다 (바뀌어도 따르지 않음).
    theme_override: Option<ThemeChoice>,
    /// 설정 파일 감시 (SET-7). 살려 두어야 신호가 온다.
    config_watch: RefCell<Vec<gio::FileMonitor>>,
    /// 설정 파일 변경 신호를 짧게 몰아서 한 번 읽는다.
    reload_timer: RefCell<Option<glib::SourceId>>,
    /// 시작할 때 시스템 테마를 따르지 않았다가 설정에서 "시스템"으로 바꾸면 그때 띄우는 포털 감시 (살려 둔다).
    portal: RefCell<Option<Rc<appearance::PortalWatch>>>,
    /// 경로 자동 완성 목록을 띄울 자리 (설정에서 나중에 켜면 그때 붙인다, EDIT-10).
    edit_area: gtk::Overlay,
    /// 문서 종류 (경로 자동 완성은 마크다운 문서에서만).
    mode: crate::markdown::FileMode,
    /// 창을 연 크기. 닫을 때 바뀌었으면 기억한다 (WIN-9).
    opened_size: (i32, i32),
    /// 편집 영역 / 기록 패널을 바꿔 끼우는 자리 (HIST-3).
    stack: gtk::Stack,
    history_btn: gtk::Button,
    /// 파일 넣기 버튼 (툴팁에 단축키가 들어 있다).
    file_btn: gtk::Button,
    /// 찾기·바꾸기 상자 (EDIT-9, D55): 편집 영역 오른쪽 위에 뜬다.
    find: Rc<find::FindBar>,
    find_btn: gtk::Button,
    /// `@` 파일 경로 자동 완성 (EDIT-10). 마크다운 문서가 아니면(git 커밋 메시지 모드 INT-11 등) 없음.
    /// 설정에서 끈 채 시작했으면 처음 켤 때 만든다. 켠 뒤 끄면 남겨 두고 멈춘다 (SET-7).
    path: RefCell<Option<Rc<path_complete::PathComplete>>>,
    /// 표 넣기 창·표 안 키·표 도구 막대 (TBL-6~8).
    table: Rc<table_tools::TableTools>,
    /// 기록 패널. 처음 열 때 만든다 (HIST-8: 시작 시간에 영향 없게 위젯도 미리 만들지 않음).
    panel: RefCell<Option<Rc<HistoryPanel>>>,
    panel_open: Cell<bool>,
    /// `Alt+↑`/`Alt+↓` 바로 불러오기 상태 (HIST-9).
    nav: RefCell<Option<HistNav>>,
    /// 문서의 줄바꿈 글자 수 (`\n`, `\r`). 안내 줄 글자 수(WIN-7, D60)에 쓴다.
    /// 문서 전체를 다시 훑지 않게 `insert-text`·`delete-range`에서 바뀐 부분만 더하고 뺀다.
    breaks: Cell<Breaks>,
    /// 선택한 글자 수 (선택이 없으면 `None`).
    sel_chars: Cell<Option<usize>>,
    /// 선택 글자 수 다시 세기가 예약됨 (선택 변화를 짧게 몰아서 센다).
    sel_pending: Cell<bool>,
    /// 글자 수 칸 다시 고르기가 예약됨.
    refit_pending: Cell<bool>,
    /// 마지막으로 본 창 표면 너비 (`layout`이 와도 너비가 같으면 다시 고르지 않는다).
    refit_width: Cell<i32>,
    /// 복구 초안 갱신 대기 (D30: 편집 뒤 2초 무입력).
    draft_timer: RefCell<Option<glib::SourceId>>,
    /// 조합 확정을 기다리는 사이에 온 신호 (INT-3 ②: 버리지 않고 기다림이 끝나면 처리).
    signal_pending: Cell<bool>,
    /// 시작할 때 비정상 종료된 글을 복구했다는 안내 (기록 패널을 열면 내린다).
    recovered_notice: RefCell<Option<String>>,
    /// 설정 파일 경고 (CFG-1). 첫 프레임 뒤 안내 줄에 걸고, 설정을 다시 읽으면 바꾸거나 내린다 (SET-7).
    config_notice: RefCell<Option<String>>,
    /// `config_notice`를 안내 줄에 걸었다 (첫 프레임 뒤 확인이 끝남).
    config_notice_shown: Cell<bool>,
}

/// 문서의 줄바꿈 글자 수.
#[derive(Debug, Clone, Copy, Default)]
struct Breaks {
    lf: usize,
    cr: usize,
}

impl Breaks {
    fn of(text: &str) -> Self {
        let lf = text.bytes().filter(|&b| b == b'\n').count();
        Self {
            lf,
            cr: crate::counts::break_chars(text) - lf,
        }
    }
}

/// `Alt+↑`/`Alt+↓` 바로 불러오기 (HIST-9, 셸 기록처럼).
struct HistNav {
    /// 기록 id, 최신 먼저 (고정 여부와 상관없이 시간순).
    ids: Vec<String>,
    /// 지금 보이는 기록 번호. `None` = 처음 문서.
    pos: Option<usize>,
    /// 불러오기 전 문서 (`Alt+↓`로 끝까지 오면 되돌린다).
    original: String,
    /// 마지막으로 넣은 문자열. 사용자가 그 뒤에 고쳤으면 새로 시작한다.
    last_set: String,
}

thread_local! {
    /// 프로세스에 하나뿐인 편집 창. 모든 콜백은 약한 참조만 가지므로 여기서 살려 둔다.
    /// 패닉 때 비상 저장(NFR-8)도 이것을 쓴다.
    static EDITOR: RefCell<Option<Rc<Editor>>> = const { RefCell::new(None) };
}

/// 시작할 때 정한 것들 ([`Editor::build`]).
struct Startup {
    /// 처음 테마 (명령줄 `--theme`이 있으면 그것, 없으면 설정 파일).
    theme: ThemeChoice,
    /// 명령줄 `--theme`.
    theme_override: Option<ThemeChoice>,
    portal: Option<Rc<appearance::PortalWatch>>,
    started: Instant,
    config_path: Option<PathBuf>,
}

impl Editor {
    fn build(
        app: &gtk::Application,
        session: Rc<RefCell<Session>>,
        exit: Rc<Cell<i32>>,
        start: Startup,
        cfg: Config,
        notice: Option<String>,
    ) -> Rc<Self> {
        let started = start.started;
        let display = gdk::Display::default().expect("디스플레이 없음");
        let appearance = appearance::Appearance::install(&display);
        appearance.start(start.theme, start.portal);

        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Let Me Prompt")
            .build();
        window.add_css_class("lmp");
        // WIN-8: .desktop 파일(lmp.desktop)이 설치되어 있으면 그 아이콘을 쓴다.
        window.set_icon_name(Some("lmp"));
        platform::attach(app, &window);
        // WIN-3/9: 기본 크기 = 기억한 마지막 크기(설정에서 켰을 때) 또는 설정의 기본 창 크기.
        let wanted = if cfg.remember_size {
            remembered_size_file()
                .as_deref()
                .and_then(storage::read_window_size)
                .unwrap_or((cfg.width, cfg.height))
        } else {
            (cfg.width, cfg.height)
        };
        // WIN-1/2: X11이면 포인터가 있는 모니터 작업 영역 가운데, 크기는 작업 영역에 맞춘다.
        // §6.2, D7: Wayland에서는 위치·부모 창을 지정하지 않는다 (placement::prepare가 크기만 맞춤).
        let size = placement::prepare(window.upcast_ref(), wanted);
        window.set_default_size(size.0, size.1);
        crate::logging::log(&format!(
            "창 크기 {}x{} (요청 {}x{})",
            size.0, size.1, wanted.0, wanted.1
        ));

        let sc = &cfg.shortcuts;
        let (topbar, buttons) = build_topbar(
            &session.borrow().display_name(),
            &history_tip(false, &sc.open_history.label()),
            &file_tip(&cfg),
        );
        window.set_titlebar(Some(&topbar));

        let buffer = gtk::TextBuffer::new(None);
        let lmp_view = textview::LmpTextView::with_buffer(&buffer);
        let view: gtk::TextView = lmp_view.clone().upcast();
        view.add_css_class("lmp-editor");
        view.set_wrap_mode(gtk::WrapMode::WordChar); // EDIT-5
        view.set_left_margin(20);
        view.set_right_margin(20);
        view.set_top_margin(12);
        view.set_bottom_margin(12);
        set_line_spacing(&view);
        view.set_accepts_tab(true);
        view.set_monospace(false);

        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&view)
            .build();
        scroll.add_css_class("lmp-scroll");
        // EDIT-9: 찾기 상자는 편집 영역 위에 겹쳐 뜬다 (오른쪽 위, 위 가장자리에 붙음). 상자는 프리뷰를 붙인 뒤 만든다.
        let edit_area = gtk::Overlay::new();
        edit_area.set_child(Some(&scroll));

        let hint = HintBar::new();
        hint.set_shortcuts(&sc.save_close.label(), &sc.discard_close.label());
        // HIST-3: 기록 패널은 편집 영역 자리에 뜬다. 패널은 처음 열 때 만들어 이 자리에 넣는다 (HIST-8).
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::None);
        stack.set_vexpand(true);
        stack.add_named(&edit_area, Some("edit"));
        stack.set_visible_child_name("edit");
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&stack);
        root.append(&hint.root);
        window.set_child(Some(&root));

        let state = EditState::new(cfg.list_continuation, cfg.indent.unit());

        // 처음 내용: 실행 취소로 지워지지 않게 되돌릴 수 없는 동작으로 넣는다.
        state.suppress.set(true);
        buffer.begin_irreversible_action();
        buffer.set_text(session.borrow().initial_text());
        buffer.end_irreversible_action();
        state.suppress.set(false);
        buffer.place_cursor(&buffer.end_iter()); // 시나리오 4: 커서는 문서 끝

        behavior::watch_commits(&view, &state);
        // 라이브 프리뷰는 behavior보다 먼저 붙인다 (insert-text 처리 순서, preview.rs 참고).
        let mode = crate::markdown::file_mode(session.borrow().file_path());
        // `LMP_PREVIEW=off`: 라이브 프리뷰 없이 (성능 비교용 디버그 스위치, tests/perf.sh).
        let doc_dir = session
            .borrow()
            .file_path()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .filter(|d| !d.as_os_str().is_empty());
        let preview = (std::env::var_os("LMP_PREVIEW").is_none_or(|v| v != "off")).then(|| {
            // 창이 뜨기 전 편집 영역 너비 짐작: 창 기본 크기에서 창 테두리를 뺀다. 합성 관리자가 없으면 GTK 기본 테마의
            // `window.solid-csd`가 안쪽 여백 4px + 테두리 1px를 양쪽에 둔다 (합성이면 그림자는 창 크기 밖). 짐작이 맞으면 창이 뜰 때
            // 표 격자를 다시 만들지 않는다 (docs/DEV.md 9절 "표 격자").
            let width_hint = size.0 - if display.is_composited() { 0 } else { 10 };
            preview::Preview::attach(
                &lmp_view,
                &state,
                mode,
                appearance.palette(),
                doc_dir,
                width_hint,
                cfg.fold_code_lines as usize, // MD-14
            )
        });
        behavior::attach(&view, &state);
        // FILE-2: 넣는 글의 줄 끝은 문서 규칙(D19)을 따른다. CRLF 전용 문서면 CRLF.
        let crlf = crate::document::detect_line_ending(session.borrow().initial_text())
            == crate::document::LineEnding::Crlf;
        let file_opts = image_input::FileOptions {
            mode: cfg.file_insert,
            limits: crate::files::Limits {
                max_bytes: cfg.file_max_bytes,
                max_lines: cfg.file_max_lines,
            },
            crlf,
        };
        let image_input = image_input::ImageInput::attach(
            &view,
            image_input::save_target(cfg.image_location),
            &state,
            file_opts,
        );
        let find = find::FindBar::new(&view, &state, preview.clone());
        edit_area.add_overlay(&find.root);
        // TBL-8: 표 도구 막대도 편집 영역 위에 겹쳐 뜬다 (경로 목록이 그 위에 그려지게 먼저 올린다).
        let table = table_tools::TableTools::attach(
            &view,
            &edit_area,
            &state,
            preview.clone(),
            image_input.clone(),
            mode,
            crlf,
        );
        table.attach_insert(&buttons.table);
        table.set_palette(appearance.palette());
        // EDIT-10: 목록도 편집 영역 위에 겹쳐 뜬다 (포커스를 받지 않음).
        let path = (cfg.path_complete && mode == crate::markdown::FileMode::Markdown).then(|| {
            path_complete::PathComplete::attach(&view, &edit_area, &state, appearance.palette())
        });
        let config_path = start.config_path;

        let ed = Rc::new(Editor {
            app: app.clone(),
            window: window.clone(),
            view: view.clone(),
            hint,
            session,
            exit,
            state,
            busy: Cell::new(false),
            finished: Cell::new(false),
            appearance: appearance.clone(),
            preview,
            image_input,
            too_big: RefCell::new(Vec::new()),
            key_at: Cell::new(None),
            config: RefCell::new(cfg),
            config_path,
            theme_override: start.theme_override,
            config_watch: RefCell::new(Vec::new()),
            reload_timer: RefCell::new(None),
            portal: RefCell::new(None),
            edit_area: edit_area.clone(),
            mode,
            opened_size: size,
            stack,
            history_btn: buttons.history.clone(),
            file_btn: buttons.file.clone(),
            find,
            find_btn: buttons.find.clone(),
            path: RefCell::new(path),
            table,
            panel: RefCell::new(None),
            panel_open: Cell::new(false),
            nav: RefCell::new(None),
            breaks: Cell::new(Breaks::default()),
            sel_chars: Cell::new(None),
            sel_pending: Cell::new(false),
            refit_pending: Cell::new(false),
            refit_width: Cell::new(0),
            draft_timer: RefCell::new(None),
            signal_pending: Cell::new(false),
            recovered_notice: RefCell::new(None),
            config_notice: RefCell::new(notice),
            config_notice_shown: Cell::new(false),
        });
        {
            let w = Rc::downgrade(&ed);
            appearance.connect_changed(move || {
                if let Some(ed) = w.upgrade() {
                    if let Some(p) = &ed.preview {
                        p.set_palette(ed.appearance.palette());
                    }
                    if let Some(p) = ed.panel.borrow().as_ref() {
                        p.set_palette(ed.appearance.palette());
                    }
                    if let Some(p) = ed.path.borrow().as_ref() {
                        p.set_palette(ed.appearance.palette());
                    }
                    ed.table.set_palette(ed.appearance.palette());
                    ed.window.queue_draw();
                    for b in queue_children(&ed.window) {
                        b.queue_draw();
                    }
                }
            });
        }

        // 안내 줄 줄 수·글자 수 (WIN-7, D60), 복구 초안 (D30).
        // 처음 글의 줄바꿈 글자 수는 시작할 때 한 번만 센다 (메모리에 있는 원문을 훑을 뿐 복사하지 않는다).
        ed.breaks
            .set(Breaks::of(ed.session.borrow().initial_text()));
        ed.attach_counts(&buffer);
        // 좁은 창에서는 글자 수 칸의 문구를 줄인다 (D60). 배치가 끝난 뒤의 너비로 고르므로
        // 창이 뜬 뒤와 창 너비가 바뀐 뒤(크기 조절, 최대화, 타일)에 한 번씩 다시 고른다.
        // 창 크기는 표면(surface)의 `layout`으로 본다. `default-width`는 최대화·가장자리 붙이기(타일)에서 바뀌지 않는다.
        // `layout`은 프레임마다(툴팁 창이 다시 배치될 때도) 오므로 너비가 바뀐 때만 고른다.
        {
            let w = Rc::downgrade(&ed);
            ed.window.connect_map(move |_| {
                if let Some(ed) = w.upgrade() {
                    ed.schedule_refit();
                }
            });
            let w = Rc::downgrade(&ed);
            ed.window.connect_realize(move |win| {
                if let Some(surface) = win.surface() {
                    let w = w.clone();
                    surface.connect_layout(move |_, width, _| {
                        if let Some(ed) = w.upgrade()
                            && ed.refit_width.replace(width) != width
                        {
                            ed.schedule_refit();
                        }
                    });
                }
            });
        }
        {
            let w = Rc::downgrade(&ed);
            buffer.connect_changed(move |_| {
                if let Some(ed) = w.upgrade() {
                    ed.update_line_count();
                    ed.schedule_draft();
                }
            });
        }
        ed.update_line_count();

        if let Some(msg) = ed.session.borrow().load_error_message() {
            // INT-3 ①: 편집을 막고 오류를 보여준다.
            ed.view.set_editable(false);
            ed.view.set_cursor_visible(false);
            ed.hint.show_error(&msg, false);
        }

        // 상단 바 버튼.
        {
            let w = Rc::downgrade(&ed);
            buttons.close.connect_clicked(move |_| {
                if let Some(ed) = w.upgrade() {
                    ed.window.close(); // close-request를 거쳐 저장 후 종료 (EXIT-1)
                }
            });
        }
        // SET-2: 설정 버튼 = `lmp --settings`를 따로 띄운다. 편집 창은 기다리지 않는다.
        buttons.settings.connect_clicked(move |b| {
            if let Err(e) = launch::spawn_settings(&b.display()) {
                crate::logging::log(&format!("설정 창을 띄우지 못함: {e}"));
            }
        });
        // HIST-3: 기록 버튼 = 패널 열기/닫기.
        {
            let w = Rc::downgrade(&ed);
            buttons.history.connect_clicked(move |_| {
                if let Some(ed) = w.upgrade() {
                    ed.toggle_history();
                }
            });
        }
        // IMG-4: 이미지 버튼 = 파일 선택. 붙여넣기·끌어다 놓기는 ImageInput이 스스로 붙인다.
        ed.attach_images(&buttons.image, &buttons.file);
        ed.attach_find();
        ed.attach_table(&buttons.table);

        // [명령 복사] (WIN-11).
        buttons_copy(&ed);

        // [다시 시도] (EXIT-10).
        {
            let w = Rc::downgrade(&ed);
            ed.hint.retry.connect_clicked(move |_| {
                if let Some(ed) = w.upgrade() {
                    ed.request_close(CloseRequest::Save);
                }
            });
        }

        // 창 닫기(Alt+F4, 창 관리자) = 저장 후 종료 (EXIT-1).
        {
            let w = Rc::downgrade(&ed);
            window.connect_close_request(move |_| match w.upgrade() {
                Some(ed) if !ed.finished.get() => {
                    ed.request_close(CloseRequest::Save);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            });
        }

        ed.attach_shortcuts();
        ed.attach_signals();
        ed.attach_first_frame_timer(started);
        ed.attach_latency_probe();
        ed.attach_after_first_frame_checks();

        ed.watch_config();

        EDITOR.with(|e| *e.borrow_mut() = Some(ed.clone()));
        install_panic_hook();
        ed
    }

    /// 안내 줄 왼쪽 "N줄 · M자 (선택 K자)". 버퍼가 아는 줄 수·글자 수와 따로 세 둔 줄바꿈 글자 수만 쓴다 (NFR-3).
    fn update_line_count(&self) {
        let b = self.view.buffer();
        let lines = crate::markdown::line_count_from_buffer(
            b.line_count().max(0) as usize,
            b.end_iter().starts_line(),
        );
        let br = self.breaks.get();
        let chars = (b.char_count().max(0) as usize).saturating_sub(br.lf + br.cr);
        if !b.has_selection() {
            self.sel_chars.set(None);
        }
        self.hint.set_counts(crate::counts::Counts {
            lines,
            chars,
            selected: self.sel_chars.get(),
        });
    }

    /// 줄바꿈 글자 수를 바뀐 부분만으로 맞추고, 선택이 바뀌면 선택 글자 수를 다시 센다 (WIN-7, D60).
    /// 둘 다 기본 처리 전(`insert-text`·`delete-range`의 앞)에 센다. 그래야 그 뒤 `changed`에서 맞는 값을 본다.
    fn attach_counts(self: &Rc<Self>, buffer: &gtk::TextBuffer) {
        let w = Rc::downgrade(self);
        buffer.connect_local("insert-text", false, move |args| {
            let ed = w.upgrade()?;
            let text = args.get(2)?.get::<&str>().ok()?;
            let len = args.get(3)?.get::<i32>().ok()?;
            let text = usize::try_from(len)
                .ok()
                .and_then(|n| text.get(..n))
                .unwrap_or(text);
            let add = Breaks::of(text);
            let mut br = ed.breaks.get();
            br.lf += add.lf;
            br.cr += add.cr;
            ed.breaks.set(br);
            None
        });
        let w = Rc::downgrade(self);
        buffer.connect_local("delete-range", false, move |args| {
            let ed = w.upgrade()?;
            let a = args.get(1)?.get::<gtk::TextIter>().ok()?;
            let c = args.get(2)?.get::<gtk::TextIter>().ok()?;
            // 지우는 범위만 읽는다 (키 하나면 한두 글자).
            let gone = Breaks::of(&a.buffer().slice(&a, &c, true));
            let mut br = ed.breaks.get();
            br.lf = br.lf.saturating_sub(gone.lf);
            br.cr = br.cr.saturating_sub(gone.cr);
            ed.breaks.set(br);
            None
        });
        let w = Rc::downgrade(self);
        buffer.connect_mark_set(move |b, _, mark| {
            // 선택 없이 커서만 움직이면(글을 칠 때마다) 할 일이 없다.
            if let Some(ed) = w.upgrade()
                && (mark == &b.get_insert() || mark == &b.selection_bound())
                && (b.has_selection() || ed.sel_chars.get().is_some())
            {
                ed.schedule_selection_count();
            }
        });
        // 선택이 있는 채 글이 바뀌면(여러 줄 Tab·Shift+Tab 들여쓰기는 선택 표지를 그대로 둔다) 다시 센다.
        let w = Rc::downgrade(self);
        buffer.connect_changed(move |b| {
            if let Some(ed) = w.upgrade()
                && b.has_selection()
            {
                ed.schedule_selection_count();
            }
        });
        let w = Rc::downgrade(self);
        buffer.connect_has_selection_notify(move |_| {
            if let Some(ed) = w.upgrade() {
                ed.schedule_selection_count();
            }
        });
    }

    /// 글자 수 칸 문구를 다시 고른다 (배치가 끝난 뒤, 높은 우선순위 idle 한 번. 예약이 겹치지 않는다).
    fn schedule_refit(self: &Rc<Self>) {
        if self.refit_pending.replace(true) {
            return;
        }
        let w = Rc::downgrade(self);
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let Some(ed) = w.upgrade() {
                ed.refit_pending.set(false);
                crate::logging::log(&format!(
                    "안내 줄 글자 수 칸 다시 고름 (창 너비 {})",
                    ed.refit_width.get()
                ));
                ed.hint.fit_counts();
            }
            glib::ControlFlow::Break
        });
    }

    /// 선택 글자 수를 50ms 뒤 한 번 센다 (Shift+화살표를 누르고 있어도 몰아서).
    fn schedule_selection_count(self: &Rc<Self>) {
        if self.sel_pending.replace(true) {
            return;
        }
        let w = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(50), move || {
            if let Some(ed) = w.upgrade() {
                ed.sel_pending.set(false);
                ed.sel_chars.set(ed.selection_chars());
                ed.update_line_count();
            }
        });
    }

    /// 선택한 글자 수 (글자 수와 같은 규칙). 문서에 `\r`이 없고 줄바꿈이 모두 `\n`이면 줄 번호 차이로 바로 구하고,
    /// 아니면 선택한 글만 읽어 센다.
    fn selection_chars(&self) -> Option<usize> {
        let b = self.view.buffer();
        let (s, e) = b.selection_bounds()?;
        let br = self.breaks.get();
        let span = (e.offset() - s.offset()).max(0) as usize;
        if br.cr == 0 && br.lf + 1 == b.line_count().max(1) as usize {
            let lines = (e.line() - s.line()).max(0) as usize;
            Some(span.saturating_sub(lines))
        } else {
            Some(crate::counts::text_chars(&b.slice(&s, &e, true)))
        }
    }

    /// D30: 편집할 때마다 다시 맞추는 2초 타이머. 끝나면 초안을 갱신한다 (같은 내용이면 세션이 건너뜀).
    fn schedule_draft(self: &Rc<Self>) {
        if let Some(id) = self.draft_timer.borrow_mut().take() {
            id.remove();
        }
        let enabled = self.session.try_borrow().is_ok_and(|s| s.history_enabled());
        if self.finished.get() || !enabled {
            return;
        }
        let w = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(DRAFT_IDLE, move || {
            let Some(ed) = w.upgrade() else { return };
            ed.draft_timer.borrow_mut().take();
            if ed.finished.get() {
                return;
            }
            let text = ed.text();
            if let Ok(mut s) = ed.session.try_borrow_mut() {
                s.update_draft(&text);
            }
        });
        *self.draft_timer.borrow_mut() = Some(id);
    }

    fn text(&self) -> String {
        let b = self.view.buffer();
        b.text(&b.start_iter(), &b.end_iter(), true).to_string()
    }

    /// 단축키 (EXIT-2, EXIT-3, EXIT-4, 설정 SET-5). 캡처 단계라서 입력기보다 먼저 받는다.
    /// `Esc` 단독은 어떤 동작에도 지정할 수 없으므로(설정에서 거부) 입력기로 그대로 간다 (EXIT-3).
    fn attach_shortcuts(self: &Rc<Self>) {
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        key.connect_key_pressed(move |ctl, keyval, keycode, mods| {
            let Some(ed) = w.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if keyval == gdk::Key::F12 && test_panic_enabled() {
                // 통합 테스트 전용 (`LMP_TEST_PANIC`): 패닉 비상 저장 경로를 확인한다.
                panic!("LMP_TEST_PANIC: 시험용 패닉");
            }
            let display = ctl
                .widget()
                .map(|w| w.display())
                .or_else(gdk::Display::default);
            let Some(display) = display else {
                return glib::Propagation::Proceed;
            };
            let Ok(Some(pressed)) = keys::from_event(&display, keycode, keyval, mods) else {
                return glib::Propagation::Proceed;
            };
            let (action, shifted_file) = {
                let c = ed.config.borrow();
                (
                    c.shortcuts.action_for(&pressed),
                    c.shortcuts.is_insert_file_shifted(&pressed),
                )
            };
            // 경로 목록은 키를 처리하는 동안 빌려 두지 않는다 (넣기가 버퍼 신호를 부른다).
            let path = ed.path.borrow().clone();
            match action {
                Some(Action::SaveClose) => {
                    ed.request_close(CloseRequest::Save);
                    glib::Propagation::Stop
                }
                Some(Action::DiscardClose) => {
                    ed.request_close(CloseRequest::Discard);
                    glib::Propagation::Stop
                }
                Some(Action::OpenHistory) => {
                    ed.toggle_history();
                    glib::Propagation::Stop
                }
                Some(Action::InsertFile) => {
                    ed.insert_file(false);
                    glib::Propagation::Stop
                }
                None if shifted_file => {
                    // FILE-3: 파일 넣기 단축키 + Shift = 반대 방식.
                    ed.insert_file(true);
                    glib::Propagation::Stop
                }
                None if !ed.panel_open.get()
                    && ed.view.has_focus()
                    && pressed
                        == crate::shortcut::Shortcut::parse("Ctrl+Shift+V").expect("단축키") =>
                {
                    // FILE-3: Ctrl+Shift+V = 클립보드 파일을 반대 방식으로 (글자만 있으면 보통 붙여넣기).
                    ed.image_input.paste_flipped();
                    glib::Propagation::Stop
                }
                None if let Some(mode) = find_mode(&pressed) => {
                    // EDIT-9: Ctrl+F = 찾기, Ctrl+H = 찾아 바꾸기 (기록 패널이 열린 동안은 아무 일도 없음).
                    ed.find_key(mode);
                    glib::Propagation::Stop
                }
                None if !ed.panel_open.get()
                    && path
                        .as_ref()
                        .is_some_and(|p| p.key(keyval, mods) == glib::Propagation::Stop) =>
                {
                    // EDIT-10: 경로 목록이 떠 있을 때 ↑·↓·Enter·Tab·Esc (사용자 단축키 다음, 들여쓰기·리스트 이어쓰기보다 먼저).
                    glib::Propagation::Stop
                }
                None => ed.panel_or_nav_key(keyval, mods),
            }
        });
        self.window.add_controller(key);
    }

    /// 단축키가 아닌 키 중 기록 패널(HIST-5)·바로 불러오기(HIST-9)가 받는 것.
    /// 캡처 단계라서 검색 창이 포커스를 가져도 여기서 먼저 받는다.
    fn panel_or_nav_key(
        self: &Rc<Self>,
        keyval: gdk::Key,
        mods: gdk::ModifierType,
    ) -> glib::Propagation {
        // X11에서 Alt에 함께 붙는 Meta는 버린다 (D32, keys::effective_mods).
        let m = keys::effective_mods(mods);
        let up = matches!(keyval, gdk::Key::Up | gdk::Key::KP_Up);
        let down = matches!(keyval, gdk::Key::Down | gdk::Key::KP_Down);
        if self.panel_open.get() {
            if m.is_empty() && (up || down) && !self.panel().picking_candidate() {
                self.panel().move_selection(if up { -1 } else { 1 });
                return glib::Propagation::Stop;
            }
            if m.is_empty()
                && matches!(
                    keyval,
                    gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                )
            {
                // 검색 창에서 조합하는 중이면 Enter는 입력기에 넘겨 먼저 확정하게 한다 (넣지 않음).
                // 확정된 검색어로 결과를 본 뒤 Enter를 한 번 더 누르면 넣는다.
                if self.panel().composing() {
                    crate::logging::log("기록 검색: 조합 중 Enter → 입력기");
                    return glib::Propagation::Proceed;
                }
                self.panel().reuse(Reuse::AtCursor);
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }
        if m == gdk::ModifierType::ALT_MASK
            && (up || down)
            && !self.state.composing()
            && !self.find.focused()
        {
            self.nav_history(up);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    }

    /// 기록 패널 (처음 부를 때 만들어 편집 영역 옆 자리에 넣는다).
    fn panel(self: &Rc<Self>) -> Rc<HistoryPanel> {
        if let Some(p) = self.panel.borrow().as_ref() {
            return p.clone();
        }
        let t = Instant::now();
        let p = HistoryPanel::new(self.appearance.palette());
        self.stack.add_named(&p.root, Some("history"));
        let w = Rc::downgrade(self);
        p.on_reuse(move |how, text| {
            if let Some(ed) = w.upgrade() {
                ed.reuse(how, &text);
            }
        });
        // 패널이 열린 동안 Ctrl+V는 검색 창으로 간다: 글자는 검색어로 붙고(GtkText 기본), 글자 없이 그림·파일만 있는
        // 클립보드는 숨은 문서에 넣지 않고 안내만 한다 (IMG-1과 기록 패널, F2에서 정함).
        let w = Rc::downgrade(self);
        p.search.connect_paste_clipboard(move |t| {
            let Some(ed) = w.upgrade() else { return };
            let (files, text, image) = image_input::clipboard_kinds(&t.clipboard());
            if !text {
                // GtkText 기본 처리는 글자 형식이 없어도 그림 바이트를 글자로 읽어 붙인다("\u{89}PNG…").
                // 글자가 없으면 기본 처리를 막는다.
                t.stop_signal_emission_by_name("paste-clipboard");
                if files || image {
                    ed.flash_warning(PANEL_IMAGE_NOTICE);
                }
            }
        });
        // 기록이 꺼져 있을 때 [설정 열기] (설정 버튼과 같은 경로, SET-2).
        for link in &p.settings_links {
            link.connect_clicked(move |b| {
                if let Err(e) = launch::spawn_settings(&b.display()) {
                    crate::logging::log(&format!("설정 창을 띄우지 못함: {e}"));
                }
            });
        }
        *self.panel.borrow_mut() = Some(p.clone());
        crate::logging::log(&format!(
            "기록 패널 만듦 {:.1}ms",
            t.elapsed().as_secs_f64() * 1000.0
        ));
        p
    }

    /// 기록 패널 열기/닫기 (HIST-3, HIST-5: 단축키나 기록 버튼을 다시 누르면 닫힘).
    fn toggle_history(self: &Rc<Self>) {
        if self.panel_open.get() {
            self.close_history();
        } else {
            self.open_history();
        }
    }

    fn open_history(self: &Rc<Self>) {
        if self.finished.get() || self.busy.get() {
            return;
        }
        // 편집 영역에서 조합 중이었으면 먼저 확정하고, 확정이 들어온 뒤에 패널을 열어 검색 창에 포커스를 준다 (D43 ⑪, D45 ③).
        // GNOME Wayland text-input은 늦게 온 확정을 그때 포커스가 있는 위젯에 넣으므로, 먼저 검색 창에 포커스를 주면 확정이 검색 창으로 샌다.
        // 그래서 조합 중일 때만 패널이 최대 PREEDIT_COMMIT_WAIT(150ms) 늦게 열린다. 기다리는 동안 패널이 없으므로 패널의 넣기·바꾸기도 없다.
        // 찾기 상자 칸에서 조합 중이면 그것도 먼저 칸에 확정한다 (패널 검색 창으로 새지 않게, EDIT-9).
        let w = Rc::downgrade(self);
        self.find.settle_then("기록 열기", move |_| {
            let Some(ed) = w.upgrade() else { return };
            let w = Rc::downgrade(&ed);
            ed.image_input.settle_then("기록 열기", move |_| {
                if let Some(ed) = w.upgrade() {
                    ed.open_history_now();
                }
            });
        });
    }

    fn open_history_now(self: &Rc<Self>) {
        if self.finished.get() || self.busy.get() || self.panel_open.get() {
            return;
        }
        let (store, enabled) = {
            let s = self.session.borrow();
            (s.history().cloned(), s.history_enabled())
        };
        // EDIT-9: 찾기 상자는 닫는다 (패널이 편집 영역 자리를 덮는다). 경로 목록도 (EDIT-10).
        self.find.close();
        if let Some(p) = self.path.borrow().as_ref() {
            p.close();
        }
        self.panel_open.set(true);
        // 패널이 열린 동안 끝난 이미지 작업은 패널이 닫힐 때 넣는다 (D33: 숨은 문서에 몰래 넣지 않음).
        self.image_input.set_hold(true);
        let panel = self.panel();
        panel.open(store, enabled, self.view.is_editable());
        self.stack.set_visible_child_name("history");
        self.history_btn.add_css_class("lmp-active");
        self.show_history_state();
        if let Some(n) = self.recovered_notice.borrow_mut().take() {
            self.hint.remove_warning(&n);
        }
        panel.search.grab_focus();
    }

    fn close_history(self: &Rc<Self>) {
        if !self.panel_open.replace(false) {
            return;
        }
        self.panel().close();
        self.stack.set_visible_child_name("edit");
        self.history_btn.remove_css_class("lmp-active");
        self.show_history_state();
        self.view.grab_focus();
        crate::logging::log("기록 패널 닫기");
        self.image_input.set_hold(false);
    }

    /// HIST-4: 기록 내용을 커서 위치에 넣거나 문서 전체를 바꾼다. 실행 취소 한 번으로 되돌아가게
    /// 사용자 동작 하나로 묶는다. 넣고 나면 패널을 닫고 편집으로 돌아간다.
    fn reuse(self: &Rc<Self>, how: Reuse, text: &str) {
        if self.view.is_editable() {
            // D33: 기록 넣기·바꾸기로 문서가 바뀌면 진행 중·쌓아 둔 이미지 작업은 링크를 넣지 않는다.
            // 패널을 닫을 때 쌓아 둔 것을 넣으므로 그 전에 세대를 올린다.
            self.image_input.bump_generation();
        }
        self.close_history();
        if !self.view.is_editable() {
            return;
        }
        self.replace_text(how, text);
        crate::logging::log(&format!("기록 넣기 {how:?}: {}바이트", text.len()));
    }

    fn replace_text(&self, how: Reuse, text: &str) {
        let b = self.view.buffer();
        self.state.suppress.set(true);
        b.begin_user_action();
        match how {
            Reuse::AtCursor => {
                b.delete_selection(true, true);
                b.insert_at_cursor(text);
            }
            Reuse::ReplaceAll => {
                let (mut s, mut e) = b.bounds();
                b.delete(&mut s, &mut e);
                b.insert_at_cursor(text);
            }
        }
        b.end_user_action();
        self.state.suppress.set(false);
        self.view.scroll_mark_onscreen(&b.get_insert());
    }

    /// HIST-9: `Alt+↑` = 하나 이전 기록, `Alt+↓` = 하나 다음(끝까지 오면 처음 문서). 문서 전체를 바꾸고,
    /// 바꿀 때마다 실행 취소 한 단계다. 그 사이 사용자가 고쳤으면 고친 문서에서 새로 시작한다.
    fn nav_history(&self, older: bool) {
        // 조합 확정을 기다리는 중에는 문서를 바꾸지 않는다 (확정할 글자가 엉뚱한 문서로 가거나 사라지지 않게).
        if !self.view.is_editable() || self.image_input.settling() {
            return;
        }
        let current = self.text();
        let mut nav = self.nav.borrow_mut();
        if nav.as_ref().is_none_or(|n| n.last_set != current) {
            if !older {
                return;
            }
            let Some(store) = self.session.borrow().history().cloned() else {
                return;
            };
            let mut ids: Vec<String> = store
                .list()
                .unwrap_or_default()
                .into_iter()
                .map(|m| m.id)
                .collect();
            ids.sort_by(|a, b| b.cmp(a));
            *nav = Some(HistNav {
                ids,
                pos: None,
                original: current.clone(),
                last_set: current.clone(),
            });
        }
        let Some(n) = nav.as_mut() else { return };
        let store = self.session.borrow().history().cloned();
        let read = |i: usize| -> Option<String> {
            let (_, bytes) = store.as_ref()?.read(n.ids.get(i)?).ok()?;
            Some(crate::history_index::insert_text_from_bytes(&bytes))
        };
        // 지금 문서와 같은 기록은 건너뛴다 (방금 닫은 내용 등).
        let mut pos = n.pos;
        let next = loop {
            pos = if older {
                Some(pos.map_or(0, |p| p + 1))
            } else {
                match pos {
                    None => break None,
                    Some(0) => break Some((None, n.original.clone())),
                    Some(p) => Some(p - 1),
                }
            };
            let Some(p) = pos else { break None };
            if p >= n.ids.len() {
                break None;
            }
            match read(p) {
                Some(t) if t != current => break Some((Some(p), t)),
                _ => continue,
            }
        };
        let Some((p, text)) = next else {
            crate::logging::log(&format!("기록 바로 불러오기: 더 없음 (older={older})"));
            return;
        };
        n.pos = p;
        n.last_set = text.clone();
        drop(nav);
        self.image_input.bump_generation(); // D33
        self.replace_text(Reuse::ReplaceAll, &text);
        let b = self.view.buffer();
        b.place_cursor(&b.end_iter());
        // 버퍼 문자열이 같은지는 다음 단계에서 비교하므로 실제 버퍼 값을 기억한다.
        if let Some(n) = self.nav.borrow_mut().as_mut() {
            n.last_set = self.text();
        }
        crate::logging::log(&format!("기록 바로 불러오기: {p:?}"));
    }

    /// 기록 버튼 툴팁과 안내 줄의 기록 패널 상태를 지금 설정(단축키·보관 개수)으로 맞춘다 (WIN-7, HIST-5, SET-7).
    fn show_history_state(&self) {
        let (sc, limit) = {
            let c = self.config.borrow();
            (c.shortcuts.open_history.label(), c.history_limit)
        };
        let open = self.panel_open.get();
        let tip = history_tip(open, &sc);
        self.history_btn.set_tooltip_text(Some(&tip));
        self.history_btn
            .update_property(&[gtk::accessible::Property::Label(&tip)]);
        self.hint.set_panel(open.then_some(limit), &sc);
    }

    /// 설정 파일을 지켜본다 (SET-7): 설정 창(따로 뜬 프로세스, D12)이나 사용자가 파일을 고치면 다시 읽어 열린 창에 바로
    /// 반영한다. 설정 창은 임시 파일을 쓴 뒤 이름을 바꿔 넣으므로(심볼릭 링크면 링크 대상 자리에) 파일 자리와 링크 대상
    /// 자리를 함께 본다. 폴더가 아직 없으면 GLib이 몇 초마다 다시 확인한다. 그래서 창이 다시 활성화될 때(설정 창을 닫고
    /// 돌아올 때)도 한 번 읽는다.
    fn watch_config(self: &Rc<Self>) {
        let Some(path) = self.config_path.clone() else {
            return;
        };
        let mut targets = vec![path.clone()];
        if let Ok(real) = crate::platform::fs::canonicalize(&path)
            && real != path
        {
            targets.push(real);
        }
        for t in targets {
            match gio::File::for_path(&t)
                .monitor_file(gio::FileMonitorFlags::NONE, None::<&gio::Cancellable>)
            {
                Ok(m) => {
                    m.set_rate_limit(100);
                    let w = Rc::downgrade(self);
                    m.connect_changed(move |_, _, _, ev| {
                        if let Some(ed) = w.upgrade() {
                            crate::logging::log(&format!("설정 파일 신호: {ev:?}"));
                            ed.schedule_reload();
                        }
                    });
                    self.config_watch.borrow_mut().push(m);
                }
                Err(e) => crate::logging::log(&format!(
                    "설정 파일을 지켜보지 못함 ({}): {e}",
                    t.display()
                )),
            }
        }
        let w = Rc::downgrade(self);
        self.window.connect_is_active_notify(move |win| {
            if win.is_active()
                && let Some(ed) = w.upgrade()
            {
                ed.schedule_reload();
            }
        });
    }

    /// 설정을 곧 다시 읽는다 ([`CONFIG_RELOAD_DELAY`] 안에 온 신호는 한 번으로 몰아서).
    fn schedule_reload(self: &Rc<Self>) {
        if self.finished.get() {
            return;
        }
        if let Some(id) = self.reload_timer.borrow_mut().take() {
            id.remove();
        }
        let w = Rc::downgrade(self);
        let id = glib::timeout_add_local_once(CONFIG_RELOAD_DELAY, move || {
            if let Some(ed) = w.upgrade() {
                ed.reload_timer.borrow_mut().take();
                ed.reload_config();
            }
        });
        *self.reload_timer.borrow_mut() = Some(id);
    }

    /// 설정 파일을 다시 읽어 달라진 값만 열린 창에 반영한다 (SET-7). 문법 오류 등으로 읽지 못하면 지금 설정을 그대로 두고
    /// 안내 줄에 알린다 (고치는 중일 수 있다). 잘못된 값은 시작할 때처럼 기본값을 쓰고 경고한다 (CFG-1).
    fn reload_config(self: &Rc<Self>) {
        if self.finished.get() {
            return;
        }
        let t = Instant::now();
        let loaded = config::load(self.config_path.as_deref());
        let notice = match &loaded.error {
            Some(e) => Some(format!(
                "설정 파일을 읽지 못해 바뀐 설정을 반영하지 않았어요 ({e})"
            )),
            None => loaded.notice(),
        };
        let prev = self.config_notice.replace(notice.clone());
        if prev != notice {
            if let Some(n) = &notice {
                crate::logging::log(n);
            }
            // 첫 프레임 뒤 확인 전이면 그 확인이 지금 값을 건다.
            if self.config_notice_shown.get() {
                if let Some(p) = prev {
                    self.hint.remove_warning(&p);
                }
                if let Some(n) = &notice {
                    self.hint.add_warning(n);
                }
            }
        }
        if loaded.error.is_some() {
            return;
        }
        let new = loaded.config;
        let old = self.config.borrow().clone();
        if new == old {
            return;
        }
        *self.config.borrow_mut() = new.clone();
        self.apply_config(&old, &new);
        crate::logging::log(&format!(
            "설정 다시 읽어 반영함 ({:.1}ms)",
            t.elapsed().as_secs_f64() * 1000.0
        ));
    }

    /// 바뀐 설정을 열린 창에 반영한다 (SET-7). 기본 창 크기·업데이트 확인·이미지 보관 기간은 시작할 때만 쓰므로 다음 실행부터.
    fn apply_config(self: &Rc<Self>, old: &Config, new: &Config) {
        // 테마 (CFG-3). 명령줄 `--theme`이 있으면 그것이 우선한다.
        if new.theme != old.theme {
            if let Some(t) = self.theme_override {
                crate::logging::log(&format!("명령줄 --theme {t:?}이 있어 테마는 그대로"));
            } else {
                if new.theme == ThemeChoice::System
                    && !self.appearance.portal_attached()
                    && let Some(p) = appearance::PortalWatch::start()
                {
                    self.appearance.attach_portal(&p);
                    *self.portal.borrow_mut() = Some(p);
                }
                self.appearance.set_choice(new.theme);
            }
        }
        // 글꼴·글자 크기 (CFG-2), 문법 강조 (SYN-3), 긴 코드 블록 접기 (MD-14).
        let fonts = new.font != old.font
            || new.mono_font != old.mono_font
            || new.font_size != old.font_size;
        let syntax = new.syntax_highlight != old.syntax_highlight;
        let fold = new.fold_code_lines != old.fold_code_lines;
        if fonts {
            theme::set_fonts(theme::Fonts::new(
                new.font.as_deref(),
                new.mono_font.as_deref(),
                new.font_size,
            ));
            crate::logging::log(&format!("글꼴: {:?}", theme::fonts()));
            self.appearance.refresh();
            set_line_spacing(&self.view);
            self.schedule_refit();
        }
        if syntax {
            crate::syntax::set_enabled(new.syntax_highlight);
        }
        if (fonts || syntax || fold)
            && let Some(p) = &self.preview
        {
            p.reconfigure(new.syntax_highlight, new.fold_code_lines as usize);
        }
        if (fonts || syntax)
            && let Some(p) = self.panel.borrow().as_ref()
        {
            p.reconfigure(new.syntax_highlight);
        }
        // 편집 (EDIT-6·7·10).
        self.state.list_continuation.set(new.list_continuation);
        self.state.indent.set(new.indent.unit());
        if new.path_complete != old.path_complete {
            self.set_path_complete(new.path_complete);
        }
        // 단축키 (SET-5): 키 처리는 `config`를 바로 본다. 안내 줄·툴팁의 표기를 바꾼다.
        if new.shortcuts != old.shortcuts || new.file_insert != old.file_insert {
            self.hint.set_shortcuts(
                &new.shortcuts.save_close.label(),
                &new.shortcuts.discard_close.label(),
            );
            let tip = file_tip(new);
            self.file_btn.set_tooltip_text(Some(&tip));
            self.file_btn
                .update_property(&[gtk::accessible::Property::Label(&tip)]);
        }
        if new.shortcuts != old.shortcuts || new.history_limit != old.history_limit {
            self.show_history_state();
        }
        // 파일 넣기 (FILE-3·4), 이미지 저장 위치 (IMG-9).
        if new.image_location != old.image_location
            || new.file_insert != old.file_insert
            || new.file_max_bytes != old.file_max_bytes
            || new.file_max_lines != old.file_max_lines
        {
            let target = image_input::save_target(new.image_location);
            if new.image_location != old.image_location {
                let mut s = self.session.borrow_mut();
                s.add_history_image_dir(target.cache.clone());
                s.add_history_image_dir(target.project_dir());
            }
            self.image_input.set_options(
                target,
                new.file_insert,
                crate::files::Limits {
                    max_bytes: new.file_max_bytes,
                    max_lines: new.file_max_lines,
                },
            );
        }
        // 기록 (HIST-7).
        if new.history_enabled != old.history_enabled {
            self.session
                .borrow_mut()
                .set_history_enabled(new.history_enabled);
        }
        if new.history_limit != old.history_limit {
            self.session
                .borrow_mut()
                .set_history_limit(new.history_limit);
        }
    }

    /// `@` 파일 경로 자동 완성을 켜거나 끈다 (EDIT-10, SET-7). 마크다운 문서가 아니면 아무 일도 없다.
    fn set_path_complete(&self, on: bool) {
        let existing = self.path.borrow().clone();
        match existing {
            Some(p) => p.set_enabled(on),
            None if on && self.mode == crate::markdown::FileMode::Markdown => {
                let p = path_complete::PathComplete::attach(
                    &self.view,
                    &self.edit_area,
                    &self.state,
                    self.appearance.palette(),
                );
                *self.path.borrow_mut() = Some(p);
            }
            None => {}
        }
        crate::logging::log(&format!("경로 자동 완성: {on}"));
    }

    /// 첫 프레임을 그린 뒤 확인할 것들 (첫 프레임을 늦추지 않게, NFR-2):
    /// 설정 파일 값 오류(경고), 글꼴 없음(CFG-4 경고), GNOME 가운데 배치(WIN-11 정보).
    fn attach_after_first_frame_checks(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.window.connect_map(move |win| {
            let Some(clock) = win.frame_clock() else {
                return;
            };
            let id: Rc<RefCell<Option<glib::SignalHandlerId>>> = Rc::new(RefCell::new(None));
            let id2 = id.clone();
            let clock2 = clock.clone();
            let w = w.clone();
            *id.borrow_mut() = Some(clock.connect_after_paint(move |_| {
                if let Some(h) = id2.borrow_mut().take() {
                    clock2.disconnect(h);
                }
                let w = w.clone();
                glib::idle_add_local_full(glib::Priority::LOW, move || {
                    if let Some(ed) = w.upgrade() {
                        ed.run_checks();
                        ed.start_update_check();
                    }
                    glib::ControlFlow::Break
                });
            }));
        });
    }

    fn run_checks(&self) {
        let t = Instant::now();
        for script in checks::missing_fonts(&self.view) {
            self.hint.add_warning(&font_warning(script));
        }
        // 설정 파일 경고 (CFG-1). 그사이 설정을 다시 읽었으면 그 결과다 (SET-7).
        if !self.config_notice_shown.replace(true)
            && let Some(n) = self.config_notice.borrow().clone()
        {
            self.hint.add_warning(&n);
        }
        // D30: 주인 없이 남은 복구 초안을 기록으로 옮긴다 (초안 폴더 하나 읽기, 보통 비어 있음).
        let store = self.session.borrow().history().cloned();
        // D33: 이미지 정리가 복구 초안(남은 것 전부)과 이제 복구할 기록이 참조하는 이미지를 지우지 않게,
        // 옮기기 전에 초안을 읽어 둔다. 정리는 복구 뒤에 시작한다 (아래 start_image_cleanup).
        let drafts = store
            .as_ref()
            .map(|s| crate::draft::read_all(s.dir()))
            .unwrap_or_default();
        if let Some(store) = store {
            let n = crate::draft::recover(&store);
            if n > 0 {
                crate::logging::log(&format!("비정상 종료된 글 {n}개를 기록에 복구"));
                let msg = format!(
                    "비정상 종료된 글을 기록에 복구했어요 ({})",
                    self.config.borrow().shortcuts.open_history.label()
                );
                self.hint.add_warning(&msg);
                *self.recovered_notice.borrow_mut() = Some(msg);
            }
        }
        self.start_image_cleanup(drafts);
        if checks::should_check_center(&WidgetExt::display(&self.window)) {
            let st = checks::center_new_windows();
            crate::logging::log(&format!("center-new-windows: {st:?}"));
            if st == checks::CenterState::Off {
                self.hint.show_info(
                    "창을 모니터 가운데 띄우려면 아래 설정을 한 번 켜 주세요.",
                    Some(checks::CENTER_COMMAND),
                );
            }
        }
        crate::logging::log(&format!(
            "시작 뒤 확인 {:.1}ms",
            t.elapsed().as_secs_f64() * 1000.0
        ));
    }

    /// UPD-5: 3시간에 한 번 새 버전 확인. 첫 화면 뒤(`run_checks` 다음)에 백그라운드 스레드에서 하고,
    /// 새 버전이 있으면 안내 줄 정보 상태로 알린다. 실패는 로그만. 창을 닫을 때 기다리지 않는다
    /// (프로세스가 끝나면 스레드도 끝나고, curl·wget은 `PR_SET_PDEATHSIG`로 함께 끝남, D42 ③).
    /// 시험용 `LMP_UPDATE_CHECK=0`이면 끈다.
    fn start_update_check(self: &Rc<Self>) {
        if !self.config.borrow().update_check {
            crate::logging::log("업데이트 확인: 설정에서 꺼짐");
            return;
        }
        if crate::update::disabled_by_env(&paths::real_env) {
            crate::logging::log("업데이트 확인: LMP_UPDATE_CHECK=0이라 끔");
            return;
        }
        // 시험(update_notice)이 첫 프레임 로그보다 뒤인지 본다.
        crate::logging::log("업데이트 확인 시작");
        let w = Rc::downgrade(self);
        glib::MainContext::default().spawn_local(async move {
            // 새 버전이 있을 때만, 같은 작업 스레드에서 설치 자리가 외부 링크인지 본다 (D47, `update::notice_for`:
            // 링크를 끝까지 따라가 정규화하고 cargo 설치 기록 `.crates.toml`·`.crates2.json`을 읽는다).
            let found = gio::spawn_blocking(|| {
                let env = paths::real_env;
                let v = crate::update::background_check(&env, crate::update::now_s())?;
                Some(crate::update::notice_for(&env, &v))
            })
            .await
            .ok()
            .flatten();
            if let (Some((msg, cmd)), Some(ed)) = (found, w.upgrade()) {
                crate::logging::log(&format!(
                    "업데이트 알림: {msg} (명령 {})",
                    cmd.unwrap_or("없음")
                ));
                ed.hint.show_info(&msg, cmd);
            }
        });
    }

    /// 찾기 상자 (EDIT-9): 상단 바 찾기 버튼, 안내 줄, 잠깐 알림, 문서를 바꿔도 되는지.
    fn attach_find(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.find_btn.connect_clicked(move |_| {
            let Some(ed) = w.upgrade() else { return };
            if ed.find.is_open() {
                ed.find.close();
            } else {
                ed.find_key(find::Mode::Find);
            }
        });
        let w = Rc::downgrade(self);
        self.find.set_on_hint(Box::new(move |h| {
            if let Some(ed) = w.upgrade() {
                ed.hint.set_find(h);
            }
        }));
        let w = Rc::downgrade(self);
        self.find.set_on_flash(Box::new(move |changed, msg| {
            let Some(ed) = w.upgrade() else { return };
            if !changed {
                ed.flash_warning(msg);
                return;
            }
            let g = ed.hint.flash(hintbar::FlashKind::Changed, msg, true);
            let w = Rc::downgrade(&ed);
            glib::timeout_add_local_once(IMAGE_NOTICE_TIME, move || {
                if let Some(ed) = w.upgrade() {
                    ed.hint.end_flash(Some(g));
                }
            });
        }));
        let w = Rc::downgrade(self);
        self.find.set_on_toggle(Box::new(move |open| {
            let Some(ed) = w.upgrade() else { return };
            if open && let Some(p) = ed.path.borrow().as_ref() {
                p.close(); // EDIT-10
            }
            ed.table.set_suppressed(open); // TBL-8: 찾기 상자와 같은 자리를 다투지 않게
            let tip = find_tip(open);
            if open {
                ed.find_btn.add_css_class("lmp-active");
            } else {
                ed.find_btn.remove_css_class("lmp-active");
            }
            ed.find_btn.set_tooltip_text(Some(&tip));
            ed.find_btn
                .update_property(&[gtk::accessible::Property::Label(&tip)]);
        }));
        let w = Rc::downgrade(self);
        self.find.set_can_edit(Box::new(move || {
            w.upgrade().is_some_and(|ed| {
                !ed.finished.get() && !ed.busy.get() && !ed.image_input.settling()
            })
        }));
    }

    /// `Ctrl+F`·`Ctrl+H`·찾기 버튼 (EDIT-9). 찾기 상자 칸에 포커스가 있으면 상자가 정한다 (같은 모드면 닫기, 다른 모드면 바꾸기).
    /// 아니면 편집 영역의 조합을 먼저 확정한 뒤 연다 (기록 패널과 같은 까닭: 늦게 온 확정이 찾기 칸으로 새지 않게).
    fn find_key(self: &Rc<Self>, mode: find::Mode) {
        if self.panel_open.get() || self.finished.get() || self.busy.get() {
            return;
        }
        if self.find.focused() {
            self.find.shortcut_in_box(mode);
            return;
        }
        let w = Rc::downgrade(self);
        self.image_input.settle_then("찾기 열기", move |_| {
            if let Some(ed) = w.upgrade()
                && !ed.panel_open.get()
                && !ed.finished.get()
                && !ed.busy.get()
            {
                ed.find.open(mode);
            }
        });
    }

    /// 표 (TBL-6~8): 상단 바 표 버튼, 안내 줄 경고, 문서를 바꿔도 되는지.
    fn attach_table(self: &Rc<Self>, button: &gtk::Button) {
        let w = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            let Some(ed) = w.upgrade() else { return };
            if ed.panel_open.get() {
                // 패널 뒤에 숨은 문서에 몰래 넣지 않는다.
                ed.flash_warning(PANEL_TABLE_NOTICE);
                return;
            }
            if ed.finished.get() || ed.busy.get() {
                return;
            }
            ed.table.toggle_insert();
        });
        let w = Rc::downgrade(self);
        self.table.set_on_warn(Box::new(move |msg| {
            if let Some(ed) = w.upgrade() {
                ed.flash_warning(msg);
            }
        }));
        let w = Rc::downgrade(self);
        self.table.set_can_edit(Box::new(move || {
            w.upgrade()
                .is_some_and(|ed| !ed.finished.get() && !ed.busy.get() && !ed.panel_open.get())
        }));
    }

    /// 안내 줄 잠깐 알림 (노란색, 몇 초 뒤 사라짐).
    fn flash_warning(self: &Rc<Self>, message: &str) {
        let g = self.hint.flash(hintbar::FlashKind::Warn, message, false);
        let w = Rc::downgrade(self);
        glib::timeout_add_local_once(IMAGE_NOTICE_TIME, move || {
            if let Some(ed) = w.upgrade() {
                ed.hint.end_flash(Some(g));
            }
        });
    }

    /// 파일 넣기 (FILE-1): 파일 선택 창. `flip` = 반대 방식 (Shift).
    fn insert_file(self: &Rc<Self>, flip: bool) {
        if self.finished.get() || self.busy.get() {
            return;
        }
        if self.panel_open.get() {
            // 패널 뒤에 숨은 문서에 몰래 넣지 않는다.
            self.flash_warning(PANEL_FILE_NOTICE);
            return;
        }
        self.choose_files(image_input::Chooser::Files, flip);
    }

    /// 조합을 먼저 확정한 뒤(D43 ③·⑪) 파일 선택 창을 연다. 기다리는 사이 닫기·패널이 시작됐으면 열지 않는다.
    /// 확정을 기다리는 중이거나 파일 선택 창이 열려 있으면 새 요청은 무시한다 (D45 ④: 창이 둘 뜨지 않게).
    fn choose_files(self: &Rc<Self>, kind: image_input::Chooser, flip: bool) {
        if self.image_input.request_busy() {
            crate::logging::log(
                "넣기 요청 무시: 조합 확정을 기다리는 중이거나 파일 선택 창이 열려 있음",
            );
            return;
        }
        let w = Rc::downgrade(self);
        self.image_input.settle_then("넣기", move |ii| {
            let Some(ed) = w.upgrade() else { return };
            if ed.finished.get() || ed.busy.get() || ed.panel_open.get() {
                return;
            }
            ii.choose_files(ed.window.upcast_ref(), kind, flip);
        });
    }

    /// 이미지·파일 (IMG-4 버튼, FILE-1 버튼, IMG-6·FILE-5 안내 줄). 붙여넣기·끌어다 놓기는 ImageInput이 스스로 붙인다.
    fn attach_images(self: &Rc<Self>, button: &gtk::Button, file_button: &gtk::Button) {
        let w = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            if let Some(ed) = w.upgrade() {
                if ed.panel_open.get() {
                    // 패널 뒤에 숨은 문서에 몰래 넣지 않는다.
                    ed.flash_warning(PANEL_IMAGE_NOTICE);
                    return;
                }
                ed.choose_files(image_input::Chooser::Images, false);
            }
        });
        let w = Rc::downgrade(self);
        file_button.connect_clicked(move |b| {
            if let Some(ed) = w.upgrade() {
                ed.insert_file(image_input::shift_held(b));
            }
        });
        // 넣은 알림이 보이는 동안 그 버튼을 강조한다 (시안 ImagePaste: `#e3edfb` 바탕 + `#1a5fb4` 아이콘, 기록 버튼의 `lmp-active`와 같은 색).
        // 이미지가 들어 있으면 이미지 버튼, 파일만이면 파일 버튼.
        let file_active = Rc::new(Cell::new(false));
        let (b, fb, fa) = (
            button.downgrade(),
            file_button.downgrade(),
            file_active.clone(),
        );
        self.hint.set_done_watch(Box::new(move |done| {
            for (btn, on) in [
                (b.upgrade(), done && !fa.get()),
                (fb.upgrade(), done && fa.get()),
            ] {
                if let Some(btn) = btn {
                    if on {
                        btn.add_css_class("lmp-active");
                    } else {
                        btn.remove_css_class("lmp-active");
                    }
                }
            }
        }));
        let w = Rc::downgrade(self);
        self.image_input.set_notify(Box::new(move |n| {
            let Some(ed) = w.upgrade() else { return };
            let (kind, undo, action, time) = match &n {
                image_input::Notice::Inserted { summary, .. } => {
                    file_active.set(summary.images == 0);
                    (hintbar::FlashKind::Done, true, None, IMAGE_NOTICE_TIME)
                }
                image_input::Notice::TooBig {
                    files,
                    in_code,
                    inserted,
                    ..
                } => {
                    *ed.too_big.borrow_mut() = files
                        .iter()
                        .map(|f| f.path.clone())
                        .chain(in_code.iter().cloned())
                        .collect();
                    (
                        hintbar::FlashKind::Warn,
                        inserted.is_some(),
                        Some("경로만 넣기"),
                        TOO_BIG_NOTICE_TIME,
                    )
                }
                _ => (hintbar::FlashKind::Warn, false, None, IMAGE_NOTICE_TIME),
            };
            let g = ed.hint.flash_with_action(kind, &n.message(), undo, action);
            let w = Rc::downgrade(&ed);
            glib::timeout_add_local_once(time, move || {
                if let Some(ed) = w.upgrade() {
                    ed.hint.end_flash(Some(g));
                }
            });
        }));
        // FILE-4: [경로만 넣기] = 너무 커서 넣지 않은 파일을 경로 참조로.
        let w = Rc::downgrade(self);
        self.hint.flash_action.connect_clicked(move |_| {
            let Some(ed) = w.upgrade() else { return };
            if ed.panel_open.get() {
                ed.flash_warning(PANEL_FILE_NOTICE);
                return;
            }
            let files = std::mem::take(&mut *ed.too_big.borrow_mut());
            crate::logging::log(&format!("경로만 넣기: 파일 {}개", files.len()));
            ed.hint.end_flash(None);
            ed.image_input.insert_paths(files);
            ed.view.grab_focus();
        });
        // 되돌리면(Ctrl+Z) "되돌리기" 알림을 거둔다.
        let w = Rc::downgrade(self);
        self.view.buffer().connect_undo(move |_| {
            if let Some(ed) = w.upgrade()
                && ed.hint.flash_has_undo()
            {
                ed.hint.end_flash(None);
            }
        });
    }

    /// IMG-7: 첫 프레임 뒤, 작업 스레드에서 보관 기간이 지난 이미지를 지운다.
    /// 고정한 기록과 지금 문서, 복구 초안·방금 복구한 기록(`drafts`, D33)이 참조하는 이미지는 남긴다.
    fn start_image_cleanup(&self, drafts: Vec<(Option<std::path::PathBuf>, String)>) {
        let (location, keep, limit) = {
            let c = self.config.borrow();
            (c.image_location, c.image_keep_days, c.history_limit)
        };
        let target = image_input::save_target(location);
        let cache = target.cache.clone();
        let dirs = crate::images::cleanup_dirs(&target);
        if dirs.is_empty() {
            return;
        }
        let history = paths::history_dir(&paths::real_env).map(|d| HistoryStore::new(d, limit));
        let text = self.text();
        let doc_dir = self
            .session
            .borrow()
            .file_path()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .filter(|d| !d.as_os_str().is_empty())
            .or_else(|| std::env::current_dir().ok());
        let home = crate::paths::home(&crate::paths::real_env);
        let extra: Vec<crate::images::ProtectedText> = drafts
            .into_iter()
            .map(|(file, text)| crate::images::ProtectedText {
                text,
                base: file
                    .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                    .filter(|d| !d.as_os_str().is_empty()),
            })
            .collect();
        let spawned = std::thread::Builder::new()
            .name("lmp-image-cleanup".into())
            .spawn(move || {
                let t = Instant::now();
                let protected = crate::images::protected_paths(
                    history.as_ref(),
                    &text,
                    doc_dir.as_deref(),
                    home.as_deref(),
                    &extra,
                );
                let all = crate::images::cleanup_all(
                    &dirs,
                    keep,
                    &protected,
                    std::time::SystemTime::now(),
                );
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                // 캐시 폴더는 예전 문구 그대로 (기존 테스트가 읽음). 프로젝트 폴더는 폴더를 붙여 따로 (IMG-9).
                for (dir, r) in &all {
                    if Some(dir) == cache.as_ref() {
                        crate::logging::log(&format!(
                            "이미지 정리 (보관 {keep}일): {r:?} ({ms:.1}ms)"
                        ));
                    } else {
                        crate::logging::log(&format!(
                            "이미지 정리 (보관 {keep}일, {}): {r:?}",
                            dir.display()
                        ));
                    }
                }
            });
        if let Err(e) = spawned {
            crate::logging::log(&format!("이미지 정리 스레드를 띄우지 못함: {e}"));
        }
    }

    /// WIN-9: 닫을 때 창 크기를 기억한다 (설정에서 켰을 때, 최대화·전체 화면이 아닐 때, 바뀌었을 때만).
    fn remember_size(&self) {
        if !self.config.borrow().remember_size
            || self.window.is_maximized()
            || self.window.is_fullscreen()
        {
            return;
        }
        let (w, h) = self.window.default_size();
        crate::logging::log(&format!(
            "닫을 때 창 크기: 기본 크기 {w}x{h}, 위젯 {}x{}",
            self.window.width(),
            self.window.height()
        ));
        if w <= 0 || h <= 0 || (w, h) == self.opened_size {
            return;
        }
        if let Some(p) = remembered_size_file() {
            let r = storage::write_window_size(&p, w, h);
            crate::logging::log(&format!("창 크기 기억 {w}x{h}: {r:?}"));
        }
    }

    /// EXIT-6: SIGTERM/SIGINT/SIGHUP → 저장 후 종료.
    fn attach_signals(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        platform::on_exit_signals(move |sig| {
            crate::logging::log(&format!("신호 {sig} 받음"));
            if let Some(ed) = w.upgrade() {
                ed.request_close(CloseRequest::Signal);
            }
        });
    }

    fn attach_first_frame_timer(self: &Rc<Self>, started: Instant) {
        if !crate::logging::enabled() {
            return;
        }
        self.window.connect_map(move |w| {
            let Some(clock) = w.frame_clock() else { return };
            let id: Rc<RefCell<Option<glib::SignalHandlerId>>> = Rc::new(RefCell::new(None));
            let id2 = id.clone();
            let clock2 = clock.clone();
            *id.borrow_mut() = Some(clock.connect_after_paint(move |_| {
                let since_main = started.elapsed();
                let since_exec = crate::platform::process::since_start_ms();
                crate::logging::log(&format!(
                    "첫 프레임: main 이후 {:.1}ms, exec 이후 {}",
                    since_main.as_secs_f64() * 1000.0,
                    since_exec
                        .map(|v| format!("{v}ms (10ms 단위)"))
                        .unwrap_or_else(|| "?".into())
                ));
                if let Some(h) = id2.borrow_mut().take() {
                    clock2.disconnect(h);
                }
            }));
        });
    }

    /// NFR-3 측정 (로그를 켰을 때만): 키를 받은 시각부터 그 뒤 첫 프레임을 다 그린 시각까지.
    /// `tests/perf.sh`가 이 로그를 모아 통계를 낸다.
    fn attach_latency_probe(self: &Rc<Self>) {
        if !crate::logging::enabled() {
            return;
        }
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        key.connect_key_pressed(move |_, _, _, _| {
            if let Some(ed) = w.upgrade()
                && ed.key_at.get().is_none()
            {
                ed.key_at.set(Some(Instant::now()));
            }
            glib::Propagation::Proceed
        });
        self.window.add_controller(key);
        let w = Rc::downgrade(self);
        self.window.connect_map(move |win| {
            let Some(clock) = win.frame_clock() else {
                return;
            };
            let w = w.clone();
            clock.connect_after_paint(move |_| {
                if let Some(ed) = w.upgrade()
                    && let Some(t) = ed.key_at.take()
                {
                    crate::logging::log(&format!(
                        "키→프레임: {:.2}ms",
                        t.elapsed().as_secs_f64() * 1000.0
                    ));
                }
            });
        });
    }

    /// 닫기 요청. 조합 중이면 먼저 확정하고 (EXIT-9), 진행 중인 이미지 저장을 최대 2초 기다린다 (D33).
    ///
    /// - 조합 확정: 저장 닫기는 최대 150ms 기다린다. 신호는 기다리지 않는다.
    /// - 이미지 저장: 저장 닫기·신호 모두 최대 2초. 넘으면 저장 닫기(`Ctrl+Enter`·창 닫기)는 닫지 않고 머물며 알리고,
    ///   신호 종료는 그대로 진행하고 빠진 링크를 로그에 남긴다. 버리고 닫기는 기다리지 않는다 (기다리는 중에도 바로).
    /// - 기록 패널이 열린 채 닫으면 패널 때문에 쌓아 둔 이미지 링크를 넣고 저장한다.
    fn request_close(self: &Rc<Self>, req: CloseRequest) {
        if self.finished.get() {
            return;
        }
        if self.busy.get() {
            // 기다리는 중. 신호는 버리지 않는다 (INT-3 ②, EXIT-6): 조합 확정 대기를 끝내고 신호 종료로 처리하게 표시한다.
            // 버리고 닫기는 기다릴 것이 없어 바로 처리한다. 다른 요청은 이미 닫는 중이라 무시한다.
            match req {
                CloseRequest::Signal => {
                    crate::logging::log(
                        "조합 확정 대기 중 신호 (이미지 저장 대기 포함): 조합 대기를 끝내고 신호 종료로",
                    );
                    self.signal_pending.set(true);
                }
                CloseRequest::Discard => {
                    crate::logging::log("닫기 대기 중 버리고 닫기");
                    self.busy.set(false);
                    self.finish(req);
                }
                _ => {}
            }
            return;
        }
        if req == CloseRequest::Discard {
            self.finish(req);
            return;
        }
        // 조합 중인 글자를 입력기에 확정시키고(reset), 확정이 버퍼에 들어올 때까지 잠깐 기다린다.
        // 입력기가 확정하지 않고 지워 버리면 추적해 둔 조합 문자열을 직접 넣는다.
        let mut preedit: Option<(u64, String)> = None;
        if let Some(pending) = self.state.pending().filter(|_| self.view.is_editable()) {
            let commits = self.state.commits.get();
            crate::logging::log(&format!("조합 중 닫기: {pending:?} 확정 시도"));
            self.view.reset_im_context();
            if req == CloseRequest::Signal || req == CloseRequest::Panic {
                // 신호 처리는 조합 확정을 기다리지 않는다.
                self.insert_if_not_committed(commits, &pending);
            } else {
                preedit = Some((commits, pending));
            }
        }
        if req == CloseRequest::Panic || (preedit.is_none() && self.image_input.pending() == 0) {
            self.image_input.flush();
            self.finish(req);
            return;
        }
        if self.image_input.pending() > 0 {
            crate::logging::log(&format!(
                "닫기 {req:?}: 이미지 {}개 저장을 기다림",
                self.image_input.pending()
            ));
        }
        self.busy.set(true);
        let start = Instant::now();
        let preedit = RefCell::new(preedit);
        let w = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(10), move || {
            let Some(ed) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if ed.finished.get() || !ed.busy.get() {
                return glib::ControlFlow::Break; // 그사이 버리고 닫음
            }
            let signal = ed.signal_pending.get();
            let req = if signal { CloseRequest::Signal } else { req };
            {
                let mut p = preedit.borrow_mut();
                if let Some((commits, pending)) = p.as_ref() {
                    // 확정 판정은 입력기가 확정해 넣었는가로 본다 (글 비교가 아니라: 그사이 이미지 링크가 들어올 수 있음).
                    if behavior::committed_since(&ed.state, *commits)
                        || signal
                        || start.elapsed() >= behavior::PREEDIT_COMMIT_WAIT
                    {
                        ed.insert_if_not_committed(*commits, pending);
                        *p = None;
                    } else {
                        return glib::ControlFlow::Continue;
                    }
                }
            }
            let waiting = ed.image_input.pending();
            if waiting > 0 && start.elapsed() < IMAGE_SAVE_WAIT {
                return glib::ControlFlow::Continue;
            }
            ed.busy.set(false);
            if waiting > 0 {
                if req == CloseRequest::Signal {
                    crate::logging::log(&format!(
                        "신호 종료: 이미지 {waiting}개 저장이 {}초 안에 끝나지 않아 그 링크 없이 저장",
                        IMAGE_SAVE_WAIT.as_secs()
                    ));
                } else {
                    crate::logging::log(&format!(
                        "닫기 {req:?}: 이미지 {waiting}개 저장이 끝나지 않아 닫지 않음"
                    ));
                    ed.flash_warning(IMAGE_SAVING_NOTICE);
                    return glib::ControlFlow::Break;
                }
            }
            ed.image_input.flush();
            ed.finish(req);
            glib::ControlFlow::Break
        });
    }

    /// 조합 중 닫을 때: 입력기가 `commits` 뒤로 확정해 넣지 않았으면 조합 문자열을 직접 넣는다.
    fn insert_if_not_committed(&self, commits: u64, pending: &str) {
        behavior::insert_if_not_committed(&self.view, &self.state, commits, pending);
    }

    fn finish(&self, req: CloseRequest) {
        let text = self.text();
        let outcome = match self.session.try_borrow_mut() {
            Ok(mut s) => s.close(req, &text),
            Err(_) => return,
        };
        crate::logging::log(&format!("닫기 {req:?} → {outcome:?}"));
        match outcome {
            CloseOutcome::Exit(code) => {
                // D36: 저장 실패 오류는 다시 시도·닫기 저장이 성공하면 내린다.
                self.hint.clear_error();
                self.remember_size();
                self.exit.set(code);
                self.finished.set(true);
                self.window.close();
                self.app.quit();
            }
            CloseOutcome::Stay { message } => {
                // EXIT-10: 창을 닫지 않는다.
                self.hint.show_error(&message, true);
                // D31: 되돌리기에도 실패했으면 경고도 걸어 둔다 (오류 문장에도 들어 있음).
                if self.session.borrow().original_damaged() {
                    self.hint.remove_warning(crate::session::DAMAGED_WARNING);
                    self.hint.add_warning(crate::session::DAMAGED_WARNING);
                }
            }
        }
    }
}

struct TopbarButtons {
    find: gtk::Button,
    table: gtk::Button,
    close: gtk::Button,
    settings: gtk::Button,
    history: gtk::Button,
    image: gtk::Button,
    file: gtk::Button,
}

/// 찾기 버튼 툴팁 (EDIT-9): 열려 있으면 "찾기 닫기".
fn find_tip(open: bool) -> String {
    crate::shortcut::shown(if open {
        "찾기 닫기 (Ctrl+F)"
    } else {
        "찾기 (Ctrl+F)"
    })
}

/// `Ctrl+F`(찾기)·`Ctrl+H`(찾아 바꾸기)이면 그 모드 (EDIT-9). 설정의 동작 단축키가 먼저다 (D55).
fn find_mode(pressed: &crate::shortcut::Shortcut) -> Option<find::Mode> {
    use crate::shortcut::{FIND, REPLACE, Shortcut};
    if Shortcut::parse(FIND).is_ok_and(|s| &s == pressed) {
        Some(find::Mode::Find)
    } else if Shortcut::parse(REPLACE).is_ok_and(|s| &s == pressed) {
        Some(find::Mode::Replace)
    } else {
        None
    }
}

/// 파일 넣기 버튼 툴팁 (FILE-1·3): 단축키와 Shift로 바뀌는 방식.
fn file_tip(cfg: &Config) -> String {
    format!(
        "파일 삽입 ({}, Shift: {}) · 끌어다 놓기·붙여넣기도 됩니다",
        cfg.shortcuts.insert_file.label(),
        cfg.file_insert.flipped(true).label()
    )
}

/// 줄 높이 1.55 근사 (14px 글자에서 1/1/2px, 글자 크기 설정에 비례). 편집 영역과 기록 미리 보기가 쓴다.
fn set_line_spacing(view: &gtk::TextView) {
    let (line_gap, wrap_gap) = theme::fonts().line_spacing();
    view.set_pixels_above_lines(line_gap);
    view.set_pixels_below_lines(line_gap);
    view.set_pixels_inside_wrap(wrap_gap);
}

/// 기록 버튼 툴팁 (WIN-7): 열려 있으면 "기록 닫기".
fn history_tip(open: bool, shortcut: &str) -> String {
    if open {
        format!("기록 닫기 ({shortcut})")
    } else {
        format!("기록 열기 ({shortcut})")
    }
}

/// [명령 복사]: 클립보드에 지금 정보 상태의 명령(WIN-11 gsettings, UPD-5 `lmp update`)을 넣고
/// 잠깐 "복사했어요"로 바꾼다.
fn buttons_copy(ed: &Rc<Editor>) {
    let w = Rc::downgrade(ed);
    ed.hint.copy.connect_clicked(move |b| {
        // 명령이 없는 정보 상태(외부 링크 설치의 업데이트 알림, D47)에서는 아무것도 복사하지 않는다.
        // (버튼은 그때 숨겨져 있어 눌릴 수 없다. 눌렸다면 로그로 알 수 있게 남긴다.)
        let Some(cmd) = w.upgrade().and_then(|ed| ed.hint.info_command()) else {
            crate::logging::log("명령 복사: 복사할 명령이 없음");
            return;
        };
        b.clipboard().set_text(&cmd);
        crate::logging::log("명령을 클립보드에 복사함");
        b.set_label("복사했어요");
        let b = b.downgrade();
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            if let Some(b) = b.upgrade() {
                b.set_label("명령 복사");
            }
        });
    });
}

fn remembered_size_file() -> Option<std::path::PathBuf> {
    paths::state_dir(&paths::real_env).map(|d| d.join(storage::WINDOW_SIZE_FILE))
}

fn bar_button(icon: Icon, tooltip: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.set_child(Some(&icons::widget(icon)));
    b.add_css_class("lmp-barbtn");
    b.set_tooltip_text(Some(tooltip));
    b.set_valign(gtk::Align::Center);
    b.set_focus_on_click(false);
    b.set_can_focus(false);
    b.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    b
}

/// 상단 바 (WIN-7): 앱 아이콘 · "Let Me Prompt" · 파일 이름 · 찾기/표/파일/이미지/기록/설정 · ✕.
/// 파일 넣기 버튼(FILE-1)은 이미지 버튼 왼쪽에, 표 넣기 버튼(TBL-6)은 그 왼쪽에, 찾기 버튼(EDIT-9)은 맨 왼쪽에 둔다
/// (오른쪽 버튼들의 자리가 그대로).
/// `GtkWindowHandle`로 감싸 드래그 이동을 GTK에 맡긴다 (WIN-6).
fn build_topbar(
    file_name: &str,
    history_tip: &str,
    file_tip: &str,
) -> (gtk::WindowHandle, TopbarButtons) {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bar.add_css_class("lmp-topbar");

    bar.append(&icons::widget(Icon::App));
    let name = gtk::Label::new(Some("Let Me Prompt"));
    name.add_css_class("lmp-appname");
    bar.append(&name);
    let file = gtk::Label::new(Some(file_name));
    file.add_css_class("lmp-filename");
    file.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    file.set_hexpand(true);
    file.set_xalign(0.0);
    file.set_tooltip_text(Some(file_name));
    bar.append(&file);

    let find = bar_button(Icon::Find, &find_tip(false));
    bar.append(&find);
    let table = bar_button(Icon::Table, "표 삽입 (열·행 수를 골라 빈 표)");
    bar.append(&table);
    let file = bar_button(Icon::File, file_tip);
    bar.append(&file);
    let image = bar_button(Icon::Image, "이미지 삽입 (붙여넣기·끌어다 놓기도 됩니다)");
    bar.append(&image);
    let history = bar_button(Icon::History, history_tip);
    bar.append(&history);
    let settings = bar_button(Icon::Settings, "설정 열기");
    bar.append(&settings);
    let close = bar_button(Icon::Close, "저장하고 닫기");
    close.add_css_class("lmp-close");
    bar.append(&close);

    let handle = gtk::WindowHandle::new();
    // GTK 기본 테마는 `.titlebar`(set_titlebar가 붙임)에 머리 막대 규칙(min-height 46px, 테두리·그림자)을 준다.
    // 이 클래스로 그것을 지워 바 높이를 시안대로 34px로 둔다 (theme.rs `.lmp-titlebar`).
    handle.add_css_class("lmp-titlebar");
    handle.set_child(Some(&bar));
    (
        handle,
        TopbarButtons {
            find,
            table,
            close,
            settings,
            history,
            image,
            file,
        },
    )
}

/// 테마가 바뀌면 아이콘을 다시 그리게 모든 하위 위젯을 모은다.
fn queue_children(root: &impl IsA<gtk::Widget>) -> Vec<gtk::Widget> {
    let mut out = Vec::new();
    let mut stack = vec![root.clone().upcast::<gtk::Widget>()];
    while let Some(w) = stack.pop() {
        let mut c = w.first_child();
        while let Some(ch) = c {
            c = ch.next_sibling();
            stack.push(ch.clone());
            out.push(ch);
        }
    }
    if let Some(tb) = root
        .as_ref()
        .downcast_ref::<gtk::Window>()
        .and_then(|w| w.titlebar())
    {
        out.extend(queue_children(&tb));
        out.push(tb);
    }
    out
}

/// 통합 테스트용 패닉 장치: 환경 변수 `LMP_TEST_PANIC`이 있을 때만 `F12`가 패닉을 일으킨다.
/// 없으면 아무 일도 하지 않는다 (릴리스 빌드 포함).
fn test_panic_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LMP_TEST_PANIC").is_some())
}

/// NFR-8: 패닉이 나면 가능한 한 저장한다. 원래 파일에 저장하고 기록에도 남긴다.
///
/// 패닉은 대개 GTK 콜백(C 함수 경계) 안에서 나므로 풀려 나가지 못하고 abort(종료 코드 134)된다.
/// 그래서 저장을 시도했으면 훅에서 바로 `process::exit`로 끝낸다. 종료 코드는 신호 종료와 같은 규칙
/// (INT-3): 원본 저장 성공 0, 저장 실패 2 (내용은 기록에), 시작할 때 파일을 못 읽은 상태 1.
/// 저장을 시도하지 못한 경우(편집기가 아직 없음, 이미 종료 중, 상태를 빌릴 수 없음)는 기본 동작 그대로다.
fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        crate::logging::log(&format!("패닉: {info}"));
        let outcome = EDITOR.with(|e| {
            let slot = e.try_borrow().ok()?;
            let ed = slot.as_ref()?;
            if ed.finished.get() {
                return None;
            }
            let b = ed.view.buffer();
            let text = b.text(&b.start_iter(), &b.end_iter(), true).to_string();
            let mut s = ed.session.try_borrow_mut().ok()?;
            ed.finished.set(true);
            let r = s.close(CloseRequest::Panic, &text);
            crate::logging::log(&format!("비상 저장: {r:?}"));
            Some(r)
        });
        match outcome {
            Some(r) => {
                let code = match r {
                    CloseOutcome::Exit(c) => c,
                    // 패닉 저장은 머무르지 않는다 (Session::close는 Save만 Stay를 준다).
                    _ => crate::exit_code::SIGNAL_SAVE_FAILED,
                };
                crate::logging::log(&format!("패닉 뒤 종료 (종료 코드 {code})"));
                std::process::exit(code);
            }
            None => default(info),
        }
    }));
}
