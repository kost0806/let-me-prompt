//! 지역 시각 (윈도우).

use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

/// 지역 시각의 칸들 (달력 그대로: 월 1~12, 일 1~31).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
}

/// 유닉스 초를 지역 시각으로 (윈도우의 시간대와 그 해의 일광 절약 시간 규칙).
pub fn local(unix_secs: i64) -> Option<LocalTime> {
    /// 1601년과 1970년 사이 초.
    const EPOCH_SECS: i64 = 11_644_473_600;
    let ticks = u64::try_from(unix_secs.checked_add(EPOCH_SECS)?)
        .ok()?
        .checked_mul(10_000_000)?;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    // SAFETY: 평범한 C 구조체. 두 호출 모두 넘긴 지역 변수에만 쓴다. 시간대 null = 지금 시간대.
    let tm = unsafe {
        let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = std::mem::zeroed();
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return None;
        }
        local
    };
    Some(LocalTime {
        year: tm.wYear.into(),
        month: tm.wMonth.into(),
        day: tm.wDay.into(),
        hour: tm.wHour.into(),
        min: tm.wMinute.into(),
        sec: tm.wSecond.into(),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn within_a_day_of_utc() {
        // 2026-12-21 12:00:00 UTC: 어느 시간대든 20~22일.
        let t = super::local(1_797_854_400).unwrap();
        assert_eq!((t.year, t.month), (2026, 12));
        assert!((20..=22).contains(&t.day));
        assert_eq!(t.sec, 0);
    }
}
