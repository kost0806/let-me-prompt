//! 설정 창은 하나만 (SET-1/2 보강): 유닉스 소켓 + 잠금 파일. GTK 없음.
//!
//! - `$XDG_RUNTIME_DIR/lmp/settings.lock`을 `flock(LOCK_EX|LOCK_NB)`으로 잡은 프로세스가 설정 창 주인이다.
//!   잠금은 프로세스가 죽으면 커널이 풀어 주므로, 죽은 프로세스가 남긴 소켓 파일은 다음 주인이 지우고 새로 만든다.
//! - 주인은 `settings.sock`에서 기다리고, 잠금을 못 잡은 프로세스는 거기 연결해 `present [활성화 토큰]` 한 줄을
//!   보낸 뒤 `ok`를 받고 바로 끝난다. 주인은 창을 앞으로 올린다.
//! - GApplication id를 쓰지 않는다 (WIN-8: Wayland `app_id`·X11 `WM_CLASS`가 `lmp`여야 하므로, docs/DEV.md 4번).
//!   편집 창은 이 장치를 쓰지 않으므로 지금처럼 여러 개 뜬다.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// 잠금·소켓을 둘 폴더: `$XDG_RUNTIME_DIR/lmp`, 없으면 `/tmp/lmp-<uid>` (0700, 내 것일 때만).
pub fn runtime_dir(env: crate::paths::EnvFn) -> Option<PathBuf> {
    if let Some(v) = env("XDG_RUNTIME_DIR") {
        let p = PathBuf::from(v);
        if p.is_absolute() {
            return Some(p.join("lmp"));
        }
    }
    // SAFETY: geteuid는 실패하지 않는 조회.
    let uid = unsafe { libc::geteuid() };
    Some(std::env::temp_dir().join(format!("lmp-{uid}")))
}

/// 설정 창 주인. 떨어뜨리면 소켓 파일을 지우고 잠금을 푼다.
pub struct Server {
    listener: UnixListener,
    sock: PathBuf,
    _lock: File,
}

pub enum Claim {
    /// 내가 주인이다: 창을 띄우고 `Server`로 요청을 받는다.
    Owner(Server),
    /// 이미 떠 있는 창에 알렸다: 바로 끝내면 된다.
    Forwarded,
}

const LOCK: &str = "settings.lock";
const SOCK: &str = "settings.sock";
/// 잠금을 가진 프로세스가 아직 소켓을 열기 전일 수 있다: 이만큼 다시 시도한다.
const CONNECT_WAIT: Duration = Duration::from_secs(2);
/// [`Server::accept`] 한 번이 메인 루프를 막을 수 있는 최대 시간.
const ACCEPT_BUDGET: Duration = Duration::from_millis(100);
/// [`Server::accept`] 한 번에 받는 최대 연결 수.
const ACCEPT_MAX: usize = 8;

fn private_dir(dir: &Path) -> io::Result<()> {
    match fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
    {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    check_private(&fs::symlink_metadata(dir)?, dir)
}

/// 폴더가 내 것이고 0700인가 (심볼릭 링크 아님). 아니면 소켓 기능을 쓰지 않는다:
/// 다른 사람이 만들어 둔 폴더나 열린 폴더라면 소켓·잠금 파일을 바꿔치기할 수 있으므로 고치지 않고 거절한다.
fn check_private(m: &fs::Metadata, dir: &Path) -> io::Result<()> {
    // SAFETY: geteuid는 실패하지 않는 조회.
    let me = unsafe { libc::geteuid() };
    if !m.is_dir() || m.uid() != me {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{}: 내 폴더가 아님", dir.display()),
        ));
    }
    if m.mode() & 0o777 != 0o700 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{}: 권한이 0700이 아님 ({:o})",
                dir.display(),
                m.mode() & 0o777
            ),
        ));
    }
    Ok(())
}

/// 주인이 되거나, 이미 있는 주인에게 `present [token]`을 알린다.
pub fn claim(dir: &Path, token: Option<&str>) -> io::Result<Claim> {
    private_dir(dir)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC)
        .open(dir.join(LOCK))?;
    let sock = dir.join(SOCK);
    // SAFETY: 열린 fd에 대한 flock 호출.
    let r = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if r == 0 {
        // 주인. 죽은 프로세스가 남긴 소켓 파일이 있으면 지운다 (잠금이 풀려 있었으니 아무도 안 쓴다).
        match fs::remove_file(&sock) {
            Ok(()) => crate::logging::log("남은 설정 창 소켓을 지움"),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let listener = UnixListener::bind(&sock)?;
        listener.set_nonblocking(true)?;
        return Ok(Claim::Owner(Server {
            listener,
            sock,
            _lock: lock,
        }));
    }
    let err = io::Error::last_os_error();
    if err.raw_os_error() != Some(libc::EWOULDBLOCK) {
        return Err(err);
    }
    drop(lock);
    forward(&sock, token)?;
    Ok(Claim::Forwarded)
}

fn forward(sock: &Path, token: Option<&str>) -> io::Result<()> {
    let start = Instant::now();
    let mut s = loop {
        match UnixStream::connect(sock) {
            Ok(s) => break s,
            Err(e) if start.elapsed() < CONNECT_WAIT => {
                let _ = e;
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(e) => return Err(e),
        }
    };
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    let msg = match token {
        Some(t) if !t.is_empty() && !t.contains(['\n', ' ']) => format!("present {t}\n"),
        _ => "present\n".to_string(),
    };
    s.write_all(msg.as_bytes())?;
    let mut reply = String::new();
    BufReader::new(&s).read_line(&mut reply)?;
    if reply.trim() != "ok" {
        return Err(io::Error::other(format!("응답이 이상함: {reply:?}")));
    }
    Ok(())
}

/// 받은 요청 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Present {
    /// 활성화 토큰 (Wayland `XDG_ACTIVATION_TOKEN`).
    pub token: Option<String>,
}

impl Server {
    /// 메인 루프에 붙일 fd (읽을 것이 생기면 [`Server::accept`]).
    pub fn fd(&self) -> RawFd {
        self.listener.as_raw_fd()
    }

    /// 기다리던 연결을 모두 받아 요청을 읽고 `ok`로 답한다.
    /// 메인 루프에서 부르므로 오래 막히지 않는다: 연결마다 남은 시간 안에서만 읽고(모두 합쳐
    /// [`ACCEPT_BUDGET`]), 한 번에 [`ACCEPT_MAX`]개까지만 받는다. 줄은 256바이트까지만 읽는다.
    pub fn accept(&self) -> Vec<Present> {
        let deadline = Instant::now() + ACCEPT_BUDGET;
        let mut out = Vec::new();
        for _ in 0..ACCEPT_MAX {
            let Ok((s, _)) = self.listener.accept() else {
                break;
            };
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                // 시간을 다 썼다: 답하지 않고 닫는다 (보낸 쪽은 오류를 보고 스스로 창을 띄운다).
                continue;
            }
            let _ = s.set_nonblocking(false);
            let _ = s.set_read_timeout(Some(left));
            let _ = s.set_write_timeout(Some(left));
            let mut line = String::new();
            if BufReader::new((&s).take(256)).read_line(&mut line).is_err() {
                continue;
            }
            let mut words = line.split_whitespace();
            if words.next() != Some("present") {
                continue;
            }
            let token = words.next().map(str::to_string);
            let _ = (&s).write_all(b"ok\n");
            out.push(Present { token });
        }
        out
    }
}

impl Server {
    /// 소켓 파일을 지운다 (끝날 때. 잠금은 프로세스가 끝나면 풀린다).
    pub fn remove_socket(&self) {
        let _ = fs::remove_file(&self.sock);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.sock);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "lmp-single-test-{name}-{}-{}",
            std::process::id(),
            crate::timeutil::now_ms()
        ));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn first_owns_second_forwards() {
        let d = tmp("first").join("lmp");
        let Claim::Owner(server) = claim(&d, None).unwrap() else {
            panic!("주인이어야 함")
        };
        assert_eq!(fs::metadata(&d).unwrap().mode() & 0o777, 0o700);
        // 두 번째는 알리고 끝난다 (주인은 다른 스레드에서 받는다).
        let t = std::thread::spawn({
            let d = d.clone();
            move || matches!(claim(&d, Some("tok-1")).unwrap(), Claim::Forwarded)
        });
        let start = Instant::now();
        let mut got = Vec::new();
        while got.is_empty() && start.elapsed() < Duration::from_secs(3) {
            got = server.accept();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(t.join().unwrap());
        assert_eq!(
            got,
            vec![Present {
                token: Some("tok-1".into())
            }]
        );
        drop(server);
        assert!(!d.join(SOCK).exists());
        // 주인이 없어지면 다음이 주인.
        assert!(matches!(claim(&d, None).unwrap(), Claim::Owner(_)));
        let _ = fs::remove_dir_all(d.parent().unwrap());
    }

    #[test]
    fn stale_socket_is_replaced() {
        // 죽은 프로세스가 남긴 소켓 파일 (잠금은 풀려 있음): 지우고 새로 연다.
        let d = tmp("stale").join("lmp");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&d)
            .unwrap();
        {
            let _dead = UnixListener::bind(d.join(SOCK)).unwrap();
        } // 리스너는 닫혔지만 파일은 남는다.
        assert!(d.join(SOCK).exists());
        assert!(UnixStream::connect(d.join(SOCK)).is_err());
        let Claim::Owner(server) = claim(&d, None).unwrap() else {
            panic!("주인이어야 함")
        };
        let t = std::thread::spawn({
            let d = d.clone();
            move || matches!(claim(&d, None).unwrap(), Claim::Forwarded)
        });
        let start = Instant::now();
        let mut got = Vec::new();
        while got.is_empty() && start.elapsed() < Duration::from_secs(3) {
            got = server.accept();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(t.join().unwrap());
        assert_eq!(got, vec![Present { token: None }]);
        let _ = fs::remove_dir_all(d.parent().unwrap());
    }

    #[test]
    fn refuses_loose_or_foreign_dir() {
        // 0700이 아니면 소켓 기능을 쓰지 않는다 (고치지도 않음).
        let d = tmp("loose").join("lmp");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(&d)
            .unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let e = claim(&d, None).err().expect("거절해야 함");
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
        assert!(!d.join(LOCK).exists());
        assert_eq!(fs::metadata(&d).unwrap().mode() & 0o777, 0o755);
        // 심볼릭 링크도 거절.
        let real = tmp("real");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&real)
            .unwrap();
        let link = tmp("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(claim(&link, None).is_err());
        let _ = fs::remove_dir_all(d.parent().unwrap());
        let _ = fs::remove_dir_all(&real);
        let _ = fs::remove_file(&link);
    }

    #[test]
    fn silent_client_does_not_block_accept() {
        // 연결만 하고 아무것도 보내지 않는 상대가 있어도 accept는 짧게 끝난다.
        let d = tmp("silent").join("lmp");
        let Claim::Owner(server) = claim(&d, None).unwrap() else {
            panic!("주인이어야 함")
        };
        let _silent = UnixStream::connect(d.join(SOCK)).unwrap();
        let t = Instant::now();
        assert!(server.accept().is_empty());
        assert!(
            t.elapsed() < Duration::from_millis(500),
            "{:?}",
            t.elapsed()
        );
        let _ = fs::remove_dir_all(d.parent().unwrap());
    }

    #[test]
    fn runtime_dir_fallback() {
        let env = |k: &str| (k == "XDG_RUNTIME_DIR").then(|| "/run/user/1000".into());
        assert_eq!(runtime_dir(&env), Some(PathBuf::from("/run/user/1000/lmp")));
        let none = |_: &str| None;
        assert!(
            runtime_dir(&none)
                .unwrap()
                .to_string_lossy()
                .contains("lmp-")
        );
    }
}
