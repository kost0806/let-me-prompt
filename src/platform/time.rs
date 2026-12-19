//! 지역 시각.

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

/// 유닉스 초를 지역 시각으로 (`localtime_r`, 시간대는 C 라이브러리 규칙: `TZ`, 없으면 `/etc/localtime`). 유닉스 공통.
pub fn local(unix_secs: i64) -> Option<LocalTime> {
    let t = unix_secs as libc::time_t;
    // SAFETY: tm은 평범한 C 구조체이고 localtime_r은 넘긴 버퍼에만 쓴다.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&t, &mut tm).is_null() } {
        return None;
    }
    Some(LocalTime {
        year: tm.tm_year + 1900,
        month: (tm.tm_mon + 1) as u32,
        day: tm.tm_mday as u32,
        hour: tm.tm_hour as u32,
        min: tm.tm_min as u32,
        sec: tm.tm_sec as u32,
    })
}
