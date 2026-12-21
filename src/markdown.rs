//! 마크다운 분석 (GTK와 무관한 순수 함수).
//!
//! 라이브 프리뷰(MD-*, 다음 단계 1b)는 이 모듈에 원문 범위 기반 분석을 더해 만든다.
//! pulldown-cmark의 `into_offset_iter()`가 원문 바이트 범위를 주므로, 렌더링은 항상
//! "원문 범위 → 화면 스타일" 방향으로만 하고 원문을 다시 만들지 않는다 (INT-5).

use std::path::Path;

use pulldown_cmark::{Event, Options, Parser, Tag};

/// lmp가 쓰는 파서 옵션 (GFM 표, 체크박스, 취소선).
pub fn parser_options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH
}

/// 문서가 참조하는 이미지 링크 대상 문자열 (파서 그대로, 겹침 없이). 경로로 풀기는 [`crate::images::referenced_files`].
pub fn image_paths(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for ev in Parser::new_ext(text, parser_options()) {
        if let Event::Start(Tag::Image { dest_url, .. }) = ev {
            let s = dest_url.to_string();
            if !s.is_empty() && !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

/// 문서가 참조하는 이미지 중 이미지 폴더(`$XDG_CACHE_HOME/lmp/images/`) 바로 아래 파일 (HIST-2 메타데이터 `images`).
/// IMG-7 정리가 "고정한 기록이 참조하는 이미지는 남긴다"에 쓰고, 기록 목록의 "이미지 N"도 이 값이다.
/// 뽑기·경로 풀기·폴더 비교는 [`crate::images::image_dir_refs`] 하나로 한다 (`file://`는 경로로 풀어 담는다).
pub fn image_refs(text: &str, image_dir: &Path) -> Vec<String> {
    crate::images::image_dir_refs(text, image_dir)
        .into_iter()
        .map(|p| crate::paths::text(&p))
        .collect()
}

/// 파일 이름으로 정하는 편집 모드 (INT-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileMode {
    Markdown,
    /// git 커밋 메시지류: `#` 줄은 제목이 아니라 주석.
    GitMessage,
}

pub fn file_mode(path: Option<&Path>) -> FileMode {
    let name = path
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    match name {
        "COMMIT_EDITMSG" | "MERGE_MSG" | "TAG_EDITMSG" | "SQUASH_MSG" | "git-rebase-todo"
        | "EDIT_DESCRIPTION" => FileMode::GitMessage,
        _ => FileMode::Markdown,
    }
}

/// 안내 줄의 "N줄" 값. 끝 줄바꿈 뒤의 빈 줄은 세지 않는다. 빈 문서는 0줄.
pub fn line_count(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let breaks = text.matches('\n').count();
    if text.ends_with('\n') {
        breaks
    } else {
        breaks + 1
    }
}

/// GtkTextBuffer의 줄 수(`line_count()`, 빈 버퍼도 1)와 끝 줄이 비었는지로 같은 값을 계산한다.
pub fn line_count_from_buffer(buffer_lines: usize, last_line_empty: bool) -> usize {
    if last_line_empty {
        buffer_lines.saturating_sub(1)
    } else {
        buffer_lines
    }
}

/// `before`(문서 처음부터 어떤 줄의 시작까지)의 끝에서 펜스 코드 블록(```, ~~~) 안인가.
pub fn in_fenced_code(before: &str) -> bool {
    open_fence(before).is_some()
}

/// `before`(문서 처음부터 어떤 줄의 시작까지)의 끝에서 열려 있는 펜스 코드 블록의 펜스 글자(`` ` `` 또는 `~`)와 길이.
pub fn open_fence(before: &str) -> Option<(char, usize)> {
    let mut open: Option<(u8, usize)> = None;
    for line in before.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let indent = line.len() - line.trim_start_matches(' ').len();
        if indent > 3 {
            continue;
        }
        let t = &line[indent..];
        let Some(&c) = t.as_bytes().first() else {
            continue;
        };
        if c != b'`' && c != b'~' {
            continue;
        }
        let run = t.bytes().take_while(|&b| b == c).count();
        if run < 3 {
            continue;
        }
        match open {
            None => {
                // 백틱 펜스의 정보 문자열에는 백틱이 올 수 없다.
                if c == b'`' && t[run..].contains('`') {
                    continue;
                }
                open = Some((c, run));
            }
            Some((oc, orun)) => {
                if c == oc && run >= orun && t[run..].trim().is_empty() {
                    open = None;
                }
            }
        }
    }
    open.map(|(c, n)| (c as char, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images() {
        let t = "글 ![이미지 1](/home/u/.cache/lmp/images/a.png)\n![b](</a b.png>) ![c](/home/u/.cache/lmp/images/a.png)";
        assert_eq!(
            image_paths(t),
            vec!["/home/u/.cache/lmp/images/a.png", "/a b.png"]
        );
        assert!(image_paths("```\n![x](y.png)\n```").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn image_refs_only_in_image_dir() {
        let dir = Path::new("/home/u/.cache/lmp/images");
        let t = "![이미지 1](/home/u/.cache/lmp/images/20261216-101010-ab12.png)\n\
                 ![b](/tmp/x.png) ![c](/home/u/.cache/lmp/images-old/c.png)\n\
                 ![d](</home/u/.cache/lmp/images/a b.png>) ![e](/home/u/.cache/lmp/images/../e.png)\n\
                 ![f](relative.png) ![g](file:///home/u/.cache/lmp/images/g.png)\n\
                 [링크](/home/u/.cache/lmp/images/link.png)\n\
                 `![코드](/home/u/.cache/lmp/images/code.png)`\n";
        assert_eq!(
            image_refs(t, dir),
            vec![
                "/home/u/.cache/lmp/images/20261216-101010-ab12.png",
                "/home/u/.cache/lmp/images/a b.png",
                "/home/u/.cache/lmp/images/g.png",
            ]
        );
        assert!(image_refs("글만", dir).is_empty());
    }

    #[test]
    fn modes() {
        assert_eq!(
            file_mode(Some(Path::new("/r/.git/COMMIT_EDITMSG"))),
            FileMode::GitMessage
        );
        assert_eq!(
            file_mode(Some(Path::new("/tmp/claude-prompt-1.md"))),
            FileMode::Markdown
        );
        assert_eq!(file_mode(None), FileMode::Markdown);
    }

    #[test]
    fn counts() {
        assert_eq!(line_count(""), 0);
        assert_eq!(line_count("a"), 1);
        assert_eq!(line_count("a\n"), 1);
        assert_eq!(line_count("a\nb"), 2);
        assert_eq!(line_count("a\r\nb\r\n"), 2);
        assert_eq!(line_count("\n"), 1);
        assert_eq!(line_count_from_buffer(1, true), 0);
        assert_eq!(line_count_from_buffer(2, true), 1);
        assert_eq!(line_count_from_buffer(2, false), 2);
    }

    #[test]
    fn fences() {
        assert!(!in_fenced_code(""));
        assert!(in_fenced_code("```rust\nfn x() {}\n"));
        assert!(!in_fenced_code("```\ncode\n```\n"));
        assert!(in_fenced_code("~~~~\n```\n"));
        assert!(!in_fenced_code("~~~~\n```\n~~~~\n"));
        assert!(!in_fenced_code("`` not a fence\n"));
        assert!(!in_fenced_code("    ```\n"));
        assert!(in_fenced_code("```\r\nx\r\n"));
        assert_eq!(open_fence("~~~~\n```\n"), Some(('~', 4)));
        assert_eq!(open_fence("  ```rust\nx\n"), Some(('`', 3)));
        assert_eq!(open_fence("```\nx\n```\n"), None);
    }
}
