//! 테마 적용과 시스템 라이트/다크 따라가기 (CFG-3).
//!
//! 시스템 설정은 xdg-desktop-portal `org.freedesktop.portal.Settings`의
//! `org.freedesktop.appearance color-scheme`을 gio D-Bus로 **비동기로** 읽는다
//! (시작을 막지 않음, NFR-2). 바뀌면 `SettingChanged` 신호로 다시 적용한다.
//! 맥·윈도우에는 포털이 없다: [`crate::platform::theme::system_dark`]를 처음 한 번, 그 뒤 [`SYSTEM_THEME_CHECK`]마다 본다.
//! 세션 버스가 없으면(주소 환경 변수도, `$XDG_RUNTIME_DIR/bus`도 없음) 아예 묻지 않는다:
//! GLib이 X11에서 `dbus-launch`로 버스를 새로 띄우는 일을 막기 위해서다.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use crate::theme::{self, Scheme, ThemeChoice};

pub struct Appearance {
    provider: gtk::CssProvider,
    current: RefCell<Option<Scheme>>,
    on_change: RefCell<Vec<Box<dyn Fn()>>>,
    /// 첫 테마가 정해졌다 (포털 응답, 실패, 또는 강제 지정).
    settled: Cell<bool>,
    waiters: RefCell<Vec<Box<dyn FnOnce()>>>,
    /// 지금 고른 테마 (설정 창에서 바꿀 수 있다).
    choice: Cell<ThemeChoice>,
    /// 포털에서 마지막으로 받은 color-scheme 값.
    portal_value: Cell<Option<u32>>,
    /// 포털 값을 듣고 있다 (시작할 때 넘겼거나, 나중에 시스템 따라가기로 바꿀 때 붙임).
    portal_attached: Cell<bool>,
}

impl Appearance {
    pub fn install(display: &gdk::Display) -> Rc<Self> {
        let provider = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(
            display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        Rc::new(Self {
            provider,
            current: RefCell::new(None),
            on_change: RefCell::new(Vec::new()),
            settled: Cell::new(false),
            waiters: RefCell::new(Vec::new()),
            choice: Cell::new(ThemeChoice::System),
            portal_value: Cell::new(None),
            portal_attached: Cell::new(false),
        })
    }

    /// 첫 테마가 정해지면(또는 `timeout`이 지나면) `f`를 부른다.
    /// 다크 시스템에서 라이트로 한 번 그렸다가 바뀌는 깜빡임을 막으려고 창 표시를 잠깐 미룬다.
    pub fn when_settled(self: &Rc<Self>, timeout: Duration, f: impl FnOnce() + 'static) {
        if self.settled.get() {
            f();
            return;
        }
        self.waiters.borrow_mut().push(Box::new(f));
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(timeout, move || {
            if let Some(this) = weak.upgrade() {
                if !this.settled.get() {
                    crate::logging::log("포털 응답을 기다리다 시간 초과: 지금 테마로 창을 띄움");
                }
                this.settle();
            }
        });
    }

    fn settle(&self) {
        self.settled.set(true);
        let waiters: Vec<_> = self.waiters.borrow_mut().drain(..).collect();
        for f in waiters {
            f();
        }
    }

    pub fn connect_changed(&self, f: impl Fn() + 'static) {
        self.on_change.borrow_mut().push(Box::new(f));
    }

    /// 지금 적용된 팔레트 (아직 정해지지 않았으면 라이트).
    pub fn palette(&self) -> &'static theme::Palette {
        theme::palette(self.current.borrow().unwrap_or(Scheme::Light))
    }

    pub fn apply(&self, scheme: Scheme) {
        if *self.current.borrow() == Some(scheme) {
            return;
        }
        *self.current.borrow_mut() = Some(scheme);
        crate::logging::log(&format!("테마 적용: {scheme:?}"));
        self.load(scheme);
    }

    /// 지금 테마 그대로 CSS를 다시 만든다 (글꼴·글자 크기가 바뀌었을 때, SET-7).
    pub fn refresh(&self) {
        let scheme = self.current.borrow().unwrap_or(Scheme::Light);
        *self.current.borrow_mut() = Some(scheme);
        crate::logging::log(&format!("CSS 다시 만듦 ({scheme:?})"));
        self.load(scheme);
    }

    fn load(&self, scheme: Scheme) {
        let p = theme::palette(scheme);
        self.provider.load_from_string(&theme::css(p));
        super::icons::set_accent(p.accent);
        if let Some(s) = gtk::Settings::default() {
            s.set_gtk_application_prefer_dark_theme(scheme == Scheme::Dark);
        }
        for f in self.on_change.borrow().iter() {
            f();
        }
    }

    /// 테마를 정한다. `portal`이 있으면(시스템 따라가기) 그 값을 기다렸다 적용하고,
    /// 이후 바뀜도 따라간다.
    pub fn start(self: &Rc<Self>, choice: ThemeChoice, portal: Option<Rc<PortalWatch>>) {
        self.choice.set(choice);
        self.apply(match choice {
            ThemeChoice::Dark => Scheme::Dark,
            _ => Scheme::Light,
        });
        let Some(portal) = portal else {
            self.settle();
            return;
        };
        if choice != ThemeChoice::System {
            self.settle();
        }
        self.attach_portal(&portal);
    }

    /// 포털 값을 듣는다: 시스템 따라가기일 때 바뀐 값을 적용한다. `portal`은 부르는 쪽이 살려 둔다.
    pub fn attach_portal(self: &Rc<Self>, portal: &PortalWatch) {
        if self.portal_attached.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        portal.listen(move |ev| {
            let Some(this) = weak.upgrade() else { return };
            if let PortalEvent::Value(v) = ev {
                this.portal_value.set(Some(v));
                if this.choice.get() == ThemeChoice::System {
                    this.apply(theme::scheme_from_portal(v));
                }
            }
            this.settle();
        });
    }
}

impl Appearance {
    /// 포털 값을 듣고 있는가 ([`Self::attach_portal`]).
    pub fn portal_attached(&self) -> bool {
        self.portal_attached.get()
    }

    /// 테마 선택을 바꾼다 (설정 창, 열린 편집 창 SET-7). 포털을 붙였으면 시스템 값은 계속 따라간다.
    pub fn set_choice(&self, choice: ThemeChoice) {
        self.choice.set(choice);
        let scheme = match choice {
            ThemeChoice::Light => Scheme::Light,
            ThemeChoice::Dark => Scheme::Dark,
            ThemeChoice::System => self
                .portal_value
                .get()
                .map(theme::scheme_from_portal)
                .unwrap_or(Scheme::Light),
        };
        self.apply(scheme);
    }
}

#[derive(Debug, Clone, Copy)]
pub enum PortalEvent {
    /// color-scheme 값 (처음 읽은 값 또는 바뀐 값).
    Value(u32),
    /// 읽지 못함.
    Unavailable,
}

type Listener = Box<dyn Fn(PortalEvent)>;

/// 포털 color-scheme 조회·구독. GTK 초기화보다 먼저 시작해 응답 시간을 겹친다.
pub struct PortalWatch {
    last: Cell<Option<PortalEvent>>,
    listeners: RefCell<Vec<Listener>>,
}

/// 맥·윈도우에서 시스템 테마가 바뀌었는지 보는 간격 (값 하나를 읽는 일이라 짧아도 된다).
const SYSTEM_THEME_CHECK: Duration = Duration::from_secs(2);

/// 라이트/다크를 포털 color-scheme 값으로 (1 = 다크, 2 = 라이트).
fn portal_scheme(dark: bool) -> u32 {
    if dark { 1 } else { 2 }
}

impl PortalWatch {
    /// 시스템 테마를 알 길이 없으면(세션 버스 없음) `None`.
    pub fn start() -> Option<Rc<Self>> {
        if let Some(dark) = crate::platform::theme::system_dark() {
            return Some(Self::poll_system(dark));
        }
        if !session_bus_available() {
            return None;
        }
        let this = Rc::new(Self {
            last: Cell::new(None),
            listeners: RefCell::new(Vec::new()),
        });
        let weak = Rc::downgrade(&this);
        gio::bus_get(
            gio::BusType::Session,
            None::<&gio::Cancellable>,
            move |res| {
                let Some(this) = weak.upgrade() else { return };
                let Ok(conn) = res else {
                    crate::logging::log("세션 버스 연결 실패: 시스템 테마를 따르지 않음");
                    this.emit(PortalEvent::Unavailable);
                    return;
                };
                this.read(&conn, "ReadOne");
                let weak = Rc::downgrade(&this);
                let sub = conn.subscribe_to_signal(
                    Some("org.freedesktop.portal.Desktop"),
                    Some("org.freedesktop.portal.Settings"),
                    Some("SettingChanged"),
                    Some("/org/freedesktop/portal/desktop"),
                    Some("org.freedesktop.appearance"),
                    gio::DBusSignalFlags::NONE,
                    move |sig| {
                        let p = sig.parameters;
                        if p.n_children() == 3
                            && p.child_value(1).get::<String>().as_deref() == Some("color-scheme")
                            && let Some(v) = unwrap_u32(&p.child_value(2))
                            && let Some(this) = weak.upgrade()
                        {
                            this.emit(PortalEvent::Value(v));
                        }
                    },
                );
                // 프로세스가 끝날 때까지 구독을 유지한다.
                std::mem::forget(sub);
            },
        );
        Some(this)
    }

    fn poll_system(dark: bool) -> Rc<Self> {
        let this = Rc::new(Self {
            last: Cell::new(Some(PortalEvent::Value(portal_scheme(dark)))),
            listeners: RefCell::new(Vec::new()),
        });
        let weak = Rc::downgrade(&this);
        let seen = Cell::new(dark);
        glib::timeout_add_local(SYSTEM_THEME_CHECK, move || {
            let Some(this) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if let Some(now) = crate::platform::theme::system_dark()
                && seen.replace(now) != now
            {
                this.emit(PortalEvent::Value(portal_scheme(now)));
            }
            glib::ControlFlow::Continue
        });
        this
    }

    fn read(self: &Rc<Self>, conn: &gio::DBusConnection, method: &'static str) {
        let weak = Rc::downgrade(self);
        let conn2 = conn.clone();
        conn.call(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            method,
            Some(&("org.freedesktop.appearance", "color-scheme").to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            1000,
            None::<&gio::Cancellable>,
            move |res| {
                let Some(this) = weak.upgrade() else { return };
                match res {
                    Ok(v) => match unwrap_u32(&v) {
                        Some(val) => this.emit(PortalEvent::Value(val)),
                        None => this.emit(PortalEvent::Unavailable),
                    },
                    // 오래된 포털(버전 1)은 ReadOne이 없다.
                    Err(e) if method == "ReadOne" => {
                        crate::logging::log(&format!("portal ReadOne 실패({e}), Read로 다시 시도"));
                        this.read(&conn2, "Read");
                    }
                    Err(e) => {
                        crate::logging::log(&format!("portal Read 실패: {e}"));
                        this.emit(PortalEvent::Unavailable);
                    }
                }
            },
        );
    }

    fn emit(&self, ev: PortalEvent) {
        self.last.set(Some(ev));
        for f in self.listeners.borrow().iter() {
            f(ev);
        }
    }

    /// 이미 받은 값이 있으면 바로 한 번 부르고, 이후 바뀔 때마다 부른다.
    pub fn listen(&self, f: impl Fn(PortalEvent) + 'static) {
        if let Some(ev) = self.last.get() {
            f(ev);
        }
        self.listeners.borrow_mut().push(Box::new(f));
    }
}

/// `(v)`, `v`, `(<<u>>)` 등 겹친 값을 벗겨 u32를 꺼낸다.
fn unwrap_u32(v: &glib::Variant) -> Option<u32> {
    let mut cur = v.clone();
    for _ in 0..4 {
        if let Some(u) = cur.get::<u32>() {
            return Some(u);
        }
        if let Some(inner) = cur.as_variant() {
            cur = inner;
        } else if cur.is_container() && cur.n_children() == 1 {
            cur = cur.child_value(0);
        } else {
            return None;
        }
    }
    None
}

fn session_bus_available() -> bool {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|v| !v.is_empty()) {
        return true;
    }
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(|d| std::path::Path::new(&d).join("bus").exists())
        .unwrap_or(false)
}
