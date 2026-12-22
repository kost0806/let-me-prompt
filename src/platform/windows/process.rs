//! 프로세스 (윈도우).

use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{ChildStderr, ChildStdout, Command};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Pipes::PeekNamedPipe;
use windows_sys::Win32::System::Threading as t;

/// 닫는 것을 잊지 않게 감싼 프로세스 핸들.
struct Process(HANDLE);

impl Process {
    fn open(pid: u32) -> io::Result<Process> {
        let access = t::PROCESS_QUERY_LIMITED_INFORMATION | t::PROCESS_SYNCHRONIZE;
        // SAFETY: 인자 조회뿐인 호출. 실패하면 null.
        let h = unsafe { t::OpenProcess(access, 0, pid) };
        if h.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Process(h))
        }
    }

    /// 끝났는가. 끝난 프로세스도 누가 핸들을 쥐고 있으면 열린다.
    fn exited(&self) -> bool {
        // SAFETY: 살아 있는 핸들. 기다리지 않고 상태만 본다.
        unsafe { t::WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }

    /// 만든 시각 (1601년부터 100나노초).
    fn created(&self) -> Option<u64> {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: 살아 있는 핸들과 지역 변수 넷.
        let ok =
            unsafe { t::GetProcessTimes(self.0, &mut created, &mut exit, &mut kernel, &mut user) };
        (ok != 0)
            .then_some(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: 우리가 연 핸들.
        unsafe { CloseHandle(self.0) };
    }
}

/// 그 pid의 프로세스가 있는가. 볼 권한이 없으면 있음으로 본다. 0은 알 수 없으므로 있다고 본다.
pub fn pid_exists(pid: u32) -> bool {
    if pid == 0 {
        return true;
    }
    match Process::open(pid) {
        Ok(p) => !p.exited(),
        Err(e) => e.raw_os_error() != Some(ERROR_INVALID_PARAMETER as i32),
    }
}

/// 프로세스의 시작 정보 ([`start_info`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartInfo {
    /// 이미 끝났다 (누가 핸들을 쥐고 있어 아직 남아 있음).
    pub exited: bool,
    /// 시작 시각 (1601년부터 100나노초). pid가 재사용됐는지 가리는 데 쓴다.
    pub start_ticks: u64,
}

/// 그 pid의 상태와 시작 시각. 프로세스가 없거나 볼 수 없으면 없음.
pub fn start_info(pid: u32) -> Option<StartInfo> {
    let p = Process::open(pid).ok()?;
    Some(StartInfo {
        exited: p.exited(),
        start_ticks: p.created()?,
    })
}

/// [`start_info`]로 프로세스를 확인할 수 있는 환경인가.
pub fn has_start_info() -> bool {
    start_info(std::process::id()).is_some()
}

/// 이번 부팅의 id. 윈도우의 시작 시각은 달력 시각이라 다시 부팅해도 겹치지 않으므로 가릴 필요가 없다: 늘 없음.
pub fn boot_id() -> Option<String> {
    None
}

/// 이 프로세스가 시작된 뒤 지난 시간 (ms). 로그용.
pub fn since_start_ms() -> Option<u64> {
    /// 1601년과 1970년 사이 밀리초.
    const EPOCH_MS: u64 = 11_644_473_600_000;
    let start = start_info(std::process::id())?.start_ticks / 10_000;
    let now = u64::try_from(crate::timeutil::now_ms()).ok()? + EPOCH_MS;
    Some(now.saturating_sub(start))
}

/// 부모 프로세스의 pid. 윈도우에서는 쓰지 않는다 (0 = 모름).
pub fn parent_id() -> u32 {
    0
}

/// `cmd`를 실행하고 그 종료 코드로 끝난다. 윈도우에는 exec가 없어 같은 pid로 바꿔 실행할 수 없다: 자식이 끝날 때까지 기다리므로
/// 부른 쪽이 받는 종료 코드는 같다. 띄우지 못하면 그 오류를 돌려준다.
pub fn exec(cmd: &mut Command) -> io::Error {
    match cmd.status() {
        Ok(s) => std::process::exit(s.code().unwrap_or(1)),
        Err(e) => e,
    }
}

/// `cmd`를 떨어진 프로세스로 띄운다: 콘솔을 물려받지 않고, 콘솔의 Ctrl+C도 받지 않는다.
pub fn spawn_detached(cmd: &mut Command) -> io::Result<()> {
    cmd.creation_flags(t::DETACHED_PROCESS | t::CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map(drop)
}

/// 도우미 자식(git·curl·gh)을 띄우기 전에 부른다: 콘솔 창이 새로 뜨지 않게 한다 (lmp는 시작할 때 콘솔에서 떨어진다).
/// 부모와 함께 끝나게 하는 것은 하지 않는다: 자식은 스스로 시간 제한이 있다.
pub fn die_with_parent(cmd: &mut Command) {
    cmd.creation_flags(t::CREATE_NO_WINDOW);
}

/// 파이프에 읽을 것(또는 끝·오류)이 있는가.
fn readable(pipe: HANDLE) -> bool {
    let mut avail = 0u32;
    // SAFETY: 살아 있는 파이프 핸들. 읽지 않고 남은 바이트 수만 받는다.
    let ok = unsafe {
        PeekNamedPipe(
            pipe,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut avail,
            std::ptr::null_mut(),
        )
    };
    ok == 0 || avail > 0
}

/// 자식의 표준 출력·오류 파이프 가운데 읽을 것(또는 끝·오류)이 생긴 쪽을 `timeout`까지 기다린다. `(출력, 오류)`.
/// 시간 안에 아무 일도 없으면 둘 다 거짓. 익명 파이프는 기다릴 수 없어 5ms마다 본다.
pub fn poll_output(
    out: Option<&ChildStdout>,
    err: Option<&ChildStderr>,
    timeout: Duration,
) -> io::Result<(bool, bool)> {
    let start = Instant::now();
    loop {
        let r = (
            out.is_some_and(|p| readable(p.as_raw_handle())),
            err.is_some_and(|p| readable(p.as_raw_handle())),
        );
        let left = timeout.saturating_sub(start.elapsed());
        if r.0 || r.1 || left.is_zero() {
            return Ok(r);
        }
        std::thread::sleep(left.min(Duration::from_millis(5)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    #[test]
    fn own_and_finished_process() {
        let me = std::process::id();
        assert!(pid_exists(me));
        let a = start_info(me).unwrap();
        assert!(!a.exited);
        assert_eq!(start_info(me), Some(a));
        assert!(has_start_info());
        assert!(since_start_ms().unwrap() < 24 * 3600 * 1000);
        let mut c = Command::new("cmd").args(["/c", "exit"]).spawn().unwrap();
        c.wait().unwrap();
        // 핸들을 쥐고 있어도 끝난 것으로 본다.
        assert!(!pid_exists(c.id()));
    }

    #[test]
    fn poll_sees_output_and_silence() {
        let mut c = Command::new("cmd")
            .args(["/c", "echo o"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = c.stdout.take().unwrap();
        let r = poll_output(Some(&out), None, Duration::from_secs(10)).unwrap();
        assert_eq!(r, (true, false));
        c.wait().unwrap();
        assert_eq!(
            poll_output(None, None, Duration::ZERO).unwrap(),
            (false, false)
        );
    }
}
