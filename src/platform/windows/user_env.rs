//! 사용자 환경 변수 (`HKCU\Environment`)와 짧은 경로 (윈도우에만 있다: `lmp --install`이 쓴다).

use std::io;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA};
use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows_sys::Win32::System::Registry as r;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};

use super::wide;

const KEY: &str = "Environment";

/// 레지스트리에 적힌 그대로의 값.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
    pub text: String,
    /// `%이름%`을 풀어 쓰는 값(`REG_EXPAND_SZ`)인가. 고쳐 쓸 때 그대로 지켜야 한다 (`PATH`가 보통 그렇다).
    pub expand: bool,
}

/// 사용자 환경 변수 `name`. 없으면 없음.
pub fn get(name: &str) -> io::Result<Option<Value>> {
    let (key, name) = (wide(KEY), wide(name));
    let flags = r::RRF_RT_REG_SZ | r::RRF_RT_REG_EXPAND_SZ | r::RRF_NOEXPAND;
    let mut buf = vec![0u16; 1024];
    loop {
        let (mut kind, mut len) = (0u32, (buf.len() * 2) as u32);
        // SAFETY: NUL로 끝나는 이름 둘, 길이를 함께 넘기는 버퍼, 지역 변수 둘.
        let e = unsafe {
            r::RegGetValueW(
                r::HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                flags,
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        match e {
            0 => {
                let used = &buf[..(len as usize / 2).min(buf.len())];
                let end = used.iter().position(|&c| c == 0).unwrap_or(used.len());
                return Ok(Some(Value {
                    text: String::from_utf16_lossy(&used[..end]),
                    expand: kind == r::REG_EXPAND_SZ,
                }));
            }
            ERROR_FILE_NOT_FOUND => return Ok(None),
            ERROR_MORE_DATA if buf.len() < 1 << 20 => buf.resize(buf.len() * 4, 0),
            e => return Err(io::Error::from_raw_os_error(e as i32)),
        }
    }
}

/// 사용자 환경 변수를 쓴다 (`None`이면 지운다). 새로 띄우는 프로그램부터 보이게 셸에 알린다.
pub fn set(name: &str, value: Option<&Value>) -> io::Result<()> {
    let (key, name) = (wide(KEY), wide(name));
    // SAFETY: NUL로 끝나는 이름 둘과, 호출 동안 살아 있는 값과 그 길이.
    let e = unsafe {
        match value {
            Some(v) => {
                let text = wide(&v.text);
                let kind = if v.expand {
                    r::REG_EXPAND_SZ
                } else {
                    r::REG_SZ
                };
                r::RegSetKeyValueW(
                    r::HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    kind,
                    text.as_ptr().cast(),
                    (text.len() * 2) as u32,
                )
            }
            None => r::RegDeleteKeyValueW(r::HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()),
        }
    };
    if e != 0 && !(value.is_none() && e == ERROR_FILE_NOT_FOUND) {
        return Err(io::Error::from_raw_os_error(e as i32));
    }
    let what = wide(KEY);
    // SAFETY: 최상위 창들에 환경 변수가 바뀌었다고 알린다. 응답 없는 창은 1초만 기다린다.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            what.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1000,
            std::ptr::null_mut(),
        )
    };
    Ok(())
}

/// 있는 폴더의 8.3 짧은 경로 (`C:\Users\홍 길동` → `C:\Users\1234~1`). 드라이브가 짧은 이름을 만들지 않으면 원래 경로.
pub fn short_path(p: &Path) -> PathBuf {
    let long = wide(p);
    let mut buf = vec![0u16; 1024];
    // SAFETY: NUL로 끝나는 경로와 길이를 함께 넘기는 버퍼.
    let n = unsafe { GetShortPathNameW(long.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    match String::from_utf16(&buf[..(n as usize).min(buf.len())]) {
        Ok(s) if n > 0 && (n as usize) < buf.len() => PathBuf::from(s),
        _ => p.to_path_buf(),
    }
}

/// 이 프로세스에 올라와 있는 DLL의 경로.
pub fn loaded_dll(name: &str) -> Option<PathBuf> {
    let name = wide(name);
    let mut buf = vec![0u16; 1024];
    // SAFETY: 올라와 있는 모듈만 찾고(참조 수를 늘리지 않음), 길이를 함께 넘기는 버퍼에 경로를 받는다.
    let n = unsafe {
        let m = GetModuleHandleW(name.as_ptr());
        if m.is_null() {
            return None;
        }
        GetModuleFileNameW(m, buf.as_mut_ptr(), buf.len() as u32) as usize
    };
    (n > 0 && n < buf.len()).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_delete() {
        let name = format!("LMP_TEST_{}", std::process::id());
        assert_eq!(get(&name).unwrap(), None);
        for (text, expand) in [
            ("C:/사용자/lmp-notepad.exe", false),
            ("%USERPROFILE%\\bin;C:\\x", true),
            (&"가".repeat(3000), false),
        ] {
            let v = Value {
                text: text.into(),
                expand,
            };
            set(&name, Some(&v)).unwrap();
            assert_eq!(get(&name).unwrap(), Some(v));
        }
        set(&name, None).unwrap();
        assert_eq!(get(&name).unwrap(), None);
        set(&name, None).unwrap(); // 없는 것을 지워도 된다
    }

    #[test]
    fn paths() {
        assert!(short_path(&std::env::temp_dir()).is_dir());
        let k = loaded_dll("kernel32.dll").unwrap();
        assert!(k.is_file(), "{}", k.display());
        assert_eq!(loaded_dll("lmp-no-such.dll"), None);
    }
}
