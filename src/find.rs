//! 찾기·바꾸기 (EDIT-9, D55) — GTK와 무관한 순수 모듈.
//!
//! - 찾는 대상은 버퍼 원문(마크다운) 그대로다. 숨긴 기호(`**`, `|` 등)도 글자로 찾는다 (INT-5: 화면 모양이 아니라 원문).
//! - 정규식·낱말 단위 찾기는 없다. 대소문자 구분은 끌 수 있다 (기본: 구분 안 함). 구분하지 않을 때는 글자 하나씩
//!   소문자 한 글자로 맞춘다 (`İ`처럼 소문자가 두 글자가 되는 글자는 그대로 둔다).
//! - 위치는 문서 처음부터 센 **글자(char) 수**다 (`GtkTextIter::offset`과 같은 단위). 결과는 겹치지 않고 앞에서부터 차례다.
//! - 바꾸는 글은 그대로 넣는다 (`$1` 같은 치환 없음).

use std::ops::Range;

/// 찾은 결과 하나: 글자 위치 `[start, end)`.
///
/// 결과는 모두 센다 (개수 한도 없음): 다음·이전·바꾸기가 문서 끝까지 닿아야 한다. 훑기는 어차피 문서 전체를 한 번 보고,
/// 칠하기는 보이는 줄의 결과만 이분 탐색으로 찾으므로 결과가 많아도 그리는 비용은 같다.
pub type Hit = Range<usize>;

/// 대소문자를 구분하지 않을 때 비교에 쓰는 글자: 소문자가 한 글자면 그 글자, 아니면 그대로.
fn fold_char(c: char) -> char {
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(a), None) => a,
        _ => c,
    }
}

fn fold(s: &str) -> String {
    s.chars().map(fold_char).collect()
}

/// `text`에서 `query`를 모두 찾는다. 빈 검색어는 결과가 없다.
pub fn find_all(text: &str, query: &str, case_sensitive: bool) -> Vec<Hit> {
    let mut out = Vec::new();
    if query.is_empty() {
        return out;
    }
    // 글자를 한 글자로만 바꾸므로 접은 글에서 센 글자 위치가 원문 글자 위치와 같다.
    let (hay, needle) = if case_sensitive {
        (
            std::borrow::Cow::Borrowed(text),
            std::borrow::Cow::Borrowed(query),
        )
    } else {
        (
            std::borrow::Cow::Owned(fold(text)),
            std::borrow::Cow::Owned(fold(query)),
        )
    };
    let qlen = needle.chars().count();
    // 바이트 위치 → 글자 위치: 결과가 앞에서부터 차례로 오므로 한 번 훑으며 센다.
    let mut chars = hay.char_indices().map(|(b, _)| b).enumerate().peekable();
    for (b, _) in hay.match_indices(needle.as_ref()) {
        let mut start = None;
        while let Some(&(ci, cb)) = chars.peek() {
            if cb == b {
                start = Some(ci);
                break;
            }
            chars.next();
        }
        let Some(s) = start else { break };
        out.push(s..s + qlen);
    }
    out
}

/// 글자 위치 `at`에서 시작하거나 그 뒤에서 시작하는 첫 결과. 없으면 처음 결과로 돌아간다 (감기). 결과가 없으면 `None`.
/// 검색어를 칠 때 지금 결과를 정한다 (찾기를 연 자리 또는 마지막 결과 자리에서부터).
pub fn first_from(hits: &[Hit], at: usize) -> Option<usize> {
    if hits.is_empty() {
        return None;
    }
    let i = hits.partition_point(|h| h.start < at);
    Some(if i < hits.len() { i } else { 0 })
}

/// 지금 선택 `sel`(글자 위치, 비어 있으면 커서)에서 다음(`forward`) 또는 이전 결과. 끝에서는 반대쪽 끝으로 돌아간다.
/// 선택이 결과 하나와 같으면 그 바로 다음·이전 결과다 (결과는 겹치지 않으므로 아래 규칙이 그대로 그렇게 된다).
pub fn step(hits: &[Hit], sel: &Range<usize>, forward: bool) -> Option<usize> {
    if hits.is_empty() {
        return None;
    }
    if forward {
        let i = hits.partition_point(|h| h.start < sel.end);
        Some(if i < hits.len() { i } else { 0 })
    } else {
        let i = hits.partition_point(|h| h.end <= sel.start);
        Some(if i > 0 { i - 1 } else { hits.len() - 1 })
    }
}

/// 선택이 바로 결과 하나이면 그 번호 (지금 결과). 사용자가 커서를 옮기거나 고쳐서 선택이 결과가 아니면 `None`.
pub fn index_of(hits: &[Hit], sel: &Range<usize>) -> Option<usize> {
    if sel.is_empty() {
        return None;
    }
    let i = hits.partition_point(|h| h.start < sel.start);
    (hits.get(i) == Some(sel)).then_some(i)
}

/// 찾기 상자의 개수 표기: 검색어 없음 `""`, 결과 없음 `"결과 없음"`, 지금 결과가 있으면 `"2/5"`,
/// 지금 결과가 없으면(커서를 옮김) `"5개"`.
pub fn count_label(n: usize, cur: Option<usize>, query_empty: bool) -> String {
    if query_empty {
        return String::new();
    }
    if n == 0 {
        return "결과 없음".into();
    }
    match cur {
        Some(i) => format!("{}/{n}", i + 1),
        None => format!("{n}개"),
    }
}

/// 찾기를 열 때 선택한 글을 검색어로 쓸지 (VS Code처럼): 한 줄이고 비어 있지 않고 200글자 이하일 때만.
pub fn seed_from_selection(selected: &str) -> Option<String> {
    let n = selected.chars().count();
    (n > 0 && n <= 200 && !selected.contains(['\n', '\r'])).then(|| selected.to_string())
}

/// 바꾼 뒤 다음 결과를 찾을 기준 글자 위치: 바꾼 자리의 끝 (바꾼 글 안은 다시 찾지 않는다).
pub fn after_replace(hit: &Hit, replacement: &str) -> usize {
    hit.start + replacement.chars().count()
}

/// 지금 결과가 찾기 상자 밑에 가려지면 화면을 아래로 밀 px (VS Code처럼). 가려지지 않으면 0.
///
/// 좌표는 모두 편집 영역(보이는 곳) 기준 px. `runs`: 결과가 그려진 화면 줄마다 (x 시작, x 끝, 위 y, 높이).
/// `boxr`: 상자 (x, y, 너비, 높이). `gap`: 민 뒤 결과 위와 상자 아래 사이에 둘 여유.
pub fn cover_shift(runs: &[(i32, i32, i32, i32)], boxr: (i32, i32, i32, i32), gap: i32) -> i32 {
    let (bx, by, bw, bh) = boxr;
    let bottom = by + bh;
    let covered = runs
        .iter()
        .any(|&(x0, x1, y, h)| x1 > bx && x0 < bx + bw && y < bottom && y + h > by);
    if !covered {
        return 0;
    }
    let top = runs.iter().map(|r| r.2).min().unwrap_or(bottom);
    (bottom + gap - top).max(0)
}

/// 시험용: 결과를 뒤에서부터 바꾼 글 (GTK 계층은 버퍼에서 같은 순서로 바꾼다).
#[cfg(test)]
fn replace_all_text(text: &str, hits: &[Hit], rep: &str) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    for h in hits.iter().rev() {
        chars.splice(h.clone(), rep.chars());
    }
    chars.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits(text: &str, q: &str, cs: bool) -> Vec<Hit> {
        find_all(text, q, cs)
    }

    #[test]
    fn finds_in_raw_markdown_with_char_offsets() {
        let doc = "# 로그인\n**세션 만료** 후\n만료된 토큰";
        // 글자 위치 (바이트가 아님): "# 로그인\n" = 6글자, "**세션 " = 5글자.
        assert_eq!(hits(doc, "만료", false), vec![11..13, 18..20]);
        // 숨긴 기호도 원문 그대로 찾는다.
        assert_eq!(hits(doc, "**", false), vec![6..8, 13..15]);
        assert!(hits(doc, "", false).is_empty());
        assert!(hits(doc, "쿠키", false).is_empty());
    }

    #[test]
    fn case_folding() {
        let doc = "Chrome chrome CHROME";
        assert_eq!(hits(doc, "chrome", false).len(), 3);
        assert_eq!(hits(doc, "chrome", true), vec![7..13]);
        assert_eq!(hits(doc, "CHROME", true), vec![14..20]);
        // 소문자가 길이가 다른 글자(켈빈 기호 K → k)도 글자 위치가 어긋나지 않는다.
        let k = "\u{212a}a ka";
        assert_eq!(hits(k, "ka", false), vec![0..2, 3..5]);
        // 소문자가 두 글자인 글자는 그대로 비교한다.
        assert_eq!(hits("İx", "İ", false), vec![0..1]);
    }

    #[test]
    fn non_overlapping_left_to_right() {
        assert_eq!(hits("aaaa", "aa", false), vec![0..2, 2..4]);
        assert_eq!(hits("가가가", "가가", false), vec![0..2]);
    }

    #[test]
    fn no_limit() {
        // 결과가 아주 많아도 끝까지 센다: 마지막 결과까지 다음·이전으로 갈 수 있다.
        let doc = "a".repeat(20_005);
        let h = find_all(&doc, "a", false);
        assert_eq!(h.len(), 20_005);
        assert_eq!(step(&h, &(19_000..19_001), true), Some(19_001));
        assert_eq!(index_of(&h, &(20_004..20_005)), Some(20_004));
        assert_eq!(count_label(h.len(), Some(20_004), false), "20005/20005");
    }

    #[test]
    fn navigation_wraps() {
        let h = vec![2..4, 10..12, 20..22];
        assert_eq!(first_from(&h, 0), Some(0));
        assert_eq!(first_from(&h, 2), Some(0));
        assert_eq!(first_from(&h, 3), Some(1));
        assert_eq!(first_from(&h, 21), Some(0));
        assert_eq!(first_from(&[], 0), None);
        // 선택이 결과이면 그 다음·이전.
        assert_eq!(step(&h, &(10..12), true), Some(2));
        assert_eq!(step(&h, &(10..12), false), Some(0));
        assert_eq!(step(&h, &(20..22), true), Some(0));
        assert_eq!(step(&h, &(2..4), false), Some(2));
        // 커서만 있으면 그 자리에서.
        assert_eq!(step(&h, &(5..5), true), Some(1));
        assert_eq!(step(&h, &(5..5), false), Some(0));
        assert_eq!(step(&h, &(0..0), false), Some(2));
        assert_eq!(step(&[], &(0..0), true), None);
    }

    #[test]
    fn current_index_from_selection() {
        let h = vec![2..4, 10..12];
        assert_eq!(index_of(&h, &(10..12)), Some(1));
        assert_eq!(index_of(&h, &(10..11)), None);
        assert_eq!(index_of(&h, &(3..3)), None);
    }

    #[test]
    fn labels() {
        let n = find_all("만료 만료 만료", "만료", false).len();
        assert_eq!(count_label(n, Some(0), false), "1/3");
        assert_eq!(count_label(n, None, false), "3개");
        assert_eq!(count_label(0, None, false), "결과 없음");
        assert_eq!(count_label(0, None, true), "");
    }

    #[test]
    fn seed() {
        assert_eq!(seed_from_selection("만료"), Some("만료".into()));
        assert_eq!(seed_from_selection(""), None);
        assert_eq!(seed_from_selection("두\n줄"), None);
        assert_eq!(seed_from_selection(&"가".repeat(201)), None);
    }

    #[test]
    fn replace_one_then_next_skips_inserted_text() {
        // middleware → middleware.ts처럼 바꾼 글 안에 검색어가 다시 있어도 그 안은 다시 찾지 않는다.
        let doc = "middleware a middleware";
        let h = hits(doc, "middleware", false);
        let after = replace_all_text(doc, &h[..1], "middleware.ts");
        assert_eq!(after, "middleware.ts a middleware");
        let at = after_replace(&h[0], "middleware.ts");
        let h2 = hits(&after, "middleware", false);
        assert_eq!(first_from(&h2, at), Some(1));
        // 모두 바꾸기는 처음 찾은 자리만 바꾼다.
        assert_eq!(
            replace_all_text(doc, &h, "middleware.ts"),
            "middleware.ts a middleware.ts"
        );
        assert_eq!(
            replace_all_text("토큰 토큰", &hits("토큰 토큰", "토큰", false), ""),
            " "
        );
    }

    #[test]
    fn cover() {
        let boxr = (200, 0, 380, 35);
        // 상자 왼쪽에 있는 결과는 밀지 않는다.
        assert_eq!(cover_shift(&[(40, 80, 10, 20)], boxr, 6), 0);
        // 상자 아래에 있는 결과도.
        assert_eq!(cover_shift(&[(300, 380, 40, 20)], boxr, 6), 0);
        // 가려지면 결과 위가 상자 아래 + 여유에 오게.
        assert_eq!(cover_shift(&[(250, 300, 20, 20)], boxr, 6), 21);
        // 두 화면 줄에 걸친 결과는 위 줄 기준.
        assert_eq!(
            cover_shift(&[(500, 560, 10, 20), (20, 60, 30, 20)], boxr, 6),
            31
        );
    }
}
