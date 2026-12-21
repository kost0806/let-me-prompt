//! 찾기·바꾸기 상자 (EDIT-9, D55, 시안 Find.dc.html 안 B).
//!
//! 편집 영역 오른쪽 위에 위 가장자리에 붙어 뜨는 상자 (VS Code처럼). 찾는 대상은 버퍼 원문 그대로다 ([`crate::find`]).
//! - 지금 결과 = 버퍼 선택. 선택이 결과 하나와 같으면 "2/5", 사용자가 커서를 옮겨 선택이 결과가 아니면 "5개".
//! - 다른 결과는 라이브 프리뷰가 호박색으로 칠한다 (격자로 접은 표 안은 칸 글자 아래에, [`Preview::set_find_marks`]).
//! - 지금 결과가 상자 밑에 가려지면 화면을 그만큼 아래로 민다. 문서 맨 위라 더 밀 수 없으면 위 여백을 늘린다.
//! - 칸에서 `Enter` = 다음(바꿀 글 칸에서는 바꾸고 다음), `Shift+Enter` = 이전. 조합하는 중이면 `Enter`는 입력기로.
//! - 바꾸기는 사용자 동작 하나로 묶어 실행 취소 한 번에 되돌아간다. 바꾼 바로 뒤(칸 글을 고치기 전) 칸에서 `Ctrl+Z`는 문서를 되돌린다.
//!
//! 열고 닫는 단축키(`Ctrl+F`·`Ctrl+H`)와 상단 바 버튼, 기록 패널과의 관계는 편집 창(`super::Editor`)이 정한다.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::{Rc, Weak};

use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::find as core;

use super::behavior::{EditState, PREEDIT_COMMIT_WAIT, is_unicode_entry_preedit};
use super::hintbar::FindHint;
use super::icons::{self, Icon};
use super::preview::{FindMarks, Preview};

/// 상자 너비 (시안 380px).
const WIDTH: i32 = 380;
/// 입력 칸 너비 (시안 196px).
const FIELD_W: i32 = 196;
/// 편집 영역 오른쪽 끝에서 띄우는 거리 (스크롤 막대 자리).
const MARGIN_END: i32 = 14;
/// 가려진 결과를 밀 때 결과 위와 상자 아래 사이 여유 px.
const COVER_GAP: i32 = 6;
/// 화면이 멈추기를 기다리는 최대 프레임 (스크롤 애니메이션·프리뷰 따라가기).
const COVER_FRAMES: u32 = 90;
/// 찾기 상자 칸에 글자 없는 클립보드(그림·파일만)를 붙여 넣으려 할 때.
const PASTE_NOTICE: &str = "찾기 칸에는 글자만 붙여 넣을 수 있어요.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Find,
    Replace,
}

impl Mode {
    fn shortcut(self) -> &'static str {
        match self {
            Mode::Find => crate::shortcut::FIND,
            Mode::Replace => crate::shortcut::REPLACE,
        }
    }
}

/// 검색어를 고친 뒤 지금 결과를 정하는 방법.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    /// 검색어를 쳤다: 기준 자리(`anchor`)에서부터 첫 결과를 고른다 (선택을 옮김).
    FromAnchor,
    /// 문서·대소문자 구분이 바뀌었다: 선택은 그대로, 선택이 결과면 그것이 지금 결과.
    Keep,
}

type HintFn = Box<dyn Fn(Option<FindHint>)>;
/// 잠깐 알림: (바꾼 결과인가, 문구). 아니면 경고.
type FlashFn = Box<dyn Fn(bool, &str)>;
type ToggleFn = Box<dyn Fn(bool)>;
type CanEditFn = Box<dyn Fn() -> bool>;

pub struct FindBar {
    pub root: gtk::Box,
    chevron: gtk::Button,
    find_field: gtk::Box,
    pub find: gtk::Text,
    case: gtk::ToggleButton,
    count: gtk::Label,
    prev: gtk::Button,
    next: gtk::Button,
    close_btn: gtk::Button,
    repl_row: gtk::Box,
    repl_field: gtk::Box,
    pub repl: gtk::Text,
    replace_one: gtk::Button,
    replace_all: gtk::Button,

    view: gtk::TextView,
    state: Rc<EditState>,
    preview: Option<Rc<Preview>>,

    open: Cell<bool>,
    mode: Cell<Mode>,
    /// 지금 검색어의 결과 (앞에서부터, 글자 위치).
    hits: RefCell<Rc<Vec<core::Hit>>>,
    /// 결과를 구한 검색어 (조합 글자 포함)와 대소문자 구분.
    searched: RefCell<(String, bool)>,
    /// 버퍼가 바뀌어 결과를 다시 구해야 한다.
    stale: Cell<bool>,
    idle: Cell<bool>,
    /// 검색어를 칠 때 결과를 찾기 시작할 글자 위치 (연 자리, 마지막으로 고른 결과, 사용자가 옮긴 커서).
    anchor: Cell<usize>,
    /// 선택을 우리가 옮기는 중 (`mark-set`에서 기준 자리를 바꾸지 않게).
    selecting: Cell<bool>,
    preedit_find: RefCell<String>,
    preedit_repl: RefCell<String>,
    /// 문서 버퍼를 PRIMARY 선택 클립보드에서 떼어 두었다 (열린 동안, [`Self::detach_primary`]).
    primary_off: Cell<bool>,
    /// 칸의 조합 확정을 기다리는 중 ([`Self::settle_then`]). 그동안 닫기·모드 바꾸기 요청은 받지 않는다.
    settling: Cell<bool>,
    /// 바꾼 뒤 칸에서 `Ctrl+Z`가 문서를 되돌릴 횟수. 칸 글을 고치면 0.
    doc_undo: Cell<u32>,
    /// 마지막으로 로그에 남긴 개수 표기 (같은 줄을 되풀이하지 않게).
    logged: RefCell<String>,
    cover_tick: RefCell<Option<gtk::TickCallbackId>>,
    /// 가려진 결과를 보이려고 늘린 위 여백 px (닫을 때 거둔다).
    room: Cell<i32>,
    on_hint: RefCell<Option<HintFn>>,
    on_flash: RefCell<Option<FlashFn>>,
    on_toggle: RefCell<Option<ToggleFn>>,
    can_edit: RefCell<Option<CanEditFn>>,
    me: Weak<Self>,
}

fn icon_button(icon: Icon, tip: &str, class: &str) -> gtk::Button {
    let tip = &crate::shortcut::shown(tip);
    let b = gtk::Button::new();
    b.set_child(Some(&icons::widget(icon)));
    b.add_css_class(class);
    b.set_tooltip_text(Some(tip));
    b.set_focus_on_click(false);
    b.set_valign(gtk::Align::Center);
    b.update_property(&[gtk::accessible::Property::Label(tip)]);
    b
}

fn field_text(placeholder: &str, label: &str) -> gtk::Text {
    let t = gtk::Text::new();
    t.set_placeholder_text(Some(placeholder));
    t.set_hexpand(true);
    t.set_valign(gtk::Align::Center);
    t.update_property(&[gtk::accessible::Property::Label(label)]);
    t
}

fn text_button(label: &str, tip: &str) -> gtk::Button {
    let b = gtk::Button::with_label(label);
    b.add_css_class("lmp-find-act");
    b.set_tooltip_text(Some(tip));
    b.set_focus_on_click(false);
    b.set_valign(gtk::Align::Center);
    b
}

/// 버퍼 선택 (글자 위치). 선택이 없으면 커서 자리의 빈 범위.
fn selection(b: &gtk::TextBuffer) -> Range<usize> {
    let i = b.iter_at_mark(&b.get_insert()).offset().max(0) as usize;
    let s = b.iter_at_mark(&b.selection_bound()).offset().max(0) as usize;
    i.min(s)..i.max(s)
}

/// 칸의 글에 조합 중인 글자를 커서 자리에 끼운 것. 유니코드 입력 중 문자열(`u1234`)은 글자가 아니라 뺀다 (D32).
fn with_preedit(t: &gtk::Text, pre: &str) -> String {
    let text = t.text().to_string();
    if pre.is_empty() || is_unicode_entry_preedit(pre) {
        return text;
    }
    let pos = (t.position().max(0) as usize).min(text.chars().count());
    let at = text.char_indices().nth(pos).map_or(text.len(), |(b, _)| b);
    let mut q = String::with_capacity(text.len() + pre.len());
    q.push_str(&text[..at]);
    q.push_str(pre);
    q.push_str(&text[at..]);
    q
}

impl FindBar {
    pub fn new(
        view: &gtk::TextView,
        state: &Rc<EditState>,
        preview: Option<Rc<Preview>>,
    ) -> Rc<Self> {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(4)
            .accessible_role(gtk::AccessibleRole::Search)
            .build();
        root.add_css_class("lmp-find");
        root.set_halign(gtk::Align::End);
        root.set_valign(gtk::Align::Start);
        root.set_margin_end(MARGIN_END);
        root.set_size_request(WIDTH, -1);
        root.set_visible(false);
        root.update_property(&[gtk::accessible::Property::Label("찾기와 바꾸기")]);

        let chevron = gtk::Button::new();
        chevron.add_css_class("lmp-find-chev");
        chevron.set_focus_on_click(false);
        chevron.set_valign(gtk::Align::Fill);
        root.append(&chevron);

        let col = gtk::Box::new(gtk::Orientation::Vertical, 4);
        col.set_hexpand(true);
        root.append(&col);

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let find_field = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        find_field.add_css_class("lmp-find-field");
        find_field.set_size_request(FIELD_W, -1);
        let find = field_text("찾기", "찾을 내용");
        find_field.append(&find);
        let case = gtk::ToggleButton::with_label("Aa");
        case.add_css_class("lmp-find-case");
        case.set_focus_on_click(false);
        case.set_valign(gtk::Align::Center);
        case.set_tooltip_text(Some("대소문자 구분"));
        case.update_property(&[gtk::accessible::Property::Label("대소문자 구분")]);
        find_field.append(&case);
        row.append(&find_field);
        let count = gtk::Label::builder()
            .accessible_role(gtk::AccessibleRole::Status)
            .build();
        count.add_css_class("lmp-find-count");
        count.set_hexpand(true);
        count.set_xalign(0.0);
        count.set_ellipsize(gtk::pango::EllipsizeMode::End);
        row.append(&count);
        let prev = icon_button(Icon::ArrowUp, "이전 결과 (Shift+Enter)", "lmp-find-btn");
        row.append(&prev);
        let next = icon_button(Icon::ArrowDown, "다음 결과 (Enter)", "lmp-find-btn");
        row.append(&next);
        let close_btn = icon_button(Icon::Close, "찾기 닫기 (Ctrl+F)", "lmp-find-btn");
        row.append(&close_btn);
        col.append(&row);

        let repl_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let repl_field = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        repl_field.add_css_class("lmp-find-field");
        repl_field.add_css_class("lmp-repl");
        repl_field.set_size_request(FIELD_W, -1);
        let repl = field_text("바꿀 내용", "바꿀 내용");
        repl_field.append(&repl);
        repl_row.append(&repl_field);
        let gap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        gap.set_hexpand(true);
        repl_row.append(&gap);
        let replace_one = text_button("바꾸기", "현재 결과를 바꾸고 다음으로 (Enter)");
        repl_row.append(&replace_one);
        let replace_all = text_button("모두 바꾸기", "모두 바꾸기 (실행 취소 한 번으로 되돌림)");
        repl_row.append(&replace_all);
        repl_row.set_visible(false);
        col.append(&repl_row);

        let this = Rc::new_cyclic(|me| Self {
            root,
            chevron,
            find_field,
            find,
            case,
            count,
            prev,
            next,
            close_btn,
            repl_row,
            repl_field,
            repl,
            replace_one,
            replace_all,
            view: view.clone(),
            state: state.clone(),
            preview,
            open: Cell::new(false),
            mode: Cell::new(Mode::Find),
            hits: RefCell::new(Rc::new(Vec::new())),
            searched: RefCell::new((String::new(), false)),
            stale: Cell::new(false),
            idle: Cell::new(false),
            anchor: Cell::new(0),
            selecting: Cell::new(false),
            preedit_find: RefCell::new(String::new()),
            preedit_repl: RefCell::new(String::new()),
            settling: Cell::new(false),
            primary_off: Cell::new(false),
            doc_undo: Cell::new(0),
            logged: RefCell::new(String::new()),
            cover_tick: RefCell::new(None),
            room: Cell::new(0),
            on_hint: RefCell::new(None),
            on_flash: RefCell::new(None),
            on_toggle: RefCell::new(None),
            can_edit: RefCell::new(None),
            me: me.clone(),
        });
        this.set_mode(Mode::Find);
        this.connect();
        this
    }

    /// 안내 줄 찾기 상태를 알릴 곳 (칸에 포커스가 들어오고 나갈 때).
    pub fn set_on_hint(&self, f: HintFn) {
        *self.on_hint.borrow_mut() = Some(f);
    }

    /// "N곳을 바꿨어요" 잠깐 알림을 띄울 곳.
    pub fn set_on_flash(&self, f: FlashFn) {
        *self.on_flash.borrow_mut() = Some(f);
    }

    /// 열림·닫힘이 바뀔 때 (상단 바 찾기 버튼 눌림 표시).
    pub fn set_on_toggle(&self, f: ToggleFn) {
        *self.on_toggle.borrow_mut() = Some(f);
    }

    /// 지금 문서를 바꿔도 되는가 (읽기 실패로 편집을 막았거나 조합 확정을 기다리는 중이면 아니다).
    pub fn set_can_edit(&self, f: CanEditFn) {
        *self.can_edit.borrow_mut() = Some(f);
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    /// 찾기 상자의 입력 칸에 포커스가 있다.
    pub fn focused(&self) -> bool {
        self.open.get() && (self.find.is_focus() || self.repl.is_focus())
    }

    /// 입력 칸에서 조합하는 중 (`Enter`는 입력기로).
    pub fn composing(&self) -> bool {
        !self.preedit_find.borrow().is_empty() || !self.preedit_repl.borrow().is_empty()
    }

    fn editable(&self) -> bool {
        self.view.is_editable() && self.can_edit.borrow().as_ref().is_none_or(|f| f())
    }

    fn connect(self: &Rc<Self>) {
        let w = self.me.clone();
        self.find.connect_changed(move |_| {
            if let Some(f) = w.upgrade() {
                f.doc_undo.set(0);
                f.refresh(Pick::FromAnchor);
            }
        });
        let w = self.me.clone();
        self.find.connect_preedit_changed(move |_, s| {
            if let Some(f) = w.upgrade() {
                *f.preedit_find.borrow_mut() = s.to_string();
                f.refresh(Pick::FromAnchor);
            }
        });
        // 확정한 글자가 조합 글자와 같으면 이미 들어간 것이다 (기록 검색 창과 같은 처리, D68).
        for (t, repl) in [(&self.find, false), (&self.repl, true)] {
            let w = self.me.clone();
            t.buffer().connect_local("inserted-text", false, move |a| {
                let f = w.upgrade()?;
                let text = a.get(2)?.get::<&str>().ok()?;
                let pre = if repl {
                    &f.preedit_repl
                } else {
                    &f.preedit_find
                };
                if *pre.borrow() == text {
                    pre.borrow_mut().clear();
                }
                None
            });
        }
        let w = self.me.clone();
        self.repl.connect_changed(move |_| {
            if let Some(f) = w.upgrade() {
                f.doc_undo.set(0);
            }
        });
        let w = self.me.clone();
        self.repl.connect_preedit_changed(move |_, s| {
            if let Some(f) = w.upgrade() {
                *f.preedit_repl.borrow_mut() = s.to_string();
            }
        });
        // GtkText 기본 붙여넣기는 글자 형식이 없어도 그림 바이트를 글자로 읽어 붙인다 (기록 검색 창과 같은 처리).
        for t in [&self.find, &self.repl] {
            let w = self.me.clone();
            t.connect_paste_clipboard(move |t| {
                let (_, text, _) = super::image_input::clipboard_kinds(&t.clipboard());
                if !text {
                    t.stop_signal_emission_by_name("paste-clipboard");
                    if let Some(f) = w.upgrade()
                        && let Some(cb) = f.on_flash.borrow().as_ref()
                    {
                        cb(false, PASTE_NOTICE);
                    }
                }
            });
        }
        // 칸 포커스 테두리와 안내 줄 찾기 상태.
        for (t, field, replace_field) in [
            (&self.find, &self.find_field, false),
            (&self.repl, &self.repl_field, true),
        ] {
            let focus = gtk::EventControllerFocus::new();
            let (w, fb) = (self.me.clone(), field.clone());
            focus.connect_enter(move |_| {
                fb.add_css_class("lmp-focus");
                if let Some(f) = w.upgrade() {
                    f.hint(Some(replace_field));
                }
            });
            let (w, fb) = (self.me.clone(), field.clone());
            focus.connect_leave(move |_| {
                fb.remove_css_class("lmp-focus");
                if let Some(f) = w.upgrade() {
                    f.hint(None);
                }
            });
            t.add_controller(focus);
        }
        // 칸의 Enter·Shift+Enter·Ctrl+Z. 캡처 단계: 입력기보다 먼저 받아, 조합 중이면 넘긴다.
        let key = gtk::EventControllerKey::new();
        key.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = self.me.clone();
        key.connect_key_pressed(move |_, keyval, _, mods| match w.upgrade() {
            Some(f) => f.key(keyval, mods),
            None => glib::Propagation::Proceed,
        });
        self.root.add_controller(key);

        let w = self.me.clone();
        self.case.connect_toggled(move |c| {
            if let Some(f) = w.upgrade() {
                crate::logging::log(&format!(
                    "찾기: 대소문자 구분 {}",
                    if c.is_active() { "켬" } else { "끔" }
                ));
                f.refresh(Pick::Keep);
            }
        });
        let w = self.me.clone();
        self.chevron.connect_clicked(move |_| {
            if let Some(f) = w.upgrade() {
                let to = match f.mode.get() {
                    Mode::Find => Mode::Replace,
                    Mode::Replace => Mode::Find,
                };
                f.settle_then("모드 바꾸기", move |f| {
                    f.set_mode(to);
                    f.focus_field(to, true);
                });
            }
        });
        let w = self.me.clone();
        self.prev.connect_clicked(move |_| {
            if let Some(f) = w.upgrade() {
                f.step(false);
            }
        });
        let w = self.me.clone();
        self.next.connect_clicked(move |_| {
            if let Some(f) = w.upgrade() {
                f.step(true);
            }
        });
        let w = self.me.clone();
        self.close_btn.connect_clicked(move |_| {
            if let Some(f) = w.upgrade() {
                f.close();
            }
        });
        let w = self.me.clone();
        self.replace_one.connect_clicked(move |_| {
            if let Some(f) = w.upgrade() {
                f.replace_current();
            }
        });
        let w = self.me.clone();
        self.replace_all.connect_clicked(move |_| {
            if let Some(f) = w.upgrade() {
                f.replace_every();
            }
        });

        // 문서가 바뀌면 결과를 다시 센다 (유휴 시간에 한 번). 선택이 바뀌면 지금 결과와 기준 자리.
        let buffer = self.view.buffer();
        let w = self.me.clone();
        buffer.connect_changed(move |_| {
            if let Some(f) = w.upgrade()
                && f.open.get()
            {
                f.stale.set(true);
                f.schedule();
            }
        });
        // 창이 닫히며 TextView가 unrealize되면 TextView가 PRIMARY 클립보드를 떼므로, 그 전에 다시 붙여 짝을 맞춘다.
        let w = self.me.clone();
        self.view.connect_unrealize(move |_| {
            if let Some(f) = w.upgrade() {
                f.detach_primary(false);
            }
        });
        let w = self.me.clone();
        buffer.connect_mark_set(move |b, _, mark| {
            let Some(f) = w.upgrade() else { return };
            if !f.open.get()
                || f.selecting.get()
                || (mark != &b.get_insert() && mark != &b.selection_bound())
            {
                return;
            }
            f.anchor.set(selection(b).start);
            f.schedule();
        });
    }

    fn hint(&self, field: Option<bool>) {
        let h = field.map(|replace_field| FindHint {
            replace_field,
            close: self.mode.get().shortcut(),
        });
        if let Some(cb) = self.on_hint.borrow().as_ref() {
            cb(h);
        }
    }

    /// 찾기·바꾸기 모드: 바꿀 글 줄, 펼침 화살표, 닫기 단축키 표기.
    fn set_mode(&self, mode: Mode) {
        self.mode.set(mode);
        let replace = mode == Mode::Replace;
        self.repl_row.set_visible(replace);
        self.chevron.set_child(Some(&icons::widget(if replace {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        })));
        let tip = if replace {
            "바꾸기 닫기 (Ctrl+F)"
        } else {
            "바꾸기 (Ctrl+H)"
        };
        self.chevron
            .set_tooltip_text(Some(&crate::shortcut::shown(tip)));
        self.chevron
            .update_property(&[gtk::accessible::Property::Label("바꾸기")]);
        self.chevron
            .update_state(&[gtk::accessible::State::Expanded(Some(replace))]);
        let close = format!("찾기 닫기 ({})", crate::shortcut::shown(mode.shortcut()));
        self.close_btn.set_tooltip_text(Some(&close));
        // 칸에 포커스가 있으면 안내 줄의 닫기 단축키도 바꾼다.
        if self.find.is_focus() {
            self.hint(Some(false));
        } else if self.repl.is_focus() {
            self.hint(Some(true));
        }
        // 열 때·모드를 바꿀 때 상자 높이가 바뀐다 (바꾸기 줄): 지금 결과가 가리는지 다시 본다.
        // 다시 연 뒤 같은 검색어라 결과를 다시 고르지 않을 때도 (닫으며 위 여백을 거뒀으므로).
        if self.open.get() {
            self.watch_cover();
        }
    }

    /// 찾기 모드면 찾을 글 칸, 바꾸기 모드면 (찾을 글이 있으면) 바꿀 글 칸에 포커스를 주고 글을 모두 고른다.
    fn focus_field(&self, mode: Mode, prefer_replace: bool) {
        let to_repl = mode == Mode::Replace && (prefer_replace || !self.find.text().is_empty());
        let t = if to_repl { &self.repl } else { &self.find };
        t.grab_focus();
        t.select_region(0, -1);
    }

    /// 단축키(`Ctrl+F` = 찾기, `Ctrl+H` = 바꾸기)를 눌렀다. 칸에 포커스가 있으면: 같은 모드면 닫고, 다른 모드면 바꾼다.
    /// 편집 영역에 포커스가 있으면 그 모드로 열거나(열려 있으면 칸으로 간다) 선택한 글을 검색어로 쓴다 ([`Self::open`]).
    /// 편집 영역에서 부를 때는 조합을 먼저 확정해야 한다 (부르는 쪽).
    pub fn shortcut_in_box(&self, want: Mode) {
        if self.mode.get() == want {
            self.close();
        } else {
            self.settle_then("모드 바꾸기", move |f| {
                f.set_mode(want);
                f.focus_field(want, false);
                crate::logging::log(&format!("찾기: {} 모드", mode_name(want)));
            });
        }
    }

    /// 칸에서 조합하는 중이면 먼저 그 칸에 확정한 뒤 `then`을 부른다 (조합 중이 아니면 바로).
    /// 포커스를 옮기기 전에 부른다: GNOME Wayland text-input은 늦게 온 확정을 그때 포커스가 있는 위젯에 넣으므로
    /// (D43 ⑪), 확정 전에 편집 영역으로 가면 선택된 지금 결과를 조합 글자로 덮어쓴다.
    /// 칸의 입력기를 reset하고(GtkText는 공개 reset이 없어 커서 자리를 다시 고르면 reset된다)
    /// [`PREEDIT_COMMIT_WAIT`]까지 확정이 칸에 들어오기를 기다린다. 끝내 안 들어오면(확정하지 않고 지우는 입력기)
    /// 조합 문자열을 칸에 직접 넣는다 (유니코드 입력 문자열은 빼기, D32). 기다리는 동안 다른 요청은 버린다.
    pub fn settle_then(&self, why: &str, then: impl FnOnce(&FindBar) + 'static) {
        if self.settling.get() {
            crate::logging::log(&format!(
                "찾기: 조합 확정을 기다리는 중이라 {why} 요청은 버림"
            ));
            return;
        }
        let in_repl = self.preedit_find.borrow().is_empty();
        let pending = if in_repl {
            self.preedit_repl.borrow().clone()
        } else {
            self.preedit_find.borrow().clone()
        };
        if pending.is_empty() {
            then(self);
            return;
        }
        let t = if in_repl { &self.repl } else { &self.find };
        crate::logging::log(&format!("찾기: 조합 중 {why}: {pending:?} 먼저 확정"));
        self.settling.set(true);
        let before = t.text().to_string();
        let pos = t.position();
        t.select_region(pos, pos);
        let start = std::time::Instant::now();
        let w = self.me.clone();
        let mut then = Some(then);
        let mut tick = move || {
            let Some(f) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let t = if in_repl { &f.repl } else { &f.find };
            let pre = if in_repl {
                &f.preedit_repl
            } else {
                &f.preedit_find
            };
            let committed = t.text().as_str() != before;
            let composing = !pre.borrow().is_empty();
            if !(committed && !composing) && start.elapsed() < PREEDIT_COMMIT_WAIT {
                return glib::ControlFlow::Continue;
            }
            if committed {
                crate::logging::log("찾기: 조합 확정이 칸에 들어옴");
            } else if is_unicode_entry_preedit(&pending) {
                crate::logging::log(&format!(
                    "찾기: 유니코드 입력 중 문자열 {pending:?}은 넣지 않음"
                ));
            } else if !composing {
                crate::logging::log("찾기: 입력기가 확정하지 않아 조합 문자열을 칸에 직접 넣음");
                let mut at = pos;
                t.insert_text(&pending, &mut at);
                t.set_position(at);
            } else {
                crate::logging::log("찾기: 조합이 끝나지 않은 채로 넘어감");
            }
            f.settling.set(false);
            if let Some(g) = then.take() {
                g(&f);
            }
            glib::ControlFlow::Break
        };
        if tick() == glib::ControlFlow::Continue {
            glib::timeout_add_local(std::time::Duration::from_millis(10), tick);
        }
    }

    /// 연다 (열려 있으면 그 모드로 바꾸고 칸으로 간다). 편집 영역의 선택이 한 줄이고 200글자 이하이면 검색어로 쓴다.
    pub fn open(&self, mode: Mode) {
        let b = self.view.buffer();
        let sel = selection(&b);
        self.anchor.set(sel.start);
        let seed = (!sel.is_empty())
            .then(|| {
                let s = b.iter_at_offset(sel.start as i32);
                let e = b.iter_at_offset(sel.end as i32);
                core::seed_from_selection(&b.text(&s, &e, true))
            })
            .flatten();
        let was_open = self.open.replace(true);
        self.set_mode(mode);
        if !was_open {
            // 열린 동안 문서 선택(지금 결과)은 PRIMARY 선택을 갖지 않는다: 칸이 글을 고를 때(포커스·모두 고르기) PRIMARY를
            // 가져가면 GtkTextBuffer가 자기 선택을 풀어 지금 결과가 사라진다. 닫을 때 되돌린다.
            self.detach_primary(true);
            self.root.set_visible(true);
            if let Some(cb) = self.on_toggle.borrow().as_ref() {
                cb(true);
            }
        }
        crate::logging::log(&format!(
            "찾기 열기: {}{}",
            mode_name(mode),
            if seed.is_some() {
                " (선택한 글)"
            } else {
                ""
            }
        ));
        self.stale.set(true);
        match seed {
            // 검색어를 바꾸면 `changed`가 기준 자리(선택 시작)에서 다시 찾는다: 선택한 글이 지금 결과가 된다.
            Some(q) if q != self.find.text().as_str() => self.find.set_text(&q),
            _ => self.refresh(Pick::Keep),
        }
        self.focus_field(mode, false);
    }

    /// 닫는다: 칠한 결과를 지우고 편집 영역으로 돌아간다 (선택은 지금 결과에 남는다). 검색어는 다음에 열 때 그대로.
    /// 칸에서 조합 중이면 먼저 칸에 확정한다 ([`Self::settle_then`]).
    pub fn close(&self) {
        if self.open.get() {
            self.settle_then("찾기 닫기", |f| f.close_now());
        }
    }

    /// 문서 버퍼를 PRIMARY 선택 클립보드에서 떼거나(`true`) 다시 붙인다. TextView가 realize 때 붙이고 unrealize 때 떼므로
    /// 그 사이에서만, 짝을 맞춰 부른다 (unrealize 전에는 다시 붙여 둔다: [`Self::connect`]).
    fn detach_primary(&self, off: bool) {
        if self.primary_off.get() == off || !self.view.is_realized() {
            return;
        }
        self.primary_off.set(off);
        let b = self.view.buffer();
        let c = self.view.primary_clipboard();
        if off {
            b.remove_selection_clipboard(&c);
        } else {
            b.add_selection_clipboard(&c);
        }
    }

    fn close_now(&self) {
        if !self.open.replace(false) {
            return;
        }
        self.stop_cover();
        self.root.set_visible(false);
        if let Some(p) = &self.preview {
            p.set_find_marks(None);
            p.release_top_room(self.room.replace(0));
        }
        self.hint(None);
        self.doc_undo.set(0);
        self.detach_primary(false);
        if let Some(cb) = self.on_toggle.borrow().as_ref() {
            cb(false);
        }
        self.view.grab_focus();
        crate::logging::log("찾기 닫기");
    }

    fn key(&self, keyval: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        let m = super::keys::effective_mods(mods);
        let in_find = self.find.is_focus();
        let in_repl = self.repl.is_focus();
        if !(in_find || in_repl) {
            return glib::Propagation::Proceed;
        }
        let enter = matches!(
            keyval,
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
        );
        if enter && (m.is_empty() || m == gdk::ModifierType::SHIFT_MASK) {
            // 조합하는 중이면 Enter는 입력기에 넘겨 먼저 확정하게 한다 (기록 검색 창과 같음).
            if self.composing() {
                crate::logging::log("찾기: 조합 중 Enter → 입력기");
                return glib::Propagation::Proceed;
            }
            if m.is_empty() && in_repl {
                self.replace_current();
            } else {
                self.step(m.is_empty());
            }
            return glib::Propagation::Stop;
        }
        // 바꾸기 모드에서 Tab = 찾을 글 → 바꿀 글, Shift+Tab = 되돌아감 (VS Code처럼). 그 밖의 Tab은 GTK 포커스 이동.
        let tab = matches!(keyval, gdk::Key::Tab | gdk::Key::ISO_Left_Tab);
        if tab && self.mode.get() == Mode::Replace {
            let back = m == gdk::ModifierType::SHIFT_MASK || keyval == gdk::Key::ISO_Left_Tab;
            // 조합 중이면 확정한 뒤 옮긴다. 한글 입력기는 `Tab`을 쓰지 않는다. 다른 입력기는 후보 고르기 등에 쓰므로 넘긴다.
            let pre = [&self.preedit_find, &self.preedit_repl]
                .iter()
                .all(|p| p.borrow().chars().all(crate::locale::is_hangul));
            if pre && ((in_find && !back && m.is_empty()) || (in_repl && back)) {
                self.settle_then("칸 옮기기", move |f| {
                    let t = if back { &f.find } else { &f.repl };
                    t.grab_focus();
                    t.select_region(0, -1);
                });
                return glib::Propagation::Stop;
            }
        }
        let z = matches!(keyval, gdk::Key::z | gdk::Key::Z);
        if z && m == gdk::ModifierType::CONTROL_MASK && self.doc_undo.get() > 0 {
            if !self.editable() {
                // 닫는 중·넣기 확정 대기: 문서를 바꾸지 않는다 (칸의 되돌리기도 하지 않음: 문서를 되돌리려던 키).
                crate::logging::log("찾기: 지금은 문서를 되돌릴 수 없음");
                return glib::Propagation::Stop;
            }
            self.doc_undo.set(self.doc_undo.get() - 1);
            let b = self.view.buffer();
            if b.can_undo() {
                b.undo();
                crate::logging::log("찾기: 칸에서 Ctrl+Z → 문서 되돌리기");
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    }

    /// 지금 검색어 (조합 중인 글자를 커서 자리에 끼운 것).
    /// 찾을 글: 칸의 글 + 조합 중인 글자 (커서 자리).
    fn query(&self) -> String {
        with_preedit(&self.find, &self.preedit_find.borrow())
    }

    /// 바꿀 글: 칸의 글 + 조합 중인 글자. 버튼은 포커스를 가져가지 않아 조합이 남은 채 누를 수 있다.
    fn replacement(&self) -> String {
        with_preedit(&self.repl, &self.preedit_repl.borrow())
    }

    fn schedule(&self) {
        if self.idle.replace(true) {
            return;
        }
        let w = self.me.clone();
        glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            if let Some(f) = w.upgrade() {
                f.idle.set(false);
                if f.open.get() {
                    f.refresh(Pick::Keep);
                }
            }
            glib::ControlFlow::Break
        });
    }

    /// 결과가 지금 문서·검색어와 맞게 한다 (필요할 때만 다시 찾는다).
    fn ensure_search(&self) {
        let q = self.query();
        let cs = self.case.is_active();
        if !self.stale.get() && *self.searched.borrow() == (q.clone(), cs) {
            return;
        }
        let b = self.view.buffer();
        let text = b.text(&b.start_iter(), &b.end_iter(), true);
        *self.hits.borrow_mut() = Rc::new(core::find_all(&text, &q, cs));
        *self.searched.borrow_mut() = (q, cs);
        self.stale.set(false);
    }

    /// 결과를 다시 구하고 지금 결과·개수·칠하기를 맞춘다.
    fn refresh(&self, pick: Pick) {
        if !self.open.get() {
            return;
        }
        self.ensure_search();
        let hits = self.hits.borrow().clone();
        let b = self.view.buffer();
        if pick == Pick::FromAnchor {
            match core::first_from(&hits, self.anchor.get()) {
                Some(i) => self.select(&hits[i], false),
                None => {
                    // 결과가 없으면 선택을 풀고 커서를 찾기 시작한 자리에 둔다 (예전 결과가 선택으로 남지 않게).
                    let sel = selection(&b);
                    if !sel.is_empty() {
                        self.selecting.set(true);
                        b.place_cursor(&b.iter_at_offset(self.anchor.get() as i32));
                        self.selecting.set(false);
                    }
                }
            }
        }
        self.show_state();
    }

    /// 개수 표기, 빈 결과 표시, 버튼, 칠하기.
    fn show_state(&self) {
        let hits = self.hits.borrow().clone();
        let b = self.view.buffer();
        let cur = core::index_of(&hits, &selection(&b));
        let q = self.query();
        let label = core::count_label(hits.len(), cur, q.is_empty());
        self.count.set_text(&label);
        // 조합 중에는 아직 고칠 글자라 빨갛게 하지 않는다. 바꾼 뒤 결과가 없어진 것도 (방금 다 바꿈).
        let none =
            hits.is_empty() && !q.is_empty() && !self.composing() && self.doc_undo.get() == 0;
        for w in [
            self.find_field.upcast_ref::<gtk::Widget>(),
            self.count.upcast_ref(),
        ] {
            if none {
                w.add_css_class("lmp-noresult");
            } else {
                w.remove_css_class("lmp-noresult");
            }
        }
        let any = !hits.is_empty();
        self.prev.set_sensitive(any);
        self.next.set_sensitive(any);
        let edit = any && self.editable();
        self.replace_one.set_sensitive(edit);
        self.replace_all.set_sensitive(edit);
        if let Some(p) = &self.preview {
            p.set_find_marks(Some(Rc::new(FindMarks {
                hits: hits.clone(),
                current: cur,
            })));
        }
        let line = format!(
            "찾기: {q:?} {}",
            if label.is_empty() { "-" } else { &label }
        );
        if *self.logged.borrow() != line {
            crate::logging::log(&line);
            *self.logged.borrow_mut() = line;
        }
    }

    /// 결과 하나를 고른다 (버퍼 선택, 커서는 결과 끝). 화면 밖이면 가운데로 스크롤하고, 상자에 가리면 민다.
    fn select(&self, h: &core::Hit, log: bool) {
        let b = self.view.buffer();
        let s = b.iter_at_offset(h.start as i32);
        let e = b.iter_at_offset(h.end as i32);
        let visible = {
            let vis = self.view.visible_rect();
            let (a, z) = (self.view.iter_location(&s), self.view.iter_location(&e));
            a.y() >= vis.y() && z.y() + z.height() <= vis.y() + vis.height()
        };
        self.selecting.set(true);
        if let Some(p) = &self.preview {
            p.follow_selection();
        }
        b.select_range(&e, &s);
        self.selecting.set(false);
        self.anchor.set(h.start);
        if !visible {
            self.view
                .scroll_to_mark(&b.get_insert(), 0.0, true, 0.0, 0.5);
        }
        if log {
            crate::logging::log(&format!("찾기: 결과 {}..{} 고름", h.start, h.end));
        }
        self.watch_cover();
    }

    /// 다음(`forward`) 또는 이전 결과로.
    fn step(&self, forward: bool) {
        self.ensure_search();
        let hits = self.hits.borrow().clone();
        let b = self.view.buffer();
        if let Some(i) = core::step(&hits, &selection(&b), forward) {
            self.select(&hits[i], true);
        }
        self.show_state();
    }

    /// 지금 결과를 바꾸고 다음으로. 선택이 결과가 아니면 바꾸지 않고 다음 결과를 고르기만 한다 (VS Code처럼).
    fn replace_current(&self) {
        if !self.editable() {
            return;
        }
        self.ensure_search();
        let hits = self.hits.borrow().clone();
        let b = self.view.buffer();
        let Some(i) = core::index_of(&hits, &selection(&b)) else {
            self.step(true);
            return;
        };
        let h = hits[i].clone();
        let rep = self.replacement();
        self.edit(|b| {
            let mut s = b.iter_at_offset(h.start as i32);
            let mut e = b.iter_at_offset(h.end as i32);
            b.delete(&mut s, &mut e);
            b.insert(&mut s, &rep);
        });
        self.doc_undo.set(self.doc_undo.get() + 1);
        crate::logging::log("찾기: 바꾸기 1곳");
        self.stale.set(true);
        self.ensure_search();
        let hits = self.hits.borrow().clone();
        match core::first_from(&hits, core::after_replace(&h, &rep)) {
            Some(k) => self.select(&hits[k], false),
            None => {
                let at = b.iter_at_offset(core::after_replace(&h, &rep) as i32);
                self.selecting.set(true);
                b.place_cursor(&at);
                self.selecting.set(false);
            }
        }
        self.show_state();
    }

    /// 모두 바꾸기: 문서를 다시 찾아 모든 결과를 뒤에서부터 바꾼다. 실행 취소 한 번으로 되돌아간다.
    fn replace_every(&self) {
        if !self.editable() {
            return;
        }
        let q = self.query();
        if q.is_empty() {
            return;
        }
        let b = self.view.buffer();
        let text = b.text(&b.start_iter(), &b.end_iter(), true);
        let all = core::find_all(&text, &q, self.case.is_active());
        let Some(first) = all.first().cloned() else {
            return;
        };
        let rep = self.replacement();
        self.edit(|b| {
            for h in all.iter().rev() {
                let mut s = b.iter_at_offset(h.start as i32);
                let mut e = b.iter_at_offset(h.end as i32);
                b.delete(&mut s, &mut e);
                b.insert(&mut s, &rep);
            }
        });
        self.selecting.set(true);
        b.place_cursor(&b.iter_at_offset(core::after_replace(&first, &rep) as i32));
        self.selecting.set(false);
        self.doc_undo.set(self.doc_undo.get() + 1);
        crate::logging::log(&format!("찾기: 모두 바꾸기 {}곳", all.len()));
        self.stale.set(true);
        self.refresh(Pick::Keep);
        if let Some(cb) = self.on_flash.borrow().as_ref() {
            cb(true, &format!("{}곳을 바꿨어요", all.len()));
        }
    }

    /// 프로그램이 문서를 바꾼다: 보조 동작(리스트 이어쓰기 등)을 막고 사용자 동작 하나로 묶는다 (실행 취소 한 번).
    fn edit(&self, f: impl FnOnce(&gtk::TextBuffer)) {
        let b = self.view.buffer();
        self.state.suppress.set(true);
        self.selecting.set(true);
        b.begin_user_action();
        f(&b);
        b.end_user_action();
        self.selecting.set(false);
        self.state.suppress.set(false);
    }

    fn stop_cover(&self) {
        if let Some(id) = self.cover_tick.take() {
            id.remove();
        }
    }

    /// 화면이 멈추면(스크롤 애니메이션·프리뷰의 커서 따라가기가 끝나면) 지금 결과가 상자에 가렸는지 보고 민다.
    fn watch_cover(&self) {
        self.stop_cover();
        let w = self.me.clone();
        let frames = Cell::new(0u32);
        let last = Cell::new(f64::NAN);
        let stable = Cell::new(0u32);
        let id = self.view.add_tick_callback(move |v, _| {
            let Some(f) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            frames.set(frames.get() + 1);
            let val = v.vadjustment().map_or(0.0, |a| a.value());
            if (val - last.get()).abs() < 0.5 {
                stable.set(stable.get() + 1);
            } else {
                stable.set(0);
                last.set(val);
            }
            if stable.get() < 2 && frames.get() < COVER_FRAMES {
                return glib::ControlFlow::Continue;
            }
            // 끝난 콜백의 번호는 지우지 않는다 (다시 지우면 GTK 경고).
            drop(f.cover_tick.take());
            f.push_if_covered();
            glib::ControlFlow::Break
        });
        *self.cover_tick.borrow_mut() = Some(id);
    }

    fn push_if_covered(&self) {
        if !self.open.get() || !self.root.is_mapped() {
            return;
        }
        let v = &self.view;
        let b = v.buffer();
        let sel = selection(&b);
        if sel.is_empty() {
            return;
        }
        let Some(r) = self.root.compute_bounds(v) else {
            return;
        };
        let boxr = (
            r.x() as i32,
            r.y() as i32,
            r.width().ceil() as i32,
            r.height().ceil() as i32,
        );
        let mut runs: Vec<(i32, i32, i32, i32)> = Vec::new();
        let mut it = b.iter_at_offset(sel.start as i32);
        while (it.offset().max(0) as usize) < sel.end {
            let g = v.iter_location(&it);
            let (x, y) = v.buffer_to_window_coords(gtk::TextWindowType::Widget, g.x(), g.y());
            match runs.last_mut() {
                Some(l) if l.2 == y => {
                    l.1 = l.1.max(x + g.width());
                    l.3 = l.3.max(g.height());
                }
                _ => runs.push((x, x + g.width(), y, g.height())),
            }
            if !it.forward_char() {
                break;
            }
        }
        let d = core::cover_shift(&runs, boxr, COVER_GAP);
        if d <= 0 {
            return;
        }
        let Some(adj) = v.vadjustment() else { return };
        let val = adj.value();
        let room = (d as f64 - val).ceil() as i32;
        if room > 0
            && let Some(p) = &self.preview
        {
            // 문서 맨 위라 더 올릴 수 없다: 위 여백을 늘린다 (VS Code의 찾기 상자 위 여백처럼).
            p.add_top_room(room);
            self.room.set(self.room.get() + room);
        }
        adj.set_value((val - d as f64).max(0.0));
        crate::logging::log(&format!(
            "찾기: 상자에 가린 결과를 {d}px 내림 (위 여백 +{})",
            room.max(0)
        ));
    }
}

fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Find => "찾기",
        Mode::Replace => "바꾸기",
    }
}
