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
mod hintbar;
mod icons;
mod image_decode;
mod image_input;
mod image_thumbs;
mod keys;
mod launch;
mod preview;
pub mod settings;
mod textview;
mod x11;

use std::cell::{Cell, RefCell};
use std::fs::File;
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
use self::icons::Icon;

/// 조합 중 저장 종료할 때 입력기의 확정을 기다리는 최대 시간 (EXIT-9).
const PREEDIT_COMMIT_WAIT: Duration = Duration::from_millis(150);
/// CFG-4 경고 문장. 이 경고가 뜨는 상황에서는 한글이 네모(□)로 보이므로 읽을 수 있는 영어를 앞에 둔다.
/// 뒤의 한글은 시안 문장 그대로.
const KOREAN_FONT_WARNING: &str = "No Korean font found. Set [appearance] font in config.toml · 한글 글꼴을 찾지 못했어요. 설정 파일에서 글꼴을 지정하세요.";
/// 시스템 테마(포털) 응답을 기다려 창 표시를 미루는 최대 시간.
const THEME_WAIT: Duration = Duration::from_millis(50);
/// 이미지 저장 안내(IMG-6)를 보이는 시간.
const IMAGE_NOTICE_TIME: Duration = Duration::from_secs(4);

pub fn run(
    args: Args,
    loaded: config::Loaded,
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

    let history =
        paths::history_dir(&paths::real_env).map(|d| HistoryStore::new(d, cfg.history_limit));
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
                theme,
                portal.clone(),
                started,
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
    /// 닫기 처리 중 (조합 확정 대기 등). 중복 요청을 무시한다.
    busy: Cell<bool>,
    /// 종료가 정해졌다. 이제 창을 정말 닫는다.
    finished: Cell<bool>,
    appearance: Rc<appearance::Appearance>,
    preview: Option<Rc<preview::Preview>>,
    /// 이미지 붙여넣기·끌어다 놓기·파일 선택 (IMG-1·3·4).
    image_input: Rc<image_input::ImageInput>,
    /// 성능 측정 (로그를 켰을 때만): 마지막 키 입력 시각. 다음 프레임을 그린 뒤 지연을 로그에 남긴다 (NFR-3).
    key_at: Cell<Option<Instant>>,
    config: Config,
    /// 창을 연 크기. 닫을 때 바뀌었으면 기억한다 (WIN-9).
    opened_size: (i32, i32),
}

thread_local! {
    /// 프로세스에 하나뿐인 편집 창. 모든 콜백은 약한 참조만 가지므로 여기서 살려 둔다.
    /// 패닉 때 비상 저장(NFR-8)도 이것을 쓴다.
    static EDITOR: RefCell<Option<Rc<Editor>>> = const { RefCell::new(None) };
}

impl Editor {
    // 시작 때 한 번만 부르는 조립 함수라 인자를 묶을 구조체를 따로 두지 않는다.
    #[allow(clippy::too_many_arguments)]
    fn build(
        app: &gtk::Application,
        session: Rc<RefCell<Session>>,
        exit: Rc<Cell<i32>>,
        theme: ThemeChoice,
        portal: Option<Rc<appearance::PortalWatch>>,
        started: Instant,
        cfg: Config,
        notice: Option<String>,
    ) -> Rc<Self> {
        let display = gdk::Display::default().expect("디스플레이 없음");
        let appearance = appearance::Appearance::install(&display);
        appearance.start(theme, portal);

        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Let Me Prompt")
            .build();
        window.add_css_class("lmp");
        // WIN-8: .desktop 파일(lmp.desktop)이 설치되어 있으면 그 아이콘을 쓴다.
        window.set_icon_name(Some("lmp"));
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
        // §6.2, D7: Wayland에서는 위치·부모 창을 지정하지 않는다 (x11::prepare가 크기만 맞춤).
        let size = x11::prepare(window.upcast_ref(), wanted);
        window.set_default_size(size.0, size.1);
        crate::logging::log(&format!(
            "창 크기 {}x{} (요청 {}x{})",
            size.0, size.1, wanted.0, wanted.1
        ));

        let sc = &cfg.shortcuts;
        let (topbar, buttons) = build_topbar(
            &session.borrow().display_name(),
            &format!("기록 열기 ({})", sc.open_history),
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
        // 줄 높이 1.55 근사 (14px 글자에서 1/1/2px, 글자 크기 설정에 비례).
        let (line_gap, wrap_gap) = theme::fonts().line_spacing();
        view.set_pixels_above_lines(line_gap);
        view.set_pixels_below_lines(line_gap);
        view.set_pixels_inside_wrap(wrap_gap);
        view.set_accepts_tab(true);
        view.set_monospace(false);

        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&view)
            .build();
        scroll.add_css_class("lmp-scroll");

        let hint = HintBar::new();
        hint.set_shortcuts(&sc.save_close.to_string(), &sc.discard_close.to_string());
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&scroll);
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

        // 라이브 프리뷰는 behavior보다 먼저 붙인다 (insert-text 처리 순서, preview.rs 참고).
        let mode = crate::markdown::file_mode(session.borrow().file_path());
        // `LMP_PREVIEW=off`: 라이브 프리뷰 없이 (성능 비교용 디버그 스위치, tests/perf.sh).
        let doc_dir = session
            .borrow()
            .file_path()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .filter(|d| !d.as_os_str().is_empty());
        let preview = (std::env::var_os("LMP_PREVIEW").is_none_or(|v| v != "off")).then(|| {
            preview::Preview::attach(&lmp_view, &state, mode, appearance.palette(), doc_dir)
        });
        behavior::attach(&view, &state);
        let image_input =
            image_input::ImageInput::attach(&view, paths::image_dir(&paths::real_env));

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
            key_at: Cell::new(None),
            config: cfg,
            opened_size: size,
        });
        {
            let w = Rc::downgrade(&ed);
            appearance.connect_changed(move || {
                if let Some(ed) = w.upgrade() {
                    if let Some(p) = &ed.preview {
                        p.set_palette(ed.appearance.palette());
                    }
                    ed.window.queue_draw();
                    for b in queue_children(&ed.window) {
                        b.queue_draw();
                    }
                }
            });
        }

        // 안내 줄 줄 수.
        {
            let w = Rc::downgrade(&ed);
            buffer.connect_changed(move |_| {
                if let Some(ed) = w.upgrade() {
                    ed.update_line_count();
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
        // 기록 버튼은 다음 단계에서 동작을 붙인다 (HIST-3).
        ed.attach_images(&buttons.image);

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
        ed.attach_after_first_frame_checks(notice);

        EDITOR.with(|e| *e.borrow_mut() = Some(ed.clone()));
        install_panic_hook();
        ed
    }

    fn update_line_count(&self) {
        let b = self.view.buffer();
        let n = crate::markdown::line_count_from_buffer(
            b.line_count().max(0) as usize,
            b.end_iter().starts_line(),
        );
        self.hint.set_line_count(n);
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
            match ed.config.shortcuts.action_for(&pressed) {
                Some(Action::SaveClose) => {
                    ed.request_close(CloseRequest::Save);
                    glib::Propagation::Stop
                }
                Some(Action::DiscardClose) => {
                    ed.request_close(CloseRequest::Discard);
                    glib::Propagation::Stop
                }
                Some(Action::OpenHistory) => {
                    // 기록 패널(HIST-3)은 다음 단계. 단축키 자리만 잡아 둔다.
                    crate::logging::log(&format!("{pressed}: 기록 열기 (아직 패널 없음)"));
                    glib::Propagation::Stop
                }
                None => glib::Propagation::Proceed,
            }
        });
        self.window.add_controller(key);
    }

    /// 첫 프레임을 그린 뒤 확인할 것들 (첫 프레임을 늦추지 않게, NFR-2):
    /// 설정 파일 값 오류(경고), 한글 글꼴(CFG-4 경고), GNOME 가운데 배치(WIN-11 정보).
    fn attach_after_first_frame_checks(self: &Rc<Self>, notice: Option<String>) {
        let w = Rc::downgrade(self);
        let notice = RefCell::new(notice);
        self.window.connect_map(move |win| {
            let Some(clock) = win.frame_clock() else {
                return;
            };
            let id: Rc<RefCell<Option<glib::SignalHandlerId>>> = Rc::new(RefCell::new(None));
            let id2 = id.clone();
            let clock2 = clock.clone();
            let w = w.clone();
            let notice = notice.take();
            let notice = RefCell::new(notice);
            *id.borrow_mut() = Some(clock.connect_after_paint(move |_| {
                if let Some(h) = id2.borrow_mut().take() {
                    clock2.disconnect(h);
                }
                let w = w.clone();
                let notice = notice.take();
                glib::idle_add_local_full(glib::Priority::LOW, move || {
                    if let Some(ed) = w.upgrade() {
                        ed.run_checks(notice.clone());
                    }
                    glib::ControlFlow::Break
                });
            }));
        });
    }

    fn run_checks(&self, notice: Option<String>) {
        let t = Instant::now();
        if !checks::has_korean_font(&self.view) {
            self.hint.add_warning(KOREAN_FONT_WARNING);
        }
        if let Some(n) = notice {
            self.hint.add_warning(&n);
        }
        self.start_image_cleanup();
        if checks::should_check_center(&WidgetExt::display(&self.window)) {
            let st = checks::center_new_windows();
            crate::logging::log(&format!("center-new-windows: {st:?}"));
            if st == checks::CenterState::Off {
                self.hint.show_info(
                    "창을 모니터 가운데 띄우려면 아래 설정을 한 번 켜 주세요.",
                    checks::CENTER_COMMAND,
                );
            }
        }
        crate::logging::log(&format!(
            "시작 뒤 확인 {:.1}ms",
            t.elapsed().as_secs_f64() * 1000.0
        ));
    }

    /// 이미지 (IMG-4 버튼, IMG-6 안내 줄). 붙여넣기·끌어다 놓기는 ImageInput이 스스로 붙인다.
    fn attach_images(self: &Rc<Self>, button: &gtk::Button) {
        let w = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            if let Some(ed) = w.upgrade() {
                ed.image_input.choose_files(ed.window.upcast_ref());
            }
        });
        let w = Rc::downgrade(self);
        self.image_input.set_notify(Box::new(move |n| {
            let Some(ed) = w.upgrade() else { return };
            let (kind, undo) = match n {
                image_input::Notice::Inserted { .. } => (hintbar::FlashKind::Done, true),
                _ => (hintbar::FlashKind::Warn, false),
            };
            let g = ed.hint.flash(kind, &n.message(), undo);
            let w = Rc::downgrade(&ed);
            glib::timeout_add_local_once(IMAGE_NOTICE_TIME, move || {
                if let Some(ed) = w.upgrade() {
                    ed.hint.end_flash(Some(g));
                }
            });
        }));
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
    /// 고정한 기록과 지금 문서가 참조하는 이미지는 남긴다.
    fn start_image_cleanup(&self) {
        let Some(dir) = paths::image_dir(&paths::real_env) else {
            return;
        };
        let keep = self.config.image_keep_days;
        let history = paths::history_dir(&paths::real_env)
            .map(|d| HistoryStore::new(d, self.config.history_limit));
        let text = self.text();
        let doc_dir = self
            .session
            .borrow()
            .file_path()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .filter(|d| !d.as_os_str().is_empty())
            .or_else(|| std::env::current_dir().ok());
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute());
        let spawned = std::thread::Builder::new()
            .name("lmp-image-cleanup".into())
            .spawn(move || {
                let t = Instant::now();
                let r = crate::images::cleanup_with_protection(
                    &dir,
                    keep,
                    history.as_ref(),
                    &text,
                    doc_dir.as_deref(),
                    home.as_deref(),
                );
                crate::logging::log(&format!(
                    "이미지 정리 (보관 {keep}일): {r:?} ({:.1}ms)",
                    t.elapsed().as_secs_f64() * 1000.0
                ));
            });
        if let Err(e) = spawned {
            crate::logging::log(&format!("이미지 정리 스레드를 띄우지 못함: {e}"));
        }
    }

    /// WIN-9: 닫을 때 창 크기를 기억한다 (설정에서 켰을 때, 최대화·전체 화면이 아닐 때, 바뀌었을 때만).
    fn remember_size(&self) {
        if !self.config.remember_size || self.window.is_maximized() || self.window.is_fullscreen() {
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
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            let w = Rc::downgrade(self);
            glib_unix::unix_signal_add_local(sig, move || {
                crate::logging::log(&format!("신호 {sig} 받음"));
                if let Some(ed) = w.upgrade() {
                    ed.request_close(CloseRequest::Signal);
                }
                glib::ControlFlow::Continue
            });
        }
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
                let since_exec = since_exec_ms();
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

    /// 닫기 요청. 조합 중이면 먼저 확정한다 (EXIT-9).
    fn request_close(self: &Rc<Self>, req: CloseRequest) {
        if self.finished.get() || self.busy.get() {
            return;
        }
        if req == CloseRequest::Discard || !self.state.composing() || !self.view.is_editable() {
            self.finish(req);
            return;
        }
        // 조합 중인 글자를 입력기에 확정시키고(reset), 확정이 버퍼에 들어올 때까지 잠깐 기다린다.
        // 입력기가 확정하지 않고 지워 버리면 추적해 둔 조합 문자열을 직접 넣는다.
        let pending = self.state.preedit.borrow().clone();
        let before = self.text();
        crate::logging::log(&format!("조합 중 닫기: {pending:?} 확정 시도"));
        self.view.reset_im_context();
        if req == CloseRequest::Signal || req == CloseRequest::Panic {
            // 신호 처리는 기다리지 않는다.
            self.insert_if_not_committed(&before, &pending);
            self.finish(req);
            return;
        }
        self.busy.set(true);
        let start = Instant::now();
        let w = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(10), move || {
            let Some(ed) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let committed = ed.text() != before;
            if (committed && !ed.state.composing()) || start.elapsed() >= PREEDIT_COMMIT_WAIT {
                ed.insert_if_not_committed(&before, &pending);
                ed.busy.set(false);
                ed.finish(req);
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    fn insert_if_not_committed(&self, before: &str, pending: &str) {
        if !pending.is_empty() && self.text() == before {
            crate::logging::log("입력기가 확정하지 않아 조합 문자열을 직접 넣음");
            let b = self.view.buffer();
            b.insert_at_cursor(pending);
        }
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
                self.remember_size();
                self.exit.set(code);
                self.finished.set(true);
                self.window.close();
                self.app.quit();
            }
            CloseOutcome::Stay { message } => {
                // EXIT-10: 창을 닫지 않는다.
                self.hint.show_error(&message, true);
            }
        }
    }
}

struct TopbarButtons {
    close: gtk::Button,
    settings: gtk::Button,
    image: gtk::Button,
}

/// [명령 복사]: 클립보드에 명령을 넣고 잠깐 "복사했어요"로 바꾼다 (WIN-11).
fn buttons_copy(ed: &Rc<Editor>) {
    ed.hint.copy.connect_clicked(|b| {
        b.clipboard().set_text(checks::CENTER_COMMAND);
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

/// 상단 바 (WIN-7): 앱 아이콘 · "Let Me Prompt" · 파일 이름 · 이미지/기록/설정 · ✕.
/// `GtkWindowHandle`로 감싸 드래그 이동을 GTK에 맡긴다 (WIN-6).
fn build_topbar(file_name: &str, history_tip: &str) -> (gtk::WindowHandle, TopbarButtons) {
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

    let image = bar_button(Icon::Image, "이미지 넣기 (붙여넣기·끌어다 놓기도 됩니다)");
    bar.append(&image);
    bar.append(&bar_button(Icon::History, history_tip));
    let settings = bar_button(Icon::Settings, "설정 열기");
    bar.append(&settings);
    let close = bar_button(Icon::Close, "저장하고 닫기");
    close.add_css_class("lmp-close");
    bar.append(&close);

    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&bar));
    (
        handle,
        TopbarButtons {
            close,
            settings,
            image,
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

/// 프로세스가 exec된 뒤 지난 시간 (ms, /proc 기준 10ms 단위).
fn since_exec_ms() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let after = &stat[stat.rfind(')')? + 2..];
    let start_ticks: u64 = after.split_whitespace().nth(19)?.parse().ok()?;
    let uptime: f64 = std::fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    // SAFETY: sysconf는 부작용 없는 조회.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if hz <= 0 {
        return None;
    }
    let start = start_ticks as f64 / hz as f64;
    Some(((uptime - start) * 1000.0).max(0.0) as u64)
}

/// NFR-8: 패닉이 나면 가능한 한 저장한다. 원래 파일에 저장하고 기록에도 남긴다.
fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        crate::logging::log(&format!("패닉: {info}"));
        EDITOR.with(|e| {
            if let Ok(slot) = e.try_borrow()
                && let Some(ed) = slot.as_ref()
                && !ed.finished.get()
            {
                let b = ed.view.buffer();
                let text = b.text(&b.start_iter(), &b.end_iter(), true).to_string();
                if let Ok(mut s) = ed.session.try_borrow_mut() {
                    let r = s.close(CloseRequest::Panic, &text);
                    crate::logging::log(&format!("비상 저장: {r:?}"));
                }
            }
        });
        default(info);
    }));
}
