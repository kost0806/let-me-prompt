//! X11 창 배치 (WIN-1 §6.3, WIN-2, SET-8).
//!
//! GTK4에는 창 위치를 정하는 API가 없다. X11에서만 최소한의 Xlib 호출 두 개(NFR-9)를 쓴다:
//! `XQueryPointer`(실행 순간의 전역 포인터 좌표)와 `XMoveWindow`(창 이동). 모니터 목록과 작업 영역은
//! GDK(`GdkX11Monitor::workarea`, `_NET_WORKAREA`/`_GTK_WORKAREAS`)에서 얻는다.
//! Wayland에서는 이 모듈이 아무것도 하지 않는다 (§6.2, D7: 위치를 지정하지 않고 Mutter에 맡김).
//!
//! 순서: 창을 만들 때 포인터가 있는 모니터의 작업 영역을 한 번 구해 둔다 (= "실행 순간").
//! 창이 `realize`되면(X 창이 생겼지만 아직 매핑 전) 기본 크기로 계산한 가운데로 옮기고,
//! `map` 뒤에 실제 크기로 한 번 더 맞춘다 (창 관리자가 매핑 때 다른 곳에 놓았어도 되돌린다).

use std::ffi::{c_int, c_uint, c_ulong, c_void};

use gdk4_x11::{X11Display, X11Monitor, X11Surface};
use gtk::prelude::*;
use gtk::{gdk, glib};

#[link(name = "X11")]
unsafe extern "C" {
    fn XQueryPointer(
        display: *mut c_void,
        w: c_ulong,
        root_return: *mut c_ulong,
        child_return: *mut c_ulong,
        root_x: *mut c_int,
        root_y: *mut c_int,
        win_x: *mut c_int,
        win_y: *mut c_int,
        mask: *mut c_uint,
    ) -> c_int;
    fn XMoveWindow(display: *mut c_void, w: c_ulong, x: c_int, y: c_int) -> c_int;
    fn XFlush(display: *mut c_void) -> c_int;
}

fn xdisplay(d: &X11Display) -> *mut c_void {
    use glib::translate::ToGlibPtr;
    // SAFETY: GdkX11Display가 살아 있는 동안 유효한 Display 포인터.
    unsafe { gdk4_x11::ffi::gdk_x11_display_get_xdisplay(d.to_glib_none().0) }
}

/// 전역 포인터 좌표 (X 화면 장치 픽셀).
fn pointer(d: &X11Display) -> Option<(i32, i32)> {
    let dpy = xdisplay(d);
    if dpy.is_null() {
        return None;
    }
    let (mut root, mut child) = (0, 0);
    let (mut rx, mut ry, mut wx, mut wy) = (0, 0, 0, 0);
    let mut mask = 0;
    // SAFETY: 유효한 Display와 루트 창, 출력 포인터는 모두 지역 변수.
    let ok = unsafe {
        XQueryPointer(
            dpy,
            d.xrootwindow() as c_ulong,
            &mut root,
            &mut child,
            &mut rx,
            &mut ry,
            &mut wx,
            &mut wy,
            &mut mask,
        )
    };
    (ok != 0).then_some((rx, ry))
}

/// 포인터가 있는 모니터의 작업 영역 (논리 픽셀) 과 배율. X11이 아니면 `None`.
pub fn pointer_workarea(display: &gdk::Display) -> Option<(gdk::Rectangle, i32)> {
    let xd = display.downcast_ref::<X11Display>()?;
    let (px, py) = pointer(xd)?;
    let monitors = display.monitors();
    let mut best: Option<(gdk::Monitor, i64)> = None;
    for i in 0..monitors.n_items() {
        let Some(m) = monitors.item(i).and_downcast::<gdk::Monitor>() else {
            continue;
        };
        let s = m.scale_factor().max(1);
        let g = m.geometry();
        crate::logging::log(&format!(
            "X11 모니터 {i}: {}x{}+{}+{} 배율 {s}",
            g.width(),
            g.height(),
            g.x(),
            g.y()
        ));
        let (lx, ly) = (px / s, py / s);
        // 모니터 안이면 거리 0, 밖이면 가장 가까운 모니터 (모니터 사이 틈).
        let dx = (g.x() - lx).max(0).max(lx - (g.x() + g.width() - 1)) as i64;
        let dy = (g.y() - ly).max(0).max(ly - (g.y() + g.height() - 1)) as i64;
        let dist = dx * dx + dy * dy;
        if best.as_ref().is_none_or(|(_, d)| dist < *d) {
            best = Some((m, dist));
        }
    }
    let (m, _) = best?;
    let scale = m.scale_factor().max(1);
    let wa = match m.downcast_ref::<X11Monitor>() {
        Some(xm) => xm.workarea(),
        None => m.geometry(),
    };
    crate::logging::log(&format!(
        "X11 배치: 포인터 ({px},{py}) → 모니터 {} 작업 영역 {}x{}+{}+{} (배율 {scale})",
        m.connector().map(|c| c.to_string()).unwrap_or_default(),
        wa.width(),
        wa.height(),
        wa.x(),
        wa.y()
    ));
    Some((wa, scale))
}

/// 가운데 위치 (논리 좌표). 작업 영역보다 크면 작업 영역 왼쪽 위에 붙인다.
pub fn centered(area: &gdk::Rectangle, w: i32, h: i32) -> (i32, i32) {
    (
        area.x() + ((area.width() - w) / 2).max(0),
        area.y() + ((area.height() - h) / 2).max(0),
    )
}

fn move_now(window: &gtk::Window, area: &gdk::Rectangle, scale: i32, when: &str) {
    let Some(surface) = window.surface() else {
        return;
    };
    let Some(xs) = surface.downcast_ref::<X11Surface>() else {
        return;
    };
    let (mut w, mut h) = (surface.width(), surface.height());
    if w <= 1 || h <= 1 {
        let (dw, dh) = window.default_size();
        (w, h) = (dw, dh);
    }
    let (x, y) = centered(area, w, h);
    let Some(xd) = surface.display().downcast::<X11Display>().ok() else {
        return;
    };
    let dpy = xdisplay(&xd);
    if dpy.is_null() {
        return;
    }
    // SAFETY: 유효한 Display와 이 창의 XID.
    unsafe {
        XMoveWindow(dpy, xs.xid() as c_ulong, x * scale, y * scale);
        XFlush(dpy);
    }
    crate::logging::log(&format!(
        "X11 배치({when}): 창 {w}x{h} → ({}, {})",
        x * scale,
        y * scale
    ));
}

/// 창을 `area`(포인터가 있던 모니터의 작업 영역) 가운데에 둔다. X11 창에만 효과가 있다.
pub fn place_centered(window: &gtk::Window, area: gdk::Rectangle, scale: i32) {
    window.connect_realize(move |w| move_now(w, &area, scale, "매핑 전"));
    window.connect_map(move |w| {
        let w = w.downgrade();
        glib::idle_add_local_once(move || {
            if let Some(w) = w.upgrade() {
                move_now(&w, &area, scale, "매핑 뒤");
            }
        });
    });
}

/// WIN-2: 기본 크기가 작업 영역보다 크면 맞게 줄인다.
pub fn fit(size: (i32, i32), area: &gdk::Rectangle) -> (i32, i32) {
    (size.0.min(area.width()), size.1.min(area.height()))
}

/// 위치는 모르지만 크기를 맞출 영역 (Wayland 등 X11이 아닐 때): 가장 작은 모니터 전체.
/// Wayland에서는 작업 영역(상단 바·독 제외)을 알 수 없어 모니터 크기로 맞춘다.
pub fn smallest_monitor(display: &gdk::Display) -> Option<gdk::Rectangle> {
    let monitors = display.monitors();
    (0..monitors.n_items())
        .filter_map(|i| monitors.item(i).and_downcast::<gdk::Monitor>())
        .map(|m| m.geometry())
        .filter(|g| g.width() > 0 && g.height() > 0)
        .min_by_key(|g| g.width() as i64 * g.height() as i64)
}

/// 창을 만들기 전에 정하는 배치: 크기를 맞추고(WIN-2), X11이면 가운데에 둔다(WIN-1).
/// 돌려주는 값: 실제로 쓸 기본 크기.
pub fn prepare(window: &gtk::Window, size: (i32, i32)) -> (i32, i32) {
    let display = gtk::prelude::WidgetExt::display(window);
    if let Some((area, scale)) = pointer_workarea(&display) {
        let s = fit(size, &area);
        place_centered(window, area, scale);
        s
    } else if let Some(area) = smallest_monitor(&display) {
        fit(size, &area)
    } else {
        size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_math() {
        let a = gdk::Rectangle::new(1920, 30, 1920, 1050);
        assert_eq!(centered(&a, 600, 320), (1920 + 660, 30 + 365));
        assert_eq!(centered(&a, 4000, 2000), (1920, 30));
        assert_eq!(fit((4000, 300), &a), (1920, 300));
        assert_eq!(fit((600, 320), &a), (600, 320));
    }
}
