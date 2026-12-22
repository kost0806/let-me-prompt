//! 블록 대체 표시물 (docs/DEV.md 9절 "블록을 다른 표시물로 바꾸기").
//!
//! 커서 밖 여러 줄 단위(표, 다음 단계의 이미지 줄)는 원문 줄을 숨기고 접은 뒤, 단위 줄들에 "필요한 높이"만큼
//! 자리를 나눠 잡고([`fold_pixels`]) 단위 첫 줄(받침 줄) 맨 위부터 [`BlockView`]를 직접 그린다. 버퍼는 건드리지 않는다
//! (INT-5: 저장 바이트·실행 취소·검색에 영향 없음).
//!
//! 블록 종류마다 할 일은 셋이다 — **크기 계산**([`BlockView::height`]), **그리기**([`BlockView::draw`]),
//! **클릭 → 원문 위치**([`BlockView::hit`]). 커서 줄 위치 고정(MD-R3)을 위해 단위 안 줄의 화면 위치
//! ([`BlockView::line_y`])도 알려 준다. 만드는 곳은 [`BlockCache::get`] 하나다 (종류별로 분기).
//!
//! 이 모듈은 위젯을 모른다: Pango 컨텍스트와 글꼴만 받는다 (단위 테스트는 pangocairo 컨텍스트로).

use std::cell::{Cell as StdCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gtk::pango;
use gtk::prelude::*;
use gtk::{gdk, graphene, gsk};

use crate::preview::{Analysis, CodeFold, Unit, UnitKind, fold_label};
use crate::table::{Align, Cell, Grid, Metrics, Table, fit_columns, run_style};

/// 블록 그리기 색 (테마에 따라 바뀜).
#[derive(Clone)]
pub struct BlockColors {
    pub text: gdk::RGBA,
    pub border: gdk::RGBA,
    pub head_bg: gdk::RGBA,
    /// 보조 글자 (이미지 설명).
    pub muted: gdk::RGBA,
    /// 인라인 코드 바탕 (MD-3): 본문의 글자 태그 배경과 같은 반투명 색 (`theme::code_tag_bg`). 머리글 행 배경 위에서도 구분된다.
    pub code_bg: gdk::RGBA,
    /// 찾기 결과 바탕 (EDIT-9).
    pub find: gdk::RGBA,
    /// 격자 편집 (TBL-5): 선택 바탕, 캐럿, 조합 글자 바탕 (편집 영역과 같은 색).
    pub sel: gdk::RGBA,
    pub caret: gdk::RGBA,
    pub preedit_bg: gdk::RGBA,
}

/// 블록에 칠할 찾기 결과 (EDIT-9): (단위 첫 줄부터 센 줄, 줄 안 원문 바이트 범위).
pub type Marks = [(usize, std::ops::Range<u32>)];

/// 격자 편집(TBL-5, D66)에서 원문으로 보이는 칸: 표 모델 행·열과 그 칸의 원문 글자(앞뒤 공백 뺀 것), 그 글자의 줄 기준 시작 바이트.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Active {
    pub row: usize,
    pub col: usize,
    pub raw: String,
    pub start: u32,
    /// 조합 중인 글자와 그 자리(`raw` 안 바이트, D67): 칸 너비·행 높이를 잴 때 끼운다. 칸 레이아웃 글자는 `raw` 그대로라
    /// 클릭·찾기 위치는 원문과 1:1이고, 그릴 때 조합 글자를 끼우는 것은 [`CellEdit::preedit`]이다.
    pub preedit: Option<(usize, String)>,
}

impl Active {
    /// 칸 크기를 잴 글자: 원문 글자에 조합 중인 글자를 끼운 것.
    fn sized_text(&self) -> Option<String> {
        let (k, p) = self.preedit.as_ref().filter(|(_, p)| !p.is_empty())?;
        let mut t = self.raw.clone();
        let mut k = (*k).min(t.len());
        while !t.is_char_boundary(k) {
            k -= 1;
        }
        t.insert_str(k, p);
        Some(t)
    }
}

/// 격자 편집 상태를 그릴 것 ([`BlockView::draw_edit`]). 위치는 활성 칸 원문 글자 기준 바이트.
pub struct CellEdit {
    /// 캐럿 (선택이 있으면 선택의 움직이는 끝). `None`이면 캐럿이 활성 칸 밖(여러 칸 선택).
    pub caret: Option<usize>,
    /// 활성 칸 안 선택.
    pub sel: Option<std::ops::Range<usize>>,
    /// 다른 칸까지 걸친 선택 (찾기 결과처럼 칠함).
    pub marks: Vec<(usize, std::ops::Range<u32>)>,
    /// 조합 중인 글자 (캐럿 자리에 끼워 그림, MD-R5).
    pub preedit: Option<String>,
    /// 활성 칸의 지금 원문 글자가 격자를 만들 때와 다르면 그 글자: 조합 중에는 다시 칠하지 않으므로(MD-R5) 그사이 확정된 글자
    /// (한글을 잇달아 칠 때)를 여기로 받아 그린다. 칸 크기는 조합이 끝나고 다시 칠할 때 맞는다.
    pub text: Option<String>,
}

/// 블록 대체 표시물 하나. 좌표는 블록 왼쪽 위 기준 px.
pub trait BlockView {
    /// 블록 높이 (위·아래 여백 포함). 단위 줄들이 나눠 잡는다 ([`BlockView::fold_px`]).
    fn height(&self) -> i32;
    /// 그리기. `(x, y)`는 블록 왼쪽 위 (버퍼 좌표).
    fn draw(&self, snap: &gtk::Snapshot, x: f32, y: f32, c: &BlockColors);
    /// 찾기 결과(`marks`)를 글자 아래에 칠하며 그리기 (EDIT-9). 결과를 보일 수 없는 블록(이미지)은 그냥 그린다.
    fn draw_marked(&self, snap: &gtk::Snapshot, x: f32, y: f32, c: &BlockColors, marks: &Marks) {
        let _ = marks;
        self.draw(snap, x, y, c);
    }
    /// 격자 편집 상태(캐럿·선택·조합 글자)까지 그리기 (TBL-5). 격자가 아닌 블록은 찾기 결과만.
    fn draw_edit(
        &self,
        snap: &gtk::Snapshot,
        x: f32,
        y: f32,
        c: &BlockColors,
        marks: &Marks,
        edit: &CellEdit,
    ) {
        let _ = edit;
        self.draw_marked(snap, x, y, c, marks);
    }
    /// 격자 테두리 상자 `(x, y, 너비, 높이)` (블록 왼쪽 위 기준 px). 격자가 아닌 블록은 `None` (표 도구 막대 자리, TBL-8).
    fn grid_box(&self) -> Option<(f64, f64, f64, f64)> {
        None
    }
    /// 블록 안 좌표 → 원문 위치 `(단위 첫 줄부터 센 줄, 줄 안 바이트)` (MD-R6).
    fn hit(&self, x: f64, y: f64) -> (usize, u32);
    /// 단위 안 줄(단위 첫 줄부터 센 번호)이 블록 안에서 보이는 y. 커서 줄 위치 고정에 쓴다.
    fn line_y(&self, rel_line: usize) -> Option<i32>;
    /// 단위 줄마다 잡을 자리 px (`pixels-above-lines`, [`fold_pixels`]). `folded`: 단위 줄마다 접은 상태에서
    /// 글자만으로 차지하는 높이 px.
    fn fold_px(&self, folded: &[i32]) -> Rc<[i32]> {
        fold_pixels(self.height(), folded, |r| self.line_y(r)).into()
    }
}

/// 블록 단위 줄마다 잡을 자리 px (`pixels-above-lines`). 접은 줄(`Hidden` + `Collapse`)도 글자만으로 `folded[rel]`px
/// (본문 14px·배율 1에서 2px, 배율 2에서 0px) 차지하므로, 자리를 받침 줄에만 두면 블록 아래에 그만큼 빈칸이 남는다
/// (200행 표에서 약 400px).
/// 그래서 줄 `rel`의 위가 블록 안 그 줄의 y(`line_y`; 첫 줄은 블록 맨 위)에 오게 줄마다 자리를 나눠 두고,
/// 마지막 줄 끝이 블록 아래 끝(`height`)에 오게 한다. 블록 위 한 점을 GTK에 물으면(`line_at_y`) 그 행의 줄이
/// 나오므로, 표가 원문으로 바뀔 때 GTK가 화면 맨 위 줄로 잡아 두는 줄(첫 문단)도 그 행이 된다 (D45 ①).
/// docs/DEV.md 9절 "표 격자".
pub fn fold_pixels(height: i32, folded: &[i32], line_y: impl Fn(usize) -> Option<i32>) -> Vec<i32> {
    let lines = folded.len();
    let mut tops: Vec<i32> = Vec::with_capacity(lines + 1);
    // 줄 `rel`부터 끝까지의 접은 높이 합 (아래 줄들이 들어갈 자리를 남긴다).
    let mut rest: i32 = folded.iter().sum();
    for rel in 0..lines {
        let want = if rel == 0 {
            0
        } else {
            line_y(rel).unwrap_or(0)
        };
        let min = tops.last().map_or(0, |p| p + folded[rel - 1]);
        tops.push(want.min(height - rest).max(min));
        rest -= folded[rel];
    }
    let end = match tops.last() {
        Some(p) => (p + folded[lines - 1]).max(height),
        None => height,
    };
    tops.push(end);
    tops.windows(2)
        .zip(folded)
        .map(|(w, h)| (w[1] - w[0] - h).max(0))
        .collect()
}

/// 글꼴 바탕: 편집 영역의 Pango 컨텍스트 글꼴(CSS 본문 글꼴·크기)과 고정폭 글꼴 이름.
pub struct FontBase {
    pub body: pango::FontDescription,
    pub mono_family: String,
    /// 본문 글자 크기 px (설정). 여백을 같은 비율로 키운다.
    pub size_px: f64,
}

/// 표 글자 크기 비율 (§4.7: 본문 14px에 표 13px), 셀 안 코드 비율 (12.5px).
pub const TABLE_SCALE: f64 = 13.0 / 14.0;
const CELL_CODE_SCALE: f64 = 12.5 / 13.0;
/// 셀 최소 너비 상한 (em). 이보다 긴 단어는 글자 단위로 줄바꿈한다.
const MIN_COL_EM: f64 = 6.0;

fn scaled(desc: &pango::FontDescription, k: f64) -> pango::FontDescription {
    let mut d = desc.clone();
    let size = (d.size() as f64 * k).round() as i32;
    if d.is_size_absolute() {
        d.set_absolute_size(size as f64);
    } else {
        d.set_size(size);
    }
    d
}

fn px(v: i32) -> f64 {
    v as f64 / pango::SCALE as f64
}

// ---- 표 (TBL-1) -----------------------------------------------------------

struct CellView {
    layout: pango::Layout,
    /// 크기를 재는 레이아웃이 따로 있으면 (조합 중인 활성 칸, D67): 원문 글자에 조합 글자를 끼운 것.
    sized: Option<pango::Layout>,
    cell: Cell,
    /// 취소선 범위 (셀 글자 바이트). Pango 1.52.1 버그 우회로 직접 그린다 (docs/DEV.md 9절).
    strikes: Vec<std::ops::Range<usize>>,
    /// 인라인 코드 바탕을 칠할 상자 `(x, y, 너비, 높이)` (셀 글자 왼쪽 위 기준 px, 화면 줄마다 하나). 열 너비를 정한 뒤 한 번 잰다.
    code_boxes: Vec<(f64, f64, f64, f64)>,
    /// 칸 안쪽 맨 위에서 글자를 내릴 px: 행의 칸마다 첫 줄 기준선을 맞춘다. 글꼴마다 줄 높이가 달라(코드만 있는 칸은 고정폭
    /// 글꼴이라 본문보다 낮음) 맨 위에 맞추면 글자가 옆 칸보다 떠 보인다.
    dy: f64,
}

/// 셀의 인라인 코드 범위 (셀 글자 바이트). 맞닿은 조각(`\|`에서 나뉜 코드, 굵기가 바뀌는 코드)은 하나로 잇는다:
/// 반투명 바탕을 조각마다 칠하면 경계에 줄이 보인다.
fn code_ranges(cell: &Cell) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    for r in cell.runs.iter().filter(|r| r.style & run_style::CODE != 0) {
        match out.last_mut() {
            Some(p) if p.end == r.text.start => p.end = r.text.end,
            _ => out.push(r.text.clone()),
        }
    }
    out
}

/// 표 격자. 만들 때 셀마다 Pango 레이아웃을 만들어 **실제 글자 너비**를 잰다 (한글이 섞여도 정확).
pub struct TableBlock {
    grid: Grid,
    rows: Vec<Vec<CellView>>,
    /// 행마다 (단위 첫 줄부터 센 줄, 줄 길이).
    row_lines: Vec<(usize, u32)>,
    margin_top: f64,
    margin_bottom: f64,
    /// 줄바꿈 없이 그렸을 때의 전체 너비 (창이 이보다 넓으면 너비가 바뀌어도 다시 잴 필요 없음).
    natural_width: f64,
    strike_y: f64,
    strike_h: f64,
    /// [`BlockView::fold_px`] 캐시.
    fold: RefCell<Option<FoldCache>>,
    /// 원문으로 보이는 칸 (격자 편집, TBL-5): (행, 열).
    active: Option<(usize, usize)>,
}

/// [`BlockView::fold_px`] 캐시: (줄마다 접은 높이, 줄마다 자리).
type FoldCache = (Rc<[i32]>, Rc<[i32]>);

impl TableBlock {
    /// `avail`: 표에 쓸 수 있는 너비 px (`None`이면 제한 없음: 창 크기를 아직 모를 때).
    /// `active`: 격자 편집 중인 칸 (TBL-5). 그 칸은 기호를 뺀 글자가 아니라 원문 글자를 그대로 보인다 (커서 줄이 원문인 것과
    /// 같은 생각, MD-R2): 캐럿 자리 = 원문 위치라 기호 안쪽도 고칠 수 있다.
    pub fn build(
        table: &Table,
        first_line: usize,
        ctx: &pango::Context,
        base: &FontBase,
        accent: &gdk::RGBA,
        avail: Option<f64>,
        active: Option<&Active>,
    ) -> Self {
        let k = base.size_px / 14.0;
        let m = Metrics {
            pad_x: (12.0 * k).round(),
            pad_y: (3.0 * k).round(),
            border: 1.0,
        };
        let desc = scaled(&base.body, TABLE_SCALE);
        let mut bold = desc.clone();
        bold.set_weight(pango::Weight::Bold);
        let cols = table.columns().max(1);

        let mut rows: Vec<Vec<CellView>> = Vec::with_capacity(table.rows.len());
        let mut natural = vec![0.0f64; cols];
        let mut minimum = vec![0.0f64; cols];
        let min_cap = MIN_COL_EM * base.size_px * TABLE_SCALE;
        for (ri, row) in table.rows.iter().enumerate() {
            let mut views = Vec::with_capacity(cols);
            for ci in 0..cols {
                let mut cell = row.cells.get(ci).cloned().unwrap_or(Cell {
                    text: String::new(),
                    runs: Vec::new(),
                    src: row.len..row.len,
                });
                let mut sized_text = None;
                if let Some(a) = active.filter(|a| (a.row, a.col) == (ri, ci)) {
                    sized_text = a.sized_text();
                    // 원문 글자 하나의 1:1 조각: 클릭(`source_at`)·찾기 결과(`display_range`)가 그대로 원문 위치로 맞는다.
                    cell.runs = if a.raw.is_empty() {
                        Vec::new()
                    } else {
                        vec![crate::table::Run {
                            text: 0..a.raw.len(),
                            src: a.start,
                            exact: true,
                            style: 0,
                        }]
                    };
                    cell.text = a.raw.clone();
                }
                let layout = pango::Layout::new(ctx);
                layout.set_font_description(Some(if ri == 0 { &bold } else { &desc }));
                layout.set_text(&cell.text);
                layout.set_attributes(Some(&cell_attrs(&cell, &base.mono_family, accent)));
                // 조합 중인 활성 칸은 조합 글자까지 넣어 잰다 (D67): 확정 전에도 칸이 늘어나 칸 안에서 줄바꿈되지 않는다.
                let sized = sized_text.map(|t| {
                    let l = layout.copy();
                    l.set_text(&t);
                    l.set_attributes(None);
                    (l, t)
                });
                let (m, mt) = match &sized {
                    Some((l, t)) => (l, t.as_str()),
                    None => (&layout, cell.text.as_str()),
                };
                let (_, logical) = m.extents();
                natural[ci] = natural[ci].max(px(logical.width()));
                if !mt.is_empty() {
                    // 줄일 수 있는 한계: 공백으로 나눈 가장 넓은 단어 (상한 MIN_COL_EM).
                    // Pango 줄바꿈 탐침은 한글 음절 사이마다 끊을 수 있어 "이름"이 "이/름"이 되므로 쓰지 않는다.
                    minimum[ci] = minimum[ci].max(widest_word(m, mt).min(min_cap));
                }
                let strikes = cell
                    .runs
                    .iter()
                    .filter(|r| r.style & run_style::STRIKE != 0)
                    .map(|r| r.text.clone())
                    .collect();
                views.push(CellView {
                    layout,
                    sized: sized.map(|(l, _)| l),
                    cell,
                    strikes,
                    code_boxes: Vec::new(),
                    dy: 0.0,
                });
            }
            rows.push(views);
        }
        for n in &mut natural {
            *n = n.ceil();
        }
        let fixed = cols as f64 * (2.0 * m.pad_x + m.border) + m.border;
        let natural_width = natural.iter().sum::<f64>() + fixed;
        let col_w = match avail {
            Some(a) if natural_width > a => fit_columns(&natural, &minimum, (a - fixed).max(0.0)),
            _ => natural.clone(),
        };
        // 줄 높이와 기준선 (빈 셀도 한 줄 높이).
        let probe = pango::Layout::new(ctx);
        probe.set_font_description(Some(&desc));
        probe.set_text("가");
        let line_h = px(probe.extents().1.height());
        let line_base = px(probe.baseline());
        let mut row_h = Vec::with_capacity(rows.len());
        for views in rows.iter_mut() {
            for (ci, v) in views.iter_mut().enumerate() {
                for l in std::iter::once(&v.layout).chain(v.sized.iter()) {
                    l.set_width(((col_w[ci] + 1.0) * pango::SCALE as f64) as i32);
                    l.set_wrap(pango::WrapMode::WordChar);
                    l.set_alignment(match table.aligns.get(ci) {
                        Some(Align::Center) => pango::Alignment::Center,
                        Some(Align::Right) => pango::Alignment::Right,
                        _ => pango::Alignment::Left,
                    });
                }
                v.code_boxes = code_ranges(&v.cell)
                    .into_iter()
                    .flat_map(|r| text_segments(&v.layout, r))
                    .collect();
            }
            // 첫 줄 기준선을 행에서 가장 낮은 것에 맞춘다 (`dy`). 행 높이는 내린 만큼까지.
            let measured: Vec<(f64, f64)> = views
                .iter()
                .map(|v| {
                    let l = v.sized.as_ref().unwrap_or(&v.layout);
                    (px(l.baseline()), px(l.extents().1.height()))
                })
                .collect();
            let base_y = measured.iter().fold(line_base, |m, (b, _)| m.max(*b));
            let mut h = line_h + (base_y - line_base);
            for (v, (b, vh)) in views.iter_mut().zip(measured) {
                v.dy = base_y - b;
                h = h.max(v.dy + vh);
            }
            row_h.push(h.ceil());
        }
        let metrics = ctx.metrics(Some(&desc), None);
        let strike_y = px(metrics.ascent()) - px(metrics.strikethrough_position());
        let strike_h = px(metrics.strikethrough_thickness()).max(1.0);
        let row_lines = table
            .rows
            .iter()
            .map(|r| (r.line.saturating_sub(first_line), r.len))
            .collect();
        Self {
            grid: Grid::new(&col_w, &row_h, m),
            rows,
            row_lines,
            margin_top: (6.0 * k).round(),
            margin_bottom: (4.0 * k).round(),
            natural_width,
            strike_y,
            strike_h,
            fold: RefCell::new(None),
            active: active.map(|a| (a.row, a.col)),
        }
    }

    /// 열 내용 너비 (테스트·로그용).
    pub fn column_widths(&self) -> Vec<f64> {
        let m = self.grid.metrics;
        self.grid
            .col_x
            .windows(2)
            .map(|w| w[1] - w[0] - m.border - 2.0 * m.pad_x)
            .collect()
    }

    #[cfg(test)]
    pub fn width(&self) -> f64 {
        self.grid.width()
    }

    #[cfg(test)]
    pub fn row_heights(&self) -> Vec<f64> {
        self.grid.row_y.windows(2).map(|w| w[1] - w[0]).collect()
    }
}

/// 셀 글자 모양 → Pango 속성. 취소선은 넣지 않는다 (직접 그린다, [`CellView::strikes`]).
fn cell_attrs(cell: &Cell, mono: &str, accent: &gdk::RGBA) -> pango::AttrList {
    let attrs = pango::AttrList::new();
    let c16 = |v: f32| (v.clamp(0.0, 1.0) * 65535.0) as u16;
    for r in &cell.runs {
        let (s, e) = (r.text.start as u32, r.text.end as u32);
        let add = |mut a: pango::Attribute| {
            a.set_start_index(s);
            a.set_end_index(e);
            attrs.insert(a);
        };
        if r.style & run_style::STRONG != 0 {
            add(pango::AttrInt::new_weight(pango::Weight::Bold).into());
        }
        if r.style & run_style::EMPH != 0 {
            add(pango::AttrInt::new_style(pango::Style::Italic).into());
        }
        if r.style & run_style::CODE != 0 {
            add(pango::AttrString::new_family(mono).into());
            add(pango::AttrFloat::new_scale(CELL_CODE_SCALE).into());
        }
        if r.style & run_style::LINK != 0 {
            add(pango::AttrInt::new_underline(pango::Underline::Single).into());
            add(pango::AttrColor::new_foreground(
                c16(accent.red()),
                c16(accent.green()),
                c16(accent.blue()),
            )
            .into());
        }
    }
    attrs
}

impl TableBlock {
    /// 셀 글자 아래에 원문 범위 `marks`를 `color`로 칠한다 (찾기 결과 EDIT-9, 여러 칸 선택 TBL-5).
    fn paint_marks(
        &self,
        snap: &gtk::Snapshot,
        (x0, y0): (f64, f64),
        marks: &Marks,
        color: &gdk::RGBA,
    ) {
        let g = &self.grid;
        for (rel, src) in marks {
            let Some(ri) = self.row_lines.iter().position(|(l, _)| l == rel) else {
                continue;
            };
            for (ci, v) in self.rows[ri].iter().enumerate() {
                let Some(r) = v.cell.display_range(src.clone()) else {
                    continue;
                };
                let (cx, cy, _, _) = g.content(ri, ci);
                for (lx, ly, lw, lh) in text_segments(&v.layout, r) {
                    let rr = graphene::Rect::new(
                        (x0 + cx + lx) as f32 - 1.0,
                        (y0 + cy + v.dy + ly) as f32,
                        lw as f32 + 2.0,
                        lh as f32,
                    );
                    snap.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(rr, 2.0));
                    snap.append_color(color, &rr);
                    snap.pop();
                }
            }
        }
    }

    /// 인라인 코드 바탕 (MD-3). 본문 태그 배경처럼 화면 줄 높이만큼, 모서리를 둥글리지 않고 칠한다.
    fn paint_code(&self, snap: &gtk::Snapshot, (x0, y0): (f64, f64), color: &gdk::RGBA) {
        for (ri, views) in self.rows.iter().enumerate() {
            for (ci, v) in views.iter().enumerate() {
                if v.code_boxes.is_empty() {
                    continue;
                }
                let (cx, cy, _, _) = self.grid.content(ri, ci);
                let cy = cy + v.dy;
                for (lx, ly, lw, lh) in &v.code_boxes {
                    // 끝을 정수 px로: 줄바꿈된 코드의 위아래 상자가 겹치거나 벌어지면 반투명 색이라 줄로 보인다.
                    let (l, t) = ((x0 + cx + lx).round(), (y0 + cy + ly).round());
                    let (r, b) = ((x0 + cx + lx + lw).round(), (y0 + cy + ly + lh).round());
                    snap.append_color(
                        color,
                        &graphene::Rect::new(l as f32, t as f32, (r - l) as f32, (b - t) as f32),
                    );
                }
            }
        }
    }

    /// 격자 그리기: 머리글 배경 → 인라인 코드 바탕 → 찾기 결과·선택 바탕 → 글자(활성 칸은 조합 글자를 끼워) → 캐럿 → 테두리.
    fn paint(
        &self,
        snap: &gtk::Snapshot,
        x: f32,
        y: f32,
        c: &BlockColors,
        marks: &Marks,
        edit: Option<&CellEdit>,
    ) {
        let g = &self.grid;
        let (x0, y0) = (x as f64, y as f64 + self.margin_top);
        let w = g.width() as f32;
        let h = g.height() as f32;
        let rect = |rx: f64, ry: f64, rw: f64, rh: f64| {
            graphene::Rect::new((x0 + rx) as f32, (y0 + ry) as f32, rw as f32, rh as f32)
        };
        // 머리글 배경 (TBL-1 "머리글 행 강조").
        if g.row_y.len() > 1 {
            snap.append_color(&c.head_bg, &rect(0.0, 0.0, w as f64, g.row_y[1] + 1.0));
        }
        // 인라인 코드 바탕 (MD-3): 찾기 결과가 가려지지 않게 그보다 먼저.
        self.paint_code(snap, (x0, y0), &c.code_bg);
        // 찾기 결과 (EDIT-9)·여러 칸 선택 (TBL-5): 셀 글자 아래에.
        self.paint_marks(snap, (x0, y0), marks, &c.find);
        if let Some(e) = edit {
            self.paint_marks(snap, (x0, y0), &e.marks, &c.sel);
        }
        // 격자 편집 중인 칸: 조합 글자를 끼운 레이아웃 (MD-R5)과 캐럿 자리 (원문 글자 기준 바이트).
        let active = self.active.zip(edit);
        let mut caret: Option<(f64, f64, f64)> = None;
        // 글자.
        for (ri, views) in self.rows.iter().enumerate() {
            for (ci, v) in views.iter().enumerate() {
                // 열 정렬(TBL-1 `:---:`)은 Pango 레이아웃 정렬로 한다 (레이아웃 너비 = 열 너비).
                let (cx, cy, _, _) = g.content(ri, ci);
                let cy = cy + v.dy;
                snap.save();
                snap.translate(&graphene::Point::new((x0 + cx) as f32, (y0 + cy) as f32));
                let mut layout = v.layout.clone();
                if let Some((_, e)) = active.filter(|(rc, _)| *rc == (ri, ci)) {
                    let base = e.text.as_deref().unwrap_or(&v.cell.text);
                    if e.text.is_some() {
                        let l = v.layout.copy();
                        l.set_text(base);
                        l.set_attributes(None);
                        layout = l;
                    }
                    let len = base.len();
                    let at = e.caret.map(|k| k.min(len));
                    if let Some(sel) = &e.sel {
                        let r = sel.start.min(len)..sel.end.min(len);
                        for (lx, ly, lw, lh) in text_segments(&layout, r) {
                            snap.append_color(
                                &c.sel,
                                &graphene::Rect::new(lx as f32, ly as f32, lw as f32, lh as f32),
                            );
                        }
                    }
                    let mut caret_at = at;
                    if let (Some(pre), Some(k)) =
                        (e.preedit.as_deref().filter(|p| !p.is_empty()), at)
                    {
                        let mut t = base.to_string();
                        t.insert_str(k, pre);
                        let l = v.layout.copy();
                        l.set_text(&t);
                        let attrs = pango::AttrList::new();
                        let mut u = pango::AttrInt::new_underline(pango::Underline::Single);
                        u.set_start_index(k as u32);
                        u.set_end_index((k + pre.len()) as u32);
                        attrs.insert(u);
                        l.set_attributes(Some(&attrs));
                        for (lx, ly, lw, lh) in text_segments(&l, k..k + pre.len()) {
                            snap.append_color(
                                &c.preedit_bg,
                                &graphene::Rect::new(lx as f32, ly as f32, lw as f32, lh as f32),
                            );
                        }
                        caret_at = Some(k + pre.len());
                        layout = l;
                    }
                    if let Some(k) = caret_at {
                        let r = layout.index_to_pos(k as i32);
                        caret = Some((x0 + cx + px(r.x()), y0 + cy + px(r.y()), px(r.height())));
                    }
                }
                snap.append_layout(&layout, &c.text);
                for s in &v.strikes {
                    for (lx, ly, lw, _) in text_segments(&v.layout, s.clone()) {
                        snap.append_color(
                            &c.text,
                            &graphene::Rect::new(
                                lx as f32,
                                (ly + self.strike_y).round() as f32,
                                lw as f32,
                                self.strike_h.round() as f32,
                            ),
                        );
                    }
                }
                snap.restore();
            }
        }
        // 테두리 (1px).
        for cx in &g.col_x {
            snap.append_color(&c.border, &rect(*cx, 0.0, 1.0, h as f64));
        }
        snap.append_color(&c.border, &rect(g.width() - 1.0, 0.0, 1.0, h as f64));
        for ry in &g.row_y {
            snap.append_color(&c.border, &rect(0.0, *ry, w as f64, 1.0));
        }
        snap.append_color(&c.border, &rect(0.0, g.height() - 1.0, w as f64, 1.0));
        // 캐럿 (편집 영역 캐럿과 같은 색·굵기 1px). GTK 캐럿은 숨긴 원문 줄 위에 있어 CSS로 숨긴다 (ui/preview.rs).
        if let Some((cx, cy, ch)) = caret {
            snap.append_color(
                &c.caret,
                &graphene::Rect::new(cx.round() as f32, cy as f32, 1.0, ch as f32),
            );
        }
    }
}

impl BlockView for TableBlock {
    fn height(&self) -> i32 {
        (self.margin_top + self.grid.height() + self.margin_bottom).ceil() as i32
    }

    fn draw(&self, snap: &gtk::Snapshot, x: f32, y: f32, c: &BlockColors) {
        self.paint(snap, x, y, c, &[], None);
    }

    fn draw_marked(&self, snap: &gtk::Snapshot, x: f32, y: f32, c: &BlockColors, marks: &Marks) {
        self.paint(snap, x, y, c, marks, None);
    }

    fn draw_edit(
        &self,
        snap: &gtk::Snapshot,
        x: f32,
        y: f32,
        c: &BlockColors,
        marks: &Marks,
        edit: &CellEdit,
    ) {
        self.paint(snap, x, y, c, marks, Some(edit));
    }

    fn grid_box(&self) -> Option<(f64, f64, f64, f64)> {
        Some((0.0, self.margin_top, self.grid.width(), self.grid.height()))
    }

    fn hit(&self, x: f64, y: f64) -> (usize, u32) {
        let gy = y - self.margin_top;
        let (ri, ci) = self.grid.hit(x, gy);
        let (line, len) = self.row_lines.get(ri).copied().unwrap_or((0, 0));
        let Some(v) = self.rows.get(ri).and_then(|r| r.get(ci)) else {
            return (line, len);
        };
        let (cx, cy, _, _) = self.grid.content(ri, ci);
        let lx = ((x - cx) * pango::SCALE as f64) as i32;
        let ly = ((gy - cy - v.dy).max(0.0) * pango::SCALE as f64) as i32;
        let (_, idx, trailing) = v.layout.xy_to_index(lx, ly);
        let mut disp = idx.max(0) as usize;
        if trailing > 0 {
            disp += v.cell.text[disp.min(v.cell.text.len())..]
                .chars()
                .take(trailing as usize)
                .map(char::len_utf8)
                .sum::<usize>();
        }
        let disp = disp.min(v.cell.text.len());
        (line, v.cell.source_at(disp).min(len))
    }

    fn line_y(&self, rel_line: usize) -> Option<i32> {
        let g = &self.grid;
        let ri = match self.row_lines.iter().position(|(l, _)| *l == rel_line) {
            Some(r) => r,
            // 구분 줄 = 머리글 아래 경계.
            None if rel_line == 1 => 1,
            None => return None,
        };
        let y = g.row_y.get(ri).copied().unwrap_or(0.0);
        Some((self.margin_top + y).round() as i32)
    }

    fn fold_px(&self, folded: &[i32]) -> Rc<[i32]> {
        if let Some((f, v)) = self.fold.borrow().as_ref()
            && **f == *folded
        {
            return v.clone();
        }
        let v: Rc<[i32]> = fold_pixels(self.height(), folded, |r| self.line_y(r)).into();
        *self.fold.borrow_mut() = Some((folded.into(), v.clone()));
        v
    }
}

/// 레이아웃 안 바이트 범위의 화면 줄별 (x, 그 줄 위 y, 너비, 줄 높이) (레이아웃 기준 px). 취소선과 찾기 결과.
fn text_segments(layout: &pango::Layout, r: std::ops::Range<usize>) -> Vec<(f64, f64, f64, f64)> {
    let mut out = Vec::new();
    let mut it = layout.iter();
    loop {
        if let Some(line) = it.line_readonly() {
            let ls = line.start_index() as usize;
            let le = ls + line.length() as usize;
            let (a, b) = (r.start.max(ls), r.end.min(le));
            if a < b {
                let (_, lr) = it.line_extents();
                let xa = line.index_to_x(a as i32, false);
                let xb = line.index_to_x(b as i32, false);
                let (x0, x1) = (xa.min(xb), xa.max(xb));
                out.push((px(lr.x() + x0), px(lr.y()), px(x1 - x0), px(lr.height())));
            }
        }
        if !it.next_line() {
            break;
        }
    }
    out
}

// ---- 긴 코드 블록 접기 (MD-14) ----------------------------------------------

/// 막대 글자의 왼쪽 들여쓰기 px: 코드 블록 글자와 같은 자리 (ui/preview.rs `CODE_INSET`).
const FOLD_TEXT_INSET: f64 = 8.0;
/// 막대 높이 / 본문 글자 크기 (본문 14px에 26px: 코드 줄 하나보다 조금 높게, 누르기 쉽게).
const FOLD_BAR_EM: f64 = 26.0 / 14.0;

/// 접은 코드 블록 자리에 그리는 막대 "⋯ N줄 더 보기" (MD-14). 코드 블록 배경은 접은 줄에도 이어 그리므로(`Deco::CodeBg`)
/// 막대는 그 위에 위 구분선과 글자만 그린다. 누르면 숨은 첫 줄 처음으로 (단위 안 줄 0, 바이트 0).
pub struct FoldBar {
    layout: pango::Layout,
    /// 찾기 결과 개수를 쓸 레이아웃 (같은 글꼴, 그릴 때 글자를 바꿈).
    count: pango::Layout,
    height: i32,
    /// 구분선 너비 (쓸 수 있는 너비, 모르면 글자 너비 + 여백).
    width: f64,
}

impl FoldBar {
    pub fn build(
        fold: &CodeFold,
        ctx: &pango::Context,
        base: &FontBase,
        avail: Option<f64>,
    ) -> Self {
        let desc = scaled(&base.body, 12.0 / 14.0);
        let layout = pango::Layout::new(ctx);
        layout.set_font_description(Some(&desc));
        layout.set_text(&fold_label(fold.hidden));
        let count = pango::Layout::new(ctx);
        count.set_font_description(Some(&desc));
        let height = (base.size_px * FOLD_BAR_EM).round().max(16.0) as i32;
        let natural = px(layout.extents().1.width()) + 2.0 * FOLD_TEXT_INSET;
        Self {
            layout,
            count,
            height,
            width: avail.unwrap_or(natural).max(natural),
        }
    }

    fn paint(&self, snap: &gtk::Snapshot, x: f32, y: f32, c: &BlockColors, found: usize) {
        snap.append_color(
            &c.border,
            &graphene::Rect::new(x, y, self.width as f32, 1.0),
        );
        let (_, lr) = self.layout.extents();
        let th = px(lr.height());
        let ty = y as f64 + 1.0 + ((self.height as f64 - 1.0 - th) / 2.0).max(0.0);
        let tx = x as f64 + FOLD_TEXT_INSET;
        snap.save();
        snap.translate(&graphene::Point::new(tx as f32, ty as f32));
        snap.append_layout(&self.layout, &c.muted);
        snap.restore();
        if found == 0 {
            return;
        }
        // 숨은 줄에 찾기 결과가 있으면 개수를 찾기 색 바탕에 (EDIT-9: 칠할 글자가 접혀 보이지 않으므로).
        self.count.set_text(&format!("찾은 결과 {found}개"));
        let (_, cr) = self.count.extents();
        let (cw, ch) = (px(cr.width()), px(cr.height()));
        let cx = tx + px(lr.width()) + 10.0;
        let rect = graphene::Rect::new(
            (cx - 4.0) as f32,
            (ty + (th - ch) / 2.0 - 1.0) as f32,
            (cw + 8.0) as f32,
            (ch + 2.0) as f32,
        );
        let rr = gsk::RoundedRect::from_rect(rect, 3.0);
        snap.push_rounded_clip(&rr);
        snap.append_color(&c.find, &rect);
        snap.pop();
        snap.save();
        snap.translate(&graphene::Point::new(
            cx as f32,
            (ty + (th - ch) / 2.0) as f32,
        ));
        snap.append_layout(&self.count, &c.text);
        snap.restore();
    }
}

impl BlockView for FoldBar {
    fn height(&self) -> i32 {
        self.height
    }

    fn draw(&self, snap: &gtk::Snapshot, x: f32, y: f32, c: &BlockColors) {
        self.paint(snap, x, y, c, 0);
    }

    /// 숨은 줄의 찾기 결과: 글자를 칠할 수 없으니 개수만 (`marks`는 결과마다 하나).
    fn draw_marked(&self, snap: &gtk::Snapshot, x: f32, y: f32, c: &BlockColors, marks: &Marks) {
        self.paint(snap, x, y, c, marks.len());
    }

    fn hit(&self, _x: f64, _y: f64) -> (usize, u32) {
        (0, 0)
    }

    /// 받침 줄(숨은 첫 줄)은 막대 맨 위, 나머지 접은 줄은 막대 아래 끝: 아래에서 ↑로 들어오면(닫는 펜스에 커서) 펼친 뒤
    /// 그 줄이 막대 아래 끝 자리에 남고, 막대를 누르거나 위에서 ↓로 들어오면 숨은 첫 줄이 막대 자리에 온다 (MD-R3).
    /// 자리는 그래서 받침 줄이 다 갖는다 ([`fold_pixels`]).
    fn line_y(&self, rel_line: usize) -> Option<i32> {
        Some(if rel_line == 0 { 0 } else { self.height })
    }
}

// ---- 캐시 -----------------------------------------------------------------

struct Entry {
    block: Rc<dyn BlockView>,
    /// 이 블록을 잰 너비 제한 (`None` = 제한 없이 자연 크기).
    avail: Option<i32>,
    /// 자연 너비 (이보다 넓은 창이면 너비가 바뀌어도 그대로 쓴다).
    natural: f64,
    used: StdCell<u32>,
}

/// 줄바꿈 없는 레이아웃에서 공백으로 나눈 단어 중 가장 넓은 것의 너비 (px).
fn widest_word(layout: &pango::Layout, text: &str) -> f64 {
    let x = |i: usize| layout.index_to_pos(i as i32).x() as f64 / pango::SCALE as f64;
    let mut best = 0.0f64;
    let mut start = None;
    for (i, ch) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        match (ch.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                best = best.max((x(i) - x(s)).abs());
                start = None;
            }
            _ => {}
        }
    }
    best.ceil()
}

/// 블록 표시물 캐시. 열쇠는 `Table::key`라 위쪽 줄이 늘고 줄어도 다시 만들지 않는다
/// (블록 안 줄 번호는 단위 첫 줄 기준이다).
///
/// 표시물은 `hit`으로 **줄 기준 바이트**를 돌려주므로, 열쇠가 같은 두 표는 줄 기준 위치도 같아야 다시 쓸 수 있다.
/// `Table::key`는 표가 걸친 줄 전체 원문(첫 줄 들여쓰기·`> ` 같은 접두 포함)과 행마다의 줄 기준 위치로 만들어
/// 이것을 보장한다 (`TableBuilder::finish`). 예전 열쇠는 파서의 표 범위(`|`부터)만 넣어 접두만 다른 표가 섞였다.
#[derive(Default)]
pub struct BlockCache {
    map: HashMap<u64, Entry>,
    generation: u32,
}

impl BlockCache {
    /// 테마·글꼴이 바뀌면 비운다.
    pub fn clear(&mut self) {
        self.map.clear();
    }

    /// 다 쓴 뒤 이번 세대에 쓰지 않은 것을 버린다 (문서 전체를 다시 훑은 뒤에 부른다).
    pub fn prune(&mut self) {
        let g = self.generation;
        self.map.retain(|_, e| e.used.get() == g);
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// 단위 `unit`의 표시물. `avail`: 쓸 수 있는 너비 (`None` = 아직 모름).
    #[allow(clippy::too_many_arguments)]
    pub fn get(
        &mut self,
        analysis: &Analysis,
        unit: &Unit,
        ctx: &pango::Context,
        base: &FontBase,
        accent: &gdk::RGBA,
        avail: Option<i32>,
        active: Option<&Active>,
    ) -> Option<Rc<dyn BlockView>> {
        match unit.kind {
            UnitKind::Table => {
                let table = analysis.table(unit)?;
                let g = self.generation;
                // 격자 편집 중인 칸(TBL-5)이 있으면 다른 표시물: 열쇠에 활성 칸(행, 열, 보이는 원문 범위)을 섞는다. 원문 범위는 같은 글이어도
                // 커서 자리에 따라 다르다 (친 공백 위 커서, `table_edit::cell_span_at`).
                let key = match active {
                    Some(a) => {
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::DefaultHasher::new();
                        (table.key, a).hash(&mut h);
                        h.finish()
                    }
                    None => table.key,
                };
                if let Some(e) = self.map.get(&key) {
                    let fits = |a: Option<i32>| a.is_none_or(|a| e.natural <= a as f64);
                    if e.avail == avail || (fits(e.avail) && fits(avail)) {
                        e.used.set(g);
                        return Some(e.block.clone());
                    }
                }
                let b = TableBlock::build(
                    table,
                    unit.lines.start,
                    ctx,
                    base,
                    accent,
                    avail.map(|a| a as f64),
                    active,
                );
                let natural = b.natural_width;
                if crate::logging::enabled() {
                    crate::logging::log(&format!(
                        "표 격자: 줄 {} 열 너비 {:?} 높이 {} (너비 제한 {avail:?})",
                        unit.lines.start,
                        b.column_widths(),
                        b.height()
                    ));
                }
                let block: Rc<dyn BlockView> = Rc::new(b);
                self.map.insert(
                    key,
                    Entry {
                        block: block.clone(),
                        avail,
                        natural,
                        used: StdCell::new(g),
                    },
                );
                Some(block)
            }
            UnitKind::CodeBlock => {
                let fold = analysis.fold(unit)?;
                let g = self.generation;
                // 막대는 쓸 수 있는 너비만큼 구분선을 긋는다: 너비가 바뀌면 다시 만든다 (싸다).
                if let Some(e) = self.map.get(&fold.key)
                    && e.avail == avail
                {
                    e.used.set(g);
                    return Some(e.block.clone());
                }
                let b = FoldBar::build(fold, ctx, base, avail.map(|a| a as f64));
                crate::logging::log(&format!(
                    "코드 접기 막대: 줄 {} 숨김 {}줄 높이 {}",
                    fold.lines.start,
                    fold.hidden,
                    b.height()
                ));
                let block: Rc<dyn BlockView> = Rc::new(b);
                self.map.insert(
                    fold.key,
                    Entry {
                        block: block.clone(),
                        avail,
                        natural: f64::INFINITY,
                        used: StdCell::new(g),
                    },
                );
                Some(block)
            }
            // 이미지 썸네일(IMG-5)은 ui/image_thumbs.rs가 만든다 (Preview::block_for에서 갈라짐).
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::FileMode;
    use crate::preview::analyze;

    fn ctx() -> pango::Context {
        let fm = pangocairo::FontMap::new();
        let c = fm.create_context();
        pangocairo::functions::context_set_resolution(&c, 96.0);
        c
    }

    fn base() -> FontBase {
        let mut body = pango::FontDescription::from_string("Noto Sans CJK KR");
        body.set_absolute_size(14.0 * pango::SCALE as f64);
        FontBase {
            body,
            mono_family: "monospace".into(),
            size_px: 14.0,
        }
    }

    fn block(text: &str, avail: Option<f64>) -> TableBlock {
        let a = analyze(text, FileMode::Markdown);
        let u = a.units.iter().find(|u| u.kind == UnitKind::Table).unwrap();
        TableBlock::build(
            a.table(u).unwrap(),
            u.lines.start,
            &ctx(),
            &base(),
            &gdk::RGBA::BLUE,
            avail,
            None,
        )
    }

    fn text_width(t: &str, bold: bool) -> f64 {
        let l = pango::Layout::new(&ctx());
        let mut d = scaled(&base().body, TABLE_SCALE);
        if bold {
            d.set_weight(pango::Weight::Bold);
        }
        l.set_font_description(Some(&d));
        l.set_text(t);
        px(l.extents().1.width())
    }

    #[test]
    fn korean_cells_measured_by_pango() {
        // 열 너비 = 그 열 셀들의 Pango 실측 너비 중 최대 (머리글은 굵게). 글자 수로 어림하지 않는다.
        let b = block(
            "| 머리 | ab |\n|---|---|\n| 한글이섞인 셀 | i |\n| x | 가나다라마바사 |\n",
            None,
        );
        let w = b.column_widths();
        let c0 = text_width("머리", true)
            .max(text_width("한글이섞인 셀", false))
            .max(text_width("x", false));
        let c1 = text_width("ab", true).max(text_width("가나다라마바사", false));
        assert_eq!(w, vec![c0.ceil(), c1.ceil()]);
        // 글자 수가 같아도 너비가 다르다 ('iiii' < 'mmmm' < '가나다라').
        let b2 = block("| iiii | mmmm | 가나다라 |\n|---|---|---|\n", None);
        let w2 = b2.column_widths();
        assert!(w2[1] > w2[0] * 1.5, "{w2:?}");
        assert!(w2[2] > w2[0] * 1.5, "{w2:?}");
    }

    #[test]
    fn wide_table_wraps_to_fit() {
        let long = "아주 긴 설명이 들어가는 칸입니다 ".repeat(6);
        let t = format!("| 이름 | 설명 |\n|---|---|\n| 가 | {long} |\n");
        let free = block(&t, None);
        assert!(free.width() > 500.0);
        let fit = block(&t, Some(400.0));
        assert!(fit.width() <= 400.0, "{}", fit.width());
        // 줄바꿈된 행은 더 높다.
        assert!(fit.row_heights()[1] > free.row_heights()[1] * 1.5);
        // 짧은 한글 단어 열("이름")은 음절 사이에서 끊지 않는다: 머리글 행 높이 그대로.
        assert_eq!(fit.row_heights()[0], free.row_heights()[0]);
    }

    #[test]
    fn hit_maps_to_source() {
        let t = "| 환경 | **결과** |\n|:-|-:|\n| Chrome 131 | 재현됨 |\n";
        let b = block(t, None);
        let g = &b.grid;
        // 둘째 행 첫 칸의 왼쪽 위 → 'C' 앞.
        let (x, y, _, _) = g.content(1, 0);
        let (line, byte) = b.hit(x + 1.0, b.margin_top + y + 3.0);
        assert_eq!(line, 2);
        assert_eq!(&t.lines().nth(2).unwrap()[byte as usize..][..1], "C");
        // 머리글 둘째 칸 오른쪽 끝(오른쪽 정렬) → '과' 뒤 (`**` 앞).
        let (x, y, w, _) = g.content(0, 1);
        let (line, byte) = b.hit(x + w - 0.5, b.margin_top + y + 3.0);
        assert_eq!(line, 0);
        assert_eq!(&t.lines().next().unwrap()[byte as usize..], "** |");
        // 줄 위치.
        assert_eq!(b.line_y(0), Some(b.margin_top as i32));
        assert!(b.line_y(2).unwrap() > b.line_y(0).unwrap());
    }

    #[test]
    fn active_cell_shows_raw_text() {
        // 격자 편집 중인 칸(TBL-5)은 기호까지 원문 글자: 그 칸의 클릭은 원문 바이트로 바로 간다 (`**` 안쪽도).
        let t = "| 환경 | **결과** |\n|:-|-:|\n| Chrome 131 | 재현됨 |\n";
        let a = analyze(t, FileMode::Markdown);
        let u = a.units.iter().find(|u| u.kind == UnitKind::Table).unwrap();
        let head = t.lines().next().unwrap();
        let start = head.find("**").unwrap();
        let active = Active {
            row: 0,
            col: 1,
            raw: "**결과**".into(),
            start: start as u32,
            preedit: None,
        };
        let build = |act: Option<&Active>| {
            TableBlock::build(
                a.table(u).unwrap(),
                u.lines.start,
                &ctx(),
                &base(),
                &gdk::RGBA::BLUE,
                None,
                act,
            )
        };
        let b = build(Some(&active));
        let plain = build(None);
        // 원문 글자(`**` 포함)가 보여 칸이 더 넓다.
        let width = |b: &TableBlock| b.grid.content(0, 1).2;
        assert!(width(&b) > width(&plain));
        // 칸 왼쪽 끝 → 여는 `**` 앞 (기호를 뺀 칸이면 '결' 앞, `**` 뒤였다).
        let (x, y, _, _) = b.grid.content(0, 1);
        let (line, byte) = b.hit(x + 0.5, b.margin_top + y + 3.0);
        assert_eq!((line, byte as usize), (0, start));
        // 칸 오른쪽 끝 → 닫는 `**` 뒤.
        let (x, y, w, _) = b.grid.content(0, 1);
        let (_, byte) = b.hit(x + w - 0.5, b.margin_top + y + 3.0);
        assert_eq!(byte as usize, start + "**결과**".len());
        // 다른 칸은 그대로 (기호를 뺀 글자 → 원문 위치).
        let (x, y, _, _) = b.grid.content(1, 0);
        let (line, byte) = b.hit(x + 1.0, b.margin_top + y + 3.0);
        assert_eq!(line, 2);
        assert_eq!(&t.lines().nth(2).unwrap()[byte as usize..][..1], "C");
    }

    #[test]
    fn active_cell_sized_with_preedit() {
        // 조합 중인 활성 칸(D67)은 조합 글자까지 넣어 잰다: 칸이 늘고, 칸 레이아웃은 원문 글자 그대로라 클릭 위치는 원문 바이트.
        let t = "| 안녕 | b |\n|---|---|\n| c | d |\n";
        let a = analyze(t, FileMode::Markdown);
        let u = a.units.iter().find(|u| u.kind == UnitKind::Table).unwrap();
        let start = t.find("안녕").unwrap() as u32;
        let build = |preedit: Option<(usize, String)>, avail: Option<f64>| {
            let active = Active {
                row: 0,
                col: 0,
                raw: "안녕".into(),
                start,
                preedit,
            };
            TableBlock::build(
                a.table(u).unwrap(),
                u.lines.start,
                &ctx(),
                &base(),
                &gdk::RGBA::BLUE,
                avail,
                Some(&active),
            )
        };
        let plain = build(None, None);
        let composing = build(Some(("안녕".len(), " 세계".into())), None);
        let w = |b: &TableBlock| b.column_widths()[0];
        assert!(
            w(&composing) > w(&plain) + 20.0,
            "{} vs {}",
            w(&composing),
            w(&plain)
        );
        // 행 높이는 그대로 (줄바꿈되지 않음).
        assert_eq!(composing.row_heights(), plain.row_heights());
        // 글자 가운데 자리(바이트 1)여도 앞 글자 경계에 끼운다 (패닉 없음).
        let mid = build(Some((1, "가".into())), None);
        assert!(w(&mid) > w(&plain));
        // 빈 조합 글자는 끼우지 않는다.
        assert_eq!(w(&build(Some((0, String::new())), None)), w(&plain));
        // 칸 오른쪽 끝 클릭 → 원문 글자 끝 (조합 글자는 레이아웃에 없다).
        let (x, y, cw, _) = composing.grid.content(0, 0);
        let (line, byte) = composing.hit(x + cw - 0.5, composing.margin_top + y + 3.0);
        assert_eq!((line, byte), (0, start + "안녕".len() as u32));
        // 쓸 너비가 좁으면 조합 글자까지 넣은 글자가 감기는 만큼 행이 높아진다 (격자 아래 줄 자리도 그만큼).
        let narrow = |p: Option<(usize, String)>| build(p, Some(60.0)).row_heights()[0];
        assert!(narrow(Some((6, " 세계 만세".into()))) > narrow(None));
    }

    #[test]
    fn inline_code_background_boxes() {
        // 표 안 인라인 코드에도 바탕을 칠한다 (MD-3): 코드 글자 너비만큼, 코드가 아닌 글자에는 없음, 머리글도.
        let t = "| 열 `head` | 설명 |\n|---|---|\n| 셀 `a \\| b` 뒤 | **`x`**`y` 글 |\n| `코드만` | 보통 |\n";
        let b = block(t, None);
        let boxes = |r: usize, c: usize| &b.rows[r][c].code_boxes;
        for (r, c, n) in [
            (0, 0, 1),
            (0, 1, 0),
            (1, 0, 1),
            (1, 1, 1),
            (2, 0, 1),
            (2, 1, 0),
        ] {
            assert_eq!(boxes(r, c).len(), n, "칸 ({r}, {c}): {:?}", boxes(r, c));
        }
        // 상자 자리 = 그 글자 자리. `\|`에서 나뉜 조각은 하나로 잇는다.
        let v = &b.rows[1][0];
        let at = |s: &str| v.cell.text.find(s).unwrap() as i32;
        let x = |i: i32| px(v.layout.index_to_pos(i).x());
        let (bx, by, bw, bh) = v.code_boxes[0];
        assert_eq!(v.cell.text, "셀 a | b 뒤");
        assert!((bx - x(at("a"))).abs() < 0.01 && (bx + bw - x(at(" 뒤"))).abs() < 0.01);
        assert_eq!((by, bh), (0.0, px(v.layout.extents().1.height())));
        // 칸 안에서 줄바꿈된 코드는 화면 줄마다 하나, 빈틈 없이 이어진다.
        let long = "cell attrs mono accent ".repeat(6);
        let t = format!("| 이름 | 설명 |\n|---|---|\n| 가 | `{long}` |\n");
        let b = block(&t, Some(300.0));
        let bs = &b.rows[1][1].code_boxes;
        assert!(bs.len() >= 3, "{bs:?}");
        for w in bs.windows(2) {
            assert!((w[0].1 + w[0].3 - w[1].1).abs() < 0.01, "{w:?}");
        }
    }

    #[test]
    fn active_cell_has_no_code_background() {
        // 격자 편집 중인 칸(TBL-5)은 백틱까지 원문 글자라 바탕이 없다. 다른 칸은 그대로.
        let t = "| `a` | `b` |\n|---|---|\n";
        let a = analyze(t, FileMode::Markdown);
        let u = a.units.iter().find(|u| u.kind == UnitKind::Table).unwrap();
        let active = Active {
            row: 0,
            col: 0,
            raw: "`a`".into(),
            start: 2,
            preedit: None,
        };
        let b = TableBlock::build(
            a.table(u).unwrap(),
            u.lines.start,
            &ctx(),
            &base(),
            &gdk::RGBA::BLUE,
            None,
            Some(&active),
        );
        assert!(b.rows[0][0].code_boxes.is_empty());
        assert_eq!(b.rows[0][1].code_boxes.len(), 1);
    }

    #[test]
    fn code_only_cell_sits_on_row_baseline() {
        // 코드만 있는 칸은 고정폭 글꼴이라 줄 높이가 다르다: 맨 위가 아니라 옆 칸과 같은 기준선에 놓는다.
        // 모든 칸이 코드인 행도 본문 글꼴 한 줄("가")의 기준선보다 올라가지 않는다.
        let t = "| 이름 | 설명 |\n|---|---|\n| `src/main.rs` | 보통 글자 |\n| `a` | `b` |\n";
        let b = block(t, None);
        let body = pango::Layout::new(&ctx());
        body.set_font_description(Some(&scaled(&base().body, TABLE_SCALE)));
        body.set_text("가");
        // 기준선 위와 아래의 높이.
        let parts = |l: &pango::Layout| {
            let up = px(l.baseline());
            (up, px(l.extents().1.height()) - up)
        };
        for r in [1, 2] {
            let row = &b.rows[r];
            let (up, down) = row
                .iter()
                .map(|v| parts(&v.layout))
                .fold(parts(&body), |m, p| (m.0.max(p.0), m.1.max(p.1)));
            for v in row {
                assert!((v.dy + px(v.layout.baseline()) - up).abs() < 0.01, "행 {r}");
            }
            // 행 높이는 기준선 위로 가장 높은 것 + 아래로 가장 깊은 것뿐이다. 고정폭 글꼴의 아랫부분이 본문보다 얕으면(Noto Sans
            // CJK와 흔한 고정폭 글꼴) 보통 행과 같고, 깊으면(윈도우 CI의 글꼴) 그만큼만 높다.
            assert_eq!(b.grid.content(r, 0).3, (up + down).ceil(), "행 {r}");
        }
        // 내린 칸도 클릭은 그 글자의 원문 위치 (여는 백틱 뒤).
        let (x, y, _, _) = b.grid.content(1, 0);
        let line = t.lines().nth(2).unwrap();
        for dy in [0.5, 8.0, 15.0] {
            let (l, byte) = b.hit(x + 1.0, b.margin_top + y + dy);
            assert_eq!((l, &line[byte as usize..][..3]), (2, "src"));
        }
    }

    #[test]
    fn fold_pixels_cover_block() {
        // 접은 줄 높이 h0를 빼고 나눈 자리 + 줄마다 h0 = 블록 높이: 블록 바로 아래에서 다음 줄이 시작한다.
        let t = "| 환경 | 결과 |\n|:-|-:|\n| Chrome 131 | 재현됨 |\n| Firefox | 정상 |\n";
        let b = block(t, None);
        let px = b.fold_px(&[2, 2, 2, 2]);
        assert_eq!(px.len(), 4);
        assert_eq!(px.iter().sum::<i32>() + 4 * 2, b.height());
        // 줄 위 = 격자 안 그 행의 y (구분 줄은 머리글 아래 경계, 그 다음 행은 h0만큼 밀림).
        let top = |rel: usize| px[..rel].iter().sum::<i32>() + rel as i32 * 2;
        assert_eq!(top(1), b.line_y(1).unwrap());
        assert_eq!(top(2), b.line_y(2).unwrap() + 2);
        assert_eq!(top(3), b.line_y(3).unwrap());
        // 줄마다 접은 높이가 달라도(대체 글꼴, 배율 2에서 0px) 합은 블록 높이: 줄 위는 그 행 y.
        let f = [3, 0, 2, 1];
        let px = b.fold_px(&f);
        assert_eq!(px.iter().sum::<i32>() + f.iter().sum::<i32>(), b.height());
        let top = |rel: usize| px[..rel].iter().sum::<i32>() + f[..rel].iter().sum::<i32>();
        assert_eq!(top(1), b.line_y(1).unwrap());
        assert_eq!(top(3), b.line_y(3).unwrap());
        // 줄 하나(이미지)는 받침 줄에 전부.
        assert_eq!(fold_pixels(100, &[2], |_| Some(6)), vec![98]);
        // 블록이 접은 높이 합보다 낮아도 음수 자리는 없다.
        assert_eq!(
            fold_pixels(3, &[2, 2, 2], |r| Some(r as i32)),
            vec![0, 0, 0]
        );
        assert!(fold_pixels(10, &[], |_| None).is_empty());
    }
}
