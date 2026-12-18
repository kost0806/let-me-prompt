//! `@` 파일 경로 자동 완성 목록 (EDIT-10, D56). 규칙은 [`crate::mention`]에 있고 여기서는 띄우고 넣기만 한다.
//!
//! - 목록은 편집 영역 `gtk::Overlay` 위에 겹쳐 그리는 상자다 (찾기 상자와 같은 자리 방식). 포커스를 받지 않는
//!   위젯만 쓰므로 키보드 포커스와 입력기 조합은 편집 영역에 그대로 남는다.
//! - 키(`↑`·`↓`·`Enter`·`Tab`·`Esc`)는 창의 캡처 단계 단축키 처리기가 사용자 단축키를 먼저 본 뒤 [`PathComplete::key`]로 넘긴다.
//! - 파일 목록은 처음 `@` 완성이 필요할 때 작업 스레드에서 한 번 모으고 창이 떠 있는 동안 쓴다.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gdk, gio, glib, graphene};

use crate::mention::{self, Entry};
use crate::theme::Palette;

use super::behavior::EditState;
use super::keys;

/// 한 번에 보이는 줄 수.
const ROWS: usize = 8;
/// 목록 너비 상한 px.
const WIDTH: i32 = 380;
/// 커서 줄과 목록 사이 px.
const GAP: i32 = 4;

enum Data {
    NotStarted,
    Loading,
    Ready(Rc<Vec<Entry>>),
}

/// 지금 떠 있는 목록.
struct Shown {
    /// `@`의 버퍼 글자 오프셋.
    at: i32,
    query: String,
    /// `entries` 번호, 좋은 것 먼저.
    results: Vec<usize>,
    sel: usize,
    /// 보이는 첫 줄 번호.
    top: usize,
    loading: bool,
}

pub struct PathComplete {
    view: gtk::TextView,
    overlay: gtk::Overlay,
    state: Rc<EditState>,
    pub root: gtk::Box,
    rows: Vec<gtk::Label>,
    note: gtk::Label,
    /// 기준 폴더 (작업 폴더). 처음 쓸 때 정한다: `Some(None)` = 쓸 수 없음.
    base: RefCell<Option<Option<PathBuf>>>,
    data: RefCell<Data>,
    shown: RefCell<Option<Shown>>,
    /// `Esc`로 닫은 `@` 낱말 (자리, 질의): 글자를 더 치거나 지울 때까지 다시 띄우지 않는다.
    dismissed: RefCell<Option<(i32, String)>>,
    /// 코드 안인지 본 `@` 자리와 그 값 (같은 `@` 낱말을 치는 동안 문서 앞부분을 다시 읽지 않게).
    code_cache: Cell<Option<(i32, bool)>>,
    scheduled: Cell<bool>,
    /// 한 번에 보이는 줄 수 (편집 영역이 낮으면 [`ROWS`]보다 적게).
    limit: Cell<usize>,
    /// 폴더 부분 글자 색 (테마 `muted`).
    muted: RefCell<&'static str>,
    me: Weak<Self>,
}

impl PathComplete {
    /// `overlay` 위에 목록 상자를 올리고 버퍼·커서·포커스·스크롤을 지켜본다.
    pub fn attach(
        view: &gtk::TextView,
        overlay: &gtk::Overlay,
        state: &Rc<EditState>,
        palette: &'static Palette,
    ) -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("lmp-pathc");
        root.set_halign(gtk::Align::Start);
        root.set_valign(gtk::Align::Start);
        root.set_can_focus(false);
        root.set_focusable(false);
        root.set_visible(false);
        root.update_property(&[gtk::accessible::Property::Label("파일 경로 후보")]);
        let note = gtk::Label::new(Some("찾는 중…"));
        note.add_css_class("lmp-pathc-note");
        note.set_xalign(0.0);
        root.append(&note);
        let mut rows = Vec::with_capacity(ROWS);
        for _ in 0..ROWS {
            let l = gtk::Label::new(None);
            l.add_css_class("lmp-pathc-row");
            l.set_xalign(0.0);
            l.set_use_markup(true);
            l.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            l.set_single_line_mode(true);
            root.append(&l);
            rows.push(l);
        }
        overlay.add_overlay(&root);

        let this = Rc::new_cyclic(|me| Self {
            view: view.clone(),
            overlay: overlay.clone(),
            state: state.clone(),
            root,
            rows,
            note,
            base: RefCell::new(None),
            data: RefCell::new(Data::NotStarted),
            shown: RefCell::new(None),
            dismissed: RefCell::new(None),
            code_cache: Cell::new(None),
            scheduled: Cell::new(false),
            limit: Cell::new(ROWS),
            muted: RefCell::new(palette.muted),
            me: me.clone(),
        });
        this.connect();
        this
    }

    fn connect(self: &Rc<Self>) {
        let buffer = self.view.buffer();
        let w = self.me.clone();
        buffer.connect_changed(move |_| {
            if let Some(s) = w.upgrade() {
                s.schedule();
            }
        });
        let w = self.me.clone();
        buffer.connect_mark_set(move |b, _, mark| {
            if let Some(s) = w.upgrade()
                && *mark == b.get_insert()
            {
                s.schedule();
            }
        });
        // 조합이 끝나면(확정·취소) 확정된 글자로 다시 본다.
        let w = self.me.clone();
        self.view.connect_preedit_changed(move |_, p| {
            if let Some(s) = w.upgrade()
                && p.is_empty()
            {
                s.schedule();
            }
        });
        let focus = gtk::EventControllerFocus::new();
        let w = self.me.clone();
        focus.connect_leave(move |_| {
            if let Some(s) = w.upgrade() {
                s.close();
            }
        });
        self.view.add_controller(focus);
        if let Some(adj) = self.view.vadjustment() {
            let w = self.me.clone();
            adj.connect_value_changed(move |_| {
                if let Some(s) = w.upgrade()
                    && s.shown.borrow().is_some()
                {
                    s.place();
                }
            });
        }
        // 목록 줄을 누르면 넣는다. 줄은 포커스를 받지 않으므로 편집 영역 포커스가 그대로다.
        // 단추를 뗀 뒤 유휴 시간에 넣는다: 누르는 동안 목록을 숨기면 GTK의 눌림 상태 계산이 어긋난다 (Gtk-WARNING).
        for (i, row) in self.rows.iter().enumerate() {
            let click = gtk::GestureClick::new();
            click.set_button(gdk::BUTTON_PRIMARY);
            click.connect_pressed(|g, _, _, _| {
                g.set_state(gtk::EventSequenceState::Claimed);
            });
            let w = self.me.clone();
            click.connect_released(move |_, _, _, _| {
                let w = w.clone();
                glib::idle_add_local_once(move || {
                    let Some(s) = w.upgrade() else { return };
                    let idx = s.shown.borrow().as_ref().map(|sh| sh.top + i);
                    if let Some(idx) = idx {
                        s.insert(idx);
                    }
                });
            });
            row.add_controller(click);
        }
    }

    pub fn set_palette(&self, p: &'static Palette) {
        *self.muted.borrow_mut() = p.muted;
        if self.shown.borrow().is_some() {
            self.render();
        }
    }

    /// 목록을 닫는다 (기록 패널·찾기 상자를 열 때, 포커스가 나갈 때).
    pub fn close(&self) {
        if self.shown.borrow_mut().take().is_some() {
            self.root.set_visible(false);
            crate::logging::log("경로 완성: 닫기");
        }
    }

    /// 버퍼·커서가 바뀌면 그 프레임을 그리기 전에 한 번 본다 (같은 프레임의 여러 변경을 묶음).
    fn schedule(&self) {
        if self.scheduled.replace(true) {
            return;
        }
        let w = self.me.clone();
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let Some(s) = w.upgrade() {
                s.scheduled.set(false);
                s.update();
            }
            glib::ControlFlow::Break
        });
    }

    /// 기준 폴더 (처음 한 번 정함). 작업 폴더가 `/`·홈 폴더·없음이면 `None`.
    fn base(&self) -> Option<PathBuf> {
        if let Some(b) = self.base.borrow().as_ref() {
            return b.clone();
        }
        let cwd = std::env::current_dir().ok();
        let home = std::env::var_os("HOME").map(|h| {
            let p = PathBuf::from(h);
            p.canonicalize().unwrap_or(p)
        });
        let b = cwd.filter(|d| mention::base_ok(d, home.as_deref()) && d.read_dir().is_ok());
        if b.is_none() {
            crate::logging::log("경로 완성: 작업 폴더가 없거나 너무 넓어(/, 홈) 끔");
        }
        *self.base.borrow_mut() = Some(b.clone());
        b
    }

    /// 처음 필요할 때 작업 스레드에서 목록을 모은다.
    fn ensure_started(&self, base: PathBuf) {
        if !matches!(*self.data.borrow(), Data::NotStarted) {
            return;
        }
        *self.data.borrow_mut() = Data::Loading;
        let w = self.me.clone();
        glib::MainContext::default().spawn_local(async move {
            let t = Instant::now();
            // 창을 닫으면 프로세스가 끝나며 이 스레드도 끝난다 (git은 PR_SET_PDEATHSIG로 함께, INT-2).
            let c = gio::spawn_blocking(move || mention::collect(&base)).await;
            let Some(s) = w.upgrade() else { return };
            let c = c.unwrap_or_else(|_| mention::Collected {
                entries: Vec::new(),
                source: mention::Source::Walk,
                truncated: false,
            });
            crate::logging::log(&format!(
                "경로 완성: 모음 {} {}개 ({:.0}ms){}",
                c.source.as_str(),
                c.entries.len(),
                t.elapsed().as_secs_f64() * 1000.0,
                if c.truncated {
                    ", 상한에서 멈춤"
                } else {
                    ""
                }
            ));
            *s.data.borrow_mut() = Data::Ready(Rc::new(c.entries));
            s.schedule();
        });
    }

    fn update(&self) {
        // 조합 중(preedit)에는 확정된 글자로만 거르므로 그대로 둔다 (버퍼에는 조합 글자가 없다).
        if self.state.composing() {
            return;
        }
        let buffer = self.view.buffer();
        if buffer.has_selection() || !self.view.is_editable() || !self.view.is_focus() {
            self.close();
            return;
        }
        let cursor = buffer.iter_at_mark(&buffer.get_insert());
        let mut line_start = cursor;
        line_start.set_line_offset(0);
        let before = buffer.text(&line_start, &cursor, true);
        let Some(tok) = mention::token_before(&before) else {
            self.close();
            return;
        };
        let at = line_start.offset() + before[..tok.at].chars().count() as i32;
        let query = tok.query.to_owned();
        {
            let mut d = self.dismissed.borrow_mut();
            match d.as_ref() {
                Some((da, dq)) if *da == at && *dq == query => {
                    drop(d);
                    self.close();
                    return;
                }
                Some(_) => *d = None,
                None => {}
            }
        }
        let in_code = match self.code_cache.get() {
            Some((a, v)) if a == at => v,
            _ => {
                let doc = buffer.text(&buffer.start_iter(), &line_start, true);
                let v = mention::in_code(&doc, &before[..tok.at]);
                self.code_cache.set(Some((at, v)));
                v
            }
        };
        if in_code {
            self.close();
            return;
        }
        let Some(base) = self.base() else {
            self.close();
            return;
        };
        self.ensure_started(base);
        let entries = match &*self.data.borrow() {
            Data::Ready(e) => Some(e.clone()),
            _ => None,
        };
        let loading = entries.is_none();
        let mut shown = self.shown.borrow_mut();
        let same = shown
            .as_ref()
            .is_some_and(|s| s.at == at && s.query == query && s.loading == loading);
        if !same {
            let results = entries
                .as_ref()
                .map(|e| mention::filter(e, &query, mention::MAX_RESULTS))
                .unwrap_or_default();
            if !loading && results.is_empty() {
                drop(shown);
                self.close();
                return;
            }
            let was = shown.is_some();
            let n = results.len();
            *shown = Some(Shown {
                at,
                query: query.clone(),
                results,
                sel: 0,
                top: 0,
                loading,
            });
            drop(shown);
            let what = if was { "거르기" } else { "열기" };
            if loading {
                crate::logging::log(&format!("경로 완성: {what} {query:?} (찾는 중)"));
            } else {
                crate::logging::log(&format!("경로 완성: {what} {query:?} {n}개"));
            }
            self.render();
        } else {
            drop(shown);
        }
        self.place();
    }

    /// 줄 글자와 고른 줄을 다시 쓴다.
    fn render(&self) {
        let shown = self.shown.borrow();
        let Some(sh) = shown.as_ref() else { return };
        let entries = match &*self.data.borrow() {
            Data::Ready(e) => Some(e.clone()),
            _ => None,
        };
        self.note.set_visible(sh.loading);
        let muted = *self.muted.borrow();
        let limit = self.limit.get();
        for (i, row) in self.rows.iter().enumerate() {
            let idx = sh.top + i;
            let e = entries
                .as_ref()
                .filter(|_| i < limit)
                .and_then(|es| sh.results.get(idx).map(|&n| &es[n]));
            let Some(e) = e else {
                row.set_visible(false);
                continue;
            };
            let (dir, name) = e.parts();
            row.set_markup(&format!(
                "<span foreground=\"{muted}\">{}</span>{}",
                glib::markup_escape_text(dir),
                glib::markup_escape_text(name)
            ));
            row.set_tooltip_text(Some(&e.path));
            if idx == sh.sel {
                row.add_css_class("lmp-sel");
            } else {
                row.remove_css_class("lmp-sel");
            }
            row.set_visible(true);
        }
    }

    /// `@` 글자 아래(공간이 없으면 위)에 둔다.
    fn place(&self) {
        let Some(at) = self.shown.borrow().as_ref().map(|s| s.at) else {
            return;
        };
        let buffer = self.view.buffer();
        let rect = self.view.iter_location(&buffer.iter_at_offset(at));
        let (x, y) =
            self.view
                .buffer_to_window_coords(gtk::TextWindowType::Widget, rect.x(), rect.y());
        let Some(p) = self
            .view
            .compute_point(&self.overlay, &graphene::Point::new(x as f32, y as f32))
        else {
            return;
        };
        let (ox, oy) = (p.x() as i32, p.y() as i32);
        let (ow, oh) = (self.overlay.width(), self.overlay.height());
        let width = WIDTH.min(ow - 2 * GAP).max(120);
        self.root.set_size_request(width, -1);
        // 숨긴 위젯은 높이를 0으로 재므로 먼저 보인다 (같은 프레임 안이라 깜빡이지 않음). 잰 높이에는 여백이 들어가므로 0으로.
        self.root.set_visible(true);
        self.root.set_margin_top(0);
        let (loading, total) = self
            .shown
            .borrow()
            .as_ref()
            .map_or((true, 0), |s| (s.loading, s.results.len()));
        let shown_rows = if loading {
            1
        } else {
            total.min(self.limit.get())
        };
        let want = if loading { 1 } else { total.clamp(1, ROWS) };
        let probe = if loading { &self.note } else { &self.rows[0] };
        let row_h = probe.measure(gtk::Orientation::Vertical, width).1.max(1);
        let (_, h, _, _) = self.root.measure(gtk::Orientation::Vertical, width);
        let pad = (h - shown_rows as i32 * row_h).max(0);
        let below = oy + rect.height() + GAP;
        let room_below = oh - GAP - below;
        let room_above = oy - 2 * GAP;
        let need = |n: usize| pad + n as i32 * row_h;
        let fit = |room: i32| (((room - pad) / row_h).max(1) as usize).min(want);
        // 아래 > 위 차례로 다 들어가는 쪽, 둘 다 모자라면 넓은 쪽에 들어가는 만큼만 (D56: 목록은 편집 영역 안에 그린다).
        let (above, n) = if need(want) <= room_below {
            (false, want)
        } else if need(want) <= room_above {
            (true, want)
        } else if room_above > room_below {
            (true, fit(room_above))
        } else {
            (false, fit(room_below))
        };
        if !loading && n != self.limit.get() {
            self.limit.set(n);
            if let Some(sh) = self.shown.borrow_mut().as_mut()
                && sh.sel >= sh.top + n
            {
                sh.top = sh.sel + 1 - n;
            }
            self.render();
        }
        let y = if above { oy - GAP - need(n) } else { below };
        let left = (ox - 8).clamp(GAP, (ow - width - GAP).max(GAP));
        self.root.set_margin_start(left);
        self.root.set_margin_top(y.max(0));
    }

    /// 목록이 떠 있을 때의 키 (창의 캡처 단계에서 사용자 단축키 다음에 부른다). 목록이 없거나 조합 중이면 그대로 보낸다.
    pub fn key(&self, keyval: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        if self.shown.borrow().is_none()
            || self.state.composing()
            || !keys::effective_mods(mods).is_empty()
        {
            return glib::Propagation::Proceed;
        }
        match keyval {
            gdk::Key::Up | gdk::Key::KP_Up => self.step(-1),
            gdk::Key::Down | gdk::Key::KP_Down => self.step(1),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter | gdk::Key::Tab => {
                let sel = self
                    .shown
                    .borrow()
                    .as_ref()
                    .filter(|s| !s.results.is_empty())
                    .map(|s| s.sel);
                match sel {
                    Some(i) => {
                        self.insert(i);
                        glib::Propagation::Stop
                    }
                    None => glib::Propagation::Proceed,
                }
            }
            gdk::Key::Escape => {
                // EXIT-3: Esc는 창을 닫지 않는다. 목록만 닫고 같은 `@` 낱말에서는 글자를 더 칠 때까지 띄우지 않는다.
                let d = self
                    .shown
                    .borrow()
                    .as_ref()
                    .map(|s| (s.at, s.query.clone()));
                *self.dismissed.borrow_mut() = d;
                self.close();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    }

    fn step(&self, by: isize) -> glib::Propagation {
        {
            let mut shown = self.shown.borrow_mut();
            let Some(sh) = shown.as_mut() else {
                return glib::Propagation::Proceed;
            };
            let n = sh.results.len();
            if n == 0 {
                return glib::Propagation::Proceed;
            }
            sh.sel = (sh.sel as isize + by).rem_euclid(n as isize) as usize;
            if sh.sel < sh.top {
                sh.top = sh.sel;
            } else if sh.sel >= sh.top + self.limit.get() {
                sh.top = sh.sel + 1 - self.limit.get();
            }
        }
        self.render();
        glib::Propagation::Stop
    }

    /// 결과 `idx`번째를 넣는다: `@질의` → `@경로`. 실행 취소 한 번으로 되돌아간다.
    fn insert(&self, idx: usize) {
        let picked = {
            let shown = self.shown.borrow();
            let data = self.data.borrow();
            match (shown.as_ref(), &*data) {
                (Some(sh), Data::Ready(es)) => sh.results.get(idx).map(|&n| (sh.at, es[n].clone())),
                _ => None,
            }
        };
        let Some((at, e)) = picked else { return };
        if !self.view.is_editable() {
            return;
        }
        let buffer = self.view.buffer();
        let mut end = buffer.iter_at_mark(&buffer.get_insert());
        let mut start = buffer.iter_at_offset(at + 1);
        if start.offset() > end.offset() {
            return;
        }
        let text = e.insertion();
        self.state.suppress.set(true);
        buffer.begin_user_action();
        buffer.delete(&mut start, &mut end);
        buffer.insert(&mut start, &text);
        buffer.end_user_action();
        self.state.suppress.set(false);
        buffer.place_cursor(&start);
        self.view.scroll_mark_onscreen(&buffer.get_insert());
        crate::logging::log(&format!("경로 완성: 넣기 {}", e.path));
        if !e.dir {
            self.close();
        }
    }
}
