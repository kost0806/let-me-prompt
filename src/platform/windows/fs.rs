//! 파일 시스템 (윈도우).
//!
//! 윈도우에는 유닉스 모드가 없다. 기록·초안·이미지는 사용자 프로필(`AppData`) 아래에 있고, 그 폴더의 접근 목록은 이미 그
//! 사용자(와 관리자)만 읽게 한다. 그래서 권한을 바꾸는 함수는 아무 일도 하지 않고, 읽는 함수는 그 규칙에 맞는
//! 모드(폴더 0700, 파일 0600)를 돌려준다. 주인 uid도 늘 "나"다.

use std::fs::{self, DirBuilder, File, Metadata, OpenOptions};
use std::io;
use std::os::windows::fs::{FileExt, MetadataExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{ERROR_DISK_FULL, ERROR_DISK_QUOTA_EXCEEDED};
use windows_sys::Win32::Storage::FileSystem as w;

use super::wide;

/// [`OpenOptions`] 확장.
pub trait OpenOptionsExt {
    /// 새로 만들 때의 권한. 윈도우에서는 아무 일도 없다 (폴더의 접근 목록을 물려받는다).
    fn create_mode(&mut self, mode: u32) -> &mut Self;
    /// 경로의 마지막이 링크(재분석 지점)면 따라가지 않고 그 링크 자체를 연다.
    fn no_follow(&mut self) -> &mut Self;
    /// 유닉스의 FIFO·터미널 이야기라 윈도우에서는 아무 일도 없다.
    fn no_block(&mut self) -> &mut Self;
}

impl OpenOptionsExt for OpenOptions {
    fn create_mode(&mut self, _mode: u32) -> &mut Self {
        self
    }
    fn no_follow(&mut self) -> &mut Self {
        std::os::windows::fs::OpenOptionsExt::custom_flags(self, w::FILE_FLAG_OPEN_REPARSE_POINT)
    }
    fn no_block(&mut self) -> &mut Self {
        self
    }
}

/// [`DirBuilder`] 확장.
pub trait DirBuilderExt {
    fn create_mode(&mut self, mode: u32) -> &mut Self;
}

impl DirBuilderExt for DirBuilder {
    fn create_mode(&mut self, _mode: u32) -> &mut Self {
        self
    }
}

/// 유닉스 모드로 옮겨 적은 권한: 폴더 0700, 파일 0600 (읽기 전용이면 쓰기 비트를 뺀다).
pub fn mode(m: &Metadata) -> u32 {
    if m.is_dir() {
        0o700
    } else if m.permissions().readonly() {
        0o400
    } else {
        0o600
    }
}

pub fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Ok(())
}

pub fn set_file_mode(_f: &File, _mode: u32) -> io::Result<()> {
    Ok(())
}

pub fn owner(_m: &Metadata) -> u32 {
    my_uid()
}

pub fn my_uid() -> u32 {
    0
}

/// 실행할 수 있는 파일인가. 윈도우는 이름(`.exe`)이 정하므로 일반 파일이면 그렇다고 본다.
pub fn is_executable(m: &Metadata) -> bool {
    m.is_file()
}

/// 링크를 모두 푼 실제 절대 경로. 표준 라이브러리는 `\\\\?\\C:\\…`로 돌려주는데 그 모양을 모르는 프로그램이 많아
/// (사용자에게 보이는 경로이기도 하다) 보통 모양 `C:\\…`로 고친다. 260자가 넘으면 그대로 둔다.
pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path).map(plain_path)
}

fn plain_path(p: PathBuf) -> PathBuf {
    let Some(rest) = p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) else {
        return p;
    };
    let plain = match rest.strip_prefix(r"UNC\") {
        Some(share) => format!(r"\\{share}"),
        None if rest.as_bytes().get(1) == Some(&b':') => rest.to_owned(),
        None => return p,
    };
    if plain.encode_utf16().count() < 260 {
        PathBuf::from(plain)
    } else {
        p
    }
}

/// 하드 링크 수. 표준 라이브러리로는 알 수 없어 1로 본다.
pub fn link_count(_m: &Metadata) -> u64 {
    1
}

/// 같은 파일인가. 파일 번호는 표준 라이브러리로 알 수 없어 크기와 만든·바꾼 시각으로 본다.
pub fn same_file(a: &Metadata, b: &Metadata) -> bool {
    a.file_size() == b.file_size()
        && a.creation_time() == b.creation_time()
        && a.last_write_time() == b.last_write_time()
}

/// 심볼릭 링크를 만든다 (개발자 모드나 관리자 권한이 없으면 실패한다).
pub fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

/// `file://` 주소에서 푼 경로 (`/C:/사용자/그림.png` → `C:/사용자/그림.png`).
pub fn path_from_bytes(b: &[u8]) -> PathBuf {
    let s = String::from_utf8_lossy(b);
    let drive = s
        .strip_prefix('/')
        .filter(|r| r.as_bytes().get(1) == Some(&b':') && r.as_bytes()[0].is_ascii_alphabetic());
    PathBuf::from(drive.unwrap_or(&s))
}

/// `off`부터 덮어쓴다. 유닉스와 달리 파일 위치가 쓴 끝으로 옮겨 간다.
pub fn write_all_at(f: &File, mut buf: &[u8], mut off: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match f.seek_write(buf, off) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                buf = &buf[n..];
                off += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// 다른 프로세스가 잡지 않았으면 배타 잠금을 잡는다 (`LockFileEx`, 기다리지 않음). 잡았으면 `true`, 남이 잡고 있으면 `false`.
/// 잠금은 파일을 닫거나 프로세스가 끝나면 풀린다.
pub fn try_lock(f: &File) -> io::Result<bool> {
    match f.try_lock() {
        Ok(()) => Ok(true),
        Err(fs::TryLockError::WouldBlock) => Ok(false),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

/// [`reserve`] 결과.
#[derive(Debug)]
pub enum Reserve {
    Done,
    /// 파일 시스템·파일 종류가 지원하지 않는다 (확보 없이 진행하면 된다).
    Unsupported(io::Error),
}

/// 크기(= 원본 내용)는 그대로 두고 `len`바이트까지 자리만 잡는다 (D31, `FileAllocationInfo`). 공간이 없으면 오류.
/// 할당 크기를 지금 파일보다 작게 주면 내용이 잘리므로 지금 크기보다 작으면 하지 않는다.
pub fn reserve(f: &File, len: u64) -> io::Result<Reserve> {
    if len <= f.metadata()?.len() {
        return Ok(Reserve::Done);
    }
    let info = w::FILE_ALLOCATION_INFO {
        AllocationSize: len.min(i64::MAX as u64) as i64,
    };
    // SAFETY: 열린 핸들과 이 호출 동안 살아 있는 구조체.
    let ok = unsafe {
        w::SetFileInformationByHandle(
            f.as_raw_handle(),
            w::FileAllocationInfo,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        )
    };
    if ok != 0 {
        return Ok(Reserve::Done);
    }
    let e = io::Error::last_os_error();
    let full = [ERROR_DISK_FULL, ERROR_DISK_QUOTA_EXCEEDED];
    if e.raw_os_error().is_some_and(|c| full.contains(&(c as u32))) {
        Err(e)
    } else {
        Ok(Reserve::Unsupported(e))
    }
}

/// 같은 이름이 없을 때만 옮긴다 (`MoveFileExW`에 덮어쓰기를 주지 않음). 대상이 있으면 `AlreadyExists`.
fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    let (f, t) = (wide(from), wide(to));
    // SAFETY: NUL로 끝나는 UTF-16 두 개. 호출 동안 살아 있다.
    if unsafe { w::MoveFileExW(f.as_ptr(), t.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// 파일을 같은 이름이 없을 때만 옮긴다 (D32).
pub fn rename_file_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    rename_noreplace(from, to)
}

/// 폴더를 같은 이름이 없을 때만 옮긴다.
pub fn rename_dir_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    rename_noreplace(from, to)
}

/// 윈도우에서는 폴더를 디스크에 맞추는 호출이 없다 (NTFS 일지가 이름 바꾸기를 지킨다).
pub fn sync_dir(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lmp-win-fs-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn rename_noreplace_keeps_existing() {
        let d = tmpdir("rename");
        fs::write(d.join("a"), b"new").unwrap();
        fs::write(d.join("b"), b"old").unwrap();
        let e = rename_file_noreplace(&d.join("a"), &d.join("b")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(d.join("b")).unwrap(), b"old");
        rename_file_noreplace(&d.join("a"), &d.join("c")).unwrap();
        assert_eq!(fs::read(d.join("c")).unwrap(), b"new");
        fs::create_dir(d.join("x")).unwrap();
        fs::create_dir(d.join("y")).unwrap();
        let e = rename_dir_noreplace(&d.join("x"), &d.join("y")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        rename_dir_noreplace(&d.join("x"), &d.join("z")).unwrap();
        assert!(d.join("z").is_dir() && !d.join("x").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn reserve_keeps_size_and_content() {
        let d = tmpdir("reserve");
        let p = d.join("f");
        fs::write(&p, b"content").unwrap();
        let f = OpenOptions::new().read(true).write(true).open(&p).unwrap();
        for len in [0, 3, 1 << 20] {
            reserve(&f, len).unwrap();
            assert_eq!(fs::read(&p).unwrap(), b"content", "{len}");
        }
        write_all_at(&f, b"C", 0).unwrap();
        drop(f);
        assert_eq!(fs::read(&p).unwrap(), b"Content");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn lock_is_exclusive_until_closed() {
        let d = tmpdir("lock");
        let open = || {
            OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(d.join("l"))
                .unwrap()
        };
        let a = open();
        assert!(try_lock(&a).unwrap());
        let b = open();
        assert!(!try_lock(&b).unwrap());
        drop(a);
        assert!(try_lock(&b).unwrap());
        drop(b);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn plain_paths() {
        let f = |s: &str| plain_path(PathBuf::from(s)).to_str().unwrap().to_owned();
        assert_eq!(f(r"\\?\C:\a\b"), r"C:\a\b");
        assert_eq!(f(r"\\?\UNC\srv\share\x"), r"\\srv\share\x");
        assert_eq!(f(r"\\?\Volume{1}\x"), r"\\?\Volume{1}\x");
        assert_eq!(f(r"C:\a"), r"C:\a");
    }

    #[test]
    fn uri_paths() {
        assert_eq!(
            path_from_bytes("/C:/사용자/a b.png".as_bytes()),
            PathBuf::from("C:/사용자/a b.png")
        );
        assert_eq!(path_from_bytes(b"/share/x"), PathBuf::from("/share/x"));
    }
}
