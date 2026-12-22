//! 공유 라이브러리를 실행 중에 불러오기 (링크하지 않는 선택 기능용, 윈도우).

use std::ffi::{CStr, c_void};

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LoadLibraryExA,
};

/// libwebp 이름 후보 (gdk-pixbuf WebP 로더가 없을 때 직접 디코딩, IMG-5). GTK 묶음에 들어 있다.
pub const LIBWEBP: &[&CStr] = &[c"libwebp-7.dll", c"libwebp.dll"];

/// 불러온 라이브러리. 내려놓지 않는다 (찾은 함수를 프로그램이 끝날 때까지 쓴다).
pub struct Library(HMODULE);

impl Library {
    /// 이름 후보를 차례로 불러 처음 된 것. 실행 파일 폴더와 시스템 폴더에서만 찾는다 (지금 폴더는 보지 않음).
    pub fn open_first(names: &[&CStr]) -> Option<Library> {
        names.iter().find_map(|name| {
            // SAFETY: NUL로 끝나는 이름. 실패하면 null.
            let h = unsafe {
                LoadLibraryExA(
                    name.as_ptr().cast(),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                )
            };
            (!h.is_null()).then_some(Library(h))
        })
    }

    /// 그 이름의 심볼 주소. 없으면 없음. 함수 형식으로 바꾸는 것은 부르는 쪽 책임.
    pub fn symbol(&self, name: &CStr) -> Option<*mut c_void> {
        // SAFETY: 살아 있는 핸들과 NUL로 끝나는 이름.
        unsafe { GetProcAddress(self.0, name.as_ptr().cast()) }.map(|f| f as *mut c_void)
    }
}
