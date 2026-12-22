//! 콘솔 출력 차단 (INT-8, 윈도우).
//!
//! CLI의 TUI 화면이 깨지지 않도록 시작하자마자 표준 출력·오류를 `NUL`(또는 `LMP_LOG` 로그 파일)로 돌린다.
//! 윈도우에는 두 겹이 있다: Win32 표준 핸들(Rust가 씀)과 C 런타임의 파일 번호 1·2(GTK·GLib이 씀). 둘 다 바꾼다.
//! C 런타임은 GTK 묶음에 따라 `ucrtbase.dll`이거나 `msvcrt.dll`이고 lmp의 것과 다를 수 있어, 올라와 있는 것마다 한다.

use std::ffi::{CStr, c_int};
use std::fs::{File, OpenOptions};
use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, RawHandle};
use std::path::Path;

use windows_sys::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
    SetHandleInformation,
};
use windows_sys::Win32::System::Console::{
    GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// 닫힌 표준 핸들 채우기. 윈도우에서는 나중에 여는 파일이 표준 핸들 자리를 받는 일이 없어 할 일이 없다.
pub fn ensure_std_fds() {}

/// 표준 출력·오류를 콘솔에서 떼고, 원래 표준 출력을 복제한 파일을 돌려준다.
/// 원래 표준 핸들은 뒤에 띄우는 자식(설정 창 등)에게 물려주지 않게 한다: 자식이 CLI의 파이프를 쥐고 있으면
/// lmp가 끝나도 CLI가 출력이 끝나기를 기다린다.
pub fn detach_from_terminal(log_path: Option<&Path>) -> Option<File> {
    for std in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: 표준 핸들의 상속 표시만 끈다. 핸들이 없거나 옛 콘솔 핸들이면 실패할 뿐이다.
        unsafe { SetHandleInformation(GetStdHandle(std), HANDLE_FLAG_INHERIT, 0) };
    }
    // SAFETY: 표준 핸들 조회.
    let saved = duplicate(unsafe { GetStdHandle(STD_OUTPUT_HANDLE) });
    let target = log_path
        .and_then(|p| OpenOptions::new().create(true).append(true).open(p).ok())
        .or_else(|| OpenOptions::new().write(true).open("NUL").ok());
    if let Some(t) = target {
        redirect_c_runtimes(t.as_raw_handle());
        // 표준 핸들은 프로세스가 끝날 때까지 쓰이므로 닫지 않는다.
        for std in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            if let Some(f) = duplicate(t.as_raw_handle()) {
                // SAFETY: 방금 만든, 넘겨주는 핸들.
                unsafe { SetStdHandle(std, f.into_raw_handle()) };
            }
        }
    }
    saved
}

fn duplicate(h: HANDLE) -> Option<File> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut out: RawHandle = std::ptr::null_mut();
    // SAFETY: 이 프로세스 안에서 유효한 핸들을 복제한다 (자식에게 물려주지 않음).
    let ok = unsafe {
        let me = GetCurrentProcess();
        DuplicateHandle(me, h, me, &mut out, 0, 0, DUPLICATE_SAME_ACCESS)
    };
    // SAFETY: 방금 만든, 우리만 가진 핸들.
    (ok != 0).then(|| unsafe { File::from_raw_handle(out) })
}

/// 올라와 있는 C 런타임마다 파일 번호 1·2를 `h`로 돌린다.
fn redirect_c_runtimes(h: RawHandle) {
    type OpenOsfhandle = unsafe extern "C" fn(isize, c_int) -> c_int;
    type Dup2 = unsafe extern "C" fn(c_int, c_int) -> c_int;
    type Close = unsafe extern "C" fn(c_int) -> c_int;
    const O_WRONLY_TEXT: c_int = 0x0001 | 0x4000;
    for dll in [c"ucrtbase.dll", c"msvcrt.dll"] {
        // SAFETY: 이미 올라온 모듈만 찾는다 (새로 올리지 않음).
        let module = unsafe { GetModuleHandleA(dll.as_ptr().cast()) };
        if module.is_null() {
            continue;
        }
        let symbol = |name: &CStr| {
            // SAFETY: 살아 있는 모듈과 NUL로 끝나는 이름.
            unsafe { GetProcAddress(module, name.as_ptr().cast()) }
        };
        let (Some(open), Some(dup2), Some(close)) = (
            symbol(c"_open_osfhandle"),
            symbol(c"_dup2"),
            symbol(c"_close"),
        ) else {
            continue;
        };
        let Some(own) = duplicate(h) else { return };
        // SAFETY: C 런타임 문서의 함수 형식. 핸들은 넘겨주고(close가 닫음), 1·2번은 복제본을 갖는다.
        unsafe {
            let open: OpenOsfhandle = std::mem::transmute(open);
            let dup2: Dup2 = std::mem::transmute(dup2);
            let close: Close = std::mem::transmute(close);
            let fd = open(own.into_raw_handle() as isize, O_WRONLY_TEXT);
            if fd >= 0 {
                dup2(fd, 1);
                dup2(fd, 2);
                if fd > 2 {
                    close(fd);
                }
            }
        }
    }
}

/// 콘솔 창에 붙어 있는 프로세스가 이것뿐이면(시작 메뉴·탐색기에서 띄움) 콘솔을 떼어 빈 창을 없앤다.
/// 터미널에서 띄웠으면 그대로 둔다: 콘솔의 Ctrl+C와 닫기 신호를 받아 저장하고 끝나야 한다.
pub fn drop_own_console() {
    use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
    let mut pids = [0u32; 2];
    // SAFETY: 크기 2 배열에 pid를 받는다. 콘솔이 없으면 0.
    unsafe {
        if GetConsoleProcessList(pids.as_mut_ptr(), 2) == 1 {
            FreeConsole();
        }
    }
}
