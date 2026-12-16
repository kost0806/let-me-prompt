//! GtkTextView에 붙이는 편집 보조 동작: 리스트 이어쓰기(EDIT-7), Tab 들여쓰기(EDIT-6).
//! 규칙 자체는 [`crate::editing`]에 있고 여기서는 버퍼에 적용만 한다.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::editing::{self, NewlineAction};

/// 편집 상태 공유값.
pub struct EditState {
    /// 지금 조합 중인 글자 (`preedit-changed`로 추적, EXIT-9·EDIT 보조 동작 억제용).
    pub preedit: RefCell<String>,
    /// 프로그램이 버퍼를 바꾸는 중 (보조 동작이 다시 걸리지 않게).
    pub suppress: Cell<bool>,
    /// 프로그램이 넣는 중이지만 보조 동작은 그대로 두는 넣기 (이미지 링크). [`Self::commits`]에 세지 않는다.
    pub programmatic: Cell<bool>,
    /// 입력기가 확정해(commit) 버퍼에 넣은 횟수. 프로그램이 넣은 것(`suppress`·`programmatic`)은 세지 않는다.
    /// GtkTextView는 입력기 commit 신호를 받으면 커서 자리에 글자를 넣으므로 그 넣기를 센다.
    /// 조합 중 닫을 때 입력기가 확정했는지(EXIT-9)를 글 전체 비교가 아니라 이것으로 본다 (그사이 이미지 링크가 들어와도 헷갈리지 않게).
    pub commits: Cell<u64>,
    /// 설정: 리스트 자동 이어쓰기 (EDIT-7, SET-4).
    pub list_continuation: bool,
    /// 설정: Tab 들여쓰기 단위 (EDIT-6, SET-4).
    pub indent: &'static str,
}

impl EditState {
    pub fn new(list_continuation: bool, indent: &'static str) -> Rc<Self> {
        Rc::new(Self {
            preedit: RefCell::new(String::new()),
            suppress: Cell::new(false),
            programmatic: Cell::new(false),
            commits: Cell::new(0),
            list_continuation,
            indent,
        })
    }
    pub fn composing(&self) -> bool {
        !self.preedit.borrow().is_empty()
    }
}

/// GTK 기본 입력기(GtkIMContextSimple)의 유니코드 입력 중 조합 문자열: `u` + 16진수 (D32).
pub fn is_unicode_entry_preedit(s: &str) -> bool {
    s.strip_prefix('u')
        .is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// 입력기가 `commits` 뒤로 확정해 넣지 않았으면 조합 문자열 `pending`을 커서 자리에 직접 넣는다
/// (조합 중 닫기 EXIT-9, 패널 열기, 넣기 D43 ③). 유니코드 입력 문자열은 넣지 않는다 (D32).
pub fn insert_if_not_committed(
    view: &gtk::TextView,
    state: &EditState,
    commits: u64,
    pending: &str,
) {
    if is_unicode_entry_preedit(pending) {
        // D32: GTK 기본 입력기의 유니코드 입력(Ctrl+Shift+U) 중 문자열 `u1234`는 글자가 아니라 입력 과정이다.
        crate::logging::log(&format!("유니코드 입력 중 문자열 {pending:?}은 넣지 않음"));
        return;
    }
    if !pending.is_empty() && state.commits.get() == commits {
        crate::logging::log("입력기가 확정하지 않아 조합 문자열을 직접 넣음");
        view.buffer().insert_at_cursor(pending);
    }
}

/// 조합 중이면 지금 확정한다: 입력기를 reset하고(확정하는 입력기는 이때 버퍼에 넣는다),
/// 확정하지 않고 지우는 입력기면 조합 문자열을 직접 넣는다. 조합 중이었으면 `true`.
/// 넣을 자리를 정하기 전에 부른다 (D43 ③: 조합 중 글자가 넣은 블록 뒤로 가지 않게).
pub fn commit_preedit_now(view: &gtk::TextView, state: &EditState, why: &str) -> bool {
    if !state.composing() || !view.is_editable() {
        return false;
    }
    let pending = state.preedit.borrow().clone();
    let commits = state.commits.get();
    crate::logging::log(&format!("조합 중 {why}: {pending:?} 먼저 확정"));
    view.reset_im_context();
    insert_if_not_committed(view, state, commits, &pending);
    true
}

pub fn attach(view: &gtk::TextView, state: &Rc<EditState>) {
    {
        let state = state.clone();
        view.connect_preedit_changed(move |_, s| {
            *state.preedit.borrow_mut() = s.to_owned();
        });
    }
    {
        let state = state.clone();
        view.buffer().connect_local("insert-text", false, move |_| {
            if !state.suppress.get() && !state.programmatic.get() {
                state.commits.set(state.commits.get().wrapping_add(1));
            }
            None
        });
    }
    if state.list_continuation {
        attach_list_continuation(view, state);
    }
    attach_tab(view, state);
}

/// Enter로 들어간 `\n` 뒤에 리스트 표지를 넣거나 빈 항목을 끝낸다.
/// 키 이벤트가 아니라 버퍼의 `insert-text`(기본 처리 뒤)에 붙인다. 그래서 입력기가
/// 조합을 확정하며 넣은 줄바꿈도 같은 규칙을 따르고, 입력기 처리 순서를 건드리지 않는다.
/// 같은 사용자 동작 안에서 바꾸므로 실행 취소 한 번에 함께 되돌아간다.
fn attach_list_continuation(view: &gtk::TextView, state: &Rc<EditState>) {
    let buffer = view.buffer();
    let state = state.clone();
    let view_weak = view.downgrade();
    buffer.connect_local("insert-text", true, move |args| {
        if state.suppress.get() {
            return None;
        }
        let len = args.get(3)?.get::<i32>().ok()?;
        if len != 1 {
            return None;
        }
        let buffer = args.first()?.get::<gtk::TextBuffer>().ok()?;
        let iter = args.get(1)?.get::<gtk::TextIter>().ok()?;
        let view = view_weak.upgrade()?;
        if !view.is_editable() {
            return None;
        }
        let mut nl = iter;
        if !nl.backward_char() || nl.char() != '\n' {
            return None;
        }
        // nl = 방금 넣은 '\n' 자리. 그 줄의 처음.
        let mut line_start = nl;
        line_start.set_line_offset(0);
        let before = buffer.text(&line_start, &nl, true);
        let doc_before = buffer.text(&buffer.start_iter(), &line_start, true);
        if crate::markdown::in_fenced_code(&doc_before) {
            return None;
        }
        let action = editing::on_newline(&before, iter.ends_line())?;
        state.suppress.set(true);
        match action {
            NewlineAction::Continue(prefix) => {
                let mut at = iter;
                buffer.insert(&mut at, &prefix);
            }
            NewlineAction::EndList => {
                let mut a = line_start;
                let mut b = iter;
                buffer.delete(&mut a, &mut b);
            }
        }
        state.suppress.set(false);
        None
    });
}

const MODS: gdk::ModifierType = gdk::ModifierType::SHIFT_MASK
    .union(gdk::ModifierType::CONTROL_MASK)
    .union(gdk::ModifierType::ALT_MASK)
    .union(gdk::ModifierType::SUPER_MASK)
    .union(gdk::ModifierType::META_MASK);

fn attach_tab(view: &gtk::TextView, state: &Rc<EditState>) {
    let key = gtk::EventControllerKey::new();
    key.set_propagation_phase(gtk::PropagationPhase::Capture);
    let state = state.clone();
    let view_weak = view.downgrade();
    key.connect_key_pressed(move |_, keyval, _, mods| {
        let Some(view) = view_weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        if !view.is_editable() || state.composing() {
            return glib::Propagation::Proceed;
        }
        let m = mods & MODS;
        let outdent = match (keyval, m) {
            (gdk::Key::Tab, gdk::ModifierType::NO_MODIFIER_MASK) => false,
            (gdk::Key::ISO_Left_Tab | gdk::Key::Tab, gdk::ModifierType::SHIFT_MASK) => true,
            _ => return glib::Propagation::Proceed,
        };
        indent(&view.buffer(), outdent, &state);
        view.scroll_mark_onscreen(&view.buffer().get_insert());
        glib::Propagation::Stop
    });
    view.add_controller(key);
}

fn indent(buffer: &gtk::TextBuffer, outdent: bool, state: &EditState) {
    let unit = state.indent;
    let (start, end, has_sel) = match buffer.selection_bounds() {
        Some((a, b)) => (a, b, true),
        None => {
            let i = buffer.iter_at_mark(&buffer.get_insert());
            (i, i, false)
        }
    };
    let first = start.line();
    let mut last = end.line();
    if has_sel && end.starts_line() && last > first {
        last -= 1;
    }
    let line_text = |l: i32| -> String {
        let Some(a) = buffer.iter_at_line(l) else {
            return String::new();
        };
        let mut b = a;
        if !b.ends_line() {
            b.forward_to_line_end();
        }
        buffer.text(&a, &b, true).to_string()
    };
    let is_list = editing::parse_list_item(&line_text(first)).is_some();

    state.suppress.set(true);
    buffer.begin_user_action();
    if !outdent && !has_sel && !is_list {
        // 일반 줄에서 Tab: 커서 자리에 들여쓰기 단위를 넣는다.
        buffer.insert_interactive_at_cursor(unit, true);
    } else {
        for l in first..=last {
            let Some(mut a) = buffer.iter_at_line(l) else {
                continue;
            };
            if outdent {
                let n = editing::outdent_len(&line_text(l), unit);
                if n > 0 {
                    let mut b = a;
                    b.forward_chars(n as i32);
                    buffer.delete_interactive(&mut a, &mut b, true);
                }
            } else if !(a.ends_line() && has_sel) {
                buffer.insert_interactive(&mut a, unit, true);
            }
        }
    }
    buffer.end_user_action();
    state.suppress.set(false);
}
