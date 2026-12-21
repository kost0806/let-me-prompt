//! 파일 내용 불러오기 순수 로직 (FILE-1~5). GTK 없음.
//!
//! - 읽기 [`read_text`]: 일반 파일만(`images::open_regular`, FIFO·장치 거부), UTF-8 텍스트만(NUL·잘못된 UTF-8 거부),
//!   크기 제한(바이트·줄 수)을 넘으면 읽지 않고 [`ReadError::TooBig`].
//! - 넣는 모양 [`ContentBlock`]: `` `/절대/경로` `` 한 줄 + 코드 블록. 펜스는 내용 속 가장 긴 펜스 글자 줄기보다 길게,
//!   커서가 펜스 코드 블록 안이면 바깥과 다른 펜스 글자(백틱↔물결, D43 ⑦). 언어는 확장자([`crate::lang::from_path`]).
//!   줄 끝은 문서 규칙(D19)에 맞춘다: CRLF 전용 문서면 `\r\n`, 아니면 `\n`. 내용의 `\r\n`·`\n`·단독 `\r` 모두 그 줄 끝으로
//!   바꾸고(D43 ④), 다른 바이트는 바꾸지 않는다 (탭·후행 공백 그대로).
//! - 경로만 [`at_ref`]: `@/절대/경로` (Claude Code·Codex 파일 참조). 필요하면 `@"..."`로 감싼다.
//!   경로 뒤에는 공백 하나를 둔다 ([`compose`], D43 ⑤).
//! - 여러 조각(이미지 링크·파일 블록·경로)을 한 번에 [`compose`]로 이어 붙인다.

use std::io::{self, Read};
use std::path::Path;

/// 넣는 방식 (`[files] insert`, FILE-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertMode {
    Content,
    Path,
}

impl InsertMode {
    pub const ALL: [InsertMode; 2] = [InsertMode::Content, InsertMode::Path];

    pub fn as_str(self) -> &'static str {
        match self {
            InsertMode::Content => "content",
            InsertMode::Path => "path",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "content" => Some(InsertMode::Content),
            "path" => Some(InsertMode::Path),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            InsertMode::Content => "내용 넣기",
            InsertMode::Path => "경로만 넣기",
        }
    }

    /// `Shift`를 누르고 있으면 반대 방식 (FILE-3).
    pub fn flipped(self, flip: bool) -> Self {
        match (self, flip) {
            (m, false) => m,
            (InsertMode::Content, true) => InsertMode::Path,
            (InsertMode::Path, true) => InsertMode::Content,
        }
    }
}

/// 크기 제한 (FILE-4). 둘 중 하나라도 넘으면 넣지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_bytes: u64,
    pub max_lines: usize,
}

pub const DEFAULT_MAX_BYTES: u64 = 256 * 1024;
pub const DEFAULT_MAX_LINES: usize = 5_000;
pub const MAX_BYTES_MIN: u64 = 1024;
pub const MAX_BYTES_MAX: u64 = 16 * 1024 * 1024;
pub const MAX_LINES_MIN: usize = 10;
pub const MAX_LINES_MAX: usize = 1_000_000;

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
            max_lines: DEFAULT_MAX_LINES,
        }
    }
}

/// 읽은 텍스트 파일.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextFile {
    pub text: String,
    pub bytes: u64,
    pub lines: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// 일반 파일이 아님 (폴더·FIFO·장치) 또는 없음.
    NotRegular,
    /// NUL 바이트가 있음 (바이너리).
    Binary,
    /// UTF-8이 아님.
    NotUtf8,
    /// 크기 제한을 넘음. `bytes`는 파일 크기, `lines`는 바이트 제한 안에서 센 줄 수(바이트로 넘었으면 `None`).
    TooBig {
        bytes: u64,
        lines: Option<usize>,
    },
    Io(String),
}

/// 줄 수: 줄바꿈 수 + (마지막 줄이 줄바꿈으로 끝나지 않으면 1). 빈 파일은 0. `\r\n`·`\n`·단독 `\r` 모두 한 줄 끝.
pub fn line_count(text: &str) -> usize {
    let b = text.as_bytes();
    let mut n = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\n' => n += 1,
            b'\r' if b.get(i + 1) != Some(&b'\n') => n += 1,
            _ => {}
        }
        i += 1;
    }
    if !b.is_empty() && !matches!(b[b.len() - 1], b'\n' | b'\r') {
        n += 1;
    }
    n
}

/// 바이트가 넣을 수 있는 텍스트인가 (FILE-4): NUL이 없고 UTF-8. UTF-8 BOM은 뗀다.
pub fn decode_text(bytes: &[u8]) -> Result<String, ReadError> {
    let body = bytes.strip_prefix(crate::document::BOM).unwrap_or(bytes);
    if body.contains(&0) {
        return Err(ReadError::Binary);
    }
    std::str::from_utf8(body)
        .map(str::to_owned)
        .map_err(|_| ReadError::NotUtf8)
}

/// 이미 연 파일에서 텍스트를 읽는다 (작업 스레드). 크기를 먼저 보고, 제한 + 1바이트까지만 읽는다.
pub fn read_open(f: &mut std::fs::File, limits: Limits) -> Result<TextFile, ReadError> {
    let io = |e: io::Error| ReadError::Io(e.to_string());
    let size = f.metadata().map_err(io)?.len();
    if size > limits.max_bytes {
        return Err(ReadError::TooBig {
            bytes: size,
            lines: None,
        });
    }
    let mut buf = Vec::with_capacity(size as usize);
    f.take(limits.max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(io)?;
    if buf.len() as u64 > limits.max_bytes {
        // 읽는 사이 커졌다.
        return Err(ReadError::TooBig {
            bytes: buf.len() as u64,
            lines: None,
        });
    }
    let text = decode_text(&buf)?;
    let lines = line_count(&text);
    if lines > limits.max_lines {
        return Err(ReadError::TooBig {
            bytes: buf.len() as u64,
            lines: Some(lines),
        });
    }
    Ok(TextFile {
        text,
        bytes: buf.len() as u64,
        lines,
    })
}

/// 경로의 파일을 읽는다 (일반 파일만).
pub fn read_text(path: &Path, limits: Limits) -> Result<TextFile, ReadError> {
    let mut f = crate::images::open_regular(path).map_err(|e| match e.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::NotFound => ReadError::NotRegular,
        _ => ReadError::Io(e.to_string()),
    })?;
    read_open(&mut f, limits)
}

/// 가장 긴 백틱 줄기 길이.
fn longest_run(s: &str, c: char) -> usize {
    let (mut best, mut cur) = (0, 0);
    for ch in s.chars() {
        if ch == c {
            cur += 1;
            best = best.max(cur);
        } else {
            cur = 0;
        }
    }
    best
}

/// 코드 블록 펜스: 내용에 백틱이 세 개 이상 이어진 곳이 있으면 그보다 하나 긴 펜스 (FILE-2).
pub fn fence_for(content: &str) -> String {
    fence_of('`', longest_run(content, '`'))
}

/// 펜스 글자 `c`로, 내용 속 가장 긴 `c` 줄기(`run`)보다 긴 펜스 (최소 3개).
fn fence_of(c: char, run: usize) -> String {
    c.to_string().repeat(if run >= 3 { run + 1 } else { 3 })
}

/// 경로를 코드 스팬으로 감싼다 (CommonMark): 경로 속 가장 긴 백틱 줄기보다 긴 백틱으로, 백틱으로 시작·끝나면 공백을 덧댄다.
/// 줄바꿈은 코드 스팬 안에서 공백이 되므로 경로 줄이 한 줄이 되게 `\n`·`\r`은 `\u{FFFD}`로 바꿔 보인다 (보이기용 줄이다).
pub fn code_span(path: &str) -> String {
    let p: String = path
        .chars()
        .map(|c| {
            if c == '\n' || c == '\r' {
                '\u{FFFD}'
            } else {
                c
            }
        })
        .collect();
    let ticks = "`".repeat(longest_run(&p, '`') + 1);
    let pad = if p.starts_with('`') || p.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{ticks}{pad}{p}{pad}{ticks}")
}

/// 경로 참조 `@/절대/경로` (FILE-3).
///
/// Claude Code는 프롬프트에서 `(^|\s)@"([^"]+)"`와 `(^|\s)@([^\s]+)\b`로 파일 참조를 찾는다 (설치된 cli.js에서 확인).
/// 감싸지 않은 형식은 공백에서 끊기고, 끝의 `\b`(JS 정규식, ASCII 기준) 때문에 마지막 글자가 ASCII 글자·숫자·`_`가
/// 아니면(`)`, `~`, 한글 등) 앞쪽 단어 경계까지 잘린다. 그래서 공백이 있거나 끝 글자가 그렇지 않으면 `@"..."`로 감싼다.
/// 경로에 `"`도 있으면 어느 형식으로도 정확히 쓸 수 없어 감싼 형식을 그대로 쓴다 (드묾).
pub fn at_ref(path: &str) -> String {
    let needs_quote = path.chars().any(char::is_whitespace)
        || !path
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    if needs_quote {
        format!("@\"{path}\"")
    } else {
        format!("@{path}")
    }
}

/// 내용의 줄 끝을 문서 규칙으로 바꾼다: `\r\n`·`\n`·단독 `\r`을 `eol`로 (D43 ④: 단독 `\r`만으로 줄이 끝나는 파일도
/// 닫는 펜스가 제 줄에 오게). 다른 바이트는 그대로.
pub fn normalize_eol(content: &str, eol: &str) -> String {
    let mut out = String::with_capacity(content.len() + content.len() / 32);
    let mut it = content.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                out.push_str(eol);
            }
            '\n' => out.push_str(eol),
            _ => out.push(c),
        }
    }
    out
}

/// 파일 내용 조각의 재료 (작업 스레드에서 만든다). 펜스는 넣을 자리를 알아야 정하므로 [`ContentBlock::render`]에서.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentBlock {
    /// 경로 줄 (코드 스팬).
    head: String,
    lang: &'static str,
    /// 줄 끝을 문서 규칙으로 바꾼 내용.
    body: String,
    eol: &'static str,
    /// 내용 속 가장 긴 백틱·물결 줄기.
    ticks: usize,
    tildes: usize,
}

impl ContentBlock {
    pub fn new(path: &Path, content: &str, eol: &'static str) -> Self {
        Self {
            head: code_span(&crate::paths::text(path)),
            lang: crate::lang::from_path(path)
                .map(|l| l.fence_name())
                .unwrap_or(""),
            body: normalize_eol(content, eol),
            eol,
            ticks: longest_run(content, '`'),
            tildes: longest_run(content, '~'),
        }
    }

    /// 내용 속에 펜스 글자 `c`로 길이 `n`인 바깥 펜스 블록을 닫는 줄이 있는가 (D45 ⑤): 들여쓰기 공백 3칸 이하,
    /// `c`가 `n`개 이상, 그 뒤는 공백뿐. 그런 내용은 펜스 글자를 바꿔도 바깥 블록이 거기서 닫힌다.
    pub fn closes_outer(&self, c: char, n: usize) -> bool {
        self.body.split('\n').any(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let t = line.trim_start_matches(' ');
            if line.len() - t.len() > 3 {
                return false;
            }
            let run = t.chars().take_while(|&x| x == c).count();
            run >= n.max(3) && t[run * c.len_utf8()..].trim().is_empty()
        })
    }

    /// 경로 줄 + 코드 블록 (FILE-2). 마지막 줄바꿈은 붙이지 않는다 (닫는 펜스로 끝남).
    /// 내용이 줄바꿈(`\n`)으로 끝나지 않으면 닫는 펜스 앞에 줄바꿈을 넣는다. 빈 파일은 여는 펜스 바로 다음 줄이 닫는 펜스.
    /// `outer`: 넣을 자리를 둘러싼 펜스 코드 블록의 펜스 글자. 있으면 다른 글자로 펜스를 만들어 바깥 블록을 닫지 않는다 (D43 ⑦).
    pub fn render(&self, outer: Option<char>) -> String {
        let fence = match outer {
            Some('`') => fence_of('~', self.tildes),
            _ => fence_of('`', self.ticks),
        };
        let eol = self.eol;
        let mut s = String::with_capacity(self.body.len() + self.head.len() + 32);
        s.push_str(&self.head);
        s.push_str(eol);
        s.push_str(&fence);
        s.push_str(self.lang);
        s.push_str(eol);
        s.push_str(&self.body);
        if !self.body.is_empty() && !self.body.ends_with('\n') {
            s.push_str(eol);
        }
        s.push_str(&fence);
        s
    }
}

/// 파일 내용 조각 (둘러싼 코드 블록 없음): [`ContentBlock::render`]`(None)`.
pub fn content_block(path: &Path, content: &str, eol: &'static str) -> String {
    ContentBlock::new(path, content, eol).render(None)
}

/// 넣을 조각 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// 한 줄 (이미지 링크). 뒤에 글자가 없으면 줄바꿈 없이 끝난다 (이미지 IMG-5와 같음).
    Line(String),
    /// 경로 참조 `@/경로` (FILE-3). 조각이 모두 경로면 줄을 바꾸지 않고 커서 자리에 공백으로 이어 넣는다 (D43 ⑩).
    /// 마지막 조각이면 뒤에 공백 하나를 두고 같은 줄의 뒤 글자는 그대로 이어진다 (D43 ⑤).
    Path(String),
    /// 여러 줄 블록 (파일 내용). 닫는 펜스 뒤에 글자를 이어 치지 않게 늘 줄바꿈으로 끝낸다.
    Block(String),
}

/// 커서 자리에 넣을 글 (FILE-2, IMG-5). 조각마다 줄을 차지하게 한다:
/// 커서 앞(같은 줄)에 글자가 있으면 앞에 줄바꿈, 조각 사이 줄바꿈, 마지막이 블록이거나 뒤에 글자가 있으면 끝에 줄바꿈.
/// 마지막이 경로 참조면(D43 ⑤) 줄을 바꾸지 않고, 뒤가 줄 끝이거나 공백이 아닌 글자면 경로 뒤에 공백 하나를 둔다
/// (`@/경로참고`처럼 붙으면 Claude Code가 참조를 잘못 읽음). 커서는 그 공백 뒤.
/// 돌려주는 값: (넣을 글, 넣은 뒤 커서 위치 = 넣을 글 시작부터 센 글자 수).
/// 조각이 모두 [`Piece::Line`]이고 `eol`이 `\n`이면 [`crate::images::insertion`]과 같은 결과다.
///
/// 조각이 모두 경로 참조면(경로만 넣기, D43 ⑩) 줄을 바꾸지 않는다: 커서 앞 글자가 공백이 아니면(줄 처음이 아니면) 앞에 공백 하나,
/// 경로 사이는 공백 하나, 뒤는 위 ⑤ 규칙 (`(^|\s)@`가 지켜진다).
pub fn compose(
    before_on_line: &str,
    after_on_line: &str,
    pieces: &[Piece],
    eol: &str,
) -> (String, usize) {
    let trail = |s: &mut String| {
        if after_on_line
            .chars()
            .next()
            .is_none_or(|c| !c.is_whitespace())
        {
            s.push(' ');
        }
    };
    if !pieces.is_empty() && pieces.iter().all(|p| matches!(p, Piece::Path(_))) {
        let mut s = String::new();
        if before_on_line
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace())
        {
            s.push(' ');
        }
        for (i, p) in pieces.iter().enumerate() {
            if i > 0 {
                s.push(' ');
            }
            if let Piece::Path(t) = p {
                s.push_str(t);
            }
        }
        trail(&mut s);
        let cursor = s.chars().count();
        return (s, cursor);
    }
    let mut s = String::new();
    if !before_on_line.trim().is_empty() {
        s.push_str(eol);
    }
    for (i, p) in pieces.iter().enumerate() {
        if i > 0 {
            s.push_str(eol);
        }
        match p {
            Piece::Line(t) | Piece::Path(t) | Piece::Block(t) => s.push_str(t),
        }
    }
    match pieces.last() {
        Some(Piece::Block(_)) => {
            s.push_str(eol);
            let cursor = s.chars().count();
            (s, cursor)
        }
        Some(Piece::Path(_)) => {
            trail(&mut s);
            let cursor = s.chars().count();
            (s, cursor)
        }
        _ => {
            let cursor = s.chars().count();
            if !after_on_line.trim().is_empty() {
                s.push_str(eol);
            }
            (s, cursor)
        }
    }
}

/// 파일 이름 (안내 줄용).
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lmp-files-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn fence_length() {
        assert_eq!(fence_for("fn main() {}\n"), "```");
        assert_eq!(fence_for("a `b` c ``d``"), "```");
        assert_eq!(fence_for("```rust\nx\n```\n"), "````");
        assert_eq!(fence_for("x\n`````\n"), "``````");
    }

    #[test]
    fn line_endings_follow_document() {
        let p = Path::new("/w/main.rs");
        // LF 문서: CRLF 내용도 LF로, 끝 줄바꿈 없는 내용은 닫는 펜스 앞에 줄바꿈.
        assert_eq!(
            content_block(p, "a\r\nb", "\n"),
            "`/w/main.rs`\n```rust\na\nb\n```"
        );
        // CRLF 문서: 모두 CRLF, 단독 \r도 (D43 ④). 탭·후행 공백 그대로.
        assert_eq!(
            content_block(p, "\tx  \ny\r\n z\rq\n", "\r\n"),
            "`/w/main.rs`\r\n```rust\r\n\tx  \r\ny\r\n z\r\nq\r\n```"
        );
        // 단독 \r로만 줄이 끝나는 파일: 문서 줄 끝으로, 닫는 펜스가 제 줄에 와서 블록이 닫힌다.
        let b = content_block(Path::new("/w/a.txt"), "a\rb\rc\r", "\n");
        assert_eq!(b, "`/w/a.txt`\n```\na\nb\nc\n```");
        assert_eq!(
            content_block(Path::new("/w/a.txt"), "a\rb", "\r\n"),
            "`/w/a.txt`\r\n```\r\na\r\nb\r\n```"
        );
        let doc = format!("{b}\n뒤 글");
        let evs: Vec<_> = pulldown_cmark::Parser::new(&doc).collect();
        assert!(evs.iter().any(|e| matches!(
            e,
            pulldown_cmark::Event::Text(t) if t.as_ref() == "뒤 글"
        )));
        // 빈 파일.
        assert_eq!(
            content_block(Path::new("/w/a.txt"), "", "\n"),
            "`/w/a.txt`\n```\n```"
        );
        // 내용 속 펜스 → 더 긴 펜스, 다시 읽어도 블록 하나.
        let b = content_block(Path::new("/w/r.md"), "```sh\nls\n```\n", "\n");
        assert_eq!(b, "`/w/r.md`\n````\n```sh\nls\n```\n````");
        let blocks = pulldown_cmark::Parser::new(&b)
            .filter(|e| {
                matches!(
                    e,
                    pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(_))
                )
            })
            .count();
        assert_eq!(blocks, 1);
    }

    #[test]
    fn fence_inside_outer_block() {
        // 바깥이 백틱 블록이면 물결 펜스 (내용 속 가장 긴 물결 줄기보다 길게), 바깥이 물결이면 백틱.
        let c = ContentBlock::new(Path::new("/w/a.py"), "x = 1\n~~~~\n", "\n");
        assert_eq!(
            c.render(Some('`')),
            "`/w/a.py`\n~~~~~python\nx = 1\n~~~~\n~~~~~"
        );
        assert_eq!(
            c.render(Some('~')),
            "`/w/a.py`\n```python\nx = 1\n~~~~\n```"
        );
        assert_eq!(c.render(None), c.render(Some('~')));
        let c = ContentBlock::new(Path::new("/w/a"), "```\n", "\n");
        assert_eq!(c.render(Some('~')), "`/w/a`\n````\n```\n````");
        assert_eq!(c.render(Some('`')), "`/w/a`\n~~~\n```\n~~~");
        // 문서 속 바깥 블록 안에 넣어도 바깥 블록은 원래 닫히던 자리에서 닫힌다.
        let block = ContentBlock::new(Path::new("/w/b.rs"), "fn f() {}\n", "\n");
        let outer_end = |doc: &str| {
            pulldown_cmark::Parser::new(doc)
                .into_offset_iter()
                .filter_map(|(e, r)| match e {
                    pulldown_cmark::Event::End(pulldown_cmark::TagEnd::CodeBlock) => Some(r.end),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let before = "```text\nA\n";
        let after = "```\n뒤\n";
        let doc = format!("{before}{}\n{after}", block.render(Some('`')));
        let closing = |doc: &str| doc.rfind("```\n뒤").unwrap() + 3;
        assert_eq!(outer_end(&doc), vec![closing(&doc)]);
        let blocks = pulldown_cmark::Parser::new(&doc)
            .filter(|e| {
                matches!(
                    e,
                    pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(_))
                )
            })
            .count();
        assert_eq!(blocks, 1);
        // 예전 모양(백틱)이었다면 바깥 블록이 넣은 블록의 여는 펜스에서 닫혔다.
        let bad = format!("{before}{}\n{after}", block.render(None));
        assert_ne!(outer_end(&bad), vec![closing(&bad)]);
    }

    #[test]
    fn content_that_closes_outer_block() {
        let readme = ContentBlock::new(
            Path::new("/w/README.md"),
            "# Title\n```bash\nls\n```\ntext\n",
            "\n",
        );
        assert!(readme.closes_outer('`', 3));
        assert!(!readme.closes_outer('`', 4));
        assert!(!readme.closes_outer('~', 3));
        let c = |s: &str| ContentBlock::new(Path::new("/w/a"), s, "\r\n");
        assert!(c("x\r\n   ```  \r\ny").closes_outer('`', 3));
        assert!(!c("x\n    ```\n").closes_outer('`', 3)); // 들여쓰기 4칸은 닫지 않음
        assert!(!c("```bash\n").closes_outer('`', 3)); // 뒤에 글자가 있으면 닫지 않음
        assert!(c("~~~~~\n").closes_outer('~', 4));
        assert!(!c("~~~\n").closes_outer('~', 4));
        assert!(c("a\r````").closes_outer('`', 3)); // 단독 CR도 줄 끝 (D43 ④)
        // 실제로 pulldown-cmark에서도: 바깥 ```rust 블록 안에 넣으면 README 안 ```에서 닫힌다.
        let doc = format!("```rust\n{}\n```\n뒤\n", readme.render(Some('`')));
        let ends = pulldown_cmark::Parser::new(&doc)
            .filter(|e| {
                matches!(
                    e,
                    pulldown_cmark::Event::End(pulldown_cmark::TagEnd::CodeBlock)
                )
            })
            .count();
        assert!(ends >= 2, "바깥 블록이 일찍 닫히지 않음: {doc}");
    }

    #[test]
    fn path_wrapping() {
        assert_eq!(code_span("/a/b.rs"), "`/a/b.rs`");
        assert_eq!(code_span("/a/x`y.rs"), "``/a/x`y.rs``");
        assert_eq!(code_span("/a/x``y`"), "``` /a/x``y` ```");
        assert_eq!(code_span("/a/n\nb"), "`/a/n\u{FFFD}b`");
        // pulldown-cmark로 되읽으면 경로 그대로.
        for p in ["/a/x`y.rs", "/a/x``y`", "/a/sp ace.rs"] {
            let s = code_span(p);
            let got: Vec<String> = pulldown_cmark::Parser::new(&s)
                .filter_map(|e| match e {
                    pulldown_cmark::Event::Code(c) => Some(c.to_string()),
                    _ => None,
                })
                .collect();
            assert_eq!(got, vec![p.to_string()], "{s}");
        }
        assert_eq!(at_ref("/home/u/src/main.rs"), "@/home/u/src/main.rs");
        assert_eq!(at_ref("/home/u/my notes.md"), "@\"/home/u/my notes.md\"");
        assert_eq!(at_ref("/home/u/메모"), "@\"/home/u/메모\"");
        assert_eq!(at_ref("/home/u/f(1)"), "@\"/home/u/f(1)\"");
        assert_eq!(at_ref("/home/u/메모.txt"), "@/home/u/메모.txt");
    }

    #[test]
    fn utf8_and_binary() {
        assert_eq!(decode_text(b"abc").unwrap(), "abc");
        assert_eq!(decode_text(b"\xEF\xBB\xBFabc").unwrap(), "abc");
        assert_eq!(decode_text(b"a\0b"), Err(ReadError::Binary));
        assert_eq!(decode_text(b"\xff\xfe"), Err(ReadError::NotUtf8));
        assert_eq!(decode_text("한글".as_bytes()).unwrap(), "한글");
    }

    #[test]
    fn counting_lines() {
        assert_eq!(line_count(""), 0);
        assert_eq!(line_count("a"), 1);
        assert_eq!(line_count("a\n"), 1);
        assert_eq!(line_count("a\nb"), 2);
        assert_eq!(line_count("a\r\nb\r\n"), 2);
        assert_eq!(line_count("a\rb"), 2);
    }

    #[test]
    fn limits_and_special_files() {
        let d = tmp("limits");
        let small = Limits {
            max_bytes: 10,
            max_lines: 3,
        };
        std::fs::write(d.join("ok"), "a\nb\n").unwrap();
        let t = read_text(&d.join("ok"), small).unwrap();
        assert_eq!((t.text.as_str(), t.bytes, t.lines), ("a\nb\n", 4, 2));
        std::fs::write(d.join("big"), "0123456789x").unwrap();
        assert_eq!(
            read_text(&d.join("big"), small),
            Err(ReadError::TooBig {
                bytes: 11,
                lines: None
            })
        );
        std::fs::write(d.join("lines"), "1\n2\n3\n4\n").unwrap();
        assert_eq!(
            read_text(&d.join("lines"), small),
            Err(ReadError::TooBig {
                bytes: 8,
                lines: Some(4)
            })
        );
        std::fs::write(d.join("bin"), b"\x89PNG\0\0").unwrap();
        assert_eq!(read_text(&d.join("bin"), small), Err(ReadError::Binary));
        // 정확히 제한이면 넣는다.
        std::fs::write(d.join("edge"), "1\n2\n3\n").unwrap();
        assert!(read_text(&d.join("edge"), small).is_ok());
        // 폴더·FIFO·없는 파일은 일반 파일이 아님 (FIFO를 열다 막히지 않음).
        assert_eq!(read_text(&d, small), Err(ReadError::NotRegular));
        #[cfg(unix)]
        {
            let fifo = d.join("fifo");
            let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
            // SAFETY: 경로 문자열은 NUL로 끝나는 유효한 C 문자열.
            assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
            assert_eq!(read_text(&fifo, small), Err(ReadError::NotRegular));
        }
        assert_eq!(
            read_text(&d.join("none"), small),
            Err(ReadError::NotRegular)
        );
        #[cfg(unix)]
        assert_eq!(
            read_text(Path::new("/dev/null"), small),
            Err(ReadError::NotRegular)
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn compose_pieces() {
        let img = Piece::Line("![이미지 1](/i.png)".into());
        let blk = Piece::Block("`/a`\n```\nx\n```".into());
        // 이미지만이면 images::insertion과 같다.
        for (b, a) in [("", ""), ("앞", ""), ("", "뒤"), ("앞", "뒤")] {
            let links = vec!["![이미지 1](/i.png)".to_string()];
            assert_eq!(
                compose(b, a, std::slice::from_ref(&img), "\n"),
                crate::images::insertion(b, a, &links)
            );
        }
        // 줄 가운데: 새 줄에서 시작, 블록 뒤는 늘 줄바꿈, 커서는 블록 다음 줄 처음.
        let (s, c) = compose("앞", "뒤", std::slice::from_ref(&blk), "\n");
        assert_eq!(s, "\n`/a`\n```\nx\n```\n");
        assert_eq!(c, s.chars().count());
        // 섞어서 차례대로, CRLF.
        let (s, _) = compose("", "", &[img, blk.clone()], "\r\n");
        assert_eq!(s, "![이미지 1](/i.png)\r\n`/a`\n```\nx\n```\r\n");
        // 경로 참조 (D43 ⑤): 줄 끝이면 뒤에 공백 하나 + 커서는 그 뒤, 공백 아닌 글자가 이어지면 공백을 두고 같은 줄에.
        let at = Piece::Path("@/p/a.md".into());
        let path = std::slice::from_ref(&at);
        assert_eq!(compose("", "", path, "\n"), ("@/p/a.md ".into(), 9));
        // 줄을 바꾸지 않고 커서 자리에 (D43 ⑩): 앞 글자가 공백이 아니면 앞에 공백, 공백이면 그대로.
        assert_eq!(compose("앞", "", path, "\n"), (" @/p/a.md ".into(), 10));
        assert_eq!(compose("앞 ", "", path, "\n"), ("@/p/a.md ".into(), 9));
        assert_eq!(compose("이 ", "를 봐", path, "\n"), ("@/p/a.md ".into(), 9));
        assert_eq!(compose("이", " 봐", path, "\n"), (" @/p/a.md".into(), 9));
        assert_eq!(compose("", "참고", path, "\n"), ("@/p/a.md ".into(), 9));
        assert_eq!(compose("", " 참고", path, "\n"), ("@/p/a.md".into(), 8));
        assert_eq!(compose("", "\t", path, "\n"), ("@/p/a.md".into(), 8));
        // 여럿이면 같은 줄에 공백 하나로 잇는다.
        let two = [at.clone(), Piece::Path("@/p/b.md".into())];
        assert_eq!(
            compose("", "", &two, "\r\n"),
            ("@/p/a.md @/p/b.md ".into(), 18)
        );
        assert_eq!(
            compose("앞", "뒤", &two, "\n"),
            (" @/p/a.md @/p/b.md ".into(), 19)
        );
        // 경로 뒤에 블록이 오면 블록 규칙, 블록 뒤 경로면 경로 규칙.
        assert_eq!(
            compose("", "뒤", &[at.clone(), blk.clone()], "\n").0,
            "@/p/a.md\n`/a`\n```\nx\n```\n"
        );
        assert_eq!(
            compose("", "뒤", &[blk, at], "\n").0,
            "`/a`\n```\nx\n```\n@/p/a.md "
        );
    }

    #[test]
    fn mode_flip() {
        assert_eq!(InsertMode::Content.flipped(true), InsertMode::Path);
        assert_eq!(InsertMode::Path.flipped(true), InsertMode::Content);
        assert_eq!(InsertMode::Path.flipped(false), InsertMode::Path);
        assert_eq!(InsertMode::parse("PATH"), Some(InsertMode::Path));
        assert_eq!(InsertMode::parse("x"), None);
    }
}
