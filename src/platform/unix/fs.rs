//! 파일 시스템: 권한 비트, 소유자, 링크, 잠금, 같은 이름이 없을 때만 옮기기, 공간 확보.
//!
//! 권한은 유닉스 모드 숫자(`0o600` 등)로 주고받는다. 호출하는 쪽의 규칙(기록·초안·이미지는 0700/0600,
//! 원래 권한 유지 등)이 모두 이 숫자로 정해져 있기 때문이다. 다른 OS를 지원하면 거기 맞게 옮겨 적는 곳이 여기다.
//!
//! 따로 적지 않은 것은 리눅스와 맥이 같다. 표준 라이브러리는 유닉스에서 파일을 늘 `O_CLOEXEC`로 연다. 그래서 따로 붙이지 않는다.

use std::ffi::{CString, OsStr};
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// [`OpenOptions`] 확장.
pub trait OpenOptionsExt {
    /// 새로 만들 때의 권한 (umask가 빠진다). 유닉스 공통.
    fn create_mode(&mut self, mode: u32) -> &mut Self;
    /// 경로의 마지막이 심볼릭 링크면 열지 않는다 (`O_NOFOLLOW`, 미리 놓아 둔 링크를 따라 쓰지 않게). 유닉스 공통.
    /// [`OpenOptionsExt::no_block`]과 같이 쓰지 않는다 (뒤에 부른 것이 앞의 것을 덮는다).
    fn no_follow(&mut self) -> &mut Self;
    /// FIFO·장치를 열어도 막히지 않고, 터미널을 제어 터미널로 삼지 않는다 (`O_NONBLOCK`·`O_NOCTTY`). 유닉스 공통.
    fn no_block(&mut self) -> &mut Self;
}

impl OpenOptionsExt for OpenOptions {
    fn create_mode(&mut self, mode: u32) -> &mut Self {
        std::os::unix::fs::OpenOptionsExt::mode(self, mode)
    }
    fn no_follow(&mut self) -> &mut Self {
        std::os::unix::fs::OpenOptionsExt::custom_flags(self, libc::O_NOFOLLOW)
    }
    fn no_block(&mut self) -> &mut Self {
        std::os::unix::fs::OpenOptionsExt::custom_flags(self, libc::O_NONBLOCK | libc::O_NOCTTY)
    }
}

/// [`DirBuilder`] 확장.
pub trait DirBuilderExt {
    /// 새로 만들 때의 권한 (umask가 빠진다). 유닉스 공통.
    fn create_mode(&mut self, mode: u32) -> &mut Self;
}

impl DirBuilderExt for DirBuilder {
    fn create_mode(&mut self, mode: u32) -> &mut Self {
        std::os::unix::fs::DirBuilderExt::mode(self, mode)
    }
}

/// 권한 비트를 포함한 모드 (`st_mode`, 종류 비트도 들어 있으므로 쓰는 쪽이 `& 0o777` 등으로 자른다).
pub fn mode(m: &Metadata) -> u32 {
    m.mode()
}

/// 경로의 권한을 바꾼다 (링크를 따라감).
pub fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

/// 연 파일의 권한을 바꾼다.
pub fn set_file_mode(f: &File, mode: u32) -> io::Result<()> {
    f.set_permissions(fs::Permissions::from_mode(mode))
}

/// 주인 uid.
pub fn owner(m: &Metadata) -> u32 {
    m.uid()
}

/// 이 프로세스의 실효 uid.
pub fn my_uid() -> u32 {
    // SAFETY: geteuid는 인자 없고 실패하지 않는 조회.
    unsafe { libc::geteuid() }
}

/// 누군가 실행할 수 있는 일반 파일인가.
pub fn is_executable(m: &Metadata) -> bool {
    m.is_file() && m.mode() & 0o111 != 0
}

/// 링크를 모두 푼 실제 절대 경로.
pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path)
}

/// 하드 링크 수.
pub fn link_count(m: &Metadata) -> u64 {
    m.nlink()
}

/// 같은 파일인가 (장치·inode).
pub fn same_file(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev() && a.ino() == b.ino()
}

/// 심볼릭 링크를 만든다.
pub fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// 바이트 그대로의 경로 (퍼센트 인코딩을 푼 `file://` 주소 등).
pub fn path_from_bytes(b: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(b))
}

/// `off`부터 덮어쓴다 (파일 위치는 그대로).
pub fn write_all_at(f: &File, buf: &[u8], off: u64) -> io::Result<()> {
    f.write_all_at(buf, off)
}

/// 다른 프로세스가 잡지 않았으면 배타 잠금을 잡는다 (`flock`, 기다리지 않음). 잡았으면 `true`, 남이 잡고 있으면 `false`.
/// 잠금은 파일을 닫거나 프로세스가 끝나면 풀린다. 유닉스 공통.
pub fn try_lock(f: &File) -> io::Result<bool> {
    // SAFETY: 열린 fd에 대한 flock 호출.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(true);
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::EWOULDBLOCK) {
        Ok(false)
    } else {
        Err(e)
    }
}

/// [`reserve`] 결과.
#[derive(Debug)]
pub enum Reserve {
    Done,
    /// 파일 시스템·파일 종류가 지원하지 않는다 (확보 없이 진행하면 된다).
    Unsupported(io::Error),
}

/// 크기(= 원본 내용)는 그대로 두고 `len`바이트까지 블록만 잡는다 (D31). 리눅스는 `fallocate(FALLOC_FL_KEEP_SIZE)`,
/// 맥은 `fcntl(F_PREALLOCATE)`. 공간이 없으면(ENOSPC·EDQUOT 등) 오류.
///
/// `posix_fallocate` 대신 `fallocate(2)`를 바로 부른다: glibc의 `posix_fallocate`는 파일 시스템이 지원하지 않으면
/// 블록마다 바이트를 써서 흉내 내는데, 그러면 원본을 건드리게 된다.
pub fn reserve(f: &File, len: u64) -> io::Result<Reserve> {
    if len == 0 {
        return Ok(Reserve::Done);
    }
    let Err(e) = allocate(f, len.min(i64::MAX as u64) as libc::off_t) else {
        return Ok(Reserve::Done);
    };
    // EOPNOTSUPP는 리눅스에서 ENOTSUP과 같은 값이라 가지로 나눠 쓰지 않는다.
    let unsupported = [
        libc::EOPNOTSUPP,
        libc::ENOTSUP,
        libc::ENOSYS,
        libc::EINVAL,
        libc::ESPIPE,
        libc::ENODEV,
    ];
    if e.raw_os_error().is_some_and(|c| unsupported.contains(&c)) {
        Ok(Reserve::Unsupported(e))
    } else {
        Err(e)
    }
}

#[cfg(target_os = "linux")]
fn allocate(f: &File, len: libc::off_t) -> io::Result<()> {
    // SAFETY: 열린 fd에 대한 시스템 호출.
    let r = unsafe { libc::fallocate(f.as_raw_fd(), libc::FALLOC_FL_KEEP_SIZE, 0, len) };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// `F_PREALLOCATE`는 파일 끝 뒤로 더 잡을 바이트를 받으므로 지금 잡힌 블록을 뺀다.
#[cfg(target_os = "macos")]
fn allocate(f: &File, len: libc::off_t) -> io::Result<()> {
    let have = f.metadata()?.blocks().saturating_mul(512) as libc::off_t;
    if len <= have {
        return Ok(());
    }
    let mut s = libc::fstore_t {
        fst_flags: libc::F_ALLOCATEALL,
        fst_posmode: libc::F_PEOFPOSMODE,
        fst_offset: 0,
        fst_length: len - have,
        fst_bytesalloc: 0,
    };
    // SAFETY: 열린 fd와 이 호출 동안 살아 있는 구조체.
    if unsafe { libc::fcntl(f.as_raw_fd(), libc::F_PREALLOCATE, &mut s) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn c_path(p: &Path) -> io::Result<CString> {
    CString::new(p.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "경로에 NUL"))
}

/// 같은 이름이 없을 때만 옮기는 시스템 호출: `renamex_np(RENAME_EXCL)`.
#[cfg(target_os = "macos")]
fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    let (f, t) = (c_path(from)?, c_path(to)?);
    // SAFETY: 유효한 C 문자열 두 개. 호출 동안 살아 있다.
    if unsafe { libc::renamex_np(f.as_ptr(), t.as_ptr(), libc::RENAME_EXCL) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// 같은 이름이 없을 때만 옮기는 시스템 호출: `renameat2(RENAME_NOREPLACE)`. glibc 래퍼 대신 syscall을 써서 libc 종류와
/// 상관없게 한다.
#[cfg(target_os = "linux")]
fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    let (f, t) = (c_path(from)?, c_path(to)?);
    // SAFETY: 유효한 C 문자열 두 개로 시스템 호출. 호출 동안 살아 있다.
    let r = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            f.as_ptr(),
            libc::AT_FDCWD,
            t.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// 파일 시스템이 [`rename_noreplace`]를 모른다는 오류인가.
fn noreplace_unsupported(e: &io::Error) -> bool {
    let codes = [libc::EINVAL, libc::ENOSYS, libc::EOPNOTSUPP, libc::ENOTSUP];
    e.raw_os_error().is_some_and(|c| codes.contains(&c))
}

/// 파일을 같은 이름이 없을 때만 옮긴다 (D32). 대상이 있으면 `AlreadyExists`.
/// 파일 시스템이 그런 옮기기를 모르면 `link` + `unlink` (link는 대상이 있으면 실패하므로 틈이 없다).
pub fn rename_file_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    match rename_noreplace(from, to) {
        Err(e) if noreplace_unsupported(&e) => {
            fs::hard_link(from, to)?;
            let _ = fs::remove_file(from);
            Ok(())
        }
        r => r,
    }
}

/// 폴더를 같은 이름이 없을 때만 옮긴다. 대상이 있으면 `AlreadyExists` (빈 폴더도 덮어쓰지 않음).
/// 파일 시스템이 그런 옮기기를 모르면 있는지 본 뒤 `rename` (그 사이 틈은 남음. 폴더는 link할 수 없다).
pub fn rename_dir_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    match rename_noreplace(from, to) {
        Ok(()) => Ok(()),
        Err(e) => dir_noreplace_fallback(e, from, to),
    }
}

/// [`rename_noreplace`]가 실패했을 때: 파일 시스템이 그 기능을 모르면 있는지 본 뒤 `rename`, 그 밖의 오류는 그대로.
fn dir_noreplace_fallback(e: io::Error, from: &Path, to: &Path) -> io::Result<()> {
    if !noreplace_unsupported(&e) {
        return Err(e);
    }
    if fs::symlink_metadata(to).is_ok() {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
    }
    fs::rename(from, to)
}

/// 폴더 안에서 만들거나 옮긴 이름이 디스크에 남게 한다 (폴더 `fsync`). 실패해도 그만이다.
pub fn sync_dir(dir: &Path) {
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "lmp-platform-fs-{tag}-{}-{}",
            std::process::id(),
            crate::timeutil::now_ms()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn rename_file_noreplace_keeps_existing() {
        let d = tmpdir("file");
        let (a, b) = (d.join("a"), d.join("b"));
        fs::write(&a, b"new").unwrap();
        fs::write(&b, b"old").unwrap();
        let e = rename_file_noreplace(&a, &b).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&b).unwrap(), b"old");
        fs::remove_file(&b).unwrap();
        rename_file_noreplace(&a, &b).unwrap();
        assert_eq!(fs::read(&b).unwrap(), b"new");
        assert!(!a.exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn rename_dir_noreplace_keeps_existing() {
        let d = tmpdir("dir");
        fs::create_dir_all(d.join("a")).unwrap();
        fs::create_dir_all(d.join("b")).unwrap();
        let e = rename_dir_noreplace(&d.join("a"), &d.join("b")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        rename_dir_noreplace(&d.join("a"), &d.join("c")).unwrap();
        assert!(d.join("c").is_dir() && !d.join("a").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn dir_fallback_without_noreplace() {
        let root = tmpdir("rfb");
        fs::create_dir_all(root.join("a")).unwrap();
        let einval = || io::Error::from_raw_os_error(libc::EINVAL);
        // 대상이 없으면 rename.
        dir_noreplace_fallback(einval(), &root.join("a"), &root.join("b")).unwrap();
        assert!(root.join("b").is_dir() && !root.join("a").exists());
        // 대상이 있으면(빈 폴더라도) AlreadyExists, 바꾸지 않는다.
        fs::create_dir_all(root.join("a")).unwrap();
        let e = dir_noreplace_fallback(
            io::Error::from_raw_os_error(libc::ENOSYS),
            &root.join("a"),
            &root.join("b"),
        )
        .unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert!(root.join("a").is_dir());
        // 다른 오류는 그대로.
        let e = dir_noreplace_fallback(
            io::Error::from_raw_os_error(libc::EACCES),
            &root.join("a"),
            &root.join("c"),
        )
        .unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EACCES));
        assert!(!root.join("c").exists());
        fs::remove_dir_all(&root).unwrap();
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
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn modes_owner_and_links() {
        let d = tmpdir("mode");
        let p = d.join("f");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .create_mode(0o600)
            .open(&p)
            .unwrap();
        let m = fs::metadata(&p).unwrap();
        assert_eq!(mode(&m) & 0o777, 0o600);
        assert_eq!(owner(&m), my_uid());
        assert_eq!(link_count(&m), 1);
        set_mode(&p, 0o640).unwrap();
        assert_eq!(mode(&fs::metadata(&p).unwrap()) & 0o777, 0o640);
        set_file_mode(&File::open(&p).unwrap(), 0o644).unwrap();
        assert_eq!(mode(&fs::metadata(&p).unwrap()) & 0o777, 0o644);
        fs::hard_link(&p, d.join("g")).unwrap();
        let m2 = fs::metadata(d.join("g")).unwrap();
        assert_eq!(link_count(&m2), 2);
        assert!(same_file(&fs::metadata(&p).unwrap(), &m2));
        DirBuilder::new()
            .create_mode(0o700)
            .create(d.join("sub"))
            .unwrap();
        assert_eq!(mode(&fs::metadata(d.join("sub")).unwrap()) & 0o777, 0o700);
        symlink(&p, &d.join("link")).unwrap();
        let e = OpenOptions::new()
            .read(true)
            .no_follow()
            .open(d.join("link"))
            .unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::ELOOP));
        assert_eq!(
            path_from_bytes(b"/a/\xff"),
            PathBuf::from(OsStr::from_bytes(b"/a/\xff"))
        );
        fs::remove_dir_all(&d).unwrap();
    }
}
