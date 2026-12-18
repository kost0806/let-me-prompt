//! 표 (MD-8, TBL-1~3) — GTK와 무관한 순수 모듈.
//!
//! - [`TableBuilder`]: pulldown-cmark 이벤트로 GFM 파이프 표의 **화면용 모델**([`Table`])을 만든다.
//!   셀마다 보일 글자(인라인 기호를 뺀 것)와 글자 → 원문 위치 대응(클릭 → 커서, MD-R6)을 담는다.
//! - [`fit_columns`]·[`Grid`]: 셀 크기(재는 일은 GTK 계층이 Pango로 한다)로 열 너비·행 높이를 정하고,
//!   격자 안 좌표 → (행, 열)을 찾는다. 표가 창보다 넓으면 열을 줄이고 셀 글자를 줄바꿈한다
//!   (EDIT-5: 가로 스크롤 없음).
//! - [`row_segments`]·[`raw_pads`]: 원문 상태 표 줄을 `|`로 나눈 칸과, 칸 너비를 맞추는 데 필요한
//!   여백 (TBL-3 화면 정렬, 텍스트는 바꾸지 않음).
//!
//! 원문은 바꾸지 않는다. 위치는 모두 **줄 시작 기준 바이트**다 (preview.rs와 같은 단위).

use std::hash::{Hash, Hasher};
use std::ops::Range;

use pulldown_cmark::{Alignment, Event, Tag, TagEnd};

/// 열 정렬 (`:---`, `:---:`, `---:`, TBL-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

impl From<Alignment> for Align {
    fn from(a: Alignment) -> Self {
        match a {
            Alignment::None => Align::None,
            Alignment::Left => Align::Left,
            Alignment::Center => Align::Center,
            Alignment::Right => Align::Right,
        }
    }
}

/// 셀 안 글자 모양 (비트 묶음).
pub mod run_style {
    pub const STRONG: u8 = 1;
    pub const EMPH: u8 = 2;
    pub const STRIKE: u8 = 4;
    pub const CODE: u8 = 8;
    pub const LINK: u8 = 16;
}

/// 셀 글자의 한 조각: 보일 글자 `text` 범위(셀 글자 기준 바이트)와 그 원문 위치.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Run {
    pub text: Range<usize>,
    /// 원문 시작 (줄 시작 기준 바이트).
    pub src: u32,
    /// 원문 바이트가 보일 글자와 1:1인가 (이스케이프·엔티티가 없으면 그렇다).
    pub exact: bool,
    pub style: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cell {
    /// 화면에 보일 글자 (`**`·백틱 등 기호 없음).
    pub text: String,
    pub runs: Vec<Run>,
    /// 셀 원문 범위 (줄 시작 기준, 앞뒤 공백 포함, 파이프 제외). 모자라 채운 빈 셀은 줄 끝의 빈 범위.
    pub src: Range<u32>,
}

impl Cell {
    /// 보일 글자의 바이트 위치 → 원문 위치 (줄 시작 기준). 클릭한 글자로 커서를 보낼 때 쓴다 (MD-R6).
    /// 1:1이 아닌 조각(엔티티 등)은 그 조각의 원문 시작으로 간다.
    pub fn source_at(&self, disp: usize) -> u32 {
        let n = self.runs.len();
        for (i, r) in self.runs.iter().enumerate() {
            if disp < r.text.end || (i + 1 == n && disp == r.text.end) {
                if disp <= r.text.start {
                    return r.src;
                }
                let k = (disp - r.text.start) as u32;
                return if r.exact { r.src + k } else { r.src };
            }
        }
        match self.runs.last() {
            // 마지막 조각 뒤 (기호 뒤가 아니라 글자 바로 뒤).
            Some(r) => r.src + if r.exact { r.text.len() as u32 } else { 0 },
            // 빈 셀: 파이프 뒤 공백 하나 뒤 (`|  |`의 가운데), 범위가 비었으면 그 자리.
            None => self.src.start + u32::from(self.src.end > self.src.start),
        }
    }

    /// 원문 범위 `src`(줄 시작 기준 바이트)가 덮는 보일 글자 범위 (찾기 결과를 격자에 칠할 때, EDIT-9).
    /// 기호(`**`, 백틱)만 덮으면 `None`. 1:1이 아닌 조각(엔티티 등)은 원문 시작이 범위 안이면 조각 전체.
    pub fn display_range(&self, src: Range<u32>) -> Option<Range<usize>> {
        let mut out: Option<Range<usize>> = None;
        let mut add = |r: Range<usize>| {
            if r.start < r.end {
                out = Some(match out.take() {
                    Some(o) => o.start.min(r.start)..o.end.max(r.end),
                    None => r,
                });
            }
        };
        for r in &self.runs {
            if r.exact {
                let len = (r.text.end - r.text.start) as u32;
                let (a, b) = (src.start.max(r.src), src.end.min(r.src + len));
                if a < b {
                    add(r.text.start + (a - r.src) as usize..r.text.start + (b - r.src) as usize);
                }
            } else if src.start <= r.src && r.src < src.end {
                add(r.text.clone());
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Row {
    /// 버퍼 줄 번호.
    pub line: usize,
    /// 줄 길이 (줄 끝 문자 제외, 바이트).
    pub len: u32,
    pub cells: Vec<Cell>,
}

/// 표 하나의 화면용 모델. `rows[0]`이 머리글, 구분 줄(`|---|`)은 행이 아니다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub aligns: Vec<Align>,
    pub rows: Vec<Row>,
    /// 표가 걸친 줄 전체 원문(줄 앞 접두 포함)과 줄 기준 위치로 만든 값 ([`TableBuilder::finish`]).
    /// 같으면 줄 기준 바이트 위치도 모두 같다. GTK 계층 배치 캐시의 열쇠.
    pub key: u64,
}

impl Table {
    pub fn columns(&self) -> usize {
        self.aligns.len()
    }

    /// 버퍼 줄 → 행 번호 (구분 줄은 `None`).
    pub fn row_of_line(&self, line: usize) -> Option<usize> {
        self.rows.iter().position(|r| r.line == line)
    }
}

/// 인라인 코드 원문 내용 `raw`(백틱 안)과 파서가 준 글자 `disp`의 대응 조각.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodePiece {
    /// `disp` 안 범위.
    pub disp: Range<usize>,
    /// `raw` 안 시작.
    pub src: usize,
    /// 원문 바이트가 글자와 1:1인가 (`\|` → `|`은 아니다).
    pub exact: bool,
}

/// 표 안 인라인 코드의 원문 ↔ 표시 대응 (MD-R6, TBL-1). GFM은 표 안 코드에서 `\|`를 `|`로 바꾸고,
/// CommonMark는 양쪽이 공백이면 앞뒤 공백 하나씩을 뗀다. 둘 다 반영해 바이트 단위로 맞춰 보고,
/// 맞지 않으면 `None` (호출하는 쪽이 정확하지 않은 조각 하나로 둔다). 조각 경계는 모두 ASCII 자리라
/// 글자 경계다.
pub fn code_pieces(raw: &str, disp: &str) -> Option<Vec<CodePiece>> {
    let strip = raw.len() >= 2
        && raw.starts_with(' ')
        && raw.ends_with(' ')
        && !raw.bytes().all(|c| c == b' ');
    let leads: &[usize] = if strip { &[1, 0] } else { &[0] };
    'lead: for &lead in leads {
        let (rb, db) = (raw.as_bytes(), disp.as_bytes());
        let mut out = Vec::new();
        let (mut i, mut j) = (lead, 0);
        let mut run = (0, lead); // (disp 시작, raw 시작)
        while j < db.len() {
            if rb.get(i) == Some(&db[j]) {
                i += 1;
                j += 1;
            } else if db[j] == b'|' && rb.get(i) == Some(&b'\\') && rb.get(i + 1) == Some(&b'|') {
                if j > run.0 {
                    out.push(CodePiece {
                        disp: run.0..j,
                        src: run.1,
                        exact: true,
                    });
                }
                // 보이는 `|` 하나 = 원문 `\|` 두 바이트: 클릭하면 `\` 앞으로.
                out.push(CodePiece {
                    disp: j..j + 1,
                    src: i,
                    exact: false,
                });
                i += 2;
                j += 1;
                run = (j, i);
            } else {
                continue 'lead;
            }
        }
        if j > run.0 {
            out.push(CodePiece {
                disp: run.0..j,
                src: run.1,
                exact: true,
            });
        }
        // 남은 원문은 뗀 공백뿐이어야 한다.
        if i + lead != raw.len() {
            continue;
        }
        return Some(out);
    }
    None
}

/// pulldown-cmark 이벤트를 받아 [`Table`]을 만든다. `Start(Table)` 다음부터 `End(Table)` 전까지 넣는다.
/// 격자로 그리는 표의 최대 행 수 (D32).
pub const MAX_GRID_ROWS: usize = 200;
/// 격자로 그리는 표의 최대 셀 수 (D32).
pub const MAX_GRID_CELLS: usize = 4000;

/// `rows`행 `columns`열 표가 격자로 그리기엔 너무 큰가 (D32).
pub fn too_big(rows: usize, columns: usize) -> bool {
    rows > MAX_GRID_ROWS || rows.saturating_mul(columns) > MAX_GRID_CELLS
}

pub struct TableBuilder {
    aligns: Vec<Align>,
    rows: Vec<Row>,
    /// 지금 행 줄의 시작 (문서 기준 바이트).
    row_start: usize,
    row_end: usize,
    styles: Vec<u8>,
    in_cell: bool,
}

impl TableBuilder {
    pub fn new(aligns: &[Alignment]) -> Self {
        Self {
            aligns: aligns.iter().map(|&a| a.into()).collect(),
            rows: Vec::new(),
            row_start: 0,
            row_end: 0,
            styles: Vec::new(),
            in_cell: false,
        }
    }

    fn style(&self) -> u8 {
        self.styles.iter().fold(0, |a, s| a | s)
    }

    fn rel(&self, off: usize) -> u32 {
        off.clamp(self.row_start, self.row_end) as u32 - self.row_start as u32
    }

    fn push_text(&mut self, text: &str, src: Range<usize>, exact: bool, style: u8) {
        if !self.in_cell || text.is_empty() {
            return;
        }
        let s = self.rel(src.start);
        let exact = exact && src.len() == text.len() && src.end <= self.row_end;
        let Some(cell) = self.rows.last_mut().and_then(|r| r.cells.last_mut()) else {
            return;
        };
        let start = cell.text.len();
        cell.text.push_str(text);
        cell.runs.push(Run {
            text: start..cell.text.len(),
            src: s,
            exact,
            style,
        });
    }

    /// 이벤트 하나. `line_of(off)` = 원문 위치 `off`가 있는 (줄 번호, 줄 시작, 줄 끝(줄 끝 문자 앞)).
    pub fn feed(
        &mut self,
        ev: &Event,
        r: &Range<usize>,
        src: &str,
        line_of: &dyn Fn(usize) -> (usize, usize, usize),
    ) {
        match ev {
            Event::Start(Tag::TableHead) | Event::Start(Tag::TableRow) => {
                let (line, ls, le) = line_of(r.start);
                self.row_start = ls;
                self.row_end = le;
                self.rows.push(Row {
                    line,
                    len: (le - ls) as u32,
                    cells: Vec::new(),
                });
            }
            Event::Start(Tag::TableCell) => {
                // 모자라 채운 빈 셀은 범위가 비어 있고 다음 줄 시작을 가리킬 수 있다: 줄 끝으로.
                let span = if r.start >= r.end || r.start < self.row_start || r.start > self.row_end
                {
                    let e = (self.row_end - self.row_start) as u32;
                    e..e
                } else {
                    self.rel(r.start)..self.rel(r.end)
                };
                if let Some(row) = self.rows.last_mut() {
                    row.cells.push(Cell {
                        text: String::new(),
                        runs: Vec::new(),
                        src: span,
                    });
                    self.in_cell = true;
                    self.styles.clear();
                }
            }
            Event::End(TagEnd::TableCell) => self.in_cell = false,
            Event::Start(Tag::Strong) => self.styles.push(run_style::STRONG),
            Event::Start(Tag::Emphasis) => self.styles.push(run_style::EMPH),
            Event::Start(Tag::Strikethrough) => self.styles.push(run_style::STRIKE),
            Event::Start(Tag::Link { .. }) => self.styles.push(run_style::LINK),
            // 이미지는 설명 글자만 보인다 (썸네일은 표 밖 이미지 줄에서, IMG-5).
            Event::Start(Tag::Image { .. }) => self.styles.push(0),
            Event::End(
                TagEnd::Strong
                | TagEnd::Emphasis
                | TagEnd::Strikethrough
                | TagEnd::Link
                | TagEnd::Image,
            ) => {
                self.styles.pop();
            }
            Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => {
                let st = self.style();
                self.push_text(t, r.clone(), true, st);
            }
            Event::Code(t) => {
                let s = src.as_bytes().get(r.clone()).unwrap_or_default();
                let n = s.iter().take_while(|&&c| c == b'`').count();
                let a = r.start + n;
                let b = r.end.saturating_sub(n).max(a);
                let st = self.style() | run_style::CODE;
                // 파서가 앞뒤 공백 하나를 떼거나 표 안 `\|`를 `|`로 바꾸면 1:1이 아니다: 조각으로 나눠 맞춘다.
                // 맞추지 못하면 1:1이 아닌 조각 하나(클릭하면 코드 시작으로).
                match src.get(a..b).and_then(|raw| code_pieces(raw, t)) {
                    Some(pieces) => {
                        for p in pieces {
                            let (s0, exact) = (a + p.src, p.exact);
                            let len = if exact { p.disp.len() } else { 0 };
                            self.push_text(&t[p.disp], s0..s0 + len, exact, st);
                        }
                    }
                    None => self.push_text(t, a..a, false, st),
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                let st = self.style();
                self.push_text(" ", r.start..r.start, false, st);
            }
            _ => {}
        }
    }

    /// 끝. `src_text`는 표 전체 원문 (열쇠를 만든다).
    /// 격자로 그리기엔 너무 큰 표인가 (D32: 200행 또는 셀 4,000개 초과). 그런 표는 원문으로 두고
    /// 원문 칸 맞춤도 재지 않는다 (Pango 측정이 표 크기에 비례해 입력 지연을 늘리므로, NFR-3).
    /// 행은 머리글을 포함하고 구분 줄은 세지 않는다. 셀 = 행 × 열 (모자란 칸은 채워 그리므로).
    pub fn too_big(&self) -> bool {
        too_big(self.rows.len(), self.aligns.len())
    }

    /// `lines_text`: 표가 걸친 줄 전체 원문 (첫 줄 처음부터 마지막 줄 내용 끝까지, 들여쓰기·`> ` 같은 줄 앞 접두 포함).
    ///
    /// 열쇠는 이 원문과 행마다의 **줄 기준** 위치(줄 길이, 셀 원문 범위, 조각 위치)로 만든다. GTK 계층 캐시(격자 클릭,
    /// 원문 칸 맞춤)는 줄 기준 바이트를 그대로 다시 쓰므로, 열쇠가 같으면 그 위치도 같아야 한다.
    /// (예전에는 파서가 준 표 범위만 넣어, 범위가 `|`에서 시작하는 첫 줄의 접두가 빠졌다: 접두만 다른 표 두 개가
    /// 같은 열쇠를 받아 한 바이트씩 밀린 위치를 썼다.) 줄 번호는 넣지 않는다 (위쪽 줄이 늘고 줄어도 같은 열쇠).
    pub fn finish(self, lines_text: &str) -> Table {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        lines_text.hash(&mut h);
        self.aligns.hash(&mut h);
        for r in &self.rows {
            r.len.hash(&mut h);
            r.cells.hash(&mut h);
        }
        Table {
            aligns: self.aligns,
            rows: self.rows,
            key: h.finish(),
        }
    }
}

// ---- 격자 배치 ------------------------------------------------------------

/// 격자 치수 (§4.7: 셀 여백 3px 12px, 테두리 1px). 글자 크기 설정에 맞춰 GTK 계층이 비율을 곱한다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub pad_x: f64,
    pub pad_y: f64,
    pub border: f64,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            pad_x: 12.0,
            pad_y: 3.0,
            border: 1.0,
        }
    }
}

/// 열 내용 너비 정하기. `natural[i]`: 열에서 가장 넓은 셀 글자 너비(줄바꿈 없이), `minimum[i]`: 줄바꿈해도
/// 더 줄일 수 없는 너비, `avail`: 내용에 쓸 수 있는 너비(여백·테두리 뺀 것).
///
/// 다 들어가면 자연 너비 그대로. 아니면 각 열에 최소 너비를 주고 남는 폭을 (자연 − 최소)에 비례해 나눈다.
/// 최소 너비 합도 안 들어가면 최소 너비 (그리기에서 잘림).
pub fn fit_columns(natural: &[f64], minimum: &[f64], avail: f64) -> Vec<f64> {
    let nat: f64 = natural.iter().sum();
    if nat <= avail {
        return natural.to_vec();
    }
    let min: Vec<f64> = natural
        .iter()
        .zip(minimum)
        .map(|(n, m)| m.min(*n))
        .collect();
    let min_sum: f64 = min.iter().sum();
    if min_sum >= avail || nat <= min_sum {
        return min;
    }
    let k = (avail - min_sum) / (nat - min_sum);
    natural
        .iter()
        .zip(&min)
        .map(|(n, m)| (m + (n - m) * k).floor())
        .collect()
}

/// 격자: 열 경계 x와 행 경계 y (표 왼쪽 위 기준, 테두리 선 위치). `col_x.len() == 열 + 1`.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    pub col_x: Vec<f64>,
    pub row_y: Vec<f64>,
    pub metrics: Metrics,
}

impl Grid {
    /// 열 내용 너비와 행 내용 높이로 만든다.
    pub fn new(col_w: &[f64], row_h: &[f64], m: Metrics) -> Self {
        let mut col_x = vec![0.0];
        for w in col_w {
            let last = *col_x.last().unwrap_or(&0.0);
            col_x.push(last + m.border + 2.0 * m.pad_x + w);
        }
        let mut row_y = vec![0.0];
        for h in row_h {
            let last = *row_y.last().unwrap_or(&0.0);
            row_y.push(last + m.border + 2.0 * m.pad_y + h);
        }
        Self {
            col_x,
            row_y,
            metrics: m,
        }
    }

    pub fn width(&self) -> f64 {
        self.col_x.last().copied().unwrap_or(0.0) + self.metrics.border
    }

    pub fn height(&self) -> f64 {
        self.row_y.last().copied().unwrap_or(0.0) + self.metrics.border
    }

    /// 셀 내용 상자 (x, y, w, h).
    pub fn content(&self, row: usize, col: usize) -> (f64, f64, f64, f64) {
        let m = self.metrics;
        let x = self.col_x[col] + m.border + m.pad_x;
        let y = self.row_y[row] + m.border + m.pad_y;
        let w = self.col_x[col + 1] - self.col_x[col] - m.border - 2.0 * m.pad_x;
        let h = self.row_y[row + 1] - self.row_y[row] - m.border - 2.0 * m.pad_y;
        (x, y, w, h)
    }

    /// 격자 기준 좌표 → (행, 열). 밖이면 가장 가까운 셀 (위·아래 여백은 첫·끝 행, 표 오른쪽은 끝 열).
    pub fn hit(&self, x: f64, y: f64) -> (usize, usize) {
        let find = |edges: &[f64], v: f64| -> usize {
            let n = edges.len().saturating_sub(1).max(1);
            let i = edges.partition_point(|e| *e <= v);
            i.saturating_sub(1).min(n - 1)
        };
        (find(&self.row_y, y), find(&self.col_x, x))
    }
}

// ---- 원문 상태 열 맞추기 (TBL-3) --------------------------------------------

/// 표 줄을 이스케이프되지 않은 `|`로 나눈 칸들 (줄 시작 기준 바이트, 파이프 제외).
/// 앞뒤 파이프가 없어도 된다. 파이프가 없으면 빈 목록.
/// GFM처럼 코드 안 파이프도 칸을 나눈다 (`\|`만 글자).
pub fn row_segments(line: &str) -> Vec<Range<usize>> {
    let b = line.as_bytes();
    let mut pipes = Vec::new();
    let mut i = 0;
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
    if pipes.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut prev: Option<usize> = None;
    for &p in &pipes {
        match prev {
            None => {
                // 첫 파이프 앞 (여는 파이프가 없으면 그 앞이 첫 칸).
                if !line[..p].trim().is_empty() {
                    out.push(0..p);
                }
            }
            Some(q) => out.push(q + 1..p),
        }
        prev = Some(p);
    }
    let last = pipes[pipes.len() - 1];
    if !line[last + 1..].trim().is_empty() {
        out.push(last + 1..line.len());
    }
    out
}

/// 원문 상태 표의 칸 너비 맞추기 (TBL-3): 행마다 칸 너비 `widths[행][칸]`(Pango로 잰 px)을 받아,
/// 칸 끝(닫는 파이프 앞)에 더할 여백 px를 돌려준다. 같은 번째 칸의 오른쪽 끝이 모든 행에서 같아진다.
/// 마지막 칸 뒤에 파이프가 없는 줄은 그 칸에 여백을 넣지 않는다 (`with_pipe[행][칸]`이 거짓).
pub fn raw_pads(widths: &[Vec<f64>], with_pipe: &[Vec<bool>]) -> Vec<Vec<i32>> {
    let cols = widths.iter().map(Vec::len).max().unwrap_or(0);
    let mut target = vec![0.0f64; cols];
    for row in widths {
        for (c, w) in row.iter().enumerate() {
            target[c] = target[c].max(*w);
        }
    }
    widths
        .iter()
        .zip(with_pipe)
        .map(|(row, pipes)| {
            row.iter()
                .enumerate()
                .map(|(c, w)| {
                    if pipes.get(c).copied().unwrap_or(false) {
                        (target[c] - w).round().max(0.0) as i32
                    } else {
                        0
                    }
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parser_options;
    use pulldown_cmark::Parser;

    #[test]
    fn too_big_limits() {
        // D32: 200행 또는 셀 4,000개 "초과".
        assert!(!too_big(200, 20));
        assert!(too_big(201, 1));
        assert!(too_big(200, 21));
        assert!(too_big(101, 40));
        assert!(!too_big(100, 40));
        assert!(!too_big(0, 0));
    }

    fn table_of(text: &str) -> Table {
        let lines = crate::preview::split_lines(text);
        let line_of = |off: usize| {
            let i = lines.partition_point(|l| l.start <= off).saturating_sub(1);
            (i, lines[i].start, lines[i].end)
        };
        let mut b: Option<TableBuilder> = None;
        for (ev, r) in Parser::new_ext(text, parser_options()).into_offset_iter() {
            match &ev {
                Event::Start(Tag::Table(a)) => b = Some(TableBuilder::new(a)),
                Event::End(TagEnd::Table) => return b.take().unwrap().finish(&text[r]),
                _ => {
                    if let Some(b) = b.as_mut() {
                        b.feed(&ev, &r, text, &line_of);
                    }
                }
            }
        }
        panic!("표 없음");
    }

    #[test]
    fn model_cells_aligns_lines() {
        let t = "앞\n\n| 환경 | **결과** | 비고 |\n|:---|:-:|--:|\n| Chrome 131 | `재현`됨 | ~~x~~ |\n| only |\n";
        let tb = table_of(t);
        assert_eq!(tb.aligns, vec![Align::Left, Align::Center, Align::Right]);
        assert_eq!(tb.rows.len(), 3);
        assert_eq!(tb.rows[0].line, 2);
        assert_eq!(tb.rows[1].line, 4);
        assert_eq!(tb.row_of_line(3), None); // 구분 줄
        let texts: Vec<Vec<&str>> = tb
            .rows
            .iter()
            .map(|r| r.cells.iter().map(|c| c.text.as_str()).collect())
            .collect();
        assert_eq!(
            texts,
            vec![
                vec!["환경", "결과", "비고"],
                vec!["Chrome 131", "재현됨", "x"],
                vec!["only", "", ""]
            ]
        );
        assert_eq!(tb.rows[0].cells[1].runs[0].style, run_style::STRONG);
        assert_eq!(tb.rows[1].cells[1].runs[0].style, run_style::CODE);
        assert_eq!(tb.rows[1].cells[1].runs[1].style, 0);
        assert_eq!(tb.rows[1].cells[2].runs[0].style, run_style::STRIKE);
        // 모자라 채운 셀은 줄 끝 위치.
        let r = &tb.rows[2];
        assert_eq!(r.cells[1].src, r.len..r.len);
        assert_eq!(r.cells[1].source_at(0), r.len);
    }

    /// 보이는 모든 글자 자리의 원문 위치가 그 줄의 글자 경계인지.
    fn assert_sources_on_boundaries(t: &str) {
        let tb = table_of(t);
        let lines: Vec<&str> = t.split('\n').collect();
        for row in &tb.rows {
            let lt = lines[row.line];
            for c in &row.cells {
                let mut ds: Vec<usize> = c.text.char_indices().map(|(i, _)| i).collect();
                ds.push(c.text.len());
                for d in ds {
                    let s = c.source_at(d).min(row.len) as usize;
                    assert!(
                        s <= lt.len() && lt.is_char_boundary(s),
                        "{t:?}: 셀 {:?} 글자 {d} → {s}",
                        c.text
                    );
                }
            }
        }
    }

    #[test]
    fn code_with_escaped_pipe() {
        // 결함: 표 안 코드의 `\|`는 `|` 하나로 보여 1바이트 짧다. '나' 뒤 글자가 한글 가운데를 가리켜 GTK가 죽었다.
        let t = "| `가\\|나다라마바사` | b |\n|---|---|\n| 1 | 2 |\n";
        let tb = table_of(t);
        let line0 = t.lines().next().unwrap();
        let c = &tb.rows[0].cells[0];
        assert_eq!(c.text, "가|나다라마바사");
        for (disp, want) in [(0, "가"), (3, "\\"), (4, "나"), (7, "다"), (19, "사")] {
            let s = c.source_at(disp) as usize;
            assert!(
                line0[s..].starts_with(want),
                "{disp} → {s} {:?}",
                &line0[s..]
            );
        }
        assert_eq!(&line0[c.source_at(c.text.len()) as usize..], "` | b |");
        // 앞뒤 공백을 떼는 코드, 여러 개, 끝에 붙은 `\|`.
        assert_eq!(
            code_pieces(" 가\\|나 ", "가|나"),
            Some(vec![
                CodePiece {
                    disp: 0..3,
                    src: 1,
                    exact: true
                },
                CodePiece {
                    disp: 3..4,
                    src: 4,
                    exact: false
                },
                CodePiece {
                    disp: 4..7,
                    src: 6,
                    exact: true
                },
            ])
        );
        assert_eq!(code_pieces("a\\|", "a|").map(|p| p.len()), Some(2));
        assert_eq!(code_pieces("가나", "가나").map(|p| p.len()), Some(1));
        assert_eq!(code_pieces("  ", "  ").map(|p| p.len()), Some(1));
        // 맞지 않으면 None (정확하지 않은 조각 하나로 둔다).
        assert_eq!(code_pieces("가나", "다"), None);
        for t in [
            "| `가\\|나다라마바사` | b |\n|---|---|\n| 1 | 2 |\n",
            "| a | b |\n|---|---|\n| `가\\|나다` | x |\n",
            "| `가\\|나다라` |\n|---|\n| `마\\|바사` |\n",
            "| ` 가\\|\\|나 ` | `한\\|` |\n|---|---|\n",
            "| ``가\\|`나`` | `\\|\\|` |\n|---|---|\n",
        ] {
            assert_sources_on_boundaries(t);
        }
    }

    #[test]
    fn source_mapping_for_clicks() {
        // MD-R6: 보이는 글자 위치 → 원문 바이트 (기호를 건너뛴다).
        let t = "| **굵게** 끝 | a \\| b |\n|---|---|\n| `코드` | &amp;x |\n";
        let tb = table_of(t);
        let line0 = t.lines().next().unwrap();
        let c = &tb.rows[0].cells[0];
        assert_eq!(c.text, "굵게 끝");
        // '굵' 앞 → `**` 뒤
        assert_eq!(&line0[c.source_at(0) as usize..], "굵게** 끝 | a \\| b |");
        // '게' 앞
        assert_eq!(&line0[c.source_at(3) as usize..][..3], "게");
        // ' 끝' (Strong 밖 조각)
        assert_eq!(&line0[c.source_at(6) as usize..][..4], " 끝");
        // 글자 끝 → '끝' 뒤
        assert_eq!(&line0[c.source_at(c.text.len()) as usize..], " | a \\| b |");
        // 이스케이프된 파이프는 글자다.
        let c = &tb.rows[0].cells[1];
        assert_eq!(c.text, "a | b");
        assert_eq!(&line0[c.source_at(2) as usize..][..3], "| b");
        let line2 = t.lines().nth(2).unwrap();
        let c = &tb.rows[1].cells[0];
        assert_eq!(c.text, "코드");
        assert_eq!(&line2[c.source_at(3) as usize..][..3], "드");
        // 엔티티는 1:1이 아니므로 조각 시작으로.
        let c = &tb.rows[1].cells[1];
        assert_eq!(c.text, "&x");
        assert_eq!(&line2[c.source_at(0) as usize..][..5], "&amp;");
    }

    #[test]
    fn display_range_for_find_marks() {
        // EDIT-9: 원문에서 찾은 범위 → 격자 셀의 보일 글자 범위.
        let t = "| **굵게** 끝 | a \\| b |\n|---|---|\n| `코드` | &amp;x |\n";
        let tb = table_of(t);
        let line0 = t.lines().next().unwrap();
        let at = |s: &str| line0.find(s).unwrap() as u32;
        let c = &tb.rows[0].cells[0];
        // "게** 끝"은 기호를 건너 두 조각에 걸친다.
        let s = at("게");
        let e = at(" 끝") + " 끝".len() as u32;
        let r = c.display_range(s..e).unwrap();
        assert_eq!(&c.text[r], "게 끝");
        // 기호만 덮으면 없음.
        assert_eq!(c.display_range(at("**")..at("**") + 2), None);
        // 셀 밖 범위도 없음.
        assert_eq!(c.display_range(at("a \\|")..at("a \\|") + 1), None);
        let c = &tb.rows[0].cells[1];
        let r = c.display_range(at("a \\|")..at("a \\|") + 1).unwrap();
        assert_eq!(&c.text[r], "a");
        // 엔티티는 원문 시작이 범위 안이면 조각 전체.
        let line2 = t.lines().nth(2).unwrap();
        let c = &tb.rows[1].cells[1];
        let s = line2.find("&amp;").unwrap() as u32;
        assert_eq!(&c.text[c.display_range(s..s + 5).unwrap()], "&");
        let c = &tb.rows[1].cells[0];
        let s = line2.find("드").unwrap() as u32;
        assert_eq!(&c.text[c.display_range(s..s + 3).unwrap()], "드");
    }

    #[test]
    fn columns_fit_and_wrap() {
        // 다 들어가면 자연 너비.
        assert_eq!(
            fit_columns(&[50.0, 30.0], &[10.0, 10.0], 100.0),
            vec![50.0, 30.0]
        );
        // 넘치면 최소 + 비례 분배, 합이 가능한 너비를 넘지 않는다.
        let w = fit_columns(&[300.0, 100.0], &[40.0, 20.0], 200.0);
        assert!(w.iter().sum::<f64>() <= 200.0);
        assert!(w[0] >= 40.0 && w[1] >= 20.0 && w[0] > w[1]);
        // 최소 합도 안 되면 최소.
        assert_eq!(
            fit_columns(&[300.0, 100.0], &[80.0, 50.0], 100.0),
            vec![80.0, 50.0]
        );
    }

    #[test]
    fn grid_geometry_and_hit() {
        let g = Grid::new(&[40.0, 60.0], &[19.0, 19.0, 38.0], Metrics::default());
        // 열 경계: 0, 1+24+40=65, 65+1+24+60=150 → 너비 151
        assert_eq!(g.col_x, vec![0.0, 65.0, 150.0]);
        assert_eq!(g.width(), 151.0);
        assert_eq!(g.row_y, vec![0.0, 26.0, 52.0, 97.0]);
        assert_eq!(g.content(1, 1), (78.0, 30.0, 60.0, 19.0));
        assert_eq!(g.hit(10.0, 10.0), (0, 0));
        assert_eq!(g.hit(70.0, 30.0), (1, 1));
        assert_eq!(g.hit(500.0, 60.0), (2, 1)); // 오른쪽 밖 → 끝 열
        assert_eq!(g.hit(-5.0, -5.0), (0, 0));
        assert_eq!(g.hit(5.0, 500.0), (2, 0));
    }

    #[test]
    fn segments_and_raw_pads() {
        assert_eq!(row_segments("| a | bb |"), vec![1..4, 5..9]);
        assert_eq!(row_segments("a | b"), vec![0..2, 3..5]);
        assert_eq!(row_segments("| a \\| b |"), vec![1..9]);
        assert_eq!(row_segments("|---|:-:|"), vec![1..4, 5..8]);
        assert!(row_segments("abc").is_empty());
        let pads = raw_pads(
            &[vec![30.0, 50.0], vec![42.0, 20.0], vec![10.0]],
            &[vec![true, true], vec![true, true], vec![true]],
        );
        assert_eq!(pads, vec![vec![12, 0], vec![0, 30], vec![32]]);
        // 닫는 파이프가 없는 마지막 칸은 여백 없음.
        assert_eq!(
            raw_pads(
                &[vec![1.0, 9.0], vec![5.0, 2.0]],
                &[vec![true, false], vec![true, true]]
            ),
            vec![vec![4, 0], vec![0, 7]]
        );
    }
}
