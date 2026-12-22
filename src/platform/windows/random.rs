//! 운영 체제의 무작위 바이트 (윈도우).

use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
};

/// `buf`를 무작위 바이트로 채운다 (`BCryptGenRandom`). 다 채우지 못하면 `false`.
pub fn fill(buf: &mut [u8]) -> bool {
    let Ok(len) = u32::try_from(buf.len()) else {
        return false;
    };
    // SAFETY: buf에 len바이트만 쓴다.
    unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            len,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        ) == 0
    }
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
