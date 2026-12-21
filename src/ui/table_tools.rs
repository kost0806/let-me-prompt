//! 표 넣기·편집 (TBL-6·7·8, D64). 규칙은 [`crate::table_edit`]에 있고 여기서는 버퍼에 적용만 한다.
//!
//! - 표 넣기 (TBL-6): 상단 바 표 버튼 → 열(머리글 칸)·행 수를 고르는 작은 창(`gtk::Popover`) → 커서 줄에 빈 표.
//! - 표 안 키 (TBL-7): `Tab`·`Shift+Tab` 다음·이전 칸(마지막 칸에서 `Tab`은 새 행), `Enter` 아래에 새 행(마지막 행이 비었으면
//!   표 끝내기). 편집 영역 키 처리([`EditState::table_keys`])가 들여쓰기보다 먼저 부른다. 조합 중이면 먼저 확정한다 (D43 ⑪).
//! - 표 도구 막대 (TBL-8): 커서가 표 안(원문)에 있으면 표 머리글 오른쪽(자리가 없으면 표 위·아래)에 뜨는 버튼 여섯
//!   (위·아래에 행 넣기, 왼쪽·오른쪽에 열 넣기, 행·열 지우기). 포커스를 받지 않는 버튼이라 키보드 포커스와 조합은 편집 영역에 남는다 (경로 목록 EDIT-10과 같은 방식).
//!
//! 어느 줄부터 어느 줄까지가 표인지는 라이브 프리뷰의 문서 분석을 쓴다 (분석이 지금 버퍼보다 늦으면 그 자리에서 다시 분석).
//! 편집은 모두 사용자 동작 하나(`Ctrl+Z` 한 번)이고 바뀌는 바이트만 바꾼다 (INT-5).

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::{Rc, Weak};

use gtk::prelude::*;
use gtk::{gdk, glib, graphene};

use crate::markdown::FileMode;
use crate::preview::UnitKind;
use crate::table_edit::{self, Change, Nav, Plan};

use super::behavior::EditState;
use super::icons::{self, Icon};
use super::image_input::ImageInput;
use super::keys;
use super::preview::Preview;

/// 표와 도구 막대 사이 px.
const GAP: i32 = 4;
/// 표 넣기 창의 처음 값: 열 3, 행 2.
const DEFAULT_SIZE: (usize, usize) = (3, 2);
/// 코드 블록 안에서 표 넣기를 눌렀을 때.
pub const IN_CODE_NOTICE: &str =
    "코드 블록 안에는 표를 넣을 수 없어요. 코드 블록 밖에 커서를 두고 넣으세요.";

/// 도구 막대 버튼.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    RowAbove,
    RowBelow,
    ColLeft,
    ColRight,
    DeleteRow,
    DeleteCol,
}

impl Op {
    /// 막대에 놓는 차례. 묶음 사이에는 구분선.
    const GROUPS: [&'static [Op]; 3] = [
        &[Op::RowAbove, Op::RowBelow],
        &[Op::ColLeft, Op::ColRight],
        &[Op::DeleteRow, Op::DeleteCol],
    ];

    fn icon(self) -> Icon {
        match self {
            Op::RowAbove => Icon::RowAbove,
            Op::RowBelow => Icon::RowBelow,
            Op::ColLeft => Icon::ColLeft,
            Op::ColRight => Icon::ColRight,
            Op::DeleteRow => Icon::RowDelete,
            Op::DeleteCol => Icon::ColDelete,
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Op::RowAbove => "위에 행 넣기",
            Op::RowBelow => "아래에 행 넣기 (Enter)",
            Op::ColLeft => "왼쪽에 열 넣기",
            Op::ColRight => "오른쪽에 열 넣기",
            Op::DeleteRow => "행 지우기",
            Op::DeleteCol => "열 지우기",
        }
    }

    /// 로그 이름.
    fn name(self) -> &'static str {
        match self {
            Op::RowAbove => "위에 행",
            Op::RowBelow => "아래에 행",
            Op::ColLeft => "왼쪽에 열",
            Op::ColRight => "오른쪽에 열",
            Op::DeleteRow => "행 지우기",
            Op::DeleteCol => "열 지우기",
        }
    }
}

/// 표 안에서 받는 키.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TableKey {
    Next,
    Prev,
    Enter,
}

/// 커서가 든 표.
struct Found {
    /// 버퍼 줄 범위.
    lines: Range<usize>,
    /// 줄 글 (줄 끝 문자 없이).
    text: Vec<String>,
}

impl Found {
    fn refs(&self) -> Vec<&str> {
        self.text.iter().map(String::as_str).collect()
    }
}

/// 막대를 놓은 기준: (겹침 너비, 높이, 표 위, 표 아래, 표 오른쪽).
type Placed = (i32, i32, i32, i32, i32);

/// 안내 줄 경고를 띄우는 함수 (편집 창이 건다).
type WarnFn = Box<dyn Fn(&str)>;

/// 표 넣기 창.
struct InsertPop {
    pop: gtk::Popover,
    /// 창이 가리키는 상단 바 표 버튼.
    button: gtk::Button,
    cols: gtk::SpinButton,
    rows: gtk::SpinButton,
}

/// 막대를 보일지 정한 결과.
enum Want {
    /// 커서가 표 안: (버퍼 줄 범위, 표 안 커서 줄, 열 수).
    Show(Range<usize>, usize, usize),
    Hide,
    /// 분석이 버퍼보다 늦고 조합 중이라 다시 분석하지 않음: 그대로 둔다.
    Keep,
    /// 분석이 곧 새로 된다 (프리뷰의 다시 칠하기가 예약됨): 그 뒤에 다시 본다.
    Retry,
}

pub struct TableTools {
    view: gtk::TextView,
    overlay: gtk::Overlay,
    state: Rc<EditState>,
    preview: Option<Rc<Preview>>,
    image_input: Rc<ImageInput>,
    mode: FileMode,
    /// 넣는 줄의 줄 끝 (D19: CRLF 전용 문서면 `\r\n`).
    eol: &'static str,
    /// 표 도구 막대.
    pub bar: gtk::Box,
    buttons: Vec<(Op, gtk::Button)>,
    /// 막대가 붙은 표 (버퍼 줄 범위).
    shown: RefCell<Option<Range<usize>>>,
    /// 찾기 상자가 떠 있어 막대를 숨김 (같은 자리를 다툰다).
    suppressed: Cell<bool>,
    scheduled: Cell<bool>,
    /// [`Want::Retry`]로 다시 본 횟수 (분석이 계속 늦으면 직접 분석).
    retries: Cell<u8>,
    /// 막대가 떠 있는 동안 프레임마다 자리를 확인한다 (스크롤·창 크기·줄바꿈이 바뀌면 다시 놓음).
    tick: RefCell<Option<gtk::TickCallbackId>>,
    placed: Cell<Option<Placed>>,
    /// 막대 자리가 바뀌어 다음 프레임에 버튼 자리를 로그에 남긴다 (로그를 켰을 때만, 통합 테스트가 누를 자리).
    log_buttons: Cell<bool>,
    /// 지금 문서를 바꿔도 되는가 (닫는 중·기록 패널이 열림이면 아니다). 편집 창이 정한다.
    can_edit: RefCell<Option<Box<dyn Fn() -> bool>>>,
    /// 안내 줄 잠깐 알림 (경고).
    on_warn: RefCell<Option<WarnFn>>,
    insert_pop: RefCell<Option<InsertPop>>,
    /// 표 넣기 창에서 마지막으로 고른 (열, 행): 창이 떠 있는 동안 기억한다.
    last_size: Cell<(usize, usize)>,
    me: Weak<Self>,
}

impl TableTools {
    /// `overlay` 위에 도구 막대를 올리고 버퍼·커서를 지켜본다. 표 안 키 처리기를 `state`에 건다.
    pub fn attach(
        view: &gtk::TextView,
        overlay: &gtk::Overlay,
        state: &Rc<EditState>,
        preview: Option<Rc<Preview>>,
        image_input: Rc<ImageInput>,
        mode: FileMode,
        crlf: bool,
    ) -> Rc<Self> {
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        bar.add_css_class("lmp-tablebar");
        bar.set_halign(gtk::Align::Start);
        bar.set_valign(gtk::Align::Start);
        bar.set_can_focus(false);
        bar.set_focusable(false);
        bar.set_visible(false);
        bar.update_property(&[gtk::accessible::Property::Label("표 도구")]);
        let mut buttons = Vec::new();
        for (i, group) in Op::GROUPS.iter().enumerate() {
            if i > 0 {
                let sep = gtk::Separator::new(gtk::Orientation::Vertical);
                sep.add_css_class("lmp-tablebar-sep");
                bar.append(&sep);
            }
            for &op in *group {
                let b = gtk::Button::new();
                b.set_child(Some(&icons::widget(op.icon())));
                b.add_css_class("lmp-tablebar-btn");
                b.set_tooltip_text(Some(op.tip()));
                b.set_focus_on_click(false);
                b.set_can_focus(false);
                b.update_property(&[gtk::accessible::Property::Label(op.tip())]);
                bar.append(&b);
                buttons.push((op, b));
            }
        }
        overlay.add_overlay(&bar);
        // 편집 영역 밖(안내 줄·창 밖)에 그리지 않는다.
        overlay.set_clip_overlay(&bar, true);

        let this = Rc::new_cyclic(|me| Self {
            view: view.clone(),
            overlay: overlay.clone(),
            state: state.clone(),
            preview,
            image_input,
            mode,
            eol: if crlf { "\r\n" } else { "\n" },
            bar,
            buttons,
            shown: RefCell::new(None),
            suppressed: Cell::new(false),
            scheduled: Cell::new(false),
            retries: Cell::new(0),
            tick: RefCell::new(None),
            placed: Cell::new(None),
            log_buttons: Cell::new(false),
            can_edit: RefCell::new(None),
            on_warn: RefCell::new(None),
            insert_pop: RefCell::new(None),
            last_size: Cell::new(DEFAULT_SIZE),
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
        for (op, b) in &self.buttons {
            let (w, op) = (self.me.clone(), *op);
            b.connect_clicked(move |_| {
                if let Some(s) = w.upgrade() {
                    s.click(op);
                }
            });
        }
        let w = self.me.clone();
        *self.state.table_keys.borrow_mut() = Some(Box::new(move |keyval, mods| {
            w.upgrade()
                .map_or(glib::Propagation::Proceed, |s| s.key(keyval, mods))
        }));
    }

    pub fn set_can_edit(&self, f: Box<dyn Fn() -> bool>) {
        *self.can_edit.borrow_mut() = Some(f);
    }

    pub fn set_on_warn(&self, f: WarnFn) {
        *self.on_warn.borrow_mut() = Some(f);
    }

    /// 찾기 상자가 열리면 막대를 숨긴다 (닫히면 다시 본다).
    pub fn set_suppressed(&self, on: bool) {
        if self.suppressed.replace(on) != on {
            self.schedule();
        }
    }

    fn allowed(&self) -> bool {
        self.view.is_editable() && self.can_edit.borrow().as_ref().is_none_or(|f| f())
    }

    fn warn(&self, msg: &str) {
        if let Some(f) = self.on_warn.borrow().as_ref() {
            f(msg);
        }
    }

    // ---- 표 찾기 ----

    fn line_text(&self, line: usize) -> String {
        let buffer = self.view.buffer();
        let Some(a) = buffer.iter_at_line(line as i32) else {
            return String::new();
        };
        let mut b = a;
        if !b.ends_line() {
            b.forward_to_line_end();
        }
        buffer.text(&a, &b, true).to_string()
    }

    fn cursor(&self) -> (usize, usize) {
        let buffer = self.view.buffer();
        let it = buffer.iter_at_mark(&buffer.get_insert());
        (it.line().max(0) as usize, it.line_index().max(0) as usize)
    }

    /// 지금 버퍼를 다시 분석해 줄 `line`이 든 블록 단위 (프리뷰 분석이 늦을 때, 프리뷰가 없을 때).
    fn fresh_unit(&self, line: usize) -> Option<(Range<usize>, UnitKind)> {
        let buffer = self.view.buffer();
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
        crate::preview::analyze(&text, self.mode)
            .unit_of(line)
            .map(|u| (u.lines.clone(), u.kind))
    }

    /// 줄 `line`이 든 블록 단위: 프리뷰 분석이 지금 것이면 그것, 아니면 다시 분석.
    fn unit(&self, line: usize) -> Option<(Range<usize>, UnitKind)> {
        match self.preview.as_ref().and_then(|p| p.unit_at(line)) {
            Some(u) => u,
            None => self.fresh_unit(line),
        }
    }

    /// 줄 범위 `lines`의 표를 읽는다. 이 모듈로 고칠 수 없는 표(리스트 항목 안 등)면 `None`.
    fn read(&self, lines: Range<usize>) -> Option<Found> {
        let text: Vec<String> = lines.clone().map(|l| self.line_text(l)).collect();
        let refs: Vec<&str> = text.iter().map(String::as_str).collect();
        table_edit::editable(&refs).then_some(Found { lines, text })
    }

    /// 줄 `line`이 든 표. 파이프가 없는 줄은 보지 않는다 (표 뒤에 붙은 파이프 없는 행은 다루지 않음, 문서 분석을 아낀다).
    fn locate(&self, line: usize) -> Option<Found> {
        if !self.line_text(line).contains('|') {
            return None;
        }
        match self.unit(line)? {
            (r, UnitKind::Table) => self.read(r),
            _ => None,
        }
    }

    // ---- 버퍼에 적용 ----

    /// 버퍼 줄 `line`(글 `text`)의 바이트 `byte` 자리. 글자 가운데면 앞 글자 경계로 내린다 (NFR-8: GTK가 abort하지 않게).
    fn iter_at(&self, line: usize, text: &str, byte: usize) -> Option<gtk::TextIter> {
        let (b, fixed) = crate::preview::fit_offset(text, byte, text.len());
        if fixed {
            crate::logging::log(&format!("표 편집: 줄 {line} 바이트 {byte} → {b}로 보정"));
        }
        self.view.buffer().iter_at_line_index(line as i32, b as i32)
    }

    /// 계획을 사용자 동작 하나로 버퍼에 적용하고 커서를 옮긴다.
    fn apply(&self, found: &Found, plan: &Plan) {
        let buffer = self.view.buffer();
        let first = found.lines.start;
        let lines = found.refs();
        let after = table_edit::apply(&lines, plan);
        self.state.suppress.set(true);
        buffer.begin_user_action();
        for ch in plan.changes.iter().rev() {
            match ch {
                Change::Edit { line, range, text } => {
                    let (l, s) = (first + line, lines[*line]);
                    let (Some(mut a), Some(mut b)) = (
                        self.iter_at(l, s, range.start),
                        self.iter_at(l, s, range.end),
                    ) else {
                        continue;
                    };
                    if a != b {
                        buffer.delete(&mut a, &mut b);
                    }
                    if !text.is_empty() {
                        buffer.insert(&mut a, text);
                    }
                }
                Change::Insert { at, text } => {
                    let Some(mut it) = buffer.iter_at_line((first + at - 1) as i32) else {
                        continue;
                    };
                    if !it.ends_line() {
                        it.forward_to_line_end();
                    }
                    buffer.insert(&mut it, &format!("{}{text}", self.eol));
                }
                Change::Delete { line } => {
                    let l = (first + line) as i32;
                    let Some(mut a) = buffer.iter_at_line(l) else {
                        continue;
                    };
                    let mut b = if l + 1 < buffer.line_count() {
                        buffer.iter_at_line(l + 1).unwrap_or(buffer.end_iter())
                    } else {
                        // 문서 마지막 줄: 앞 줄의 줄 끝부터 지운다.
                        if let Some(mut p) = buffer.iter_at_line(l - 1) {
                            if !p.ends_line() {
                                p.forward_to_line_end();
                            }
                            a = p;
                        }
                        buffer.end_iter()
                    };
                    buffer.delete(&mut a, &mut b);
                }
            }
        }
        let (cl, cb) = plan.cursor;
        if let Some(s) = after.get(cl)
            && let Some(it) = self.iter_at(first + cl, s, cb)
        {
            buffer.place_cursor(&it);
        }
        buffer.end_user_action();
        self.state.suppress.set(false);
        self.view.scroll_mark_onscreen(&buffer.get_insert());
    }

    fn move_cursor(&self, line: usize, text: &str, byte: usize) {
        if let Some(it) = self.iter_at(line, text, byte) {
            let buffer = self.view.buffer();
            buffer.place_cursor(&it);
            self.view.scroll_mark_onscreen(&buffer.get_insert());
        }
    }

    // ---- 표 안 키 (TBL-7) ----

    /// 편집 영역 키 (들여쓰기·리스트 이어쓰기보다 먼저). 표 밖, 선택이 있을 때, 다른 키면 그대로 보낸다.
    fn key(&self, keyval: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        let m = keys::effective_mods(mods);
        let k = match (keyval, m) {
            (gdk::Key::Tab, gdk::ModifierType::NO_MODIFIER_MASK) => TableKey::Next,
            (gdk::Key::ISO_Left_Tab | gdk::Key::Tab, gdk::ModifierType::SHIFT_MASK) => {
                TableKey::Prev
            }
            (
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter,
                gdk::ModifierType::NO_MODIFIER_MASK,
            ) => TableKey::Enter,
            _ => return glib::Propagation::Proceed,
        };
        if !self.allowed() || self.view.buffer().has_selection() {
            return glib::Propagation::Proceed;
        }
        let (line, byte) = self.cursor();
        let Some(found) = self.locate(line) else {
            return glib::Propagation::Proceed;
        };
        if self.state.composing() {
            // 조합 중: 키를 먹고 먼저 확정한 뒤(확정한 글자가 칸에 들어감) 그 자리에서 다시 본다.
            let w = self.me.clone();
            self.image_input.settle_then("표 키", move |_| {
                if let Some(s) = w.upgrade() {
                    s.key_after_settle(k);
                }
            });
            return glib::Propagation::Stop;
        }
        if self.run_key(k, &found, line, byte) {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    }

    /// 조합을 확정한 뒤의 표 키. 키를 이미 먹었으므로 표 규칙이 없으면 `Enter`는 줄바꿈을 직접 넣는다.
    fn key_after_settle(&self, k: TableKey) {
        if !self.allowed() || self.view.buffer().has_selection() {
            return;
        }
        let (line, byte) = self.cursor();
        let done = self
            .locate(line)
            .is_some_and(|found| self.run_key(k, &found, line, byte));
        if !done && k == TableKey::Enter {
            // GtkTextView의 Enter처럼 사용자 입력으로 넣는다 (리스트 이어쓰기도 그대로 걸린다).
            self.view.buffer().insert_interactive_at_cursor("\n", true);
            self.view
                .scroll_mark_onscreen(&self.view.buffer().get_insert());
        }
    }

    /// 표 키를 처리했으면 참.
    fn run_key(&self, k: TableKey, found: &Found, line: usize, byte: usize) -> bool {
        let lines = found.refs();
        let rel = line - found.lines.start;
        let first = found.lines.start;
        match k {
            TableKey::Next | TableKey::Prev => {
                match table_edit::tab(&lines, rel, byte, k == TableKey::Next) {
                    Nav::To(l, b) => self.move_cursor(first + l, lines[l], b),
                    Nav::NewRow => {
                        if let Some(p) = table_edit::append_row(&lines) {
                            crate::logging::log("표: 마지막 칸에서 Tab → 새 행");
                            self.apply(found, &p);
                        }
                    }
                    Nav::Stay => {}
                }
                // 표 안에서는 Tab이 들여쓰기를 넣지 않는다 (첫 칸 Shift+Tab도 그대로).
                true
            }
            TableKey::Enter => match table_edit::enter(&lines, rel, byte) {
                Some(p) => {
                    let ends = p.changes.iter().any(|c| matches!(c, Change::Edit { .. }));
                    crate::logging::log(if ends {
                        "표: 마지막 빈 행에서 Enter → 표 끝"
                    } else {
                        "표: Enter → 새 행"
                    });
                    self.apply(found, &p);
                    true
                }
                None => false,
            },
        }
    }

    // ---- 도구 막대 (TBL-8) ----

    fn click(&self, op: Op) {
        if !self.allowed() {
            return;
        }
        let w = self.me.clone();
        self.image_input.settle_then("표 도구", move |_| {
            if let Some(s) = w.upgrade() {
                s.run_op(op);
            }
        });
    }

    fn run_op(&self, op: Op) {
        if !self.allowed() {
            return;
        }
        let (line, byte) = self.cursor();
        let Some(found) = self.locate(line) else {
            crate::logging::log(&format!("표 도구 {}: 커서가 표 안이 아님", op.name()));
            return;
        };
        let lines = found.refs();
        let rel = line - found.lines.start;
        let plan = match op {
            Op::RowAbove => table_edit::insert_row(&lines, rel, false),
            Op::RowBelow => table_edit::insert_row(&lines, rel, true),
            Op::ColLeft => table_edit::insert_col(&lines, rel, byte, false),
            Op::ColRight => table_edit::insert_col(&lines, rel, byte, true),
            Op::DeleteRow => table_edit::delete_row(&lines, rel, byte),
            Op::DeleteCol => table_edit::delete_col(&lines, rel, byte),
        };
        match plan {
            Some(p) => {
                crate::logging::log(&format!("표 도구 {}: 줄 {line}", op.name()));
                self.apply(&found, &p);
            }
            None => crate::logging::log(&format!("표 도구 {}: 할 수 없음", op.name())),
        }
    }

    /// 버퍼·커서가 바뀌면 그 프레임을 그리기 전에 한 번 본다.
    fn schedule(&self) {
        if self.scheduled.replace(true) {
            return;
        }
        let w = self.me.clone();
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let Some(s) = w.upgrade()
                && s.scheduled.replace(false)
            {
                s.update();
            }
            glib::ControlFlow::Break
        });
    }

    fn want(&self) -> Want {
        if self.suppressed.get() || !self.view.is_editable() {
            return Want::Hide;
        }
        let (line, _) = self.cursor();
        if !self.line_text(line).contains('|') {
            return Want::Hide;
        }
        let unit = match self.preview.as_ref().map(|p| p.unit_at(line)) {
            Some(Some(u)) => u,
            Some(None) if self.state.composing() => return Want::Keep,
            Some(None) if self.retries.get() < 2 => return Want::Retry,
            _ => self.fresh_unit(line),
        };
        let Some((r, UnitKind::Table)) = unit else {
            return Want::Hide;
        };
        match self.read(r) {
            Some(f) => {
                let cols = table_edit::columns(&f.refs());
                let rel = line - f.lines.start;
                Want::Show(f.lines, rel, cols)
            }
            None => Want::Hide,
        }
    }

    fn update(&self) {
        match self.want() {
            Want::Keep => {}
            Want::Retry => {
                self.retries.set(self.retries.get() + 1);
                self.schedule();
            }
            Want::Hide => {
                self.retries.set(0);
                self.hide();
            }
            Want::Show(lines, rel, cols) => {
                self.retries.set(0);
                for (op, b) in &self.buttons {
                    b.set_sensitive(match op {
                        Op::RowAbove | Op::DeleteRow => rel >= 2,
                        Op::DeleteCol => cols >= 2,
                        _ => true,
                    });
                }
                let first_show = self.shown.borrow().is_none();
                *self.shown.borrow_mut() = Some(lines);
                if first_show {
                    crate::logging::log("표 도구 막대: 보임");
                    self.log_buttons.set(crate::logging::enabled());
                }
                self.ensure_tick();
                self.place(true);
            }
        }
    }

    fn hide(&self) {
        if self.shown.borrow_mut().take().is_some() {
            self.bar.set_visible(false);
            self.placed.set(None);
            if let Some(t) = self.tick.borrow_mut().take() {
                t.remove();
            }
            crate::logging::log("표 도구 막대: 숨김");
        }
    }

    fn ensure_tick(&self) {
        if self.tick.borrow().is_some() {
            return;
        }
        let w = self.me.clone();
        let id = self.view.add_tick_callback(move |_, _| match w.upgrade() {
            Some(s) => {
                s.log_button_spots();
                s.place(false);
                glib::ControlFlow::Continue
            }
            None => glib::ControlFlow::Break,
        });
        *self.tick.borrow_mut() = Some(id);
    }

    /// 막대를 옮긴 뒤 배치가 끝난 프레임에 버튼 가운데 자리(창 표면 기준 = X 창 기준)를 로그에 남긴다 (로그를 켰을 때만).
    /// 자리(여백)를 바꾼 프레임에는 아직 예전 배치이므로, 막대의 배치가 새 여백과 맞을 때까지 기다린다.
    fn log_button_spots(&self) {
        if !self.log_buttons.get() || !self.bar.is_mapped() {
            return;
        }
        let Some(at) = self.bar.compute_bounds(&self.overlay) else {
            return;
        };
        if (at.x() as i32, at.y() as i32) != (self.bar.margin_start(), self.bar.margin_top()) {
            return;
        }
        self.log_buttons.set(false);
        let Some(root) = self.view.root() else { return };
        let (sx, sy) = root.surface_transform();
        let spots: Vec<String> = self
            .buttons
            .iter()
            .filter_map(|(op, b)| {
                let r = b.compute_bounds(&root)?;
                Some(format!(
                    "{}={},{}",
                    op.name().replace(' ', "_"),
                    (sx + f64::from(r.x() + r.width() / 2.0)) as i32,
                    (sy + f64::from(r.y() + r.height() / 2.0)) as i32
                ))
            })
            .collect();
        crate::logging::log(&format!("표 도구 막대 버튼 {}", spots.join(" ")));
    }

    /// 버퍼 좌표 (x, y)를 겹침 좌표로.
    fn to_overlay(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        let (wx, wy) = self
            .view
            .buffer_to_window_coords(gtk::TextWindowType::Widget, x, y);
        let p = self
            .view
            .compute_point(&self.overlay, &graphene::Point::new(wx as f32, wy as f32))?;
        Some((p.x() as i32, p.y() as i32))
    }

    /// 줄 `line`의 끝 x (버퍼 좌표). 줄이 감겨 여러 화면 줄이면 `None`.
    fn line_end_x(&self, line: usize) -> Option<i32> {
        let a = self.view.buffer().iter_at_line(line as i32)?;
        let mut e = a;
        if !e.ends_line() {
            e.forward_to_line_end();
        }
        let (ra, re) = (self.view.iter_location(&a), self.view.iter_location(&e));
        (ra.y() == re.y()).then_some(re.x())
    }

    /// 막대 자리: 표 오른쪽, 머리글 줄 높이 (표 오른쪽 빈자리라 글을 가리지 않는다). 머리글이 화면 위로 지나가면 화면 맨 위에
    /// 붙어 따라간다. 오른쪽에 자리가 없으면(넓은 표, 감긴 줄) 편집 영역 오른쪽 끝에 맞춰 표 위, 거기도 없으면 표 아래,
    /// 그것도 없으면(표가 화면보다 큼) 편집 영역 오른쪽 위. 표가 화면 밖이면 숨긴다.
    fn place(&self, force: bool) {
        let Some(r) = self.shown.borrow().clone() else {
            return;
        };
        let buffer = self.view.buffer();
        let (Some(a), Some(b)) = (
            buffer.iter_at_line(r.start as i32),
            buffer.iter_at_line(r.end.saturating_sub(1) as i32),
        ) else {
            return;
        };
        let (ya, ha) = self.view.line_yrange(&a);
        let (yb, hb) = self.view.line_yrange(&b);
        // 표 오른쪽 끝 = 머리글·구분 줄 끝 가운데 먼 쪽 (원문 칸 맞춤 TBL-3으로 행 너비가 같다).
        let right = match (self.line_end_x(r.start), self.line_end_x(r.start + 1)) {
            (Some(x0), Some(x1)) => Some(x0.max(x1)),
            _ => None,
        };
        let (Some((_, top)), Some((_, bottom))) =
            (self.to_overlay(0, ya), self.to_overlay(0, yb + hb))
        else {
            return;
        };
        let right = right.and_then(|x| self.to_overlay(x, ya)).map(|p| p.0);
        let (ow, oh) = (self.overlay.width(), self.overlay.height());
        let sig = (ow, oh, top, bottom, right.unwrap_or(-1));
        if !force && self.placed.get() == Some(sig) {
            return;
        }
        self.placed.set(Some(sig));
        if bottom <= 0 || top >= oh {
            self.bar.set_visible(false);
            return;
        }
        // 숨긴 위젯은 크기를 0으로 재므로 먼저 보인다 (같은 프레임 안이라 깜빡이지 않음).
        self.bar.set_visible(true);
        // 잰 크기에는 여백(자리로 쓰는 margin)이 들어가므로 뺀다.
        let (_, w, _, _) = self.bar.measure(gtk::Orientation::Horizontal, -1);
        let w = w - self.bar.margin_start() - self.bar.margin_end();
        let (_, h, _, _) = self.bar.measure(gtk::Orientation::Vertical, -1);
        let h = h - self.bar.margin_top() - self.bar.margin_bottom();
        let end = ow - w - 2 * GAP;
        let (x, y) = match right {
            Some(rx) if rx + 3 * GAP <= end => {
                // 머리글 줄 가운데에 맞추되, 표 안에서 화면 위·아래 밖으로 나가지 않게.
                let mid = top + ha / 2 - h / 2;
                (rx + 3 * GAP, mid.min(bottom - h).max(0))
            }
            _ if top - GAP - h >= 0 => (end, top - GAP - h),
            _ if top >= 0 && bottom + GAP + h <= oh => (end, bottom + GAP),
            _ => (end, 0),
        };
        let (x, y) = (x.clamp(GAP, end.max(GAP)), y.max(0));
        if (self.bar.margin_start(), self.bar.margin_top()) != (x, y) {
            self.bar.set_margin_start(x);
            self.bar.set_margin_top(y);
            self.log_buttons.set(crate::logging::enabled());
        }
    }

    // ---- 표 넣기 (TBL-6) ----

    /// 상단 바 표 버튼에 넣기 창을 붙인다.
    pub fn attach_insert(self: &Rc<Self>, button: &gtk::Button) {
        let pop = gtk::Popover::new();
        pop.add_css_class("lmp-tablepop");
        pop.set_position(gtk::PositionType::Bottom);
        // 창의 부모는 버튼이 아니라 상단 바: 상단 바 버튼은 포커스를 받지 않게(`can-focus` 거짓) 해 두었고, 그 아래 위젯은
        // 모두 포커스를 받을 수 없어 창의 칸에 숫자를 칠 수 없다. 화살표는 버튼을 가리키게 한다 ([`Self::toggle_insert`]).
        let parent = button
            .parent()
            .unwrap_or_else(|| button.clone().upcast::<gtk::Widget>());
        pop.set_parent(&parent);
        {
            let pop = pop.downgrade();
            parent.connect_destroy(move |_| {
                if let Some(p) = pop.upgrade() {
                    p.unparent();
                }
            });
        }
        let grid = gtk::Grid::new();
        grid.set_row_spacing(8);
        grid.set_column_spacing(10);
        let title = gtk::Label::new(Some("표 삽입"));
        title.add_css_class("lmp-tablepop-title");
        title.set_xalign(0.0);
        grid.attach(&title, 0, 0, 2, 1);
        let spin = |range: &Range<usize>, value: usize, label: &str| {
            let s = gtk::SpinButton::with_range(range.start as f64, (range.end - 1) as f64, 1.0);
            s.set_numeric(true);
            s.set_value(value as f64);
            s.update_property(&[gtk::accessible::Property::Label(label)]);
            s
        };
        let cols_label = gtk::Label::new(Some("열 (머리글 칸)"));
        cols_label.set_xalign(0.0);
        let cols = spin(&table_edit::COLS, DEFAULT_SIZE.0, "열 수 (머리글 칸 수)");
        let rows_label = gtk::Label::new(Some("행 (머리글 아래)"));
        rows_label.set_xalign(0.0);
        let rows = spin(
            &table_edit::ROWS,
            DEFAULT_SIZE.1,
            "행 수 (머리글 아래 행 수)",
        );
        grid.attach(&cols_label, 0, 1, 1, 1);
        grid.attach(&cols, 1, 1, 1, 1);
        grid.attach(&rows_label, 0, 2, 1, 1);
        grid.attach(&rows, 1, 2, 1, 1);
        let ok = gtk::Button::with_label("삽입");
        ok.add_css_class("lmp-tablepop-ok");
        ok.set_halign(gtk::Align::End);
        grid.attach(&ok, 0, 3, 2, 1);
        pop.set_child(Some(&grid));

        let w = self.me.clone();
        let go = move || {
            if let Some(s) = w.upgrade() {
                s.insert_from_pop();
            }
        };
        let go = Rc::new(go);
        // Enter = 넣기. 칸의 `activate` 신호는 친 숫자를 값으로 확정하는 첫 Enter에는 오지 않으므로(GTK 4.14) 키로 받는다.
        {
            let go = go.clone();
            let key = gtk::EventControllerKey::new();
            key.set_propagation_phase(gtk::PropagationPhase::Capture);
            key.connect_key_pressed(move |_, keyval, _, mods| {
                if keys::effective_mods(mods).is_empty()
                    && matches!(
                        keyval,
                        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                    )
                {
                    go();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            pop.add_controller(key);
        }
        ok.connect_clicked(move |_| go());
        let w = self.me.clone();
        pop.connect_closed(move |_| {
            crate::logging::log("표 넣기 창 닫기");
            if let Some(s) = w.upgrade() {
                s.view.grab_focus();
            }
        });
        *self.insert_pop.borrow_mut() = Some(InsertPop {
            pop,
            button: button.clone(),
            cols,
            rows,
        });
    }

    pub fn insert_open(&self) -> bool {
        self.insert_pop
            .borrow()
            .as_ref()
            .is_some_and(|p| p.pop.is_visible())
    }

    /// 표 버튼: 넣기 창을 열거나 닫는다. 열 때는 편집 영역의 조합을 먼저 확정한다 (D43 ⑪: 늦게 온 확정이 창의 칸으로 새지 않게).
    pub fn toggle_insert(&self) {
        if self.insert_open() {
            if let Some(p) = self.insert_pop.borrow().as_ref() {
                p.pop.popdown();
            }
            return;
        }
        if !self.allowed() {
            return;
        }
        let w = self.me.clone();
        self.image_input.settle_then("표 넣기 창", move |_| {
            let Some(s) = w.upgrade() else { return };
            if !s.allowed() {
                return;
            }
            // 코드 블록 안이면 크기를 고르게 하지 않고 바로 알린다 (넣을 때도 다시 본다).
            if s.in_code() {
                crate::logging::log("표 넣기: 코드 블록 안이라 창을 열지 않음");
                s.warn(IN_CODE_NOTICE);
                return;
            }
            let pop = s.insert_pop.borrow();
            let Some(p) = pop.as_ref() else { return };
            let (c, r) = s.last_size.get();
            p.cols.set_value(c as f64);
            p.rows.set_value(r as f64);
            if let Some(parent) = p.pop.parent()
                && let Some(b) = p.button.compute_bounds(&parent)
            {
                p.pop.set_pointing_to(Some(&gdk::Rectangle::new(
                    b.x() as i32,
                    b.y() as i32,
                    b.width() as i32,
                    b.height() as i32,
                )));
            }
            p.pop.popup();
            p.cols.grab_focus();
            p.cols.select_region(0, -1);
            crate::logging::log("표 넣기 창 열기");
        });
    }

    fn insert_from_pop(&self) {
        let size = {
            let pop = self.insert_pop.borrow();
            let Some(p) = pop.as_ref() else { return };
            p.cols.update();
            p.rows.update();
            let size = (
                p.cols.value_as_int().max(1) as usize,
                p.rows.value_as_int().max(1) as usize,
            );
            p.pop.popdown();
            size
        };
        self.last_size.set(size);
        self.view.grab_focus();
        self.insert_table(size.0, size.1);
    }

    /// 커서가 코드 블록 안인가 (펜스 줄 포함). 들여쓴 코드 블록도 코드 블록 단위라 같다.
    fn in_code(&self) -> bool {
        matches!(self.unit(self.cursor().0), Some((_, UnitKind::CodeBlock)))
    }

    /// 커서 줄에 빈 표를 넣는다 (TBL-6). 커서가 표·제목 같은 여러 줄 단위 안이면 그 단위 뒤에, 코드 블록 안이면 넣지 않고 알린다.
    pub fn insert_table(&self, cols: usize, rows: usize) {
        if !self.allowed() {
            return;
        }
        let cols = cols.clamp(table_edit::COLS.start, table_edit::COLS.end - 1);
        let rows = rows.clamp(table_edit::ROWS.start, table_edit::ROWS.end - 1);
        let buffer = self.view.buffer();
        let (line, _) = self.cursor();
        let unit = self.unit(line);
        if self.in_code() {
            crate::logging::log("표 넣기: 코드 블록 안이라 넣지 않음");
            self.warn(IN_CODE_NOTICE);
            return;
        }
        let anchor = unit.map_or(line, |(r, _)| r.end.saturating_sub(1).max(line));
        let n = buffer.line_count().max(1) as usize;
        let cur = self.line_text(anchor);
        let prev = (anchor > 0).then(|| self.line_text(anchor - 1));
        let next = (anchor + 1 < n).then(|| self.line_text(anchor + 1));
        let table = table_edit::empty_table(cols, rows, self.eol);
        let ins = table_edit::insertion(&cur, prev.as_deref(), next.as_deref(), &table, self.eol);
        let (Some(mut a), Some(mut b)) = (
            self.iter_at(anchor, &cur, ins.replace.start),
            self.iter_at(anchor, &cur, ins.replace.end),
        ) else {
            return;
        };
        let start = a.offset();
        self.state.suppress.set(true);
        buffer.begin_user_action();
        if a != b {
            buffer.delete(&mut a, &mut b);
        }
        buffer.insert(&mut a, &ins.text);
        let caret = start + ins.text[..ins.cursor].chars().count() as i32;
        buffer.place_cursor(&buffer.iter_at_offset(caret));
        buffer.end_user_action();
        self.state.suppress.set(false);
        self.view.scroll_mark_onscreen(&buffer.get_insert());
        crate::logging::log(&format!("표 넣기: 열 {cols} 행 {rows} (줄 {anchor})"));
    }
}
