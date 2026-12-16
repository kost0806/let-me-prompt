//! 기록 패널(HIST-3~6)의 순수 로직: 제목 뽑기, 정렬, 검색, 시각·메타 줄 문구.
//! GTK 없이 단위 테스트한다. 패널([`crate::ui`]의 history_panel)은 이 결과를 보여주기만 한다.

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use crate::history::{ClosedBy, EntryMeta};

/// 제목 최대 글자 수 (목록 한 줄에 다 안 보이지만 검색·툴팁용으로 조금 넉넉히).
const TITLE_MAX_CHARS: usize = 120;

/// 패널에 올릴 항목 하나.
#[derive(Debug, Clone)]
pub struct Item {
    pub meta: EntryMeta,
    /// 본문 (BOM을 떼고 UTF-8로 읽은 것. 깨진 바이트는 U+FFFD).
    pub text: String,
    /// 목록 제목 (HIST-3: 첫 제목 또는 첫 줄).
    pub title: String,
    /// 검색용 소문자 사본 (제목 + 본문). 처음 검색할 때 만든다 (패널을 열기만 할 때는 들지 않게).
    haystack: std::cell::OnceCell<String>,
}

impl Item {
    pub fn new(meta: EntryMeta, bytes: &[u8]) -> Self {
        let body = bytes.strip_prefix(crate::document::BOM).unwrap_or(bytes);
        let text = String::from_utf8_lossy(body).into_owned();
        let git = meta
            .file_name
            .as_deref()
            .map(|n| crate::markdown::file_mode(Some(std::path::Path::new(n))))
            == Some(crate::markdown::FileMode::GitMessage);
        let title = title_of(&text, git);
        Self {
            meta,
            text,
            title,
            haystack: std::cell::OnceCell::new(),
        }
    }

    fn haystack(&self) -> &str {
        self.haystack.get_or_init(|| {
            let mut h = self.title.to_lowercase();
            h.push('\n');
            h.push_str(&self.text.to_lowercase());
            h
        })
    }

    /// 검색어에 맞는가 (HIST-3: 제목과 내용, 대소문자 무시).
    /// 공백으로 나눈 낱말이 모두 들어 있어야 한다. 빈 검색어는 모두 맞음.
    pub fn matches(&self, query: &Query) -> bool {
        if query.terms.is_empty() {
            return true;
        }
        let h = self.haystack();
        query.terms.iter().all(|t| h.contains(t.as_str()))
    }

    /// 넣을 문자열 (HIST-4): 줄바꿈을 `\n`으로 맞춘다. 편집 중인 문서가 CRLF 파일이면 저장할 때
    /// `document::encode`가 새 줄을 CRLF로 바꾸므로, 여기서 `\n`으로 넣으면 어느 문서에서든 맞다.
    pub fn insert_text(&self) -> String {
        normalize_newlines(&self.text)
    }
}

/// 기록 본문 바이트 → 넣을 문자열 ([`Item::insert_text`]와 같음: BOM 떼고 줄바꿈 `\n`).
pub fn insert_text_from_bytes(bytes: &[u8]) -> String {
    let body = bytes.strip_prefix(crate::document::BOM).unwrap_or(bytes);
    normalize_newlines(&String::from_utf8_lossy(body))
}

/// 검색어 (소문자, 공백으로 나눈 낱말).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    terms: Vec<String>,
}

impl Query {
    pub fn new(s: &str) -> Self {
        Self {
            terms: s
                .to_lowercase()
                .split_whitespace()
                .map(String::from)
                .collect(),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }
}

/// `\r\n`, `\r` → `\n`.
pub fn normalize_newlines(s: &str) -> String {
    if !s.contains('\r') {
        return s.to_string();
    }
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// 목록 순서 (HIST-3): 고정한 항목이 맨 위, 그 안과 나머지는 최신순. id가 시간순이라 id로 비교한다.
pub fn sort(items: &mut [Item]) {
    items.sort_by(|a, b| {
        b.meta
            .pinned
            .cmp(&a.meta.pinned)
            .then_with(|| b.meta.id.cmp(&a.meta.id))
    });
}

/// 검색어에 맞는 항목 번호 (순서 유지).
pub fn filter(items: &[Item], query: &Query) -> Vec<usize> {
    items
        .iter()
        .enumerate()
        .filter(|(_, it)| it.matches(query))
        .map(|(i, _)| i)
        .collect()
}

/// 제목 (HIST-3): 문서가 제목으로 시작하면 그 제목, 아니면 첫 줄. 마크다운 기호는 뺀 글자.
/// git 메시지(`git`)면 `#` 주석 줄을 건너뛴다 (INT-11).
pub fn title_of(text: &str, git: bool) -> String {
    let src: std::borrow::Cow<str> = if git {
        text.split_inclusive('\n')
            .map(|l| if l.starts_with('#') { "\n" } else { l })
            .collect::<String>()
            .into()
    } else {
        text.into()
    };
    // 첫 블록만 보면 된다: 앞 빈 줄을 건너뛴 뒤 첫 빈 줄까지 (최대 1KB). pulldown-cmark는 문서 전체의
    // 블록 구조를 먼저 만들므로 긴 기록을 통째로 넣으면 기록 1,000개에서 수십 ms가 든다.
    let head = first_block(&src);
    let mut out = String::new();
    let mut started = false;
    for ev in Parser::new_ext(head, crate::markdown::parser_options()) {
        match ev {
            Event::Text(t) | Event::Code(t) => {
                started = true;
                // 코드 블록 글자는 여러 줄이 한 번에 온다: 첫 줄만.
                match t.split_once('\n') {
                    Some((first, _)) => {
                        out.push_str(first);
                        if !out.trim().is_empty() {
                            break;
                        }
                    }
                    None => out.push_str(&t),
                }
            }
            Event::SoftBreak | Event::HardBreak if started && !out.trim().is_empty() => break,
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::CodeBlock
                | TagEnd::TableCell
                | TagEnd::Item,
            ) if started && !out.trim().is_empty() => break,
            Event::Start(Tag::Image { .. }) => started = true,
            Event::TaskListMarker(_) => started = true,
            _ => {}
        }
    }
    let mut t = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        // 마크다운으로 글자가 안 나오는 문서 (HTML뿐 등): 원문 첫 줄.
        t = src
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .to_string();
    }
    if t.is_empty() {
        return "(빈 기록)".into();
    }
    if t.chars().count() > TITLE_MAX_CHARS {
        t = t.chars().take(TITLE_MAX_CHARS).collect::<String>() + "…";
    }
    t
}

/// 앞 빈 줄 뒤 첫 블록 (첫 빈 줄 전까지, 최대 1KB, 글자 경계에서 자름).
fn first_block(s: &str) -> &str {
    const MAX: usize = 1024;
    let start = s.len() - s.trim_start_matches(['\n', '\r', ' ', '\t']).len();
    // 앞 공백이 있던 줄의 처음부터 (들여쓰기를 지키려고).
    let start = s[..start].rfind('\n').map_or(0, |i| i + 1);
    let rest = &s[start..];
    let mut end = rest.len();
    for pat in ["\n\n", "\n\r\n", "\r\n\r\n"] {
        if let Some(i) = rest.find(pat) {
            end = end.min(i + 1);
        }
    }
    let mut end = end.min(MAX);
    while !rest.is_char_boundary(end) {
        end -= 1;
    }
    &rest[..end]
}

/// 지금 시각과 지역 시간대 (시각 문구를 만들 때 기준).
#[derive(Debug, Clone, Copy)]
pub struct Now {
    pub ms: i64,
    /// UTC와의 차이 (초). 한국 = 32400.
    pub offset_s: i64,
}

/// 지역 달력 값.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Local {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    /// 1970-01-01부터 지역 날짜 수.
    days: i64,
}

fn local(ms: i64, offset_s: i64) -> Local {
    let shifted = ms + offset_s * 1000;
    let t = crate::timeutil::utc_from_ms(shifted);
    Local {
        year: t.year,
        month: t.month,
        day: t.day,
        hour: t.hour,
        minute: t.minute,
        days: shifted.div_euclid(86_400_000),
    }
}

fn clock(l: &Local) -> String {
    let (ampm, h) = match l.hour {
        0 => ("오전", 12),
        1..=11 => ("오전", l.hour),
        12 => ("오후", 12),
        _ => ("오후", l.hour - 12),
    };
    format!("{ampm} {h}:{:02}", l.minute)
}

fn date(l: &Local, now: &Local) -> String {
    if l.year == now.year {
        format!("{}월 {}일", l.month, l.day)
    } else {
        format!("{}년 {}월 {}일", l.year, l.month, l.day)
    }
}

/// 목록 줄 시각 (시안 History): "오늘 오후 2:32", "어제", "12월 14일", 다른 해면 "2025년 12월 14일".
/// `offset_s`는 그 항목 시각의 지역 시간대 차이 (서머타임이 있는 곳에서 날짜마다 다를 수 있다).
pub fn when_short(ms: i64, offset_s: i64, now: Now) -> String {
    let l = local(ms, offset_s);
    let n = local(now.ms, now.offset_s);
    match n.days - l.days {
        0 => format!("오늘 {}", clock(&l)),
        1 => "어제".into(),
        _ => date(&l, &n),
    }
}

/// 미리 보기 메타 줄 시각: 날짜와 시각 모두 ("오늘 오후 2:32", "어제 오후 3:10", "12월 14일 오전 9:05").
pub fn when_long(ms: i64, offset_s: i64, now: Now) -> String {
    let l = local(ms, offset_s);
    let n = local(now.ms, now.offset_s);
    match n.days - l.days {
        0 => format!("오늘 {}", clock(&l)),
        1 => format!("어제 {}", clock(&l)),
        _ => format!("{} {}", date(&l, &n), clock(&l)),
    }
}

/// 목록 줄의 닫은 방식 (짧게).
pub fn closed_short(c: ClosedBy) -> &'static str {
    match c {
        ClosedBy::Saved => "저장",
        ClosedBy::Discarded => "버림",
        ClosedBy::SaveFailed => "저장 실패",
        ClosedBy::Crashed => "비정상 종료",
    }
}

/// 미리 보기 메타 줄의 닫은 방식 (시안: "저장함").
pub fn closed_long(c: ClosedBy) -> &'static str {
    match c {
        ClosedBy::Saved => "저장함",
        ClosedBy::Discarded => "버림",
        ClosedBy::SaveFailed => "저장 실패",
        ClosedBy::Crashed => "비정상 종료",
    }
}

/// 목록 둘째 줄: "[고정 · ]시각 · 닫은 방식[ · 이미지 N]".
pub fn list_meta(meta: &EntryMeta, when: &str) -> String {
    let mut s = String::new();
    if meta.pinned {
        s.push_str("고정 · ");
    }
    s.push_str(when);
    s.push_str(" · ");
    s.push_str(closed_short(meta.closed_by));
    if !meta.images.is_empty() {
        s.push_str(&format!(" · 이미지 {}", meta.images.len()));
    }
    s
}

/// 미리 보기 메타 줄 (시안): "시각 · 원래 파일 이름 · 닫은 방식".
pub fn preview_meta(meta: &EntryMeta, when: &str) -> String {
    let name = meta.file_name.as_deref().unwrap_or("표준 출력");
    format!("{when} · {name} · {}", closed_long(meta.closed_by))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{FORMAT_VERSION, Trigger};

    fn meta(id: &str, pinned: bool, by: ClosedBy, images: usize) -> EntryMeta {
        EntryMeta {
            format: FORMAT_VERSION,
            id: id.into(),
            closed_at: String::new(),
            closed_at_ms: 0,
            file_name: Some("claude-prompt-8f3a.md".into()),
            file_path: None,
            closed_by: by,
            trigger: Trigger::User,
            pinned,
            images: (0..images).map(|i| format!("/i/{i}.png")).collect(),
            bytes: 0,
            original_damaged: false,
        }
    }

    #[test]
    fn titles() {
        assert_eq!(
            title_of("# 로그인 버그 수정\n\n**세션 만료** 후", false),
            "로그인 버그 수정"
        );
        assert_eq!(
            title_of("테스트가 왜 **실패**하는지 찾아줘\n둘째 줄", false),
            "테스트가 왜 실패하는지 찾아줘"
        );
        // 첫 블록이 제목이 아니면 뒤의 제목이 아니라 첫 줄.
        assert_eq!(title_of("요청\n\n## 규칙\n", false), "요청");
        assert_eq!(title_of("\n\n  앞 공백  \n", false), "앞 공백");
        assert_eq!(title_of("제목\n===\n본문", false), "제목");
        assert_eq!(title_of("- [ ] 할 일 하나\n- [x] 둘", false), "할 일 하나");
        assert_eq!(title_of("> 인용 `코드` 끝", false), "인용 코드 끝");
        assert_eq!(
            title_of("```rust\nfn main() {}\nx\n```", false),
            "fn main() {}"
        );
        assert_eq!(title_of("[링크 글](http://x) 뒤", false), "링크 글 뒤");
        assert_eq!(
            title_of("| 이름 | 값 |\n|---|---|\n| a | 1 |", false),
            "이름"
        );
        assert_eq!(title_of("<div>html</div>", false), "<div>html</div>");
        assert_eq!(title_of("  \n\t", false), "(빈 기록)");
        assert_eq!(title_of("a\r\nb", false), "a");
        let long = "가".repeat(200);
        assert_eq!(title_of(&long, false).chars().count(), TITLE_MAX_CHARS + 1);
        // git 메시지: # 줄은 주석이라 제목이 아니다.
        assert_eq!(
            title_of(
                "# Please enter the commit message\n\n고치기: 로그인\n",
                true
            ),
            "고치기: 로그인"
        );
        assert_eq!(title_of("# 제목\n", false), "제목");
    }

    #[test]
    fn items_and_search() {
        let mut v = vec![
            Item::new(
                meta("20261201T000000000Z-0001", false, ClosedBy::Saved, 0),
                "# Login 버그\n세션 만료".as_bytes(),
            ),
            Item::new(
                meta("20261202T000000000Z-0002", true, ClosedBy::Saved, 0),
                b"\xEF\xBB\xBFcommit rules\r\n",
            ),
            Item::new(
                meta("20261203T000000000Z-0003", false, ClosedBy::Discarded, 1),
                "README를 한국어로".as_bytes(),
            ),
            Item::new(
                meta("20261204T000000000Z-0004", false, ClosedBy::Saved, 0),
                "API 응답 타입".as_bytes(),
            ),
        ];
        sort(&mut v);
        let ids: Vec<&str> = v.iter().map(|i| &i.meta.id[18..]).collect();
        assert_eq!(ids, vec!["Z-0002", "Z-0004", "Z-0003", "Z-0001"]);
        assert_eq!(v[0].text, "commit rules\r\n");
        assert_eq!(v[0].insert_text(), "commit rules\n");
        assert_eq!(insert_text_from_bytes(b"\xEF\xBB\xBFa\r\nb"), "a\nb");
        assert_eq!(filter(&v, &Query::new("")).len(), 4);
        assert!(Query::new("  ").is_empty());
        // 대소문자 무시, 내용 검색, 한글.
        let ix = |q: &str| -> Vec<String> {
            filter(&v, &Query::new(q))
                .into_iter()
                .map(|i| v[i].meta.id[20..].to_string())
                .collect()
        };
        assert_eq!(ix("LOGIN"), vec!["0001"]);
        assert_eq!(ix("세션"), vec!["0001"]);
        assert_eq!(ix("readme 한국"), vec!["0003"]);
        assert_eq!(ix("readme 일본"), Vec::<String>::new());
        assert_eq!(ix("api"), vec!["0004"]);
        assert_eq!(ix("e"), vec!["0002", "0003"]);
    }

    #[test]
    fn newlines() {
        assert_eq!(normalize_newlines("a\r\nb\rc\n"), "a\nb\nc\n");
        assert_eq!(normalize_newlines("x"), "x");
    }

    const KST: i64 = 9 * 3600;

    fn kst(y: i64, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        // 단순 계산: 기준 시각에서 날짜 차이로. (2026-12-16 00:00 KST = 2026-12-15T15:00Z)
        let base = 1_797_346_800_000_i64; // 2026-12-15T15:00:00Z
        assert_eq!(crate::timeutil::iso8601(base), "2026-12-15T15:00:00.000Z");
        let days_from = |y: i64, m: u32, d: u32| -> i64 {
            // civil → days (Howard Hinnant days_from_civil)
            let y = if m <= 2 { y - 1 } else { y };
            let era = y.div_euclid(400);
            let yoe = y - era * 400;
            let mp = (m as i64 + 9) % 12;
            let doy = (153 * mp + 2) / 5 + d as i64 - 1;
            let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
            era * 146_097 + doe - 719_468
        };
        let dd = days_from(y, mo, d) - days_from(2026, 12, 16);
        base + dd * 86_400_000 + (h as i64 * 60 + mi as i64) * 60_000
    }

    #[test]
    fn when_texts() {
        let now = Now {
            ms: kst(2026, 12, 16, 14, 40),
            offset_s: KST,
        };
        assert_eq!(
            when_short(kst(2026, 12, 16, 14, 32), KST, now),
            "오늘 오후 2:32"
        );
        assert_eq!(
            when_short(kst(2026, 12, 16, 11, 5), KST, now),
            "오늘 오전 11:05"
        );
        assert_eq!(
            when_short(kst(2026, 12, 16, 0, 7), KST, now),
            "오늘 오전 12:07"
        );
        assert_eq!(
            when_short(kst(2026, 12, 16, 12, 0), KST, now),
            "오늘 오후 12:00"
        );
        assert_eq!(when_short(kst(2026, 12, 15, 23, 59), KST, now), "어제");
        assert_eq!(when_short(kst(2026, 12, 14, 9, 0), KST, now), "12월 14일");
        assert_eq!(when_short(kst(2026, 1, 2, 9, 0), KST, now), "1월 2일");
        assert_eq!(
            when_short(kst(2025, 12, 31, 9, 0), KST, now),
            "2025년 12월 31일"
        );
        assert_eq!(
            when_long(kst(2026, 12, 16, 14, 32), KST, now),
            "오늘 오후 2:32"
        );
        assert_eq!(
            when_long(kst(2026, 12, 15, 15, 10), KST, now),
            "어제 오후 3:10"
        );
        assert_eq!(
            when_long(kst(2026, 12, 14, 9, 5), KST, now),
            "12월 14일 오전 9:05"
        );
        // 날짜 경계는 지역 시각 기준: 00:30 KST는 UTC로는 전날이지만 "오늘".
        let early = Now {
            ms: kst(2026, 12, 16, 0, 40),
            offset_s: KST,
        };
        assert_eq!(
            when_short(kst(2026, 12, 16, 0, 30), KST, early),
            "오늘 오전 12:30"
        );
        assert_eq!(when_short(kst(2026, 12, 15, 23, 30), KST, early), "어제");
        // UTC 기준이면 같은 순간이 다른 날짜.
        let utc_now = Now {
            ms: now.ms,
            offset_s: 0,
        };
        assert_eq!(
            when_short(kst(2026, 12, 16, 14, 32), 0, utc_now),
            "오늘 오전 5:32"
        );
    }

    #[test]
    fn meta_lines() {
        let m = meta("x", false, ClosedBy::Saved, 0);
        assert_eq!(list_meta(&m, "오늘 오후 2:32"), "오늘 오후 2:32 · 저장");
        let m = meta("x", false, ClosedBy::Saved, 1);
        assert_eq!(
            list_meta(&m, "오늘 오전 11:05"),
            "오늘 오전 11:05 · 저장 · 이미지 1"
        );
        let m = meta("x", true, ClosedBy::Saved, 0);
        assert_eq!(list_meta(&m, "12월 2일"), "고정 · 12월 2일 · 저장");
        let m = meta("x", false, ClosedBy::Discarded, 0);
        assert_eq!(list_meta(&m, "어제"), "어제 · 버림");
        let m = meta("x", false, ClosedBy::Saved, 0);
        assert_eq!(
            preview_meta(&m, "오늘 오후 2:32"),
            "오늘 오후 2:32 · claude-prompt-8f3a.md · 저장함"
        );
        let mut m = meta("x", false, ClosedBy::SaveFailed, 0);
        m.file_name = None;
        assert_eq!(
            preview_meta(&m, "어제 오후 1:00"),
            "어제 오후 1:00 · 표준 출력 · 저장 실패"
        );
        // D30: 복구 초안에서 옮긴 항목.
        let m = meta("x", false, ClosedBy::Crashed, 0);
        assert_eq!(
            list_meta(&m, "오늘 오전 9:00"),
            "오늘 오전 9:00 · 비정상 종료"
        );
    }
}
