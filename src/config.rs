//! 설정 값 (CFG-1~4)과 `config.toml` 읽기·쓰기 (SET-3). GTK 없음.
//!
//! - 파일이 없거나 일부 키만 있어도 나머지는 기본값이다 (CFG-1).
//! - 잘못된 값(형식·범위)은 기본값으로 바꾸고 [`Warning`]으로 알린다. 문법 오류면 파일 전체를 기본값으로.
//! - 모르는 키는 조용히 무시한다 (이후 버전 호환).
//! - 쓰기는 `toml_edit`로 **파일을 다시 읽어 그 키 하나만 바꾼 뒤** 쓴다. 사용자가 쓴 주석·항목 순서·
//!   값 뒤 주석이 그대로 남고, 설정 창이 열린 동안 사용자가 파일을 고쳐도 덮어쓰지 않는다.
//!
//! 파일 형식 (모든 키 선택):
//! ```toml
//! [appearance]
//! theme = "system"        # system | light | dark
//! font = ""               # 본문 글꼴 (비우면 시스템 언어에 맞는 기본 글꼴)
//! mono_font = ""          # 고정폭 글꼴 (비우면 monospace)
//! font_size = 14          # 본문 px (제목·코드는 비율대로)
//! syntax_highlight = true # 코드 블록 문법 강조 (SYN-3)
//! fold_code_lines = 30    # 내용이 이보다 긴 코드 블록은 커서 밖에서 접음 (MD-14, 0이면 끔)
//!
//! [window]
//! width = 600
//! height = 320
//! remember_size = true
//!
//! [editing]
//! list_continuation = true
//! path_complete = true   # `@` 뒤 파일 경로 자동 완성 (EDIT-10)
//! indent = "spaces-2"     # spaces-2 | spaces-4 | tab
//!
//! [shortcuts]
//! save_and_close = "Ctrl+Enter"
//! discard_and_close = "Shift+Esc"
//! open_history = "Ctrl+R"
//! insert_file = "Ctrl+O"
//!
//! [history]
//! enabled = true
//! limit = 200
//!
//! [images]
//! keep_days = 7
//! location = "cache"    # cache | project  (IMG-9: 작업 폴더의 .lmp/images)
//!
//! [files]
//! insert = "content"      # content | path  (FILE-3)
//! max_bytes = 262144      # 넣을 파일 크기 한도 (FILE-4)
//! max_lines = 5000
//! [update]
//! check = true          # 편집 창이 3시간에 한 번 새 버전 확인 (UPD-5)
//! ```

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use toml_edit::{DocumentMut, Item, Table, Value};

use crate::files::InsertMode;
use crate::images::Location;
use crate::platform;
use crate::platform::fs::OpenOptionsExt as _;
use crate::shortcut::{Action, Shortcut, Shortcuts};
use crate::theme::ThemeChoice;

pub const FONT_SIZE_MIN: u32 = 10;
pub const FONT_SIZE_MAX: u32 = 28;
pub const WIDTH_MIN: i32 = 360;
pub const WIDTH_MAX: i32 = 7680;
pub const HEIGHT_MIN: i32 = 200;
pub const HEIGHT_MAX: i32 = 4320;
pub const HISTORY_LIMIT_MIN: usize = 10;
pub const HISTORY_LIMIT_MAX: usize = 10_000;
pub const KEEP_DAYS_MIN: u32 = 1;
pub const KEEP_DAYS_MAX: u32 = 365;
/// 코드 블록 접기 기준 줄 수 (MD-14). 0은 끔, 그 밖에는 이 범위.
pub const FOLD_CODE_MIN: u32 = 10;
pub const FOLD_CODE_MAX: u32 = 1000;
/// 설정 창 − / + 한 번에 바뀌는 줄 수.
pub const FOLD_CODE_STEP: u32 = 10;

/// 설정 창의 코드 블록 접기 − / +: 10줄씩, 10 아래는 0(끔), 0에서 +는 10 (MD-14).
pub fn fold_code_step(v: u32, up: bool) -> u32 {
    if up {
        if v == 0 {
            FOLD_CODE_MIN
        } else {
            (v / FOLD_CODE_STEP * FOLD_CODE_STEP + FOLD_CODE_STEP).min(FOLD_CODE_MAX)
        }
    } else if v <= FOLD_CODE_MIN {
        0
    } else {
        (v.div_ceil(FOLD_CODE_STEP) * FOLD_CODE_STEP - FOLD_CODE_STEP).max(FOLD_CODE_MIN)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Indent {
    Spaces2,
    Spaces4,
    Tab,
}

impl Indent {
    pub const ALL: [Indent; 3] = [Indent::Spaces2, Indent::Spaces4, Indent::Tab];

    pub fn unit(self) -> &'static str {
        match self {
            Indent::Spaces2 => "  ",
            Indent::Spaces4 => "    ",
            Indent::Tab => "\t",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Indent::Spaces2 => "스페이스 2칸",
            Indent::Spaces4 => "스페이스 4칸",
            Indent::Tab => "탭",
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Indent::Spaces2 => "spaces-2",
            Indent::Spaces4 => "spaces-4",
            Indent::Tab => "tab",
        }
    }
    fn parse(v: &Value) -> Option<Self> {
        if let Some(i) = v.as_integer() {
            return match i {
                2 => Some(Indent::Spaces2),
                4 => Some(Indent::Spaces4),
                _ => None,
            };
        }
        match v.as_str()?.to_ascii_lowercase().as_str() {
            "spaces-2" | "spaces2" | "2" => Some(Indent::Spaces2),
            "spaces-4" | "spaces4" | "4" => Some(Indent::Spaces4),
            "tab" | "tabs" => Some(Indent::Tab),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub theme: ThemeChoice,
    /// 본문 글꼴 이름. `None` = 시스템 언어에 맞는 기본 글꼴 목록 (CFG-4).
    pub font: Option<String>,
    pub mono_font: Option<String>,
    /// 본문 글자 크기 (px).
    pub font_size: u32,
    /// 코드 블록 문법 강조 (SYN-3, `[appearance] syntax_highlight`).
    pub syntax_highlight: bool,
    /// 내용 줄이 이보다 많은 코드 블록을 커서 밖에서 접는다 (MD-14, `[appearance] fold_code_lines`). 0 = 끔.
    pub fold_code_lines: u32,
    pub width: i32,
    pub height: i32,
    pub remember_size: bool,
    pub list_continuation: bool,
    /// `@` 뒤 파일 경로 자동 완성 (EDIT-10, `[editing] path_complete`). 기본 켬.
    pub path_complete: bool,
    pub indent: Indent,
    pub shortcuts: Shortcuts,
    pub history_enabled: bool,
    pub history_limit: usize,
    /// 이미지 보관 기간 (일, IMG-7). 이미지 기능은 다음 단계에서 쓴다.
    pub image_keep_days: u32,
    /// 이미지 저장 위치 (IMG-9). 기본 캐시 폴더.
    pub image_location: Location,
    /// 파일 넣기 방식 (FILE-3).
    pub file_insert: InsertMode,
    /// 파일 넣기 크기 한도 (FILE-4).
    pub file_max_bytes: u64,
    pub file_max_lines: usize,
    /// 편집 창의 3시간에 한 번 업데이트 확인 (UPD-5, D38·D63). 기본 켬.
    pub update_check: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            font: None,
            mono_font: None,
            font_size: 14,
            syntax_highlight: true,
            fold_code_lines: crate::preview::FOLD_CODE_DEFAULT as u32,
            width: 600,
            height: 320,
            remember_size: true,
            list_continuation: true,
            path_complete: true,
            indent: Indent::Spaces2,
            shortcuts: Shortcuts::default(),
            history_enabled: true,
            history_limit: crate::history::DEFAULT_LIMIT,
            image_keep_days: 7,
            image_location: Location::Cache,
            file_insert: InsertMode::Content,
            file_max_bytes: crate::files::DEFAULT_MAX_BYTES,
            file_max_lines: crate::files::DEFAULT_MAX_LINES,
            update_check: true,
        }
    }
}

/// 설정 항목. 설정 창이 값 하나를 바꿀 때 어느 키를 쓸지 정한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Theme,
    Font,
    MonoFont,
    FontSize,
    SyntaxHighlight,
    FoldCodeLines,
    Width,
    Height,
    RememberSize,
    ListContinuation,
    PathComplete,
    Indent,
    Shortcut(Action),
    HistoryEnabled,
    HistoryLimit,
    ImageKeepDays,
    ImageLocation,
    FileInsert,
    FileMaxBytes,
    FileMaxLines,
    UpdateCheck,
}

impl Field {
    pub fn path(self) -> (&'static str, &'static str) {
        match self {
            Field::Theme => ("appearance", "theme"),
            Field::Font => ("appearance", "font"),
            Field::MonoFont => ("appearance", "mono_font"),
            Field::FontSize => ("appearance", "font_size"),
            Field::SyntaxHighlight => ("appearance", "syntax_highlight"),
            Field::FoldCodeLines => ("appearance", "fold_code_lines"),
            Field::Width => ("window", "width"),
            Field::Height => ("window", "height"),
            Field::RememberSize => ("window", "remember_size"),
            Field::ListContinuation => ("editing", "list_continuation"),
            Field::PathComplete => ("editing", "path_complete"),
            Field::Indent => ("editing", "indent"),
            Field::Shortcut(a) => ("shortcuts", a.config_key()),
            Field::HistoryEnabled => ("history", "enabled"),
            Field::HistoryLimit => ("history", "limit"),
            Field::ImageKeepDays => ("images", "keep_days"),
            Field::ImageLocation => ("images", "location"),
            Field::FileInsert => ("files", "insert"),
            Field::FileMaxBytes => ("files", "max_bytes"),
            Field::FileMaxLines => ("files", "max_lines"),
            Field::UpdateCheck => ("update", "check"),
        }
    }
}

/// 잘못된 값 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// `appearance.font_size` 형태.
    pub key: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct Loaded {
    pub config: Config,
    pub warnings: Vec<Warning>,
    /// 문법 오류 등으로 파일 전체를 쓰지 못함.
    pub error: Option<String>,
}

impl Loaded {
    /// 안내 줄에 보여줄 한 줄 (없으면 `None`).
    pub fn notice(&self) -> Option<String> {
        if let Some(e) = &self.error {
            return Some(format!("설정 파일을 읽지 못해 기본값을 썼어요 ({e})"));
        }
        match self.warnings.as_slice() {
            [] => None,
            [w] => Some(format!(
                "설정 값 {}을(를) 쓸 수 없어 기본값을 썼어요 ({})",
                w.key, w.reason
            )),
            ws => Some(format!(
                "설정 값 {}개를 쓸 수 없어 기본값을 썼어요 ({} 등)",
                ws.len(),
                ws[0].key
            )),
        }
    }
}

/// 파일을 읽는다. 없으면 기본값 (CFG-1).
pub fn load(path: Option<&Path>) -> Loaded {
    let Some(path) = path else {
        return Loaded::default();
    };
    match fs::read(path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(s) => parse(&s),
            Err(_) => Loaded {
                error: Some("UTF-8이 아님".into()),
                ..Default::default()
            },
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Loaded::default(),
        Err(e) => Loaded {
            error: Some(match e.kind() {
                io::ErrorKind::PermissionDenied => "읽기 권한 없음".into(),
                _ => e.to_string(),
            }),
            ..Default::default()
        },
    }
}

fn syntax_error(e: &toml_edit::TomlError, src: &str) -> String {
    match e.span() {
        Some(span) => {
            let line = src[..span.start.min(src.len())].matches('\n').count() + 1;
            format!("{line}번째 줄 문법 오류")
        }
        None => "문법 오류".into(),
    }
}

/// 문자열을 해석한다.
pub fn parse(src: &str) -> Loaded {
    let doc = match src.parse::<DocumentMut>() {
        Ok(d) => d,
        Err(e) => {
            return Loaded {
                error: Some(syntax_error(&e, src)),
                ..Default::default()
            };
        }
    };
    let mut r = Reader {
        doc: &doc,
        warnings: Vec::new(),
    };
    let d = Config::default();
    let mut c = Config {
        theme: r.get(
            Field::Theme,
            d.theme,
            "system, light, dark 중 하나",
            |v| v.as_str().and_then(ThemeChoice::parse),
        ),
        font: r.get(Field::Font, None, "문자열", font_name),
        mono_font: r.get(Field::MonoFont, None, "문자열", font_name),
        font_size: r.get(
            Field::FontSize,
            d.font_size,
            &format!("{FONT_SIZE_MIN}~{FONT_SIZE_MAX} 사이 정수"),
            |v| int_in(v, FONT_SIZE_MIN as i64, FONT_SIZE_MAX as i64).map(|i| i as u32),
        ),
        syntax_highlight: r.get(
            Field::SyntaxHighlight,
            d.syntax_highlight,
            "true 또는 false",
            |v| v.as_bool(),
        ),
        fold_code_lines: r.get(
            Field::FoldCodeLines,
            d.fold_code_lines,
            &format!("0(끔) 또는 {FOLD_CODE_MIN}~{FOLD_CODE_MAX} 사이 정수"),
            |v| match v.as_integer() {
                Some(0) => Some(0),
                _ => int_in(v, FOLD_CODE_MIN as i64, FOLD_CODE_MAX as i64).map(|i| i as u32),
            },
        ),
        width: r.get(
            Field::Width,
            d.width,
            &format!("{WIDTH_MIN}~{WIDTH_MAX} 사이 정수"),
            |v| int_in(v, WIDTH_MIN as i64, WIDTH_MAX as i64).map(|i| i as i32),
        ),
        height: r.get(
            Field::Height,
            d.height,
            &format!("{HEIGHT_MIN}~{HEIGHT_MAX} 사이 정수"),
            |v| int_in(v, HEIGHT_MIN as i64, HEIGHT_MAX as i64).map(|i| i as i32),
        ),
        remember_size: r.get(
            Field::RememberSize,
            d.remember_size,
            "true 또는 false",
            |v| v.as_bool(),
        ),
        list_continuation: r.get(
            Field::ListContinuation,
            d.list_continuation,
            "true 또는 false",
            |v| v.as_bool(),
        ),
        path_complete: r.get(
            Field::PathComplete,
            d.path_complete,
            "true 또는 false",
            |v| v.as_bool(),
        ),
        indent: r.get(
            Field::Indent,
            d.indent,
            "spaces-2, spaces-4, tab 중 하나",
            Indent::parse,
        ),
        shortcuts: Shortcuts::default(),
        history_enabled: r.get(
            Field::HistoryEnabled,
            d.history_enabled,
            "true 또는 false",
            |v| v.as_bool(),
        ),
        history_limit: r.get(
            Field::HistoryLimit,
            d.history_limit,
            &format!("{HISTORY_LIMIT_MIN}~{HISTORY_LIMIT_MAX} 사이 정수"),
            |v| int_in(v, HISTORY_LIMIT_MIN as i64, HISTORY_LIMIT_MAX as i64).map(|i| i as usize),
        ),
        image_keep_days: r.get(
            Field::ImageKeepDays,
            d.image_keep_days,
            &format!("{KEEP_DAYS_MIN}~{KEEP_DAYS_MAX} 사이 정수"),
            |v| int_in(v, KEEP_DAYS_MIN as i64, KEEP_DAYS_MAX as i64).map(|i| i as u32),
        ),
        image_location: r.get(
            Field::ImageLocation,
            d.image_location,
            "cache, project 중 하나",
            |v| v.as_str().and_then(Location::parse),
        ),
        file_insert: r.get(
            Field::FileInsert,
            d.file_insert,
            "content, path 중 하나",
            |v| v.as_str().and_then(InsertMode::parse),
        ),
        file_max_bytes: r.get(
            Field::FileMaxBytes,
            d.file_max_bytes,
            &format!(
                "{}~{} 사이 정수(바이트)",
                crate::files::MAX_BYTES_MIN,
                crate::files::MAX_BYTES_MAX
            ),
            |v| {
                int_in(
                    v,
                    crate::files::MAX_BYTES_MIN as i64,
                    crate::files::MAX_BYTES_MAX as i64,
                )
                .map(|i| i as u64)
            },
        ),
        file_max_lines: r.get(
            Field::FileMaxLines,
            d.file_max_lines,
            &format!(
                "{}~{} 사이 정수",
                crate::files::MAX_LINES_MIN,
                crate::files::MAX_LINES_MAX
            ),
            |v| {
                int_in(
                    v,
                    crate::files::MAX_LINES_MIN as i64,
                    crate::files::MAX_LINES_MAX as i64,
                )
                .map(|i| i as usize)
            },
        ),
        update_check: r.get(
            Field::UpdateCheck,
            d.update_check,
            "true 또는 false",
            |v| v.as_bool(),
        ),
    };
    for a in Action::ALL {
        let field = Field::Shortcut(a);
        let Some(v) = r.value(field) else { continue };
        let parsed = match v.as_str() {
            Some(s) => Shortcut::parse(s).map_err(|e| e.to_string()),
            None => Err("문자열이 아님".into()),
        }
        .and_then(|s| match s.reserved_reason() {
            Some(reason) => Err(reason),
            None => Ok(s),
        });
        match parsed {
            Ok(s) => c.shortcuts.set(a, s),
            Err(reason) => r.warn(field, reason),
        }
    }
    if c.shortcuts.has_duplicates() {
        r.warnings.push(Warning {
            key: "shortcuts".into(),
            reason: "같은 단축키를 두 동작에 지정함".into(),
        });
        c.shortcuts = Shortcuts::default();
    }
    Loaded {
        config: c,
        warnings: r.warnings,
        error: None,
    }
}

fn font_name(v: &Value) -> Option<Option<String>> {
    let s = v.as_str()?.trim();
    Some((!s.is_empty()).then(|| s.to_string()))
}

fn int_in(v: &Value, min: i64, max: i64) -> Option<i64> {
    let i = v.as_integer()?;
    (min..=max).contains(&i).then_some(i)
}

struct Reader<'a> {
    doc: &'a DocumentMut,
    warnings: Vec<Warning>,
}

impl Reader<'_> {
    fn value(&mut self, f: Field) -> Option<&Value> {
        let (t, k) = f.path();
        let item = self.doc.get(t)?.get(k)?;
        match item.as_value() {
            Some(v) => Some(v),
            None => {
                self.warn(f, "값이 아님".into());
                None
            }
        }
    }

    fn warn(&mut self, f: Field, reason: String) {
        let (t, k) = f.path();
        self.warnings.push(Warning {
            key: format!("{t}.{k}"),
            reason,
        });
    }

    fn get<T>(
        &mut self,
        f: Field,
        default: T,
        expect: &str,
        conv: impl Fn(&Value) -> Option<T>,
    ) -> T {
        let Some(v) = self.value(f) else {
            return default;
        };
        match conv(v) {
            Some(x) => x,
            None => {
                self.warn(f, format!("{expect}이어야 함"));
                default
            }
        }
    }
}

impl Config {
    /// 설정 파일에 쓸 값.
    pub fn value_of(&self, f: Field) -> Value {
        match f {
            Field::Theme => Value::from(match self.theme {
                ThemeChoice::System => "system",
                ThemeChoice::Light => "light",
                ThemeChoice::Dark => "dark",
            }),
            Field::Font => Value::from(self.font.clone().unwrap_or_default()),
            Field::MonoFont => Value::from(self.mono_font.clone().unwrap_or_default()),
            Field::FontSize => Value::from(self.font_size as i64),
            Field::SyntaxHighlight => Value::from(self.syntax_highlight),
            Field::FoldCodeLines => Value::from(self.fold_code_lines as i64),
            Field::Width => Value::from(self.width as i64),
            Field::Height => Value::from(self.height as i64),
            Field::RememberSize => Value::from(self.remember_size),
            Field::ListContinuation => Value::from(self.list_continuation),
            Field::PathComplete => Value::from(self.path_complete),
            Field::Indent => Value::from(self.indent.as_str()),
            Field::Shortcut(a) => Value::from(self.shortcuts.get(a).to_string()),
            Field::HistoryEnabled => Value::from(self.history_enabled),
            Field::HistoryLimit => Value::from(self.history_limit as i64),
            Field::ImageKeepDays => Value::from(self.image_keep_days as i64),
            Field::ImageLocation => Value::from(self.image_location.as_str()),
            Field::FileInsert => Value::from(self.file_insert.as_str()),
            Field::FileMaxBytes => Value::from(self.file_max_bytes as i64),
            Field::FileMaxLines => Value::from(self.file_max_lines as i64),
            Field::UpdateCheck => Value::from(self.update_check),
        }
    }
}

/// 새 파일을 만들 때 맨 위에 넣는 머리말.
const HEADER: &str = "# Let Me Prompt 설정 파일. 설정 창(lmp --settings)에서 바꾸면 바로 저장됩니다.\n# 직접 고쳐도 됩니다. 주석과 순서는 그대로 남습니다.\n";

/// `src`(설정 파일 내용)에서 `field` 값 하나만 바꾼 문자열을 만든다. 주석·순서·값 뒤 주석을 보존한다.
/// 문법 오류인 파일이면 오류 (덮어쓰지 않는다).
pub fn edit_str(src: &str, field: Field, value: Value) -> Result<String, String> {
    let mut doc = if src.trim().is_empty() {
        let mut d = DocumentMut::new();
        d.decor_mut().set_prefix(HEADER);
        d
    } else {
        src.parse::<DocumentMut>()
            .map_err(|e| syntax_error(&e, src))?
    };
    let (t, k) = field.path();
    if !doc.contains_key(t) || !doc[t].is_table_like() {
        let mut tbl = Table::new();
        // 새 표 앞에 빈 줄 하나 (머리말이나 다른 항목 뒤).
        if !doc.is_empty() || src.trim().is_empty() {
            tbl.decor_mut().set_prefix("\n");
        }
        doc.insert(t, Item::Table(tbl));
    }
    let tbl = doc[t].as_table_like_mut().expect("표");
    let mut value = value;
    match tbl.get_mut(k) {
        Some(item) => {
            if let Some(old) = item.as_value() {
                *value.decor_mut() = old.decor().clone();
            }
            *item = Item::Value(value);
        }
        None => {
            tbl.insert(k, Item::Value(value));
        }
    }
    Ok(doc.to_string())
}

/// 파일에서 `field` 하나를 바꿔 저장한다 (SET-3). 파일을 매번 다시 읽으므로 그사이 사용자가 고친 내용도 남는다.
/// 심볼릭 링크면 링크 대상을 바꾼다 (임시 파일 + rename, 권한 유지).
pub fn write_field(path: &Path, field: Field, value: Value) -> io::Result<()> {
    let src = match fs::read(path) {
        Ok(b) => String::from_utf8(b)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "UTF-8이 아님"))?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let out =
        edit_str(&src, field, value).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if out == src {
        return Ok(());
    }
    write_atomic(path, out.as_bytes())
}

/// 설정 파일이 없으면 머리말만 있는 파일을 만든다 ([파일 열기] 전에).
pub fn ensure_exists(path: &Path) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    write_atomic(path, HEADER.as_bytes())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let target: PathBuf = platform::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    fs::create_dir_all(&dir)?;
    let mode = fs::metadata(&target)
        .map(|m| platform::fs::mode(&m) & 0o7777)
        .unwrap_or(0o644);
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "config.toml".into()),
        std::process::id()
    ));
    let r = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .create_mode(0o600)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        platform::fs::set_mode(&tmp, mode)?;
        fs::rename(&tmp, &target)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn empty_file_is_defaults() {
        let l = parse("");
        assert_eq!(l.config, Config::default());
        assert!(l.warnings.is_empty() && l.error.is_none());
        assert_eq!(load(None).config, Config::default());
        assert_eq!(
            load(Some(Path::new("/nonexistent/lmp/config.toml"))).config,
            Config::default()
        );
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let l = parse("[appearance]\nfont_size = 18\n");
        assert_eq!(l.config.font_size, 18);
        assert_eq!(l.config.width, 600);
        assert_eq!(l.config.theme, ThemeChoice::System);
        assert!(l.warnings.is_empty());
    }

    #[test]
    fn all_keys() {
        let src = r#"
[appearance]
theme = "dark"
font = "NanumGothic"
mono_font = " JetBrains Mono "
font_size = 16
syntax_highlight = false
fold_code_lines = 0
[window]
width = 800
height = 400
remember_size = false
[editing]
list_continuation = false
path_complete = false
indent = "tab"
[shortcuts]
save_and_close = "Ctrl+S"
discard_and_close = "Ctrl+Shift+Q"
open_history = "Alt+H"
[history]
enabled = false
limit = 50
[images]
keep_days = 30
location = "project"
[files]
insert = "path"
max_bytes = 4096
max_lines = 100
[update]
check = false
"#;
        let l = parse(src);
        assert!(l.warnings.is_empty(), "{:?}", l.warnings);
        let c = l.config;
        assert_eq!(c.theme, ThemeChoice::Dark);
        assert_eq!(c.font.as_deref(), Some("NanumGothic"));
        assert_eq!(c.mono_font.as_deref(), Some("JetBrains Mono"));
        assert_eq!((c.font_size, c.width, c.height), (16, 800, 400));
        assert!(!c.remember_size && !c.list_continuation && !c.history_enabled);
        assert!(!c.syntax_highlight && !c.path_complete);
        assert_eq!(c.fold_code_lines, 0);
        assert_eq!(c.indent, Indent::Tab);
        assert_eq!(c.shortcuts.save_close.to_string(), "Ctrl+S");
        assert_eq!(c.shortcuts.discard_close.to_string(), "Ctrl+Shift+Q");
        assert_eq!(c.shortcuts.open_history.to_string(), "Alt+H");
        assert_eq!((c.history_limit, c.image_keep_days), (50, 30));
        assert_eq!(c.file_insert, InsertMode::Path);
        assert_eq!(c.image_location, Location::Project);
        assert_eq!((c.file_max_bytes, c.file_max_lines), (4096, 100));
        assert!(!c.update_check);
    }

    #[test]
    fn fold_code_lines_values() {
        // MD-14: 기본 30, 0은 끔, 범위 밖·문자열은 기본값 + 경고.
        assert_eq!(Config::default().fold_code_lines, 30);
        for (src, want, warn) in [
            ("0", 0, false),
            ("10", 10, false),
            ("1000", 1000, false),
            ("9", 30, true),
            ("1001", 30, true),
            ("-1", 30, true),
            ("\"30\"", 30, true),
        ] {
            let l = parse(&format!("[appearance]\nfold_code_lines = {src}\n"));
            assert_eq!(l.config.fold_code_lines, want, "{src}");
            assert_eq!(l.warnings.is_empty(), !warn, "{src}");
        }
        // 설정 창 − / +
        assert_eq!(fold_code_step(30, true), 40);
        assert_eq!(fold_code_step(30, false), 20);
        assert_eq!(fold_code_step(20, false), 10);
        assert_eq!(fold_code_step(10, false), 0);
        assert_eq!(fold_code_step(0, false), 0);
        assert_eq!(fold_code_step(0, true), 10);
        assert_eq!(fold_code_step(35, true), 40);
        assert_eq!(fold_code_step(35, false), 30);
        assert_eq!(fold_code_step(1000, true), 1000);
        assert_eq!(fold_code_step(15, false), 10);
    }

    #[test]
    fn file_values_checked() {
        let l = parse(
            "[files]\ninsert = \"all\"\nmax_bytes = 10\nmax_lines = \"5\"\n[shortcuts]\ninsert_file = \"Ctrl+R\"\n",
        );
        let d = Config::default();
        assert_eq!(l.config.file_insert, d.file_insert);
        assert_eq!(l.config.file_max_bytes, d.file_max_bytes);
        assert_eq!(l.config.file_max_lines, d.file_max_lines);
        // 파일 넣기 단축키가 기록 열기와 겹치면 단축키 모두 기본값 (D22).
        assert_eq!(l.config.shortcuts, Shortcuts::default());
        let keys: Vec<&str> = l.warnings.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "files.insert",
                "files.max_bytes",
                "files.max_lines",
                "shortcuts"
            ]
        );
    }

    #[test]
    fn invalid_values_fall_back_with_warnings() {
        let src = r#"
[appearance]
theme = "purple"
font_size = 300
syntax_highlight = "yes"
fold_code_lines = 5
[window]
width = "wide"
[editing]
indent = 3
[shortcuts]
save_and_close = "Esc"
open_history = "Ctrl+Banana"
"#;
        let l = parse(src);
        let d = Config::default();
        assert_eq!(l.config.theme, d.theme);
        assert_eq!(l.config.font_size, d.font_size);
        assert_eq!(l.config.width, d.width);
        assert_eq!(l.config.indent, d.indent);
        assert_eq!(l.config.shortcuts, d.shortcuts);
        let keys: Vec<_> = l.warnings.iter().map(|w| w.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "appearance.theme",
                "appearance.font_size",
                "appearance.syntax_highlight",
                "appearance.fold_code_lines",
                "window.width",
                "editing.indent",
                "shortcuts.save_and_close",
                "shortcuts.open_history"
            ]
        );
        assert!(l.config.syntax_highlight);
        assert_eq!(l.config.fold_code_lines, d.fold_code_lines);
        assert!(
            l.warnings[3].reason.contains("0(끔)"),
            "{:?}",
            l.warnings[3]
        );
        assert!(l.warnings[6].reason.contains("입력기"));
        let n = l.notice().unwrap();
        assert!(n.contains("8개"), "{n}");
    }

    #[test]
    fn image_location_values() {
        assert_eq!(Config::default().image_location, Location::Cache);
        let l = parse("[images]\nlocation = \"Project\"\n");
        assert_eq!(l.config.image_location, Location::Project);
        assert!(l.warnings.is_empty());
        // 잘못된 값은 경고 + 기본값 (캐시).
        let l = parse("[images]\nlocation = \"repo\"\n");
        assert_eq!(l.config.image_location, Location::Cache);
        assert_eq!(l.warnings.len(), 1);
        assert_eq!(l.warnings[0].key, "images.location");
        let l = parse("[images]\nlocation = 1\n");
        assert_eq!(l.config.image_location, Location::Cache);
        assert_eq!(l.warnings.len(), 1);
        // 쓰기는 그 키만, 주석은 남긴다.
        let out = edit_str(
            "[images]\nkeep_days = 7 # 일\nlocation = \"cache\" # 위치\n",
            Field::ImageLocation,
            Value::from("project"),
        )
        .unwrap();
        assert_eq!(
            out,
            "[images]\nkeep_days = 7 # 일\nlocation = \"project\" # 위치\n"
        );
    }

    #[test]
    fn duplicate_shortcuts_reset() {
        let l = parse("[shortcuts]\nsave_and_close = \"Ctrl+R\"\n");
        assert_eq!(l.config.shortcuts, Shortcuts::default());
        assert_eq!(l.warnings.len(), 1);
    }

    #[test]
    fn syntax_error_reports_line() {
        let l = parse("[appearance]\nfont_size = = 3\n");
        assert_eq!(l.config, Config::default());
        assert_eq!(l.error.as_deref(), Some("2번째 줄 문법 오류"));
        assert!(l.notice().unwrap().contains("2번째 줄"));
    }

    #[test]
    fn edit_preserves_comments_and_order() {
        let src = "# 내 설정\n\n[window]\n# 크기\nheight = 300   # 높이 주석\nwidth = 700\n\n[appearance]\nfont_size = 14 # 글자\n";
        let out = edit_str(src, Field::FontSize, Value::from(16)).unwrap();
        assert_eq!(
            out,
            "# 내 설정\n\n[window]\n# 크기\nheight = 300   # 높이 주석\nwidth = 700\n\n[appearance]\nfont_size = 16 # 글자\n"
        );
        let out = edit_str(&out, Field::Height, Value::from(350)).unwrap();
        assert!(
            out.contains("height = 350   # 높이 주석\nwidth = 700"),
            "{out}"
        );
        // 없는 키는 표 끝에, 없는 표는 파일 끝에 붙는다.
        let out = edit_str(&out, Field::RememberSize, Value::from(false)).unwrap();
        assert!(
            out.contains("width = 700\nremember_size = false\n"),
            "{out}"
        );
        let out = edit_str(&out, Field::HistoryLimit, Value::from(50)).unwrap();
        assert!(
            out.ends_with("font_size = 16 # 글자\n\n[history]\nlimit = 50\n"),
            "{out}"
        );
        assert!(out.starts_with("# 내 설정\n"));
        assert_eq!(parse(&out).config.history_limit, 50);
    }

    #[test]
    fn edit_new_file_has_header() {
        let out = edit_str("", Field::Theme, Value::from("dark")).unwrap();
        assert!(out.starts_with("# Let Me Prompt"));
        assert!(out.contains("저장됩니다.\n# 직접"), "{out}");
        assert!(
            out.contains("남습니다.\n\n[appearance]\ntheme = \"dark\"\n"),
            "{out}"
        );
        assert_eq!(parse(&out).config.theme, ThemeChoice::Dark);
    }

    #[test]
    fn edit_refuses_broken_file() {
        assert!(edit_str("[a\n", Field::Theme, Value::from("dark")).is_err());
    }

    #[test]
    fn edit_dotted_and_inline() {
        let out = edit_str(
            "appearance.theme = \"light\"\n",
            Field::Theme,
            Value::from("dark"),
        )
        .unwrap();
        assert_eq!(parse(&out).config.theme, ThemeChoice::Dark);
        let out = edit_str(
            "window = { width = 700 }\n",
            Field::Height,
            Value::from(300),
        )
        .unwrap();
        let c = parse(&out).config;
        assert_eq!((c.width, c.height), (700, 300));
    }

    #[test]
    fn value_roundtrip_all_fields() {
        let mut c = Config {
            theme: ThemeChoice::Light,
            font: Some("NanumGothic".into()),
            font_size: 20,
            indent: Indent::Spaces4,
            history_limit: 300,
            syntax_highlight: false,
            fold_code_lines: 120,
            file_insert: InsertMode::Path,
            image_location: Location::Project,
            file_max_bytes: 65536,
            file_max_lines: 1000,
            update_check: false,
            path_complete: false,
            ..Config::default()
        };
        c.shortcuts.insert_file = Shortcut::parse("Alt+O").unwrap();
        c.shortcuts.open_history = Shortcut::parse("Ctrl+H").unwrap();
        let fields = [
            Field::Theme,
            Field::Font,
            Field::MonoFont,
            Field::FontSize,
            Field::SyntaxHighlight,
            Field::FoldCodeLines,
            Field::Width,
            Field::Height,
            Field::RememberSize,
            Field::ListContinuation,
            Field::PathComplete,
            Field::Indent,
            Field::Shortcut(Action::SaveClose),
            Field::Shortcut(Action::DiscardClose),
            Field::Shortcut(Action::OpenHistory),
            Field::HistoryEnabled,
            Field::HistoryLimit,
            Field::ImageKeepDays,
            Field::ImageLocation,
            Field::Shortcut(Action::InsertFile),
            Field::FileInsert,
            Field::FileMaxBytes,
            Field::FileMaxLines,
            Field::UpdateCheck,
        ];
        let mut s = String::new();
        for f in fields {
            s = edit_str(&s, f, c.value_of(f)).unwrap();
        }
        let l = parse(&s);
        assert!(l.warnings.is_empty(), "{:?}", l.warnings);
        assert_eq!(l.config, c);
    }

    #[cfg(unix)]
    #[test]
    fn write_field_file_and_symlink() {
        let dir = std::env::temp_dir().join(format!("lmp-cfg-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // 없는 파일 → 새로 만든다.
        let p = dir.join("sub").join("config.toml");
        write_field(&p, Field::FontSize, Value::from(18)).unwrap();
        assert_eq!(load(Some(&p)).config.font_size, 18);
        // 새 파일은 0644 (umask와 상관없이).
        assert_eq!(
            crate::platform::fs::mode(&fs::metadata(&p).unwrap()) & 0o777,
            0o644
        );
        // 심볼릭 링크는 링크를 유지하고 대상을 바꾼다. 권한도 유지.
        let real = dir.join("real.toml");
        fs::write(&real, "# 주석\n[appearance]\nfont_size = 12\n").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        let link = dir.join("link.toml");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_field(&link, Field::FontSize, Value::from(15)).unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            fs::read_to_string(&real).unwrap(),
            "# 주석\n[appearance]\nfont_size = 15\n"
        );
        assert_eq!(
            crate::platform::fs::mode(&fs::metadata(&real).unwrap()) & 0o777,
            0o640
        );
        // 문법 오류인 파일은 덮어쓰지 않는다.
        fs::write(&real, "[broken\n").unwrap();
        assert!(write_field(&link, Field::FontSize, Value::from(16)).is_err());
        assert_eq!(fs::read_to_string(&real).unwrap(), "[broken\n");
        let _ = fs::remove_dir_all(&dir);
    }
}
