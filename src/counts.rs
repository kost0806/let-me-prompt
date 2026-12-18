//! 안내 줄 글자 수 (WIN-7, D60): 세는 규칙과 보일 문구. GTK 없음.
//!
//! - 글자 수 = 유니코드 글자(char) 수에서 줄바꿈 글자(`\n`, `\r`)를 뺀 것 ([`text_chars`]).
//! - 문구는 긴 것부터 여러 개 ([`count_variants`]). 안내 줄(`ui/hintbar.rs`)이 칸에 들어가는 가장 긴 것을 고른다.
//! - 천 단위 쉼표 [`group_thousands`]는 파일 넣기 알림(`ui/image_input.rs`)도 쓴다.

/// 안내 줄 왼쪽 칸에 보일 값 (WIN-7, D60).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    /// 줄 수 ([`crate::markdown::line_count`]와 같은 규칙).
    pub lines: usize,
    /// 글자 수 ([`text_chars`] 규칙).
    pub chars: usize,
    /// 선택한 글자 수. 선택이 없으면 `None`.
    pub selected: Option<usize>,
}

/// 줄바꿈 글자(`\n`, `\r`) 수. 글자 수는 전체 글자에서 이것을 뺀다.
pub fn break_chars(text: &str) -> usize {
    text.bytes().filter(|&b| b == b'\n' || b == b'\r').count()
}

/// 글자 수 규칙: 유니코드 글자(char) 수에서 줄바꿈 글자(`\n`, `\r`)를 뺀다. 공백은 센다.
pub fn text_chars(text: &str) -> usize {
    text.chars().count() - break_chars(text)
}

/// 천 단위 쉼표 (`1234` → `1,234`).
pub fn group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 짧은 수 표기 (가장 좁은 칸용): 1만 미만은 그대로, 그 위는 만 단위로 내림 (`12,345` → `1.2만`, `1,234,567` → `123만`).
/// 숫자가 말줄임으로 잘려 다른 값으로 읽히지 않게 자릿수를 줄인다.
pub fn short_count(n: usize) -> String {
    if n < 10_000 {
        group_thousands(n)
    } else if n < 1_000_000 {
        let tenths = n / 1_000;
        if tenths.is_multiple_of(10) {
            format!("{}만", tenths / 10)
        } else {
            format!("{}.{}만", tenths / 10, tenths % 10)
        }
    } else {
        format!("{}만", group_thousands(n / 10_000))
    }
}

/// 안내 줄 왼쪽 문구들, 긴 것부터. 칸에 들어가는 가장 긴 것을 보인다 (좁은 창, D60).
/// 0: `마크다운 · 12줄 · 340자 (선택 25자)` → 1: `12줄 · 340자 (선택 25자)` →
/// 선택이 있으면 2: `340자 (선택 25자)` → 3: `선택 25자`, 없으면 2: `340자`.
/// 마지막 단계의 수가 1만 이상이면 만 단위로 줄인 단계를 하나 더 둔다 (`선택 1.2만자`, [`short_count`]).
pub fn count_variants(c: Counts) -> Vec<String> {
    let lines = format!("{}줄", group_thousands(c.lines));
    let chars = format!("{}자", group_thousands(c.chars));
    let mut v = match c.selected {
        Some(k) => {
            let sel = format!("선택 {}자", group_thousands(k));
            vec![
                format!("마크다운 · {lines} · {chars} ({sel})"),
                format!("{lines} · {chars} ({sel})"),
                format!("{chars} ({sel})"),
                sel,
            ]
        }
        None => vec![
            format!("마크다운 · {lines} · {chars}"),
            format!("{lines} · {chars}"),
            chars,
        ],
    };
    let last = match c.selected {
        Some(k) if k >= 10_000 => Some(format!("선택 {}자", short_count(k))),
        None if c.chars >= 10_000 => Some(format!("{}자", short_count(c.chars))),
        _ => None,
    };
    v.extend(last);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_text() {
        let c = Counts {
            lines: 12,
            chars: 340,
            selected: None,
        };
        assert_eq!(
            count_variants(c),
            ["마크다운 · 12줄 · 340자", "12줄 · 340자", "340자"]
        );
        let c = Counts {
            lines: 1234,
            chars: 1_234_567,
            selected: Some(25),
        };
        assert_eq!(
            count_variants(c),
            [
                "마크다운 · 1,234줄 · 1,234,567자 (선택 25자)",
                "1,234줄 · 1,234,567자 (선택 25자)",
                "1,234,567자 (선택 25자)",
                "선택 25자"
            ]
        );
        assert_eq!(count_variants(Counts::default())[0], "마크다운 · 0줄 · 0자");
    }

    #[test]
    fn short() {
        assert_eq!(short_count(9_999), "9,999");
        assert_eq!(short_count(10_000), "1만");
        assert_eq!(short_count(12_345), "1.2만");
        assert_eq!(short_count(19_999), "1.9만");
        assert_eq!(short_count(99_999), "9.9만");
        assert_eq!(short_count(100_000), "10만");
        assert_eq!(short_count(999_999), "99.9만");
        assert_eq!(short_count(1_000_000), "100만");
        assert_eq!(short_count(1_234_567), "123만");
        assert_eq!(short_count(123_456_789), "12,345만");
        let c = Counts {
            lines: 3,
            chars: 20_000,
            selected: Some(12_345),
        };
        assert_eq!(count_variants(c).last().unwrap(), "선택 1.2만자");
        let c = Counts {
            lines: 3,
            chars: 20_000,
            selected: None,
        };
        assert_eq!(count_variants(c).last().unwrap(), "2만자");
        let c = Counts {
            lines: 3,
            chars: 20_000,
            selected: Some(5),
        };
        assert_eq!(count_variants(c).len(), 4);
    }

    #[test]
    fn thousands() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1000), "1,000");
        assert_eq!(group_thousands(12345), "12,345");
        assert_eq!(group_thousands(123456), "123,456");
        assert_eq!(group_thousands(1234567), "1,234,567");
    }

    #[test]
    fn chars_rule() {
        // 한글 음절 하나 = 1자, 공백은 센다, 줄바꿈(\n, CRLF의 \r)은 세지 않는다.
        assert_eq!(text_chars(""), 0);
        assert_eq!(text_chars("한글 abc"), 6);
        assert_eq!(text_chars("가\n나\n"), 2);
        assert_eq!(text_chars("a\r\nb\r\n"), 2);
        assert_eq!(text_chars("a\rb"), 2);
        assert_eq!(text_chars("  \t"), 3);
        assert_eq!(break_chars("a\r\nb\nc\r"), 4);
    }
}
