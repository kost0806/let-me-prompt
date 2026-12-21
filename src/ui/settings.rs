//! 설정 창 (SET-1~8). `lmp --settings`로 따로 뜨는 프로세스다 (D12).
//!
//! - 시안 SettingsGeneral/Edit/Storage: 600×580, 상단 바 46px 가운데에 [일반|편집|보관] 전환 버튼,
//!   목록 상자(모서리 10px, 행 50px 이상), 하단에 설정 파일 경로 + [파일 열기] + "바꾼 내용은 바로 저장됩니다".
//! - 값을 바꾸면 바로 `config::write_field`로 그 키 하나만 쓴다 (SET-3: 주석·순서 보존, 적용 버튼 없음).
//! - 이 창의 테마는 바로 바뀐다. 열린 편집 창은 설정 파일을 지켜보다 다시 읽어 바로 반영한다 (SET-7, `ui::Editor::watch_config`).
//! - 위치는 편집 창과 같은 규칙 (SET-8, X11이면 포인터가 있는 모니터 가운데).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gio, glib, pango};

use super::appearance::{self, Appearance};
use super::checks::{self, CenterState};
use super::icons::{self, Icon};
use super::{keys, launch, placement};
use crate::args::Args;
use crate::config::{self, Config, Field, Indent, Loaded};
use crate::paths;
use crate::shortcut::Action;
use crate::storage;
use crate::theme::{self, ThemeChoice};

const WIDTH: i32 = 600;
const HEIGHT: i32 = 580;
const SAVED_NOTE: &str = "바꾼 내용은 바로 저장됩니다";
const KEEP_DAYS_CHOICES: [u32; 5] = [1, 3, 7, 14, 30];
/// 파일 넣기 크기 한도 고르기 (FILE-4, 바이트). 가장 큰 값은 그만큼 넣은 뒤에도 입력이 NFR-3을 지키는 값 (D43 ②,
/// docs/DEV.md 17절 "제한": 512KB·20,000줄을 넣은 뒤 입력 다시 칠하기 p95 11~15ms, 1MB는 16.5ms, 50,000줄은 17~22ms).
const FILE_BYTES_CHOICES: [u64; 4] = [64 * 1024, 128 * 1024, 256 * 1024, 512 * 1024];
/// 파일 넣기 줄 수 한도 고르기 (FILE-4).
const FILE_LINES_CHOICES: [u64; 5] = [1_000, 2_000, 5_000, 10_000, 20_000];

pub fn run(args: Args, loaded: Loaded, path: Option<PathBuf>) -> i32 {
    // 설정 창은 하나만: 이미 떠 있으면 그 창을 앞으로 올려 달라고 알리고 바로 끝난다 (GTK 초기화 전).
    // 활성화 토큰(Wayland)은 떠 있는 창에 넘겨 포커스를 받게 한다.
    let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    let server = match crate::single::runtime_dir(&paths::real_env)
        .ok_or_else(|| std::io::Error::other("폴더 없음"))
        .and_then(|d| crate::single::claim(&d, token.as_deref()))
    {
        Ok(crate::single::Claim::Forwarded) => {
            crate::logging::log("설정 창이 이미 떠 있음: 앞으로 올려 달라고 알리고 끝냄");
            return crate::exit_code::OK;
        }
        Ok(crate::single::Claim::Owner(s)) => Some(Rc::new(s)),
        Err(e) => {
            // 알릴 수 없으면 그냥 띄운다 (창이 안 뜨는 것보다 낫다).
            crate::logging::log(&format!("설정 창 하나만 확인 실패, 그냥 띄움: {e}"));
            None
        }
    };
    glib::set_prgname(Some("lmp"));
    glib::set_application_name("Let Me Prompt");
    let cfg = loaded.config.clone();
    theme::set_fonts(theme::Fonts::new(None, None, 14));
    let theme_choice = args.theme.unwrap_or(cfg.theme);
    let portal = appearance::PortalWatch::start();

    let app = gtk::Application::builder()
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let server_at_exit = server.clone();
    app.connect_activate(move |app| {
        let s = SettingsWindow::build(
            app,
            loaded.clone(),
            path.clone(),
            theme_choice,
            portal.clone(),
        );
        let w = Rc::downgrade(&s);
        s.appearance
            .when_settled(Duration::from_millis(50), move || {
                if let Some(s) = w.upgrade() {
                    s.window.present();
                }
            });
        if let Some(server) = server.clone() {
            listen_present(&s.window, server);
        }
        // 신호로 끝날 때도 정상 종료 길로 (소켓 파일을 지우도록).
        let app = app.downgrade();
        super::platform::on_exit_signals(move |sig| {
            crate::logging::log(&format!("설정 창: 신호 {sig} 받음, 닫음"));
            if let Some(app) = app.upgrade() {
                app.quit();
            }
        });
        // 창이 닫힐 때까지 살려 둔다.
        let keep = RefCell::new(Some(s.clone()));
        s.window.connect_destroy(move |_| {
            keep.borrow_mut().take();
        });
    });
    app.run_with_args(&["lmp"]);
    if let Some(s) = server_at_exit {
        s.remove_socket();
    }
    crate::exit_code::OK
}

/// 다른 `lmp --settings`가 보낸 "앞으로 올려 줘" 요청을 받는다.
fn listen_present(window: &gtk::ApplicationWindow, server: Rc<crate::single::Server>) {
    let w = window.downgrade();
    let s = server.clone();
    super::platform::watch_incoming(server.listener(), move || {
        for req in s.accept() {
            crate::logging::log(&format!(
                "설정 창 앞으로 올리기 요청 (토큰 {})",
                req.token.is_some()
            ));
            if let Some(win) = w.upgrade() {
                if let Some(t) = &req.token
                    && super::platform::is_wayland(&WidgetExt::display(&win))
                {
                    // Wayland: 받은 활성화 토큰으로 포커스를 요청한다 (xdg-activation).
                    win.set_startup_id(t);
                }
                win.present();
            }
        }
    });
}

struct SettingsWindow {
    window: gtk::ApplicationWindow,
    appearance: Rc<Appearance>,
    path: Option<PathBuf>,
    cfg: RefCell<Config>,
    status: gtk::Label,
    /// 단축키 캡처 중인 동작 (SET-5).
    capturing: Cell<Option<Action>>,
    shortcut_rows: RefCell<Vec<ShortcutRow>>,
    usage_label: gtk::Label,
    history_dir: Option<PathBuf>,
    image_dir: Option<PathBuf>,
    body_fonts: gtk::StringList,
    body_names: RefCell<Vec<Option<String>>>,
    body_drop: gtk::DropDown,
    mono_fonts: gtk::StringList,
    mono_names: RefCell<Vec<Option<String>>>,
    mono_drop: gtk::DropDown,
    /// 프로그램이 위젯 값을 바꾸는 중 (저장하지 않게).
    loading: Cell<bool>,
}

struct ShortcutRow {
    action: Action,
    row: gtk::Box,
    kbd: gtk::Label,
    prompt: gtk::Label,
    button: gtk::Button,
}

// ---- 위젯 도우미 -------------------------------------------------------------

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l
}

/// 목록 상자의 한 줄: 왼쪽 제목·설명, 오른쪽 조작 위젯.
fn row(title: &str, subtitle: Option<&gtk::Widget>, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let r = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    r.add_css_class("lmp-row");
    let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let t = label(title, "lmp-row-title");
    text.append(&t);
    if let Some(s) = subtitle {
        text.append(s);
    }
    r.append(&text);
    let c = control.as_ref();
    c.set_valign(gtk::Align::Center);
    r.append(c);
    r
}

fn sub(text: &str) -> gtk::Widget {
    let l = label(text, "lmp-row-sub");
    l.set_ellipsize(pango::EllipsizeMode::End);
    l.upcast()
}

fn sub_code(text: &str) -> gtk::Widget {
    let l = label(text, "lmp-row-sub");
    l.add_css_class("lmp-code");
    l.set_ellipsize(pango::EllipsizeMode::Middle);
    l.upcast()
}

/// 제목 + 목록 상자. 둘째 줄부터 위에 구분선.
fn section(heading: &str, rows: &[gtk::Box]) -> gtk::Box {
    let s = gtk::Box::new(gtk::Orientation::Vertical, 8);
    s.append(&label(heading, "lmp-set-heading"));
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list.add_css_class("lmp-list");
    list.set_overflow(gtk::Overflow::Hidden);
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            r.add_css_class("lmp-row-sep");
        }
        list.append(r);
    }
    s.append(&list);
    s
}

fn ctl_button(text: &str) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.add_css_class("lmp-ctl");
    b.set_valign(gtk::Align::Center);
    b
}

fn icon_button(icon: Icon, tip: &str) -> gtk::Button {
    let b = gtk::Button::new();
    b.set_child(Some(&icons::widget(icon)));
    b.add_css_class("lmp-ctl");
    b.add_css_class("lmp-step");
    b.set_tooltip_text(Some(tip));
    b.update_property(&[gtk::accessible::Property::Label(tip)]);
    b
}

/// − 값 + 조작.
fn stepper(
    value: &str,
    dec_tip: &str,
    inc_tip: &str,
) -> (gtk::Box, gtk::Button, gtk::Label, gtk::Button) {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let dec = icon_button(Icon::Minus, dec_tip);
    let inc = icon_button(Icon::Plus, inc_tip);
    let v = gtk::Label::new(Some(value));
    v.add_css_class("lmp-step-value");
    b.append(&dec);
    b.append(&v);
    b.append(&inc);
    (b, dec, v, inc)
}

/// 세그먼트 버튼 (서로 배타적인 토글 버튼).
fn segmented(labels: &[&str], class: &str) -> (gtk::Box, Vec<gtk::ToggleButton>) {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    b.add_css_class(class);
    let mut buttons: Vec<gtk::ToggleButton> = Vec::new();
    for l in labels {
        let t = gtk::ToggleButton::with_label(l);
        t.set_focus_on_click(false);
        if let Some(first) = buttons.first() {
            t.set_group(Some(first));
        }
        b.append(&t);
        buttons.push(t);
    }
    (b, buttons)
}

/// 글꼴 고르기: 목록이 길어서 이름으로 찾을 수 있다.
fn font_dropdown() -> (gtk::DropDown, gtk::StringList) {
    let (d, model) = dropdown(&[]);
    d.set_expression(Some(&gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        None::<&gtk::Expression>,
        "string",
    )));
    d.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
    d.set_enable_search(true);
    (d, model)
}

fn dropdown(items: &[&str]) -> (gtk::DropDown, gtk::StringList) {
    let model = gtk::StringList::new(items);
    let d = gtk::DropDown::new(Some(model.clone()), None::<gtk::Expression>);
    d.set_valign(gtk::Align::Center);
    (d, model)
}

fn switch(on: bool) -> gtk::Switch {
    let s = gtk::Switch::new();
    s.set_active(on);
    s.set_valign(gtk::Align::Center);
    s
}

fn num_entry(v: i32, tip: &str) -> gtk::Entry {
    let e = gtk::Entry::new();
    e.add_css_class("lmp-num");
    e.set_text(&v.to_string());
    e.set_width_chars(5);
    e.set_max_width_chars(5);
    e.set_input_purpose(gtk::InputPurpose::Digits);
    e.set_tooltip_text(Some(tip));
    e.update_property(&[gtk::accessible::Property::Label(tip)]);
    e
}

fn history_step(v: usize, up: bool) -> usize {
    let step = if (up && v >= 100) || (!up && v > 100) {
        50
    } else {
        10
    };
    let n = if up { v + step } else { v.saturating_sub(step) };
    n.clamp(config::HISTORY_LIMIT_MIN, config::HISTORY_LIMIT_MAX)
}

impl SettingsWindow {
    fn build(
        app: &gtk::Application,
        loaded: Loaded,
        path: Option<PathBuf>,
        theme_choice: ThemeChoice,
        portal: Option<Rc<appearance::PortalWatch>>,
    ) -> Rc<Self> {
        let display = gtk::gdk::Display::default().expect("디스플레이 없음");
        let appearance = Appearance::install(&display);
        appearance.start(theme_choice, portal);
        let cfg = loaded.config.clone();

        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Let Me Prompt 설정")
            .build();
        window.add_css_class("lmp-settings");
        window.set_icon_name(Some("lmp"));
        super::platform::attach(app, &window);
        let size = placement::prepare(window.upcast_ref(), (WIDTH, HEIGHT));
        window.set_default_size(size.0, size.1);

        let env = paths::real_env;
        let history_dir = paths::history_dir(&env);
        let image_dir = paths::image_dir(&env);

        let status = label(SAVED_NOTE, "lmp-footer");
        let usage_label = label("", "lmp-row-sub");
        usage_label.set_ellipsize(pango::EllipsizeMode::End);

        let (body_drop, body_fonts) = font_dropdown();
        let (mono_drop, mono_fonts) = font_dropdown();

        let s = Rc::new(SettingsWindow {
            window: window.clone(),
            appearance,
            path,
            cfg: RefCell::new(cfg),
            status,
            capturing: Cell::new(None),
            shortcut_rows: RefCell::new(Vec::new()),
            usage_label,
            history_dir,
            image_dir,
            body_fonts,
            body_names: RefCell::new(Vec::new()),
            body_drop,
            mono_fonts,
            mono_names: RefCell::new(Vec::new()),
            mono_drop,
            loading: Cell::new(true),
        });

        // 상단 바: [아이콘 설정] [일반|편집|보관] [✕]
        let bar = gtk::CenterBox::new();
        bar.add_css_class("lmp-set-bar");
        let start = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        start.append(&icons::widget(Icon::App));
        start.append(&label("설정", "lmp-set-title"));
        bar.set_start_widget(Some(&start));
        let (nav, nav_buttons) = segmented(&["일반", "편집", "보관"], "lmp-nav");
        nav.set_valign(gtk::Align::Center);
        bar.set_center_widget(Some(&nav));
        let close = gtk::Button::new();
        close.set_child(Some(&icons::widget(Icon::Close)));
        close.add_css_class("lmp-set-close");
        close.set_tooltip_text(Some("설정 닫기"));
        close.update_property(&[gtk::accessible::Property::Label("설정 닫기")]);
        close.set_valign(gtk::Align::Center);
        close.set_focus_on_click(false);
        {
            let w = window.downgrade();
            close.connect_clicked(move |_| {
                if let Some(w) = w.upgrade() {
                    w.close();
                }
            });
        }
        bar.set_end_widget(Some(&close));
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&bar));
        window.set_titlebar(Some(&handle));

        let stack = gtk::Stack::new();
        stack.set_vexpand(true);
        stack.set_transition_type(gtk::StackTransitionType::None);
        stack.set_vhomogeneous(false);
        stack.add_named(&s.general_page(), Some("general"));
        stack.add_named(&s.edit_page(), Some("edit"));
        stack.add_named(&s.storage_page(), Some("storage"));
        for (b, name) in nav_buttons.iter().zip(["general", "edit", "storage"]) {
            let st = stack.downgrade();
            let w = Rc::downgrade(&s);
            b.connect_toggled(move |b| {
                if b.is_active()
                    && let Some(st) = st.upgrade()
                {
                    st.set_visible_child_name(name);
                    if let Some(s) = w.upgrade() {
                        s.end_capture();
                        if name == "storage" {
                            s.refresh_usage();
                        }
                    }
                    crate::logging::log(&format!("설정 페이지: {name}"));
                }
            });
        }
        nav_buttons[0].set_active(true);
        // 테스트·문서용: `LMP_SETTINGS_PAGE=edit|storage`로 처음 페이지를 고른다.
        if let Ok(p) = std::env::var("LMP_SETTINGS_PAGE") {
            match p.as_str() {
                "edit" => nav_buttons[1].set_active(true),
                "storage" => nav_buttons[2].set_active(true),
                _ => {}
            }
        }

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.add_css_class("lmp-set-content");
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&stack)
            .build();
        scroll.set_propagate_natural_height(true);
        content.append(&scroll);
        content.append(&s.footer());
        window.set_child(Some(&content));

        if let Some(e) = &loaded.error {
            s.set_status(
                &format!("설정 파일에 오류가 있어 저장할 수 없어요 ({e})"),
                true,
            );
        } else if let Some(n) = loaded.notice() {
            crate::logging::log(&n);
        }

        s.attach_capture_keys();
        s.loading.set(false);

        // 글꼴 목록은 창을 띄운 뒤 채운다 (글꼴이 많으면 시간이 걸림).
        {
            let w = Rc::downgrade(&s);
            window.connect_map(move |_| {
                let w = w.clone();
                glib::idle_add_local_once(move || {
                    if let Some(s) = w.upgrade() {
                        s.fill_font_lists();
                    }
                });
            });
        }
        s
    }

    fn set_status(&self, text: &str, error: bool) {
        self.status.set_text(text);
        self.status.set_tooltip_text(Some(text));
        if error {
            self.status.add_css_class("lmp-capture-text");
            self.status.add_css_class("lmp-reject");
        } else {
            self.status.remove_css_class("lmp-capture-text");
            self.status.remove_css_class("lmp-reject");
        }
    }

    /// 값 하나를 바꿔 바로 저장한다 (SET-3).
    fn save(&self, field: Field) {
        if self.loading.get() {
            return;
        }
        let Some(path) = &self.path else {
            self.set_status("설정 폴더를 정하지 못해 저장할 수 없어요 (HOME 없음)", true);
            return;
        };
        let value = self.cfg.borrow().value_of(field);
        let (t, k) = field.path();
        match config::write_field(path, field, value.clone()) {
            Ok(()) => {
                crate::logging::log(&format!("설정 저장 {t}.{k} = {value}"));
                self.set_status(SAVED_NOTE, false);
            }
            Err(e) => {
                crate::logging::log(&format!("설정 저장 실패 {t}.{k}: {e}"));
                self.set_status(&format!("저장하지 못했어요: {e}"), true);
            }
        }
    }

    fn update(self: &Rc<Self>, field: Field, f: impl FnOnce(&mut Config)) {
        f(&mut self.cfg.borrow_mut());
        self.save(field);
    }

    // ---- 일반 -----------------------------------------------------------------

    fn general_page(self: &Rc<Self>) -> gtk::Box {
        let cfg = self.cfg.borrow().clone();
        let page = gtk::Box::new(gtk::Orientation::Vertical, 18);

        // 테마
        let (seg, tb) = segmented(&["시스템", "라이트", "다크"], "lmp-seg");
        let choices = [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark];
        for (b, c) in tb.iter().zip(choices) {
            if cfg.theme == c {
                b.set_active(true);
            }
            let w = Rc::downgrade(self);
            b.connect_toggled(move |b| {
                if b.is_active()
                    && let Some(s) = w.upgrade()
                {
                    s.appearance.set_choice(c);
                    s.update(Field::Theme, |cfg| cfg.theme = c);
                }
            });
        }
        let theme_row = row(
            "테마",
            Some(&sub("시스템 설정을 따르거나 직접 고릅니다")),
            &seg,
        );

        // 글꼴 (목록은 창을 띄운 뒤 fill_font_lists가 채운다)
        let body_row = row(
            "본문 글꼴",
            Some(&sub("쓰는 언어의 글자가 들어 있는 글꼴만 목록에 나옵니다")),
            &self.body_drop,
        );
        let mono_row = row(
            "고정폭 글꼴",
            Some(&sub("인라인 코드, 코드 블록, 표 원문에 씁니다")),
            &self.mono_drop,
        );
        self.set_font_models(&[], &[]);
        for (drop, field) in [
            (&self.body_drop, Field::Font),
            (&self.mono_drop, Field::MonoFont),
        ] {
            let w = Rc::downgrade(self);
            drop.connect_selected_notify(move |d| {
                let Some(s) = w.upgrade() else { return };
                if s.loading.get() {
                    return;
                }
                let i = d.selected() as usize;
                let names = if field == Field::Font {
                    s.body_names.borrow().clone()
                } else {
                    s.mono_names.borrow().clone()
                };
                let Some(name) = names.get(i).cloned() else {
                    return;
                };
                s.update(field, |c| {
                    if field == Field::Font {
                        c.font = name;
                    } else {
                        c.mono_font = name;
                    }
                });
            });
        }

        // 글자 크기
        let (st, dec, val, inc) = stepper(
            &format!("{} px", cfg.font_size),
            "글자 크기 줄이기",
            "글자 크기 늘리기",
        );
        for (b, d) in [(&dec, -1i32), (&inc, 1)] {
            let w = Rc::downgrade(self);
            let val = val.clone();
            b.connect_clicked(move |_| {
                let Some(s) = w.upgrade() else { return };
                let cur = s.cfg.borrow().font_size as i32;
                let n = (cur + d).clamp(config::FONT_SIZE_MIN as i32, config::FONT_SIZE_MAX as i32);
                if n != cur {
                    val.set_text(&format!("{n} px"));
                    s.update(Field::FontSize, |c| c.font_size = n as u32);
                }
            });
        }
        let size_row = row(
            "글자 크기",
            Some(&sub("본문 기준이며 제목·코드는 비율대로 바뀝니다")),
            &st,
        );

        // 코드 블록 문법 강조 (SYN-3)
        let syntax = switch(cfg.syntax_highlight);
        syntax.update_property(&[gtk::accessible::Property::Label("코드 블록 문법 강조")]);
        {
            let w = Rc::downgrade(self);
            syntax.connect_active_notify(move |sw| {
                if let Some(s) = w.upgrade() {
                    let on = sw.is_active();
                    s.update(Field::SyntaxHighlight, |c| c.syntax_highlight = on);
                }
            });
        }
        let syntax_row = row(
            "코드 블록 문법 강조",
            Some(&sub("펜스 언어(```rust 등)에 따라 코드에 색을 입힙니다")),
            &syntax,
        );

        // 긴 코드 블록 접기 (MD-14)
        let fold_text = |v: u32| {
            if v == 0 {
                "끔".to_string()
            } else {
                format!("{v}줄")
            }
        };
        let (fst, fdec, fval, finc) = stepper(
            &fold_text(cfg.fold_code_lines),
            "접는 기준 줄이기",
            "접는 기준 늘리기",
        );
        for (b, up) in [(&fdec, false), (&finc, true)] {
            let w = Rc::downgrade(self);
            let val = fval.clone();
            b.connect_clicked(move |_| {
                let Some(s) = w.upgrade() else { return };
                let cur = s.cfg.borrow().fold_code_lines;
                let n = config::fold_code_step(cur, up);
                if n != cur {
                    val.set_text(&fold_text(n));
                    s.update(Field::FoldCodeLines, |c| c.fold_code_lines = n);
                }
            });
        }
        let fold_row = row(
            "긴 코드 블록 접기",
            Some(&sub("이보다 긴 블록은 커서 밖에서 앞 5줄만 보입니다")),
            &fst,
        );

        page.append(&section(
            "모양",
            &[
                theme_row, body_row, mono_row, size_row, syntax_row, fold_row,
            ],
        ));

        // 창 크기
        let wh = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let we = num_entry(cfg.width, "창 너비");
        let he = num_entry(cfg.height, "창 높이");
        let times = gtk::Label::new(Some("×"));
        times.add_css_class("lmp-times");
        wh.append(&we);
        wh.append(&times);
        wh.append(&he);
        for (e, field) in [(&we, Field::Width), (&he, Field::Height)] {
            let (min, max) = if field == Field::Width {
                (config::WIDTH_MIN, config::WIDTH_MAX)
            } else {
                (config::HEIGHT_MIN, config::HEIGHT_MAX)
            };
            let w = Rc::downgrade(self);
            // 칠 때마다 범위 안의 값이면 저장한다. 범위 밖(치는 중인 "6" 등)은 저장하지 않고,
            // 포커스가 떠나면 저장된 값으로 되돌린다.
            e.connect_changed(move |e| {
                let Some(s) = w.upgrade() else { return };
                if let Ok(v) = e.text().trim().parse::<i32>()
                    && (min..=max).contains(&v)
                {
                    s.update(field, |c| {
                        if field == Field::Width {
                            c.width = v
                        } else {
                            c.height = v
                        }
                    });
                }
            });
            let fc = gtk::EventControllerFocus::new();
            let w = Rc::downgrade(self);
            let ew = e.downgrade();
            fc.connect_leave(move |_| {
                let (Some(s), Some(e)) = (w.upgrade(), ew.upgrade()) else {
                    return;
                };
                let c = s.cfg.borrow();
                let v = if field == Field::Width {
                    c.width
                } else {
                    c.height
                };
                if e.text().trim() != v.to_string() {
                    e.set_text(&v.to_string());
                }
            });
            e.add_controller(fc);
        }
        let size_win_row = row(
            "기본 창 크기",
            Some(&sub("논리 픽셀 기준 너비 × 높이")),
            &wh,
        );

        let remember = switch(cfg.remember_size);
        remember.update_property(&[gtk::accessible::Property::Label("마지막 크기 기억")]);
        {
            let w = Rc::downgrade(self);
            remember.connect_active_notify(move |sw| {
                if let Some(s) = w.upgrade() {
                    let on = sw.is_active();
                    s.update(Field::RememberSize, |c| c.remember_size = on);
                }
            });
        }
        let remember_row = row(
            "마지막 크기 기억",
            Some(&sub("창 크기를 바꾸면 다음에도 그 크기로 엽니다")),
            &remember,
        );

        let center_sub = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let pre = label("GNOME ", "lmp-row-sub");
        let code = label("center-new-windows", "lmp-row-sub");
        code.add_css_class("lmp-code");
        let post = label(" 설정 상태", "lmp-row-sub");
        center_sub.append(&pre);
        center_sub.append(&code);
        center_sub.append(&post);
        let center_row = row(
            "모니터 가운데 배치",
            Some(center_sub.upcast_ref()),
            &self.center_status(),
        );
        // 가운데 배치는 맥·윈도우에서는 창을 띄우는 쪽(`placement`)이 알아서 한다: 리눅스에서만 보인다.
        let rows = if cfg!(target_os = "linux") {
            vec![size_win_row, remember_row, center_row]
        } else {
            vec![size_win_row, remember_row]
        };
        page.append(&section("창", &rows));

        // UPD-5: 편집 창의 3시간에 한 번 업데이트 확인.
        let upd = switch(cfg.update_check);
        upd.update_property(&[gtk::accessible::Property::Label("업데이트 확인")]);
        {
            let w = Rc::downgrade(self);
            upd.connect_active_notify(move |sw| {
                if let Some(s) = w.upgrade() {
                    let on = sw.is_active();
                    s.update(Field::UpdateCheck, |c| c.update_check = on);
                }
            });
        }
        let upd_row = row(
            "업데이트 확인",
            Some(&sub(
                "편집 창이 3시간에 한 번 GitHub에서 확인하고 상태 표시줄에 알립니다 (lmp update로 업데이트)",
            )),
            &upd,
        );
        page.append(&section("업데이트", &[upd_row]));
        page
    }

    /// SET-4·WIN-11: `center-new-windows` 상태 표시.
    fn center_status(&self) -> gtk::Box {
        let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let st = checks::center_new_windows();
        crate::logging::log(&format!("설정 창 center-new-windows: {st:?}"));
        match st {
            CenterState::On => {
                let i = icons::widget(Icon::Ok);
                i.add_css_class("lmp-ok-icon");
                b.append(&i);
                b.append(&label("켜져 있음", "lmp-ok"));
            }
            CenterState::Off => {
                let l = label("꺼져 있음", "lmp-unknown");
                b.append(&l);
                let copy = ctl_button("명령 복사");
                copy.set_tooltip_text(Some(checks::CENTER_COMMAND));
                copy.connect_clicked(|b| {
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
                b.append(&copy);
            }
            CenterState::Unknown => {
                let l = label("확인할 수 없음", "lmp-unknown");
                l.set_tooltip_text(Some(
                    "GNOME(Mutter) 설정을 찾지 못했어요. GNOME이 아니면 필요 없는 설정입니다.",
                ));
                b.append(&l);
            }
        }
        b
    }

    fn set_font_models(&self, body: &[String], mono: &[String]) {
        let cfg = self.cfg.borrow().clone();
        let default_body = checks_default_body();
        let fill = |model: &gtk::StringList,
                    names: &RefCell<Vec<Option<String>>>,
                    drop: &gtk::DropDown,
                    first: String,
                    list: &[String],
                    current: &Option<String>| {
            let mut n: Vec<Option<String>> = vec![None];
            let mut labels = vec![first];
            if let Some(c) = current
                && !list.iter().any(|x| x == c)
            {
                n.push(Some(c.clone()));
                labels.push(c.clone());
            }
            for f in list {
                n.push(Some(f.clone()));
                labels.push(f.clone());
            }
            let old = model.n_items();
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            model.splice(0, old, &refs);
            let sel = current
                .as_ref()
                .and_then(|c| n.iter().position(|x| x.as_deref() == Some(c.as_str())))
                .unwrap_or(0);
            *names.borrow_mut() = n;
            drop.set_selected(sel as u32);
        };
        let was = self.loading.replace(true);
        fill(
            &self.body_fonts,
            &self.body_names,
            &self.body_drop,
            match default_body {
                Some(f) => format!("시스템 기본 ({f})"),
                None => "시스템 기본".into(),
            },
            body,
            &cfg.font,
        );
        fill(
            &self.mono_fonts,
            &self.mono_names,
            &self.mono_drop,
            "시스템 기본".into(),
            mono,
            &cfg.mono_font,
        );
        self.loading.set(was);
    }

    /// 본문 글꼴 목록: 사용자 언어의 글자가 들어 있는 글꼴만 (한국어면 `가`·`한`. 그 밖의 언어는 라틴 글자, SET-4·D68).
    /// 고정폭 목록: 고정폭 글꼴 전부.
    fn fill_font_lists(&self) {
        let t = std::time::Instant::now();
        let ctx = self.window.pango_context();
        let Some(map) = ctx.font_map() else { return };
        let samples = crate::locale::user_script().map_or(['a', 'R'], |s| s.samples());
        let mut body = Vec::new();
        let mut mono = Vec::new();
        for fam in map.list_families() {
            let name = fam.name().to_string();
            if matches!(name.as_str(), "Sans" | "Serif" | "Monospace" | "System-ui") {
                continue;
            }
            if fam.is_monospace() {
                mono.push(name.clone());
            }
            let Some(face) = fam.list_faces().into_iter().next() else {
                continue;
            };
            let mut desc = face.describe();
            desc.set_size(12 * pango::SCALE);
            if let Some(font) = ctx.load_font(&desc)
                && samples.iter().all(|&c| font.has_char(c))
                && font
                    .describe()
                    .family()
                    .is_some_and(|f| f.eq_ignore_ascii_case(&name))
            {
                body.push(name);
            }
        }
        body.sort_by_key(|a| a.to_lowercase());
        body.dedup();
        mono.sort_by_key(|a| a.to_lowercase());
        mono.dedup();
        crate::logging::log(&format!(
            "글꼴 목록: 본문 {}개, 고정폭 {}개 ({:.1}ms)",
            body.len(),
            mono.len(),
            t.elapsed().as_secs_f64() * 1000.0
        ));
        self.set_font_models(&body, &mono);
    }

    // ---- 편집 -----------------------------------------------------------------

    fn edit_page(self: &Rc<Self>) -> gtk::Box {
        let cfg = self.cfg.borrow().clone();
        let page = gtk::Box::new(gtk::Orientation::Vertical, 18);

        let list = switch(cfg.list_continuation);
        list.update_property(&[gtk::accessible::Property::Label("리스트 자동 이어쓰기")]);
        {
            let w = Rc::downgrade(self);
            list.connect_active_notify(move |sw| {
                if let Some(s) = w.upgrade() {
                    let on = sw.is_active();
                    s.update(Field::ListContinuation, |c| c.list_continuation = on);
                }
            });
        }
        let list_row = row(
            "리스트 자동 이어쓰기",
            Some(&sub(
                "리스트 항목에서 Enter를 누르면 다음 줄에 글머리표를 넣습니다",
            )),
            &list,
        );

        let labels: Vec<&str> = Indent::ALL.iter().map(|i| i.label()).collect();
        let (indent, _) = dropdown(&labels);
        indent.set_selected(
            Indent::ALL
                .iter()
                .position(|i| *i == cfg.indent)
                .unwrap_or(0) as u32,
        );
        indent.update_property(&[gtk::accessible::Property::Label("Tab 키 들여쓰기 고르기")]);
        {
            let w = Rc::downgrade(self);
            indent.connect_selected_notify(move |d| {
                if let Some(s) = w.upgrade()
                    && let Some(v) = Indent::ALL.get(d.selected() as usize).copied()
                {
                    s.update(Field::Indent, |c| c.indent = v);
                }
            });
        }
        let indent_row = row(
            "Tab 키 들여쓰기",
            Some(&sub("Tab을 누를 때 넣을 문자")),
            &indent,
        );
        // EDIT-10: `@` 뒤 파일 경로 자동 완성.
        let path = switch(cfg.path_complete);
        path.update_property(&[gtk::accessible::Property::Label("@ 파일 경로 자동 완성")]);
        {
            let w = Rc::downgrade(self);
            path.connect_active_notify(move |sw| {
                if let Some(s) = w.upgrade() {
                    let on = sw.is_active();
                    s.update(Field::PathComplete, |c| c.path_complete = on);
                }
            });
        }
        let path_row = row(
            "@ 파일 경로 자동 완성",
            Some(&sub("@ 뒤에 글자를 치면 작업 폴더의 파일 목록을 띄웁니다")),
            &path,
        );
        page.append(&section("편집", &[list_row, indent_row, path_row]));

        // 단축키 (SET-5)
        let mut rows = Vec::new();
        let mut boxes = Vec::new();
        for a in Action::ALL {
            let controls = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            let kbd = gtk::Label::new(Some(&cfg.shortcuts.get(a).label()));
            kbd.add_css_class("lmp-kbd-big");
            kbd.set_valign(gtk::Align::Center);
            let prompt = label("새 단축키를 누르세요…", "lmp-capture-text");
            prompt.set_visible(false);
            prompt.set_wrap(true);
            prompt.set_wrap_mode(pango::WrapMode::WordChar);
            prompt.set_width_chars(30);
            prompt.set_max_width_chars(30);
            prompt.set_lines(2);
            prompt.set_xalign(1.0);
            prompt.set_justify(gtk::Justification::Right);
            let button = ctl_button("변경");
            button.set_focus_on_click(false);
            controls.append(&kbd);
            controls.append(&prompt);
            controls.append(&button);
            let r = row(a.label(), None, &controls);
            {
                let w = Rc::downgrade(self);
                button.connect_clicked(move |_| {
                    if let Some(s) = w.upgrade() {
                        if s.capturing.get() == Some(a) {
                            s.end_capture();
                        } else {
                            s.begin_capture(a);
                        }
                    }
                });
            }
            boxes.push(r.clone());
            rows.push(ShortcutRow {
                action: a,
                row: r,
                kbd,
                prompt,
                button,
            });
        }
        *self.shortcut_rows.borrow_mut() = rows;
        let sec = section("단축키", &boxes);
        let note = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let n1 = label("다른 동작과 겹치는 조합은 쓸 수 없습니다. ", "lmp-note");
        let esc = gtk::Label::new(Some("Esc"));
        esc.add_css_class("lmp-kbd");
        let n2 = label(
            " 단독은 입력기(조합 취소)와 겹쳐서 지정할 수 없습니다.",
            "lmp-note",
        );
        note.append(&n1);
        note.append(&esc);
        note.append(&n2);
        sec.append(&note);
        page.append(&sec);
        page.append(&self.files_section(&cfg));
        page
    }

    /// 파일 넣기 (FILE-3·4): 넣는 방식, 크기 한도.
    fn files_section(self: &Rc<Self>, cfg: &Config) -> gtk::Box {
        use crate::files::InsertMode;
        let labels: Vec<&str> = InsertMode::ALL.iter().map(|m| m.label()).collect();
        let (mode, _) = dropdown(&labels);
        mode.set_selected(
            InsertMode::ALL
                .iter()
                .position(|m| *m == cfg.file_insert)
                .unwrap_or(0) as u32,
        );
        mode.update_property(&[gtk::accessible::Property::Label("파일 넣는 방식 고르기")]);
        {
            let w = Rc::downgrade(self);
            mode.connect_selected_notify(move |d| {
                if let Some(s) = w.upgrade()
                    && let Some(v) = InsertMode::ALL.get(d.selected() as usize).copied()
                {
                    s.update(Field::FileInsert, |c| c.file_insert = v);
                }
            });
        }
        let mode_row = row(
            "넣는 방식",
            Some(&sub(
                "내용: 경로 한 줄 + 코드 블록, 경로만: @/경로. Shift를 누르고 넣으면 반대로",
            )),
            &mode,
        );
        let bytes_drop = self.choice_dropdown(
            &FILE_BYTES_CHOICES,
            cfg.file_max_bytes,
            crate::images::human_size,
            "파일 크기 한도 고르기",
            |c, v| c.file_max_bytes = v,
            Field::FileMaxBytes,
        );
        let bytes_row = row(
            "크기 한도",
            Some(&sub("넘으면 넣지 않고 경로만 넣기를 권합니다")),
            &bytes_drop,
        );
        let lines_drop = self.choice_dropdown(
            &FILE_LINES_CHOICES,
            cfg.file_max_lines as u64,
            |v| format!("{v}줄"),
            "파일 줄 수 한도 고르기",
            |c, v| c.file_max_lines = v as usize,
            Field::FileMaxLines,
        );
        let lines_row = row("줄 수 한도", None, &lines_drop);
        section("파일 삽입", &[mode_row, bytes_row, lines_row])
    }

    /// 값 목록 드롭다운. 설정 값이 목록에 없으면 끼워 넣는다.
    fn choice_dropdown(
        self: &Rc<Self>,
        choices: &[u64],
        current: u64,
        label: impl Fn(u64) -> String,
        a11y: &str,
        set: impl Fn(&mut Config, u64) + 'static,
        field: Field,
    ) -> gtk::DropDown {
        let mut values = choices.to_vec();
        if !values.contains(&current) {
            values.push(current);
            values.sort_unstable();
        }
        let labels: Vec<String> = values.iter().map(|v| label(*v)).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let (d, _) = dropdown(&refs);
        d.set_selected(values.iter().position(|v| *v == current).unwrap_or(0) as u32);
        d.update_property(&[gtk::accessible::Property::Label(a11y)]);
        let w = Rc::downgrade(self);
        d.connect_selected_notify(move |d| {
            if let Some(s) = w.upgrade()
                && let Some(v) = values.get(d.selected() as usize).copied()
            {
                s.update(field, |c| set(c, v));
            }
        });
        d
    }

    fn begin_capture(&self, a: Action) {
        self.end_capture();
        self.capturing.set(Some(a));
        for r in self.shortcut_rows.borrow().iter() {
            if r.action == a {
                r.row.add_css_class("lmp-capture");
                r.kbd.set_visible(false);
                r.prompt.set_text("새 단축키를 누르세요…");
                r.prompt.remove_css_class("lmp-reject");
                r.prompt.set_visible(true);
                r.button.set_label("취소");
            }
        }
        // 버튼에 포커스가 있으면 Space·Enter가 버튼을 누르므로, 창 자체에서 키를 받는다(캡처 단계).
        gtk::prelude::GtkWindowExt::set_focus(&self.window, None::<&gtk::Widget>);
        crate::logging::log(&format!("단축키 캡처 시작: {a:?}"));
    }

    fn end_capture(&self) {
        let Some(a) = self.capturing.take() else {
            return;
        };
        let cfg = self.cfg.borrow();
        for r in self.shortcut_rows.borrow().iter() {
            if r.action == a {
                r.row.remove_css_class("lmp-capture");
                r.kbd.set_text(&cfg.shortcuts.get(a).label());
                r.kbd.set_visible(true);
                r.prompt.set_visible(false);
                r.button.set_label("변경");
            }
        }
        crate::logging::log(&format!("단축키 캡처 끝: {a:?}"));
    }

    fn reject_capture(&self, a: Action, reason: &str) {
        crate::logging::log(&format!("단축키 거부: {reason}"));
        for r in self.shortcut_rows.borrow().iter() {
            if r.action == a {
                r.prompt
                    .set_text(&format!("{reason}. 다른 조합을 누르세요"));
                r.prompt.add_css_class("lmp-reject");
            }
        }
    }

    fn attach_capture_keys(self: &Rc<Self>) {
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        key.connect_key_pressed(move |_, keyval, keycode, mods| {
            let Some(s) = w.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let Some(a) = s.capturing.get() else {
                return glib::Propagation::Proceed;
            };
            let display = WidgetExt::display(&s.window);
            match keys::from_event(&display, keycode, keyval, mods) {
                Err(()) => {} // 수식키만: 계속 기다린다.
                Ok(None) => s.reject_capture(a, "이 키는 단축키로 쓸 수 없어요"),
                Ok(Some(sc)) => {
                    let check = s.cfg.borrow().shortcuts.check(a, &sc);
                    match check {
                        Err(reason) => s.reject_capture(a, &reason),
                        Ok(()) => {
                            crate::logging::log(&format!("단축키 {a:?} = {sc}"));
                            s.update(Field::Shortcut(a), |c| c.shortcuts.set(a, sc));
                            s.end_capture();
                        }
                    }
                }
            }
            glib::Propagation::Stop
        });
        self.window.add_controller(key);
    }

    // ---- 보관 -----------------------------------------------------------------

    fn storage_page(self: &Rc<Self>) -> gtk::Box {
        let cfg = self.cfg.borrow().clone();
        let page = gtk::Box::new(gtk::Orientation::Vertical, 18);
        let env = paths::real_env;

        let enabled = switch(cfg.history_enabled);
        enabled.update_property(&[gtk::accessible::Property::Label("기록 남기기")]);
        {
            let w = Rc::downgrade(self);
            enabled.connect_active_notify(move |sw| {
                if let Some(s) = w.upgrade() {
                    let on = sw.is_active();
                    s.update(Field::HistoryEnabled, |c| c.history_enabled = on);
                }
            });
        }
        let enabled_row = row(
            "기록 남기기",
            Some(&sub("닫을 때마다 내용을 남깁니다 (저장·버림 모두)")),
            &enabled,
        );

        let (st, dec, val, inc) = stepper(
            &format!("{}개", cfg.history_limit),
            "보관 개수 줄이기",
            "보관 개수 늘리기",
        );
        for (b, up) in [(&dec, false), (&inc, true)] {
            let w = Rc::downgrade(self);
            let val = val.clone();
            b.connect_clicked(move |_| {
                let Some(s) = w.upgrade() else { return };
                let cur = s.cfg.borrow().history_limit;
                let n = history_step(cur, up);
                if n != cur {
                    val.set_text(&format!("{n}개"));
                    s.update(Field::HistoryLimit, |c| c.history_limit = n);
                }
            });
        }
        let limit_row = row(
            "보관 개수",
            Some(&sub(
                "넘치면 오래된 것부터 지웁니다. 고정한 항목은 세지 않습니다",
            )),
            &st,
        );

        let hist_path = self
            .history_dir
            .as_ref()
            .map(|p| format!("{}/", paths::display(&env, p)))
            .unwrap_or_else(|| "(HOME 없음)".into());
        let open_hist = ctl_button("폴더 열기");
        {
            let w = Rc::downgrade(self);
            open_hist.connect_clicked(move |_| {
                if let Some(s) = w.upgrade()
                    && let Some(d) = s.history_dir.clone()
                {
                    s.open_dir(&d);
                }
            });
        }
        let hist_row = row("기록 폴더", Some(&sub_code(&hist_path)), &open_hist);
        page.append(&section("기록", &[enabled_row, limit_row, hist_row]));

        // 이미지 저장 위치 (IMG-9). 열린 편집 창에도 바로 (SET-7).
        let loc_row = self.image_location_row(&cfg);
        // 이미지 보관 기간 (IMG-7)
        let mut days: Vec<u32> = KEEP_DAYS_CHOICES.to_vec();
        if !days.contains(&cfg.image_keep_days) {
            days.push(cfg.image_keep_days);
            days.sort_unstable();
        }
        let labels: Vec<String> = days.iter().map(|d| format!("{d}일")).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let (keep, _) = dropdown(&refs);
        keep.set_selected(
            days.iter()
                .position(|d| *d == cfg.image_keep_days)
                .unwrap_or(0) as u32,
        );
        keep.update_property(&[gtk::accessible::Property::Label("이미지 보관 기간 고르기")]);
        {
            let w = Rc::downgrade(self);
            keep.connect_selected_notify(move |d| {
                if let Some(s) = w.upgrade()
                    && let Some(v) = days.get(d.selected() as usize).copied()
                {
                    s.update(Field::ImageKeepDays, |c| c.image_keep_days = v);
                }
            });
        }
        let keep_row = row(
            "보관 기간",
            Some(&sub(
                "지난 이미지는 지웁니다. 고정한 기록에 쓰인 이미지는 남깁니다",
            )),
            &keep,
        );
        let img_path = self
            .image_dir
            .as_ref()
            .map(|p| format!("{}/", paths::display(&env, p)))
            .unwrap_or_else(|| "(HOME 없음)".into());
        let open_img = ctl_button("폴더 열기");
        {
            let w = Rc::downgrade(self);
            open_img.connect_clicked(move |_| {
                if let Some(s) = w.upgrade()
                    && let Some(d) = s.image_dir.clone()
                {
                    s.open_dir(&d);
                }
            });
        }
        let img_row = row("이미지 폴더", Some(&sub_code(&img_path)), &open_img);
        page.append(&section("이미지", &[loc_row, keep_row, img_row]));

        let clear = ctl_button("모두 지우기");
        clear.add_css_class("lmp-danger");
        {
            let w = Rc::downgrade(self);
            clear.connect_clicked(move |_| {
                if let Some(s) = w.upgrade() {
                    s.confirm_clear();
                }
            });
        }
        let clear_row = row(
            "기록과 이미지 모두 지우기",
            Some(self.usage_label.upcast_ref()),
            &clear,
        );
        page.append(&section("지우기", &[clear_row]));
        self.refresh_usage();
        page
    }

    /// 이미지 저장 위치 (IMG-9): 캐시 폴더 / 프로젝트 폴더(.lmp/images).
    fn image_location_row(self: &Rc<Self>, cfg: &Config) -> gtk::Box {
        use crate::images::Location;
        let labels: Vec<&str> = Location::ALL.iter().map(|l| l.label()).collect();
        let (loc, _) = dropdown(&labels);
        loc.set_selected(
            Location::ALL
                .iter()
                .position(|l| *l == cfg.image_location)
                .unwrap_or(0) as u32,
        );
        loc.update_property(&[gtk::accessible::Property::Label("이미지 저장 위치 고르기")]);
        {
            let w = Rc::downgrade(self);
            loc.connect_selected_notify(move |d| {
                if let Some(s) = w.upgrade()
                    && let Some(v) = Location::ALL.get(d.selected() as usize).copied()
                {
                    s.update(Field::ImageLocation, |c| c.image_location = v);
                }
            });
        }
        row(
            "저장 위치",
            Some(&sub(
                "프로젝트 폴더는 작업 폴더의 .lmp/images. 모두 지우기에서 빠집니다",
            )),
            &loc,
        )
    }

    fn refresh_usage(&self) {
        let u = storage::usage(self.history_dir.as_deref(), self.image_dir.as_deref());
        self.usage_label.set_text(&format!(
            "기록 {}개와 이미지 {}개({})를 지웁니다. 되돌릴 수 없습니다",
            u.entries,
            u.images,
            storage::human_bytes(u.image_bytes)
        ));
    }

    fn open_dir(&self, d: &std::path::Path) {
        // 없으면 만든다 (기록·이미지 폴더는 0700).
        use crate::platform::fs::DirBuilderExt as _;
        if let Some(p) = d.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let _ = std::fs::DirBuilder::new().create_mode(0o700).create(d);
        launch::open_path(d, Some(self.window.upcast_ref()));
    }

    /// [모두 지우기] → 확인 대화상자 (SET-4).
    fn confirm_clear(self: &Rc<Self>) {
        let u = storage::usage(self.history_dir.as_deref(), self.image_dir.as_deref());
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message("기록과 이미지를 모두 지울까요?")
            .detail(format!(
                "기록 {}개(고정한 항목 포함)와 이미지 {}개({})를 지웁니다. 되돌릴 수 없습니다.\n프로젝트 폴더의 .lmp/images는 지우지 않습니다.",
                u.entries,
                u.images,
                storage::human_bytes(u.image_bytes)
            ))
            .buttons(["취소", "모두 지우기"])
            .cancel_button(0)
            .default_button(0)
            .build();
        crate::logging::log("모두 지우기: 확인 대화상자");
        let w = Rc::downgrade(self);
        dialog.choose(Some(&self.window), None::<&gio::Cancellable>, move |r| {
            let Some(s) = w.upgrade() else { return };
            match r {
                Ok(1) => {
                    let r = storage::clear_all(s.history_dir.as_deref(), s.image_dir.as_deref());
                    crate::logging::log(&format!("모두 지우기: {r:?}"));
                    match r {
                        Ok(()) => s.set_status("기록과 이미지를 모두 지웠어요", false),
                        Err(e) => s.set_status(&format!("다 지우지 못했어요: {e}"), true),
                    }
                    s.refresh_usage();
                }
                _ => crate::logging::log("모두 지우기: 취소"),
            }
        });
    }

    // ---- 하단 -----------------------------------------------------------------

    fn footer(self: &Rc<Self>) -> gtk::Box {
        let f = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        f.set_margin_top(14);
        f.append(&label("설정 파일", "lmp-footer"));
        let shown = self
            .path
            .as_ref()
            .map(|p| paths::display(&paths::real_env, p))
            .unwrap_or_else(|| "(HOME 없음)".into());
        let p = label(&shown, "lmp-footer-path");
        p.set_ellipsize(pango::EllipsizeMode::Middle);
        p.set_selectable(true);
        p.set_can_focus(false);
        f.append(&p);
        let open = gtk::Button::with_label("파일 열기");
        open.add_css_class("lmp-link");
        open.set_focus_on_click(false);
        {
            let w = Rc::downgrade(self);
            open.connect_clicked(move |_| {
                let Some(s) = w.upgrade() else { return };
                let Some(path) = s.path.clone() else { return };
                if let Err(e) = config::ensure_exists(&path) {
                    s.set_status(&format!("파일을 만들지 못했어요: {e}"), true);
                    return;
                }
                launch::open_path(&path, Some(s.window.upcast_ref()));
            });
        }
        f.append(&open);
        let sp = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        sp.set_hexpand(true);
        f.append(&sp);
        self.status.set_ellipsize(pango::EllipsizeMode::End);
        f.append(&self.status);
        f
    }
}

/// 설정이 없을 때 실제로 쓰일 본문 글꼴 이름 ("시스템 기본 (Noto Sans CJK KR)").
fn checks_default_body() -> Option<String> {
    let label = gtk::Label::new(None);
    let ctx = label.pango_context();
    let mut desc = pango::FontDescription::new();
    desc.set_family(&theme::Fonts::default().body_pango());
    desc.set_size(14 * pango::SCALE);
    let script = crate::locale::user_script().unwrap_or(crate::locale::Script::Korean);
    let fs = ctx.load_fontset(&desc, &pango::Language::from_string(script.pango_tag()))?;
    let c = script.samples()[0];
    let font = fs.font(c as u32);
    font.has_char(c)
        .then(|| font.describe().family().map(|f| f.to_string()))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::history_step;

    #[test]
    fn history_steps() {
        assert_eq!(history_step(200, true), 250);
        assert_eq!(history_step(200, false), 150);
        assert_eq!(history_step(100, false), 90);
        assert_eq!(history_step(90, true), 100);
        assert_eq!(history_step(100, true), 150);
        assert_eq!(history_step(10, false), 10);
    }
}
