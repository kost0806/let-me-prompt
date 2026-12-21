//! 윈도우 창 배치 (WIN-1, SET-8, D69). 부르는 곳은 [`super::placement`].
//!
//! 포인터가 있는 모니터의 작업 영역(작업 표시줄 제외)을 창을 만들 때 한 번 구하고, 창이 생긴 뒤(`map`) 가운데로 옮긴다.

use std::ffi::c_void;

use glib::translate::ToGlibPtr;
use gtk::prelude::*;
use gtk::{gdk, glib};
use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
};

use super::placement::centered;

unsafe extern "C" {
    // GTK 라이브러리에 들어 있다 (GTK는 이미 링크한다).
    fn gdk_win32_surface_get_type() -> glib::ffi::GType;
    fn gdk_win32_surface_get_handle(surface: *mut gdk::ffi::GdkSurface) -> *mut c_void;
}

/// GDK처럼 정수로 내린 배율 (150%는 1).
fn scale_of(m: HMONITOR) -> i32 {
    let (mut x, mut y) = (0u32, 0u32);
    // SAFETY: 방금 얻은 모니터와 지역 변수 둘.
    let r = unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
    if r == 0 { (x / 96).max(1) as i32 } else { 1 }
}

/// 포인터가 있는 모니터의 작업 영역 (논리 픽셀)과 배율.
pub fn pointer_workarea(_display: &gdk::Display) -> Option<(gdk::Rectangle, i32)> {
    let zero = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut p = POINT { x: 0, y: 0 };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        rcMonitor: zero,
        rcWork: zero,
        dwFlags: 0,
    };
    // SAFETY: 지역 변수에만 쓰는 조회.
    let scale = unsafe {
        if GetCursorPos(&mut p) == 0 {
            return None;
        }
        let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        if m.is_null() || GetMonitorInfoW(m, &mut info) == 0 {
            return None;
        }
        scale_of(m)
    };
    let r = info.rcWork;
    let area = gdk::Rectangle::new(
        r.left / scale,
        r.top / scale,
        (r.right - r.left) / scale,
        (r.bottom - r.top) / scale,
    );
    crate::logging::log(&format!(
        "윈도우 배치: 포인터 ({},{}) → 작업 영역 {}x{}+{}+{} (배율 {scale})",
        p.x,
        p.y,
        area.width(),
        area.height(),
        area.x(),
        area.y()
    ));
    Some((area, scale))
}

fn move_now(window: &gtk::Window, area: &gdk::Rectangle, scale: i32) {
    let Some(surface) = window.surface() else {
        return;
    };
    // SAFETY: 형식을 확인한 살아 있는 GdkWin32Surface에서 창 핸들을 받는다.
    let hwnd = unsafe {
        let ty: glib::Type = glib::translate::from_glib(gdk_win32_surface_get_type());
        if !surface.type_().is_a(ty) {
            return;
        }
        gdk_win32_surface_get_handle(surface.to_glib_none().0)
    };
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: 이 프로세스의 살아 있는 창.
    if hwnd.is_null() || unsafe { GetWindowRect(hwnd, &mut r) } == 0 {
        return;
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let px = gdk::Rectangle::new(
        area.x() * scale,
        area.y() * scale,
        area.width() * scale,
        area.height() * scale,
    );
    let (x, y) = centered(&px, w, h);
    let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: 위와 같은 창.
    unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), x, y, 0, 0, flags) };
    crate::logging::log(&format!("윈도우 배치: 창 {w}x{h} → ({x}, {y})"));
}

/// 창을 `area`(포인터가 있던 모니터의 작업 영역) 가운데에 둔다.
pub fn place_centered(window: &gtk::Window, area: gdk::Rectangle, scale: i32) {
    window.connect_map(move |w| {
        move_now(w, &area, scale);
        let w = w.downgrade();
        glib::idle_add_local_once(move || {
            if let Some(w) = w.upgrade() {
                move_now(&w, &area, scale);
            }
        });
    });
}
