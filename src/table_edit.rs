//! 표 넣기·편집 (TBL-5~8, D65·D66) — GTK와 무관한 순수 모듈.
//!
//! - [`empty_table`]·[`insertion`]: 열(머리글 칸)·행 수로 만든 빈 표 원문과, 커서 줄에 따라 넣을 자리(앞뒤 빈 줄 포함).
//! - [`parse_row`]: 표 줄 하나를 칸으로 나눈다 (줄 앞 접두 `> `·들여쓰기, 여는·닫는 파이프가 있는지).
//! - 표 안 편집: [`tab`](다음·이전 칸), [`enter`](새 행 / 마지막 빈 행이면 표 끝내기), [`insert_row`]·[`delete_row`]·
//!   [`insert_col`]·[`delete_col`]. 결과는 표 첫 줄 기준의 바꾸기 목록([`Change`])과 바꾼 뒤 커서 자리([`Plan`]).
//! - 격자 편집 (TBL-5): 칸 안 범위([`cell_span_at`]), 커서 맞추기([`snap`]), 화살표([`step`]·[`extend`]), 지우기 경계([`erase`]),
//!   칸에 넣을 글([`cell_text`]), 마우스 고르기([`select_at`]·[`drag_to`]). 표 넣기 격자 선택기 크기([`pick_view`] 등).
//!
//! 원칙 (INT-5): 사용자가 누른 동작이 바꾸는 자리만 바꾼다. 다른 칸의 글자·공백·정렬 표기는 그대로 둔다
//! (열을 넣고 빼면 줄마다 그 칸 자리만 바뀐다). 위치는 모두 **줄 시작 기준 바이트**이고, 줄 끝 문자는 줄에 넣지 않는다.
//! 표 줄 범위(어느 줄부터 어느 줄까지가 표인가)는 부르는 쪽이 문서 분석(`preview::Analysis::unit_of`)으로 정한다.

use std::ops::Range;

/// 표 삽입 격자 선택기로 고를 수 있는 열(머리글 칸) 수 범위.
pub const COLS: Range<usize> = 1..21;
/// 표 삽입 격자 선택기로 고를 수 있는 행(머리글 아래 행) 수 범위.
pub const ROWS: Range<usize> = 1..51;

/// 표 삽입 격자 선택기 (TBL-6, D66 A안): 처음 보이는 칸 수 (열, 머리글 아래 행). 머리글 행은 따로 한 줄 더 보인다.
pub const PICK_VIEW: (usize, usize) = (8, 5);
/// 격자 선택기가 늘어나는 상한 (열, 행): 창이 화면을 넘지 않게. 행은 화살표로 이보다 더(최대 [`ROWS`]) 고를 수 있다.
pub const PICK_VIEW_MAX: (usize, usize) = (20, 15);

/// 고른 크기 `(열, 행)`에 맞춘 격자 선택기 크기: 고른 칸보다 한 칸씩 더 보여(가장자리에 닿으면 늘어남) 처음 크기 이상 상한 이하.
pub fn pick_view((cols, rows): (usize, usize)) -> (usize, usize) {
    (
        (cols + 1).clamp(PICK_VIEW.0, PICK_VIEW_MAX.0),
        (rows + 1).clamp(PICK_VIEW.1, PICK_VIEW_MAX.1),
    )
}

/// 격자 선택기 화살표: 크기를 `(dx, dy)`만큼 바꾼다 ([`COLS`]·[`ROWS`] 안).
pub fn pick_step((cols, rows): (usize, usize), dx: i32, dy: i32) -> (usize, usize) {
    let f = |v: usize, d: i32, r: &Range<usize>| {
        (v as i64 + d as i64).clamp(r.start as i64, r.end as i64 - 1) as usize
    };
    (f(cols, dx, &COLS), f(rows, dy, &ROWS))
}

/// 격자 선택기 안 칸 `(열 번호, 줄 번호)`(0부터, 줄 0은 머리글)이 뜻하는 크기: 머리글 줄을 가리키면 본문 1행.
pub fn pick_at(col: usize, row: usize) -> (usize, usize) {
    (
        (col + 1).clamp(COLS.start, COLS.end - 1),
        row.clamp(ROWS.start, ROWS.end - 1),
    )
}

/// 격자 선택기 크기 글: "3열 × 머리글 + 2행".
pub fn pick_label((cols, rows): (usize, usize)) -> String {
    format!("{cols}열 × 머리글 + {rows}행")
}

/// 비어 있는 칸 (`|  |`): 커서는 두 공백 사이에 둔다 ([`cell_caret`]).
const EMPTY_CELL: &str = "  ";
/// 새 열의 구분 줄 칸.
const DELIM_CELL: &str = " --- ";

/// 빈 표 원문: 머리글 행 + 구분 줄 + 빈 행 `rows`개. 칸마다 `|  |`, 줄 사이는 `eol`, 끝에는 줄바꿈이 없다.
/// 커서를 둘 첫 머리글 칸 자리는 바이트 2 (`| ` 뒤).
pub fn empty_table(cols: usize, rows: usize, eol: &str) -> String {
    let cols = cols.max(1);
    let data = format!("|{}", format!("{EMPTY_CELL}|").repeat(cols));
    let delim = format!("|{}", format!("{DELIM_CELL}|").repeat(cols));
    let mut out = String::with_capacity((data.len() + eol.len()) * (rows + 2));
    out.push_str(&data);
    out.push_str(eol);
    out.push_str(&delim);
    for _ in 0..rows {
        out.push_str(eol);
        out.push_str(&data);
    }
    out
}

/// 표를 넣는 방법 ([`insertion`]): 기준 줄의 `replace` 바이트 범위를 `text`로 바꾸고, 커서는 `text` 안 `cursor` 바이트.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Insertion {
    pub replace: Range<usize>,
    pub text: String,
    pub cursor: usize,
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

/// 기준 줄 `cur`(커서 줄, 줄 끝 문자 없이)에 표 원문 `table`을 넣는 방법. `prev`·`next`는 위·아래 줄 (문서 처음·끝이면 `None`).
///
/// - 기준 줄이 비었으면(공백뿐) 그 줄 자리에 넣는다. 위 줄이 글이면 빈 줄을 하나 앞에 둔다.
/// - 글이 있는 줄이면 그 줄을 나누지 않고 줄 끝 뒤에 빈 줄 하나를 두고 넣는다 (GFM: 문단 바로 뒤 줄은 표 머리글이 되지 않을 수 있다).
/// - 아래 줄이 글이면 표 뒤에 빈 줄을 하나 둔다 (GFM: 표 바로 다음 줄은 빈 줄이 없으면 표 행이 된다, D28).
/// - 줄바꿈으로 끝나는 문서의 마지막 빈 줄에 넣으면 표 뒤에도 줄바꿈을 둔다 (문서가 줄바꿈으로 끝나는 것은 그대로).
///
/// 커서는 첫 머리글 칸 (`| ` 뒤).
pub fn insertion(
    cur: &str,
    prev: Option<&str>,
    next: Option<&str>,
    table: &str,
    eol: &str,
) -> Insertion {
    let last_blank = next.is_none() && prev.is_some() && blank(cur);
    let after = if next.is_some_and(|n| !blank(n)) || last_blank {
        eol
    } else {
        ""
    };
    if blank(cur) {
        let before = if prev.is_some_and(|p| !blank(p)) {
            eol
        } else {
            ""
        };
        Insertion {
            replace: 0..cur.len(),
            text: format!("{before}{table}{after}"),
            cursor: before.len() + 2,
        }
    } else {
        Insertion {
            replace: cur.len()..cur.len(),
            text: format!("{eol}{eol}{table}{after}"),
            cursor: 2 * eol.len() + 2,
        }
    }
}

/// 표 줄 하나를 칸으로 나눈 것. 위치는 줄 시작 기준 바이트.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowCells {
    /// 줄 앞 접두(들여쓰기·인용 `>`) 끝 = 내용 시작.
    pub content: usize,
    /// 칸 범위 (파이프 제외, 앞뒤 공백 포함).
    pub cells: Vec<Range<usize>>,
    /// 여는 파이프가 있다 (내용 첫 글자가 `|`).
    pub lead: bool,
    /// 닫는 파이프가 있다 (마지막 파이프 뒤가 공백뿐).
    pub trail: bool,
}

/// 표 줄을 칸으로 나눈다. GFM처럼 이스케이프되지 않은 `|`가 칸을 나눈다 (인라인 코드 안 파이프도, `\|`만 글자).
/// 줄 앞의 공백·탭·`>`는 접두다: 표 행은 `>`로 시작할 수 없으므로(인용이 된다) 그 `>`는 인용 표지다.
/// 파이프가 없는 줄(표 바로 뒤에 붙어 행이 된 글)은 칸 하나다.
pub fn parse_row(line: &str) -> RowCells {
    let b = line.as_bytes();
    let content = b
        .iter()
        .take_while(|c| matches!(c, b' ' | b'\t' | b'>'))
        .count();
    let mut pipes = Vec::new();
    let mut i = content;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'|' => {
                pipes.push(i);
                i += 1;
            }
            _ => i += 1,
        }
    }
    let lead = b.get(content) == Some(&b'|');
    let end = line.trim_end_matches([' ', '\t']).len();
    let trail = pipes.len() > usize::from(lead) && pipes.last().is_some_and(|&p| p + 1 == end);
    let inner = &pipes[usize::from(lead)..pipes.len() - usize::from(trail)];
    let mut cells = Vec::with_capacity(inner.len() + 1);
    let mut start = if lead { content + 1 } else { content };
    for &p in inner {
        cells.push(start..p);
        start = p + 1;
    }
    match pipes.last() {
        Some(&p) if trail => cells.push(start..p),
        _ if start < line.len() || !lead || !cells.is_empty() => cells.push(start..line.len()),
        _ => {}
    }
    RowCells {
        content,
        cells,
        lead,
        trail,
    }
}

/// 바이트 `byte`가 있는 칸 번호. 칸 경계(파이프 자리)는 왼쪽 칸 끝, 접두·여는 파이프는 첫 칸, 닫는 파이프 뒤는 마지막 칸.
pub fn cell_at(row: &RowCells, byte: usize) -> usize {
    row.cells
        .iter()
        .position(|c| byte <= c.end)
        .unwrap_or(row.cells.len().saturating_sub(1))
}

/// 칸으로 옮길 때 커서 자리: 글자가 있으면 글자 끝(뒤 공백 앞), 빈 칸이면 여는 파이프 뒤 공백 하나 뒤 (`|  |`의 가운데).
pub fn cell_caret(line: &str, cell: &Range<usize>) -> usize {
    let s = &line[cell.clone()];
    if s.trim().is_empty() {
        cell.start + cell.len().min(1)
    } else {
        cell.start + s.trim_end_matches([' ', '\t']).len()
    }
}

/// 표 줄 하나를 바꾸는 방법. 줄 번호는 표 첫 줄(머리글)이 0이다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// `line`번째 줄 안 바이트 범위 `range`를 `text`로 바꾼다.
    Edit {
        line: usize,
        range: Range<usize>,
        text: String,
    },
    /// 새 줄 `text`가 `at`번째 줄이 되게 넣는다 (`at` ≥ 1: 앞 줄 끝에 줄바꿈 + 글).
    Insert { at: usize, text: String },
    /// `line`번째 줄을 줄바꿈까지 지운다.
    Delete { line: usize },
}

/// 표 편집 결과. `changes`는 서로 겹치지 않고 줄 순서대로다 (적용은 뒤에서부터).
/// `cursor`는 모두 바꾼 **뒤** 글의 (표 기준 줄, 줄 안 바이트).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub changes: Vec<Change>,
    pub cursor: (usize, usize),
}

/// Tab·Shift+Tab ([`tab`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nav {
    /// 그 자리로 커서를 옮긴다 (표 기준 줄, 바이트).
    To(usize, usize),
    /// 마지막 칸에서 Tab: 행을 하나 더해 그 첫 칸으로 ([`append_row`]).
    NewRow,
    /// 첫 칸에서 Shift+Tab: 그대로.
    Stay,
}

/// 줄 번호 `line`이 칸을 가진 행(머리글·본문)인가. 1번 줄은 구분 줄이다.
fn data_rows(n: usize) -> impl DoubleEndedIterator<Item = usize> {
    std::iter::once(0).chain(2..n).filter(move |&l| l < n)
}

/// 다음(`forward`)·이전 칸. 구분 줄은 건너뛴다. 구분 줄에 커서가 있으면 앞으로는 첫 본문 행, 뒤로는 머리글 마지막 칸.
pub fn tab(lines: &[&str], line: usize, byte: usize, forward: bool) -> Nav {
    let n = lines.len();
    if n < 2 || line >= n {
        return Nav::Stay;
    }
    let first_in = |l: usize| {
        let r = parse_row(lines[l]);
        r.cells
            .first()
            .map_or(r.content, |c| cell_caret(lines[l], c))
    };
    let last_in = |l: usize| {
        let r = parse_row(lines[l]);
        r.cells
            .last()
            .map_or(r.content, |c| cell_caret(lines[l], c))
    };
    let (next_row, prev_row) = if line == 1 {
        (data_rows(n).find(|&l| l >= 2), Some(0))
    } else {
        (
            data_rows(n).find(|&l| l > line),
            data_rows(n).rev().find(|&l| l < line),
        )
    };
    if line != 1 {
        let row = parse_row(lines[line]);
        let c = cell_at(&row, byte);
        if forward && c + 1 < row.cells.len() {
            return Nav::To(line, cell_caret(lines[line], &row.cells[c + 1]));
        }
        if !forward && c > 0 {
            return Nav::To(line, cell_caret(lines[line], &row.cells[c - 1]));
        }
    }
    match (forward, next_row, prev_row) {
        (true, Some(l), _) => Nav::To(l, first_in(l)),
        (true, None, _) => Nav::NewRow,
        (false, _, Some(l)) => Nav::To(l, last_in(l)),
        (false, _, None) => Nav::Stay,
    }
}

/// 이 모듈로 고칠 수 있는 표인가: 두 줄 이상이고 구분 줄에 칸이 있으며, 첫 줄이 리스트 표지로 시작하지 않는다.
/// 리스트 항목 안 표(`- | a |`)는 줄 첫머리가 리스트 표지라 칸 위치를 이 모듈 규칙으로 셀 수 없다 (그대로 둔다).
pub fn editable(lines: &[&str]) -> bool {
    let Some(first) = lines.first() else {
        return false;
    };
    let rest = &first[parse_row(first).content..];
    let b = rest.as_bytes();
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    let marker = match b.first() {
        Some(b'-' | b'*' | b'+') => Some(1),
        _ if (1..=9).contains(&digits) && matches!(b.get(digits), Some(b'.' | b')')) => {
            Some(digits + 1)
        }
        _ => None,
    };
    let list = marker.is_some_and(|m| matches!(b.get(m), None | Some(b' ' | b'\t')));
    lines.len() >= 2 && columns(lines) > 0 && !list
}

/// 열 수 = 구분 줄의 칸 수 (GFM: 머리글 칸 수와 같아야 표다).
pub fn columns(lines: &[&str]) -> usize {
    lines.get(1).map_or(0, |l| parse_row(l).cells.len())
}

/// 새 빈 행 원문: 기준 행의 접두 + `|  |  |…`.
fn new_row(lines: &[&str], reference: usize) -> (String, usize) {
    let r = lines[reference];
    let prefix = &r[..parse_row(r).content];
    let cols = columns(lines).max(1);
    (
        format!("{prefix}|{}", format!("{EMPTY_CELL}|").repeat(cols)),
        prefix.len() + 1 + EMPTY_CELL.len().min(1),
    )
}

/// 행 넣기. `below`면 커서 행 아래, 아니면 위. 머리글·구분 줄 아래는 첫 본문 행 자리이고, 머리글 위에는 넣지 않는다 (`None`).
/// 새 행은 빈 칸을 열 수만큼 갖고 커서는 그 첫 칸.
pub fn insert_row(lines: &[&str], line: usize, below: bool) -> Option<Plan> {
    if lines.len() < 2 || line >= lines.len() || columns(lines) == 0 {
        return None;
    }
    let at = match (line, below) {
        (0 | 1, true) => 2,
        (0 | 1, false) => return None,
        (l, true) => l + 1,
        (l, false) => l,
    };
    let reference = if line == 1 { 0 } else { line };
    let (text, caret) = new_row(lines, reference);
    Some(Plan {
        changes: vec![Change::Insert { at, text }],
        cursor: (at, caret),
    })
}

/// 마지막 행 뒤에 행 하나 (마지막 칸에서 Tab, [`Nav::NewRow`]).
pub fn append_row(lines: &[&str]) -> Option<Plan> {
    insert_row(lines, lines.len().checked_sub(1)?, true)
}

/// 행 지우기. 머리글과 구분 줄은 지우지 않는다 (`None`). 커서는 같은 열, 지운 자리로 올라온 행(없으면 위 행).
pub fn delete_row(lines: &[&str], line: usize, byte: usize) -> Option<Plan> {
    if line < 2 || line >= lines.len() {
        return None;
    }
    let c = cell_at(&parse_row(lines[line]), byte);
    let (old, new) = if line + 1 < lines.len() {
        (line + 1, line)
    } else if line > 2 {
        (line - 1, line - 1)
    } else {
        (0, 0)
    };
    let row = parse_row(lines[old]);
    let caret = row
        .cells
        .get(c.min(row.cells.len().saturating_sub(1)))
        .map_or(row.content, |cell| cell_caret(lines[old], cell));
    Some(Plan {
        changes: vec![Change::Delete { line }],
        cursor: (new, caret),
    })
}

/// Enter: 커서 행 아래에 새 행 (머리글·구분 줄이면 첫 본문 행). 마지막 행이 비어 있으면(모든 칸이 공백뿐) 그 행의 내용을
/// 지워 빈 줄(표 끝)로 만들고 그 아래 새 줄에 커서를 둔다: 표가 끝나고 다음 글을 쓸 수 있다 (리스트의 빈 항목 Enter와 같은 생각, EDIT-7).
/// 빈 줄을 두는 까닭: 표 바로 다음 줄에 친 글은 표 행이 된다 (GFM, D28). 접두(`> `·들여쓰기)는 두 줄 모두 남긴다. 머리글 줄 맨 앞(`byte`가 내용 시작 이하)이면 `None`: 보통 줄바꿈으로 표를 아래로 민다
/// (표 위에 글을 쓰려고 줄을 띄울 때).
pub fn enter(lines: &[&str], line: usize, byte: usize) -> Option<Plan> {
    if line == 0 && byte <= parse_row(lines.first()?).content {
        return None;
    }
    if line >= 2 && line + 1 == lines.len() {
        let row = parse_row(lines[line]);
        let l = lines[line];
        if l[row.content..].trim_matches([' ', '\t', '|']).is_empty()
            && row.cells.iter().all(|c| l[c.clone()].trim().is_empty())
        {
            let prefix = &l[..row.content];
            return Some(Plan {
                changes: vec![
                    Change::Edit {
                        line,
                        range: row.content..l.len(),
                        text: String::new(),
                    },
                    Change::Insert {
                        at: line + 1,
                        text: prefix.to_string(),
                    },
                ],
                cursor: (line + 1, row.content),
            });
        }
    }
    insert_row(lines, line, true)
}

/// 바꾸기 전후 줄의 다른 부분만 [`Change::Edit`]로 (앞뒤 같은 바이트는 그대로 둔다). 글자 경계에서 자른다.
fn diff_line(line: usize, old: &str, new: &str) -> Option<Change> {
    if old == new {
        return None;
    }
    let mut p = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(p) || !new.is_char_boundary(p) {
        p -= 1;
    }
    let max_s = old.len().min(new.len()) - p;
    let mut s = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max_s)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - s) || !new.is_char_boundary(new.len() - s) {
        s -= 1;
    }
    Some(Change::Edit {
        line,
        range: p..old.len() - s,
        text: new[p..new.len() - s].to_string(),
    })
}

/// 줄마다 새 글로 바꾸는 계획 (열 넣기·지우기: 줄 수는 그대로).
fn line_plan(lines: &[&str], new: &[String], cursor: (usize, usize)) -> Plan {
    Plan {
        changes: lines
            .iter()
            .zip(new)
            .enumerate()
            .filter_map(|(i, (o, n))| diff_line(i, o, n))
            .collect(),
        cursor,
    }
}

/// 커서가 머무를 행: 구분 줄이면 머리글 (열 이름을 바로 칠 수 있게).
fn caret_row(line: usize) -> usize {
    if line == 1 { 0 } else { line }
}

/// 열 넣기. `right`면 커서 칸 오른쪽, 아니면 왼쪽. 줄마다 그 자리에 빈 칸(구분 줄은 ` --- `)을 넣는다.
/// 그 자리까지 칸이 모자란 본문 행(뒤 칸을 생략한 행)은 그대로 둔다: 생략한 칸은 빈 칸으로 보이므로 다른 칸이 밀리지 않는다.
/// 여는 파이프가 없는 행의 맨 앞, 닫는 파이프가 없는 행의 맨 뒤에 넣으면 그 파이프를 더한다 (공백만으로는 칸이 되지 않는다).
/// 커서는 커서 행(구분 줄이면 머리글)의 새 칸.
pub fn insert_col(lines: &[&str], line: usize, byte: usize, right: bool) -> Option<Plan> {
    if lines.len() < 2 || line >= lines.len() || columns(lines) == 0 {
        return None;
    }
    let cur = parse_row(lines[line]);
    if cur.cells.is_empty() {
        return None;
    }
    let k = cell_at(&cur, byte) + usize::from(right);
    let new: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let row = parse_row(l);
            let cell = if i == 1 { DELIM_CELL } else { EMPTY_CELL };
            let n = row.cells.len();
            if n < k || n == 0 {
                return (*l).to_string();
            }
            let (at, text) = if k < n {
                if k == 0 && !row.lead {
                    (row.content, format!("|{cell}|"))
                } else {
                    (row.cells[k].start, format!("{cell}|"))
                }
            } else if row.trail {
                (row.cells[n - 1].end + 1, format!("{cell}|"))
            } else {
                let sp = if l.ends_with([' ', '\t']) { "" } else { " " };
                (l.len(), format!("{sp}|{cell}|"))
            };
            format!("{}{text}{}", &l[..at], &l[at..])
        })
        .collect();
    let r = caret_row(line);
    let row = parse_row(&new[r]);
    let caret = row
        .cells
        .get(k)
        .map_or(row.content, |c| cell_caret(&new[r], c));
    Some(line_plan(lines, &new, (r, caret)))
}

/// 열 지우기. 줄마다 그 칸과 칸 하나를 나누는 파이프를 지운다. 열이 하나뿐이면 지우지 않는다 (`None`).
/// 지운 뒤 파이프가 하나도 남지 않는 줄(여닫는 파이프 없는 두 열 표)은 `| … |`로 감싼다: 파이프 없는 줄은 표 행이 아니고,
/// 파이프 없는 `---`는 구분 줄이 아니라 제목 밑줄이 된다. 커서는 같은 자리 칸(마지막 열을 지웠으면 왼쪽 칸).
pub fn delete_col(lines: &[&str], line: usize, byte: usize) -> Option<Plan> {
    if lines.len() < 2 || line >= lines.len() || columns(lines) < 2 {
        return None;
    }
    let cur = parse_row(lines[line]);
    if cur.cells.is_empty() {
        return None;
    }
    let c = cell_at(&cur, byte);
    let new: Vec<String> = lines
        .iter()
        .map(|l| {
            let row = parse_row(l);
            let n = row.cells.len();
            if c >= n {
                return (*l).to_string();
            }
            let cell = &row.cells[c];
            let cut = if c + 1 < n || row.trail {
                cell.start..cell.end + 1
            } else {
                // 닫는 파이프 없는 마지막 칸: 앞 파이프와 함께 (c > 0. c = 0이면 칸이 하나뿐인 행).
                cell.start.saturating_sub(usize::from(c > 0 || row.lead))..cell.end
            };
            let out = format!("{}{}", &l[..cut.start], &l[cut.end..]);
            let left = parse_row(&out).cells.len();
            if left > 0 && left + 1 == n && has_pipe(&out[row.content..]) {
                return out;
            }
            // 파이프가 남지 않았다: `| 남은 글 |`로 감싼다 (남은 글이 없으면 빈 칸 하나).
            let rest = out[row.content..].trim_matches([' ', '\t', '|']);
            if rest.is_empty() {
                format!("{}|{EMPTY_CELL}|", &l[..row.content])
            } else {
                format!("{}| {rest} |", &l[..row.content])
            }
        })
        .collect();
    let r = caret_row(line);
    let row = parse_row(&new[r]);
    let caret = row
        .cells
        .get(c.min(row.cells.len().saturating_sub(1)))
        .map_or(row.content, |cell| cell_caret(&new[r], cell));
    Some(line_plan(lines, &new, (r, caret)))
}

/// 이스케이프되지 않은 `|`가 있는가.
fn has_pipe(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'|' => return true,
            _ => i += 1,
        }
    }
    false
}

// ---- 격자 편집 (TBL-5, D66) -------------------------------------------------
//
// 표는 커서가 안에 있어도 격자로 보이고, 커서는 칸 글자 안에만 머문다. 버퍼 커서는 여전히 원문(숨긴 표 줄) 위에 있으므로,
// 아래 규칙은 "원문 위치"로 말한다: 칸 안 범위([`cell_span`]), 엉뚱한 자리(파이프·여백·구분 줄)의 커서를 칸으로 맞추기([`snap`]),
// 화살표 이동([`step`]), 칸 경계에서 멈추는 지우기([`erase`]), 칸에 넣을 글([`cell_text`]: `|` 이스케이프).

/// 칸 안에서 커서가 머물 수 있는 범위: 앞뒤 공백·탭을 뺀 글자. 빈 칸이면 [`cell_caret`] 한 점 (`|  |`의 가운데).
pub fn cell_span(line: &str, cell: &Range<usize>) -> Range<usize> {
    let s = &line[cell.clone()];
    let lead = s.len() - s.trim_start_matches([' ', '\t']).len();
    let t = s.trim_matches([' ', '\t']);
    if t.is_empty() {
        let c = cell_caret(line, cell);
        c..c
    } else {
        cell.start + lead..cell.start + lead + t.len()
    }
}

/// 칸 안쪽: 칸(파이프 사이)에서 양 끝 여백을 한 칸씩 뺀 곳 (`| a |`의 `a`, `|  |`의 가운데 한 점). 그보다 안쪽 공백은
/// 사용자가 친 것일 수 있다 ([`cell_span_at`]).
fn inner(line: &str, cell: &Range<usize>) -> Range<usize> {
    let b = line.as_bytes();
    let (mut s, mut e) = (cell.start, cell.end);
    if s < e && matches!(b[s], b' ' | b'\t') {
        s += 1;
    }
    if s < e && matches!(b[e - 1], b' ' | b'\t') {
        e -= 1;
    }
    s..e
}

/// 커서가 `byte`에 있을 때의 칸 안 범위: [`cell_span`]에, 커서가 칸 안쪽(파이프 옆 여백 한 칸씩을 뺀 곳) 앞뒤 공백 위에 있으면 그 자리까지 더한다.
/// 단어 뒤에 공백을 친 바로 뒤(`| New  |`), 단어를 지운 뒤(`| Chrome  |`)의 커서가 글자 끝으로 끌려가지 않게 (끌려가면 다음
/// 글자가 공백 앞에 붙는다). 여는·닫는 파이프 옆 여백 한 칸은 칸 밖이다.
pub fn cell_span_at(line: &str, cell: &Range<usize>, byte: usize) -> Range<usize> {
    let span = cell_span(line, cell);
    let inn = inner(line, cell);
    if inn.start <= byte && byte <= inn.end {
        span.start.min(byte)..span.end.max(byte)
    } else {
        span
    }
}

/// 격자에서 커서가 든 칸 ([`grid_cell`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridCell {
    /// 표 기준 줄 (구분 줄이 아닌 행).
    pub line: usize,
    /// 칸 번호 (격자 열).
    pub cell: usize,
    /// 칸 안 범위 ([`cell_span`]).
    pub span: Range<usize>,
}

/// 줄 `line`의 칸 `cell`의 칸 안 범위. 격자 열 수(구분 줄 칸 수)를 넘는 칸은 격자에 보이지 않으므로 마지막 열로 줄인다.
fn span_of(lines: &[&str], line: usize, cell: usize) -> Option<(usize, Range<usize>)> {
    let row = parse_row(lines.get(line)?);
    let n = row.cells.len().min(columns(lines));
    let c = cell.min(n.checked_sub(1)?);
    Some((c, cell_span(lines[line], &row.cells[c])))
}

/// 표 기준 줄 `rel`, 바이트 `byte`의 커서가 격자에서 든 칸. 구분 줄이면 머리글의 같은 자리 칸, 격자 열 수를 넘는 칸(GFM이
/// 버리는 칸)이면 마지막 열. 칸이 없는 줄이면 `None`.
pub fn grid_cell(lines: &[&str], rel: usize, byte: usize) -> Option<GridCell> {
    if columns(lines) == 0 || rel >= lines.len() {
        return None;
    }
    let row = parse_row(lines[rel]);
    let at = cell_at(&row, byte);
    let line = if rel == 1 { 0 } else { rel };
    let (cell, mut span) = span_of(lines, line, at)?;
    // 커서가 든 그 칸이면 사용자가 친 앞뒤 공백 위 커서도 칸 안이다 (구분 줄·격자 밖 칸은 아님).
    if rel != 1 && cell == at {
        span = cell_span_at(lines[rel], &row.cells[at], byte);
    }
    Some(GridCell { line, cell, span })
}

/// 커서를 칸 안으로 맞춘 자리 (표 기준 줄, 바이트). 이미 칸 안이면 그대로. 구분 줄이면 머리글 같은 자리 칸의 글자 끝.
pub fn snap(lines: &[&str], rel: usize, byte: usize) -> Option<(usize, usize)> {
    let g = grid_cell(lines, rel, byte)?;
    if rel == 1 {
        return Some((g.line, g.span.end));
    }
    Some((g.line, byte.clamp(g.span.start, g.span.end)))
}

/// 첫 머리글 칸 글자 맨 앞인가 (선택 없이). 격자에서는 줄 맨 앞에 커서를 둘 수 없으므로, 문서 맨 위 표에서 이 자리의
/// `Enter`가 표 위에 빈 줄을 넣는다 (TBL-7: 표 위에 글을 쓰려고 줄을 띄울 때, D66).
pub fn at_first_cell_start(lines: &[&str], rel: usize, byte: usize) -> bool {
    rel == 0 && span_of(lines, 0, 0).is_some_and(|(_, span)| byte <= span.start)
}

/// 격자 안 커서 이동 키 ([`step`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    WordLeft,
    WordRight,
}

/// 커서 이동 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Go {
    /// 표 안 그 자리 (표 기준 줄, 바이트).
    To(usize, usize),
    /// 표 위로 나간다 (표 바로 위 줄 끝).
    Above,
    /// 표 아래로 나간다 (표 바로 아래 줄 처음).
    Below,
}

/// 앞·뒤 행 (구분 줄은 건너뜀).
fn row_before(line: usize) -> Option<usize> {
    match line {
        0 | 1 => None,
        2 => Some(0),
        l => Some(l - 1),
    }
}

fn row_after(lines: &[&str], line: usize) -> Option<usize> {
    let next = if line == 0 { 2 } else { line + 1 };
    (next < lines.len()).then_some(next)
}

/// 칸 안 글자 수만큼 나아간 자리 (칸 끝을 넘지 않음).
fn advance(line: &str, span: &Range<usize>, chars: usize) -> usize {
    line[span.clone()]
        .char_indices()
        .nth(chars)
        .map_or(span.end, |(i, _)| span.start + i)
}

fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// 칸 안 단어 경계: 뒤로(`back`)는 공백을 건너고 단어 처음까지, 앞으로는 공백을 건너고 단어 끝까지 (GTK `Ctrl+←/→`처럼).
fn word_edge(line: &str, span: &Range<usize>, byte: usize, back: bool) -> usize {
    if back {
        let s = &line[span.start..byte];
        let t = s.trim_end_matches(is_space);
        let w = t.trim_end_matches(|c: char| !is_space(c));
        span.start + w.len()
    } else {
        let s = &line[byte..span.end];
        let t = s.trim_start_matches(is_space);
        let w = t.trim_start_matches(|c: char| !is_space(c));
        span.end - w.len()
    }
}

/// 격자 안 커서 이동. `←`·`→`는 칸 글자 처음·끝에서 앞·뒤 칸(행 끝이면 앞·뒤 행)으로 넘어가고, 표 처음·끝에서는 표 밖으로
/// ([`Go::Above`]·[`Go::Below`]). `↑`·`↓`는 같은 열의 위·아래 행, 칸 안 글자 자리(글자 수)를 지키되 그 칸 글자 끝을 넘지 않는다.
/// 행에 그 열 칸이 없으면(뒤 칸을 생략한 행) 그 행의 마지막 칸. `Home`·`End`는 칸 글자 처음·끝.
pub fn step(lines: &[&str], rel: usize, byte: usize, mv: Move) -> Option<Go> {
    let g = grid_cell(lines, rel, byte)?;
    let text = lines[g.line];
    let b = if rel == 1 {
        g.span.end
    } else {
        byte.clamp(g.span.start, g.span.end)
    };
    let to = |l: usize, x: usize| Some(Go::To(l, x));
    let cell_end = |l: usize, c: usize| span_of(lines, l, c).map(|(_, s)| s.end);
    let cell_start = |l: usize, c: usize| span_of(lines, l, c).map(|(_, s)| s.start);
    let last_cell = |l: usize| {
        parse_row(lines[l])
            .cells
            .len()
            .min(columns(lines))
            .saturating_sub(1)
    };
    let prev = || match (g.cell, row_before(g.line)) {
        (c, _) if c > 0 => to(g.line, cell_end(g.line, c - 1)?),
        (_, Some(l)) => to(l, cell_end(l, last_cell(l))?),
        (_, None) => Some(Go::Above),
    };
    let next = || match row_after(lines, g.line) {
        _ if g.cell < last_cell(g.line) => to(g.line, cell_start(g.line, g.cell + 1)?),
        Some(l) => to(l, cell_start(l, 0)?),
        None => Some(Go::Below),
    };
    let vertical = |target: Option<usize>, out: Go| match target {
        Some(l) => {
            let chars = text[g.span.start..b].chars().count();
            let (_, span) = span_of(lines, l, g.cell)?;
            to(l, advance(lines[l], &span, chars))
        }
        None => Some(out),
    };
    match mv {
        Move::Left if b > g.span.start => {
            let c = text[..b].chars().next_back().map_or(1, char::len_utf8);
            to(g.line, b - c)
        }
        Move::Left => prev(),
        Move::Right if b < g.span.end => {
            let c = text[b..].chars().next().map_or(1, char::len_utf8);
            to(g.line, b + c)
        }
        Move::Right => next(),
        Move::WordLeft if b > g.span.start => to(g.line, word_edge(text, &g.span, b, true)),
        Move::WordLeft => prev(),
        Move::WordRight if b < g.span.end => to(g.line, word_edge(text, &g.span, b, false)),
        Move::WordRight => next(),
        Move::Home => to(g.line, g.span.start),
        Move::End => to(g.line, g.span.end),
        Move::Up => vertical(row_before(g.line), Go::Above),
        Move::Down => vertical(row_after(lines, g.line), Go::Below),
    }
}

/// `Shift`을 누른 이동(선택 늘이기): 칸을 넘지 않는다. [`step`]이 다른 칸·표 밖으로 가면 이 칸 글자 처음(뒤쪽 이동)·끝(앞쪽 이동).
pub fn extend(lines: &[&str], rel: usize, byte: usize, mv: Move) -> Option<(usize, usize)> {
    let g = grid_cell(lines, rel, byte)?;
    let back = matches!(mv, Move::Left | Move::Up | Move::Home | Move::WordLeft);
    let edge = if back { g.span.start } else { g.span.end };
    Some(match step(lines, rel, byte, mv)? {
        Go::To(l, x) if l == g.line && (g.span.start..=g.span.end).contains(&x) => (l, x),
        _ => (g.line, edge),
    })
}

/// 마우스로 끌어 고른 선택의 움직이는 끝: 누른 자리(`from`)의 칸을 넘지 않는다. 다른 칸·행으로 끌면 그쪽 칸 글자 끝·처음.
/// 결과는 (표 기준 줄, 바이트). `from`이 칸 밖이면 `None`.
pub fn drag_to(lines: &[&str], from: (usize, usize), to: (usize, usize)) -> Option<(usize, usize)> {
    let g = grid_cell(lines, from.0, from.1)?;
    let same = grid_cell(lines, to.0, to.1).is_some_and(|t| (t.line, t.cell) == (g.line, g.cell));
    Some(if same {
        (g.line, to.1.clamp(g.span.start, g.span.end))
    } else if (to.0, to.1) > (from.0, from.1) {
        (g.line, g.span.end)
    } else {
        (g.line, g.span.start)
    })
}

/// 두 번 누르기: 칸 안 그 자리 단어 (공백으로 나눈 것). 세 번 누르기(`whole`): 칸 글자 전체. (표 기준 줄, 바이트 범위).
pub fn select_at(
    lines: &[&str],
    rel: usize,
    byte: usize,
    whole: bool,
) -> Option<(usize, Range<usize>)> {
    let g = grid_cell(lines, rel, byte)?;
    if whole {
        return span_of(lines, g.line, g.cell).map(|(_, span)| (g.line, span));
    }
    let text = lines[g.line];
    let b = byte.clamp(g.span.start, g.span.end);
    let start = g.span.start
        + text[g.span.start..b]
            .trim_end_matches(|c: char| !is_space(c))
            .len();
    let end = b + text[b..g.span.end].len()
        - text[b..g.span.end]
            .trim_start_matches(|c: char| !is_space(c))
            .len();
    Some((g.line, start..end))
}

/// 지우기 키가 지울 범위 (줄 안 바이트, 선택이 없을 때). 칸 경계를 넘지 않는다: 칸 글자 처음에서 `Backspace`(`back`),
/// 끝에서 `Delete`는 `None`(아무것도 지우지 않음 — 파이프를 지워 칸이 합쳐지지 않게). `word`면 단어 하나 (`Ctrl`).
pub fn erase(
    lines: &[&str],
    rel: usize,
    byte: usize,
    back: bool,
    word: bool,
) -> Option<Range<usize>> {
    if rel == 1 {
        return None;
    }
    let g = grid_cell(lines, rel, byte)?;
    let text = lines[g.line];
    let b = byte.clamp(g.span.start, g.span.end);
    match (back, word) {
        (true, _) if b <= g.span.start => None,
        (false, _) if b >= g.span.end => None,
        (true, true) => Some(word_edge(text, &g.span, b, true)..b),
        (false, true) => Some(b..word_edge(text, &g.span, b, false)),
        (true, false) => Some(b - text[..b].chars().next_back().map_or(1, char::len_utf8)..b),
        (false, false) => Some(b..b + text[b..].chars().next().map_or(1, char::len_utf8)),
    }
}

/// 칸에 넣을 글 (입력·붙여넣기): 이스케이프되지 않은 `|`는 `\|`로(칸이 나뉘지 않게), 줄바꿈·탭은 공백 하나로, 끝의 줄바꿈은 뗀다
/// (표 행은 한 줄이다). `before`는 넣을 자리 앞의 줄 글: 홀수 개 `\` 뒤의 `|`는 이미 글자다.
pub fn cell_text(before: &str, text: &str) -> String {
    let mut escaped = before.bytes().rev().take_while(|&c| c == b'\\').count() % 2 == 1;
    let t = text.trim_end_matches(['\r', '\n']).replace("\r\n", "\n");
    let mut out = String::with_capacity(t.len() + 2);
    for c in t.chars() {
        match c {
            '|' if !escaped => out.push_str("\\|"),
            '\n' | '\r' | '\t' => out.push(' '),
            _ => out.push(c),
        }
        escaped = c == '\\' && !escaped;
    }
    out
}

/// 계획을 줄 목록에 적용한 결과 (시험과 문서용; GTK 계층은 버퍼에 바로 적용한다).
pub fn apply(lines: &[&str], plan: &Plan) -> Vec<String> {
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    for ch in plan.changes.iter().rev() {
        match ch {
            Change::Edit { line, range, text } => out[*line].replace_range(range.clone(), text),
            Change::Insert { at, text } => out.insert(*at, text.clone()),
            Change::Delete { line } => {
                out.remove(*line);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::FileMode;
    use crate::preview::{UnitKind, analyze};

    /// 문서 `text`의 `line`번째 줄이 표라면 (줄 범위, 열 수, 행 수(머리글 포함)).
    fn table_shape(text: &str, line: usize) -> Option<(Range<usize>, usize, usize)> {
        let a = analyze(text, FileMode::Markdown);
        let u = a.unit_of(line)?;
        if u.kind != UnitKind::Table {
            return None;
        }
        let t = a.table(u)?;
        Some((u.lines.clone(), t.columns(), t.rows.len()))
    }

    fn run(lines: &[&str], plan: Option<Plan>) -> (Vec<String>, (usize, usize)) {
        let p = plan.expect("계획");
        (apply(lines, &p), p.cursor)
    }

    /// 커서 자리 표시: `^`를 넣은 줄.
    fn mark(lines: &[String], (l, b): (usize, usize)) -> String {
        let mut s = lines[l].clone();
        s.insert(b, '^');
        s
    }

    #[test]
    fn empty_table_shape() {
        let t = empty_table(3, 2, "\n");
        assert_eq!(t, "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |");
        assert_eq!(&t[..2], "| ");
        // GFM 표로 읽히고, 빈 머리글이어도 열 3개·행 3개(머리글 포함).
        assert_eq!(table_shape(&t, 0), Some((0..4, 3, 3)));
        assert_eq!(empty_table(1, 1, "\r\n"), "|  |\r\n| --- |\r\n|  |");
        assert_eq!(table_shape(&empty_table(1, 1, "\n"), 2), Some((0..3, 1, 2)));
        // 0은 1로.
        assert_eq!(empty_table(0, 0, "\n"), "|  |\n| --- |");
    }

    #[test]
    fn insertion_rules() {
        let t = empty_table(2, 1, "\n");
        // 빈 줄: 그 자리. 위아래가 비었으면 빈 줄을 더하지 않는다.
        let i = insertion("", Some(""), Some(""), &t, "\n");
        assert_eq!(
            (i.replace.clone(), i.text.as_str(), i.cursor),
            (0..0, t.as_str(), 2)
        );
        let i = insertion("", None, None, &t, "\n");
        assert_eq!(i.text, t, "빈 문서");
        // 줄바꿈으로 끝나는 문서의 마지막 빈 줄: 표 뒤에 줄바꿈을 남긴다.
        let i = insertion("", Some("문단"), None, &t, "\r\n");
        assert_eq!(i.text, format!("\r\n{t}\r\n"));
        let i = insertion("", Some(""), None, &t, "\n");
        assert_eq!(i.text, format!("{t}\n"));
        // 빈 줄인데 위가 글: 앞에 빈 줄. 아래가 글: 뒤에 빈 줄.
        let i = insertion("  ", Some("문단"), Some("다음"), &t, "\n");
        assert_eq!(i.replace, 0..2);
        assert_eq!(i.text, format!("\n{t}\n"));
        assert_eq!(&i.text[i.cursor - 2..i.cursor], "| ");
        // 글이 있는 줄: 줄 끝 뒤에 빈 줄 하나 두고.
        let i = insertion("앞 글", None, Some(""), &t, "\n");
        assert_eq!(i.replace, "앞 글".len().."앞 글".len());
        assert_eq!(i.text, format!("\n\n{t}"));
        assert_eq!(&i.text[i.cursor - 2..i.cursor], "| ");
        let i = insertion("앞 글", None, Some("뒤 글"), &t, "\r\n");
        assert_eq!(i.text, format!("\r\n\r\n{t}\r\n"));
        assert_eq!(i.cursor, 6);
        // 문서에 넣으면 표가 되고 앞뒤 글은 표 밖이다.
        let doc = format!(
            "앞 글{}\n뒤 글",
            insertion("앞 글", None, Some("뒤 글"), &t, "\n").text
        );
        assert_eq!(table_shape(&doc, 2), Some((2..5, 2, 2)));
        assert_eq!(table_shape(&doc, 0), None);
        assert_eq!(table_shape(&doc, 6), None);
    }

    #[test]
    fn parse_rows() {
        let r = parse_row("| a | bb |");
        assert_eq!(
            (r.content, r.cells.clone(), r.lead, r.trail),
            (0, vec![1..4, 5..9], true, true)
        );
        let r = parse_row("a | b");
        assert_eq!(
            (r.cells.clone(), r.lead, r.trail),
            (vec![0..2, 3..5], false, false)
        );
        let r = parse_row("a | b |  ");
        assert_eq!(
            (r.cells.clone(), r.lead, r.trail),
            (vec![0..2, 3..6], false, true)
        );
        let r = parse_row("| a \\| b | `c|d` |");
        assert_eq!(r.cells, vec![1..9, 10..13, 14..17]);
        let r = parse_row("> | a | b |");
        assert_eq!((r.content, r.cells.clone()), (2, vec![3..6, 7..10]));
        let r = parse_row("  |---|:-:|");
        assert_eq!((r.content, r.cells.clone()), (2, vec![3..6, 7..10]));
        // 파이프 없는 줄(표 뒤에 붙은 글)은 칸 하나.
        let r = parse_row("뒤 글");
        assert_eq!(
            (r.cells.len(), r.cells[0].clone(), r.lead, r.trail),
            (1, 0..7, false, false)
        );
        // 여는 파이프만.
        let r = parse_row("| a");
        assert_eq!(
            (r.cells.len(), r.cells[0].clone(), r.lead, r.trail),
            (1, 1..3, true, false)
        );
        assert_eq!(parse_row("|").cells, Vec::<Range<usize>>::new());
        let r = parse_row("||");
        assert_eq!((r.cells.len(), r.cells[0].clone()), (1, 1..1));
    }

    #[test]
    fn cells_and_carets() {
        let l = "| a | bb |  |";
        let r = parse_row(l);
        assert_eq!(cell_at(&r, 0), 0);
        assert_eq!(cell_at(&r, 4), 0); // 파이프 자리 = 왼쪽 칸 끝
        assert_eq!(cell_at(&r, 5), 1);
        assert_eq!(cell_at(&r, 13), 2); // 닫는 파이프 뒤
        assert_eq!(cell_caret(l, &r.cells[0]), 3); // "a" 뒤
        assert_eq!(cell_caret(l, &r.cells[1]), 8);
        assert_eq!(cell_caret(l, &r.cells[2]), 11); // 빈 칸 가운데
        assert_eq!(cell_caret("||", &(1..1)), 1);
        assert_eq!(cell_caret("|한글  |", &(1..9)), 7);
    }

    #[test]
    fn tab_moves() {
        let lines = ["| a | b |", "|---|---|", "| c | d |", "| e |"];
        assert_eq!(tab(&lines, 0, 2, true), Nav::To(0, 7));
        // 머리글 끝 → 구분 줄을 건너 첫 본문 행.
        assert_eq!(tab(&lines, 0, 7, true), Nav::To(2, 3));
        assert_eq!(tab(&lines, 2, 3, true), Nav::To(2, 7));
        assert_eq!(tab(&lines, 2, 8, true), Nav::To(3, 3));
        // 마지막 행의 마지막 칸(칸이 모자란 행이면 있는 칸까지) → 새 행.
        assert_eq!(tab(&lines, 3, 3, true), Nav::NewRow);
        // 뒤로.
        assert_eq!(tab(&lines, 3, 3, false), Nav::To(2, 7));
        assert_eq!(tab(&lines, 2, 2, false), Nav::To(0, 7));
        assert_eq!(tab(&lines, 0, 7, false), Nav::To(0, 3));
        assert_eq!(tab(&lines, 0, 1, false), Nav::Stay);
        // 구분 줄에서.
        assert_eq!(tab(&lines, 1, 3, true), Nav::To(2, 3));
        assert_eq!(tab(&lines, 1, 3, false), Nav::To(0, 7));
        assert_eq!(tab(&["| a |", "|---|"], 1, 0, true), Nav::NewRow);
    }

    #[test]
    fn rows_insert_delete() {
        let lines = ["| 이름 | 값 |", "| --- | ---: |", "| a | 1 |"];
        let (out, cur) = run(&lines, insert_row(&lines, 2, true));
        assert_eq!(
            out,
            ["| 이름 | 값 |", "| --- | ---: |", "| a | 1 |", "|  |  |"]
        );
        assert_eq!(mark(&out, cur), "| ^ |  |");
        let (out, cur) = run(&lines, insert_row(&lines, 2, false));
        assert_eq!(out[2], "|  |  |");
        assert_eq!(out[3], "| a | 1 |");
        assert_eq!(cur, (2, 2));
        // 머리글·구분 줄 아래 = 첫 본문 행. 위에는 넣지 않는다.
        let (out, cur) = run(&lines, insert_row(&lines, 0, true));
        assert_eq!((out[2].as_str(), cur), ("|  |  |", (2, 2)));
        assert_eq!(run(&lines, insert_row(&lines, 1, true)).0, out);
        assert_eq!(insert_row(&lines, 0, false), None);
        assert_eq!(insert_row(&lines, 1, false), None);
        // 인용 안 표: 접두를 따른다.
        let q = ["> | a |", "> |---|"];
        let (out, cur) = run(&q, append_row(&q));
        assert_eq!(mark(&out, cur), "> | ^ |");
        // 지우기: 같은 열, 아래 행이 올라온다 / 마지막이면 위 행 / 하나뿐이면 머리글.
        let lines = ["| h1 | h2 |", "|---|---|", "| a | b |", "| c | d |"];
        let (out, cur) = run(&lines, delete_row(&lines, 2, 6));
        assert_eq!(out, ["| h1 | h2 |", "|---|---|", "| c | d |"]);
        assert_eq!(mark(&out, cur), "| c | d^ |");
        let (out, cur) = run(&lines, delete_row(&lines, 3, 2));
        assert_eq!(mark(&out, cur), "| a^ | b |");
        let one = ["| h |", "|---|", "| a |"];
        let (out, cur) = run(&one, delete_row(&one, 2, 2));
        assert_eq!(mark(&out, cur), "| h^ |");
        assert_eq!(delete_row(&lines, 0, 2), None);
        assert_eq!(delete_row(&lines, 1, 2), None);
        // 지운 뒤에도 표.
        let doc = out.join("\n");
        assert_eq!(table_shape(&doc, 0).map(|s| (s.1, s.2)), Some((1, 1)));
    }

    #[test]
    fn enter_rules() {
        let lines = ["| a | b |", "|---|---|", "| c | d |"];
        let (out, cur) = run(&lines, enter(&lines, 2, 3));
        assert_eq!(mark(&out, cur), "| ^ |  |");
        let (out, cur) = run(&lines, enter(&lines, 0, 3));
        assert_eq!((out.len(), cur), (4, (2, 2)));
        // 머리글 맨 앞: 보통 줄바꿈 (표를 아래로 민다).
        assert_eq!(enter(&lines, 0, 0), None);
        assert_eq!(enter(&["  | a |", "  |---|"], 0, 2), None);
        // 마지막 빈 행에서 Enter: 내용을 지워 빈 줄 (표 끝), 그 아래 새 줄에 커서. 접두는 남김.
        let lines = ["| a | b |", "|---|---|", "| c | d |", "|  |   |"];
        let (out, cur) = run(&lines, enter(&lines, 3, 0));
        assert_eq!(
            (&out[3..], cur),
            (&["".to_string(), "".to_string()][..], (4, 0))
        );
        let doc = out.join("\n") + "끝";
        assert_eq!(table_shape(&doc, 0).map(|s| s.0), Some(0..3));
        assert_eq!(table_shape(&doc, 4), None, "커서 줄에 친 글은 표 밖");
        let q = ["> | a |", "> |---|", "> |  |"];
        let (out, cur) = run(&q, enter(&q, 2, 4));
        assert_eq!(
            (out[2].as_str(), out[3].as_str(), cur),
            ("> ", "> ", (3, 2))
        );
        // 빈 행이라도 가운데 행이면 새 행을 넣는다.
        let mid = ["| a |", "|---|", "|  |", "| b |"];
        let (out, _) = run(&mid, enter(&mid, 2, 1));
        assert_eq!(out.len(), 5);
        // 머리글만 있는 표의 빈 머리글은 지우지 않는다 (새 행).
        let head = ["|  |", "|---|"];
        assert_eq!(run(&head, enter(&head, 0, 2)).0.len(), 3);
    }

    #[test]
    fn editable_tables() {
        assert!(editable(&["| a |", "|---|"]));
        assert!(editable(&["> a | b", "> --|--"]));
        assert!(editable(&["-a | b", "---|---"]));
        assert!(!editable(&["- | a |", "  |---|"]));
        assert!(!editable(&["1. a | b", "   --|--"]));
        assert!(!editable(&["* a | b", "  --|--"]));
        assert!(!editable(&["| a |"]));
        let doc = "- | a |\n  |---|\n";
        assert!(table_shape(doc, 0).is_some(), "리스트 안 표도 표로 분석됨");
    }

    #[test]
    fn columns_insert() {
        let lines = ["| a | b |", "| :-- | --: |", "| 1 | 2 |", "| 3 |"];
        // 오른쪽: 커서 칸(0) 뒤. 칸이 모자란 행(4번째 줄은 칸 1개)도 그 자리까지는 있으니 넣는다.
        let (out, cur) = run(&lines, insert_col(&lines, 0, 2, true));
        assert_eq!(
            out,
            [
                "| a |  | b |",
                "| :-- | --- | --: |",
                "| 1 |  | 2 |",
                "| 3 |  |"
            ]
        );
        assert_eq!(mark(&out, cur), "| a | ^ | b |");
        // 정렬 표기(`:--`, `--:`)와 다른 칸 바이트는 그대로.
        let p = insert_col(&lines, 0, 2, true).unwrap();
        assert!(
            p.changes
                .iter()
                .all(|c| matches!(c, Change::Edit { range, .. } if range.is_empty()))
        );
        // 왼쪽: 첫 칸 앞.
        let (out, cur) = run(&lines, insert_col(&lines, 2, 3, false));
        assert_eq!(out[0], "|  | a | b |");
        assert_eq!(out[1], "| --- | :-- | --: |");
        assert_eq!(mark(&out, cur), "| ^ | 1 | 2 |");
        // 마지막 열 오른쪽: 칸이 모자란 행(`| 3 |`)은 그대로.
        let (out, cur) = run(&lines, insert_col(&lines, 2, 7, true));
        assert_eq!(out[0], "| a | b |  |");
        assert_eq!(out[1], "| :-- | --: | --- |");
        assert_eq!(out[3], "| 3 |");
        assert_eq!(mark(&out, cur), "| 1 | 2 | ^ |");
        // 구분 줄에서 넣으면 커서는 머리글의 새 칸.
        let (out, cur) = run(&lines, insert_col(&lines, 1, 2, true));
        assert_eq!(mark(&out, cur), "| a | ^ | b |");
        let doc = out.join("\n");
        assert_eq!(table_shape(&doc, 0).map(|s| (s.1, s.2)), Some((3, 3)));
    }

    #[test]
    fn columns_insert_no_pipes() {
        // 여닫는 파이프 없는 표: 맨 앞·맨 뒤에 넣으면 파이프를 더한다.
        let lines = ["a | b", "--- | ---", "1 | 2"];
        let (out, cur) = run(&lines, insert_col(&lines, 2, 0, false));
        assert_eq!(out, ["|  |a | b", "| --- |--- | ---", "|  |1 | 2"]);
        assert_eq!(mark(&out, cur), "| ^ |1 | 2");
        assert_eq!(table_shape(&out.join("\n"), 0).map(|s| s.1), Some(3));
        let (out, cur) = run(&lines, insert_col(&lines, 0, 5, true));
        assert_eq!(out, ["a | b |  |", "--- | --- | --- |", "1 | 2 |  |"]);
        assert_eq!(mark(&out, cur), "a | b | ^ |");
        assert_eq!(table_shape(&out.join("\n"), 0).map(|s| s.1), Some(3));
        // 가운데.
        let (out, _) = run(&lines, insert_col(&lines, 0, 0, true));
        assert_eq!(out, ["a |  | b", "--- | --- | ---", "1 |  | 2"]);
    }

    #[test]
    fn columns_delete() {
        let lines = ["| a | b | c |", "|---|:-:|---|", "| 1 | 2 | 3 |", "| 4 |"];
        let (out, cur) = run(&lines, delete_col(&lines, 0, 6));
        assert_eq!(out, ["| a | c |", "|---|---|", "| 1 | 3 |", "| 4 |"]);
        assert_eq!(mark(&out, cur), "| a | c^ |");
        // 첫 열.
        let (out, cur) = run(&lines, delete_col(&lines, 2, 1));
        // 칸이 하나뿐이던 행은 빈 칸 하나 (`|`만 남기지 않는다).
        assert_eq!(out, ["| b | c |", "|:-:|---|", "| 2 | 3 |", "|  |"]);
        assert_eq!(mark(&out, cur), "| 2^ | 3 |");
        // 마지막 열: 커서는 왼쪽 칸.
        let (out, cur) = run(&lines, delete_col(&lines, 2, 11));
        assert_eq!(out, ["| a | b |", "|---|:-:|", "| 1 | 2 |", "| 4 |"]);
        assert_eq!(mark(&out, cur), "| 1 | 2^ |");
        assert_eq!(
            table_shape(&out.join("\n"), 0).map(|s| (s.1, s.2)),
            Some((2, 3))
        );
        // 열이 하나뿐이면 지우지 않는다.
        assert_eq!(delete_col(&["| a |", "|---|"], 0, 2), None);
    }

    #[test]
    fn columns_delete_keeps_table() {
        // 여닫는 파이프 없는 두 열 표에서 한 열을 지우면 `| … |`로 감싸 표가 남는다 (파이프 없는 `---`는 제목 밑줄).
        let lines = ["a | b", "--- | ---", "1 | 2"];
        let (out, cur) = run(&lines, delete_col(&lines, 0, 5));
        assert_eq!(out, ["| a |", "| --- |", "| 1 |"]);
        assert_eq!(mark(&out, cur), "| a^ |");
        assert_eq!(
            table_shape(&out.join("\n"), 0).map(|s| (s.1, s.2)),
            Some((1, 2))
        );
        let (out, _) = run(&lines, delete_col(&lines, 0, 0));
        assert_eq!(out, ["| b |", "| --- |", "| 2 |"]);
        assert_eq!(
            table_shape(&out.join("\n"), 0).map(|s| (s.1, s.2)),
            Some((1, 2))
        );
        // 닫는 파이프만 있는 표.
        let lines = ["a | b |", "--- | --- |"];
        let (out, _) = run(&lines, delete_col(&lines, 0, 0));
        assert_eq!(out, [" b |", " --- |"]);
        assert_eq!(table_shape(&out.join("\n"), 0).map(|s| s.1), Some(1));
        // 인용 안.
        let q = ["> | a | b |", "> |---|---|"];
        let (out, cur) = run(&q, delete_col(&q, 0, 4));
        assert_eq!(out, ["> | b |", "> |---|"]);
        assert_eq!(mark(&out, cur), "> | b^ |");
    }

    #[test]
    fn diff_keeps_bytes() {
        // 바뀐 자리만: 한글 사이에서도 글자 경계로 자른다.
        assert_eq!(
            diff_line(0, "| 가 | 나 |", "| 가 |  | 나 |"),
            Some(Change::Edit {
                line: 0,
                range: 8..8,
                text: " | ".into()
            })
        );
        assert_eq!(diff_line(0, "같음", "같음"), None);
        let c = diff_line(0, "|가|", "|각|").unwrap();
        assert_eq!(
            c,
            Change::Edit {
                line: 0,
                range: 1..4,
                text: "각".into()
            }
        );
    }

    /// `^`가 커서 자리인 표 줄들 → (줄들, (줄, 바이트)).
    fn caret(src: &[&str]) -> (Vec<String>, (usize, usize)) {
        let mut at = (0, 0);
        let lines = src
            .iter()
            .enumerate()
            .map(|(i, l)| match l.find('^') {
                Some(b) => {
                    at = (i, b);
                    l.replacen('^', "", 1)
                }
                None => (*l).to_string(),
            })
            .collect();
        (lines, at)
    }

    fn refs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }

    /// 이동 결과를 `^` 표시 줄로 (표 밖이면 "위"·"아래").
    fn go(src: &[&str], mv: Move) -> String {
        let (lines, (l, b)) = caret(src);
        match step(&refs(&lines), l, b, mv).expect("칸") {
            Go::To(l, b) => mark(&lines, (l, b)),
            Go::Above => "위".into(),
            Go::Below => "아래".into(),
        }
    }

    const T: [&str; 4] = [
        "| 이름 | 값 |",
        "|---|:-:|",
        "| **굵게** 글 |  |",
        "| x | y |",
    ];

    #[test]
    fn grid_spans_and_snap() {
        let r = parse_row(T[2]);
        assert_eq!(&T[2][cell_span(T[2], &r.cells[0])], "**굵게** 글");
        // 빈 칸은 가운데 한 점.
        let e = cell_span(T[2], &r.cells[1]);
        assert_eq!((e.start, e.len()), (r.cells[1].start + 1, 0));
        let t = T.map(|s| s);
        // 파이프·여백 위 커서는 칸 글자 끝·처음으로.
        assert_eq!(snap(&t, 0, 0), Some((0, 2)), "여는 파이프 → 첫 칸 처음");
        assert_eq!(snap(&t, 0, 1), Some((0, 2)));
        let after = "| 이름".len();
        assert_eq!(
            snap(&t, 0, after + 1),
            Some((0, after)),
            "뒤 여백 → 글자 끝"
        );
        assert_eq!(
            snap(&t, 0, T[0].len()),
            Some((0, T[0].len() - 2)),
            "닫는 파이프 뒤 → 마지막 칸 끝"
        );
        // 구분 줄 → 머리글 같은 자리 칸 끝.
        assert_eq!(snap(&t, 1, 6), Some((0, T[0].len() - 2)));
        // 열 수를 넘는 칸(GFM이 버림)은 마지막 열.
        let extra = ["| a | b |", "|---|---|", "| 1 | 2 | 3 |"];
        assert_eq!(snap(&extra, 2, 11), Some((2, 7)));
        assert_eq!(grid_cell(&extra, 2, 11).map(|g| g.cell), Some(1));
        // 인용 안 표: 접두는 칸이 아니다.
        let q = ["> | a | b |", "> |---|---|"];
        assert_eq!(snap(&q, 0, 0), Some((0, 4)));
        // 첫 머리글 칸 글자 맨 앞 (Enter = 표 위에 빈 줄). 빈 칸은 가운데 한 점이 맨 앞이다.
        assert!(at_first_cell_start(&t, 0, 2));
        assert!(!at_first_cell_start(&t, 0, 3));
        assert!(!at_first_cell_start(&t, 2, 2), "본문 행은 아님");
        assert!(at_first_cell_start(&q, 0, 4));
        let empty = ["|  |  |", "| --- | --- |"];
        assert!(at_first_cell_start(&empty, 0, 2));
        assert!(!at_first_cell_start(&empty, 0, 5), "둘째 칸");
        // 칸이 없는 표(구분 줄이 이상함)는 None.
        assert_eq!(snap(&["| a |"], 0, 2), None);
        assert_eq!(grid_cell(&["|", "|---|"], 0, 0), None);
    }

    #[test]
    fn grid_left_right() {
        // 칸 안은 글자 하나씩 (한글도 글자 단위).
        assert_eq!(go(&["| 이^름 | 값 |", T[1]], Move::Right), "| 이름^ | 값 |");
        assert_eq!(go(&["| 이^름 | 값 |", T[1]], Move::Left), "| ^이름 | 값 |");
        // 칸 끝에서 → 다음 칸 처음, 칸 처음에서 ← 앞 칸 끝.
        assert_eq!(go(&["| 이름^ | 값 |", T[1]], Move::Right), "| 이름 | ^값 |");
        assert_eq!(go(&["| 이름 | ^값 |", T[1]], Move::Left), "| 이름^ | 값 |");
        // 행 끝 → 다음 행 첫 칸 (구분 줄 건너뜀), 행 처음 ← 앞 행 마지막 칸.
        assert_eq!(
            go(&["| 이름 | 값^ |", T[1], "| a | b |"], Move::Right),
            "| ^a | b |"
        );
        assert_eq!(
            go(&["| 이름 | 값 |", T[1], "| ^a | b |"], Move::Left),
            "| 이름 | 값^ |"
        );
        // 빈 칸으로 들어가고 나온다.
        assert_eq!(
            go(&[T[0], T[1], "| **굵게** 글^ |  |"], Move::Right),
            "| **굵게** 글 | ^ |"
        );
        assert_eq!(
            go(&[T[0], T[1], "| a | ^ |", "| x | y |"], Move::Right),
            "| ^x | y |"
        );
        // 표 처음·끝에서는 표 밖으로.
        assert_eq!(go(&["| ^이름 | 값 |", T[1]], Move::Left), "위");
        assert_eq!(go(&[T[0], T[1], "| x | y^ |"], Move::Right), "아래");
        // 여백 위 커서는 먼저 칸 안으로 맞춘 뒤 움직인다.
        assert_eq!(go(&["^| 이름 | 값 |", T[1]], Move::Right), "| 이^름 | 값 |");
        // 칸 처음·끝.
        assert_eq!(
            go(&[T[0], T[1], "| **굵^게** 글 |  |"], Move::Home),
            "| ^**굵게** 글 |  |"
        );
        assert_eq!(
            go(&[T[0], T[1], "| **굵^게** 글 |  |"], Move::End),
            "| **굵게** 글^ |  |"
        );
        // 파이프 없는 줄(표 뒤에 붙은 행)도 칸 하나.
        assert_eq!(
            go(&["| a | b |", "|---|---|", "lazy^ 행"], Move::End),
            "lazy 행^"
        );
    }

    #[test]
    fn grid_up_down() {
        // 같은 열, 칸 안 글자 수를 지킨다.
        assert_eq!(
            go(&["| 이름 | 값 |", T[1], "| abc | d^ef |"], Move::Up),
            "| 이름 | 값^ |"
        );
        assert_eq!(
            go(&["| 이^름 | 값 |", T[1], "| abc | def |"], Move::Down),
            "| a^bc | def |"
        );
        // 짧은 칸이면 그 칸 글자 끝.
        assert_eq!(
            go(&["| 이름 | 값 |", T[1], "| abcdef^ | x |"], Move::Up),
            "| 이름^ | 값 |"
        );
        // 그 열 칸이 없는 행(뒤 칸 생략)은 마지막 칸.
        assert_eq!(
            go(&["| a | b^ |", "|---|---|", "| 1 |"], Move::Down),
            "| 1^ |"
        );
        // 머리글 위, 마지막 행 아래는 표 밖. 구분 줄 위의 커서는 머리글로 여긴다.
        assert_eq!(go(&["| ^a | b |", "|---|---|"], Move::Up), "위");
        assert_eq!(
            go(&["| a | b |", "|---|---|", "| 1^ | 2 |"], Move::Down),
            "아래"
        );
        assert_eq!(
            go(&["| a | b |", "|-^--|---|", "| 1 | 2 |"], Move::Down),
            "| 1^ | 2 |"
        );
    }

    #[test]
    fn grid_words_and_extend() {
        assert_eq!(
            go(&["| 한 둘^ 셋 | x |", "|---|---|"], Move::WordLeft),
            "| 한 ^둘 셋 | x |"
        );
        assert_eq!(
            go(&["| 한 ^둘 셋 | x |", "|---|---|"], Move::WordRight),
            "| 한 둘^ 셋 | x |"
        );
        assert_eq!(
            go(&["| 한 둘 셋^ | x |", "|---|---|"], Move::WordRight),
            "| 한 둘 셋 | ^x |"
        );
        assert_eq!(
            go(&["| 한 둘 셋 | ^x |", "|---|---|"], Move::WordLeft),
            "| 한 둘 셋^ | x |"
        );
        // Shift: 칸을 넘지 않는다.
        let (l, at) = caret(&["| ab^ | x |", "|---|---|", "| 1 | 2 |"]);
        let l = refs(&l);
        assert_eq!(extend(&l, at.0, at.1, Move::Right), Some((0, 4)));
        assert_eq!(extend(&l, at.0, at.1, Move::Left), Some((0, 3)));
        assert_eq!(extend(&l, at.0, at.1, Move::Down), Some((0, 4)));
        assert_eq!(extend(&l, at.0, at.1, Move::Up), Some((0, 2)));
        assert_eq!(extend(&l, at.0, at.1, Move::Home), Some((0, 2)));
        assert_eq!(extend(&l, 0, 2, Move::Left), Some((0, 2)));
    }

    #[test]
    fn grid_typed_spaces() {
        // 단어 뒤에 공백을 친 바로 뒤: 커서는 그 자리 (글자 끝으로 끌려가면 다음 글자가 공백 앞에 붙는다).
        let t = ["| New  | b |", "|---|---|"];
        assert_eq!(
            snap(&t, 0, 6),
            Some((0, 6)),
            "친 공백 뒤 커서는 칸 안 (그대로)"
        );
        assert_eq!(grid_cell(&t, 0, 6).map(|g| g.span), Some(2..6));
        assert_eq!(
            grid_cell(&t, 0, 4).map(|g| g.span),
            Some(2..5),
            "글자 안이면 공백을 빼고"
        );
        assert_eq!(
            step(&t, 0, 6, Move::Right),
            Some(Go::To(0, 9)),
            "→는 다음 칸"
        );
        assert_eq!(step(&t, 0, 6, Move::Left), Some(Go::To(0, 5)));
        assert_eq!(erase(&t, 0, 6, true, false), Some(5..6), "공백 지우기");
        // 닫는 파이프 옆 여백 한 칸 뒤(파이프 앞)는 칸 밖: 글자 끝으로.
        assert_eq!(snap(&t, 0, 7), Some((0, 5)));
        assert_eq!(snap(&["| a |", "|---|"], 0, 4), Some((0, 3)));
        // 빈 칸에 친 공백: 가운데 한 점부터 커서까지.
        let e = ["|   |", "|---|"];
        assert_eq!(grid_cell(&e, 0, 3).map(|g| g.span), Some(2..3));
        assert_eq!(snap(&e, 0, 3), Some((0, 3)));
        // 칸 전체 고르기(세 번 누르기)는 친 공백을 빼고.
        assert_eq!(select_at(&t, 0, 6, true), Some((0, 2..5)));
        // 여는 파이프 옆 여백 위 커서는 글자 처음으로.
        assert_eq!(snap(&t, 0, 1), Some((0, 2)));
    }

    #[test]
    fn grid_erase() {
        let (l, (r, b)) = caret(&["| ab | ^cd |", "|---|---|"]);
        let l = refs(&l);
        // 칸 처음 Backspace, 칸 끝 Delete는 아무것도 지우지 않는다 (파이프 보호).
        assert_eq!(erase(&l, r, b, true, false), None);
        assert_eq!(erase(&l, r, b, false, false), Some(b..b + 1));
        assert_eq!(erase(&l, r, b + 2, false, false), None);
        assert_eq!(erase(&l, r, b + 2, true, false), Some(b + 1..b + 2));
        // 단어 지우기도 칸 안에서.
        let (l, (r, b)) = caret(&["| 한 둘^ | x |", "|---|---|"]);
        let l = refs(&l);
        assert_eq!(erase(&l, r, b, true, true), Some(b - "둘".len()..b));
        assert_eq!(erase(&l, r, b, false, true), None);
        // 빈 칸·구분 줄.
        assert_eq!(erase(&["|  |", "|---|"], 0, 2, true, false), None);
        assert_eq!(erase(&["|  |", "|---|"], 0, 2, false, false), None);
        assert_eq!(erase(&["| a |", "|---|"], 1, 2, true, false), None);
    }

    #[test]
    fn grid_cell_text() {
        assert_eq!(cell_text("| a", "|"), "\\|");
        assert_eq!(cell_text("| a\\", "|"), "|", "이미 \\ 뒤");
        assert_eq!(cell_text("| a\\\\", "|"), "\\|", "\\\\ 뒤는 글자 \\ 다음");
        assert_eq!(cell_text("", "a|b\\|c"), "a\\|b\\|c");
        assert_eq!(cell_text("", "\\\\|"), "\\\\\\|");
        assert_eq!(cell_text("", "줄1\r\n줄2\n\t끝\n"), "줄1 줄2  끝");
        assert_eq!(cell_text("", "그냥"), "그냥");
    }

    #[test]
    fn grid_mouse_selection() {
        let t = ["| 한 둘 | xy |", "|---|---|", "| 1 | 2 |"];
        let b = "| 한 ".len();
        // 같은 칸 안으로 끌면 그 자리, 오른쪽 칸·아래 행으로 끌면 칸 끝, 왼쪽·위로 끌면 칸 처음.
        assert_eq!(drag_to(&t, (0, b), (0, b + 3)), Some((0, b + 3)), "같은 칸");
        assert_eq!(
            drag_to(&t, (0, b), (0, t[0].len() - 3)),
            Some((0, "| 한 둘".len()))
        );
        assert_eq!(drag_to(&t, (0, b), (2, 2)), Some((0, "| 한 둘".len())));
        assert_eq!(drag_to(&t, (0, b), (0, 0)), Some((0, 2)));
        // 단어·칸 전체.
        assert_eq!(
            select_at(&t, 0, b + 3, false),
            Some((0, b.."| 한 둘".len()))
        );
        assert_eq!(select_at(&t, 0, 2, false), Some((0, 2..b - 1)));
        assert_eq!(select_at(&t, 0, b, true), Some((0, 2.."| 한 둘".len())));
        assert_eq!(
            select_at(&t, 1, 3, true),
            Some((0, 2.."| 한 둘".len())),
            "구분 줄 → 머리글"
        );
    }

    #[test]
    fn picker_rules() {
        assert_eq!(pick_view((3, 2)), PICK_VIEW, "처음 크기");
        assert_eq!(pick_view((8, 5)), (9, 6), "가장자리에 닿으면 한 칸 더");
        assert_eq!(pick_view((20, 50)), PICK_VIEW_MAX, "상한");
        assert_eq!(pick_step((3, 2), 1, 0), (4, 2));
        assert_eq!(pick_step((1, 1), -1, -1), (1, 1), "1보다 작아지지 않음");
        assert_eq!(pick_step((20, 50), 1, 1), (20, 50), "상한 COLS·ROWS");
        assert_eq!(pick_at(0, 0), (1, 1), "머리글 줄 → 본문 1행");
        assert_eq!(pick_at(2, 3), (3, 3));
        assert_eq!(pick_at(99, 99), (20, 50));
        assert_eq!(pick_label((3, 2)), "3열 × 머리글 + 2행");
    }
}
