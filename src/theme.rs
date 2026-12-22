//! 색 토큰과 GTK CSS 생성 (§4.7).

use crate::locale::Script;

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
    /// 원문 이미지 링크 줄의 경로 (`](` `)` 사이). 기호 색보다 진하고 본문보다 조금 흐리다 (시안 ImagePaste).
    pub link_path: &'static str,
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
    // 안내 줄 경고(노랑, CFG-4)·정보(파랑, WIN-11) 상태.
    pub warn_bg: &'static str,
    pub warn_border: &'static str,
    pub warn_fg: &'static str,
    pub warn_icon: &'static str,
    pub warn_kbd_border: &'static str,
    pub info_bg: &'static str,
    pub info_border: &'static str,
    pub info_fg: &'static str,
    pub info_icon: &'static str,
    pub info_btn_border: &'static str,
    pub info_code: &'static str,
    // 설정 창 (SET-*).
    pub set_bg: &'static str,
    pub set_bar_bg: &'static str,
    pub set_bar_border: &'static str,
    pub list_bg: &'static str,
    pub list_border: &'static str,
    pub row_sep: &'static str,
    pub subtitle: &'static str,
    pub heading: &'static str,
    pub nav_bg: &'static str,
    pub seg_bg: &'static str,
    pub seg_active_bg: &'static str,
    pub seg_fg: &'static str,
    pub control_border: &'static str,
    pub switch_off: &'static str,
    pub capture_bg: &'static str,
    pub capture_fg: &'static str,
    pub ok_fg: &'static str,
    pub ok_icon: &'static str,
    pub danger_fg: &'static str,
    pub danger_border: &'static str,
    // 기록 패널 (HIST-3, 시안 History). 다크 값은 §4.7 "구현 단계에서 정함".
    pub hist_bg: &'static str,
    pub hist_sel_bg: &'static str,
    pub hist_sel_meta: &'static str,
    pub pin: &'static str,
    /// 눌린 상단 바 버튼 (기록 패널이 열린 동안의 기록 버튼).
    pub active_btn_bg: &'static str,
    pub active_btn_fg: &'static str,
    pub placeholder: &'static str,
    pub primary_bg: &'static str,
    pub primary_border: &'static str,
    pub primary_fg: &'static str,
    // 찾기·바꾸기 (EDIT-9, 시안 Find 안 B). 지금 결과는 선택 색 그대로.
    /// 다른 결과 바탕 (호박색).
    pub find_match: &'static str,
    /// 편집 영역 오른쪽 위에 뜨는 찾기 상자 테두리·그림자.
    pub find_border: &'static str,
    pub find_shadow: &'static str,
    /// 찾기 상자의 [바꾸기]·[모두 바꾸기] 바탕.
    pub find_btn_bg: &'static str,
    // 코드 블록 문법 강조 (SYN-3): 채도 낮은 6색. 본문 배경·코드 배경·원문 줄 배경 위에서 대비 4.5:1 이상 (테스트 `syntax_contrast`).
    pub syn_keyword: &'static str,
    pub syn_string: &'static str,
    pub syn_comment: &'static str,
    /// 숫자·상수, diff의 뺀 줄.
    pub syn_number: &'static str,
    pub syn_type: &'static str,
    pub syn_func: &'static str,
}

pub const LIGHT: Palette = Palette {
    editor_bg: "#ffffff",
    bar_bg: "#f6f6f8",
    divider: "#e3e3e8",
    text: "#24242a",
    syntax: "#6e6e78",
    link_path: "#3d3d45",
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
    warn_bg: "#fdf3dc",
    warn_border: "#f0dca8",
    warn_fg: "#6b4400",
    warn_icon: "#9c6500",
    warn_kbd_border: "#e0c98e",
    info_bg: "#e8f0fb",
    info_border: "#c5d8f3",
    info_fg: "#1a4f8f",
    info_icon: "#1c71d8",
    info_btn_border: "#a9c5ec",
    info_code: "#24242a",
    set_bg: "#f6f6f8",
    set_bar_bg: "#f0f0f3",
    set_bar_border: "#e0e0e5",
    list_bg: "#ffffff",
    list_border: "#e3e3e8",
    row_sep: "#ececf0",
    subtitle: "#62626b",
    heading: "#3d3d45",
    nav_bg: "#e2e2e7",
    seg_bg: "#ececf0",
    seg_active_bg: "#ffffff",
    seg_fg: "#3d3d45",
    control_border: "#d6d6dc",
    switch_off: "#d0d0d6",
    capture_bg: "#f3f7fd",
    capture_fg: "#1a5fb4",
    ok_fg: "#1b6e3c",
    ok_icon: "#26a269",
    danger_fg: "#a51d2d",
    danger_border: "#eba9a9",
    hist_bg: "#fbfbfc",
    hist_sel_bg: "#e3edfb",
    hist_sel_meta: "#3d4f6a",
    pin: "#c88800",
    active_btn_bg: "#e3edfb",
    active_btn_fg: "#1a5fb4",
    placeholder: "#75757e",
    primary_bg: "#1c71d8",
    primary_border: "#1a5fb4",
    primary_fg: "#ffffff",
    find_match: "#f8e3a0",
    find_border: "#d2d2d8",
    find_shadow: "0 4px 14px rgba(0,0,0,0.14)",
    find_btn_bg: "#ffffff",
    syn_keyword: "#8b3a7e",
    syn_string: "#2f7034",
    syn_comment: "#62626b",
    syn_number: "#a1461a",
    syn_type: "#1f6b80",
    syn_func: "#2d5bb0",
};

/// 다크 값. 시안(Dark.dc.html)에 없는 오류 상태 색은 여기서 정했다 (§4.7 "구현 단계에서 정함").
pub const DARK: Palette = Palette {
    editor_bg: "#1e1e22",
    bar_bg: "#28282d",
    divider: "#36363c",
    text: "#e9e9ec",
    syntax: "#9a9aa5",
    // 시안 Dark에는 이미지 줄이 없다: Dark의 본문(#e9e9ec)보다 한 단계 흐린 kbd 글자색.
    link_path: "#dcdce2",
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
    warn_bg: "#3a3120",
    warn_border: "#5f4c1e",
    warn_fg: "#f6d58e",
    warn_icon: "#e5a50a",
    warn_kbd_border: "#6b5a2e",
    info_bg: "#1f2d40",
    info_border: "#2e4767",
    info_fg: "#a9c9f2",
    info_icon: "#78aeed",
    info_btn_border: "#3e6191",
    info_code: "#e9e9ec",
    set_bg: "#242428",
    set_bar_bg: "#2b2b30",
    set_bar_border: "#36363c",
    list_bg: "#1e1e22",
    list_border: "#36363c",
    row_sep: "#2e2e34",
    subtitle: "#a3a3ad",
    heading: "#c4c4cc",
    nav_bg: "#36363c",
    seg_bg: "#2e2e34",
    seg_active_bg: "#4a4a52",
    seg_fg: "#d0d0d6",
    control_border: "#45454d",
    switch_off: "#4a4a52",
    capture_bg: "rgba(120,174,237,0.10)",
    capture_fg: "#99c1f1",
    ok_fg: "#8ff0a4",
    ok_icon: "#26a269",
    danger_fg: "#ff9ea5",
    danger_border: "#8c3d45",
    hist_bg: "#232327",
    hist_sel_bg: "#263852",
    hist_sel_meta: "#b9cbe6",
    pin: "#e5a50a",
    active_btn_bg: "#263852",
    active_btn_fg: "#99c1f1",
    placeholder: "#8b8b95",
    // 다크에서도 흰 글자 대비 4.5:1을 지키려고 라이트와 같은 진한 강조색 바탕을 쓴다.
    primary_bg: "#1c71d8",
    primary_border: "#3584e4",
    primary_fg: "#ffffff",
    // 시안(#5a4818)보다 조금 어둡게: 흐린 글자·기호도 선택 색 위만큼 읽히게 (시험 `find_match_contrast`).
    find_match: "#4a3b14",
    find_border: "#45454d",
    find_shadow: "0 4px 14px rgba(0,0,0,0.5)",
    find_btn_bg: "#2e2e34",
    syn_keyword: "#dd9fd3",
    syn_string: "#9ccc8c",
    syn_comment: "#b0b0b9",
    syn_number: "#ecae86",
    syn_type: "#82c6d4",
    syn_func: "#9cbcf0",
};

pub fn palette(s: Scheme) -> &'static Palette {
    match s {
        Scheme::Light => &LIGHT,
        Scheme::Dark => &DARK,
    }
}

/// 편집 영역 배경 위에 겹쳐 `code_bg`가 되는 반투명 색 `rgba(r,g,b,a)` (가장 옅은 불투명도).
///
/// 인라인 코드 배경은 글자 태그로 그리는데, GTK는 태그 배경을 BelowText 층(찾기 결과·원문 줄 배경) **위에** 그린다.
/// 불투명하면 인라인 코드 안의 찾기 결과가 가려지므로 반투명으로 겹친다: 보통 배경 위에서는 `code_bg`와 같은 색 (EDIT-9).
pub fn code_tag_bg(p: &Palette) -> String {
    let (Some(b), Some(t)) = (hex_rgb(p.editor_bg), hex_rgb(p.code_bg)) else {
        return p.code_bg.to_string();
    };
    let (rgb, a) = translucent(b, t);
    format!("rgba({},{},{},{a:.3})", rgb[0], rgb[1], rgb[2])
}

fn hex_rgb(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#').filter(|h| h.len() == 6)?;
    let v = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([v(0)?, v(2)?, v(4)?])
}

/// `bg` 위에 불투명도 `a`로 겹쳐 `target`이 되는 (색, a). 채널마다 색이 0~255 안에 들어오는 가장 작은 `a`를 고른다.
fn translucent(bg: [u8; 3], target: [u8; 3]) -> ([u8; 3], f64) {
    let mut a: f64 = 0.0;
    for (b, t) in bg.iter().zip(target) {
        let (b, t) = (f64::from(*b), f64::from(t));
        let need = if t > b {
            (t - b) / (255.0 - b)
        } else if t < b {
            (b - t) / b
        } else {
            0.0
        };
        a = a.max(need);
    }
    if a <= 0.0 {
        return (target, 0.0);
    }
    // 소수 셋째 자리로 올려 쓴다 (CSS 문자열과 같은 값).
    let a = ((a * 1000.0).ceil() / 1000.0).min(1.0);
    let mut c = [0u8; 3];
    for i in 0..3 {
        let (b, t) = (f64::from(bg[i]), f64::from(target[i]));
        c[i] = ((t - (1.0 - a) * b) / a).round().clamp(0.0, 255.0) as u8;
    }
    (c, a)
}

/// 글꼴 후보가 다른 OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Os {
    Linux,
    Mac,
    Windows,
}

const OS: Os = if cfg!(windows) {
    Os::Windows
} else if cfg!(target_os = "macos") {
    Os::Mac
} else {
    Os::Linux
};

/// 그 글자 체계의 본문 글꼴 후보 (CFG-4). Pango가 앞에서부터 있는 것을 고르고, 없으면 대체 글꼴을 쓴다.
/// 맥·윈도우는 OS에 들어 있는 글꼴이 먼저다 (D69).
fn script_fonts(os: Os, script: Script) -> &'static [&'static str] {
    use Script::*;
    match (os, script) {
        (Os::Linux, Korean) => &[
            "Noto Sans CJK KR",
            "Noto Sans KR",
            "Source Han Sans KR",
            "NanumGothic",
            "Nanum Gothic",
        ],
        (Os::Linux, Japanese) => &[
            "Noto Sans CJK JP",
            "Noto Sans JP",
            "Source Han Sans JP",
            "IPAexGothic",
            "IPAGothic",
            "TakaoPGothic",
        ],
        (Os::Linux, ChineseSimplified) => &[
            "Noto Sans CJK SC",
            "Noto Sans SC",
            "Source Han Sans SC",
            "WenQuanYi Micro Hei",
            "WenQuanYi Zen Hei",
        ],
        (Os::Linux, ChineseTraditional) => &[
            "Noto Sans CJK TC",
            "Noto Sans TC",
            "Source Han Sans TC",
            "WenQuanYi Micro Hei",
        ],
        (Os::Mac, Korean) => &["Apple SD Gothic Neo", "Noto Sans CJK KR", "Noto Sans KR"],
        (Os::Mac, Japanese) => &["Hiragino Sans", "Hiragino Kaku Gothic ProN"],
        (Os::Mac, ChineseSimplified) => &["PingFang SC", "Hiragino Sans GB"],
        (Os::Mac, ChineseTraditional) => &["PingFang TC", "Heiti TC"],
        (Os::Windows, Korean) => &["Malgun Gothic", "Noto Sans CJK KR", "Noto Sans KR"],
        (Os::Windows, Japanese) => &["Yu Gothic UI", "Meiryo"],
        (Os::Windows, ChineseSimplified) => &["Microsoft YaHei UI", "Microsoft YaHei"],
        (Os::Windows, ChineseTraditional) => &["Microsoft JhengHei UI", "Microsoft JhengHei"],
    }
}

/// 본문 글꼴 후보: 사용자 언어의 글꼴(한중일이 아니면 맥·윈도우의 기본 글꼴), 한글 글꼴, `sans-serif` 순서 (CFG-4, D68).
/// 화면 문구가 한국어라 한글 글꼴은 어느 언어에서든 들어 있다.
fn body_fonts(os: Os, script: Option<Script>) -> Vec<&'static str> {
    let own = match (script, os) {
        (Some(Script::Korean), _) | (None, Os::Linux) => &[],
        (Some(s), _) => script_fonts(os, s),
        (None, Os::Mac) => &["Helvetica Neue"],
        (None, Os::Windows) => &["Segoe UI"],
    };
    [own, script_fonts(os, Script::Korean), &["sans-serif"]].concat()
}

/// 코드 글꼴 후보. 리눅스는 fontconfig의 `monospace`가 사용자가 고른 글꼴이다.
/// 맥·윈도우의 `monospace`는 Courier라 OS의 터미널 글꼴을 앞에 둔다.
fn mono_fonts(os: Os) -> &'static [&'static str] {
    match os {
        Os::Linux => &["monospace"],
        Os::Mac => &["Menlo", "monospace"],
        Os::Windows => &["Cascadia Mono", "Consolas", "monospace"],
    }
}

/// 글꼴 설정 (CFG-2, CFG-4). 설정의 글꼴을 기본 후보 목록 앞에 붙인다.
#[derive(Debug, Clone, PartialEq)]
pub struct Fonts {
    pub body: Vec<String>,
    pub mono: Vec<String>,
    /// 본문 글자 크기 (px).
    pub size: u32,
}

impl Default for Fonts {
    fn default() -> Self {
        Self::new(None, None, 14)
    }
}

fn family_list(first: Option<&str>, defaults: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if let Some(f) = first.map(str::trim).filter(|f| !f.is_empty()) {
        v.push(f.to_string());
    }
    for d in defaults {
        if !v.iter().any(|x| x.eq_ignore_ascii_case(d)) {
            v.push((*d).to_string());
        }
    }
    v
}

fn css_quote(name: &str) -> String {
    let generic = matches!(name, "sans-serif" | "serif" | "monospace");
    if generic {
        name.to_string()
    } else {
        format!("\"{}\"", name.replace(['"', '\\', ';', '{', '}'], ""))
    }
}

impl Fonts {
    pub fn new(body: Option<&str>, mono: Option<&str>, size: u32) -> Self {
        Self::for_script(OS, crate::locale::user_script(), body, mono, size)
    }
    fn for_script(
        os: Os,
        script: Option<Script>,
        body: Option<&str>,
        mono: Option<&str>,
        size: u32,
    ) -> Self {
        Self {
            body: family_list(body, &body_fonts(os, script)),
            mono: family_list(mono, mono_fonts(os)),
            size,
        }
    }
    /// CSS `font-family` 값.
    pub fn body_css(&self) -> String {
        self.body
            .iter()
            .map(|f| css_quote(f))
            .collect::<Vec<_>>()
            .join(", ")
    }
    pub fn mono_css(&self) -> String {
        self.mono
            .iter()
            .map(|f| css_quote(f))
            .collect::<Vec<_>>()
            .join(", ")
    }
    /// Pango 글꼴 이름 목록 (`TextTag::set_family`, `FontDescription`). 쉼표로 잇는다.
    pub fn mono_pango(&self) -> String {
        self.mono.join(",")
    }
    pub fn body_pango(&self) -> String {
        self.body.join(",")
    }
    /// 줄 높이 1.55 근사에 쓰는 줄 간격 (위·아래, 줄바꿈 안). 14px에서 1/1/2px.
    pub fn line_spacing(&self) -> (i32, i32) {
        let s = self.size as f64 / 14.0;
        (
            (s).round().max(1.0) as i32,
            (2.0 * s).round().max(1.0) as i32,
        )
    }
}

thread_local! {
    static FONTS: std::cell::RefCell<Fonts> = std::cell::RefCell::new(Fonts::default());
}

/// 이 프로세스의 글꼴 설정을 정한다 (시작할 때 한 번).
pub fn set_fonts(f: Fonts) {
    FONTS.with(|x| *x.borrow_mut() = f);
}

pub fn fonts() -> Fonts {
    FONTS.with(|x| x.borrow().clone())
}

/// 팔레트로 GTK CSS를 만든다.
pub fn css(p: &Palette) -> String {
    let f = fonts();
    let mut out = editor_css(p, &f);
    out.push_str(&history_css(p, &f));
    out.push_str(&find_css(p));
    out.push_str(&path_css(p));
    out.push_str(&table_css(p));
    out.push_str(&settings_css(p, &f));
    out
}

/// 기록 패널 CSS (HIST-3, 시안 History.dc.html, §4.7 기록 패널 크기).
fn history_css(p: &Palette, f: &Fonts) -> String {
    format!(
        r#"
button.lmp-barbtn.lmp-active, button.lmp-barbtn.lmp-active:hover {{
  background-color: {active_btn_bg};
}}
button.lmp-barbtn.lmp-active .lmp-icon {{
  color: {active_btn_fg};
}}
.lmp-hist {{
  background-color: {hist_bg};
  padding: 8px 12px;
}}
.lmp-hist-search {{
  min-height: 27px;
  padding: 0 10px;
  background-color: {editor_bg};
  border: 1.5px solid {control_border};
  border-radius: 8px;
}}
.lmp-hist-search.lmp-focus {{
  border-color: {accent};
  box-shadow: 0 0 0 3px alpha({accent}, 0.16);
}}
.lmp-hist-search .lmp-icon {{
  color: {muted};
}}
.lmp-hist-search text {{
  font-size: 13px;
  color: {text};
  caret-color: {accent};
  background: none;
}}
.lmp-hist-search text > placeholder {{
  color: {placeholder};
}}
.lmp-hist-count {{
  font-size: 11px;
  color: {subtitle};
}}
.lmp-hist-list, .lmp-hist-list > row {{
  background: none;
}}
scrolledwindow.lmp-hist-listscroll {{
  background: none;
}}
.lmp-hist-list > row {{
  min-height: 32px;
  padding: 3px 8px;
  margin-bottom: 1px;
  border-radius: 6px;
  outline: none;
}}
.lmp-hist-list > row:hover {{
  background-color: alpha({text}, 0.04);
}}
.lmp-hist-list > row:selected {{
  background-color: {hist_sel_bg};
  box-shadow: inset 2px 0 0 {accent};
}}
.lmp-hist-title {{
  font-size: 13px;
  font-weight: 500;
  color: {text};
}}
.lmp-hist-list > row:selected .lmp-hist-title {{
  font-weight: 700;
}}
.lmp-hist-meta {{
  font-size: 11px;
  color: {subtitle};
}}
.lmp-hist-list > row:selected .lmp-hist-meta {{
  color: {hist_sel_meta};
}}
.lmp-pin {{
  color: {pin};
}}
.lmp-hist-preview {{
  background-color: {editor_bg};
  border: 1px solid {divider};
  border-radius: 8px;
  padding: 8px 0 8px 0;
}}
.lmp-hist-pmeta {{
  font-size: 11px;
  color: {subtitle};
  padding: 0 12px;
}}
textview.lmp-hist-view, textview.lmp-hist-view > text {{
  font-family: {body};
  font-size: {view_size}px;
  color: {text};
  background-color: {editor_bg};
}}
.lmp-hist-buttons {{
  padding: 0 12px;
}}
button.lmp-hist-btn {{
  font-size: 12px;
  min-height: 24px;
  padding: 0 10px;
  border: 1px solid {control_border};
  border-radius: 6px;
  background: {editor_bg};
  box-shadow: none;
  color: {text};
}}
button.lmp-hist-btn:hover {{
  background: shade({editor_bg}, 0.97);
}}
button.lmp-hist-btn.lmp-icon-btn {{
  min-width: 26px;
  padding: 0;
}}
button.lmp-hist-btn.lmp-icon-btn .lmp-icon {{
  color: {heading};
}}
button.lmp-hist-btn.lmp-icon-btn.lmp-pinned .lmp-icon {{
  color: {pin};
}}
button.lmp-hist-btn.lmp-primary {{
  font-weight: 500;
  background: {primary_bg};
  border-color: {primary_border};
  color: {primary_fg};
}}
button.lmp-hist-btn.lmp-primary:hover {{
  background: shade({primary_bg}, 0.92);
}}
button.lmp-hist-btn:disabled {{
  opacity: 0.5;
}}
.lmp-hist-empty {{
  font-size: 13px;
  color: {subtitle};
}}
.lmp-hist-empty-title {{
  font-size: 14px;
  font-weight: 700;
  color: {text};
}}
.lmp-hist-notice {{
  font-size: 12px;
  color: {info_fg};
  background-color: {info_bg};
  border: 1px solid {info_border};
  border-radius: 8px;
  padding: 4px 10px;
}}
button.lmp-link {{
  font-size: 12px;
  font-weight: 500;
  min-height: 0;
  padding: 0 2px;
  border: none;
  background: none;
  box-shadow: none;
  color: {accent};
}}
button.lmp-link:hover {{
  text-decoration: underline;
}}
.lmp-hintbar .lmp-hist-hint {{
  color: {hint_fg};
}}
"#,
        active_btn_bg = p.active_btn_bg,
        active_btn_fg = p.active_btn_fg,
        hist_bg = p.hist_bg,
        editor_bg = p.editor_bg,
        control_border = p.control_border,
        accent = p.accent,
        muted = p.muted,
        text = p.text,
        placeholder = p.placeholder,
        subtitle = p.subtitle,
        hist_sel_bg = p.hist_sel_bg,
        hist_sel_meta = p.hist_sel_meta,
        pin = p.pin,
        divider = p.divider,
        body = f.body_css(),
        view_size = f.size as f64 * 12.5 / 14.0,
        heading = p.heading,
        primary_bg = p.primary_bg,
        primary_border = p.primary_border,
        primary_fg = p.primary_fg,
        info_fg = p.info_fg,
        info_bg = p.info_bg,
        info_border = p.info_border,
        hint_fg = p.hint_fg,
    )
}

/// 찾기·바꾸기 상자 CSS (EDIT-9, 시안 Find.dc.html 안 B: 편집 영역 오른쪽 위, 위 가장자리에 붙어 뜬다).
fn find_css(p: &Palette) -> String {
    format!(
        r#"
.lmp-find {{
  padding: 4px 4px 4px 2px;
  background-color: {bar_bg};
  border: 1px solid {find_border};
  border-top-width: 0;
  border-radius: 0 0 8px 8px;
  box-shadow: {find_shadow};
  font-size: 13px;
}}
button.lmp-find-chev {{
  min-width: 18px;
  min-height: 0;
  padding: 0;
  border: none;
  border-radius: 4px;
  background: transparent;
  box-shadow: none;
}}
button.lmp-find-chev:hover {{
  background-color: alpha({bar_fg}, 0.08);
}}
.lmp-find-field {{
  min-height: 24px;
  padding: 0 2px 0 8px;
  background-color: {editor_bg};
  border: 1px solid {control_border};
  border-radius: 6px;
}}
.lmp-find-field.lmp-repl {{
  padding: 0 8px;
}}
.lmp-find-field.lmp-focus {{
  border-color: {accent};
  box-shadow: 0 0 0 2px alpha({accent}, 0.2);
}}
.lmp-find-field.lmp-noresult {{
  border-color: {error_icon};
}}
.lmp-find-field.lmp-noresult.lmp-focus {{
  box-shadow: 0 0 0 2px alpha({error_icon}, 0.16);
}}
.lmp-find-field text {{
  font-size: 13px;
  color: {text};
  caret-color: {accent};
  background: none;
}}
.lmp-find-field text > placeholder {{
  color: {placeholder};
}}
button.lmp-find-case {{
  min-width: 24px;
  min-height: 20px;
  padding: 0;
  border: none;
  border-radius: 4px;
  background: transparent;
  box-shadow: none;
  font-size: 11.5px;
  font-weight: 500;
  color: {bar_fg};
}}
button.lmp-find-case:hover {{
  background-color: alpha({bar_fg}, 0.08);
}}
button.lmp-find-case:checked {{
  background-color: {active_btn_bg};
  color: {active_btn_fg};
}}
.lmp-find-count {{
  font-size: 11px;
  color: {bar_file};
  padding-left: 4px;
}}
.lmp-find-count.lmp-noresult {{
  color: {error_fg};
}}
button.lmp-find-btn {{
  min-width: 26px;
  min-height: 26px;
  padding: 0;
  border: none;
  border-radius: 13px;
  background: transparent;
  box-shadow: none;
}}
button.lmp-find-btn:hover {{
  background-color: alpha({bar_fg}, 0.08);
}}
button.lmp-find-btn:disabled .lmp-icon {{
  color: {hint_sep};
}}
button.lmp-find-act {{
  min-height: 22px;
  padding: 0 7px;
  border: 1px solid {control_border};
  border-radius: 6px;
  background: {find_btn_bg};
  box-shadow: none;
  font-size: 12px;
  color: {text};
}}
button.lmp-find-act:hover {{
  background: shade({find_btn_bg}, 0.97);
}}
button.lmp-find-act:disabled {{
  color: {hint_sep};
}}
"#,
        bar_bg = p.bar_bg,
        find_border = p.find_border,
        find_shadow = p.find_shadow,
        bar_fg = p.bar_fg,
        editor_bg = p.editor_bg,
        control_border = p.control_border,
        accent = p.accent,
        error_icon = p.error_icon,
        text = p.text,
        placeholder = p.placeholder,
        active_btn_bg = p.active_btn_bg,
        active_btn_fg = p.active_btn_fg,
        bar_file = p.bar_file,
        error_fg = p.error_fg,
        hint_sep = p.hint_sep,
        find_btn_bg = p.find_btn_bg,
    )
}

/// 표 도구 막대·표 넣기 창 CSS (TBL-6·8): 경로 목록과 같은 떠 있는 상자, 버튼은 찾기 상자 버튼 모양.
fn table_css(p: &Palette) -> String {
    format!(
        r#"
.lmp-tablebar {{
  padding: 2px;
  background-color: {bar_bg};
  border: 1px solid {find_border};
  border-radius: 8px;
  box-shadow: {find_shadow};
}}
button.lmp-tablebar-btn {{
  min-width: 26px;
  min-height: 26px;
  padding: 0;
  border: none;
  border-radius: 6px;
  background: transparent;
  box-shadow: none;
}}
/* 단축 속성 `background`로 GTK 테마가 눌림·올림 상태에 까는 배경 그림까지 지운다 (설정 창 ✕ 버튼과 같은 까닭). */
button.lmp-tablebar-btn:hover {{
  background: alpha({bar_fg}, 0.08);
}}
button.lmp-tablebar-btn:active {{
  background: alpha({bar_fg}, 0.16);
}}
button.lmp-tablebar-btn:disabled .lmp-icon {{
  color: {hint_sep};
}}
separator.lmp-tablebar-sep {{
  min-width: 1px;
  margin: 5px 2px;
  background-color: {control_border};
}}
popover.lmp-tablepop > contents {{
  padding: 10px 12px;
  background-color: {bar_bg};
  color: {text};
  font-size: 13px;
}}
.lmp-tablepop-title {{
  font-weight: 600;
}}
.lmp-tablepop-size {{
  color: {accent};
  font-weight: 500;
}}
.lmp-tablepop-hint {{
  color: {muted};
  font-size: 11.5px;
}}
popover.lmp-tablepop.lmp-flat > contents {{
  box-shadow: none;
  border-radius: 0;
  border: 1px solid {control_border};
}}
"#,
        bar_bg = p.bar_bg,
        find_border = p.find_border,
        find_shadow = p.find_shadow,
        bar_fg = p.bar_fg,
        hint_sep = p.hint_sep,
        control_border = p.control_border,
        text = p.text,
        accent = p.accent,
        muted = p.muted,
    )
}

/// `@` 경로 자동 완성 목록 CSS (EDIT-10): 커서 아래(또는 위)에 뜨는 작은 목록. 고른 줄은 편집 영역 선택 색.
fn path_css(p: &Palette) -> String {
    format!(
        r#"
.lmp-pathc {{
  padding: 4px;
  background-color: {bar_bg};
  border: 1px solid {find_border};
  border-radius: 8px;
  box-shadow: {find_shadow};
}}
.lmp-pathc-row {{
  padding: 2px 8px;
  border-radius: 5px;
  font-size: 13px;
  color: {text};
}}
.lmp-pathc-row.lmp-sel {{
  background-color: alpha({accent}, 0.25);
}}
.lmp-pathc-note {{
  padding: 2px 8px;
  font-size: 13px;
  color: {muted};
}}
"#,
        bar_bg = p.bar_bg,
        find_border = p.find_border,
        find_shadow = p.find_shadow,
        text = p.text,
        accent = p.accent,
        muted = p.muted,
    )
}

fn editor_css(p: &Palette, f: &Fonts) -> String {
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
window.lmp > .titlebar.lmp-titlebar, window.lmp > windowhandle.lmp-titlebar {{
  min-height: 0;
  padding: 0;
  margin: 0;
  border: none;
  border-radius: 0;
  box-shadow: none;
  background: none;
}}
.lmp-topbar {{
  min-height: 33px; /* + 아래 테두리 1px = 34px (§4.7, 시안 Main) */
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
  font-size: {size}px;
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
textview.lmp-editor.lmp-grid-edit,
textview.lmp-editor.lmp-grid-edit > text {{
  caret-color: transparent;
}}
textview.lmp-editor.lmp-grid-edit > text > selection {{
  background-color: transparent;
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
.lmp-hintbar.lmp-warn {{
  background-color: {warn_bg};
  border-top: 1px solid {warn_border};
  color: {warn_fg};
}}
.lmp-hintbar.lmp-warn .lmp-kbd {{
  border-color: {warn_kbd_border};
}}
.lmp-hintbar .lmp-warn-icon {{
  color: {warn_icon};
}}
.lmp-hintbar.lmp-info {{
  background-color: {info_bg};
  border-top: 1px solid {info_border};
  color: {info_fg};
  padding: 6px 12px;
}}
.lmp-hintbar .lmp-info-icon {{
  color: {info_icon};
}}
.lmp-hintbar .lmp-info-cmd {{
  font-family: {mono};
  font-size: 10.5px;
  color: {info_code};
  padding-left: 20px;
}}
button.lmp-info-btn {{
  font-size: 11px;
  font-weight: 500;
  min-height: 0;
  padding: 1px 8px;
  border-radius: 4px;
  border: 1px solid {info_btn_border};
  background: {kbd_bg};
  box-shadow: none;
  color: {info_fg};
}}
.lmp-hintbar.lmp-info.lmp-notice {{
  padding: 0 12px;
}}
.lmp-hintbar.lmp-notice .lmp-kbd {{
  border-color: {info_btn_border};
}}
button.lmp-flash-btn {{
  font-size: 11px;
  font-weight: 500;
  min-height: 0;
  padding: 1px 8px;
  border-radius: 4px;
  border: 1px solid {warn_kbd_border};
  background: {kbd_bg};
  box-shadow: none;
  color: {warn_fg};
}}
tooltip {{
  font-size: 12px;
}}
"#,
        size = f.size,
        warn_bg = p.warn_bg,
        warn_border = p.warn_border,
        warn_fg = p.warn_fg,
        warn_icon = p.warn_icon,
        warn_kbd_border = p.warn_kbd_border,
        info_bg = p.info_bg,
        info_border = p.info_border,
        info_fg = p.info_fg,
        info_icon = p.info_icon,
        info_btn_border = p.info_btn_border,
        info_code = p.info_code,
        editor_bg = p.editor_bg,
        text = p.text,
        body = f.body_css(),
        mono = f.mono_css(),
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

/// 설정 창 CSS (SET-*, 시안 SettingsGeneral/Edit/Storage).
fn settings_css(p: &Palette, f: &Fonts) -> String {
    format!(
        r#"
window.lmp-settings {{
  background-color: {set_bg};
  color: {text};
  font-family: {body};
  font-size: 13px;
}}
window.lmp-settings.csd {{
  border-radius: 12px;
}}
window.lmp-settings.solid-csd, window.lmp-settings.maximized, window.lmp-settings.tiled {{
  border-radius: 0;
}}
.lmp-set-bar {{
  min-height: 46px;
  padding: 0 8px 0 14px;
  background-color: {set_bar_bg};
  border-bottom: 1px solid {set_bar_border};
  border-radius: 12px 12px 0 0;
}}
window.solid-csd .lmp-set-bar, window.maximized .lmp-set-bar {{
  border-radius: 0;
}}
.lmp-set-title {{
  font-size: 13px;
  font-weight: 700;
}}
.lmp-nav {{
  background-color: {nav_bg};
  border-radius: 9px;
  padding: 3px;
}}
.lmp-nav > button, .lmp-seg > button {{
  min-height: 0;
  min-width: 0;
  border: none;
  box-shadow: none;
  background: transparent;
  color: {seg_fg};
  font-weight: 500;
}}
.lmp-nav > button {{
  font-size: 12.5px;
  padding: 4px 16px;
  border-radius: 6px;
}}
.lmp-nav > button:checked, .lmp-seg > button:checked {{
  background-color: {seg_active_bg};
  color: {text};
  font-weight: 700;
  box-shadow: 0 1px 2px rgba(0,0,0,0.14);
}}
.lmp-seg {{
  background-color: {seg_bg};
  border-radius: 8px;
  padding: 2px;
}}
.lmp-seg > button {{
  font-size: 12px;
  padding: 3px 12px;
  border-radius: 6px;
}}
/* `background`(단축 속성)으로 GTK 테마가 버튼에 까는 배경 그림(background-image)까지 지운다.
   `background-color`만 쓰면 그 그림이 위를 덮어, 시스템 GTK 테마가 다크면 라이트 테마에서도 버튼이 어둡게 남았다. */
button.lmp-set-close {{
  min-width: 28px;
  min-height: 28px;
  padding: 0;
  border: none;
  box-shadow: none;
  border-radius: 14px;
  background: {nav_bg};
  color: {bar_fg};
}}
button.lmp-set-close:hover {{
  background: shade({nav_bg}, 0.94);
}}
button.lmp-set-close:active {{
  background: shade({nav_bg}, 0.88);
}}
.lmp-set-content {{
  padding: 18px 24px 14px 24px;
}}
.lmp-set-heading {{
  font-size: 12.5px;
  font-weight: 700;
  color: {heading};
}}
.lmp-list {{
  background-color: {list_bg};
  border: 1px solid {list_border};
  border-radius: 10px;
}}
.lmp-row {{
  /* GTK min-height는 내용 상자 기준. 시안은 행 50px(여백 8px + 글자 줄 높이 20·16px)인데
     GTK 글자 줄 높이가 조금 커서 여백을 6px로 줄여 50px에 맞춘다. */
  min-height: 38px;
  padding: 6px 14px;
}}
.lmp-row.lmp-row-sep {{
  border-top: 1px solid {row_sep};
}}
.lmp-row.lmp-capture {{
  background-color: {capture_bg};
}}
.lmp-list > .lmp-row:last-child {{
  border-radius: 0 0 10px 10px;
}}
.lmp-row-title {{
  font-size: 13.5px;
  font-weight: 500;
}}
.lmp-row-sub {{
  font-size: 11.5px;
  color: {subtitle};
}}
.lmp-code {{
  font-family: {mono};
  font-size: 11px;
}}
button.lmp-ctl, .lmp-settings dropdown > button {{
  min-height: 0;
  padding: 3px 10px;
  font-size: 12px;
  font-weight: normal;
  color: {text};
  background: {list_bg};
  border: 1px solid {control_border};
  border-radius: 6px;
  box-shadow: none;
}}
.lmp-settings dropdown > button {{
  font-size: 12.5px;
  padding: 4px 10px;
}}
button.lmp-ctl:hover, .lmp-settings dropdown > button:hover {{
  background: shade({list_bg}, 0.97);
}}
button.lmp-step {{
  min-width: 28px;
  min-height: 28px;
  padding: 0;
}}
.lmp-step-value {{
  min-width: 44px;
  font-size: 12.5px;
  font-weight: 500;
}}
entry.lmp-num {{
  min-height: 0;
  min-width: 0;
  padding: 4px 8px;
  font-size: 12.5px;
  color: {text};
  background: {list_bg};
  border: 1px solid {control_border};
  border-radius: 6px;
  box-shadow: none;
  outline: none;
}}
entry.lmp-num:focus-within {{
  border-color: {accent};
}}
.lmp-times {{
  color: {muted};
  font-size: 12.5px;
}}
.lmp-settings switch {{
  min-width: 42px;
  min-height: 24px;
  padding: 0;
  border: none;
  border-radius: 12px;
  background-color: {switch_off};
  box-shadow: none;
}}
.lmp-settings switch:checked {{
  background-color: {accent};
}}
.lmp-settings switch > slider {{
  min-width: 18px;
  min-height: 18px;
  margin: 3px;
  border: none;
  border-radius: 9px;
  background-color: #ffffff;
  box-shadow: 0 1px 2px rgba(0,0,0,0.25);
}}
.lmp-settings switch image {{
  opacity: 0;
}}
.lmp-kbd-big {{
  font-family: {mono};
  font-size: 11.5px;
  background-color: {bar_bg};
  border: 1px solid {kbd_border};
  border-bottom-width: 2px;
  border-radius: 4px;
  padding: 0 6px;
  color: {kbd_fg};
}}
.lmp-capture-text {{
  font-size: 12px;
  font-weight: 500;
  color: {capture_fg};
}}
.lmp-capture-text.lmp-reject {{
  color: {danger_fg};
}}
.lmp-ok {{
  font-size: 12.5px;
  font-weight: 500;
  color: {ok_fg};
}}
.lmp-ok-icon {{
  color: {ok_icon};
}}
.lmp-unknown {{
  font-size: 12.5px;
  font-weight: 500;
  color: {muted};
}}
button.lmp-danger {{
  color: {danger_fg};
  border-color: {danger_border};
  font-weight: 500;
}}
.lmp-note {{
  font-size: 11.5px;
  color: {muted};
}}
.lmp-footer {{
  font-size: 11.5px;
  color: {muted};
}}
.lmp-footer-path {{
  font-family: {mono};
  font-size: 11px;
  color: {heading};
}}
button.lmp-link {{
  min-height: 0;
  padding: 0 2px;
  border: none;
  background: transparent;
  box-shadow: none;
  color: {accent};
  font-size: 11.5px;
  font-weight: 500;
}}
button.lmp-link:hover {{
  text-decoration: underline;
}}
.lmp-settings popover > contents {{
  background-color: {list_bg};
  color: {text};
}}
"#,
        set_bg = p.set_bg,
        text = p.text,
        body = f.body_css(),
        mono = f.mono_css(),
        set_bar_bg = p.set_bar_bg,
        set_bar_border = p.set_bar_border,
        nav_bg = p.nav_bg,
        seg_bg = p.seg_bg,
        seg_active_bg = p.seg_active_bg,
        seg_fg = p.seg_fg,
        bar_fg = p.bar_fg,
        heading = p.heading,
        list_bg = p.list_bg,
        list_border = p.list_border,
        row_sep = p.row_sep,
        capture_bg = p.capture_bg,
        subtitle = p.subtitle,
        control_border = p.control_border,
        accent = p.accent,
        muted = p.muted,
        switch_off = p.switch_off,
        bar_bg = p.bar_bg,
        kbd_border = p.kbd_border,
        kbd_fg = p.kbd_fg,
        capture_fg = p.capture_fg,
        danger_fg = p.danger_fg,
        ok_fg = p.ok_fg,
        ok_icon = p.ok_icon,
        danger_border = p.danger_border,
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
        assert!(c.contains("min-height: 33px; /* + 아래 테두리 1px = 34px"));
        let d = css(&DARK);
        assert!(d.contains("#1e1e22"));
    }

    /// 인라인 코드 태그 배경(EDIT-9): 편집 영역 배경 위에서 `code_bg`와 같게 보이고(±1), 반투명이라 찾기 결과가 비친다.
    #[test]
    fn code_tag_bg_matches_over_editor() {
        for p in [&LIGHT, &DARK] {
            let c = parse_color(&code_tag_bg(p));
            assert!(c.3 > 0.0 && c.3 < 0.2, "{p:?}: 불투명도 {}", c.3);
            let b = parse_color(p.editor_bg);
            let got = over((b.0, b.1, b.2), c);
            let want = parse_color(p.code_bg);
            for (g, w) in [(got.0, want.0), (got.1, want.1), (got.2, want.2)] {
                assert!((g - w).abs() <= 1.0, "{}: {got:?} ≠ {want:?}", p.code_bg);
            }
        }
        assert_eq!(translucent([10, 20, 30], [10, 20, 30]), ([10, 20, 30], 0.0));
    }

    /// `#rrggbb` 또는 `rgba(r,g,b,a)` → (r, g, b, a).
    fn parse_color(c: &str) -> (f64, f64, f64, f64) {
        if let Some(h) = c.strip_prefix('#') {
            let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap() as f64;
            return (v(0), v(2), v(4), 1.0);
        }
        let inner = c.trim_start_matches("rgba(").trim_end_matches(')');
        let p: Vec<f64> = inner
            .split(',')
            .map(|x| x.trim().parse().unwrap())
            .collect();
        (p[0], p[1], p[2], p[3])
    }

    fn over(bg: (f64, f64, f64), fg: (f64, f64, f64, f64)) -> (f64, f64, f64) {
        let a = fg.3;
        (
            bg.0 * (1.0 - a) + fg.0 * a,
            bg.1 * (1.0 - a) + fg.1 * a,
            bg.2 * (1.0 - a) + fg.2 * a,
        )
    }

    /// WCAG 2 대비.
    fn contrast(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
        let lum = |c: (f64, f64, f64)| {
            let l = |v: f64| {
                let v = v / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * l(c.0) + 0.7152 * l(c.1) + 0.0722 * l(c.2)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn syntax_contrast() {
        // SYN-3: 강조 색은 본문 배경, 코드 블록 배경, 코드 배경 위 원문 줄 배경(커서가 블록 안) 모두에서 4.5:1 이상.
        for p in [&LIGHT, &DARK] {
            let rgb = |c: &str| {
                let (r, g, b, _) = parse_color(c);
                (r, g, b)
            };
            let code = rgb(p.code_bg);
            let bgs = [
                rgb(p.editor_bg),
                code,
                over(code, parse_color(p.raw_line_bg)),
            ];
            for c in [
                p.syn_keyword,
                p.syn_string,
                p.syn_comment,
                p.syn_number,
                p.syn_type,
                p.syn_func,
            ] {
                for bg in bgs {
                    let r = contrast(rgb(c), bg);
                    assert!(r >= 4.5, "{c} / {bg:?}: {r:.2}");
                }
            }
        }
    }

    #[test]
    fn find_match_contrast() {
        // EDIT-9: 찾기 결과 바탕(호박색) 위의 글자는 본문 7:1 이상, 흐린 글자·기호·강조 색은 선택 색
        // (`alpha(accent, 0.25)`, editor_css) 위에서보다 덜 읽히지 않는다.
        for p in [&LIGHT, &DARK] {
            let rgb = |c: &str| {
                let (r, g, b, _) = parse_color(c);
                (r, g, b)
            };
            let bg = rgb(p.find_match);
            let (ar, ag, ab) = rgb(p.accent);
            let sel = over(rgb(p.editor_bg), (ar, ag, ab, 0.25));
            let r = contrast(rgb(p.text), bg);
            assert!(r >= 7.0, "본문 {} / {}: {r:.2}", p.text, p.find_match);
            for c in [
                p.muted,
                p.syntax,
                p.accent,
                p.syn_keyword,
                p.syn_string,
                p.syn_comment,
                p.syn_number,
                p.syn_type,
                p.syn_func,
            ] {
                let (r, s) = (contrast(rgb(c), bg), contrast(rgb(c), sel));
                assert!(r >= s, "{c} / {}: {r:.2} < 선택 {s:.2}", p.find_match);
            }
        }
    }

    #[test]
    fn default_fonts_follow_user_language() {
        let first = |s| body_fonts(Os::Linux, s)[0];
        assert_eq!(first(None), "Noto Sans CJK KR");
        assert_eq!(first(Some(Script::Korean)), "Noto Sans CJK KR");
        assert_eq!(first(Some(Script::Japanese)), "Noto Sans CJK JP");
        // 맥·윈도우는 OS 글꼴 (D69). 한중일이 아니면 그 OS의 기본 글꼴이 먼저다.
        let first = |os, s| body_fonts(os, s)[0];
        assert_eq!(first(Os::Mac, Some(Script::Korean)), "Apple SD Gothic Neo");
        assert_eq!(first(Os::Windows, Some(Script::Korean)), "Malgun Gothic");
        assert_eq!(first(Os::Windows, None), "Segoe UI");
        assert_eq!(first(Os::Mac, None), "Helvetica Neue");
        for os in [Os::Linux, Os::Mac, Os::Windows] {
            for s in [
                None,
                Some(Script::Korean),
                Some(Script::Japanese),
                Some(Script::ChineseSimplified),
                Some(Script::ChineseTraditional),
            ] {
                // 화면 문구가 한국어라 한글 글꼴은 언제나 있다.
                let f = body_fonts(os, s);
                let korean = script_fonts(os, Script::Korean);
                assert!(korean.iter().all(|k| f.contains(k)));
                assert_eq!(f.last(), Some(&"sans-serif"));
            }
            assert_eq!(mono_fonts(os).last(), Some(&"monospace"));
        }
    }

    #[test]
    fn fonts_from_config() {
        let f = Fonts::for_script(Os::Linux, None, Some("NanumGothic"), None, 16);
        assert_eq!(f.body[0], "NanumGothic");
        assert_eq!(
            f.body
                .iter()
                .filter(|x| x.as_str() == "NanumGothic")
                .count(),
            1
        );
        assert!(
            f.body_css()
                .starts_with("\"NanumGothic\", \"Noto Sans CJK KR\"")
        );
        assert!(f.body_css().ends_with("sans-serif"));
        assert_eq!(f.mono_css(), "monospace");
        let f = Fonts::for_script(Os::Linux, None, None, Some("JetBrains Mono"), 14);
        assert_eq!(f.mono_pango(), "JetBrains Mono,monospace");
        assert_eq!(f.line_spacing(), (1, 2));
        assert_eq!(Fonts::new(None, None, 28).line_spacing(), (2, 4));
        // 이상한 글자는 CSS에서 뺀다.
        assert_eq!(css_quote("a\";}b"), "\"ab\"");
        set_fonts(Fonts::new(None, None, 18));
        assert!(css(&LIGHT).contains("font-size: 18px"));
        set_fonts(Fonts::default());
    }
}
