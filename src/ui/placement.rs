//! 창 크기와 위치 (WIN-1, WIN-2, SET-8).
//!
//! GTK4에는 창 위치를 정하는 API가 없어 창 시스템마다 따로 한다: X11은 [`super::x11`], 윈도우는 [`super::win32`].
//! Wayland와 macOS에서는 위치를 정하지 않고 크기만 화면에 맞춘다 (D7, D69: 컴포지터·AppKit이 놓는다).

use gtk::gdk;
use gtk::prelude::*;

#[cfg(windows)]
use super::win32 as os;
#[cfg(target_os = "linux")]
use super::x11 as os;

/// 위치를 정할 수 없는 창 시스템 (macOS).
#[cfg(not(any(target_os = "linux", windows)))]
mod os {
    use gtk::gdk;

    pub fn pointer_workarea(_display: &gdk::Display) -> Option<(gdk::Rectangle, i32)> {
        None
    }

    pub fn place_centered(_window: &gtk::Window, _area: gdk::Rectangle, _scale: i32) {}
}

/// 가운데 위치 (논리 좌표). 작업 영역보다 크면 작업 영역 왼쪽 위에 붙인다.
#[cfg_attr(target_os = "macos", allow(dead_code))] // 맥은 위치를 정하지 않는다
pub fn centered(area: &gdk::Rectangle, w: i32, h: i32) -> (i32, i32) {
    (
        area.x() + ((area.width() - w) / 2).max(0),
        area.y() + ((area.height() - h) / 2).max(0),
    )
}

/// WIN-2: 기본 크기가 작업 영역보다 크면 맞게 줄인다.
pub fn fit(size: (i32, i32), area: &gdk::Rectangle) -> (i32, i32) {
    (size.0.min(area.width()), size.1.min(area.height()))
}

/// 위치는 모르지만 크기를 맞출 영역 (Wayland, macOS): 가장 작은 모니터 전체.
/// Wayland에서는 작업 영역(상단 바·독 제외)을 알 수 없어 모니터 크기로 맞춘다.
pub fn smallest_monitor(display: &gdk::Display) -> Option<gdk::Rectangle> {
    let monitors = display.monitors();
    (0..monitors.n_items())
        .filter_map(|i| monitors.item(i).and_downcast::<gdk::Monitor>())
        .map(|m| m.geometry())
        .filter(|g| g.width() > 0 && g.height() > 0)
        .min_by_key(|g| g.width() as i64 * g.height() as i64)
}

/// 창을 만들기 전에 정하는 배치: 크기를 맞추고(WIN-2), X11·윈도우면 가운데에 둔다(WIN-1).
/// 돌려주는 값: 실제로 쓸 기본 크기.
pub fn prepare(window: &gtk::Window, size: (i32, i32)) -> (i32, i32) {
    let display = gtk::prelude::WidgetExt::display(window);
    if let Some((area, scale)) = os::pointer_workarea(&display) {
        let s = fit(size, &area);
        os::place_centered(window, area, scale);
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
