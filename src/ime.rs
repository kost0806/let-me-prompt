//! 입력기(IME)마다 다른 규칙 (GTK 없음, 단위 시험).
//!
//! 앱은 입력기를 직접 부르지 않는다. GTK가 디스플레이와 환경(`GTK_IM_MODULE`, GTK 설정 `gtk-im-module`)을 보고
//! 입력기 모듈을 고르고, 그 모듈이 위젯에 조합 문자열(preedit)과 확정(commit)을 보낸다.
//! GNOME Wayland는 `wayland` 모듈(text-input-v3)이고 그 뒤의 ibus는 컴포지터가 잇는다.
//! X11에서는 `ibus`·`fcitx` 모듈이 입력기 프로그램과 D-Bus로 이야기한다. 입력기 프로그램이 없으면 GTK 기본 입력기다.
//! macOS는 `quartz`, Windows는 `ime` 모듈이 그 OS의 입력기를 잇는다 (D69).
//! 위젯 쪽(조합 추적, 확정 요청, 직접 넣기)은 [`crate::ui`]의 `ime` 모듈이 맡고, 입력기마다 다른 점은 여기의
//! [`InputMethod`] 하나에 모은다.
//!
//! - 확정을 요청(reset)한 뒤 확정이 언제 들어오는가 ([`InputMethod::commit_wait`]): reset 안에서 바로(ibus·fcitx5 GTK 모듈),
//!   다음 메인 루프 이후에 늦게(Wayland text-input, D43 ⑪), 아예 안 옴(GTK 기본 입력기는 조합을 지운다).
//! - 어떤 조합 문자열이 글자가 아니라 입력 과정인가 ([`InputMethod::is_entry_sequence`]): 유니코드 코드 입력 중 문자열
//!   (GTK 기본 입력기 `u1234`, fcitx5 `U+1234`) 등 (D32, D71).
//! - 조합 중에 앱이 쓰려는 키를 입력기가 먼저 쓸 수 있는가 ([`InputMethod::takes_keys`]): 일본어 변환 확정 `Enter`,
//!   중국어 후보 고르기 화살표 (D68).
//!
//! 입력기마다 같은 것은 여기에 두지 않는다. 확정과 조합 지우기의 차례는 입력기마다 다르므로(ibus는 조합 지우기 → 확정,
//! fcitx5는 확정 → 조합 지우기) 위젯 쪽은 그 차례에 기대지 않는다. 키를 누르는 순간 조합을 확정하는 일(ibus-hangul·fcitx5-hangul은
//! `Ctrl`을 누르는 순간)은 위젯이 받는 신호만 바뀌므로 따로 다루지 않는다.
//!
//! 새 입력기를 맞추려면 이 파일에 [`InputMethod`] 구현을 하나 더하고 [`for_module`]에 GTK 모듈 이름을 잇는다.
//! 모르는 모듈은 [`OTHER`]를 쓴다.

use std::time::Duration;

/// 확정을 요청한 뒤 확정이 위젯에 들어오기를 기다리는 기본 최대 시간 (닫기 EXIT-9, 넣기·패널 D43 ⑪·⑫).
pub const COMMIT_WAIT: Duration = Duration::from_millis(150);

/// 입력기 하나의 규칙.
pub trait InputMethod: Sync {
    /// 로그에 쓰는 이름.
    fn name(&self) -> &'static str;

    /// 확정을 요청(reset)한 뒤 확정이 위젯에 들어오기를 기다리는 최대 시간. 확정이 들어오면 그때 바로 끝나므로
    /// reset 안에서 확정하는 입력기도 이 시간을 다 쓰지 않는다. 다 기다려도 안 오면 조합 문자열을 직접 넣는다.
    /// 그보다 늦게 오는 확정은 두 번 들어간다 (그 입력기는 이 값을 늘린다).
    fn commit_wait(&self) -> Duration {
        COMMIT_WAIT
    }

    /// 조합 문자열이 글자가 아니라 입력 과정인가 (유니코드 코드 입력 등). 그런 문자열은 확정되지 않고 지워져도
    /// 직접 넣지 않고(D32), 찾기·기록 검색어에도 끼우지 않는다.
    fn is_entry_sequence(&self, preedit: &str) -> bool;

    /// 이 조합 문자열이 떠 있는 동안 표 키(`Enter`·`Tab`·화살표)를 입력기에 먼저 보일 것인가 (D68). 입력기가 쓰지 않은
    /// 키만 앱이 처리한다. 유니코드 입력과 죽은 키·Compose 표시(`´`, `·`)가 떠 있을 때는 보이지 않는다: 그것을 맡은
    /// GTK 기본 입력기는 모르는 키를 삼킨다 (ibus·fcitx 모듈도 입력기 프로그램에 닿지 못하면 GTK 기본 입력기를 쓴다).
    fn takes_keys(&self, preedit: &str) -> bool {
        // 글자가 아닌 것: 문장 부호·기호, 따로 떨어진 발음 부호 (U+02B0~036F).
        let mark = |c: char| !c.is_alphanumeric() || ('\u{2b0}'..='\u{36f}').contains(&c);
        !self.is_entry_sequence(preedit) && !preedit.chars().all(mark)
    }
}

/// GTK 기본 입력기 (`gtk-im-context-simple`): 입력기 프로그램이 없을 때. 데드 키·Compose·`Ctrl+Shift+U` 유니코드 입력.
/// reset 때 조합을 확정하지 않고 지운다. 통합 시험이 쓰는 입력기다.
pub struct GtkSimple;

/// IBus GTK 모듈 (`ibus`): X11, 또는 `GTK_IM_MODULE=ibus`. ibus-hangul은 reset 안에서 확정한다 (Xvfb에서 확인).
pub struct IBus;

/// fcitx5 GTK 모듈 (`fcitx`, `fcitx5`). fcitx5-hangul은 reset 안에서 확정하고, 확정을 조합 지우기보다 먼저 보낸다 (Xvfb에서 확인).
/// 유니코드 입력(`Ctrl+Shift+U`)은 조합 문자열 `U+ac00`으로 보이고 reset 때 확정하지 않고 지운다 (D71).
pub struct Fcitx;

/// Wayland text-input-v3 (`wayland`). 입력기는 컴포지터가 잇는다 (GNOME은 ibus, KDE·sway 등은 fcitx5나 ibus).
/// 확정이 reset 뒤 늦게(비동기로) 올 수 있다 (D43 ⑪). 뒤에 어느 입력기가 있는지 모르므로 유니코드 입력 문자열은 둘 다 본다.
pub struct WaylandTextInput;

/// macOS 입력기 (`quartz`). reset 안에서 확정한다: 확정 → 조합 지우기 (GTK 4.24 소스에서 확인).
/// 유니코드 입력은 맥의 "Unicode Hex Input" 자판이 조합 문자열 없이 한다.
pub struct Quartz;

/// Windows 입력기 (`ime`, IMM32). reset은 조합을 취소하고 확정하지 않는다 (GTK 4.24 소스에서 확인): 조합 문자열을 직접 넣는다.
/// 유니코드 코드 입력은 조합 문자열로 보이지 않는다.
pub struct WindowsIme;

/// 그 밖의 모듈 (kime·uim 등)이나 아직 모를 때. 아는 규칙을 모두 쓴다 (유니코드 입력 문자열은 `u…`와 `U+…` 둘 다).
pub struct Other;

pub static GTK_SIMPLE: GtkSimple = GtkSimple;
pub static IBUS: IBus = IBus;
pub static FCITX: Fcitx = Fcitx;
pub static WAYLAND: WaylandTextInput = WaylandTextInput;
pub static QUARTZ: Quartz = Quartz;
pub static WINDOWS: WindowsIme = WindowsIme;
pub static OTHER: Other = Other;

/// GTK 입력기 모듈 이름(`GtkIMMulticontext`의 context id)에 맞는 규칙.
pub fn for_module(id: &str) -> &'static dyn InputMethod {
    match id {
        "gtk-im-context-simple" => &GTK_SIMPLE,
        "ibus" => &IBUS,
        "fcitx" | "fcitx5" => &FCITX,
        "wayland" => &WAYLAND,
        "quartz" => &QUARTZ,
        "ime" => &WINDOWS,
        _ => &OTHER,
    }
}

/// GTK 기본 입력기(GtkIMContextSimple)의 유니코드 입력(`Ctrl+Shift+U`) 중 문자열: `u` + 16진수 (D32).
/// ibus·fcitx GTK 모듈도 입력기 프로그램에 닿지 못하면 키를 GTK 기본 입력기에 넘기므로 이 모양이 올 수 있다.
fn is_u_hex(s: &str) -> bool {
    s.strip_prefix('u').is_some_and(is_hex)
}

/// fcitx5 유니코드 입력(`Ctrl+Shift+U`, unicode 애드온) 중 문자열: `U+` + 16진수 (`U+`, `U+a`, …, `U+ac00`, Xvfb에서 확인. D71).
fn is_u_plus_hex(s: &str) -> bool {
    s.strip_prefix("U+").is_some_and(is_hex)
}

fn is_hex(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl InputMethod for GtkSimple {
    fn name(&self) -> &'static str {
        "GTK 기본 입력기"
    }
    fn is_entry_sequence(&self, preedit: &str) -> bool {
        is_u_hex(preedit)
    }
    fn takes_keys(&self, _preedit: &str) -> bool {
        false
    }
}

impl InputMethod for IBus {
    fn name(&self) -> &'static str {
        "ibus"
    }
    fn is_entry_sequence(&self, preedit: &str) -> bool {
        is_u_hex(preedit)
    }
}

impl InputMethod for Fcitx {
    fn name(&self) -> &'static str {
        "fcitx5"
    }
    fn is_entry_sequence(&self, preedit: &str) -> bool {
        is_u_hex(preedit) || is_u_plus_hex(preedit)
    }
}

impl InputMethod for WaylandTextInput {
    fn name(&self) -> &'static str {
        "Wayland text-input"
    }
    fn is_entry_sequence(&self, preedit: &str) -> bool {
        is_u_hex(preedit) || is_u_plus_hex(preedit)
    }
}

impl InputMethod for Quartz {
    fn name(&self) -> &'static str {
        "macOS 입력기"
    }
    fn is_entry_sequence(&self, _preedit: &str) -> bool {
        false
    }
}

impl InputMethod for WindowsIme {
    fn name(&self) -> &'static str {
        "Windows 입력기"
    }
    fn is_entry_sequence(&self, _preedit: &str) -> bool {
        false
    }
}

impl InputMethod for Other {
    fn name(&self) -> &'static str {
        "그 밖의 입력기"
    }
    fn is_entry_sequence(&self, preedit: &str) -> bool {
        is_u_hex(preedit) || is_u_plus_hex(preedit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_names() {
        assert_eq!(
            for_module("gtk-im-context-simple").name(),
            GTK_SIMPLE.name()
        );
        assert_eq!(for_module("ibus").name(), IBUS.name());
        assert_eq!(for_module("fcitx").name(), FCITX.name());
        assert_eq!(for_module("fcitx5").name(), FCITX.name());
        assert_eq!(for_module("wayland").name(), WAYLAND.name());
        assert_eq!(for_module("quartz").name(), QUARTZ.name());
        assert_eq!(for_module("ime").name(), WINDOWS.name());
        for id in ["kime", "uim", "xim", ""] {
            assert_eq!(for_module(id).name(), OTHER.name(), "{id}");
        }
    }

    #[test]
    fn commit_wait_default() {
        for id in ["gtk-im-context-simple", "ibus", "fcitx", "wayland", "kime"] {
            assert_eq!(for_module(id).commit_wait(), COMMIT_WAIT, "{id}");
        }
    }

    #[test]
    fn unicode_entry_u_hex() {
        for id in ["gtk-im-context-simple", "ibus", "fcitx", "wayland", "kime"] {
            let im = for_module(id);
            for s in ["u", "u1", "uac00", "uAC00", "u1f600"] {
                assert!(im.is_entry_sequence(s), "{id} {s:?}");
            }
            for s in ["", "한", "ㅎ", "´", "ug", "u 1", "xu12", "U"] {
                assert!(!im.is_entry_sequence(s), "{id} {s:?}");
            }
        }
    }

    #[test]
    fn unicode_entry_u_plus_hex() {
        // fcitx5 unicode 애드온 (D71). Wayland 뒤에도 fcitx5가 있을 수 있고, 모르는 입력기는 아는 규칙을 모두 쓴다.
        for id in ["fcitx", "fcitx5", "wayland", "kime"] {
            let im = for_module(id);
            for s in ["U+", "U+a", "U+ac0", "U+ac00", "U+AC00", "U+1f600"] {
                assert!(im.is_entry_sequence(s), "{id} {s:?}");
            }
            for s in [
                "U", "U+g", "U+ 1", "U+한", "u+ac00", "+ac00", "xU+12", "U+ac00 ",
            ] {
                assert!(!im.is_entry_sequence(s), "{id} {s:?}");
            }
        }
        // GTK 기본 입력기와 ibus는 이 모양을 보이지 않으므로 글자로 본다.
        for id in ["gtk-im-context-simple", "ibus"] {
            assert!(!for_module(id).is_entry_sequence("U+ac00"), "{id}");
        }
    }
    #[test]
    fn keys_go_to_input_method_first() {
        for id in ["ibus", "fcitx", "wayland", "quartz", "ime", "kime"] {
            let im = for_module(id);
            for s in [
                "한",
                "ㅎ",
                "にほん",
                "n",
                "nihao",
                "你好",
                "việt",
                "ㄋㄧˇ",
                "ni hao",
            ] {
                assert!(im.takes_keys(s), "{id} {s}");
            }
            // 죽은 키, Compose.
            for s in ["", "´", "ˇ", "~", "·", "\u{301}"] {
                assert!(!im.takes_keys(s), "{id} {s:?}");
            }
        }
        assert!(!for_module("ibus").takes_keys("u1f600"));
        assert!(!for_module("gtk-im-context-simple").takes_keys("한"));
        // 맥·윈도우 입력기는 유니코드 코드를 조합 문자열로 보이지 않는다: `u`는 글자다 (베트남어, 병음).
        for id in ["quartz", "ime"] {
            assert!(!for_module(id).is_entry_sequence("u"), "{id}");
        }
    }
}
