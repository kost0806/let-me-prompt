//! 창 시스템·메인 루프에 붙는 OS 기능: 종료 신호, 소켓 지켜보기, 디스플레이 종류.
//!
//! GTK와 상관없는 OS 호출은 [`crate::platform`]에 있다. 여기는 GLib 메인 루프나 GDK 디스플레이가 필요한 것만 둔다.
//! X11 전용 창 조작(가운데 놓기 등)은 [`super::x11`].

use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::platform::ipc::Listener;

/// 끝내라는 신호(SIGTERM·SIGINT·SIGHUP)를 받으면 메인 루프에서 `f(신호 번호)`를 부른다. 유닉스 공통.
/// 신호마다 몇 번이고 부른다 (처리기는 떼지 않는다).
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

/// 소켓에 연결이 오면 메인 루프에서 `f`를 부른다 (받는 것은 `f`가 한다). 유닉스 공통.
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
