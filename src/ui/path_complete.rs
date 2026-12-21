//! `@` 파일 경로 자동 완성 목록 (EDIT-10, D57). 규칙은 [`crate::mention`]에 있고 여기서는 띄우고 넣기만 한다.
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
/// 키·조합 뒤 이만큼 안의 버퍼 변경만 사용자가 친 것으로 본다.
const ARM_WINDOW: std::time::Duration = std::time::Duration::from_millis(500);
/// 낱말 안을 고친 것으로 보는 지우기 길이 상한 (글자).
const MAX_ARM_DELETE: i32 = 8;

/// 사용자가 글자를 치는 키인가: 수식키 없이(Shift만 허용) 글자를 내는 키, BackSpace, Delete.
/// 수식키 자체(누르는 순간 상태에는 아직 그 수식키가 없음)·Insert·화살표 등은 아니다 (Shift+Insert 붙여넣기 등이 열지 않게).
fn typing_key(keyval: gdk::Key, mods: gdk::ModifierType) -> bool {
    let m = keys::effective_mods(mods) - gdk::ModifierType::SHIFT_MASK;
    m.is_empty()
        && (matches!(
            keyval,
            gdk::Key::BackSpace | gdk::Key::Delete | gdk::Key::KP_Delete
        ) || keyval.to_unicode().is_some_and(|c| !c.is_control()))
}

/// 목록을 놓은 기준: (겹침 너비, 높이, `@` x, y, 줄 높이).
type Placed = (i32, i32, i32, i32, i32);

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
    /// 사용자가 마지막으로 글자를 치거나 지운 자리 (넣은 글 끝·지운 자리의 버퍼 글자 오프셋). 목록은 커서 앞 `@` 낱말 안에서
    /// 이것이 있을 때만 연다: 커서 이동·프로그램이 넣은 글만으로는 열지 않는다. 닫으면 지운다 (`Esc` 뒤에는 다시 칠 때까지 안 뜸).
    armed: Cell<Option<i32>>,
    /// 마지막 키 (수식키 없이 또는 Shift만). Ctrl·Alt·Super 키(붙여넣기·실행 취소 등)는 지운다.
    last_key: Cell<Option<Instant>>,
    /// 마지막 조합 변화 (Wayland text-input은 확정 글자를 키 없이 보낸다).
    last_preedit: Cell<Option<Instant>>,
    /// 펜스 코드 블록 안인지 본 줄 처음 오프셋과 그 값 (같은 줄에서 치는 동안 문서 앞부분을 다시 읽지 않게).
    /// 그 앞이 바뀌거나 목록을 닫으면 지운다.
    fence_cache: Cell<Option<(i32, bool)>>,
    scheduled: Cell<bool>,
    /// 목록은 있지만 `@` 줄이 보이는 영역 밖이라 숨김 (키를 먹지 않는다).
    hidden: Cell<bool>,
    /// 목록이 떠 있는 동안 프레임마다 자리를 확인한다 (스크롤·창 크기·줄바꿈이 바뀌면 다시 놓음).
    tick: RefCell<Option<gtk::TickCallbackId>>,
    /// 마지막으로 놓은 기준: (겹침 너비, 높이, `@` 위젯 x, y, 줄 높이).
    placed: Cell<Option<Placed>>,
    /// 한 번에 보이는 줄 수 (편집 영역이 낮으면 [`ROWS`]보다 적게).
    limit: Cell<usize>,
    /// 폴더 부분 글자 색 (테마 `muted`).
    muted: RefCell<&'static str>,
    /// 설정에서 켜져 있다 (열린 창에서 끄고 켤 수 있다, SET-7). 꺼져 있으면 목록을 열지 않는다.
    enabled: Cell<bool>,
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
        // 편집 영역 밖(안내 줄·창 밖)에 그리지 않는다.
        overlay.set_clip_overlay(&root, true);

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
            armed: Cell::new(None),
            last_key: Cell::new(None),
            last_preedit: Cell::new(None),
            fence_cache: Cell::new(None),
            scheduled: Cell::new(false),
            hidden: Cell::new(false),
            tick: RefCell::new(None),
            placed: Cell::new(None),
            limit: Cell::new(ROWS),
            muted: RefCell::new(palette.muted),
            enabled: Cell::new(true),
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
        // 사용자가 친 글자·지운 자리 (목록을 여는 조건, `armed`). 기본 처리 전이라 위치는 바뀌기 전 값이다.
        let w = self.me.clone();
        buffer.connect_local("insert-text", false, move |args| {
            let s = w.upgrade()?;
            let iter = args.get(1)?.get::<gtk::TextIter>().ok()?;
            s.forget_fence_before(iter.offset());
            // 사용자 입력인지 먼저 보고(큰 붙여넣기에서 글을 복사하지 않게), 그때만 넣는 글을 본다.
            if s.user_edit() {
                let text = args.get(2)?.get::<String>().ok()?;
                s.armed
                    .set(Some(iter.offset() + text.chars().count() as i32));
            }
            None
        });
        let w = self.me.clone();
        buffer.connect_local("delete-range", false, move |args| {
            let s = w.upgrade()?;
            let a = args.get(1)?.get::<gtk::TextIter>().ok()?;
            let b = args.get(2)?.get::<gtk::TextIter>().ok()?;
            let (a, b) = if a.offset() <= b.offset() {
                (a, b)
            } else {
                (b, a)
            };
            s.forget_fence_before(a.offset());
            // 낱말 안을 고친 것만: 짧고 공백·줄바꿈이 없는 범위. 낱말 뒤 구분자(줄 합치기 BackSpace·Delete)는 아니다.
            if s.user_edit()
                && b.offset() - a.offset() <= MAX_ARM_DELETE
                && !a.slice(&b).chars().any(char::is_whitespace)
            {
                s.armed.set(Some(a.offset()));
            }
            None
        });
        // 붙여넣기(Ctrl+V·Shift+Insert·Ctrl+Shift+V·가운데 클릭·파일 넣기의 글자 붙여넣기)는 모두
        // `gtk_text_buffer_paste_clipboard` → 넣은 뒤 같은 처리 안에서 `paste-done`으로 끝난다: 넣은 글로는 열지 않는다.
        let w = self.me.clone();
        buffer.connect_paste_done(move |_, _| {
            if let Some(s) = w.upgrade() {
                s.armed.set(None);
            }
        });
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = self.me.clone();
        key.connect_key_pressed(move |_, keyval, _, mods| {
            if let Some(s) = w.upgrade() {
                s.last_key.set(typing_key(keyval, mods).then(Instant::now));
                // Ctrl·Alt·Super 키(실행 취소 등)는 조합 기록도 지운다: ibus-hangul은 Ctrl+Z에서 조합을 확정하고 키를 넘기므로
                // 방금 바뀐 조합 때문에 실행 취소가 사용자 편집으로 세지 않게 (리뷰 3).
                let m = keys::effective_mods(mods);
                if m.intersects(
                    gdk::ModifierType::CONTROL_MASK
                        | gdk::ModifierType::ALT_MASK
                        | gdk::ModifierType::SUPER_MASK,
                ) {
                    s.last_preedit.set(None);
                }
            }
            glib::Propagation::Proceed
        });
        self.view.add_controller(key);
        // 조합이 끝나면(확정·취소) 확정된 글자로 다시 본다.
        let w = self.me.clone();
        self.view.connect_preedit_changed(move |_, p| {
            if let Some(s) = w.upgrade() {
                s.last_preedit.set(Some(Instant::now()));
                if p.is_empty() {
                    s.schedule();
                }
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
                    let Some((at, e)) = s.pick(None, i) else {
                        return;
                    };
                    // 조합 중이면 먼저 확정한다 (D43 ③): 넣기의 커서 옮기기가 입력기를 reset해 조합 글자가 사라지거나
                    // 넣은 경로 뒤에 붙지 않게. 확정한 글자까지 그 `@` 낱말로 보고 바꾼다.
                    let w = s.me.clone();
                    super::behavior::settle_preedit(
                        &s.view,
                        &s.state,
                        "경로 넣기",
                        || true,
                        move || {
                            if let Some(s) = w.upgrade() {
                                s.insert(at, &e);
                            }
                        },
                    );
                });
            });
            row.add_controller(click);
        }
    }

    /// 설정 "@ 파일 경로 자동 완성"을 끄거나 켠다 (SET-7). 끄면 떠 있는 목록을 닫는다.
    pub fn set_enabled(&self, on: bool) {
        if self.enabled.replace(on) && !on {
            self.close();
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
        self.armed.set(None);
        self.fence_cache.set(None);
        if self.shown.borrow_mut().take().is_some() {
            self.root.set_visible(false);
            self.hidden.set(false);
            self.placed.set(None);
            if let Some(t) = self.tick.borrow_mut().take() {
                t.remove();
            }
            crate::logging::log("경로 완성: 닫기");
        }
    }

    /// 버퍼가 `at`에서 바뀐다 (`len`: 넣는 글자 수, 지우면 0). 사용자가 친 것이면 `armed`에 둔다.
    /// `at` 앞이 바뀌면 펜스 판단을 다시 한다.
    fn forget_fence_before(&self, at: i32) {
        if self.fence_cache.get().is_some_and(|(ls, _)| at < ls) {
            self.fence_cache.set(None);
        }
    }

    /// 지금 버퍼 변경이 사용자가 친 것인가: 프로그램이 넣은 것이 아니고, 방금(500ms 안) 글자를 내는 키·BackSpace·Delete가
    /// 왔거나 조합이 바뀌었다 (Wayland text-input은 확정 글자를 키 없이 보낸다).
    fn user_edit(&self) -> bool {
        let recent = |t: Option<Instant>| t.is_some_and(|t| t.elapsed() < ARM_WINDOW);
        !self.state.suppress.get()
            && !self.state.programmatic.get()
            && (recent(self.last_key.get())
                || recent(self.last_preedit.get())
                || self.state.composing())
    }

    /// 버퍼·커서가 바뀌면 그 프레임을 그리기 전에 한 번 본다 (같은 프레임의 여러 변경을 묶음).
    fn schedule(&self) {
        if !self.enabled.get() || self.scheduled.replace(true) {
            return;
        }
        let w = self.me.clone();
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let Some(s) = w.upgrade()
                && s.scheduled.replace(false)
                && s.enabled.get()
            {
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
        // 목록도 없고 방금 친 글자도 없으면 열 일이 없다 (줄을 읽지 않음).
        if self.armed.get().is_none() && self.shown.borrow().is_none() {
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
        // 이미 이 `@`의 목록이 떠 있거나, 사용자가 방금 이 낱말 안에서 치거나 지웠을 때만 (커서 이동·불러온 글로는 열지 않음).
        let open_here = self.shown.borrow().as_ref().is_some_and(|s| s.at == at)
            || self
                .armed
                .get()
                .is_some_and(|p| p > at && p <= cursor.offset());
        if !open_here {
            self.close();
            return;
        }
        let ls = line_start.offset();
        let fenced = match self.fence_cache.get() {
            Some((l, v)) if l == ls => v,
            _ => {
                let doc = buffer.text(&buffer.start_iter(), &line_start, true);
                let v = crate::markdown::in_fenced_code(&doc);
                self.fence_cache.set(Some((ls, v)));
                v
            }
        };
        if fenced || mention::in_inline_code(&before[..tok.at]) {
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
            let was = shown.as_ref().is_some_and(|s| s.at == at);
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
            self.ensure_tick();
            self.place(true);
        } else {
            drop(shown);
            self.place(false);
        }
    }

    /// 목록이 떠 있는 동안 프레임마다 자리를 본다.
    fn ensure_tick(&self) {
        if self.tick.borrow().is_some() {
            return;
        }
        let w = self.me.clone();
        let id = self.view.add_tick_callback(move |_, _| match w.upgrade() {
            Some(s) => {
                s.place(false);
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        *self.tick.borrow_mut() = Some(id);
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

    /// `@` 글자 아래(공간이 없으면 위)에 둔다. `force`가 아니면 기준(크기·`@` 자리)이 그대로일 때 아무것도 하지 않는다.
    /// `@` 줄이 보이는 영역 밖이면(조금도 안 보이면) 숨기고 키를 먹지 않는다 (다시 보이면 그 자리에).
    fn place(&self, force: bool) {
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
        let sig = (ow, oh, ox, oy, rect.height());
        if !force && self.placed.get() == Some(sig) {
            return;
        }
        self.placed.set(Some(sig));
        let vis = self.view.visible_rect();
        if rect.y() + rect.height() <= vis.y() || rect.y() >= vis.y() + vis.height() {
            self.root.set_visible(false);
            self.hidden.set(true);
            return;
        }
        self.hidden.set(false);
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
        // 아래 > 위 차례로 다 들어가는 쪽, 둘 다 모자라면 넓은 쪽에 들어가는 만큼만 (D57: 목록은 편집 영역 안에 그린다).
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
        // 몰려 온 키 사이에 예약된 확인이 아직 돌지 않았으면 먼저 돌린다 (낡은 목록으로 넣지 않게).
        if self.scheduled.replace(false) {
            self.update();
        }
        if self.shown.borrow().is_none()
            || self.hidden.get()
            || self.state.composing()
            || !keys::effective_mods(mods).is_empty()
        {
            return glib::Propagation::Proceed;
        }
        match keyval {
            gdk::Key::Up | gdk::Key::KP_Up => self.step(-1),
            gdk::Key::Down | gdk::Key::KP_Down => self.step(1),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter | gdk::Key::Tab => {
                let sel = self.shown.borrow().as_ref().map(|s| s.sel);
                match sel.and_then(|i| self.pick(Some(i), 0)) {
                    Some((at, e)) if self.insert(at, &e) => glib::Propagation::Stop,
                    _ => glib::Propagation::Proceed,
                }
            }
            gdk::Key::Escape => {
                // EXIT-3: Esc는 창을 닫지 않는다. 목록만 닫고(`armed`도 지움) 그 낱말에서 글자를 다시 칠 때까지 띄우지 않는다.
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

    /// 고른 결과: `sel`이 있으면 그 번호, 없으면 보이는 `row`째 줄. (`@` 자리, 항목).
    fn pick(&self, sel: Option<usize>, row: usize) -> Option<(i32, Entry)> {
        let shown = self.shown.borrow();
        let sh = shown.as_ref()?;
        let data = self.data.borrow();
        let Data::Ready(es) = &*data else { return None };
        let idx = sel.unwrap_or(sh.top + row);
        sh.results.get(idx).map(|&n| (sh.at, es[n].clone()))
    }

    /// `at`의 `@` 낱말을 `@경로`로 바꾼다 (커서 뒤는 경로 끝과 겹치는 앞부분만, `mention::plan`). 실행 취소 한 번으로 되돌아간다.
    /// 커서 앞이 이제 그 `@` 낱말이 아니면 넣지 않고 거짓 (키는 그대로 보낸다).
    fn insert(&self, at: i32, e: &Entry) -> bool {
        if !self.view.is_editable() || self.state.composing() {
            return false;
        }
        let buffer = self.view.buffer();
        let cursor = buffer.iter_at_mark(&buffer.get_insert());
        let mut line_start = cursor;
        line_start.set_line_offset(0);
        let before = buffer.text(&line_start, &cursor, true);
        let still = mention::token_before(&before)
            .is_some_and(|t| line_start.offset() + before[..t.at].chars().count() as i32 == at);
        if !still {
            return false;
        }
        let mut line_end = cursor;
        if !line_end.ends_line() {
            line_end.forward_to_line_end();
        }
        let after = buffer.text(&cursor, &line_end, true);
        let (rest, text, cur) = mention::plan(e, &after);
        let mut end = cursor;
        end.forward_chars(rest as i32);
        let mut start = buffer.iter_at_offset(at + 1);
        let start_off = start.offset();
        self.state.suppress.set(true);
        buffer.begin_user_action();
        buffer.delete(&mut start, &mut end);
        // 늘 동작 둘 이상으로 묶는다 (넣고 끝 공백 하나 지우기, image_input과 같음): 지울 것이 없을 때(빈 질의) 넣기 하나만 남으면
        // GTK 실행 취소가 앞뒤에 친 글과 합쳐 `Ctrl+Z`가 사용자 글까지 되돌린다 (리뷰 3).
        buffer.insert(&mut start, &format!("{text} "));
        let mut sp = start;
        sp.backward_char();
        buffer.delete(&mut sp, &mut start);
        buffer.end_user_action();
        self.state.suppress.set(false);
        let start = buffer.iter_at_offset(start_off + cur as i32);
        buffer.place_cursor(&start);
        self.view.scroll_mark_onscreen(&buffer.get_insert());
        crate::logging::log(&format!("경로 완성: 넣기 {}", e.path));
        if e.dir {
            // 그 안을 이어 고른다: 그사이 확정 글자로 거른 결과가 없어 닫혔어도(조합 중 클릭) 다시 열리게.
            self.armed.set(Some(start.offset()));
        } else {
            self.close();
        }
        true
    }
}
