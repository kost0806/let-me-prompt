//! 색 토큰과 GTK CSS 생성 (§4.7).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "system" | "auto" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// 실제로 적용된 밝기.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

/// freedesktop `org.freedesktop.appearance color-scheme` 값 해석
/// (0 = 선호 없음, 1 = 다크 선호, 2 = 라이트 선호).
pub fn scheme_from_portal(value: u32) -> Scheme {
    if value == 1 {
        Scheme::Dark
    } else {
        Scheme::Light
    }
}

/// §4.7 색 토큰.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub editor_bg: &'static str,
    pub bar_bg: &'static str,
    pub divider: &'static str,
    pub text: &'static str,
    pub syntax: &'static str,
    pub muted: &'static str,
    pub accent: &'static str,
    /// 원문 줄 배경 (강조색 8% / 12%).
    pub raw_line_bg: &'static str,
    /// 조합 중 글자 배경.
    pub preedit_bg: &'static str,
    pub code_bg: &'static str,
    pub table_border: &'static str,
    pub table_head_bg: &'static str,
    /// 상단 바 제목·아이콘 색.
    pub bar_fg: &'static str,
    /// 상단 바 파일 이름 색.
    pub bar_file: &'static str,
    /// 안내 줄 글자 색.
    pub hint_fg: &'static str,
    pub close_btn_bg: &'static str,
    pub kbd_bg: &'static str,
    pub kbd_border: &'static str,
    pub kbd_fg: &'static str,
    pub hint_sep: &'static str,
    pub error_bg: &'static str,
    pub error_border: &'static str,
    pub error_fg: &'static str,
    pub error_icon: &'static str,
    pub error_btn_border: &'static str,
    pub window_border: &'static str,
}

pub const LIGHT: Palette = Palette {
    editor_bg: "#ffffff",
    bar_bg: "#f6f6f8",
    divider: "#e3e3e8",
    text: "#24242a",
    syntax: "#6e6e78",
    muted: "#5c5c65",
    accent: "#1c71d8",
    raw_line_bg: "rgba(28,113,216,0.08)",
    preedit_bg: "#dbe7f8",
    code_bg: "#f0f0f3",
    table_border: "#d9d9de",
    table_head_bg: "#f6f6f8",
    bar_fg: "#2b2b31",
    bar_file: "#62626b",
    hint_fg: "#5c5c65",
    close_btn_bg: "#e8e8ec",
    kbd_bg: "#ffffff",
    kbd_border: "#d2d2d8",
    kbd_fg: "#3a3a42",
    hint_sep: "#a8a8b0",
    error_bg: "#fdecec",
    error_border: "#f3c4c4",
    error_fg: "#a51d2d",
    error_icon: "#c01c28",
    error_btn_border: "#eba9a9",
    window_border: "rgba(0,0,0,0.14)",
};

/// 다크 값. 시안(Dark.dc.html)에 없는 오류 상태 색은 여기서 정했다 (§4.7 "구현 단계에서 정함").
pub const DARK: Palette = Palette {
    editor_bg: "#1e1e22",
    bar_bg: "#28282d",
    divider: "#36363c",
    text: "#e9e9ec",
    syntax: "#9a9aa5",
    muted: "#a3a3ad",
    accent: "#78aeed",
    raw_line_bg: "rgba(120,174,237,0.12)",
    preedit_bg: "rgba(120,174,237,0.24)",
    code_bg: "#2e2e34",
    table_border: "#3c3c43",
    table_head_bg: "#28282d",
    bar_fg: "#e9e9ec",
    bar_file: "#b0b0b9",
    hint_fg: "#b0b0b9",
    close_btn_bg: "#36363c",
    kbd_bg: "#1e1e22",
    kbd_border: "#45454d",
    kbd_fg: "#dcdce2",
    hint_sep: "#6e6e78",
    error_bg: "#3d2326",
    error_border: "#6b3238",
    error_fg: "#ffb3b8",
    error_icon: "#ff7b84",
    error_btn_border: "#8c3d45",
    window_border: "rgba(255,255,255,0.10)",
};

pub fn palette(s: Scheme) -> &'static Palette {
    match s {
        Scheme::Light => &LIGHT,
        Scheme::Dark => &DARK,
    }
}

/// 본문 글꼴 후보 (CFG-4). fontconfig가 앞에서부터 있는 것을 고르고, 없으면 대체 글꼴을 쓴다.
pub const BODY_FONTS: &str = "\"Noto Sans CJK KR\", \"Noto Sans KR\", \"Source Han Sans KR\", \"NanumGothic\", \"Nanum Gothic\", sans-serif";
pub const MONO_FONTS: &str = "monospace";

/// 팔레트로 GTK CSS를 만든다.
pub fn css(p: &Palette) -> String {
    format!(
        r#"
window.lmp {{
  background-color: {editor_bg};
  color: {text};
  font-family: {body};
}}
window.lmp.csd {{
  border-radius: 12px;
  outline: none;
}}
window.lmp.solid-csd {{
  border-radius: 0;
}}
window.lmp.maximized, window.lmp.tiled, window.lmp.fullscreen {{
  border-radius: 0;
}}
.lmp-topbar {{
  min-height: 34px;
  padding: 0 4px 0 12px;
  background-color: {bar_bg};
  border-bottom: 1px solid {divider};
  border-radius: 12px 12px 0 0;
}}
window.maximized .lmp-topbar, window.tiled .lmp-topbar, window.solid-csd .lmp-topbar {{
  border-radius: 0;
}}
.lmp-appname {{
  font-size: 12px;
  font-weight: 700;
  color: {bar_fg};
}}
.lmp-filename {{
  font-size: 12px;
  color: {bar_file};
}}
.lmp-icon {{
  color: {bar_fg};
}}
button.lmp-barbtn {{
  min-width: 28px;
  min-height: 28px;
  padding: 0;
  margin: 0;
  border: none;
  border-radius: 14px;
  background: transparent;
  box-shadow: none;
  color: {bar_fg};
}}
button.lmp-barbtn:hover {{
  background-color: alpha({bar_fg}, 0.08);
}}
button.lmp-barbtn:active {{
  background-color: alpha({bar_fg}, 0.16);
}}
button.lmp-barbtn.lmp-close {{
  background-color: {close_btn_bg};
}}
button.lmp-barbtn.lmp-close:hover {{
  background-color: shade({close_btn_bg}, 0.94);
}}
textview.lmp-editor {{
  font-family: {body};
  font-size: 14px;
  color: {text};
  background-color: {editor_bg};
}}
textview.lmp-editor > text {{
  background-color: {editor_bg};
  color: {text};
  caret-color: {accent};
}}
textview.lmp-editor > text > selection {{
  background-color: alpha({accent}, 0.25);
  color: {text};
}}
textview.lmp-editor:disabled > text {{
  color: {muted};
}}
scrolledwindow.lmp-scroll {{
  background-color: {editor_bg};
}}
.lmp-hintbar {{
  min-height: 28px;
  padding: 0 12px;
  background-color: {bar_bg};
  border-top: 1px solid {divider};
  border-radius: 0 0 12px 12px;
  font-size: 11.5px;
  color: {hint_fg};
}}
window.maximized .lmp-hintbar, window.tiled .lmp-hintbar, window.solid-csd .lmp-hintbar {{
  border-radius: 0;
}}
.lmp-hintbar.lmp-error {{
  background-color: {error_bg};
  border-top: 1px solid {error_border};
  color: {error_fg};
}}
.lmp-hintbar .lmp-error-icon {{
  color: {error_icon};
}}
.lmp-kbd {{
  font-family: {mono};
  font-size: 10.5px;
  background-color: {kbd_bg};
  border: 1px solid {kbd_border};
  border-bottom-width: 2px;
  border-radius: 4px;
  padding: 0 5px;
  color: {kbd_fg};
}}
.lmp-sep {{
  color: {hint_sep};
  padding: 0 2px;
}}
button.lmp-retry {{
  font-size: 11px;
  font-weight: 500;
  min-height: 0;
  padding: 1px 8px;
  border-radius: 4px;
  border: 1px solid {error_btn_border};
  background: {kbd_bg};
  box-shadow: none;
  color: {error_fg};
}}
tooltip {{
  font-size: 12px;
}}
"#,
        editor_bg = p.editor_bg,
        text = p.text,
        body = BODY_FONTS,
        mono = MONO_FONTS,
        bar_bg = p.bar_bg,
        divider = p.divider,
        bar_fg = p.bar_fg,
        bar_file = p.bar_file,
        close_btn_bg = p.close_btn_bg,
        accent = p.accent,
        muted = p.muted,
        hint_fg = p.hint_fg,
        error_bg = p.error_bg,
        error_border = p.error_border,
        error_fg = p.error_fg,
        error_icon = p.error_icon,
        kbd_bg = p.kbd_bg,
        kbd_border = p.kbd_border,
        kbd_fg = p.kbd_fg,
        hint_sep = p.hint_sep,
        error_btn_border = p.error_btn_border,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_choice() {
        assert_eq!(ThemeChoice::parse("Dark"), Some(ThemeChoice::Dark));
        assert_eq!(ThemeChoice::parse("nope"), None);
    }

    #[test]
    fn portal_values() {
        assert_eq!(scheme_from_portal(1), Scheme::Dark);
        assert_eq!(scheme_from_portal(0), Scheme::Light);
        assert_eq!(scheme_from_portal(2), Scheme::Light);
    }

    #[test]
    fn css_contains_tokens() {
        let c = css(&LIGHT);
        assert!(c.contains("#f6f6f8"));
        assert!(c.contains("min-height: 34px"));
        let d = css(&DARK);
        assert!(d.contains("#1e1e22"));
    }
}
