//! 편집 대상 파일 읽기·쓰기 (INT-3~7).
//!
//! **불변 조건: 텍스트 버퍼 = 원문.** 화면의 `GtkTextBuffer`에는 파일 바이트를
//! UTF-8로 해석한 문자열을 그대로 넣는다 (BOM만 떼어 둔다). 줄바꿈도 바꾸지 않는다
//! (`GtkTextBuffer`는 `\r\n`을 줄 구분 하나로 다루면서 문자열은 그대로 보존한다).
//! 저장할 때는 [`encode`]가 BOM을 되붙이고, 원본이 CRLF 전용이었으면 새로 친 단독
//! `\n`만 `\r\n`으로 바꾼다. 그래서 사용자가 건드리지 않은 바이트는 그대로 남는다 (INT-5, INT-6).

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const BOM: &[u8] = b"\xEF\xBB\xBF";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    /// LF만 있거나 줄바꿈이 없음. 새 줄은 `\n`.
    Lf,
    /// CRLF만 있음. 새로 친 `\n`은 저장할 때 `\r\n`이 된다.
    Crlf,
    /// 둘 다 섞여 있음. 아무것도 바꾸지 않는다 (새 줄은 `\n`).
    Mixed,
}

pub fn detect_line_ending(text: &str) -> LineEnding {
    let b = text.as_bytes();
    let (mut crlf, mut lf) = (0usize, 0usize);
    for (i, &c) in b.iter().enumerate() {
        if c == b'\n' {
            if i > 0 && b[i - 1] == b'\r' {
                crlf += 1;
            } else {
                lf += 1;
            }
        }
    }
    match (crlf, lf) {
        (0, _) => LineEnding::Lf,
        (_, 0) => LineEnding::Crlf,
        _ => LineEnding::Mixed,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    IsDirectory,
    NotUtf8,
    /// NUL 바이트는 GtkTextBuffer에 넣을 수 없다.
    ContainsNul,
    Io {
        kind: io::ErrorKind,
        message: String,
    },
}

impl LoadError {
    /// 안내 줄에 보여줄 이유.
    pub fn reason_ko(&self) -> String {
        match self {
            LoadError::IsDirectory => "폴더임".into(),
            LoadError::NotUtf8 => "UTF-8 텍스트가 아님".into(),
            LoadError::ContainsNul => "텍스트가 아닌 바이트(NUL)가 있음".into(),
            LoadError::Io { kind, message } => match kind {
                io::ErrorKind::PermissionDenied => "읽기 권한 없음".into(),
                _ => message.clone(),
            },
        }
    }
}

/// 디코딩 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    pub bom: bool,
    pub text: String,
    pub line_ending: LineEnding,
}

pub fn decode(bytes: &[u8]) -> Result<Decoded, LoadError> {
    let (bom, body) = match bytes.strip_prefix(BOM) {
        Some(rest) => (true, rest),
        None => (false, bytes),
    };
    if body.contains(&0) {
        return Err(LoadError::ContainsNul);
    }
    let text = std::str::from_utf8(body)
        .map_err(|_| LoadError::NotUtf8)?
        .to_owned();
    let line_ending = detect_line_ending(&text);
    Ok(Decoded {
        bom,
        text,
        line_ending,
    })
}

/// 버퍼 문자열을 저장할 바이트로 바꾼다.
pub fn encode(text: &str, bom: bool, line_ending: LineEnding) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 8);
    if bom {
        out.extend_from_slice(BOM);
    }
    match line_ending {
        LineEnding::Crlf => {
            let b = text.as_bytes();
            for (i, &c) in b.iter().enumerate() {
                if c == b'\n' && (i == 0 || b[i - 1] != b'\r') {
                    out.push(b'\r');
                }
                out.push(c);
            }
        }
        LineEnding::Lf | LineEnding::Mixed => out.extend_from_slice(text.as_bytes()),
    }
    out
}

/// 열린 문서.
#[derive(Debug, Clone)]
pub struct Document {
    pub path: PathBuf,
    /// 시작할 때 파일이 있었는가 (INT-7).
    pub existed: bool,
    /// 시작할 때 읽은 바이트 그대로.
    pub original: Vec<u8>,
    pub bom: bool,
    pub line_ending: LineEnding,
    /// 버퍼에 넣을 처음 문자열.
    pub text: String,
}

impl Document {
    pub fn load(path: &Path) -> Result<Document, LoadError> {
        match std::fs::metadata(path) {
            Ok(m) if m.is_dir() => return Err(LoadError::IsDirectory),
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // INT-7: 없으면 빈 문서로 시작하고 저장할 때 만든다.
                return Ok(Document {
                    path: path.to_owned(),
                    existed: false,
                    original: Vec::new(),
                    bom: false,
                    line_ending: LineEnding::Lf,
                    text: String::new(),
                });
            }
            Err(e) => return Err(io_err(e)),
        }
        let bytes = std::fs::read(path).map_err(io_err)?;
        let d = decode(&bytes)?;
        Ok(Document {
            path: path.to_owned(),
            existed: true,
            original: bytes,
            bom: d.bom,
            line_ending: d.line_ending,
            text: d.text,
        })
    }

    pub fn encode(&self, text: &str) -> Vec<u8> {
        encode(text, self.bom, self.line_ending)
    }

    /// 저장한다. 내용이 처음과 같고 파일이 아직 있으면 쓰지 않는다 (수정 시각도 안 바뀜).
    /// 돌려주는 값: 실제로 썼는가.
    pub fn save(&self, bytes: &[u8]) -> io::Result<bool> {
        if self.existed && bytes == self.original.as_slice() && self.path.exists() {
            return Ok(false);
        }
        write_in_place(&self.path, bytes)?;
        Ok(true)
    }

    /// 상단 바에 보여줄 파일 이름.
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.to_string_lossy().into_owned())
    }
}

fn io_err(e: io::Error) -> LoadError {
    LoadError::Io {
        kind: e.kind(),
        message: e.to_string(),
    }
}

/// 같은 경로에 제자리 덮어쓰기 (INT-4). 새 파일을 만들어 바꿔치기하지 않으므로
/// inode·권한·소유자·하드 링크·심볼릭 링크가 그대로다.
/// 먼저 열어 보고(권한 오류는 여기서 원본을 건드리기 전에 난다) 앞에서부터 쓴 뒤 길이를 맞춘다.
pub fn write_in_place(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    f.write_all(bytes)?;
    f.set_len(bytes.len() as u64)?;
    f.sync_all()?;
    Ok(())
}

/// 저장 실패 이유 (안내 줄 표시용).
pub fn save_error_reason(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => "쓰기 권한 없음".into(),
        io::ErrorKind::NotFound => "폴더를 찾을 수 없음".into(),
        io::ErrorKind::StorageFull => "디스크 공간 부족".into(),
        io::ErrorKind::ReadOnlyFilesystem => "읽기 전용 파일 시스템".into(),
        io::ErrorKind::IsADirectory => "폴더임".into(),
        _ => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    fn roundtrip(bytes: &[u8]) {
        let d = decode(bytes).unwrap();
        assert_eq!(encode(&d.text, d.bom, d.line_ending), bytes, "{bytes:?}");
    }

    #[test]
    fn untouched_bytes_roundtrip() {
        for b in [
            &b""[..],
            b"hello",
            b"hello\n",
            b"a\nb\n\n",
            b"a\r\nb\r\n",
            b"a\r\nb",
            b"a\r\nb\nc\r\n",
            b"\xEF\xBB\xBF# \xED\x95\x9C\xEA\xB8\x80\r\n",
            b"lone\rcr\n",
            b"\n\n\n",
            b"  trailing spaces  \t\n",
            "**굵게** `코드`\n| a | b |\n|---|---|\n".as_bytes(),
        ] {
            roundtrip(b);
        }
    }

    #[test]
    fn detect() {
        assert_eq!(detect_line_ending("a\nb"), LineEnding::Lf);
        assert_eq!(detect_line_ending("ab"), LineEnding::Lf);
        assert_eq!(detect_line_ending("a\r\nb\r\n"), LineEnding::Crlf);
        assert_eq!(detect_line_ending("a\r\nb\n"), LineEnding::Mixed);
    }

    #[test]
    fn crlf_new_lines_follow_file() {
        // 원본 "a\r\n" 뒤에 사용자가 "b\nc"를 쳤다.
        assert_eq!(encode("a\r\nb\nc", false, LineEnding::Crlf), b"a\r\nb\r\nc");
        assert_eq!(encode("\n", false, LineEnding::Crlf), b"\r\n");
    }

    #[test]
    fn mixed_is_left_alone() {
        assert_eq!(
            encode("a\r\nb\nc\n", false, LineEnding::Mixed),
            b"a\r\nb\nc\n"
        );
    }

    #[test]
    fn bom_preserved() {
        let d = decode(b"\xEF\xBB\xBFx").unwrap();
        assert!(d.bom);
        assert_eq!(d.text, "x");
        assert_eq!(encode("xy", true, LineEnding::Lf), b"\xEF\xBB\xBFxy");
    }

    #[test]
    fn rejects_non_utf8_and_nul() {
        assert_eq!(decode(b"\xff\xfe"), Err(LoadError::NotUtf8));
        assert_eq!(decode(b"a\0b"), Err(LoadError::ContainsNul));
    }

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lmp-doc-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_file_starts_empty_and_is_created() {
        let d = tmpdir("missing");
        let p = d.join("new.md");
        let doc = Document::load(&p).unwrap();
        assert!(!doc.existed);
        assert_eq!(doc.text, "");
        assert!(doc.save(b"hi").unwrap());
        assert_eq!(std::fs::read(&p).unwrap(), b"hi");
    }

    #[test]
    fn directory_is_load_error() {
        let d = tmpdir("dir");
        assert_eq!(Document::load(&d).unwrap_err(), LoadError::IsDirectory);
    }

    #[test]
    fn in_place_keeps_inode_and_mode() {
        let d = tmpdir("inplace");
        let p = d.join("f.md");
        std::fs::write(&p, b"a much longer original content\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
        let before = std::fs::metadata(&p).unwrap();
        let doc = Document::load(&p).unwrap();
        assert!(doc.save(b"short").unwrap());
        let after = std::fs::metadata(&p).unwrap();
        assert_eq!(before.ino(), after.ino());
        assert_eq!(after.mode() & 0o777, 0o640);
        assert_eq!(std::fs::read(&p).unwrap(), b"short");
    }

    #[test]
    fn unchanged_content_not_rewritten() {
        let d = tmpdir("unchanged");
        let p = d.join("f.md");
        std::fs::write(&p, b"x\r\n").unwrap();
        let doc = Document::load(&p).unwrap();
        let bytes = doc.encode(&doc.text);
        assert!(!doc.save(&bytes).unwrap());
        // 파일이 그새 지워졌으면 다시 만든다 (INT-4).
        std::fs::remove_file(&p).unwrap();
        assert!(doc.save(&bytes).unwrap());
        assert_eq!(std::fs::read(&p).unwrap(), b"x\r\n");
    }

    #[test]
    fn symlink_target_is_written() {
        let d = tmpdir("symlink");
        let real = d.join("real.md");
        let link = d.join("link.md");
        std::fs::write(&real, b"old").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let doc = Document::load(&link).unwrap();
        doc.save(b"new").unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read(&real).unwrap(), b"new");
    }
}
