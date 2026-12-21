//! 운영 체제의 무작위 바이트.

/// `buf`를 무작위 바이트로 채운다 (`getentropy`, 256바이트까지). 다 채우지 못하면 `false`.
#[cfg(target_os = "macos")]
pub fn fill(buf: &mut [u8]) -> bool {
    // SAFETY: buf에 buf.len()바이트만 쓴다.
    unsafe { libc::getentropy(buf.as_mut_ptr().cast(), buf.len()) == 0 }
}

/// `buf`를 무작위 바이트로 채운다 (`getrandom`, 기다리지 않는 짧은 요청). 다 채우지 못하면 `false`.
#[cfg(target_os = "linux")]
pub fn fill(buf: &mut [u8]) -> bool {
    // SAFETY: buf에 buf.len()바이트까지만 쓴다.
    let n = unsafe { libc::getrandom(buf.as_mut_ptr().cast(), buf.len(), 0) };
    n >= 0 && n as usize == buf.len()
}

#[cfg(test)]
mod tests {
    #[test]
    fn fills_and_varies() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..16 {
            let mut b = [0u8; 8];
            assert!(super::fill(&mut b));
            seen.insert(b);
        }
        assert!(seen.len() > 1);
    }
}
