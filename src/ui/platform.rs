//! 창 시스템·메인 루프에 붙는 OS 기능: 종료 신호, 소켓 지켜보기, 디스플레이 종류.
//!
//! GTK와 상관없는 OS 호출은 [`crate::platform`]에 있다. 여기는 GLib 메인 루프나 GDK 디스플레이가 필요한 것만 둔다.
//! 창 위치는 [`super::placement`].

#[cfg(unix)]
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::platform::ipc::Listener;

/// 끝내라는 신호(SIGTERM·SIGINT·SIGHUP)를 받으면 메인 루프에서 `f(신호 번호)`를 부른다. 유닉스 공통.
/// 신호마다 몇 번이고 부른다 (처리기는 떼지 않는다).
#[cfg(unix)]
pub fn on_exit_signals(f: impl Fn(i32) + 'static) {
    let f = Rc::new(f);
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        let f = f.clone();
        glib_unix::unix_signal_add_local(sig, move || {
            f(sig);
            glib::ControlFlow::Continue
        });
    }
}

#[cfg(windows)]
type ExitHandlers = std::cell::RefCell<Vec<Box<dyn Fn(i32)>>>;

#[cfg(windows)]
thread_local! {
    static ON_EXIT: ExitHandlers = const { std::cell::RefCell::new(Vec::new()) };
}

/// 콘솔의 Ctrl+C·창 닫기·로그오프·종료를 받으면 메인 루프에서 `f(콘솔 신호 번호)`를 부른다 (윈도우).
/// 창 닫기부터는 처리기가 돌아오면 윈도우가 프로세스를 바로 끝내므로, 메인 루프가 저장하고 스스로 끝날 시간을 준다
/// (윈도우가 주는 한도는 5초).
#[cfg(windows)]
pub fn on_exit_signals(f: impl Fn(i32) + 'static) {
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };
    unsafe extern "system" fn handler(event: u32) -> i32 {
        glib::MainContext::default().invoke(move || {
            ON_EXIT.with_borrow(|fs| fs.iter().for_each(|f| f(event as i32)));
        });
        if !matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT) {
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
        1
    }
    let first = ON_EXIT.with_borrow_mut(|fs| {
        fs.push(Box::new(f));
        fs.len() == 1
    });
    if first {
        // SAFETY: 프로그램이 끝날 때까지 남는 함수 하나를 등록한다. 처리기는 다른 스레드에서 불린다.
        unsafe { SetConsoleCtrlHandler(Some(handler), 1) };
    }
}

/// 연결이 와 있는지 가끔(0.25초마다) `f`를 부른다 (받는 것은 `f`가 한다, 윈도우).
/// GLib이 윈도우 소켓을 지켜보게 하려면 소켓마다 이벤트 객체가 필요해, 설정 창 하나뿐인 여기서는 때마다 본다.
#[cfg(windows)]
pub fn watch_incoming(_listener: &Listener, mut f: impl FnMut() + 'static) {
    glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
        f();
        glib::ControlFlow::Continue
    });
}

/// 소켓에 연결이 오면 메인 루프에서 `f`를 부른다 (받는 것은 `f`가 한다). 유닉스 공통.
#[cfg(unix)]
pub fn watch_incoming(listener: &Listener, mut f: impl FnMut() + 'static) {
    use std::os::fd::AsRawFd;
    glib_unix::unix_fd_add_local(listener.as_raw_fd(), glib::IOCondition::IN, move |_, _| {
        f();
        glib::ControlFlow::Continue
    });
}

/// Wayland 디스플레이인가 (아니면 X11 등).
pub fn is_wayland(display: &gdk::Display) -> bool {
    display.type_().name() == "GdkWaylandDisplay"
}

/// OS마다 창에 더 필요한 것을 붙인다. 창을 만들 때 한 번 부른다.
pub fn attach(app: &gtk::Application, window: &gtk::ApplicationWindow) {
    #[cfg(target_os = "macos")]
    {
        quit_action(app, window);
        keep_copied_text(&WidgetExt::display(window));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
    if !cfg!(target_os = "linux") {
        window.connect_realize(align_text_for_cairo);
    }
}

/// 맥·윈도우에서 cairo로 그리면 글자 기준선을 정수 자리에 놓는다 (D69).
///
/// GTK 4.16부터 기준선이 소수 픽셀 자리에 놓이는데, cairo의 맥(Quartz)·윈도우(DirectWrite) 글꼴은 그 소수 부분만큼
/// 글자를 어긋나게 그리면서 그릴 영역은 그대로 잡아 글자 맨 윗줄이나 아랫줄이 잘린다. GPU 렌더러와 리눅스(FreeType)는 괜찮다.
fn align_text_for_cairo(window: &gtk::ApplicationWindow) {
    let cairo = window
        .renderer()
        .is_some_and(|r| r.type_().name() == "GskCairoRenderer");
    let settings = WidgetExt::settings(window);
    if cairo {
        // GTK 4.16에서 생긴 속성이라 이름으로 찾는다. 그 전에는 `gtk-hint-font-metrics`만 본다.
        if let Some(manual) = settings
            .find_property("gtk-font-rendering")
            .and_then(|p| glib::EnumClass::with_type(p.value_type())?.to_value_by_nick("manual"))
        {
            settings.set_property_from_value("gtk-font-rendering", &manual);
        }
        settings.set_property("gtk-hint-font-metrics", true);
    }
    crate::logging::log(&format!(
        "글자 자리: {}",
        if cairo {
            "정수 픽셀 (cairo)"
        } else {
            "GTK 기본"
        }
    ));
}

/// 맥의 종료 요청(⌘Q, Dock의 "종료", 로그아웃)과 ⌘W를 창 닫기와 같게 한다 (EXIT-1: 저장하고 닫기).
/// `app.quit`이 없으면 맥이 저장할 틈 없이 프로그램을 끝낸다 (`GtkApplicationQuartzDelegate`).
#[cfg(target_os = "macos")]
fn quit_action(app: &gtk::Application, window: &gtk::ApplicationWindow) {
    let quit = gtk::gio::SimpleAction::new("quit", None);
    let w = window.downgrade();
    quit.connect_activate(move |_, _| {
        crate::logging::log("종료 요청 (⌘Q·Dock·로그아웃)");
        if let Some(w) = w.upgrade() {
            w.close();
        }
    });
    app.add_action(&quit);
    app.set_accels_for_action("window.close", &["<Meta>w"]);
}

/// 맥의 클립보드는 글을 넣은 프로그램에 그때그때 물어보므로 lmp가 끝나면 복사한 글이 사라진다. 복사할 때마다 글을 맡겨 둔다.
#[cfg(target_os = "macos")]
fn keep_copied_text(display: &gdk::Display) {
    display.clipboard().connect_changed(|c| {
        if !c.is_local() {
            return;
        }
        // GTK는 이 신호 뒤에 자기 내용을 시스템 클립보드에 올린다: 그다음에 한다.
        let c = c.clone();
        glib::idle_add_local_full(glib::Priority::HIGH, move || {
            let text = c
                .content()
                .filter(|_| c.is_local())
                .and_then(|p| copied_text(&p));
            if let Some(t) = text
                && let Err(e) = crate::platform::clipboard::keep_text(&t)
            {
                crate::logging::log(&format!("복사한 글을 남기지 못함: {e}"));
            }
            glib::ControlFlow::Break
        });
    });
}

/// 클립보드에 넣은 내용의 글. 편집 영역의 복사는 글자가 아니라 `GtkTextBuffer`를 넣는다: GTK가 글로 내줄 때처럼 보이는 글자만.
#[cfg(target_os = "macos")]
fn copied_text(content: &gdk::ContentProvider) -> Option<String> {
    if let Ok(v) = content.value(glib::Type::STRING) {
        return v.get().ok();
    }
    let v = content.value(gtk::TextBuffer::static_type()).ok()?;
    let b = v.get::<gtk::TextBuffer>().ok()?;
    let (start, end) = b.selection_bounds().unwrap_or_else(|| b.bounds());
    Some(start.visible_text(&end).to_string())
}
