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
mod hintbar;
mod icons;
mod preview;
mod textview;

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use crate::args::Args;
use crate::history::{DEFAULT_LIMIT, HistoryStore};
use crate::paths;
use crate::session::{CloseOutcome, CloseRequest, Session};
use crate::theme::ThemeChoice;

use self::behavior::EditState;
use self::hintbar::HintBar;
use self::icons::Icon;

/// 조합 중 저장 종료할 때 입력기의 확정을 기다리는 최대 시간 (EXIT-9).
const PREEDIT_COMMIT_WAIT: Duration = Duration::from_millis(150);
/// 시스템 테마(포털) 응답을 기다려 창 표시를 미루는 최대 시간.
const THEME_WAIT: Duration = Duration::from_millis(50);

pub fn run(args: Args, saved_stdout: Option<File>, started: Instant) -> i32 {
    glib::set_prgname(Some("lmp"));
    glib::set_application_name("Let Me Prompt");

    let history = paths::history_dir(&paths::real_env).map(|d| HistoryStore::new(d, DEFAULT_LIMIT));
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
    if let Some(m) = session.borrow().load_error_message() {
        crate::logging::log(&m);
    }

    // 시스템 테마 조회를 GTK 초기화와 겹치려고 가장 먼저 보낸다 (응답은 메인 루프에서 받음).
    let theme = args.theme.unwrap_or(ThemeChoice::System);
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
    /// 성능 측정 (로그를 켰을 때만): 마지막 키 입력 시각. 다음 프레임을 그린 뒤 지연을 로그에 남긴다 (NFR-3).
    key_at: Cell<Option<Instant>>,
}

thread_local! {
    /// 프로세스에 하나뿐인 편집 창. 모든 콜백은 약한 참조만 가지므로 여기서 살려 둔다.
    /// 패닉 때 비상 저장(NFR-8)도 이것을 쓴다.
    static EDITOR: RefCell<Option<Rc<Editor>>> = const { RefCell::new(None) };
}

impl Editor {
    fn build(
        app: &gtk::Application,
        session: Rc<RefCell<Session>>,
        exit: Rc<Cell<i32>>,
        theme: ThemeChoice,
        portal: Option<Rc<appearance::PortalWatch>>,
        started: Instant,
    ) -> Rc<Self> {
        let display = gdk::Display::default().expect("디스플레이 없음");
        let appearance = appearance::Appearance::install(&display);
        appearance.start(theme, portal);

        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Let Me Prompt")
            .default_width(600)
            .default_height(320)
            .build();
        window.add_css_class("lmp");
        // WIN-8: .desktop 파일(lmp.desktop)이 설치되어 있으면 그 아이콘을 쓴다.
        window.set_icon_name(Some("lmp"));
        // §6.2, D7: Wayland에서는 위치·부모 창을 지정하지 않는다. (X11 배치는 다음 단계)

        let (topbar, buttons) = build_topbar(&session.borrow().display_name());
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
        // 줄 높이 1.55 근사 (14px 글자). 정확한 줄 높이는 라이브 프리뷰 태그(1b)에서 맞춘다.
        view.set_pixels_above_lines(1);
        view.set_pixels_below_lines(1);
        view.set_pixels_inside_wrap(2);
        view.set_accepts_tab(true);
        view.set_monospace(false);

        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&view)
            .build();
        scroll.add_css_class("lmp-scroll");

        let hint = HintBar::new();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&scroll);
        root.append(&hint.root);
        window.set_child(Some(&root));

        let state = EditState::new();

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
        let preview = (std::env::var_os("LMP_PREVIEW").is_none_or(|v| v != "off"))
            .then(|| preview::Preview::attach(&lmp_view, &state, mode, appearance.palette()));
        behavior::attach(&view, &state);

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
            key_at: Cell::new(None),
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
        // 이미지·기록·설정 버튼은 다음 단계에서 동작을 붙인다 (IMG-4, HIST-3, SET-2).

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

    /// 단축키 (EXIT-2, EXIT-3, EXIT-4). 캡처 단계라서 입력기보다 먼저 받는다.
    /// `Esc` 단독은 건드리지 않는다: 입력기로 그대로 간다 (EXIT-3).
    fn attach_shortcuts(self: &Rc<Self>) {
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        key.connect_key_pressed(move |_, keyval, _, mods| {
            let Some(ed) = w.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let m = mods
                & (gdk::ModifierType::SHIFT_MASK
                    | gdk::ModifierType::CONTROL_MASK
                    | gdk::ModifierType::ALT_MASK
                    | gdk::ModifierType::SUPER_MASK
                    | gdk::ModifierType::META_MASK);
            match keyval {
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                    if m == gdk::ModifierType::CONTROL_MASK =>
                {
                    ed.request_close(CloseRequest::Save);
                    glib::Propagation::Stop
                }
                gdk::Key::Escape if m == gdk::ModifierType::SHIFT_MASK => {
                    ed.request_close(CloseRequest::Discard);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        self.window.add_controller(key);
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
fn build_topbar(file_name: &str) -> (gtk::WindowHandle, TopbarButtons) {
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

    bar.append(&bar_button(
        Icon::Image,
        "이미지 넣기 (붙여넣기·끌어다 놓기도 됩니다)",
    ));
    bar.append(&bar_button(Icon::History, "기록 열기 (Ctrl+R)"));
    bar.append(&bar_button(Icon::Settings, "설정 열기"));
    let close = bar_button(Icon::Close, "저장하고 닫기");
    close.add_css_class("lmp-close");
    bar.append(&close);

    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&bar));
    (handle, TopbarButtons { close })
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
