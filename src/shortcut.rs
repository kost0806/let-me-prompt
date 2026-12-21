//! 단축키 표현·해석·충돌 판정 (SET-5, CFG-2). GTK 없음.
//!
//! 문자열 형식: `Ctrl+Enter`, `Shift+Esc`, `Ctrl+Alt+R`. 수식키는 `Ctrl`, `Alt`, `Shift`, `Super` (대소문자 무시,
//! `Control`·`Meta`도 받음). 글쇠 이름은 [`canonical_key`]가 정규화한다 (`Return` → `Enter`, `Escape` → `Esc`, 글자는 대문자).
//! GTK 계층은 눌린 키를 **수식키 없이 번역한 글쇠**(`Shift+1`이면 `1`)로 바꿔 [`Shortcut`]을 만든 뒤 같음을 비교한다.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_: bool,
    /// 정규화한 글쇠 이름 ([`canonical_key`]).
    pub key: String,
}

/// 단축키를 거는 동작 (설정 창 편집 페이지의 단축키 줄).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    SaveClose,
    DiscardClose,
    OpenHistory,
    /// 파일 넣기 (FILE-1).
    InsertFile,
}

impl Action {
    pub const ALL: [Action; 4] = [
        Action::SaveClose,
        Action::DiscardClose,
        Action::OpenHistory,
        Action::InsertFile,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Action::SaveClose => "저장하고 닫기",
            Action::DiscardClose => "버리고 닫기",
            Action::OpenHistory => "기록 열기",
            Action::InsertFile => "파일 삽입",
        }
    }

    /// 설정 파일 `[shortcuts]` 표의 키 이름.
    pub fn config_key(self) -> &'static str {
        match self {
            Action::SaveClose => "save_and_close",
            Action::DiscardClose => "discard_and_close",
            Action::OpenHistory => "open_history",
            Action::InsertFile => "insert_file",
        }
    }

    pub fn default_shortcut(self) -> Shortcut {
        let s = match self {
            Action::SaveClose => "Ctrl+Enter",
            Action::DiscardClose => "Shift+Esc",
            Action::OpenHistory => "Ctrl+R",
            Action::InsertFile => "Ctrl+O",
        };
        Shortcut::parse(s).expect("기본 단축키")
    }
}

const NAMED: &[(&str, &str)] = &[
    ("enter", "Enter"),
    ("return", "Enter"),
    ("kp_enter", "Enter"),
    ("iso_enter", "Enter"),
    ("esc", "Esc"),
    ("escape", "Esc"),
    ("space", "Space"),
    ("tab", "Tab"),
    ("iso_left_tab", "Tab"),
    ("backspace", "Backspace"),
    ("delete", "Delete"),
    ("del", "Delete"),
    ("kp_delete", "Delete"),
    ("insert", "Insert"),
    ("ins", "Insert"),
    ("home", "Home"),
    ("kp_home", "Home"),
    ("end", "End"),
    ("kp_end", "End"),
    ("pageup", "PageUp"),
    ("page_up", "PageUp"),
    ("prior", "PageUp"),
    ("pagedown", "PageDown"),
    ("page_down", "PageDown"),
    ("next", "PageDown"),
    ("up", "Up"),
    ("down", "Down"),
    ("left", "Left"),
    ("right", "Right"),
    ("kp_up", "Up"),
    ("kp_down", "Down"),
    ("kp_left", "Left"),
    ("kp_right", "Right"),
    ("menu", "Menu"),
    ("plus", "+"),
    ("minus", "-"),
    ("comma", ","),
    ("period", "."),
    ("slash", "/"),
    ("semicolon", ";"),
    ("apostrophe", "'"),
    ("bracketleft", "["),
    ("bracketright", "]"),
    ("backslash", "\\"),
    ("grave", "`"),
    ("equal", "="),
];

/// 수식키 글쇠 이름 (단축키 캡처 중 이것만 눌리면 계속 기다린다).
pub fn is_modifier_key(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("shift")
        || n.starts_with("control")
        || n.starts_with("alt")
        || n.starts_with("super")
        || n.starts_with("meta")
        || n.starts_with("hyper")
        || n.starts_with("iso_level")
        || n == "caps_lock"
        || n == "num_lock"
        || n == "mode_switch"
        || n == "multi_key"
        || is_input_method_key(&n)
}

/// 입력기를 켜고 끄거나 바꾸는 글쇠 (한/영·한자, 일본어 자판의 변환·무변환·반각/전각 등). GDK 이름, 소문자.
fn is_input_method_key(n: &str) -> bool {
    n.starts_with("hangul")
        || n.starts_with("hiragana")
        || n.starts_with("katakana")
        || n.starts_with("eisu_")
        || n.starts_with("kana_")
        || matches!(
            n,
            "henkan"
                | "henkan_mode"
                | "muhenkan"
                | "zenkaku"
                | "hankaku"
                | "zenkaku_hankaku"
                | "romaji"
                | "kanji"
                | "codeinput"
                | "singlecandidate"
                | "multiplecandidate"
                | "previouscandidate"
        )
}

/// 글쇠 이름을 정규화한다. 모르는 이름이면 `None`.
/// GDK 글쇠 이름(`Return`, `KP_Enter`, `F5`, `a`)과 사람이 쓴 이름(`Enter`, `esc`, `PgUp`은 아님)을 받는다.
pub fn canonical_key(name: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let mut chars = name.chars();
    let first = chars.next()?;
    if chars.next().is_none() {
        // 글자 하나.
        if first.is_control() || first.is_whitespace() {
            return None;
        }
        return Some(first.to_uppercase().collect());
    }
    let lower = name.to_ascii_lowercase();
    if let Some((_, c)) = NAMED.iter().find(|(n, _)| *n == lower) {
        return Some((*c).to_string());
    }
    // F1 ~ F24
    if let Some(n) = lower.strip_prefix('f')
        && let Ok(v) = n.parse::<u32>()
        && (1..=24).contains(&v)
        && !n.starts_with('0')
    {
        return Some(format!("F{v}"));
    }
    // 숫자 키패드 KP_0 ~ KP_9
    if let Some(n) = lower.strip_prefix("kp_")
        && n.len() == 1
        && n.as_bytes()[0].is_ascii_digit()
    {
        return Some(n.to_string());
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    UnknownModifier(String),
    UnknownKey(String),
    NoKey,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::Empty => write!(f, "비어 있음"),
            ParseError::UnknownModifier(m) => write!(f, "모르는 수식키 '{m}'"),
            ParseError::UnknownKey(k) => write!(f, "모르는 키 '{k}'"),
            ParseError::NoKey => write!(f, "수식키만 있음"),
        }
    }
}

impl Shortcut {
    pub fn parse(s: &str) -> Result<Self, ParseError> {
        let s = s.trim();
        if s.is_empty() {
            return Err(ParseError::Empty);
        }
        // `Ctrl++`처럼 글쇠가 `+`인 경우.
        let (mods_part, key_part) = if let Some(rest) = s.strip_suffix("++") {
            (rest, "+")
        } else if s == "+" {
            ("", "+")
        } else {
            match s.rfind('+') {
                Some(i) => (&s[..i], &s[i + 1..]),
                None => ("", s),
            }
        };
        let mut sc = Shortcut {
            ctrl: false,
            alt: false,
            shift: false,
            super_: false,
            key: String::new(),
        };
        if !mods_part.is_empty() {
            for m in mods_part.split('+') {
                match m.trim().to_ascii_lowercase().as_str() {
                    "ctrl" | "control" | "ctl" | "cmd" | "command" => sc.ctrl = true,
                    "alt" | "option" | "opt" => sc.alt = true,
                    "shift" => sc.shift = true,
                    "super" | "meta" | "win" | "logo" => sc.super_ = true,
                    other => return Err(ParseError::UnknownModifier(other.to_string())),
                }
            }
        }
        let key = key_part.trim();
        if key.is_empty() {
            return Err(ParseError::NoKey);
        }
        if is_modifier_key(key)
            || matches!(
                key.to_ascii_lowercase().as_str(),
                "ctrl" | "control" | "cmd" | "command" | "alt" | "option" | "shift" | "super"
            )
        {
            return Err(ParseError::NoKey);
        }
        sc.key = canonical_key(key).ok_or_else(|| ParseError::UnknownKey(key.to_string()))?;
        Ok(sc)
    }

    /// 화면에 보일 이름 ([`shown`]).
    pub fn label(&self) -> String {
        shown(&self.to_string())
    }

    fn any_command_mod(&self) -> bool {
        self.ctrl || self.alt || self.super_
    }

    /// 동작과 상관없이 쓸 수 없는 조합이면 그 이유. 편집 키·글자 입력·입력기와 겹치는 것들.
    pub fn reserved_reason(&self) -> Option<String> {
        let k = self.key.as_str();
        let name = self.label();
        if k == "Esc" && !self.any_command_mod() && !self.shift {
            return Some("Esc 단독은 입력기(조합 취소)와 겹쳐서 지정할 수 없어요".into());
        }
        let is_char = k.chars().count() == 1 || k == "Space";
        if is_char && !self.any_command_mod() {
            return Some(format!("{name}은(는) 글자 입력과 겹쳐요"));
        }
        let editing = [
            "Enter",
            "Tab",
            "Backspace",
            "Delete",
            "Insert",
            "Home",
            "End",
            "PageUp",
            "PageDown",
            "Up",
            "Down",
            "Left",
            "Right",
            "Menu",
        ];
        if editing.contains(&k) && !self.any_command_mod() {
            return Some(format!("{name}은(는) 편집 키와 겹쳐요"));
        }
        if self.ctrl && !self.alt && !self.super_ {
            let what = match (k, self.shift) {
                ("Z", false) => Some("실행 취소"),
                ("Z", true) | ("Y", false) => Some("다시 실행"),
                ("C", false) | ("Insert", false) => Some("복사"),
                ("X", false) => Some("잘라내기"),
                ("V", false) => Some("붙여넣기"),
                ("A", _) => Some("전체 선택"),
                ("U", true) => Some("유니코드 입력"),
                ("F", false) => Some("찾기"),
                (".", false) | (";", false) => Some("이모지 고르기"),
                ("Left" | "Right" | "Up" | "Down" | "Home" | "End" | "Backspace" | "Delete", _) => {
                    Some("단어·문서 단위 이동과 삭제")
                }
                ("PageUp" | "PageDown", _) => Some("화면 단위 이동"),
                ("Tab", _) => Some("포커스 이동"),
                _ => None,
            };
            if let Some(w) = what {
                return Some(format!("{name}은(는) {w}와(과) 겹쳐요"));
            }
        }
        if self.shift && !self.any_command_mod() && matches!(k, "F10") {
            return Some(format!("{name}은(는) 메뉴 열기와 겹쳐요"));
        }
        if self.alt && !self.ctrl && !self.super_ && !self.shift && k == "F4" {
            return Some("Alt+F4는 창 닫기와 겹쳐요".into());
        }
        None
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        if self.super_ {
            f.write_str("Super+")?;
        }
        f.write_str(&self.key)
    }
}

/// 화면에 보일 단축키 글. 맥에서는 그 자판의 이름으로: `Ctrl` → `⌘`, `Alt` → `⌥` (D69. 맥에서 ⌘은 Ctrl과 같게 듣는다).
/// 설정 파일에는 어느 OS에서나 `Ctrl+Enter` 형식([`fmt::Display`])으로 적는다.
pub fn shown(text: &str) -> String {
    shown_on(cfg!(target_os = "macos"), text)
}

fn shown_on(mac: bool, text: &str) -> String {
    if mac {
        text.replace("Ctrl+", "⌘+").replace("Alt+", "⌥+")
    } else {
        text.to_string()
    }
}

/// 찾기 (EDIT-9). 바꿀 수 없다 (편집기 공통 키, [`Shortcut::reserved_reason`]).
pub const FIND: &str = "Ctrl+F";
/// 찾아 바꾸기 (EDIT-9, D55). 바꿀 수 없다. 설정 창에서는 다른 동작에 새로 지정하지 못하게 막지만, 예전 설정 파일이
/// 이미 다른 동작에 이 키를 썼으면 그 동작이 먼저다 (파일을 거부하지 않는다: 호환).
pub const REPLACE: &str = "Ctrl+H";

/// 동작마다의 단축키.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcuts {
    pub save_close: Shortcut,
    pub discard_close: Shortcut,
    pub open_history: Shortcut,
    pub insert_file: Shortcut,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            save_close: Action::SaveClose.default_shortcut(),
            discard_close: Action::DiscardClose.default_shortcut(),
            open_history: Action::OpenHistory.default_shortcut(),
            insert_file: Action::InsertFile.default_shortcut(),
        }
    }
}

impl Shortcuts {
    pub fn get(&self, a: Action) -> &Shortcut {
        match a {
            Action::SaveClose => &self.save_close,
            Action::DiscardClose => &self.discard_close,
            Action::OpenHistory => &self.open_history,
            Action::InsertFile => &self.insert_file,
        }
    }

    pub fn set(&mut self, a: Action, s: Shortcut) {
        match a {
            Action::SaveClose => self.save_close = s,
            Action::DiscardClose => self.discard_close = s,
            Action::OpenHistory => self.open_history = s,
            Action::InsertFile => self.insert_file = s,
        }
    }

    /// 눌린 조합에 해당하는 동작.
    pub fn action_for(&self, pressed: &Shortcut) -> Option<Action> {
        Action::ALL.into_iter().find(|a| self.get(*a) == pressed)
    }

    /// `action`에 `candidate`를 지정해도 되는가 (SET-5). 안 되면 이유.
    pub fn check(&self, action: Action, candidate: &Shortcut) -> Result<(), String> {
        if let Some(r) = candidate.reserved_reason() {
            return Err(r);
        }
        if Shortcut::parse(REPLACE).is_ok_and(|r| &r == candidate) {
            return Err(format!(
                "{}은(는) 찾아 바꾸기와(과) 겹쳐요",
                candidate.label()
            ));
        }
        for other in Action::ALL {
            if other != action && self.get(other) == candidate {
                return Err(format!(
                    "{}은(는) 이미 '{}'에 쓰고 있어요",
                    candidate.label(),
                    other.label()
                ));
            }
        }
        Ok(())
    }

    /// 서로 겹치는 동작이 있는가 (설정 파일 검사용).
    pub fn has_duplicates(&self) -> bool {
        Action::ALL.iter().enumerate().any(|(i, a)| {
            Action::ALL[i + 1..]
                .iter()
                .any(|b| self.get(*a) == self.get(*b))
        })
    }

    /// 파일 넣기 단축키에 `Shift`를 더 눌렀는가 (FILE-3: 반대 방식으로 넣기).
    /// 파일 넣기 단축키에 이미 `Shift`가 있거나, 그 조합이 다른 동작의 단축키면 아니다.
    pub fn is_insert_file_shifted(&self, pressed: &Shortcut) -> bool {
        if !pressed.shift || self.insert_file.shift || self.action_for(pressed).is_some() {
            return false;
        }
        let mut p = pressed.clone();
        p.shift = false;
        p == self.insert_file
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sc(s: &str) -> Shortcut {
        Shortcut::parse(s).unwrap()
    }

    /// D69: 맥의 자판 이름. 설정 파일은 어느 이름이든 읽고 한 가지로 쓴다.
    #[test]
    fn mac_names() {
        assert_eq!(sc("Cmd+Enter"), sc("Ctrl+Enter"));
        assert_eq!(sc("Command+Option+K").to_string(), "Ctrl+Alt+K");
        assert_eq!(Shortcut::parse("Ctrl+Cmd"), Err(ParseError::NoKey));
        assert_eq!(shown_on(true, "찾기 (Ctrl+F)"), "찾기 (⌘+F)");
        assert_eq!(shown_on(true, "Ctrl+Alt+Up"), "⌘+⌥+Up");
        assert_eq!(shown_on(false, "Ctrl+Enter"), "Ctrl+Enter");
    }

    #[test]
    fn parse_and_display_roundtrip() {
        assert_eq!(sc("Ctrl+Enter").to_string(), "Ctrl+Enter");
        assert_eq!(sc("ctrl+return").to_string(), "Ctrl+Enter");
        assert_eq!(sc("shift+escape").to_string(), "Shift+Esc");
        assert_eq!(sc("Shift+Ctrl+r").to_string(), "Ctrl+Shift+R");
        assert_eq!(sc("Ctrl++").to_string(), "Ctrl++");
        assert_eq!(sc("Alt+F5").to_string(), "Alt+F5");
        assert_eq!(sc("Super+KP_Enter").key, "Enter");
    }

    #[test]
    fn parse_errors() {
        assert_eq!(Shortcut::parse(""), Err(ParseError::Empty));
        assert_eq!(Shortcut::parse("Ctrl+"), Err(ParseError::NoKey));
        assert_eq!(Shortcut::parse("Ctrl+Shift"), Err(ParseError::NoKey));
        assert!(matches!(
            Shortcut::parse("Hyper+R"),
            Err(ParseError::UnknownModifier(_))
        ));
        assert!(matches!(
            Shortcut::parse("Ctrl+Banana"),
            Err(ParseError::UnknownKey(_))
        ));
        assert!(matches!(
            Shortcut::parse("Ctrl+F0"),
            Err(ParseError::UnknownKey(_))
        ));
    }

    #[test]
    fn esc_alone_rejected_with_ime_reason() {
        let r = sc("Esc").reserved_reason().unwrap();
        assert!(r.contains("입력기"), "{r}");
        assert!(sc("Shift+Esc").reserved_reason().is_none());
        assert!(sc("Ctrl+Esc").reserved_reason().is_none());
    }

    #[test]
    fn typing_and_editing_keys_rejected() {
        assert!(sc("R").reserved_reason().unwrap().contains("글자 입력"));
        assert!(
            sc("Shift+R")
                .reserved_reason()
                .unwrap()
                .contains("글자 입력")
        );
        assert!(sc("Space").reserved_reason().is_some());
        assert!(sc("Enter").reserved_reason().unwrap().contains("편집 키"));
        assert!(sc("Shift+Tab").reserved_reason().is_some());
        assert!(
            sc("Ctrl+Z")
                .reserved_reason()
                .unwrap()
                .contains("실행 취소")
        );
        assert!(
            sc("Ctrl+Shift+Z")
                .reserved_reason()
                .unwrap()
                .contains("다시 실행")
        );
        assert!(sc("Ctrl+V").reserved_reason().unwrap().contains("붙여넣기"));
        assert!(sc("Ctrl+Shift+U").reserved_reason().is_some());
        assert!(sc("Ctrl+Left").reserved_reason().is_some());
        assert!(sc("Alt+F4").reserved_reason().is_some());
        // 쓸 수 있는 것
        for ok in [
            "Ctrl+Enter",
            "Ctrl+R",
            "Ctrl+S",
            "Alt+Enter",
            "F5",
            "Ctrl+Shift+V",
        ] {
            assert!(sc(ok).reserved_reason().is_none(), "{ok}");
        }
    }

    #[test]
    fn conflicts_between_actions() {
        let s = Shortcuts::default();
        let e = s.check(Action::OpenHistory, &sc("Ctrl+Enter")).unwrap_err();
        assert!(e.contains("저장하고 닫기"), "{e}");
        // 자기 자신과 같은 조합은 괜찮다.
        assert!(s.check(Action::SaveClose, &sc("Ctrl+Enter")).is_ok());
        assert!(s.check(Action::OpenHistory, &sc("Ctrl+J")).is_ok());
        assert!(s.check(Action::DiscardClose, &sc("Esc")).is_err());
        // D55: Ctrl+H는 찾아 바꾸기라 새로 지정할 수 없다. 예전 설정 파일에 있던 것은 그대로 읽는다 (예약 키가 아님).
        let e = s.check(Action::OpenHistory, &sc("Ctrl+H")).unwrap_err();
        assert!(e.contains("찾아 바꾸기"), "{e}");
        assert!(sc("Ctrl+H").reserved_reason().is_none());
        assert!(s.check(Action::OpenHistory, &sc("Ctrl+Shift+H")).is_ok());
    }

    #[test]
    fn action_lookup() {
        let s = Shortcuts::default();
        assert_eq!(s.action_for(&sc("Ctrl+Enter")), Some(Action::SaveClose));
        assert_eq!(s.action_for(&sc("Shift+Esc")), Some(Action::DiscardClose));
        assert_eq!(s.action_for(&sc("Ctrl+R")), Some(Action::OpenHistory));
        assert_eq!(s.action_for(&sc("Ctrl+O")), Some(Action::InsertFile));
        assert_eq!(s.action_for(&sc("Ctrl+S")), None);
        assert!(!s.has_duplicates());
        // 파일 넣기 + Shift = 반대 방식 (FILE-3).
        assert!(s.is_insert_file_shifted(&sc("Ctrl+Shift+O")));
        assert!(!s.is_insert_file_shifted(&sc("Ctrl+O")));
        let mut t = s.clone();
        t.discard_close = sc("Ctrl+Shift+O");
        assert!(!t.is_insert_file_shifted(&sc("Ctrl+Shift+O")));
        // 겹침 검사에 파일 넣기도 들어간다 (D22).
        let mut d = s.clone();
        d.insert_file = sc("Ctrl+R");
        assert!(d.has_duplicates());
        let e = s.check(Action::InsertFile, &sc("Ctrl+R")).unwrap_err();
        assert!(e.contains("기록 열기"), "{e}");
    }

    #[test]
    fn modifier_key_names() {
        assert!(is_modifier_key("Shift_L"));
        assert!(is_modifier_key("Control_R"));
        assert!(is_modifier_key("ISO_Level3_Shift"));
        for k in [
            "Hangul",
            "Hangul_Hanja",
            "Henkan_Mode",
            "Muhenkan",
            "Zenkaku_Hankaku",
            "Hiragana_Katakana",
            "Eisu_toggle",
            "Kana_Lock",
            "Kanji",
        ] {
            assert!(is_modifier_key(k), "{k}");
        }
        assert!(!is_modifier_key("Return"));
    }
}
