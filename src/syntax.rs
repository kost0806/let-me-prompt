//! 코드 블록 문법 강조 토크나이저 (MD-11, SYN-1~5) — GTK 없는 순수 모듈.
//!
//! - 직접 만든 가벼운 줄 단위 토크나이저다 (SYN-5 비교는 docs/DEV.md "문법 강조"). 정규식·문법 파일·초기화가 없다:
//!   키워드 목록은 정렬된 상수 배열이고 이진 탐색으로 찾는다. 그래서 "엔진 준비"는 비용이 없고,
//!   코드 블록이 처음 칠해질 때(보일 때) 그 블록만 처음 토큰으로 나눈다 (SYN-4).
//! - 줄을 하나씩 받아 [`State`](줄을 넘는 상태: 블록 주석, 여러 줄 문자열, Python 삼중 따옴표, 셸 here-doc,
//!   HTML 주석·태그 안, CSS 중괄호 깊이, YAML 블록 글)를 이어 간다. 줄 끝 문자(`\n`, `\r\n`, 단독 `\r`)는 받지 않는다
//!   (버퍼 줄 내용만, `preview::Line::start..end`).
//! - 토큰 위치는 **줄 안 바이트**이고 언제나 글자 경계다: 토큰 경계는 ASCII 바이트나 줄 끝에서만 생긴다
//!   (한글 등 ASCII 밖 바이트는 이름 글자로 보고 통째로 넘긴다). GTK 계층은 그래도 위치 안전장치를 거친다.
//! - 색 종류는 6개([`Tok`]). 정확한 문법 분석이 아니라 "읽기 쉽게" 정도다 (정규식 리터럴, 문자열 안 `${}` 등은 따로 보지 않음).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::lang::Lang;

/// 토큰 종류 = 색 (SYN-1·3). diff는 더한 줄 = `Str`, 뺀 줄 = `Num`, `@@` = `Func`, 머리 = `Keyword`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tok {
    Keyword,
    Str,
    Comment,
    /// 숫자와 상수(`true`, `null`, `None` 등).
    Num,
    Type,
    Func,
}

impl Tok {
    pub const ALL: [Tok; 6] = [
        Tok::Keyword,
        Tok::Str,
        Tok::Comment,
        Tok::Num,
        Tok::Type,
        Tok::Func,
    ];
}

/// 줄 하나의 토큰: (줄 안 시작 바이트, 끝 바이트, 종류). 겹치지 않고 차례대로다.
pub type LineTokens = Vec<(u32, u32, Tok)>;

/// 줄을 넘는 토크나이저 상태. 블록 첫 줄은 `State::default()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct State(St);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum St {
    #[default]
    Normal,
    /// 블록 주석 안 (Rust는 겹친 깊이).
    Block {
        depth: u8,
    },
    /// 문자열 안: 닫는 따옴표, 삼중 따옴표인가, 역슬래시 이스케이프가 없는가(raw), Rust raw 문자열의 `#` 개수.
    Str {
        q: u8,
        triple: bool,
        raw: bool,
        hashes: u8,
    },
    /// 셸 here-doc 본문: 끝 표시 낱말(최대 24바이트), `<<-`(앞 탭 무시)인가.
    HereDoc {
        tag: [u8; 24],
        len: u8,
        tabs: bool,
    },
    /// HTML `<!-- -->` 안.
    HtmlComment,
    /// HTML 태그 안 (`<a` 뒤, `>` 전): 속성 이름·값.
    HtmlTag,
    /// CSS: 중괄호 깊이 (0이면 선택자, 1 이상이면 속성).
    Css {
        depth: u8,
    },
    CssComment {
        depth: u8,
    },
    /// YAML 블록 글(`key: |`) 본문: 그 키 줄의 들여쓰기보다 깊은 줄.
    YamlBlock {
        indent: u8,
    },
}

/// 켜기/끄기 (SYN-3, `[appearance] syntax_highlight`). 편집 창이 설정을 읽은 뒤 한 번 정한다 (SET-7: 다음 실행부터).
static ENABLED: AtomicBool = AtomicBool::new(true);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// 블록 토큰 캐시 (SYN-4): 열쇠는 `preview::CodeBlock::key`(언어 + 내용). 같은 내용이면 다시 나누지 않는다.
/// 문서 전체를 한 번 훑은 뒤 [`Cache::prune`]으로 그사이 쓰지 않은 블록을 버린다.
#[derive(Default)]
pub struct Cache {
    map: HashMap<u64, (Rc<Vec<LineTokens>>, bool)>,
    /// 새로 나눈 블록 수 (로그·테스트용).
    pub built: usize,
}

impl Cache {
    pub fn get(
        &mut self,
        key: u64,
        build: impl FnOnce() -> Vec<LineTokens>,
    ) -> Rc<Vec<LineTokens>> {
        if let Some((v, used)) = self.map.get_mut(&key) {
            *used = true;
            return v.clone();
        }
        let v = Rc::new(build());
        self.built += 1;
        self.map.insert(key, (v.clone(), true));
        v
    }

    /// 마지막 정리 뒤 쓰지 않은 블록을 버린다.
    pub fn prune(&mut self) {
        self.map.retain(|_, (_, used)| std::mem::take(used));
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// 블록의 줄들을 차례로 토큰으로 나눈다.
pub fn highlight_lines<'a>(
    lang: Lang,
    lines: impl IntoIterator<Item = &'a str>,
) -> Vec<LineTokens> {
    let mut st = State::default();
    lines
        .into_iter()
        .map(|l| {
            let mut out = Vec::new();
            st = line(lang, st, l, &mut out);
            out
        })
        .collect()
}

/// 줄 하나를 토큰으로 나눠 `out`에 더하고 다음 줄의 상태를 돌려준다.
pub fn line(lang: Lang, st: State, text: &str, out: &mut LineTokens) -> State {
    let s = text.as_bytes();
    // u32 위치 (줄이 4GB를 넘을 일은 없지만 넘으면 강조하지 않는다).
    if s.len() > u32::MAX as usize {
        return State::default();
    }
    let mut o = Out { v: out };
    State(match lang {
        Lang::Toml => toml(st.0, s, &mut o),
        Lang::Yaml => yaml(st.0, s, &mut o),
        Lang::Html => html(st.0, s, &mut o),
        Lang::Css => css(st.0, s, &mut o),
        Lang::Diff => {
            diff(s, &mut o);
            St::Normal
        }
        _ => generic(spec(lang), st.0, s, &mut o),
    })
}

struct Out<'a> {
    v: &'a mut LineTokens,
}

impl Out<'_> {
    fn push(&mut self, a: usize, b: usize, t: Tok) {
        if a >= b {
            return;
        }
        // 같은 종류가 붙어 있으면 합친다 (태그 수를 줄인다).
        if let Some(last) = self.v.last_mut()
            && last.1 == a as u32
            && last.2 == t
        {
            last.1 = b as u32;
            return;
        }
        self.v.push((a as u32, b as u32, t));
    }
}

// ---- 공통 도움 함수 ---------------------------------------------------------

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

fn ident_end(s: &[u8], mut i: usize, dash: bool) -> usize {
    while i < s.len() && (is_ident(s[i]) || (dash && s[i] == b'-')) {
        i += 1;
    }
    i
}

fn skip_ws(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && (s[i] == b' ' || s[i] == b'\t') {
        i += 1;
    }
    i
}

/// 숫자 리터럴 끝: `0x1F`, `1_000`, `1.5e-3`, `10px`, `3u8` 등 (글자·숫자·`_`·`.`, 지수 뒤 부호).
fn number_end(s: &[u8], start: usize) -> usize {
    let n = s.len();
    // 16진수(`0x…`)에서는 `e`가 숫자다.
    let hex = s[start..].starts_with(b"0x") || s[start..].starts_with(b"0X");
    let mut i = start + 1;
    while i < n {
        let c = s[i];
        if c.is_ascii_alphanumeric() || c == b'_' {
            if !hex
                && (c == b'e' || c == b'E')
                && i + 1 < n
                && (s[i + 1] == b'+' || s[i + 1] == b'-')
            {
                i += 2;
                continue;
            }
            i += 1;
        } else if c == b'.' && i + 1 < n && s[i + 1].is_ascii_digit() {
            i += 1;
        } else {
            break;
        }
    }
    i
}

/// 문자열 끝 찾기: `from`부터 닫는 따옴표 뒤 위치와 닫혔는가.
fn string_end(s: &[u8], from: usize, q: u8, triple: bool, raw: bool, hashes: u8) -> (usize, bool) {
    let n = s.len();
    let mut j = from;
    while j < n {
        let c = s[j];
        if c == b'\\' && !raw {
            j += 2;
            continue;
        }
        if c == q {
            if triple {
                if j + 2 < n && s[j + 1] == q && s[j + 2] == q {
                    return (j + 3, true);
                }
            } else if hashes > 0 {
                let h = hashes as usize;
                if j + h < n && s[j + 1..=j + h].iter().all(|&b| b == b'#') {
                    return (j + 1 + h, true);
                }
            } else {
                return (j + 1, true);
            }
        }
        j += 1;
    }
    (n, false)
}

/// 정렬된 목록에서 찾기.
fn has(list: &[&str], w: &[u8]) -> bool {
    list.binary_search_by(|k| k.as_bytes().cmp(w)).is_ok()
}

/// 대소문자 무시 (SQL). 목록은 소문자.
fn has_nocase(list: &[&str], w: &[u8]) -> bool {
    if w.len() > 32 {
        return false;
    }
    let mut buf = [0u8; 32];
    for (d, c) in buf.iter_mut().zip(w) {
        *d = c.to_ascii_lowercase();
    }
    has(list, &buf[..w.len()])
}

fn all_caps_const(w: &[u8]) -> bool {
    w.len() >= 2
        && w[0].is_ascii_uppercase()
        && w.iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_')
}

// ---- C 계열 일반 토크나이저 -------------------------------------------------

#[derive(Default)]
struct Spec {
    line: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    nested: bool,
    /// 문자열 따옴표.
    quotes: &'static [u8],
    /// 줄을 넘을 수 있는 따옴표.
    multiline: &'static [u8],
    /// 이스케이프가 없는 따옴표.
    raw_quotes: &'static [u8],
    /// `"""`·`'''` (Python, Java 텍스트 블록).
    triple: bool,
    keywords: &'static [&'static str],
    types: &'static [&'static str],
    consts: &'static [&'static str],
    /// 다음 이름을 함수로 (`fn`, `def`, `func`, `function`).
    def_func: &'static [&'static str],
    /// 다음 이름을 타입으로 (`struct`, `class`, `type` 등).
    def_type: &'static [&'static str],
    nocase: bool,
    /// 대문자로 시작하는 이름은 타입, 모두 대문자는 상수.
    cap_type: bool,
    /// `_t`로 끝나는 이름은 타입 (C).
    t_suffix: bool,
    /// `@이름` (데코레이터·어노테이션) = 함수 색.
    at_func: bool,
    /// `#include` 같은 전처리 줄.
    preproc: bool,
    rust: bool,
    shell: bool,
    /// 문자열 뒤에 `:`가 오면 키 (JSON).
    json_keys: bool,
    /// 이름에 `-` 포함 (셸).
    dash: bool,
    /// 문자열 앞 글자 (`r"…"`, `f'…'`, `b"…"`).
    str_prefix: &'static [&'static str],
}

fn spec(lang: Lang) -> &'static Spec {
    match lang {
        Lang::Rust => &RUST,
        Lang::Python => &PYTHON,
        Lang::JavaScript => &JS,
        Lang::TypeScript => &TS,
        Lang::Json => &JSON,
        Lang::Shell => &SHELL,
        Lang::Go => &GO,
        Lang::C => &C,
        Lang::Cpp => &CPP,
        Lang::Java => &JAVA,
        Lang::Sql => &SQL,
        // 따로 처리하는 언어 (여기 오지 않음).
        Lang::Toml | Lang::Yaml | Lang::Html | Lang::Css | Lang::Diff => &JSON,
    }
}

fn generic(sp: &Spec, st: St, s: &[u8], o: &mut Out) -> St {
    let n = s.len();
    let mut i = 0;
    match st {
        St::Block { depth } => {
            let (e, d) = block_end(sp, s, 0, depth);
            o.push(0, e, Tok::Comment);
            if d > 0 {
                return St::Block { depth: d };
            }
            i = e;
        }
        St::Str {
            q,
            triple,
            raw,
            hashes,
        } => {
            let (e, closed) = string_end(s, 0, q, triple, raw, hashes);
            o.push(0, e, Tok::Str);
            if !closed {
                return keep_string(sp, s, st);
            }
            i = e;
        }
        St::HereDoc { tag, len, tabs } => {
            let t = if tabs {
                let k = s.iter().position(|&c| c != b'\t').unwrap_or(n);
                &s[k..]
            } else {
                s
            };
            o.push(0, n, Tok::Str);
            return if t == &tag[..len as usize] {
                St::Normal
            } else {
                st
            };
        }
        _ => {}
    }
    // 바로 앞 키워드가 다음 이름을 정한다 (`fn 이름`, `struct 이름`).
    let mut next_is: Option<Tok> = None;
    let mut heredoc: Option<St> = None;
    while i < n {
        let c = s[i];
        if c == b' ' || c == b'\t' {
            i += 1;
            continue;
        }
        // 줄 주석
        if sp.line.iter().any(|p| s[i..].starts_with(p.as_bytes()))
            && (!sp.shell || i == 0 || matches!(s[i - 1], b' ' | b'\t' | b';' | b'(' | b'&' | b'|'))
        {
            o.push(i, n, Tok::Comment);
            break;
        }
        // 블록 주석
        if let Some((a, _)) = sp.block
            && s[i..].starts_with(a.as_bytes())
        {
            let (e, d) = block_end(sp, s, i + a.len(), 1);
            o.push(i, e, Tok::Comment);
            if d > 0 {
                return St::Block { depth: d };
            }
            i = e;
            continue;
        }
        // 전처리 (C·C++): 줄 처음의 `#낱말`, `#include <…>`
        if sp.preproc && c == b'#' && s[..i].iter().all(|&b| b == b' ' || b == b'\t') {
            let w0 = skip_ws(s, i + 1);
            let w1 = ident_end(s, w0, false);
            o.push(i, w1, Tok::Keyword);
            let k = skip_ws(s, w1);
            if &s[w0..w1] == b"include" && k < n && s[k] == b'<' {
                let e = s[k..]
                    .iter()
                    .position(|&b| b == b'>')
                    .map_or(n, |p| k + p + 1);
                o.push(k, e, Tok::Str);
                i = e;
            } else {
                i = w1;
            }
            continue;
        }
        // Rust: 문자(`'a'`) 또는 수명(`'a`)
        if sp.rust && c == b'\'' {
            if let Some(e) = rust_char(s, i) {
                o.push(i, e, Tok::Str);
                i = e;
            } else if i + 1 < n && is_ident_start(s[i + 1]) {
                let e = ident_end(s, i + 1, false);
                o.push(i, e, Tok::Type);
                i = e;
            } else {
                i += 1;
            }
            continue;
        }
        // 셸: `$이름`, `${…}`, `$1`, `$@`
        if sp.shell && c == b'$' && i + 1 < n {
            let d = s[i + 1];
            let e = if d == b'{' {
                s[i..]
                    .iter()
                    .position(|&b| b == b'}')
                    .map_or(n, |p| i + p + 1)
            } else if is_ident_start(d) && d < 0x80 {
                ident_end(s, i + 1, false)
            } else if d.is_ascii_digit() || b"@#?*!$-".contains(&d) {
                i + 2
            } else {
                i + 1
            };
            if e > i + 1 {
                o.push(i, e, Tok::Type);
            }
            i = e;
            continue;
        }
        // 셸 here-doc: `<<EOF`, `<<-EOF`, `<<'EOF'`, `<< "EOF"` (`<<<`는 here-string)
        if sp.shell && c == b'<' && s[i..].starts_with(b"<<") && !s[i..].starts_with(b"<<<") {
            let mut k = i + 2;
            let tabs = k < n && s[k] == b'-';
            if tabs {
                k += 1;
            }
            k = skip_ws(s, k);
            let quote = (k < n && (s[k] == b'\'' || s[k] == b'"')).then(|| s[k]);
            if quote.is_some() {
                k += 1;
            }
            let w = ident_end(s, k, false);
            if w > k && w - k <= 24 {
                let mut tag = [0u8; 24];
                tag[..w - k].copy_from_slice(&s[k..w]);
                let mut e = w;
                if let Some(q) = quote
                    && e < n
                    && s[e] == q
                {
                    e += 1;
                }
                o.push(i, e, Tok::Str);
                heredoc = Some(St::HereDoc {
                    tag,
                    len: (w - k) as u8,
                    tabs,
                });
                i = e;
                continue;
            }
        }
        // 문자열
        if sp.quotes.contains(&c) {
            let (e, st) = start_string(sp, s, i, i);
            if let Some(st) = st {
                o.push(i, e, Tok::Str);
                return st;
            }
            if sp.json_keys {
                let k = skip_ws(s, e);
                let t = if k < n && s[k] == b':' {
                    Tok::Type
                } else {
                    Tok::Str
                };
                o.push(i, e, t);
            } else {
                o.push(i, e, Tok::Str);
            }
            i = e;
            continue;
        }
        // 숫자
        if c.is_ascii_digit() || (c == b'.' && i + 1 < n && s[i + 1].is_ascii_digit()) {
            let e = number_end(s, i);
            if !(sp.shell && e < n && (is_ident(s[e]) || s[e] == b'-')) {
                o.push(i, e, Tok::Num);
            }
            i = e;
            continue;
        }
        // 데코레이터·어노테이션
        if sp.at_func && c == b'@' && i + 1 < n && is_ident_start(s[i + 1]) {
            let mut e = ident_end(s, i + 1, false);
            while e + 1 < n && s[e] == b'.' && is_ident_start(s[e + 1]) {
                e = ident_end(s, e + 1, false);
            }
            o.push(i, e, Tok::Func);
            i = e;
            continue;
        }
        // 이름
        if is_ident_start(c) {
            let e = ident_end(s, i, sp.dash);
            let w = &s[i..e];
            // 문자열 앞 글자: r"…", b'…', f"…", Rust r#"…"#
            if e < n
                && (sp.quotes.contains(&s[e]) || (sp.rust && s[e] == b'#'))
                && sp
                    .str_prefix
                    .iter()
                    .any(|p| p.as_bytes().eq_ignore_ascii_case(w))
            {
                if sp.rust && s[e] == b'#' {
                    let h = s[e..].iter().take_while(|&&b| b == b'#').count();
                    if e + h < n && s[e + h] == b'"' {
                        let raw = w.contains(&b'r');
                        let (end, closed) =
                            string_end(s, e + h + 1, b'"', false, raw, h.min(255) as u8);
                        o.push(i, end, Tok::Str);
                        if !closed {
                            return St::Str {
                                q: b'"',
                                triple: false,
                                raw,
                                hashes: h.min(255) as u8,
                            };
                        }
                        i = end;
                        continue;
                    }
                } else {
                    let (end, st) = start_string(sp, s, i, e);
                    o.push(i, end, Tok::Str);
                    if let Some(st) = st {
                        return st;
                    }
                    i = end;
                    continue;
                }
            }
            let kw = if sp.nocase {
                has_nocase(sp.keywords, w)
            } else {
                has(sp.keywords, w)
            };
            let tok = if kw {
                let t = if has(sp.def_func, w) {
                    Some(Tok::Func)
                } else if has(sp.def_type, w) {
                    Some(Tok::Type)
                } else {
                    None
                };
                next_is = t;
                if t.is_some() {
                    o.push(i, e, Tok::Keyword);
                    i = e;
                    continue;
                }
                Some(Tok::Keyword)
            } else if (sp.nocase && has_nocase(sp.consts, w)) || (!sp.nocase && has(sp.consts, w)) {
                Some(Tok::Num)
            } else if (sp.nocase && has_nocase(sp.types, w)) || (!sp.nocase && has(sp.types, w)) {
                Some(Tok::Type)
            } else if let Some(t) = next_is {
                Some(t)
            } else {
                let k = skip_ws(s, e);
                let call = k < n && s[k] == b'(';
                let macro_ = sp.rust && e < n && s[e] == b'!' && !(e + 1 < n && s[e + 1] == b'=');
                if call || macro_ {
                    Some(Tok::Func)
                } else if sp.cap_type && all_caps_const(w) {
                    Some(Tok::Num)
                } else if (sp.cap_type && w[0].is_ascii_uppercase())
                    || (sp.t_suffix && w.len() > 2 && w.ends_with(b"_t"))
                {
                    Some(Tok::Type)
                } else {
                    None
                }
            };
            next_is = None;
            if let Some(t) = tok {
                let end = if t == Tok::Func && sp.rust && e < n && s[e] == b'!' {
                    e + 1
                } else {
                    e
                };
                o.push(i, end, t);
                i = end;
            } else {
                i = e;
            }
            continue;
        }
        i += 1;
    }
    heredoc.unwrap_or(St::Normal)
}

/// `from`(접두 글자 시작)부터 문자열, 따옴표는 `q_at`. (끝, 줄을 넘으면 다음 상태).
fn start_string(sp: &Spec, s: &[u8], from: usize, q_at: usize) -> (usize, Option<St>) {
    let q = s[q_at];
    let triple = sp.triple && s[q_at..].starts_with(&[q, q, q]);
    let prefix_raw = s[from..q_at].iter().any(|c| c.eq_ignore_ascii_case(&b'r'));
    let raw = sp.raw_quotes.contains(&q) || (prefix_raw && sp.rust);
    let body = if triple { q_at + 3 } else { q_at + 1 };
    let (e, closed) = string_end(s, body, q, triple, raw, 0);
    if closed {
        return (e, None);
    }
    let st = St::Str {
        q,
        triple,
        raw,
        hashes: 0,
    };
    // 닫히지 않았다: 끝은 줄 끝. 다음 줄로 이어지면 그 상태 (호출한 쪽이 토큰을 넣고 돌아간다).
    let next = keep_string(sp, s, st);
    (e, (next != St::Normal).then_some(next))
}

/// 줄 끝에서 닫히지 않은 문자열이 다음 줄로 이어지는가: 여러 줄 따옴표·삼중 따옴표, 또는 줄 끝 역슬래시.
fn keep_string(sp: &Spec, s: &[u8], st: St) -> St {
    let St::Str { q, triple, raw, .. } = st else {
        return St::Normal;
    };
    if triple || sp.multiline.contains(&q) || (!raw && s.last() == Some(&b'\\')) {
        st
    } else {
        St::Normal
    }
}

/// 블록 주석 끝: (끝 위치, 남은 깊이).
fn block_end(sp: &Spec, s: &[u8], from: usize, mut depth: u8) -> (usize, u8) {
    let Some((a, b)) = sp.block else {
        return (s.len(), 0);
    };
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut j = from;
    while j < s.len() {
        if s[j..].starts_with(b) {
            j += b.len();
            depth -= 1;
            if depth == 0 {
                return (j, 0);
            }
        } else if sp.nested && s[j..].starts_with(a) {
            j += a.len();
            depth = depth.saturating_add(1);
        } else {
            j += 1;
        }
    }
    (s.len(), depth)
}

/// Rust 문자 리터럴 `'a'`, `'\n'`, `'\u{1F600}'`, `'가'`이면 끝 위치.
fn rust_char(s: &[u8], i: usize) -> Option<usize> {
    let n = s.len();
    let mut j = i + 1;
    if j >= n {
        return None;
    }
    if s[j] == b'\\' {
        j += 1;
        while j < n && j < i + 12 && s[j] != b'\'' {
            j += 1;
        }
        return (j < n && s[j] == b'\'').then_some(j + 1);
    }
    // 글자 하나 (UTF-8 길이).
    let len = match s[j] {
        c if c < 0x80 => 1,
        c if c >= 0xF0 => 4,
        c if c >= 0xE0 => 3,
        _ => 2,
    };
    j += len;
    (j < n && s[j] == b'\'').then_some(j + 1)
}

// ---- 언어별 표 (정렬된 배열: 단위 테스트 `lists_sorted`) -----------------------

static RUST: Spec = Spec {
    line: &["//"],
    block: Some(("/*", "*/")),
    nested: true,
    quotes: b"\"",
    multiline: b"\"",
    raw_quotes: b"",
    keywords: &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
        "pub", "ref", "return", "self", "static", "struct", "super", "trait", "type", "union",
        "unsafe", "use", "where", "while", "yield",
    ],
    types: &[
        "Self", "bool", "char", "f32", "f64", "i128", "i16", "i32", "i64", "i8", "isize", "str",
        "u128", "u16", "u32", "u64", "u8", "usize",
    ],
    consts: &["false", "true"],
    def_func: &["fn"],
    def_type: &["enum", "struct", "trait", "type", "union"],
    cap_type: true,
    rust: true,
    str_prefix: &["b", "br", "c", "cr", "r"],
    ..SPEC0
};

static PYTHON: Spec = Spec {
    line: &["#"],
    quotes: b"\"'",
    triple: true,
    keywords: &[
        "and", "as", "assert", "async", "await", "break", "case", "class", "continue", "def",
        "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in",
        "is", "lambda", "match", "nonlocal", "not", "or", "pass", "raise", "return", "try",
        "while", "with", "yield",
    ],
    types: &[
        "bool",
        "bytearray",
        "bytes",
        "complex",
        "dict",
        "float",
        "frozenset",
        "int",
        "list",
        "object",
        "set",
        "str",
        "tuple",
    ],
    consts: &["False", "None", "True"],
    def_func: &["def"],
    def_type: &["class"],
    cap_type: true,
    at_func: true,
    str_prefix: &["b", "br", "f", "fr", "r", "rb", "rf", "u"],
    ..SPEC0
};

const JS_KEYWORDS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "of",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "try",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
];

static JS: Spec = JS_LIKE;

static TS: Spec = Spec {
    keywords: &[
        "abstract",
        "as",
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "declare",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "export",
        "extends",
        "finally",
        "for",
        "from",
        "function",
        "if",
        "implements",
        "import",
        "in",
        "infer",
        "instanceof",
        "interface",
        "is",
        "keyof",
        "let",
        "namespace",
        "new",
        "of",
        "private",
        "protected",
        "public",
        "readonly",
        "return",
        "satisfies",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "try",
        "type",
        "typeof",
        "var",
        "void",
        "while",
        "with",
        "yield",
    ],
    types: &[
        "any", "bigint", "boolean", "never", "number", "object", "string", "symbol", "unknown",
    ],
    def_type: &[
        "class",
        "enum",
        "extends",
        "implements",
        "interface",
        "type",
    ],
    ..JS_LIKE
};

/// JS 설정 (TS가 `..JS_LIKE`로 이어 쓴다: static은 `..`로 옮길 수 없어 const).
const JS_LIKE: Spec = Spec {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"'`",
    multiline: b"`",
    keywords: JS_KEYWORDS,
    consts: &["Infinity", "NaN", "false", "null", "true", "undefined"],
    def_func: &["function"],
    def_type: &["class", "extends"],
    cap_type: true,
    at_func: true,
    ..SPEC0
};

static JSON: Spec = Spec {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"",
    consts: &["false", "null", "true"],
    json_keys: true,
    ..SPEC0
};

static SHELL: Spec = Spec {
    line: &["#"],
    quotes: b"\"'`",
    multiline: b"\"'`",
    raw_quotes: b"'",
    keywords: &[
        "case", "do", "done", "elif", "else", "esac", "fi", "for", "function", "if", "in",
        "select", "then", "time", "until", "while",
    ],
    types: &[],
    consts: &[],
    def_func: &["function"],
    shell: true,
    dash: true,
    ..SPEC0
};

static GO: Spec = Spec {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"'`",
    multiline: b"`",
    raw_quotes: b"`",
    keywords: &[
        "break",
        "case",
        "chan",
        "const",
        "continue",
        "default",
        "defer",
        "else",
        "fallthrough",
        "for",
        "func",
        "go",
        "goto",
        "if",
        "import",
        "interface",
        "map",
        "package",
        "range",
        "return",
        "select",
        "struct",
        "switch",
        "type",
        "var",
    ],
    types: &[
        "any",
        "bool",
        "byte",
        "complex128",
        "complex64",
        "error",
        "float32",
        "float64",
        "int",
        "int16",
        "int32",
        "int64",
        "int8",
        "rune",
        "string",
        "uint",
        "uint16",
        "uint32",
        "uint64",
        "uint8",
        "uintptr",
    ],
    consts: &["false", "iota", "nil", "true"],
    def_func: &["func"],
    def_type: &["type"],
    ..SPEC0
};

const C_TYPES: &[&str] = &[
    "_Bool", "bool", "char", "double", "float", "int", "long", "short", "signed", "unsigned",
    "void",
];

static C: Spec = Spec {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"'",
    keywords: &[
        "auto", "break", "case", "const", "continue", "default", "do", "else", "enum", "extern",
        "for", "goto", "if", "inline", "register", "restrict", "return", "sizeof", "static",
        "struct", "switch", "typedef", "union", "volatile", "while",
    ],
    types: C_TYPES,
    consts: &["NULL", "false", "true"],
    def_type: &["enum", "struct", "union"],
    t_suffix: true,
    preproc: true,
    ..SPEC0
};

static CPP: Spec = Spec {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"'",
    keywords: &[
        "alignas",
        "alignof",
        "auto",
        "break",
        "case",
        "catch",
        "class",
        "co_await",
        "co_return",
        "co_yield",
        "const",
        "const_cast",
        "consteval",
        "constexpr",
        "constinit",
        "continue",
        "decltype",
        "default",
        "delete",
        "do",
        "dynamic_cast",
        "else",
        "enum",
        "explicit",
        "export",
        "extern",
        "final",
        "for",
        "friend",
        "goto",
        "if",
        "inline",
        "mutable",
        "namespace",
        "new",
        "noexcept",
        "operator",
        "override",
        "private",
        "protected",
        "public",
        "register",
        "reinterpret_cast",
        "requires",
        "return",
        "sizeof",
        "static",
        "static_assert",
        "static_cast",
        "struct",
        "switch",
        "template",
        "this",
        "throw",
        "try",
        "typedef",
        "typename",
        "union",
        "using",
        "virtual",
        "volatile",
        "while",
    ],
    types: &[
        "_Bool", "bool", "char", "char16_t", "char32_t", "char8_t", "double", "float", "int",
        "long", "short", "signed", "unsigned", "void", "wchar_t",
    ],
    consts: &["NULL", "false", "nullptr", "true"],
    def_type: &["class", "enum", "struct", "union"],
    cap_type: true,
    t_suffix: true,
    preproc: true,
    ..SPEC0
};

static JAVA: Spec = Spec {
    line: &["//"],
    block: Some(("/*", "*/")),
    quotes: b"\"'",
    triple: true,
    keywords: &[
        "abstract",
        "assert",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "default",
        "do",
        "else",
        "enum",
        "extends",
        "final",
        "finally",
        "for",
        "goto",
        "if",
        "implements",
        "import",
        "instanceof",
        "interface",
        "native",
        "new",
        "package",
        "permits",
        "private",
        "protected",
        "public",
        "record",
        "return",
        "sealed",
        "static",
        "strictfp",
        "super",
        "switch",
        "synchronized",
        "this",
        "throw",
        "throws",
        "transient",
        "try",
        "var",
        "void",
        "volatile",
        "while",
        "yield",
    ],
    types: &[
        "boolean", "byte", "char", "double", "float", "int", "long", "short",
    ],
    consts: &["false", "null", "true"],
    def_type: &[
        "class",
        "enum",
        "extends",
        "implements",
        "interface",
        "record",
    ],
    cap_type: true,
    at_func: true,
    ..SPEC0
};

static SQL: Spec = Spec {
    line: &["--"],
    block: Some(("/*", "*/")),
    quotes: b"'\"`",
    multiline: b"'",
    keywords: &[
        "add",
        "all",
        "alter",
        "and",
        "as",
        "asc",
        "begin",
        "between",
        "by",
        "cascade",
        "case",
        "check",
        "column",
        "commit",
        "constraint",
        "create",
        "cross",
        "database",
        "default",
        "delete",
        "desc",
        "distinct",
        "drop",
        "else",
        "end",
        "except",
        "exists",
        "foreign",
        "from",
        "full",
        "function",
        "group",
        "having",
        "if",
        "in",
        "index",
        "inner",
        "insert",
        "intersect",
        "into",
        "is",
        "join",
        "key",
        "left",
        "like",
        "limit",
        "not",
        "offset",
        "on",
        "or",
        "order",
        "outer",
        "over",
        "partition",
        "primary",
        "procedure",
        "references",
        "replace",
        "returning",
        "returns",
        "right",
        "rollback",
        "select",
        "set",
        "table",
        "then",
        "transaction",
        "trigger",
        "truncate",
        "union",
        "unique",
        "update",
        "using",
        "values",
        "view",
        "when",
        "where",
        "window",
        "with",
    ],
    types: &[
        "bigint",
        "blob",
        "bool",
        "boolean",
        "char",
        "date",
        "datetime",
        "decimal",
        "double",
        "float",
        "int",
        "integer",
        "interval",
        "json",
        "jsonb",
        "numeric",
        "real",
        "serial",
        "smallint",
        "text",
        "time",
        "timestamp",
        "timestamptz",
        "uuid",
        "varchar",
    ],
    consts: &["false", "null", "true"],
    nocase: true,
    ..SPEC0
};

const SPEC0: Spec = Spec {
    line: &[],
    block: None,
    nested: false,
    quotes: b"",
    multiline: b"",
    raw_quotes: b"",
    triple: false,
    keywords: &[],
    types: &[],
    consts: &[],
    def_func: &[],
    def_type: &[],
    nocase: false,
    cap_type: false,
    t_suffix: false,
    at_func: false,
    preproc: false,
    rust: false,
    shell: false,
    json_keys: false,
    dash: false,
    str_prefix: &[],
};

// ---- TOML ---------------------------------------------------------------

fn toml(st: St, s: &[u8], o: &mut Out) -> St {
    let n = s.len();
    let mut i = 0;
    if let St::Str { q, triple, raw, .. } = st {
        let (e, closed) = string_end(s, 0, q, triple, raw, 0);
        o.push(0, e, Tok::Str);
        if !closed {
            return st;
        }
        i = e;
    } else {
        i = skip_ws(s, i);
        if i < n && s[i] == b'[' {
            // [표] / [[배열 표]]
            let e = s[i..].iter().position(|&b| b == b'#').map_or(n, |p| i + p);
            let mut end = e;
            while end > i && (s[end - 1] == b' ' || s[end - 1] == b'\t') {
                end -= 1;
            }
            o.push(i, end, Tok::Keyword);
            if e < n {
                o.push(e, n, Tok::Comment);
            }
            return St::Normal;
        }
        // 키: `=` 앞 (따옴표 키 포함)
        if let Some(eq) = toml_key_end(s, i) {
            let mut end = eq;
            while end > i && (s[end - 1] == b' ' || s[end - 1] == b'\t') {
                end -= 1;
            }
            o.push(i, end, Tok::Type);
            i = eq + 1;
        }
    }
    while i < n {
        let c = s[i];
        match c {
            b' ' | b'\t' | b',' | b'[' | b']' | b'{' | b'}' | b'=' => i += 1,
            b'#' => {
                o.push(i, n, Tok::Comment);
                return St::Normal;
            }
            b'"' | b'\'' => {
                let triple = s[i..].starts_with(&[c, c, c]);
                let body = if triple { i + 3 } else { i + 1 };
                let raw = c == b'\'';
                let (e, closed) = string_end(s, body, c, triple, raw, 0);
                o.push(i, e, Tok::Str);
                if !closed && triple {
                    return St::Str {
                        q: c,
                        triple,
                        raw,
                        hashes: 0,
                    };
                }
                i = e;
            }
            _ => {
                // 값 낱말: 숫자·날짜·true/false, 또는 인라인 표의 키
                let e = {
                    let mut j = i;
                    while j < n && !b" \t,[]{}=#\"'".contains(&s[j]) {
                        j += 1;
                    }
                    j.max(i + 1)
                };
                let w = &s[i..e];
                let k = skip_ws(s, e);
                if k < n && s[k] == b'=' {
                    o.push(i, e, Tok::Type);
                } else if w == b"true"
                    || w == b"false"
                    || w == b"inf"
                    || w == b"nan"
                    || w[0].is_ascii_digit()
                    || ((w[0] == b'+' || w[0] == b'-') && w.len() > 1)
                {
                    o.push(i, e, Tok::Num);
                }
                i = e;
            }
        }
    }
    St::Normal
}

/// 줄의 `from`부터 `키 =`이면 `=` 위치.
fn toml_key_end(s: &[u8], from: usize) -> Option<usize> {
    let mut j = from;
    while j < s.len() {
        match s[j] {
            b'=' => return (j > from).then_some(j),
            b'"' | b'\'' => {
                let (e, closed) = string_end(s, j + 1, s[j], false, s[j] == b'\'', 0);
                if !closed {
                    return None;
                }
                j = e;
            }
            c if is_ident(c) || b"-. \t".contains(&c) => j += 1,
            _ => return None,
        }
    }
    None
}

// ---- YAML ---------------------------------------------------------------

fn yaml(st: St, s: &[u8], o: &mut Out) -> St {
    let n = s.len();
    let ind = s.iter().take_while(|&&b| b == b' ').count();
    if let St::YamlBlock { indent } = st {
        if ind >= n {
            return st; // 빈 줄은 블록 글 안
        }
        if ind > indent as usize {
            o.push(ind, n, Tok::Str);
            return st;
        }
    }
    let mut i = ind;
    if i >= n {
        return St::Normal;
    }
    if i == 0 && (s.starts_with(b"---") || s.starts_with(b"...")) {
        o.push(0, 3, Tok::Keyword);
        i = 3;
    }
    // 목록 표지 `- `
    while i < n && s[i] == b'-' && (i + 1 == n || s[i + 1] == b' ') {
        i = skip_ws(s, i + 1);
    }
    if i < n && s[i] == b'#' {
        o.push(i, n, Tok::Comment);
        return St::Normal;
    }
    // 키
    let key_start = i;
    if let Some(colon) = yaml_key_end(s, i) {
        o.push(key_start, colon, Tok::Type);
        i = colon + 1;
    }
    let mut block = None;
    while i < n {
        let c = s[i];
        match c {
            b' ' | b'\t' | b',' | b'[' | b']' | b'{' | b'}' | b':' | b'-'
                if c != b'-' || i + 1 == n || s[i + 1] == b' ' =>
            {
                i += 1
            }
            b'#' if i == 0 || s[i - 1] == b' ' || s[i - 1] == b'\t' => {
                o.push(i, n, Tok::Comment);
                break;
            }
            b'"' | b'\'' => {
                let (e, _) = string_end(s, i + 1, c, false, c == b'\'', 0);
                o.push(i, e, Tok::Str);
                i = e;
            }
            b'&' | b'*' if i + 1 < n && s[i + 1] != b' ' => {
                let e = yaml_word_end(s, i + 1);
                o.push(i, e, Tok::Func);
                i = e;
            }
            b'!' => {
                let e = yaml_word_end(s, i + 1);
                o.push(i, e, Tok::Keyword);
                i = e;
            }
            b'|' | b'>' if yaml_rest_blank(s, i + 1) => {
                let e = i
                    + 1
                    + s[i + 1..]
                        .iter()
                        .take_while(|b| b.is_ascii_digit() || **b == b'-' || **b == b'+')
                        .count();
                o.push(i, e, Tok::Keyword);
                block = Some(St::YamlBlock {
                    indent: ind.min(255) as u8,
                });
                i = e;
            }
            _ => {
                // 평범한 값: 줄 끝(또는 ` #`·흐름 기호)까지 한 낱말. 숫자·참거짓·null이면 상수 색.
                let mut e = i;
                while e < n
                    && !(b",[]{}".contains(&s[e]))
                    && !(s[e] == b'#' && e > 0 && s[e - 1] == b' ')
                {
                    e += 1;
                }
                let mut end = e;
                while end > i && s[end - 1] == b' ' {
                    end -= 1;
                }
                let w = &s[i..end];
                if yaml_const(w) {
                    o.push(i, end, Tok::Num);
                }
                i = e.max(i + 1);
            }
        }
    }
    block.unwrap_or(St::Normal)
}

fn yaml_word_end(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && !b" \t,[]{}".contains(&s[i]) {
        i += 1;
    }
    i
}

fn yaml_rest_blank(s: &[u8], from: usize) -> bool {
    let rest = &s[from.min(s.len())..];
    let k = rest
        .iter()
        .take_while(|b| b.is_ascii_digit() || **b == b'-' || **b == b'+')
        .count();
    let r = &rest[k..];
    let t = skip_ws(r, 0);
    t == r.len() || r[t] == b'#'
}

/// `키:` (뒤가 공백이나 줄 끝)이면 `:` 위치. 따옴표 키도.
fn yaml_key_end(s: &[u8], from: usize) -> Option<usize> {
    let n = s.len();
    let mut j = from;
    if j < n && (s[j] == b'"' || s[j] == b'\'') {
        let (e, closed) = string_end(s, j + 1, s[j], false, s[j] == b'\'', 0);
        if !closed {
            return None;
        }
        j = e;
        return (j < n && s[j] == b':' && (j + 1 == n || s[j + 1] == b' ')).then_some(j);
    }
    if j >= n || b"[{&*!|>'\"#%@`".contains(&s[j]) {
        return None;
    }
    while j < n {
        if s[j] == b':' && (j + 1 == n || s[j + 1] == b' ' || s[j + 1] == b'\t') {
            return (j > from).then_some(j);
        }
        if s[j] == b'#' && j > 0 && s[j - 1] == b' ' {
            return None;
        }
        j += 1;
    }
    None
}

fn yaml_const(w: &[u8]) -> bool {
    if w.is_empty() {
        return false;
    }
    const WORDS: &[&str] = &["false", "no", "null", "off", "on", "true", "yes", "~"];
    if has_nocase(WORDS, w) {
        return true;
    }
    let d = if w[0] == b'-' || w[0] == b'+' {
        &w[1..]
    } else {
        w
    };
    !d.is_empty()
        && (d[0].is_ascii_digit() || d[0] == b'.')
        && d.iter()
            .all(|c| c.is_ascii_hexdigit() || b"._xXoO:+-eE".contains(c))
}

// ---- HTML ---------------------------------------------------------------

fn html(st: St, s: &[u8], o: &mut Out) -> St {
    let n = s.len();
    let mut i = 0;
    let mut st = st;
    while i < n {
        match st {
            St::HtmlComment => {
                let e = find(s, i, b"-->").map_or(n, |p| p + 3);
                o.push(i, e, Tok::Comment);
                i = e;
                if e < n || s[..n].ends_with(b"-->") {
                    st = St::Normal;
                }
            }
            St::HtmlTag => {
                let c = s[i];
                if c == b'>' {
                    st = St::Normal;
                    i += 1;
                } else if c == b'/' && i + 1 < n && s[i + 1] == b'>' {
                    st = St::Normal;
                    i += 2;
                } else if c == b'"' || c == b'\'' {
                    let (e, _) = string_end(s, i + 1, c, false, true, 0);
                    o.push(i, e, Tok::Str);
                    i = e;
                } else if is_ident_start(c) {
                    let mut e = i;
                    while e < n && (is_ident(s[e]) || b"-:.@".contains(&s[e])) {
                        e += 1;
                    }
                    o.push(i, e, Tok::Type);
                    i = e;
                } else {
                    i += 1;
                }
            }
            _ => {
                let c = s[i];
                if c == b'<' {
                    if s[i..].starts_with(b"<!--") {
                        st = St::HtmlComment;
                        let e = find(s, i + 4, b"-->").map_or(n, |p| p + 3);
                        o.push(i, e, Tok::Comment);
                        if e < n || find(s, i + 4, b"-->").is_some() {
                            st = St::Normal;
                        }
                        i = e;
                        continue;
                    }
                    let mut k = i + 1;
                    if k < n && (s[k] == b'/' || s[k] == b'!' || s[k] == b'?') {
                        k += 1;
                    }
                    if k < n && is_ident_start(s[k]) {
                        let mut e = k;
                        while e < n && (is_ident(s[e]) || b"-:.".contains(&s[e])) {
                            e += 1;
                        }
                        o.push(k, e, Tok::Keyword);
                        st = St::HtmlTag;
                        i = e;
                        continue;
                    }
                    i += 1;
                } else if c == b'&' {
                    let e = s[i..]
                        .iter()
                        .take(12)
                        .position(|&b| b == b';')
                        .map(|p| i + p + 1);
                    if let Some(e) = e
                        && s[i + 1..e - 1]
                            .iter()
                            .all(|b| b.is_ascii_alphanumeric() || *b == b'#')
                        && e > i + 2
                    {
                        o.push(i, e, Tok::Num);
                        i = e;
                    } else {
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
        }
    }
    st
}

fn find(s: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    if from >= s.len() {
        return None;
    }
    s[from..]
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|p| from + p)
}

// ---- CSS ----------------------------------------------------------------

fn css(st: St, s: &[u8], o: &mut Out) -> St {
    let n = s.len();
    let mut i = 0;
    let mut depth = match st {
        St::Css { depth } => depth,
        St::CssComment { depth } => {
            let e = find(s, 0, b"*/").map(|p| p + 2);
            o.push(0, e.unwrap_or(n), Tok::Comment);
            match e {
                Some(e) => {
                    i = e;
                    depth
                }
                None => return st,
            }
        }
        _ => 0,
    };
    // 값 안인가 (`속성:` 뒤 `;`까지).
    let mut value = false;
    while i < n {
        let c = s[i];
        match c {
            b'/' if i + 1 < n && s[i + 1] == b'*' => {
                let e = find(s, i + 2, b"*/").map(|p| p + 2);
                o.push(i, e.unwrap_or(n), Tok::Comment);
                match e {
                    Some(e) => i = e,
                    None => return St::CssComment { depth },
                }
            }
            b'{' => {
                depth = depth.saturating_add(1);
                value = false;
                i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                value = false;
                i += 1;
            }
            b';' => {
                value = false;
                i += 1;
            }
            b'"' | b'\'' => {
                let (e, _) = string_end(s, i + 1, c, false, false, 0);
                o.push(i, e, Tok::Str);
                i = e;
            }
            b'@' => {
                let e = ident_end(s, i + 1, true);
                o.push(i, e, Tok::Keyword);
                i = e;
            }
            b'!' if s[i..].starts_with(b"!important") => {
                o.push(i, i + 10, Tok::Keyword);
                i += 10;
            }
            b'#' if value => {
                let e = ident_end(s, i + 1, false);
                o.push(i, e, Tok::Num);
                i = e;
            }
            b'#' | b'.' if !value && i + 1 < n && is_ident_start(s[i + 1]) => {
                let e = ident_end(s, i + 1, true);
                o.push(i, e, Tok::Func);
                i = e;
            }
            b':' if !value && depth == 0 || (!value && i + 1 < n && s[i + 1] == b':') => {
                // 의사 클래스 `:hover`, `::before`
                let k = if i + 1 < n && s[i + 1] == b':' {
                    i + 2
                } else {
                    i + 1
                };
                let e = ident_end(s, k, true);
                o.push(i, e, Tok::Type);
                i = e.max(i + 1);
            }
            b':' => {
                value = depth > 0;
                i += 1;
            }
            _ if c.is_ascii_digit() || (c == b'.' && i + 1 < n && s[i + 1].is_ascii_digit()) => {
                let mut e = number_end(s, i);
                if e < n && s[e] == b'%' {
                    e += 1;
                }
                o.push(i, e, Tok::Num);
                i = e;
            }
            _ if is_ident_start(c) || (c == b'-' && i + 1 < n && is_ident_start(s[i + 1])) => {
                let e = ident_end(s, i + 1, true);
                let k = skip_ws(s, e);
                if k < n && s[k] == b'(' {
                    o.push(i, e, Tok::Func);
                } else if depth > 0 && !value && k < n && s[k] == b':' {
                    o.push(i, e, Tok::Type);
                } else if depth == 0 && !value {
                    o.push(i, e, Tok::Keyword);
                }
                i = e;
            }
            _ => i += 1,
        }
    }
    if depth == 0 {
        St::Normal
    } else {
        St::Css { depth }
    }
}

// ---- diff ---------------------------------------------------------------

fn diff(s: &[u8], o: &mut Out) {
    let n = s.len();
    if n == 0 {
        return;
    }
    let heads: &[&[u8]] = &[
        b"diff ",
        b"index ",
        b"--- ",
        b"+++ ",
        b"new file",
        b"deleted file",
        b"similarity",
        b"rename ",
        b"old mode",
        b"new mode",
        b"Binary files",
    ];
    if heads.iter().any(|h| s.starts_with(h)) {
        o.push(0, n, Tok::Keyword);
    } else if s.starts_with(b"@@") {
        let e = find(s, 2, b"@@").map_or(n, |p| p + 2);
        o.push(0, e, Tok::Func);
    } else if s[0] == b'+' || s[0] == b'>' {
        o.push(0, n, Tok::Str);
    } else if s[0] == b'-' || s[0] == b'<' {
        o.push(0, n, Tok::Num);
    } else if s[0] == b'\\' {
        o.push(0, n, Tok::Comment);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 줄들을 칠해 (글자, 종류) 목록으로.
    fn toks(lang: Lang, src: &str) -> Vec<Vec<(String, Tok)>> {
        let lines: Vec<&str> = src.split('\n').collect();
        let t = highlight_lines(lang, lines.iter().copied());
        lines
            .iter()
            .zip(&t)
            .map(|(l, ts)| {
                ts.iter()
                    .map(|&(a, b, k)| {
                        assert!(l.is_char_boundary(a as usize) && l.is_char_boundary(b as usize));
                        assert!(a < b && b as usize <= l.len());
                        (l[a as usize..b as usize].to_string(), k)
                    })
                    .collect()
            })
            .collect()
    }

    fn has_tok(v: &[Vec<(String, Tok)>], line: usize, text: &str, k: Tok) -> bool {
        v[line].iter().any(|(t, kk)| t == text && *kk == k)
    }

    #[track_caller]
    fn check(lang: Lang, src: &str, expect: &[(usize, &str, Tok)]) {
        let v = toks(lang, src);
        for &(l, t, k) in expect {
            assert!(
                has_tok(&v, l, t, k),
                "{lang:?} 줄 {l} {t:?} {k:?} 없음: {:?}",
                v[l]
            );
        }
    }

    #[test]
    fn lists_sorted() {
        for l in Lang::ALL {
            let sp = spec(l);
            for list in [
                sp.keywords,
                sp.types,
                sp.consts,
                sp.def_func,
                sp.def_type,
                sp.str_prefix,
                sp.line,
            ] {
                let mut s = list.to_vec();
                s.sort();
                assert_eq!(s, list, "{l:?}");
            }
            for w in sp.def_func.iter().chain(sp.def_type) {
                assert!(has(sp.keywords, w.as_bytes()), "{l:?} {w}");
            }
        }
        for l in [&TS, &JS_LIKE] {
            let mut s = l.keywords.to_vec();
            s.sort();
            assert_eq!(s, l.keywords);
        }
    }

    #[test]
    fn rust_basic() {
        check(
            Lang::Rust,
            "pub fn main() -> Result<(), Error> {\n    let x: u32 = 0x1F; // 주석 한글\n    println!(\"값 {}\", x);\n}",
            &[
                (0, "pub", Tok::Keyword),
                (0, "fn", Tok::Keyword),
                (0, "main", Tok::Func),
                (0, "Result", Tok::Type),
                (0, "Error", Tok::Type),
                (1, "let", Tok::Keyword),
                (1, "u32", Tok::Type),
                (1, "0x1F", Tok::Num),
                (1, "// 주석 한글", Tok::Comment),
                (2, "println!", Tok::Func),
                (2, "\"값 {}\"", Tok::Str),
            ],
        );
    }

    #[test]
    fn rust_chars_lifetimes_raw() {
        check(
            Lang::Rust,
            "fn f<'a>(s: &'a str) -> char { 'x' }\nlet c = '가'; let e = '\\n';\nlet r = r#\"a \"q\" b\"#;\nstruct Foo; const MAX_N: usize = 1_000;",
            &[
                (0, "'a", Tok::Type),
                (0, "'x'", Tok::Str),
                (0, "char", Tok::Type),
                (1, "'가'", Tok::Str),
                (1, "'\\n'", Tok::Str),
                (2, "r#\"a \"q\" b\"#", Tok::Str),
                (3, "Foo", Tok::Type),
                (3, "MAX_N", Tok::Num),
                (3, "1_000", Tok::Num),
            ],
        );
    }

    #[test]
    fn rust_multiline() {
        // 겹친 블록 주석과 여러 줄 문자열.
        let v = toks(
            Lang::Rust,
            "/* 바깥 /* 안 */\n계속 */ let a = 1;\nlet s = \"첫 줄\n둘째 줄\";\nlet t = 2;",
        );
        assert_eq!(v[0], vec![("/* 바깥 /* 안 */".into(), Tok::Comment)]);
        assert_eq!(v[1][0], ("계속 */".into(), Tok::Comment));
        assert!(has_tok(&v, 1, "let", Tok::Keyword));
        assert!(has_tok(&v, 2, "\"첫 줄", Tok::Str));
        assert_eq!(v[3][0], ("둘째 줄\"".into(), Tok::Str));
        assert!(has_tok(&v, 4, "let", Tok::Keyword));
        assert!(has_tok(&v, 4, "2", Tok::Num));
    }

    #[test]
    fn python() {
        let v = toks(
            Lang::Python,
            "@dataclass\nclass User:\n    def name(self) -> str:  # 이름\n        return f\"안녕 {self.n}\"\ns = \"\"\"여러\n줄 'x'\n끝\"\"\" + r'\\d'\nx = None; y = 3.14e-2",
        );
        assert!(has_tok(&v, 0, "@dataclass", Tok::Func));
        assert!(has_tok(&v, 1, "class", Tok::Keyword));
        assert!(has_tok(&v, 1, "User", Tok::Type));
        assert!(has_tok(&v, 2, "name", Tok::Func));
        assert!(has_tok(&v, 2, "str", Tok::Type));
        assert!(has_tok(&v, 2, "# 이름", Tok::Comment));
        assert!(has_tok(&v, 3, "f\"안녕 {self.n}\"", Tok::Str));
        assert!(has_tok(&v, 4, "\"\"\"여러", Tok::Str));
        assert_eq!(v[5], vec![("줄 'x'".into(), Tok::Str)]);
        assert!(has_tok(&v, 6, "끝\"\"\"", Tok::Str));
        assert!(has_tok(&v, 6, "r'\\d'", Tok::Str));
        assert!(has_tok(&v, 7, "None", Tok::Num));
        assert!(has_tok(&v, 7, "3.14e-2", Tok::Num));
    }

    #[test]
    fn js_ts() {
        check(
            Lang::JavaScript,
            "import { a } from \"./a.js\";\nconst t = `여러\n줄 ${a}`; // 끝\nfunction go(x) { return x === null; }",
            &[
                (0, "import", Tok::Keyword),
                (0, "\"./a.js\"", Tok::Str),
                (1, "`여러", Tok::Str),
                (2, "줄 ${a}`", Tok::Str),
                (2, "// 끝", Tok::Comment),
                (3, "go", Tok::Func),
                (3, "null", Tok::Num),
            ],
        );
        check(
            Lang::TypeScript,
            "interface Props { name: string; n?: number }\ntype Id = string | undefined;\nexport class A extends B implements C {}",
            &[
                (0, "interface", Tok::Keyword),
                (0, "Props", Tok::Type),
                (0, "string", Tok::Type),
                (0, "number", Tok::Type),
                (1, "Id", Tok::Type),
                (1, "undefined", Tok::Num),
                (2, "A", Tok::Type),
                (2, "B", Tok::Type),
                (2, "implements", Tok::Keyword),
            ],
        );
    }

    #[test]
    fn json() {
        check(
            Lang::Json,
            "{\n  \"이름\": \"값 \\\"q\\\"\",\n  \"n\": -1.5e3, \"ok\": true, \"x\": null\n}",
            &[
                (1, "\"이름\"", Tok::Type),
                (1, "\"값 \\\"q\\\"\"", Tok::Str),
                (2, "\"n\"", Tok::Type),
                (2, "1.5e3", Tok::Num),
                (2, "true", Tok::Num),
                (2, "null", Tok::Num),
            ],
        );
    }

    #[test]
    fn toml_lang() {
        let v = toks(
            Lang::Toml,
            "# 설정\n[package]\nname = \"lmp\" # 이름\nversion = 1\n\"키 이름\".a = true\ndesc = \"\"\"\n여러 줄\n\"\"\"\ndate = 1979-05-27T07:32:00Z\n[[bin]]\narr = [1, 'a', { x = 2 }]",
        );
        assert!(has_tok(&v, 0, "# 설정", Tok::Comment));
        assert!(has_tok(&v, 1, "[package]", Tok::Keyword));
        assert!(has_tok(&v, 2, "name", Tok::Type));
        assert!(has_tok(&v, 2, "\"lmp\"", Tok::Str));
        assert!(has_tok(&v, 2, "# 이름", Tok::Comment));
        assert!(has_tok(&v, 3, "1", Tok::Num));
        assert!(has_tok(&v, 4, "\"키 이름\".a", Tok::Type));
        assert!(has_tok(&v, 4, "true", Tok::Num));
        assert!(has_tok(&v, 5, "\"\"\"", Tok::Str));
        assert_eq!(v[6], vec![("여러 줄".into(), Tok::Str)]);
        assert_eq!(v[7], vec![("\"\"\"".into(), Tok::Str)]);
        assert!(has_tok(&v, 8, "1979-05-27T07:32:00Z", Tok::Num));
        assert!(has_tok(&v, 9, "[[bin]]", Tok::Keyword));
        assert!(has_tok(&v, 10, "'a'", Tok::Str));
        assert!(has_tok(&v, 10, "x", Tok::Type));
        assert!(has_tok(&v, 10, "2", Tok::Num));
    }

    #[test]
    fn yaml_lang() {
        let v = toks(
            Lang::Yaml,
            "---\nname: 빌드 # 주석\non:\n  push:\n    branches: [main, \"dev\"]\n- run: |\n    echo \"a: b\"\n    두 번째\nretries: 3\nanchor: &base\n  enabled: true",
        );
        assert!(has_tok(&v, 0, "---", Tok::Keyword));
        assert!(has_tok(&v, 1, "name", Tok::Type));
        assert!(has_tok(&v, 1, "# 주석", Tok::Comment));
        assert!(has_tok(&v, 2, "on", Tok::Type));
        assert!(has_tok(&v, 4, "branches", Tok::Type));
        assert!(has_tok(&v, 4, "\"dev\"", Tok::Str));
        assert!(has_tok(&v, 5, "run", Tok::Type));
        assert!(has_tok(&v, 5, "|", Tok::Keyword));
        assert_eq!(v[6], vec![("echo \"a: b\"".into(), Tok::Str)]);
        assert_eq!(v[7], vec![("두 번째".into(), Tok::Str)]);
        assert!(has_tok(&v, 8, "retries", Tok::Type));
        assert!(has_tok(&v, 8, "3", Tok::Num));
        assert!(has_tok(&v, 9, "&base", Tok::Func));
        assert!(has_tok(&v, 10, "true", Tok::Num));
    }

    #[test]
    fn shell() {
        let v = toks(
            Lang::Shell,
            "#!/bin/bash\nif [ -n \"$HOME\" ]; then echo ${A:-기본} # 주석\nfi\ncat <<-'EOF' > out.txt\n\t$NOT_VAR 본문\n\tEOF\necho 'a#b' done-x 2>&1",
        );
        assert!(has_tok(&v, 0, "#!/bin/bash", Tok::Comment));
        assert!(has_tok(&v, 1, "if", Tok::Keyword));
        assert!(has_tok(&v, 1, "\"$HOME\"", Tok::Str));
        assert!(has_tok(&v, 1, "then", Tok::Keyword));
        assert!(has_tok(&v, 1, "${A:-기본}", Tok::Type));
        assert!(has_tok(&v, 1, "# 주석", Tok::Comment));
        assert!(has_tok(&v, 2, "fi", Tok::Keyword));
        assert!(has_tok(&v, 3, "<<-'EOF'", Tok::Str));
        assert_eq!(v[4], vec![("\t$NOT_VAR 본문".into(), Tok::Str)]);
        assert_eq!(v[5], vec![("\tEOF".into(), Tok::Str)]);
        assert!(has_tok(&v, 6, "'a#b'", Tok::Str));
        assert!(
            !v[6]
                .iter()
                .any(|(t, _)| t == "done" || t.starts_with("done"))
        );
        assert!(has_tok(&v, 6, "2", Tok::Num));
        // here-doc이 끝난 뒤는 다시 보통 줄.
        let w = toks(Lang::Shell, "cat <<EOF\nx\nEOF\nif true; then :; fi");
        assert!(has_tok(&w, 3, "if", Tok::Keyword));
        // 여러 줄 따옴표
        let w = toks(Lang::Shell, "echo \"첫\n둘\" fi");
        assert_eq!(w[1][0], ("둘\"".into(), Tok::Str));
        assert!(has_tok(&w, 1, "fi", Tok::Keyword));
    }

    #[test]
    fn go_c_cpp_java() {
        check(
            Lang::Go,
            "package main\nfunc Add(a int, b string) error { return nil }\ns := `raw\n줄`",
            &[
                (0, "package", Tok::Keyword),
                (1, "Add", Tok::Func),
                (1, "int", Tok::Type),
                (1, "error", Tok::Type),
                (1, "nil", Tok::Num),
                (2, "`raw", Tok::Str),
                (3, "줄`", Tok::Str),
            ],
        );
        check(
            Lang::C,
            "#include <stdio.h>\n#define N 10\nstatic size_t len(const char *s) { return 0; } /* 끝",
            &[
                (0, "#include", Tok::Keyword),
                (0, "<stdio.h>", Tok::Str),
                (1, "#define", Tok::Keyword),
                (1, "10", Tok::Num),
                (2, "size_t", Tok::Type),
                (2, "len", Tok::Func),
                (2, "char", Tok::Type),
                (2, "/* 끝", Tok::Comment),
            ],
        );
        check(
            Lang::Cpp,
            "template <typename T> class Box { std::vector<T> v; auto p = nullptr; };",
            &[
                (0, "template", Tok::Keyword),
                (0, "Box", Tok::Type),
                (0, "T", Tok::Type),
                (0, "nullptr", Tok::Num),
            ],
        );
        check(
            Lang::Java,
            "@Override\npublic String toString() { return \"\"\"\n  텍스트 블록\n  \"\"\"; }",
            &[
                (0, "@Override", Tok::Func),
                (1, "public", Tok::Keyword),
                (1, "String", Tok::Type),
                (1, "toString", Tok::Func),
                (1, "\"\"\"", Tok::Str),
                (2, "  텍스트 블록", Tok::Str),
                (3, "  \"\"\"", Tok::Str),
            ],
        );
    }

    #[test]
    fn sql() {
        check(
            Lang::Sql,
            "SELECT id, COUNT(*) FROM users -- 사용자\nWHERE name = '홍''길동' AND age > 20 /* x */;\ncreate table t (id integer primary key);",
            &[
                (0, "SELECT", Tok::Keyword),
                (0, "COUNT", Tok::Func),
                (0, "FROM", Tok::Keyword),
                (0, "-- 사용자", Tok::Comment),
                (1, "'홍''길동'", Tok::Str),
                (1, "AND", Tok::Keyword),
                (1, "20", Tok::Num),
                (1, "/* x */", Tok::Comment),
                (2, "create", Tok::Keyword),
                (2, "integer", Tok::Type),
            ],
        );
    }

    #[test]
    fn html_css() {
        let v = toks(
            Lang::Html,
            "<!-- 주석\n끝 --><div class=\"a\" data-x='1'\n  id=main>안녕 &amp; 반가워</div>",
        );
        assert_eq!(v[0], vec![("<!-- 주석".into(), Tok::Comment)]);
        assert!(has_tok(&v, 1, "끝 -->", Tok::Comment));
        assert!(has_tok(&v, 1, "div", Tok::Keyword));
        assert!(has_tok(&v, 1, "class", Tok::Type));
        assert!(has_tok(&v, 1, "\"a\"", Tok::Str));
        assert!(has_tok(&v, 1, "data-x", Tok::Type));
        assert!(has_tok(&v, 2, "id", Tok::Type));
        assert!(has_tok(&v, 2, "&amp;", Tok::Num));
        assert!(has_tok(&v, 2, "div", Tok::Keyword));
        assert!(!v[2].iter().any(|(t, _)| t.contains("안녕")));

        let v = toks(
            Lang::Css,
            "/* 주석 */ .btn:hover, #id > a {\n  color: #fff !important;\n  margin: 0 4px; width: calc(100% - 2em);\n}\n@media (max-width: 600px) { a { b: c } }",
        );
        assert!(has_tok(&v, 0, "/* 주석 */", Tok::Comment));
        assert!(has_tok(&v, 0, ".btn", Tok::Func));
        assert!(has_tok(&v, 0, ":hover", Tok::Type));
        assert!(has_tok(&v, 0, "#id", Tok::Func));
        assert!(has_tok(&v, 0, "a", Tok::Keyword));
        assert!(has_tok(&v, 1, "color", Tok::Type));
        assert!(has_tok(&v, 1, "#fff", Tok::Num));
        assert!(has_tok(&v, 1, "!important", Tok::Keyword));
        assert!(has_tok(&v, 2, "4px", Tok::Num));
        assert!(has_tok(&v, 2, "calc", Tok::Func));
        assert!(has_tok(&v, 2, "100%", Tok::Num));
        assert!(has_tok(&v, 4, "@media", Tok::Keyword));
    }

    #[test]
    fn diff_lines() {
        let v = toks(
            Lang::Diff,
            "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@ fn main\n-옛 줄\n+새 줄\n 그대로\n\\ No newline at end of file",
        );
        assert_eq!(v[0][0].1, Tok::Keyword);
        assert_eq!(v[1][0].1, Tok::Keyword);
        assert_eq!(v[2][0].1, Tok::Keyword);
        assert_eq!(v[3][0], ("@@ -1,2 +1,2 @@".into(), Tok::Func));
        assert_eq!(v[4], vec![("-옛 줄".into(), Tok::Num)]);
        assert_eq!(v[5], vec![("+새 줄".into(), Tok::Str)]);
        assert!(v[6].is_empty());
        assert_eq!(v[7][0].1, Tok::Comment);
    }

    #[test]
    fn edges_never_panic() {
        // 잘린 입력, 글자 경계, 한글 이름: 모든 언어에서 패닉 없이 글자 경계만.
        let samples = [
            "",
            "\"",
            "'",
            "'\\",
            "r#\"",
            "/*",
            "<<",
            "<<EOF",
            "$",
            "${",
            "\\",
            "#",
            "@",
            "<",
            "<!--",
            "&",
            "&;",
            "0x",
            "1e",
            "1e-",
            "가나다 = \"라\"",
            "let 변수 = '한';",
            "a: '",
            "- ",
            "[",
            "{",
            "}}}}",
            "\t\t",
            "ㄱ'ㄴ'",
            "'가",
            "x = '''",
            "`",
            "--",
        ];
        for l in Lang::ALL {
            for s in samples {
                let v = toks(l, &format!("{s}\n{s} 끝\n이름 {s}"));
                assert_eq!(v.len(), 3);
            }
        }
    }

    #[test]
    fn cache_reuses_and_prunes() {
        let mut c = Cache::default();
        let a = c.get(1, || highlight_lines(Lang::Rust, ["fn a"]));
        let b = c.get(1, || unreachable!());
        assert!(Rc::ptr_eq(&a, &b));
        c.get(2, Vec::new);
        assert_eq!((c.len(), c.built), (2, 2));
        c.prune(); // 둘 다 썼음
        assert_eq!(c.len(), 2);
        c.get(2, Vec::new);
        c.prune(); // 1은 쓰지 않음
        assert_eq!(c.len(), 1);
        c.prune();
        assert!(c.is_empty());
    }

    #[test]
    fn korean_identifiers_not_keywords() {
        // 한글이 붙은 낱말은 키워드가 아니다 (`if가` 등).
        let v = toks(Lang::Rust, "let 값if = 1; fn가();");
        assert!(!has_tok(&v, 0, "if", Tok::Keyword));
        assert!(!has_tok(&v, 0, "fn", Tok::Keyword));
    }

    #[test]
    fn bench_like_speed() {
        // 2,000줄 정도는 한 번에 (디버그 빌드에서도) 금방 끝나야 한다. 숫자는 `cargo test --release -- --ignored bench`.
        let src: String = (0..2000)
            .map(|i| format!("    let x{i} = \"문자열 {i}\"; // 주석 {i}\n"))
            .collect();
        let t = highlight_lines(Lang::Rust, src.lines());
        assert_eq!(t.len(), 2000);
        assert!(t.iter().all(|l| l.len() >= 3));
    }

    #[test]
    #[ignore]
    fn bench_tokenize() {
        let src = std::fs::read_to_string(
            std::env::var("SYN_BENCH").unwrap_or_else(|_| "src/preview.rs".into()),
        )
        .unwrap();
        let lines: Vec<&str> = src.lines().collect();
        let t0 = std::time::Instant::now();
        let mut n = 0;
        for _ in 0..20 {
            n += highlight_lines(Lang::Rust, lines.iter().copied()).len();
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / 20.0;
        println!(
            "토큰 나누기: {}줄 {}바이트 {ms:.2}ms ({n})",
            lines.len(),
            src.len()
        );
    }
}
