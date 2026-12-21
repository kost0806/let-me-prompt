//! GtkTextView에 붙이는 편집 보조 동작: 리스트 이어쓰기(EDIT-7), Tab 들여쓰기(EDIT-6).
//! 표 안 Tab·Enter(TBL-7)는 [`EditState::table_keys`]로 표 편집 모듈(`table_tools`)이 들여쓰기보다 먼저 받는다.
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
    /// 설정: 리스트 자동 이어쓰기 (EDIT-7, SET-4). 열린 창에서도 바뀐다 (SET-7).
    pub list_continuation: Cell<bool>,
    /// 설정: Tab 들여쓰기 단위 (EDIT-6, SET-4). 열린 창에서도 바뀐다 (SET-7).
    pub indent: Cell<&'static str>,
    /// 표 안 키 (TBL-7): 편집 영역 키 처리에서 들여쓰기보다 먼저 부른다. `Stop`이면 키를 먹는다.
    pub table_keys: RefCell<Option<KeyHook>>,
}

/// 편집 영역 키를 먼저 보는 처리기 (키, 수식키 상태).
pub type KeyHook = Box<dyn Fn(gdk::Key, gdk::ModifierType) -> glib::Propagation>;

impl EditState {
    pub fn new(list_continuation: bool, indent: &'static str) -> Rc<Self> {
        Rc::new(Self {
            preedit: RefCell::new(String::new()),
            suppress: Cell::new(false),
            programmatic: Cell::new(false),
            commits: Cell::new(0),
            list_continuation: Cell::new(list_continuation),
            indent: Cell::new(indent),
            table_keys: RefCell::new(None),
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

/// 조합 확정이 버퍼에 들어오기를 기다리는 최대 시간 (닫기 EXIT-9, 넣기·패널 D43 ⑪).
pub const PREEDIT_COMMIT_WAIT: std::time::Duration = std::time::Duration::from_millis(150);

/// reset 뒤 입력기가 확정해 넣었는가: `commits` 뒤로 확정이 들어왔고 지금 조합 중이 아니다.
fn committed_since(state: &EditState, commits: u64) -> bool {
    state.commits.get() != commits && !state.composing()
}

/// 조합 중이면 먼저 확정한 뒤 `then`을 부른다 (D43 ③·⑪). 조합 중이 아니면 바로 부른다.
///
/// 입력기를 reset한다. 확정하는 입력기는 reset 안에서(동기) 넣기도 하고, GNOME Wayland text-input처럼
/// 다음 메인 루프 이후에(비동기) 넣기도 한다. 그래서 바로 넣지 않고:
/// 1. reset 안에서 확정이 들어왔으면 바로 `then`.
/// 2. 아니면 [`PREEDIT_COMMIT_WAIT`]까지 10ms마다 확정을 기다린다. 들어오면 `then`.
/// 3. 끝내 안 들어오면(확정하지 않고 지우는 입력기) 조합 문자열을 직접 넣고 `then` (유니코드 입력 문자열은 빼기 D32).
///
/// 넣을 자리는 `then` 안에서 정하므로, 늦게 온 확정도 넣을 자리 앞에 들어가고 직접 넣기와 겹치지 않는다
/// (기다림을 넘겨 더 늦게 오는 확정은 막지 못한다: 닫기 경로와 같은 한계).
/// `valid`가 거짓이면(그사이 문서가 통째로 바뀜) 직접 넣지 않는다. 창이 사라지면 `then`도 부르지 않는다.
pub fn settle_preedit(
    view: &gtk::TextView,
    state: &Rc<EditState>,
    why: &str,
    valid: impl Fn() -> bool + 'static,
    then: impl FnOnce() + 'static,
) {
    if !state.composing() || !view.is_editable() {
        then();
        return;
    }
    let pending = state.preedit.borrow().clone();
    let commits = state.commits.get();
    crate::logging::log(&format!("조합 중 {why}: {pending:?} 먼저 확정"));
    view.reset_im_context();
    test_late_commit(view, &pending);
    if committed_since(state, commits) {
        crate::logging::log("조합 확정: reset 안에서 들어옴");
        then();
        return;
    }
    let start = std::time::Instant::now();
    let (view, state) = (view.downgrade(), state.clone());
    let mut then = Some(then);
    glib::timeout_add_local(std::time::Duration::from_millis(10), move || {
        let Some(view) = view.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let done = committed_since(&state, commits);
        if !done && start.elapsed() < PREEDIT_COMMIT_WAIT {
            return glib::ControlFlow::Continue;
        }
        if done {
            crate::logging::log(&format!(
                "조합 확정: 늦게 들어옴 ({:.0}ms)",
                start.elapsed().as_secs_f64() * 1000.0
            ));
        } else if valid() {
            insert_if_not_committed(&view, &state, commits, &pending);
        }
        if let Some(f) = then.take() {
            f();
        }
        glib::ControlFlow::Break
    });
}

/// 시험용 장치: `LMP_TEST_LATE_COMMIT_MS`가 있으면 reset 뒤 그만큼 지나서 조합 문자열을 입력기 확정처럼 커서 자리에 넣는다
/// (GNOME Wayland text-input + ibus-hangul처럼 늦게 확정하는 입력기 흉내, D43 ⑪ 통합 테스트용. 없으면 아무 일도 없음).
fn test_late_commit(view: &gtk::TextView, pending: &str) {
    static MS: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    let ms = *MS.get_or_init(|| {
        std::env::var("LMP_TEST_LATE_COMMIT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
    });
    let Some(ms) = ms else { return };
    if pending.is_empty() || is_unicode_entry_preedit(pending) {
        return;
    }
    let (view, text) = (view.downgrade(), pending.to_owned());
    glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || {
        if let Some(v) = view.upgrade() {
            crate::logging::log(&format!("시험용 늦은 확정: {text:?}"));
            // GtkTextView가 입력기 commit을 받을 때처럼 커서 자리에 사용자 입력으로 넣는다 (확정 횟수에 셈).
            v.buffer().insert_interactive_at_cursor(&text, true);
        }
    });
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
    key.connect_key_pressed(move |_, keyval, _, mods| {
        let Some(view) = view_weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        if !view.is_editable() {
            return glib::Propagation::Proceed;
        }
        // 표 안 Tab·Shift+Tab·Enter (TBL-7). 조합 중이면 처리기가 먼저 확정한 뒤 처리한다.
        if let Some(hook) = state.table_keys.borrow().as_ref()
            && hook(keyval, mods) == glib::Propagation::Stop
        {
            return glib::Propagation::Stop;
        }
        if state.composing() {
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
