//! 편집 대상 파일 읽기·쓰기 (INT-3~7).
//!
//! **불변 조건: 텍스트 버퍼 = 원문.** 화면의 `GtkTextBuffer`에는 파일 바이트를
//! UTF-8로 해석한 문자열을 그대로 넣는다 (BOM만 떼어 둔다). 줄바꿈도 바꾸지 않는다
//! (`GtkTextBuffer`는 `\r\n`을 줄 구분 하나로 다루면서 문자열은 그대로 보존한다).
//! 저장할 때는 [`encode`]가 BOM을 되붙이고, 원본이 CRLF 전용이었으면 새로 친 단독
//! `\n`만 `\r\n`으로 바꾼다. 그래서 사용자가 건드리지 않은 바이트는 그대로 남는다 (INT-5, INT-6).

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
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
    pub fn save(&self, bytes: &[u8]) -> Result<bool, SaveError> {
        if self.existed && bytes == self.original.as_slice() && self.path.exists() {
            return Ok(false);
        }
        self.write(bytes)?;
        Ok(true)
    }

    /// 내용이 같아도 쓴다 (D31: 앞선 저장이 원본을 손상시킨 채 끝났을 때).
    pub fn write(&self, bytes: &[u8]) -> Result<(), SaveError> {
        write_in_place(&self.path, bytes, self.rollback())
    }

    /// 덮다가 실패했을 때 되돌릴 바이트 (D31): 시작할 때 읽은 원본. 새 파일(INT-7)이면 없음.
    fn rollback(&self) -> Option<&[u8]> {
        self.existed.then_some(self.original.as_slice())
    }

    /// 원본 바이트를 다시 쓴다 (D31: 되돌리기에 실패한 뒤 버리고 닫을 때 한 번 더 시도).
    /// 시작할 때 없던 파일이면 지운다.
    pub fn restore_original(&self) -> Result<(), SaveError> {
        if !self.existed {
            return match std::fs::remove_file(&self.path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(SaveError {
                    error: e,
                    state: FileState::Damaged,
                }),
            };
        }
        write_in_place(&self.path, &self.original, self.rollback())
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

/// 저장에 실패한 뒤 파일 상태 (D31).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileState {
    /// 원본을 건드리기 전에 실패했다 (열기·공간 확보 실패).
    Untouched,
    /// 덮다가 실패했지만 원본 바이트로 되돌렸다 (새로 만든 파일이면 지웠다).
    RolledBack,
    /// 덮다가 실패했고 되돌리기에도 실패했다: 파일이 일부만 덮인 채일 수 있다.
    Damaged,
}

/// 저장 실패.
#[derive(Debug)]
pub struct SaveError {
    pub error: io::Error,
    pub state: FileState,
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        SaveError {
            error,
            state: FileState::Untouched,
        }
    }
}

/// 제자리 덮어쓰기에 쓰는 파일 조작. 실패 경로를 단위 테스트하려고 trait으로 둔다.
trait Overwrite {
    /// 앞에서부터 `len` 바이트만큼 디스크 공간을 확보한다 (크기는 바꾸지 않음).
    fn reserve(&self, len: u64) -> io::Result<()>;
    fn write_at(&self, buf: &[u8], off: u64) -> io::Result<()>;
    fn set_len(&self, len: u64) -> io::Result<()>;
    fn sync(&self) -> io::Result<()>;
}

impl Overwrite for File {
    fn reserve(&self, len: u64) -> io::Result<()> {
        if len == 0 {
            return Ok(());
        }
        // posix_fallocate 대신 fallocate(2)를 바로 부른다: glibc의 posix_fallocate는 파일 시스템이
        // 지원하지 않으면 블록마다 바이트를 써서 흉내 내는데, 그러면 원본을 건드리게 된다.
        // KEEP_SIZE: 크기(=원본 내용)는 그대로 두고 블록만 잡는다.
        // SAFETY: 열린 fd에 대한 시스템 호출.
        let r = unsafe {
            libc::fallocate(
                self.as_raw_fd(),
                libc::FALLOC_FL_KEEP_SIZE,
                0,
                len.min(i64::MAX as u64) as libc::off_t,
            )
        };
        if r == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            // 지원하지 않는 파일 시스템·파일 종류: 확보 없이 진행한다 (되돌리기 경로는 그대로).
            Some(libc::EOPNOTSUPP | libc::ENOSYS | libc::EINVAL | libc::ESPIPE | libc::ENODEV) => {
                crate::logging::log(&format!("공간 확보를 지원하지 않음, 그냥 씀: {e}"));
                Ok(())
            }
            _ => Err(e),
        }
    }
    fn write_at(&self, buf: &[u8], off: u64) -> io::Result<()> {
        self.write_all_at(buf, off)
    }
    fn set_len(&self, len: u64) -> io::Result<()> {
        File::set_len(self, len)
    }
    fn sync(&self) -> io::Result<()> {
        self.sync_all()
    }
}

/// 공간 확보 → 덮기 → 길이 맞추기 → fsync. 덮는 도중 실패하면 `rollback`으로 되돌린다 (D31).
/// `rollback`이 `None`이면(새로 만든 파일) 되돌리지 않고 [`FileState::Damaged`]를 준다 (부르는 쪽이 지움).
fn overwrite(f: &impl Overwrite, bytes: &[u8], rollback: Option<&[u8]>) -> Result<(), SaveError> {
    // 확보에 실패하면 원본을 건드리지 않고 실패한다.
    f.reserve(bytes.len() as u64)?;
    let r = f
        .write_at(bytes, 0)
        .and_then(|()| f.set_len(bytes.len() as u64))
        .and_then(|()| f.sync());
    let Err(error) = r else { return Ok(()) };
    crate::logging::log(&format!("덮는 도중 실패: {error}"));
    let state = match rollback {
        Some(orig) => {
            let back = f
                .write_at(orig, 0)
                .and_then(|()| f.set_len(orig.len() as u64))
                .and_then(|()| f.sync());
            crate::logging::log(&format!("원본으로 되돌리기: {back:?}"));
            if back.is_ok() {
                FileState::RolledBack
            } else {
                FileState::Damaged
            }
        }
        None => FileState::Damaged,
    };
    Err(SaveError { error, state })
}

/// 같은 경로에 제자리 덮어쓰기 (INT-4). 새 파일을 만들어 바꿔치기하지 않으므로
/// inode·권한·소유자·하드 링크·심볼릭 링크가 그대로다.
/// 먼저 열어 보고(권한 오류는 여기서 원본을 건드리기 전에 난다), 새 길이만큼 공간을 확보한 뒤(D31)
/// 앞에서부터 쓰고 길이를 맞춘다. 덮다가 실패하면 `rollback` 바이트로 되돌린다.
///
/// 파일이 없으면(INT-7 새 파일, 또는 편집 중 지워짐) 심볼릭 링크를 따라가지 않고 새로 만든다 (D32).
/// 편집 중 지워진 파일(`rollback`이 있음)은 0600으로 만든다. 만들다가 실패하면 만든 파일을 지운다.
pub fn write_in_place(path: &Path, bytes: &[u8], rollback: Option<&[u8]>) -> Result<(), SaveError> {
    let open_existing = || {
        OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_CLOEXEC)
            .open(path)
    };
    let (f, created) = match open_existing() {
        Ok(f) => (f, false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let mode = if rollback.is_some() { 0o600 } else { 0o666 };
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(mode)
                .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
                .open(path)
            {
                Ok(f) => (f, true),
                // 끊긴 심볼릭 링크: 따라가 만들지 않는다 (D32). "폴더를 찾을 수 없음"이 아니라 그대로 알린다.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && is_dangling_symlink(path) => {
                    return Err(io::Error::new(io::ErrorKind::NotFound, DanglingSymlink).into());
                }
                // 그사이 누가 만들었다: 그 파일을 연다.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (open_existing()?, false),
                Err(e) => return Err(e.into()),
            }
        }
        Err(e) => return Err(e.into()),
    };
    if created {
        crate::logging::log("파일이 없어 새로 만듦");
    }
    match overwrite_file(&f, bytes, if created { None } else { rollback }) {
        Ok(()) => Ok(()),
        Err(mut e) if created => {
            // 새로 만든 파일은 지우는 것이 되돌리기다.
            e.state = match std::fs::remove_file(path) {
                Ok(()) => FileState::RolledBack,
                Err(_) => FileState::Damaged,
            };
            Err(e)
        }
        Err(e) => Err(e),
    }
}

/// 실제 파일에 [`overwrite`]. 시험 중에는 [`FAIL_WRITES`]로 쓰기 실패를 흉내 낼 수 있다.
fn overwrite_file(f: &File, bytes: &[u8], rollback: Option<&[u8]>) -> Result<(), SaveError> {
    #[cfg(test)]
    if FAIL_WRITES.with(|c| c.get()) {
        return overwrite(&FailingWrites(f), bytes, rollback);
    }
    overwrite(f, bytes, rollback)
}

#[cfg(test)]
thread_local! {
    /// 시험용: 참이면 이 스레드의 제자리 덮어쓰기가 쓰는 도중 실패한다 (되돌리기도 실패 → [`FileState::Damaged`]).
    pub(crate) static FAIL_WRITES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 시험용: 앞 절반만 쓰고 "디스크 공간 부족"으로 실패하는 실제 파일.
#[cfg(test)]
struct FailingWrites<'a>(&'a File);

#[cfg(test)]
impl Overwrite for FailingWrites<'_> {
    fn reserve(&self, len: u64) -> io::Result<()> {
        self.0.reserve(len)
    }
    fn write_at(&self, buf: &[u8], off: u64) -> io::Result<()> {
        self.0.write_all_at(&buf[..buf.len() / 2], off)?;
        Err(io::Error::from(io::ErrorKind::StorageFull))
    }
    fn set_len(&self, len: u64) -> io::Result<()> {
        File::set_len(self.0, len)
    }
    fn sync(&self) -> io::Result<()> {
        self.0.sync_all()
    }
}

/// 저장할 경로가 끊긴 심볼릭 링크다 (L8: 따라가 만들지 않으므로 저장 실패).
#[derive(Debug)]
struct DanglingSymlink;

impl std::fmt::Display for DanglingSymlink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("끊긴 심볼릭 링크라 저장하지 않음: 링크가 가리키는 파일이 없음")
    }
}

impl std::error::Error for DanglingSymlink {}

fn is_dangling_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
        && std::fs::metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

/// 저장 실패 이유 (안내 줄 표시용).
pub fn save_error_reason(e: &io::Error) -> String {
    if e.get_ref().is_some_and(|i| i.is::<DanglingSymlink>()) {
        return DanglingSymlink.to_string();
    }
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
        // 새 파일은 보통 프로그램처럼 0666에서 umask를 뺀 권한 (std가 만든 파일과 같음).
        // 편집 중 지워진 파일만 0600 (recreated_file_is_private_and_not_through_symlink).
        let reference = d.join("ref");
        std::fs::File::create(&reference).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&p), mode(&reference));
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

    /// 실패를 고를 수 있는 가짜 파일 (D31 실패 경로).
    struct Fake {
        data: std::cell::RefCell<Vec<u8>>,
        /// 이 동작 이름에서 실패: "reserve", "write", "set_len", "sync". 되돌리기 중에도 실패하려면 `fail_again`.
        fail: &'static str,
        fail_again: bool,
        failed: std::cell::Cell<u32>,
    }

    impl Fake {
        fn new(orig: &[u8], fail: &'static str, fail_again: bool) -> Self {
            Fake {
                data: std::cell::RefCell::new(orig.to_vec()),
                fail,
                fail_again,
                failed: std::cell::Cell::new(0),
            }
        }
        fn check(&self, what: &str) -> io::Result<()> {
            if what == self.fail && (self.failed.get() == 0 || self.fail_again) {
                self.failed.set(self.failed.get() + 1);
                return Err(io::Error::from(io::ErrorKind::StorageFull));
            }
            Ok(())
        }
    }

    impl Overwrite for Fake {
        fn reserve(&self, _len: u64) -> io::Result<()> {
            self.check("reserve")
        }
        fn write_at(&self, buf: &[u8], off: u64) -> io::Result<()> {
            let mut d = self.data.borrow_mut();
            let off = off as usize;
            if d.len() < off + buf.len() {
                d.resize(off + buf.len(), 0);
            }
            // 도중 실패: 절반만 쓰고 실패한다.
            if self.fail == "write" && (self.failed.get() == 0 || self.fail_again) {
                let half = buf.len() / 2;
                d[off..off + half].copy_from_slice(&buf[..half]);
                drop(d);
                return self.check("write");
            }
            d[off..off + buf.len()].copy_from_slice(buf);
            Ok(())
        }
        fn set_len(&self, len: u64) -> io::Result<()> {
            self.check("set_len")?;
            self.data.borrow_mut().resize(len as usize, 0);
            Ok(())
        }
        fn sync(&self) -> io::Result<()> {
            self.check("sync")
        }
    }

    #[test]
    fn reserve_failure_leaves_original() {
        let f = Fake::new(b"original", "reserve", false);
        let e = overwrite(&f, b"new longer content", Some(b"original")).unwrap_err();
        assert_eq!(e.state, FileState::Untouched);
        assert_eq!(*f.data.borrow(), b"original");
    }

    #[test]
    fn failure_mid_write_rolls_back() {
        for step in ["write", "set_len", "sync"] {
            let f = Fake::new(b"original bytes here", step, false);
            let e = overwrite(&f, b"NEW", Some(b"original bytes here")).unwrap_err();
            assert_eq!(e.state, FileState::RolledBack, "{step}");
            assert_eq!(*f.data.borrow(), b"original bytes here", "{step}");
        }
    }

    #[test]
    fn failed_rollback_is_damaged() {
        let f = Fake::new(b"original bytes here", "write", true);
        let e = overwrite(
            &f,
            b"NEW CONTENT THAT IS LONG",
            Some(b"original bytes here"),
        )
        .unwrap_err();
        assert_eq!(e.state, FileState::Damaged);
        assert_ne!(*f.data.borrow(), b"original bytes here");
    }

    #[test]
    fn recreated_file_is_private_and_not_through_symlink() {
        // D32: 편집 중 지워진 원본을 다시 만들 때 0600, 심볼릭 링크는 따라가지 않는다.
        let d = tmpdir("recreate");
        let p = d.join("p.md");
        std::fs::write(&p, b"x").unwrap();
        let doc = Document::load(&p).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert!(doc.save(b"y").unwrap());
        assert_eq!(std::fs::metadata(&p).unwrap().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read(&p).unwrap(), b"y");
        // 지운 자리에 (누군가) 다른 곳을 가리키는 끊긴 링크를 두면 따라가 만들지 않는다.
        std::fs::remove_file(&p).unwrap();
        let elsewhere = d.join("elsewhere");
        std::os::unix::fs::symlink(&elsewhere, &p).unwrap();
        let e = doc.save(b"z").unwrap_err();
        assert!(!elsewhere.exists());
        // L8: 안내는 "폴더를 찾을 수 없음"이 아니라 끊긴 링크라고.
        assert_eq!(e.state, FileState::Untouched);
        let reason = save_error_reason(&e.error);
        assert!(reason.contains("끊긴 심볼릭 링크"), "{reason}");
        // 처음부터 끊긴 링크인 새 파일(INT-7)도 같다.
        let link = d.join("new-link.md");
        std::os::unix::fs::symlink(d.join("missing"), &link).unwrap();
        let doc = Document::load(&link).unwrap();
        assert!(!doc.existed);
        let e = doc.save(b"q").unwrap_err();
        assert!(save_error_reason(&e.error).contains("끊긴 심볼릭 링크"));
        assert!(!d.join("missing").exists());
        // 폴더가 없을 때는 그대로 "폴더를 찾을 수 없음".
        let doc = Document::load(&d.join("gone").join("x.md")).unwrap();
        let e = doc.save(b"q").unwrap_err();
        assert_eq!(save_error_reason(&e.error), "폴더를 찾을 수 없음");
    }

    #[test]
    fn restore_original_rewrites_bytes() {
        let d = tmpdir("restore");
        let p = d.join("p.md");
        std::fs::write(&p, b"orig\n").unwrap();
        let doc = Document::load(&p).unwrap();
        std::fs::write(&p, b"half-writ").unwrap();
        doc.restore_original().unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"orig\n");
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
