//! 프로세스: pid 확인, 시작 시각·부팅 id, exec, 떼어 낸 자식, 부모와 함께 끝나는 자식, 자식 출력 기다리기.

use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{ChildStderr, ChildStdout, Command};
use std::time::Duration;

/// 그 pid의 프로세스가 있는가 (`kill(pid, 0)`, 다른 사용자 것이라 신호를 보낼 권한이 없어도 있음으로 본다). 유닉스 공통.
///
/// 0은 알 수 없으므로 있다고 본다 (지우거나 가져가지 않는 쪽). `pid_t`(i32)를 넘으면 없다고 본다.
pub fn pid_exists(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if pid == 0 {
        return true;
    }
    // SAFETY: 신호 0은 보내지 않고 있는지만 본다.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

/// 프로세스 표에서 읽은 시작 정보 ([`start_info`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartInfo {
    /// 이미 끝났다 (좀비 `Z`·`X`: 부모가 아직 거두지 않음).
    pub exited: bool,
    /// 시작 시각. 리눅스는 부팅 뒤 클록 틱, 맥은 유닉스 시각(마이크로초). pid가 재사용됐는지 가리는 데 쓴다.
    pub start_ticks: u64,
}

/// 그 pid의 상태와 시작 시각 (`proc_pidinfo`, 좀비도 본다). 프로세스가 없거나 볼 수 없으면 없음.
#[cfg(target_os = "macos")]
pub fn start_info(pid: u32) -> Option<StartInfo> {
    const WITH_ZOMBIES: u64 = 1;
    let pid = libc::c_int::try_from(pid).ok()?;
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: 평범한 C 구조체. 커널이 size바이트까지만 쓰고, 다 채웠을 때만 읽는다.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            WITH_ZOMBIES,
            (&raw mut info).cast(),
            size,
        )
    };
    (n == size).then(|| StartInfo {
        exited: info.pbi_status == libc::SZOMB,
        start_ticks: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
    })
}

/// 그 pid의 상태와 시작 시각 (`/proc/<pid>/stat`). 프로세스가 없거나 못 읽으면 없음.
#[cfg(target_os = "linux")]
pub fn start_info(pid: u32) -> Option<StartInfo> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_stat(&stat).map(|(state, start_ticks)| StartInfo {
        exited: matches!(state, 'Z' | 'X'),
        start_ticks,
    })
}

/// [`start_info`]로 프로세스를 확인할 수 있는 환경인가 (리눅스는 `/proc`이 있음). 아니면 pid만으로 본다 ([`pid_exists`]).
pub fn has_start_info() -> bool {
    start_info(std::process::id()).is_some()
}

/// `/proc/<pid>/stat` 한 줄에서 상태와 시작 시각. 실행 파일 이름(괄호 안)에 공백·괄호가 있어도 되게 마지막 `)` 뒤를 본다.
#[cfg(target_os = "linux")]
fn parse_stat(stat: &str) -> Option<(char, u64)> {
    let after = stat.get(stat.rfind(')')? + 2..)?;
    let mut f = after.split_whitespace();
    let state = f.next()?.chars().next()?;
    // 상태(3번째 값) 다음부터 세어 22번째 값 = 상태 뒤 19번째.
    let start = f.nth(18)?.parse().ok()?;
    Some((state, start))
}

/// 이번 부팅의 id (`kern.bootsessionuuid`). 다시 부팅했는지 가리는 데 쓴다.
#[cfg(target_os = "macos")]
pub fn boot_id() -> Option<String> {
    let mut buf = [0u8; 64];
    let mut len = buf.len();
    // SAFETY: NUL로 끝나는 이름, buf에 len바이트까지만 쓴다.
    let r = unsafe {
        libc::sysctlbyname(
            c"kern.bootsessionuuid".as_ptr(),
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 {
        return None;
    }
    let s = std::ffi::CStr::from_bytes_until_nul(&buf).ok()?;
    s.to_str().ok().filter(|s| !s.is_empty()).map(str::to_owned)
}

/// 이번 부팅의 id (`/proc/sys/kernel/random/boot_id`). 다시 부팅했는지 가리는 데 쓴다.
#[cfg(target_os = "linux")]
pub fn boot_id() -> Option<String> {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// 이 프로세스가 시작된 뒤 지난 시간 (ms). 로그용.
#[cfg(target_os = "macos")]
pub fn since_start_ms() -> Option<u64> {
    let start = start_info(std::process::id())?.start_ticks / 1000;
    Some(crate::timeutil::now_ms().saturating_sub(start as _) as u64)
}

/// 이 프로세스가 exec된 뒤 지난 시간 (ms, 클록 틱 단위라 보통 10ms 단위. `/proc`). 로그용.
#[cfg(target_os = "linux")]
pub fn since_start_ms() -> Option<u64> {
    let start_ticks = start_info(std::process::id())?.start_ticks;
    let uptime: f64 = std::fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    // SAFETY: sysconf는 부작용 없는 조회.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if hz <= 0 {
        return None;
    }
    let start = start_ticks as f64 / hz as f64;
    Some(((uptime - start) * 1000.0).max(0.0) as u64)
}

/// 부모 프로세스의 pid.
pub fn parent_id() -> u32 {
    std::os::unix::process::parent_id()
}

/// 이 프로세스를 `cmd`로 바꿔 실행한다 (exec). 성공하면 돌아오지 않고, 돌아오면 그 오류. 유닉스 공통.
/// 같은 pid로 실행되므로 기다리던 쪽이 받는 종료 코드가 곧 `cmd`의 종료 코드다.
pub fn exec(cmd: &mut Command) -> io::Error {
    cmd.exec()
}

/// `cmd`를 **완전히 떨어진** 프로세스로 띄운다: 이중 fork + `setsid`. 유닉스 공통.
/// 띄운 프로세스는 이 프로세스의 자식이 아니고(좀비·기다림 없음), 터미널 세션·프로세스 그룹도 따로라서
/// 터미널의 SIGHUP/SIGINT나 이 프로세스의 종료에 묶이지 않는다. 중간 프로세스는 바로 끝나고 여기서 거둔다.
pub fn spawn_detached(cmd: &mut Command) -> io::Result<()> {
    // SAFETY: pre_exec 안에서는 fork 뒤 자식에서 async-signal-safe 함수(fork, _exit, setsid)만 부른다.
    unsafe {
        cmd.pre_exec(|| {
            match libc::fork() {
                -1 => return Err(io::Error::last_os_error()),
                0 => {}
                _ => libc::_exit(0),
            }
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    // 중간 프로세스는 바로 끝난다. 거둬서 좀비를 남기지 않는다.
    let _ = child.wait();
    Ok(())
}

/// 맥에는 부모가 끝날 때 신호를 받는 기능이 없다: 그대로 둔다. 자식(curl·gh)은 스스로 시간 제한이 있다.
#[cfg(target_os = "macos")]
pub fn die_with_parent(_cmd: &mut Command) {}

/// 자식 프로세스가 lmp와 함께 끝나게 한다 (D42 ③): `PR_SET_PDEATHSIG`(SIGKILL). 그것을 설정하는 사이에 부모가
/// 이미 끝났으면(경합) 실행하지 않는다. 신호는 자식을 만든 **스레드**가 끝날 때 가므로, 자식이 끝날 때까지
/// 기다리는 스레드에서 실행한다.
#[cfg(target_os = "linux")]
pub fn die_with_parent(cmd: &mut Command) {
    let parent = std::process::id() as libc::pid_t;
    // SAFETY: fork 뒤 exec 전에 비동기 신호 안전한 시스템 호출(prctl, getppid)만 부르고 할당하지 않는다.
    unsafe {
        cmd.pre_exec(move || {
            if libc::prctl(
                libc::PR_SET_PDEATHSIG,
                libc::SIGKILL as libc::c_ulong,
                0,
                0,
                0,
            ) != 0
            {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() != parent {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
}

/// 자식의 표준 출력·오류 파이프 가운데 읽을 것(또는 끝·오류)이 생긴 쪽을 `timeout`까지 기다린다 (`poll`, 유닉스 공통).
/// `(출력, 오류)`. 시간 안에 아무 일도 없으면 둘 다 거짓. 신호로 깨면 `Interrupted` 오류.
pub fn poll_output(
    out: Option<&ChildStdout>,
    err: Option<&ChildStderr>,
    timeout: Duration,
) -> io::Result<(bool, bool)> {
    let fds = [out.map(|p| p.as_raw_fd()), err.map(|p| p.as_raw_fd())];
    let mut pfd: Vec<libc::pollfd> = fds
        .iter()
        .flatten()
        .map(|&fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    let ms = timeout.as_millis().min(libc::c_int::MAX as u128) as libc::c_int;
    // SAFETY: pfd는 이 호출 동안 살아 있는 배열이고 길이를 함께 넘긴다.
    let r = unsafe { libc::poll(pfd.as_mut_ptr(), pfd.len() as libc::nfds_t, ms) };
    if r < 0 {
        return Err(io::Error::last_os_error());
    }
    let ready =
        |fd: Option<i32>| fd.is_some_and(|fd| pfd.iter().any(|p| p.fd == fd && p.revents != 0));
    Ok((ready(fds[0]), ready(fds[1])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn own_start_info() {
        let me = start_info(std::process::id()).unwrap();
        assert!(!me.exited);
        assert_eq!(start_info(std::process::id()), Some(me));
        assert!(has_start_info());
        assert!(boot_id().is_some());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn stat_parsing() {
        let line =
            "1234 (my (odd) prog) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 99887 20 21";
        assert_eq!(parse_stat(line), Some(('S', 99887)));
        assert_eq!(parse_stat("garbage"), None);
        assert_eq!(parse_stat("1 (x)"), None);
    }

    #[test]
    fn zombie_is_exited_and_reaped_is_gone() {
        let mut c = Command::new("true").spawn().unwrap();
        let pid = c.id();
        // 끝났지만 거두기 전: 좀비.
        let start = std::time::Instant::now();
        while !start_info(pid).is_some_and(|s| s.exited) {
            assert!(start.elapsed() < Duration::from_secs(5), "좀비가 되지 않음");
            std::thread::sleep(Duration::from_millis(5));
        }
        c.wait().unwrap();
        assert_eq!(start_info(pid), None);
        assert!(!pid_exists(pid));
    }

    #[test]
    fn since_start_is_small() {
        let ms = since_start_ms().unwrap();
        assert!(ms < 24 * 3600 * 1000, "{ms}ms");
    }

    #[test]
    fn poll_sees_output_and_end() {
        let mut c = Command::new("sh")
            .args(["-c", "printf o; sleep 0.2; printf e >&2"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (out, err) = (c.stdout.take().unwrap(), c.stderr.take().unwrap());
        let (o, _) = poll_output(Some(&out), Some(&err), Duration::from_secs(5)).unwrap();
        assert!(o);
        // 아무것도 없는 파이프: 시간이 지나면 둘 다 거짓.
        let mut idle = Command::new("sleep")
            .arg("5")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let p = idle.stdout.take().unwrap();
        assert_eq!(
            poll_output(Some(&p), None, Duration::from_millis(20)).unwrap(),
            (false, false)
        );
        assert_eq!(
            poll_output(None, None, Duration::ZERO).unwrap(),
            (false, false)
        );
        let _ = idle.kill();
        let _ = idle.wait();
        let _ = c.wait();
    }

    #[test]
    fn detached_child_is_not_ours() {
        let d = std::env::temp_dir().join(format!("lmp-detach-{}", std::process::id()));
        let _ = std::fs::remove_file(&d);
        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(format!(
                "echo $$ $PPID $(ps -o {}= -p $$) > {}",
                // 맥의 ps에는 세션 번호가 없다. setsid는 프로세스 그룹도 새로 만든다.
                if cfg!(target_os = "macos") {
                    "pgid"
                } else {
                    "sid"
                },
                d.display()
            ))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        spawn_detached(&mut cmd).unwrap();
        let start = std::time::Instant::now();
        let line = loop {
            if let Ok(s) = std::fs::read_to_string(&d)
                && s.ends_with('\n')
            {
                break s;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "떼어 낸 프로세스가 돌지 않음"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        let v: Vec<u32> = line
            .split_whitespace()
            .map(|x| x.parse().unwrap())
            .collect();
        assert_ne!(v[1], std::process::id(), "부모가 이 프로세스임");
        assert_eq!(v[0], v[2], "세션 리더가 아님");
        let _ = std::fs::remove_file(&d);
    }
}
