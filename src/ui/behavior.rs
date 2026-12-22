//! GtkTextView에 붙이는 편집 보조 동작: 리스트 이어쓰기(EDIT-7), Tab 들여쓰기(EDIT-6).
//! 표 안 Tab·Enter(TBL-7)는 [`EditState::table_keys`]로 표 편집 모듈(`table_tools`)이 들여쓰기보다 먼저 받는다.
//! 규칙 자체는 [`crate::editing`]에 있고 여기서는 버퍼에 적용만 한다. 조합 추적은 [`super::ime`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};

use super::ime::Composition;
use crate::editing::{self, NewlineAction};

/// 편집 상태 공유값.
pub struct EditState {
    /// 편집 영역의 조합 상태 ([`super::ime`]): EXIT-9, 넣기·패널의 조합 확정, EDIT 보조 동작 억제용.
    pub ime: Rc<Composition>,
    /// 프로그램이 버퍼를 바꾸는 중 (보조 동작이 다시 걸리지 않게).
    pub suppress: Cell<bool>,
    /// 프로그램이 넣는 중이지만 보조 동작은 그대로 두는 넣기 (이미지 링크). 입력기 확정으로 세지 않는다.
    pub programmatic: Cell<bool>,
    /// 설정: 리스트 자동 이어쓰기 (EDIT-7, SET-4). 열린 창에서도 바뀐다 (SET-7).
    pub list_continuation: Cell<bool>,
    /// 설정: Tab 들여쓰기 단위 (EDIT-6, SET-4). 열린 창에서도 바뀐다 (SET-7).
    pub indent: Cell<&'static str>,
    /// 표 안 키 (TBL-7): 편집 영역 키 처리에서 들여쓰기보다 먼저 부른다. `Stop`이면 키를 먹는다.
    pub table_keys: RefCell<Option<KeyHook>>,
}

/// 편집 영역 키를 먼저 보는 처리기 (키, 수식키 상태, 키 이벤트).
pub type KeyHook =
    Box<dyn Fn(gdk::Key, gdk::ModifierType, Option<&gdk::Event>) -> glib::Propagation>;

impl EditState {
    pub fn new(list_continuation: bool, indent: &'static str) -> Rc<Self> {
        Rc::new(Self {
            ime: Composition::new(""),
            suppress: Cell::new(false),
            programmatic: Cell::new(false),
            list_continuation: Cell::new(list_continuation),
            indent: Cell::new(indent),
            table_keys: RefCell::new(None),
        })
    }
    /// 조합 글자가 화면에 있다 (확정했지만 입력기가 아직 지우지 않은 것도: 줄을 다시 칠하지 않는 MD-R5 등).
    pub fn composing(&self) -> bool {
        self.ime.composing()
    }
    /// 아직 확정하지 않은 조합 글자가 있다.
    pub fn uncommitted(&self) -> bool {
        self.ime.uncommitted()
    }
}

/// 조합 추적을 편집 영역에 붙인다. 다른 `insert-text` 처리기(프리뷰, 글자 수)보다 먼저 부른다 ([`Composition::attach_view`]).
/// 프로그램이 넣은 것(`suppress`·`programmatic`)은 입력기 확정으로 세지 않는다.
pub fn attach_ime(view: &gtk::TextView, state: &Rc<EditState>) {
    let w = Rc::downgrade(state);
    state.ime.attach_view(view, move || {
        w.upgrade()
            .is_some_and(|s| !s.suppress.get() && !s.programmatic.get())
    });
}

pub fn attach(view: &gtk::TextView, state: &Rc<EditState>) {
    // 설정이 꺼져 있어도 붙여 두고 처리기 안에서 본다: 열린 창에서 켤 수 있다 (SET-7).
    attach_list_continuation(view, state);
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
        if state.suppress.get() || !state.list_continuation.get() {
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
    key.connect_key_pressed(move |ctl, keyval, _, mods| {
        let Some(view) = view_weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        if !view.is_editable() {
            return glib::Propagation::Proceed;
        }
        // 표 안 Tab·Shift+Tab·Enter (TBL-7). 조합 중이면 처리기가 먼저 확정한 뒤 처리한다.
        if let Some(hook) = state.table_keys.borrow().as_ref()
            && hook(keyval, mods, ctl.current_event().as_ref()) == glib::Propagation::Stop
        {
            return glib::Propagation::Stop;
        }
        if state.uncommitted() {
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
    let unit = state.indent.get();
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
