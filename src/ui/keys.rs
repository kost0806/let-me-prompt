//! 키 이벤트 → [`Shortcut`] (편집 창 단축키 처리와 설정 창 단축키 캡처가 같은 규칙을 쓴다).

use gtk::gdk;
use gtk::gdk::prelude::*;

use crate::shortcut::{self, Shortcut};

pub const MODS: gdk::ModifierType = gdk::ModifierType::SHIFT_MASK
    .union(gdk::ModifierType::CONTROL_MASK)
    .union(gdk::ModifierType::ALT_MASK)
    .union(gdk::ModifierType::SUPER_MASK)
    .union(gdk::ModifierType::META_MASK);

/// 눌린 키의 글쇠 이름: 수식키 없이 번역한 값 (`Shift+1`이면 `1`, `Ctrl+Shift+r`이면 `r`).
fn base_key_name(display: &gdk::Display, keycode: u32, keyval: gdk::Key) -> Option<String> {
    let base = display
        .translate_key(keycode, gdk::ModifierType::empty(), 0)
        .map(|(k, ..)| k)
        .unwrap_or(keyval);
    let base = if base.name().is_none() { keyval } else { base };
    base.name().map(|n| n.to_string())
}

/// 수식키만 눌렸으면 `Err(())` (캡처를 계속 기다린다), 모르는 키면 `Ok(None)`.
pub fn from_event(
    display: &gdk::Display,
    keycode: u32,
    keyval: gdk::Key,
    mods: gdk::ModifierType,
) -> Result<Option<Shortcut>, ()> {
    let Some(name) = base_key_name(display, keycode, keyval) else {
        return Ok(None);
    };
    if shortcut::is_modifier_key(&name) {
        return Err(());
    }
    let Some(key) = shortcut::canonical_key(&name) else {
        return Ok(None);
    };
    let m = mods & MODS;
    Ok(Some(Shortcut {
        ctrl: m.contains(gdk::ModifierType::CONTROL_MASK),
        alt: m.contains(gdk::ModifierType::ALT_MASK),
        shift: m.contains(gdk::ModifierType::SHIFT_MASK),
        super_: m.intersects(gdk::ModifierType::SUPER_MASK | gdk::ModifierType::META_MASK),
        key,
    }))
}
