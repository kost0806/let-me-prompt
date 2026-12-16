//! 시각 계산 (외부 크레이트 없이 UTC 달력 변환).

use std::time::{SystemTime, UNIX_EPOCH};

/// 유닉스 시각(밀리초).
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// UTC 달력 값.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Utc {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millis: u32,
}

/// 유닉스 시각(밀리초)을 UTC 달력 값으로 바꾼다 (Howard Hinnant의 civil_from_days).
pub fn utc_from_ms(ms: i64) -> Utc {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000) as u32;
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if m <= 2 { y + 1 } else { y };
    Utc {
        year,
        month: m,
        day: d,
        hour: (sod / 3600) as u32,
        minute: ((sod % 3600) / 60) as u32,
        second: (sod % 60) as u32,
        millis,
    }
}

/// `2026-12-16T03:04:05.678Z` 형식.
pub fn iso8601(ms: i64) -> String {
    let t = utc_from_ms(ms);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.year, t.month, t.day, t.hour, t.minute, t.second, t.millis
    )
}

/// 파일 이름에 쓰는, 사전순 = 시간순인 `20261216T030405678Z` 형식.
pub fn compact(ms: i64) -> String {
    let t = utc_from_ms(ms);
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}{:03}Z",
        t.year, t.month, t.day, t.hour, t.minute, t.second, t.millis
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn known_dates() {
        // 2026-12-16T03:04:05.678Z
        assert_eq!(iso8601(1_797_390_245_678), "2026-12-16T03:04:05.678Z");
        assert_eq!(compact(1_797_390_245_678), "20261216T030405678Z");
        // 윤년 2024-02-29
        assert_eq!(iso8601(1_709_164_800_000), "2024-02-29T00:00:00.000Z");
    }
}
