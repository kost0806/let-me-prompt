//! 맥 사용자 기본 설정(`defaults read -g <키>`) 읽기.

use std::ffi::{CStr, c_char, c_void};

type Ref = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFPreferencesAnyApplication: Ref;
    fn CFStringCreateWithCString(alloc: Ref, s: *const c_char, encoding: u32) -> Ref;
    fn CFPreferencesAppSynchronize(app: Ref) -> u8;
    fn CFPreferencesCopyAppValue(key: Ref, app: Ref) -> Ref;
    fn CFGetTypeID(v: Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFStringGetCString(s: Ref, buf: *mut c_char, len: isize, encoding: u32) -> u8;
    fn CFRelease(v: Ref);
}

const UTF8: u32 = 0x0800_0100;

/// 모든 앱에 적용되는 설정의 짧은 문자열 값. 그 키가 없으면 없음.
pub fn global_string(key: &CStr) -> Option<String> {
    // SAFETY: 문서대로 Create·Copy로 받은 것만 한 번씩 놓고, 값이 문자열일 때만 문자열로 읽는다. buf는 길이를 함께 넘긴다.
    unsafe {
        let app = kCFPreferencesAnyApplication;
        CFPreferencesAppSynchronize(app);
        let key = CFStringCreateWithCString(std::ptr::null(), key.as_ptr(), UTF8);
        if key.is_null() {
            return None;
        }
        let v = CFPreferencesCopyAppValue(key, app);
        CFRelease(key);
        if v.is_null() {
            return None;
        }
        let mut buf = [0 as c_char; 128];
        let ok = CFGetTypeID(v) == CFStringGetTypeID()
            && CFStringGetCString(v, buf.as_mut_ptr(), buf.len() as isize, UTF8) != 0;
        CFRelease(v);
        ok.then(|| CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned())
    }
}
