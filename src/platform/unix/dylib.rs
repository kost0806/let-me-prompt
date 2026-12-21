//! 공유 라이브러리를 실행 중에 불러오기 (링크하지 않는 선택 기능용).

use std::ffi::{CStr, c_void};

/// libwebp 이름 후보 (gdk-pixbuf WebP 로더가 없을 때 직접 디코딩, IMG-5).
/// 맥은 Homebrew 폴더(애플 실리콘, 인텔)를 찾는 길에 넣어 두지 않으므로 전체 경로도 본다.
#[cfg(target_os = "macos")]
pub const LIBWEBP: &[&CStr] = &[
    c"/opt/homebrew/lib/libwebp.7.dylib",
    c"/usr/local/lib/libwebp.7.dylib",
    c"libwebp.7.dylib",
];
/// libwebp 이름 후보 (gdk-pixbuf WebP 로더가 없을 때 직접 디코딩, IMG-5).
#[cfg(target_os = "linux")]
pub const LIBWEBP: &[&CStr] = &[c"libwebp.so.7", c"libwebp.so"];

/// 불러온 라이브러리. 내려놓지 않는다 (찾은 함수를 프로그램이 끝날 때까지 쓴다).
pub struct Library(*mut c_void);

impl Library {
    /// 이름 후보를 차례로 불러 처음 된 것 (`dlopen`, `RTLD_NOW | RTLD_LOCAL`, 유닉스 공통).
    pub fn open_first(names: &[&CStr]) -> Option<Library> {
        names.iter().find_map(|name| {
            // SAFETY: NUL로 끝나는 이름으로 dlopen. 실패하면 null.
            let h = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            (!h.is_null()).then_some(Library(h))
        })
    }

    /// 그 이름의 심볼 주소 (`dlsym`). 없으면 없음. 함수 형식으로 바꾸는 것은 부르는 쪽 책임.
    pub fn symbol(&self, name: &CStr) -> Option<*mut c_void> {
        // SAFETY: 살아 있는 핸들과 NUL로 끝나는 이름.
        let p = unsafe { libc::dlsym(self.0, name.as_ptr()) };
        (!p.is_null()).then_some(p)
    }
}
