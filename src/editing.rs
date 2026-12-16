//! 편집 보조 규칙 (EDIT-6 들여쓰기, EDIT-7 리스트 이어쓰기). GTK와 무관한 순수 함수.

/// 들여쓰기 단위 (SET-4: 스페이스 2칸/4칸/탭. 설정은 다음 단계, 기본 2칸).
pub const DEFAULT_INDENT: &str = "  ";

/// 리스트 항목 줄 분석 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    /// 앞 들여쓰기.
    pub indent: String,
    /// 표지와 뒤 공백 (`- `, `12. `, `- [x] ` 등) — 들여쓰기 제외.
    pub marker: String,
    /// 다음 줄에 넣을 표지 (번호는 +1, 체크박스는 빈 칸).
    pub next_marker: String,
    /// 표지 뒤 내용이 비었는가.
    pub empty: bool,
}

/// 한 줄이 리스트 항목이면 분석한다.
pub fn parse_list_item(line: &str) -> Option<ListItem> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let (indent, rest) = line.split_at(indent_len);
    let bytes = rest.as_bytes();
    let first = *bytes.first()?;

    let (marker_core, next_core, after) = if matches!(first, b'-' | b'*' | b'+') {
        let c = (first as char).to_string();
        (c.clone(), c, &rest[1..])
    } else if first.is_ascii_digit() {
        let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 9 {
            return None;
        }
        let delim = *bytes.get(digits)?;
        if delim != b'.' && delim != b')' {
            return None;
        }
        let n: u64 = rest[..digits].parse().ok()?;
        let d = delim as char;
        (
            format!("{}{d}", &rest[..digits]),
            format!("{}{d}", n + 1),
            &rest[digits + 1..],
        )
    } else {
        return None;
    };

    // 표지 뒤에는 공백이 하나 이상 있어야 한다 (`-` 한 글자 줄은 setext 제목 밑줄일 수 있음).
    let spaces = after.len() - after.trim_start_matches(' ').len();
    if spaces == 0 {
        return None;
    }
    let content = after.trim_start_matches(' ');
    let pad = " ".repeat(spaces);

    // 체크박스.
    let (task, task_next, content) = match content.as_bytes() {
        [b'[', m, b']', rest @ ..]
            if matches!(m, b' ' | b'x' | b'X') && (rest.is_empty() || rest[0] == b' ') =>
        {
            let after_box = &content[3..];
            let sp = after_box.len() - after_box.trim_start_matches(' ').len();
            (
                format!("{}{}", &content[..3], " ".repeat(sp)),
                format!("[ ]{}", " ".repeat(sp.max(1))),
                after_box.trim_start_matches(' '),
            )
        }
        _ => (String::new(), String::new(), content),
    };

    // 구분선(`- - -`, `***`)이나 굵게(`**x**`)는 리스트가 아니다.
    if marker_core == "*" && content.starts_with('*') {
        return None;
    }
    if marker_core == "-"
        && !content.is_empty()
        && content.trim().chars().all(|c| c == '-' || c == ' ')
    {
        return None;
    }

    let marker = format!("{marker_core}{pad}{task}");
    Some(ListItem {
        indent: indent.to_string(),
        marker,
        next_marker: format!("{next_core}{pad}{task_next}"),
        empty: content.trim().is_empty(),
    })
}

/// Enter를 친 뒤 할 일 (EDIT-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewlineAction {
    /// 새 줄 앞에 이 문자열을 넣는다.
    Continue(String),
    /// 빈 항목에서 Enter: 표지를 지우고 리스트를 끝낸다 (방금 넣은 줄바꿈과 표지 줄을 지움).
    EndList,
}

/// `before_cursor`: Enter 친 줄의 처음부터 커서(줄바꿈 넣은 자리)까지.
/// `rest_empty`: 커서 뒤 그 줄에 남은 내용이 없었는가.
pub fn on_newline(before_cursor: &str, rest_empty: bool) -> Option<NewlineAction> {
    let item = parse_list_item(before_cursor)?;
    if item.empty {
        // 빈 항목에서 Enter → 리스트 끝. 표지 뒤에 내용이 이어지면 그냥 둔다.
        return rest_empty.then_some(NewlineAction::EndList);
    }
    Some(NewlineAction::Continue(format!(
        "{}{}",
        item.indent, item.next_marker
    )))
}

/// 내어쓰기로 줄 앞에서 지울 바이트 수 (EDIT-6). 탭 하나, 또는 단위 길이까지의 스페이스.
pub fn outdent_len(line: &str, unit: &str) -> usize {
    if line.starts_with('\t') {
        return 1;
    }
    let max = if unit == "\t" { 4 } else { unit.len() };
    line.bytes().take(max).take_while(|&b| b == b' ').count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cont(s: &str) -> Option<NewlineAction> {
        on_newline(s, true)
    }

    #[test]
    fn bullets() {
        assert_eq!(cont("- 항목"), Some(NewlineAction::Continue("- ".into())));
        assert_eq!(cont("  * a"), Some(NewlineAction::Continue("  * ".into())));
        assert_eq!(
            cont("+   wide"),
            Some(NewlineAction::Continue("+   ".into()))
        );
    }

    #[test]
    fn numbers() {
        assert_eq!(cont("1. a"), Some(NewlineAction::Continue("2. ".into())));
        assert_eq!(cont("9) a"), Some(NewlineAction::Continue("10) ".into())));
        assert_eq!(
            cont("   41. x"),
            Some(NewlineAction::Continue("   42. ".into()))
        );
    }

    #[test]
    fn tasks() {
        assert_eq!(
            cont("- [x] done"),
            Some(NewlineAction::Continue("- [ ] ".into()))
        );
        assert_eq!(
            cont("- [ ] todo"),
            Some(NewlineAction::Continue("- [ ] ".into()))
        );
        assert_eq!(cont("- [ ] "), Some(NewlineAction::EndList));
    }

    #[test]
    fn empty_item_ends_list() {
        assert_eq!(cont("- "), Some(NewlineAction::EndList));
        assert_eq!(cont("-"), None);
        assert_eq!(cont("  3. "), Some(NewlineAction::EndList));
        // 표지 뒤에 내용이 이어지는 자리에서 Enter: 아무것도 안 한다.
        assert_eq!(on_newline("- ", false), None);
    }

    #[test]
    fn not_lists() {
        for s in [
            "",
            "글",
            "-글",
            "**굵게**",
            "---",
            "- - -",
            "***",
            "1.5배",
            "1234567890. x",
            "#제목",
        ] {
            assert_eq!(cont(s), None, "{s:?}");
        }
    }

    #[test]
    fn crlf_line() {
        assert_eq!(cont("- a\r"), Some(NewlineAction::Continue("- ".into())));
    }

    #[test]
    fn outdent() {
        assert_eq!(outdent_len("    a", "  "), 2);
        assert_eq!(outdent_len(" a", "  "), 1);
        assert_eq!(outdent_len("a", "  "), 0);
        assert_eq!(outdent_len("\ta", "  "), 1);
        assert_eq!(outdent_len("      a", "\t"), 4);
    }
}
