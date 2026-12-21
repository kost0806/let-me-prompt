//! 표 넣기·편집 (TBL-6~8, D64) — GTK와 무관한 순수 모듈.
//!
//! - [`empty_table`]·[`insertion`]: 열(머리글 칸)·행 수로 만든 빈 표 원문과, 커서 줄에 따라 넣을 자리(앞뒤 빈 줄 포함).
//! - [`parse_row`]: 표 줄 하나를 칸으로 나눈다 (줄 앞 접두 `> `·들여쓰기, 여는·닫는 파이프가 있는지).
//! - 표 안 편집: [`tab`](다음·이전 칸), [`enter`](새 행 / 마지막 빈 행이면 표 끝내기), [`insert_row`]·[`delete_row`]·
//!   [`insert_col`]·[`delete_col`]. 결과는 표 첫 줄 기준의 바꾸기 목록([`Change`])과 바꾼 뒤 커서 자리([`Plan`]).
//!
//! 원칙 (INT-5): 사용자가 누른 동작이 바꾸는 자리만 바꾼다. 다른 칸의 글자·공백·정렬 표기는 그대로 둔다
//! (열을 넣고 빼면 줄마다 그 칸 자리만 바뀐다). 위치는 모두 **줄 시작 기준 바이트**이고, 줄 끝 문자는 줄에 넣지 않는다.
//! 표 줄 범위(어느 줄부터 어느 줄까지가 표인가)는 부르는 쪽이 문서 분석(`preview::Analysis::unit_of`)으로 정한다.

use std::ops::Range;

/// 표 삽입 창의 열(머리글 칸) 수 범위.
pub const COLS: Range<usize> = 1..21;
/// 표 삽입 창의 행(머리글 아래 행) 수 범위.
pub const ROWS: Range<usize> = 1..51;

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
}
