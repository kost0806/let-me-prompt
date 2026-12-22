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
/// 첫 자판이 라틴 글자가 아니면(러시아어·그리스어 등) 함께 켜 둔 라틴 자판의 같은 글쇠를 쓴다: `Ctrl+ы` = `Ctrl+S` (D68).
fn base_key_name(display: &gdk::Display, keycode: u32, keyval: gdk::Key) -> Option<String> {
    let known = |n: &str| shortcut::is_modifier_key(n) || shortcut::canonical_key(n).is_some();
    let name = first_layout_name(display, keycode, keyval)?;
    if known(&name) {
        return Some(name);
    }
    // 자판 표를 읽지 못한 GDK(윈도우에서 자판 DLL을 못 열 때 등)는 모르는 글쇠라고 답한다: 이벤트가 준 값을 쓴다.
    if let Some(n) = keyval.to_lower().name().filter(|n| known(n)) {
        return Some(n.to_string());
    }
    let latin = display
        .map_keycode(keycode)
        .into_iter()
        .flatten()
        .filter(|(k, key)| k.level() == 0 && key.to_unicode().is_some_and(|c| c.is_ascii_graphic()))
        .min_by_key(|(k, _)| k.group())
        .and_then(|(_, key)| key.name());
    Some(latin.map_or(name, |n| n.to_string()))
}

fn first_layout_name(display: &gdk::Display, keycode: u32, keyval: gdk::Key) -> Option<String> {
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
    let (ctrl, alt, shift, super_) = mod_flags(mods);
    Ok(Some(Shortcut {
        ctrl,
        alt,
        shift,
        super_,
        key,
    }))
}

/// 수식키 비트 → (Ctrl, Alt, Shift, Super).
///
/// X11에서는 Alt 키가 Mod1(`ALT_MASK`)과 함께 가상 수식키 Meta(`META_MASK`)로도 잡히는 키맵이 흔하다
/// (xkb 기본 `altwin`: Alt_L이 Mod1 + Meta). 그래서 Alt와 함께 온 Meta는 Super로 보지 않는다 (D32):
/// 그렇지 않으면 `Alt+X`가 `Alt+Super+X`가 되어 `Alt+↑` 같은 단축키가 듣지 않는다.
/// Alt 없이 온 Meta(Super 키가 Meta로 잡히는 키맵)는 지금처럼 Super다.
fn mod_flags(mods: gdk::ModifierType) -> (bool, bool, bool, bool) {
    let m = effective_mods(mods);
    (
        m.contains(gdk::ModifierType::CONTROL_MASK),
        m.contains(gdk::ModifierType::ALT_MASK),
        m.contains(gdk::ModifierType::SHIFT_MASK),
        m.contains(gdk::ModifierType::SUPER_MASK),
    )
}

/// 단축키 판단용 수식키: Ctrl·Alt·Shift·Super만 남긴다. Meta는 Alt와 함께 오면 버리고(X11 Alt의 Meta),
/// 혼자 오면 Super로 본다 ([`mod_flags`]). 맥의 Meta는 ⌘이고 Ctrl과 같게 본다 (D69: `⌘+Enter` = `Ctrl+Enter`).
/// 수식키를 직접 비교하는 곳(`Alt+↑` 등)도 이것을 쓴다.
pub fn effective_mods(mods: gdk::ModifierType) -> gdk::ModifierType {
    effective_mods_on(cfg!(target_os = "macos"), mods)
}

fn effective_mods_on(mac: bool, mods: gdk::ModifierType) -> gdk::ModifierType {
    let mut m = mods & MODS;
    if m.contains(gdk::ModifierType::META_MASK) {
        m.remove(gdk::ModifierType::META_MASK);
        if mac {
            m.insert(gdk::ModifierType::CONTROL_MASK);
        } else if !m.contains(gdk::ModifierType::ALT_MASK) {
            m.insert(gdk::ModifierType::SUPER_MASK);
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use gdk::ModifierType as M;

    /// D69: 맥에서 GDK는 ⌘을 Meta, ⌥을 Alt로 준다.
    #[test]
    fn command_is_ctrl_on_mac() {
        let on_mac = |m| effective_mods_on(true, m);
        assert_eq!(on_mac(M::META_MASK), M::CONTROL_MASK);
        assert_eq!(on_mac(M::CONTROL_MASK), M::CONTROL_MASK);
        assert_eq!(
            on_mac(M::META_MASK | M::ALT_MASK),
            M::CONTROL_MASK | M::ALT_MASK
        );
        assert_eq!(on_mac(M::ALT_MASK), M::ALT_MASK);
        assert_eq!(effective_mods_on(false, M::META_MASK), M::SUPER_MASK);
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn alt_with_meta_is_not_super() {
        // D32: X11에서 Alt에 함께 붙는 Meta.
        assert_eq!(
            mod_flags(M::ALT_MASK | M::META_MASK),
            (false, true, false, false)
        );
        assert_eq!(
            mod_flags(M::ALT_MASK | M::META_MASK | M::CONTROL_MASK),
            (true, true, false, false)
        );
        // Alt 없이 온 Meta는 Super, Super는 언제나 Super.
        assert_eq!(mod_flags(M::META_MASK), (false, false, false, true));
        assert_eq!(mod_flags(M::SUPER_MASK), (false, false, false, true));
        assert_eq!(
            mod_flags(M::ALT_MASK | M::META_MASK | M::SUPER_MASK),
            (false, true, false, true)
        );
        assert_eq!(
            mod_flags(M::SHIFT_MASK | M::LOCK_MASK),
            (false, false, true, false)
        );
        assert_eq!(mod_flags(M::empty()), (false, false, false, false));
        // 직접 비교하는 곳 (HIST-9 `Alt+↑`).
        assert_eq!(effective_mods(M::ALT_MASK | M::META_MASK), M::ALT_MASK);
        assert_eq!(effective_mods(M::META_MASK), M::SUPER_MASK);
        assert_eq!(effective_mods(M::ALT_MASK | M::BUTTON1_MASK), M::ALT_MASK);
    }
}
