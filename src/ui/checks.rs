//! 시작 뒤 확인 (첫 프레임을 늦추지 않게 첫 프레임 뒤에 부른다).
//!
//! - CFG-4: 본문 글꼴 목록(+ 시스템 대체 글꼴)에 한글(화면 문구)과 사용자 언어의 글자를 그릴 수 있는 글꼴이 있는가.
//! - WIN-11·SET-4: GNOME `org.gnome.mutter center-new-windows` 값.

use gtk::prelude::*;
use gtk::{gdk, gio, pango};

use crate::locale::Script;

pub const CENTER_COMMAND: &str = "gsettings set org.gnome.mutter center-new-windows true";

/// 글꼴이 없어 네모(□)로 보일 글자 체계: 한글(화면 문구가 한국어라 언제나 본다)과 사용자 언어 (CFG-4, D68).
pub fn missing_fonts(widget: &impl IsA<gtk::Widget>) -> Vec<Script> {
    let mut want = vec![Script::Korean];
    want.extend(crate::locale::user_script().filter(|s| *s != Script::Korean));
    want.retain(|s| !has_font(widget, *s));
    want
}

/// 그 글자 체계의 글꼴이 있는가. Pango(fontconfig 등)가 본문 글꼴 목록으로 그 글자(`가` 등)를 그릴 글꼴을 고르게 하고,
/// 고른 글꼴이 실제로 그 글자를 갖고 있는지 본다. 대체 글꼴까지 다 뒤져도 없으면 `false`.
fn has_font(widget: &impl IsA<gtk::Widget>, script: Script) -> bool {
    let ctx = widget.pango_context();
    let f = crate::theme::fonts();
    let mut desc = pango::FontDescription::new();
    desc.set_family(&f.body_pango());
    desc.set_absolute_size(f.size as f64 * pango::SCALE as f64);
    let lang = pango::Language::from_string(script.pango_tag());
    let Some(fontset) = ctx.load_fontset(&desc, &lang) else {
        return false;
    };
    script.samples().iter().all(|&c| {
        let font = fontset.font(c as u32);
        let ok = font.has_char(c);
        crate::logging::log(&format!(
            "{} 글꼴 확인 '{c}': {} → {}",
            script.name(),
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
    let wayland = super::platform::is_wayland(display);
    let gnome = std::env::var("XDG_CURRENT_DESKTOP")
        .map(|v| v.split(':').any(|d| d.eq_ignore_ascii_case("GNOME")))
        .unwrap_or(false);
    wayland && gnome
}
