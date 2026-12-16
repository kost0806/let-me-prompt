//! 라이브 프리뷰 GTK 계층 (MD-*, MD-R*).
//!
//! 무엇을 어떻게 보일지는 [`crate::preview`](순수 모듈)가 정하고, 여기서는
//! 1. 버퍼가 바뀌거나 커서·선택이 움직이면 다시 칠하기를 예약하고 (유휴 시간, 그리기 전에 실행),
//! 2. 줄마다 "지금 칠해진 상태"를 기억해 **바뀐 줄만** 태그를 지웠다 다시 붙이고 (NFR-3),
//! 3. 태그로 못 하는 장식(배경·체크박스 등)을 `snapshot_layer`에 그린다.
//!
//! 버퍼 문자열은 건드리지 않는다. 태그(`invisible` 포함)만 붙였다 뗀다 (INT-5, docs/DEV.md 1번).
//! 예외는 사용자가 체크박스를 누를 때의 `[ ]`↔`[x]` 토글(MD-6)뿐이고, 이건 사용자 편집이다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::{Rc, Weak};
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk};

use crate::markdown::FileMode;
use crate::preview::{Analysis, Deco, LineRender, Style, analyze};
use crate::theme::Palette;

use super::behavior::EditState;
use super::textview::LmpTextView;

/// 본문 글자 크기 (CSS 14px) 기준 비율. §4.7: 제목 1 20px, 제목 2 15.5px, 코드 12.5px, 표 13px.
const H_SCALE: [f64; 6] = [20.0 / 14.0, 15.5 / 14.0, 14.5 / 14.0, 1.0, 1.0, 1.0];
const CODE_SCALE: f64 = 12.5 / 14.0;
const TABLE_SCALE: f64 = 13.0 / 14.0;
/// 편집 영역 좌우 여백 (ui/mod.rs의 set_left_margin과 같은 값).
const MARGIN: i32 = 20;
/// 원문 줄 배경이 글자 밖으로 나오는 폭 (시안: margin 0 -8px).
const BG_OUTSET: f32 = 8.0;
const QUOTE_STEP: i32 = 14;
const CODE_INSET: i32 = 8;
const CHECKBOX: f32 = 14.0;
/// 숨긴 기호의 글자 크기 비율 (14px × 0.02 ≈ 0.3px: 화면에서 사실상 너비 0).
const HIDDEN_SCALE: f64 = 0.02;

/// 바탕 태그 (속성 없음) 개수. 모든 줄 시작에 태그 경계가 오도록 이웃 줄과 다른 바탕 태그를 붙인다.
///
/// GTK 4.14 `GtkTextLayout`은 줄 표시를 만들 때 "직전에 계산한 스타일"을 캐시해 두고, 태그 경계를 만나기
/// 전까지 그 스타일을 쓴다. 검증 루프(wrap loop) 안에서는 이 캐시가 줄을 넘어 이어지는데, 그사이 일부 줄의
/// 표시가 다른 경로(장식을 그리려고 부르는 `iter_location` 등)로 먼저 만들어져 있으면 건너뛴 줄의 끝 스타일
/// 대신 엉뚱한 줄(예: 제목)의 스타일이 다음 줄에 새어 들어간다 (실제로 `1. 번호` 줄이 제목처럼 보였다).
/// 줄 시작마다 태그 경계가 있으면 GTK가 캐시를 버리고 다시 계산한다.
const BASE_TAGS: usize = 3;
const NO_BASE: u8 = u8::MAX;

struct Colors {
    text: gdk::RGBA,
    accent: gdk::RGBA,
    raw_bg: gdk::RGBA,
    code_bg: gdk::RGBA,
    preedit_bg: gdk::RGBA,
    line: gdk::RGBA,
    on_accent: gdk::RGBA,
}

fn rgba(s: &str) -> gdk::RGBA {
    gdk::RGBA::parse(s).unwrap_or(gdk::RGBA::BLACK)
}

impl Colors {
    fn new(p: &Palette) -> Self {
        Self {
            text: rgba(p.text),
            accent: rgba(p.accent),
            raw_bg: rgba(p.raw_line_bg),
            code_bg: rgba(p.code_bg),
            preedit_bg: rgba(p.preedit_bg),
            line: rgba(p.table_border),
            on_accent: rgba(p.editor_bg),
        }
    }
}

struct Inner {
    analysis: Analysis,
    /// 줄마다 지금 버퍼에 칠해져 있는 상태. `None` = 편집으로 흐트러져 다시 칠해야 함.
    applied: Vec<Option<LineRender>>,
    /// 줄마다 붙인 바탕 태그 번호 (`NO_BASE` = 모름). [`BASE_TAGS`] 참고.
    bases: Vec<u8>,
    /// 지금 원문으로 보이는 줄.
    raw: Range<usize>,
    text_dirty: bool,
}

pub struct Preview {
    view: gtk::TextView,
    state: Rc<EditState>,
    mode: FileMode,
    tags: HashMap<Style, gtk::TextTag>,
    base_tags: Vec<gtk::TextTag>,
    inner: RefCell<Inner>,
    colors: RefCell<Colors>,
    scheduled: Cell<bool>,
    /// insert-text/delete-range 앞에서 잰 (줄, 버퍼 줄 수).
    pending_edits: RefCell<Vec<(usize, usize)>>,
    /// 원문↔렌더링 전환 전 커서 줄의 화면 위치 (줄, 보이는 영역 위에서부터의 y).
    /// 다음 레이아웃 뒤 같은 자리로 스크롤을 맞춘다 (MD-R3: 클릭 뒤 화면이 튀지 않게).
    anchor: Cell<Option<(i32, i32)>>,
}

impl Preview {
    /// 버퍼에 처음 내용을 넣은 뒤, 다른 `insert-text` 처리기(behavior)보다 **먼저** 붙여야 한다.
    /// (리스트 이어쓰기가 insert-text 뒤에서 또 글을 넣을 때 줄 추적 순서가 맞도록.)
    pub fn attach(
        view: &LmpTextView,
        state: &Rc<EditState>,
        mode: FileMode,
        palette: &Palette,
    ) -> Rc<Self> {
        let buffer = view.buffer();
        let base_tags = (0..BASE_TAGS)
            .map(|i| {
                let t = gtk::TextTag::new(Some(&format!("lmp-base-{i}")));
                buffer.tag_table().add(&t);
                t
            })
            .collect();
        let tags = create_tags(&buffer);
        let this = Rc::new(Self {
            view: view.clone().upcast(),
            state: state.clone(),
            mode,
            tags,
            base_tags,
            inner: RefCell::new(Inner {
                analysis: analyze("", mode),
                applied: Vec::new(),
                bases: Vec::new(),
                raw: 0..0,
                text_dirty: true,
            }),
            colors: RefCell::new(Colors::new(palette)),
            scheduled: Cell::new(false),
            pending_edits: RefCell::new(Vec::new()),
            anchor: Cell::new(None),
        });
        this.set_palette(palette);
        this.connect_buffer(&buffer);

        {
            let w = Rc::downgrade(&this);
            // behavior의 처리기보다 먼저 불리므로 `state.composing()`은 아직 바뀌기 전 값이다.
            view.connect_preedit_changed(move |v, s| {
                if let Some(p) = w.upgrade() {
                    if s.is_empty() {
                        p.schedule(); // 조합이 끝났다: 미뤄 둔 다시 칠하기 (MD-R5)
                    } else if !p.state.composing() && p.scheduled.get() {
                        // 조합 시작인데 다시 칠하기가 밀려 있다 (예: 클릭 직후 바로 한글 입력):
                        // 지금 칠해 커서 줄을 원문으로 만든 뒤 고정한다.
                        p.render();
                    }
                    v.queue_draw(); // 조합 글자 배경
                }
            });
        }
        {
            let w: Weak<Self> = Rc::downgrade(&this);
            view.set_painter(Box::new(move |v, layer, snap| {
                if let Some(p) = w.upgrade() {
                    p.paint(v, layer, snap);
                }
            }));
        }
        this.attach_checkbox_click();
        this.attach_anchor();
        this.render();
        this
    }

    /// 커서 줄 위치 고정: 프레임 시계의 레이아웃 단계(GTK가 줄 높이를 다시 잰 뒤)에 차이만큼 스크롤한다.
    fn attach_anchor(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.view.connect_map(move |v| {
            let Some(clock) = v.frame_clock() else { return };
            let w = w.clone();
            clock.connect_layout(move |_| {
                if let Some(p) = w.upgrade() {
                    p.restore_anchor();
                }
            });
        });
    }

    fn restore_anchor(&self) {
        let Some((line, rel)) = self.anchor.take() else {
            return;
        };
        let v = &self.view;
        let Some(it) = v.buffer().iter_at_line(line) else {
            return;
        };
        let (y, _) = v.line_yrange(&it);
        let delta = (y - v.visible_rect().y()) - rel;
        if delta != 0
            && let Some(adj) = v.vadjustment()
        {
            let max = (adj.upper() - adj.page_size()).max(0.0);
            let nv = (adj.value() + delta as f64).clamp(0.0, max);
            if (nv - adj.value()).abs() >= 1.0 {
                crate::logging::log(&format!("커서 줄 위치 고정: {delta}px 스크롤"));
                adj.set_value(nv);
            }
        }
    }

    fn connect_buffer(self: &Rc<Self>, buffer: &gtk::TextBuffer) {
        // 편집 전: 어느 줄이 바뀌는지와 줄 수를 잰다.
        let w = Rc::downgrade(self);
        buffer.connect_local("insert-text", false, move |args| {
            let p = w.upgrade()?;
            let iter = args.get(1)?.get::<gtk::TextIter>().ok()?;
            let b = iter.buffer();
            p.pending_edits
                .borrow_mut()
                .push((iter.line().max(0) as usize, b.line_count().max(1) as usize));
            None
        });
        let w = Rc::downgrade(self);
        buffer.connect_local("insert-text", true, move |args| {
            let p = w.upgrade()?;
            let b = args.first()?.get::<gtk::TextBuffer>().ok()?;
            p.after_edit(&b);
            None
        });
        let w = Rc::downgrade(self);
        buffer.connect_local("delete-range", false, move |args| {
            let p = w.upgrade()?;
            let a = args.get(1)?.get::<gtk::TextIter>().ok()?;
            let c = args.get(2)?.get::<gtk::TextIter>().ok()?;
            let b = a.buffer();
            let line = a.line().min(c.line()).max(0) as usize;
            p.pending_edits
                .borrow_mut()
                .push((line, b.line_count().max(1) as usize));
            None
        });
        let w = Rc::downgrade(self);
        buffer.connect_local("delete-range", true, move |args| {
            let p = w.upgrade()?;
            let b = args.first()?.get::<gtk::TextBuffer>().ok()?;
            p.after_edit(&b);
            None
        });
        let w = Rc::downgrade(self);
        buffer.connect_mark_set(move |b, _, mark| {
            if let Some(p) = w.upgrade()
                && (mark == &b.get_insert() || mark == &b.selection_bound())
            {
                p.schedule();
            }
        });
    }

    /// 편집 뒤: 줄 상태 목록을 버퍼 줄에 맞춰 늘이거나 줄이고, 바뀐 근처 줄을 흐트러진 것으로 표시.
    fn after_edit(self: &Rc<Self>, b: &gtk::TextBuffer) {
        let Some((line, before)) = self.pending_edits.borrow_mut().pop() else {
            return;
        };
        let after = b.line_count().max(1) as usize;
        let mut inner = self.inner.borrow_mut();
        inner.text_dirty = true;
        let Inner { applied, bases, .. } = &mut *inner;
        if applied.len() == before && bases.len() == before {
            let at = (line + 1).min(applied.len());
            if after > before {
                applied.splice(at..at, std::iter::repeat_n(None, after - before));
                bases.splice(at..at, std::iter::repeat_n(NO_BASE, after - before));
            } else if before > after {
                let end = (at + (before - after)).min(applied.len());
                applied.drain(at..end);
                bases.drain(at..end);
            }
            let lo = line.saturating_sub(1);
            let hi = (line + 1 + after.saturating_sub(before)).min(applied.len().saturating_sub(1));
            for a in applied.iter_mut().take(hi + 1).skip(lo) {
                *a = None;
            }
        } else {
            // 추적이 어긋났다 (있으면 안 되지만): 전부 다시 칠한다.
            applied.clear();
            bases.clear();
        }
        drop(inner);
        self.schedule();
    }

    /// 다시 칠하기를 예약한다. 이벤트 처리 뒤, 화면을 그리기 전에 한 번만 돈다.
    fn schedule(self: &Rc<Self>) {
        if self.scheduled.replace(true) {
            return;
        }
        let w = Rc::downgrade(self);
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let Some(p) = w.upgrade() {
                p.scheduled.set(false);
                p.render();
            }
            glib::ControlFlow::Break
        });
    }

    fn render(&self) {
        // MD-R5: 조합 중에는 다시 칠하지 않는다 (조합 중인 줄 레이아웃 고정). 조합이 끝나면 다시 예약된다.
        if self.state.composing() {
            return;
        }
        let t0 = Instant::now();
        let buffer = self.view.buffer();
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return;
        };
        let text_changed = inner.text_dirty;
        if text_changed {
            let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
            inner.analysis = analyze(&text, self.mode);
            inner.text_dirty = false;
        }
        let t_parse = t0.elapsed();
        let n = inner.analysis.line_count();
        if inner.applied.len() != n
            || inner.bases.len() != n
            || buffer.line_count().max(1) as usize != n
        {
            inner.applied = vec![None; n];
            inner.bases = vec![NO_BASE; n];
        }

        let ins = buffer.iter_at_mark(&buffer.get_insert());
        let sel = buffer.iter_at_mark(&buffer.selection_bound());
        let (l0, l1) = (ins.line().max(0) as usize, sel.line().max(0) as usize);
        let raw = inner.analysis.raw_lines(l0.min(l1), l0.max(l1));
        let old_raw = inner.raw.clone();
        // 커서만 움직여 원문 줄이 바뀌면, 바뀌기 전 커서 줄의 화면 위치를 기억한다.
        if !text_changed && raw != old_raw && old_raw.start < raw.start && self.view.is_mapped() {
            let (y, h) = self.view.line_yrange(&ins);
            let vis = self.view.visible_rect();
            if y >= vis.y() && y + h <= vis.y() + vis.height() {
                self.anchor.set(Some((ins.line(), y - vis.y())));
                if let Some(c) = self.view.frame_clock() {
                    c.request_phase(gtk::gdk::FrameClockPhase::LAYOUT);
                }
            }
        }

        let mut painted = 0;
        let mut paint = |inner: &mut Inner, line: usize| {
            let r = inner.analysis.resolve(line, raw.contains(&line));
            if inner.applied[line].as_ref() != Some(&r) {
                let prev = if line > 0 {
                    inner.bases[line - 1]
                } else {
                    NO_BASE
                };
                let next = inner.bases.get(line + 1).copied().unwrap_or(NO_BASE);
                let base = (0..BASE_TAGS as u8)
                    .find(|b| *b != prev && *b != next)
                    .unwrap_or(0);
                self.apply_line(&buffer, line, &r, base);
                inner.applied[line] = Some(r);
                inner.bases[line] = base;
                painted += 1;
            }
        };
        if text_changed {
            for line in 0..n {
                paint(&mut inner, line);
            }
        } else {
            for line in old_raw.start.min(n)..old_raw.end.min(n) {
                paint(&mut inner, line);
            }
            for line in raw.clone() {
                paint(&mut inner, line);
            }
        }
        inner.raw = raw;
        drop(inner);
        // 디버그: `LMP_LOG_TAGS=1`이면 태그 상태를 로그에 남긴다 (통합 테스트가 원문/렌더링 상태를 확인하는 데 씀).
        // 형식: `[줄:줄안바이트 '글자' ["태그", ...]]` 태그 경계마다.
        if crate::logging::enabled() && std::env::var_os("LMP_LOG_TAGS").is_some() {
            let mut it = buffer.start_iter();
            let mut out = String::new();
            loop {
                let names: Vec<String> = it
                    .tags()
                    .iter()
                    .filter_map(|t| t.name().map(|n| n.to_string()))
                    .collect();
                out.push_str(&format!(
                    "[{}:{} {:?} {:?}]",
                    it.line(),
                    it.line_index(),
                    it.char(),
                    names
                ));
                if !it.forward_to_tag_toggle(None::<&gtk::TextTag>) {
                    break;
                }
            }
            crate::logging::log(&format!("태그 {out}"));
        }
        self.view.queue_draw();
        if crate::logging::enabled() && (painted > 0 || text_changed) {
            crate::logging::log(&format!(
                "프리뷰: {:.2}ms (분석 {:.2}ms, 다시 칠한 줄 {painted}/{n})",
                t0.elapsed().as_secs_f64() * 1000.0,
                t_parse.as_secs_f64() * 1000.0,
            ));
        }
    }

    fn apply_line(&self, buffer: &gtk::TextBuffer, line: usize, r: &LineRender, base: u8) {
        let li = line as i32;
        let Some(start) = buffer.iter_at_line(li) else {
            return;
        };
        let mut end = start;
        if !end.forward_line() {
            end = buffer.end_iter();
        }
        buffer.remove_all_tags(&start, &end);
        buffer.apply_tag(&self.base_tags[base as usize], &start, &end);
        let total = start.bytes_in_line().max(0) as u32;
        for s in &r.spans {
            let Some(tag) = self.tags.get(&s.style) else {
                continue;
            };
            let a = buffer
                .iter_at_line_index(li, s.start as i32)
                .unwrap_or(start);
            let b = if s.end >= total {
                end
            } else {
                buffer.iter_at_line_index(li, s.end as i32).unwrap_or(end)
            };
            buffer.apply_tag(tag, &a, &b);
        }
    }

    /// 테마가 바뀌면 태그 색과 장식 색을 바꾼다.
    pub fn set_palette(&self, p: &Palette) {
        *self.colors.borrow_mut() = Colors::new(p);
        let fg = |s: Style, c: &str| {
            if let Some(t) = self.tags.get(&s) {
                t.set_foreground_rgba(Some(&rgba(c)));
            }
        };
        fg(Style::Syntax, p.syntax);
        fg(Style::Muted, p.muted);
        fg(Style::CodeFence, p.syntax);
        fg(Style::Link, p.accent);
        fg(Style::Comment, p.muted);
        for d in 1..=3 {
            fg(Style::Quote(d), p.muted);
        }
        if let Some(t) = self.tags.get(&Style::Code) {
            t.set_background_rgba(Some(&rgba(p.code_bg)));
        }
        self.view.queue_draw();
    }

    // --- 장식 그리기 ----------------------------------------------------------

    fn paint(&self, view: &gtk::TextView, layer: gtk::TextViewLayer, snap: &gtk::Snapshot) {
        if layer != gtk::TextViewLayer::BelowText {
            return;
        }
        let Ok(inner) = self.inner.try_borrow() else {
            return;
        };
        let c = self.colors.borrow();
        let buffer = view.buffer();
        let width = view.width() as f32;
        let bg_x = MARGIN as f32 - BG_OUTSET;
        let bg_w = (width - 2.0 * bg_x).max(0.0);
        let vis = view.visible_rect();
        let bottom = vis.y() + vis.height();

        // 보이는 줄을 훑으며 코드 블록 배경 구간과 장식을 모은다.
        let mut decos: Vec<(gtk::TextIter, i32, i32, Deco)> = Vec::new();
        let mut code_runs: Vec<(i32, i32)> = Vec::new();
        let mut run: Option<(i32, i32)> = None;
        let (mut it, _) = view.line_at_y(vis.y());
        loop {
            let line = it.line().max(0) as usize;
            let (y, h) = view.line_yrange(&it);
            if y > bottom {
                break;
            }
            let mut code = false;
            if let Some(Some(r)) = inner.applied.get(line) {
                for d in &r.decos {
                    if *d == Deco::CodeBg {
                        code = true;
                    } else {
                        decos.push((it, y, h, *d));
                    }
                }
            }
            match (&mut run, code) {
                (Some((_, end)), true) => *end = y + h,
                (None, true) => run = Some((y, y + h)),
                (Some(_), false) => code_runs.extend(run.take()),
                (None, false) => {}
            }
            if !it.forward_line() {
                break;
            }
        }
        code_runs.extend(run);
        for (y0, y1) in code_runs {
            fill_rounded(
                snap,
                bg_x,
                y0 as f32,
                bg_w,
                (y1 - y0) as f32,
                6.0,
                &c.code_bg,
            );
        }

        // 원문 줄 배경 (MD-R2).
        if view.is_editable() && inner.raw.start < inner.raw.end {
            let first = buffer.iter_at_line(inner.raw.start as i32);
            let last = buffer.iter_at_line(inner.raw.end as i32 - 1);
            if let (Some(a), Some(b)) = (first, last) {
                let (y0, _) = view.line_yrange(&a);
                let (y1, h1) = view.line_yrange(&b);
                if y1 + h1 >= vis.y() && y0 <= bottom {
                    let h = (y1 + h1 - y0) as f32;
                    fill_rounded(snap, bg_x, y0 as f32, bg_w, h, 4.0, &c.raw_bg);
                }
            }
        }

        for (it, y, h, d) in decos {
            let line = it.line();
            let at = |off: u32| glyph_rect(view, &buffer, line, off);
            match d {
                Deco::Bullet { at: off } => {
                    if let Some(r) = at(off) {
                        let cx = r.x() as f32 + r.width() as f32 / 2.0;
                        let cy = r.y() as f32 + r.height() as f32 / 2.0;
                        fill_rounded(snap, cx - 2.5, cy - 2.5, 5.0, 5.0, 2.5, &c.text);
                    }
                }
                Deco::Checkbox { start, checked, .. } => {
                    if let Some(r) = at(start) {
                        let (x, y) = checkbox_origin(&r);
                        draw_checkbox(snap, x, y, checked, &c);
                    }
                }
                Deco::QuoteBar { depth } => {
                    for k in 0..depth as i32 {
                        let x = (MARGIN + k * QUOTE_STEP) as f32 + 1.0;
                        snap.append_color(
                            &c.line,
                            &graphene::Rect::new(x, y as f32, 3.0, h as f32),
                        );
                    }
                }
                Deco::Rule => {
                    let cy = y as f32 + h as f32 / 2.0;
                    let x0 = MARGIN as f32;
                    let w = (width - 2.0 * x0).max(0.0);
                    snap.append_color(&c.line, &graphene::Rect::new(x0, cy.floor(), w, 1.0));
                }
                Deco::CodeBg => {}
            }
        }

        // 조합 중 글자 배경 (MD-R5). 조합 글자는 커서 자리에 끼워 그려진다: 커서 자리의 글자 위치가
        // 조합 글자의 시작, 조합 커서(GTK가 그리는 캐럿, 보통 조합 글자 끝)가 끝이다.
        // GTK 4.14에는 TextView 조합 글자 모양을 바꾸는 API·CSS 노드가 없어서 밑줄은 입력기가 준 그대로다.
        if self.state.composing() {
            let ins = buffer.iter_at_mark(&buffer.get_insert());
            let start = view.iter_location(&ins);
            let (strong, _) = view.cursor_locations(Some(&ins));
            if strong.x() > start.x() && strong.y() == start.y() {
                fill_rounded(
                    snap,
                    start.x() as f32,
                    start.y() as f32,
                    (strong.x() - start.x()) as f32,
                    start.height() as f32,
                    2.0,
                    &c.preedit_bg,
                );
            }
        }
    }

    // --- 체크박스 클릭 (MD-6) --------------------------------------------------

    fn attach_checkbox_click(self: &Rc<Self>) {
        let g = gtk::GestureClick::new();
        g.set_button(gdk::BUTTON_PRIMARY);
        g.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        g.connect_pressed(move |g, n, x, y| {
            let Some(p) = w.upgrade() else { return };
            let _ = n; // 빠르게 두 번 눌러도 누를 때마다 토글 (두 번째 누름을 GTK 단어 선택에 넘기지 않음)
            if !p.view.is_editable() {
                return;
            }
            if let Some(off) = p.checkbox_at(x, y) {
                g.set_state(gtk::EventSequenceState::Claimed);
                p.toggle_checkbox(off);
            }
        });
        self.view.add_controller(g);
    }

    /// 위젯 좌표 (x, y)가 렌더링된 체크박스 위면 그 `[`의 (줄, 줄 안 바이트).
    fn checkbox_at(&self, x: f64, y: f64) -> Option<(i32, u32)> {
        let v = &self.view;
        let (bx, by) = v.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let (it, _) = v.line_at_y(by);
        let line = it.line();
        let inner = self.inner.try_borrow().ok()?;
        let r = inner.applied.get(line as usize)?.as_ref()?;
        if r.raw {
            return None;
        }
        let buffer = v.buffer();
        for d in &r.decos {
            if let Deco::Checkbox { start, .. } = d {
                let (cx, cy) = checkbox_origin(&glyph_rect(v, &buffer, line, *start)?);
                let pad = 3.0;
                let (fx, fy) = (bx as f32, by as f32);
                if fx >= cx - pad
                    && fx <= cx + CHECKBOX + pad
                    && fy >= cy - pad
                    && fy <= cy + CHECKBOX + pad
                {
                    return Some((line, *start));
                }
            }
        }
        None
    }

    /// `[ ]` ↔ `[x]`. 사용자 편집이므로 실행 취소 한 번으로 되돌릴 수 있다.
    fn toggle_checkbox(&self, (line, start): (i32, u32)) {
        let buffer = self.view.buffer();
        let Some(mut a) = buffer.iter_at_line_index(line, start as i32 + 1) else {
            return;
        };
        let mut b = a;
        b.forward_char();
        let new = if a.char() == ' ' { "x" } else { " " };
        buffer.begin_user_action();
        buffer.delete(&mut a, &mut b);
        buffer.insert(&mut a, new);
        buffer.end_user_action();
    }
}

/// 줄 안 바이트 `off` 글자가 화면에 그려진 자리 (버퍼 좌표).
fn glyph_rect(
    view: &gtk::TextView,
    buffer: &gtk::TextBuffer,
    line: i32,
    off: u32,
) -> Option<gdk::Rectangle> {
    let i = buffer.iter_at_line_index(line, off as i32)?;
    Some(view.iter_location(&i))
}

/// 체크박스 상자의 왼쪽 위 (버퍼 좌표). `r`은 `[` 글자 자리.
fn checkbox_origin(r: &gdk::Rectangle) -> (f32, f32) {
    let x = r.x() as f32 + 1.0;
    let y = r.y() as f32 + (r.height() as f32 - CHECKBOX) / 2.0;
    (x, y.round())
}

fn fill_rounded(snap: &gtk::Snapshot, x: f32, y: f32, w: f32, h: f32, r: f32, color: &gdk::RGBA) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let rect = graphene::Rect::new(x, y, w, h);
    let rr = gsk::RoundedRect::from_rect(rect, r.min(w / 2.0).min(h / 2.0));
    snap.push_rounded_clip(&rr);
    snap.append_color(color, &rect);
    snap.pop();
}

fn draw_checkbox(snap: &gtk::Snapshot, x: f32, y: f32, checked: bool, c: &Colors) {
    let s = CHECKBOX;
    let rect = graphene::Rect::new(x, y, s, s);
    let rr = gsk::RoundedRect::from_rect(rect, 3.0);
    if checked {
        snap.push_rounded_clip(&rr);
        snap.append_color(&c.accent, &rect);
        snap.pop();
        let cr = snap.append_cairo(&rect);
        cr.set_source_rgba(
            c.on_accent.red() as f64,
            c.on_accent.green() as f64,
            c.on_accent.blue() as f64,
            1.0,
        );
        cr.set_line_width(1.8);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        let (x, y) = (x as f64, y as f64);
        cr.move_to(x + 3.5, y + 7.2);
        cr.line_to(x + 6.0, y + 9.8);
        cr.line_to(x + 10.6, y + 4.4);
        let _ = cr.stroke();
    } else {
        snap.append_border(&rr, &[1.5; 4], &[c.accent; 4]);
    }
}

/// 태그를 만든다. 나중에 만든 태그가 우선순위가 높다: 줄 단위(인용·코드·제목) → 글자 단위 → 기호·숨김.
fn create_tags(buffer: &gtk::TextBuffer) -> HashMap<Style, gtk::TextTag> {
    let table = buffer.tag_table();
    let mut map = HashMap::new();
    let mut add = |style: Style, f: &dyn Fn(&gtk::TextTag)| {
        let t = gtk::TextTag::new(Some(&format!("lmp-{style:?}")));
        f(&t);
        table.add(&t);
        map.insert(style, t);
    };
    for d in 1..=3u8 {
        add(Style::Quote(d), &|t| {
            t.set_left_margin(MARGIN + QUOTE_STEP * d as i32);
        });
    }
    add(Style::Comment, &|_| {});
    add(Style::Table, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(TABLE_SCALE);
    });
    add(Style::CodeBlock, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(CODE_SCALE);
        t.set_left_margin(MARGIN + CODE_INSET);
        t.set_right_margin(MARGIN + CODE_INSET);
    });
    add(Style::CodeFence, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(CODE_SCALE);
        t.set_left_margin(MARGIN + CODE_INSET);
        t.set_right_margin(MARGIN + CODE_INSET);
    });
    for h in 1..=6u8 {
        add(Style::Heading(h), &|t| {
            t.set_scale(H_SCALE[h as usize - 1]);
            t.set_weight(700);
            t.set_pixels_below_lines(match h {
                1 => 4,
                2 => 2,
                _ => 1,
            });
        });
    }
    add(Style::Muted, &|_| {});
    add(Style::Strong, &|t| t.set_weight(700));
    add(Style::Emph, &|t| t.set_style(gtk::pango::Style::Italic));
    add(Style::Strike, &|t| {
        // 굵은 글자와 겹치면 GTK 4.14.5에서 취소선이 그려지지 않는다 (pango-view로는 그려짐, 원인 미확인).
        t.set_strikethrough(true);
    });
    add(Style::Link, &|t| {
        t.set_underline(gtk::pango::Underline::Single)
    });
    add(Style::Code, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(CODE_SCALE);
    });
    add(Style::Syntax, &|_| {});
    add(Style::Conceal, &|t| {
        t.set_foreground_rgba(Some(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.001)));
    });
    // `[ ]`·`[x]` 자리를 같은 너비(상자 14px + 간격 약 8px)로: 작은 고정폭 글꼴.
    add(Style::TaskBox, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(0.75);
    });
    add(Style::BulletSlot, &|t| {
        t.set_letter_spacing(4 * gtk::pango::SCALE)
    });
    add(Style::Indent, &|t| {
        t.set_letter_spacing(5 * gtk::pango::SCALE)
    });
    // 숨김: `invisible` 대신 아주 작은 투명 글자. GTK 4.14는 `invisible` 글자를 Pango 레이아웃에서 빼면서도
    // 클릭 위치 → 버퍼 위치(`iter_at_location`), 버퍼 위치 → 화면 위치(`iter_location`) 변환에서는 숨긴 글자를
    // 빼지 않고 원문 바이트 위치를 그대로 써서, 숨긴 기호가 앞에 있으면 클릭한 글자보다 앞쪽에 커서가 간다
    // (MD-R6 위반, 실측). 글자를 레이아웃에 남겨 두면 두 변환이 모두 맞다. docs/DEV.md "숨김 방식".
    add(Style::Hidden, &|t| {
        t.set_scale(HIDDEN_SCALE);
        t.set_foreground_rgba(Some(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.001)));
        t.set_letter_spacing(0);
    });
    map
}
