//! 시작 뒤 확인 (첫 프레임을 늦추지 않게 첫 프레임 뒤에 부른다).
//!
//! - CFG-4: 본문 글꼴 목록(+ fontconfig 대체 글꼴)에 한글을 그릴 수 있는 글꼴이 있는가.
//! - WIN-11·SET-4: GNOME `org.gnome.mutter center-new-windows` 값.

use gtk::prelude::*;
use gtk::{gdk, gio, pango};

pub const CENTER_COMMAND: &str = "gsettings set org.gnome.mutter center-new-windows true";

/// 한글 글꼴이 있는가 (CFG-4). Pango(fontconfig)가 본문 글꼴 목록으로 `가`를 그릴 글꼴을 고르게 하고,
/// 고른 글꼴이 실제로 그 글자를 갖고 있는지 본다. 대체 글꼴까지 다 뒤져도 없으면 `false`.
pub fn has_korean_font(widget: &impl IsA<gtk::Widget>) -> bool {
    let ctx = widget.pango_context();
    let f = crate::theme::fonts();
    let mut desc = pango::FontDescription::new();
    desc.set_family(&f.body_pango());
    desc.set_absolute_size(f.size as f64 * pango::SCALE as f64);
    let lang = pango::Language::from_string("ko");
    let Some(fontset) = ctx.load_fontset(&desc, &lang) else {
        return false;
    };
    ['가', '한'].iter().all(|&c| {
        let font = fontset.font(c as u32);
        let ok = font.has_char(c);
        crate::logging::log(&format!(
            "한글 글꼴 확인 '{c}': {} → {}",
            font.describe()
                .family()
                .map(|s| s.to_string())
                .unwrap_or_default(),
            if ok { "있음" } else { "없음" }
        ));
        ok
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CenterState {
    On,
    Off,
    /// Mutter 설정 스키마가 없음 (GNOME이 아님 등).
    Unknown,
}

/// `org.gnome.mutter center-new-windows`. 스키마가 없으면 `Unknown` (gio::Settings::new는 스키마가 없으면
/// 프로그램을 끝내므로 먼저 찾아본다).
pub fn center_new_windows() -> CenterState {
    let Some(src) = gio::SettingsSchemaSource::default() else {
        return CenterState::Unknown;
    };
    let Some(schema) = src.lookup("org.gnome.mutter", true) else {
        return CenterState::Unknown;
    };
    if !schema.has_key("center-new-windows") {
        return CenterState::Unknown;
    }
    let s = gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None);
    if s.boolean("center-new-windows") {
        CenterState::On
    } else {
        CenterState::Off
    }
}

/// WIN-11을 확인할 환경인가: GNOME + Wayland. (`LMP_CHECK_CENTER=1`이면 어디서든 확인한다: 테스트용 디버그 스위치.)
pub fn should_check_center(display: &gdk::Display) -> bool {
    if std::env::var_os("LMP_CHECK_CENTER").is_some_and(|v| v == "1") {
        return true;
    }
    let wayland = display.type_().name() == "GdkWaylandDisplay";
    let gnome = std::env::var("XDG_CURRENT_DESKTOP")
        .map(|v| v.split(':').any(|d| d.eq_ignore_ascii_case("GNOME")))
        .unwrap_or(false);
    wayland && gnome
}
