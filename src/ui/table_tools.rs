//! 표 넣기·편집 (TBL-5~8, D65·D66). 규칙은 [`crate::table_edit`]에 있고 여기서는 버퍼에 적용만 한다.
//!
//! - 표 넣기 (TBL-6): 상단 바 표 버튼 → 칸 격자에서 크기를 고르는 작은 창(`gtk::Popover`, 격자 선택기) → 커서 줄에 빈 표.
//! - 표 안 키 (TBL-7): `Tab`·`Shift+Tab` 다음·이전 칸(마지막 칸에서 `Tab`은 새 행), `Enter` 아래에 새 행(마지막 행이 비었으면
//!   표 끝내기). 편집 영역 키 처리([`EditState::table_keys`])가 들여쓰기보다 먼저 부른다. 조합 중이면 입력기에 먼저 넘기고(D68),
//!   입력기가 쓰지 않으면 확정한 뒤 처리한다 (D43 ⑪).
//! - 격자 편집 키 (TBL-5): 격자 칸 안 화살표·`Home`·`End`·지우기 경계·`|` 이스케이프·붙여넣기 (그리기는 `ui::preview`).
//! - 표 도구 막대 (TBL-8): 커서가 표 안에 있으면 표 머리글 오른쪽(자리가 없으면 표 위·아래)에 뜨는 버튼 여섯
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
use crate::table_edit::{self, Change, Go, Move, Nav, Plan};

use super::behavior::{EditState, is_input_method_preedit};
use super::icons::{self, Icon};
use super::image_input::ImageInput;
use super::keys;
use super::preview::Preview;

/// 표와 도구 막대 사이 px.
const GAP: i32 = 4;
/// 표 넣기 창의 처음 값: 열 3, 행 2.
const DEFAULT_SIZE: (usize, usize) = (3, 2);
/// 격자 선택기 칸 크기·칸 사이 px (D66 A안).
const PICK_CELL: f64 = 20.0;
const PICK_GAP: f64 = 3.0;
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
    /// 격자 편집(TBL-5) 커서 이동. 참이면 `Shift`(선택 늘이기, 칸을 넘지 않음).
    Move(Move, bool),
    /// 격자 편집 지우기 (`Backspace`면 `back`, `Ctrl`이면 `word`): 칸 경계를 넘지 않는다.
    Erase {
        back: bool,
        word: bool,
    },
    /// 격자 편집 `|`: 칸이 나뉘지 않게 `\|`로 넣는다.
    Pipe,
}

impl TableKey {
    /// 격자 편집 중에만 받는 키 (원문 표에서는 GTK 그대로).
    fn grid_only(self) -> bool {
        !matches!(self, TableKey::Next | TableKey::Prev | TableKey::Enter)
    }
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

/// 표 넣기 창 (격자 선택기, TBL-6·D66).
struct InsertPop {
    pop: gtk::Popover,
    /// 창이 가리키는 상단 바 표 버튼.
    button: gtk::Button,
    /// 칸 격자 (마우스로 훑고 누르기, 화살표·Enter).
    area: gtk::DrawingArea,
    /// 고른 크기 글 ("3열 × 머리글 + 2행").
    label: gtk::Label,
}

/// 격자 선택기 색 (테마에 따라, [`TableTools::set_palette`]).
#[derive(Clone)]
struct PickColors {
    accent: gdk::RGBA,
    text: gdk::RGBA,
    border: gdk::RGBA,
    body: gdk::RGBA,
}

impl PickColors {
    fn new(p: &crate::theme::Palette) -> Self {
        let c = |s: &str| gdk::RGBA::parse(s).unwrap_or(gdk::RGBA::BLACK);
        Self {
            accent: c(p.accent),
            text: c(p.text),
            border: c(p.control_border),
            body: c(p.editor_bg),
        }
    }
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
    /// 격자 선택기에서 지금 고른 (열, 행).
    pick: Cell<(usize, usize)>,
    pick_colors: RefCell<PickColors>,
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
            pick: Cell::new(DEFAULT_SIZE),
            pick_colors: RefCell::new(PickColors::new(crate::theme::palette(
                crate::theme::Scheme::Light,
            ))),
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
        // 격자 편집 중 글자 붙여넣기 (TBL-5): 줄바꿈·`|`가 표를 깨지 않게 바꿔 넣는다. 파일·그림 붙여넣기는 그 전에 붙인
        // 이미지 입력 처리기가 먼저 가져간다 (그때는 여기까지 오지 않는다).
        let w = self.me.clone();
        self.view.connect_paste_clipboard(move |v| {
            if let Some(s) = w.upgrade()
                && s.paste_into_grid()
            {
                v.stop_signal_emission_by_name("paste-clipboard");
            }
        });
        let w = self.me.clone();
        *self.state.table_keys.borrow_mut() = Some(Box::new(move |keyval, mods, event| {
            w.upgrade()
                .map_or(glib::Propagation::Proceed, |s| s.key(keyval, mods, event))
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

    /// 문서 맨 앞에 줄바꿈 하나 (표가 한 줄 아래로, 커서는 그 칸 그대로). 실행 취소 한 번에 지워진다.
    fn line_above_table(&self) {
        let buffer = self.view.buffer();
        crate::logging::log("표: 맨 위 표 첫 칸 앞 Enter → 표 위에 빈 줄");
        self.state.suppress.set(true);
        buffer.begin_user_action();
        buffer.insert(&mut buffer.start_iter(), self.eol);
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

    /// 편집 영역 키 (들여쓰기·리스트 이어쓰기보다 먼저). 표 밖, 다른 키면 그대로 보낸다. Tab·Enter는 선택이 있으면 그대로
    /// (격자 칸 안 선택은 빼고).
    fn key(
        &self,
        keyval: gdk::Key,
        mods: gdk::ModifierType,
        event: Option<&gdk::Event>,
    ) -> glib::Propagation {
        use gdk::ModifierType as M;
        let m = keys::effective_mods(mods);
        let shift = m.contains(M::SHIFT_MASK);
        let ctrl = m.contains(M::CONTROL_MASK);
        let plain = !m.intersects(M::ALT_MASK | M::SUPER_MASK | M::META_MASK);
        let mv = |a: Move, word: Move| TableKey::Move(if ctrl { word } else { a }, shift);
        let k = match (keyval, m) {
            (gdk::Key::Tab, M::NO_MODIFIER_MASK) => TableKey::Next,
            (gdk::Key::ISO_Left_Tab | gdk::Key::Tab, M::SHIFT_MASK) => TableKey::Prev,
            (gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter, M::NO_MODIFIER_MASK) => {
                TableKey::Enter
            }
            (gdk::Key::Left | gdk::Key::KP_Left, _) if plain => mv(Move::Left, Move::WordLeft),
            (gdk::Key::Right | gdk::Key::KP_Right, _) if plain => mv(Move::Right, Move::WordRight),
            (gdk::Key::Up | gdk::Key::KP_Up, _) if plain && !ctrl => {
                TableKey::Move(Move::Up, shift)
            }
            (gdk::Key::Down | gdk::Key::KP_Down, _) if plain && !ctrl => {
                TableKey::Move(Move::Down, shift)
            }
            (gdk::Key::Home | gdk::Key::KP_Home, _) if plain && !ctrl => {
                TableKey::Move(Move::Home, shift)
            }
            (gdk::Key::End | gdk::Key::KP_End, _) if plain && !ctrl => {
                TableKey::Move(Move::End, shift)
            }
            (gdk::Key::BackSpace, _) if plain && !shift => TableKey::Erase {
                back: true,
                word: ctrl,
            },
            (gdk::Key::Delete | gdk::Key::KP_Delete, _) if plain && !shift => TableKey::Erase {
                back: false,
                word: ctrl,
            },
            (gdk::Key::bar, _) if plain && !ctrl => TableKey::Pipe,
            _ => return glib::Propagation::Proceed,
        };
        if !self.allowed() {
            return glib::Propagation::Proceed;
        }
        let has_sel = self.view.buffer().has_selection();
        // 밀린 다시 칠하기를 먼저 한다 (`grid_editing`): 커서를 칸 안으로 맞춘 뒤(실행 취소·Ctrl+Home 뒤) 그 자리에서 본다.
        let grid = self.preview.as_ref().and_then(|p| p.grid_editing());
        let (line, byte) = self.cursor();
        // Tab·Enter는 선택이 있으면 그대로 (들여쓰기·줄바꿈). 다만 격자 칸 안 선택(격자 편집은 선택 양 끝이 같은 표 안일 때만)이면
        // 칸 이동·새 행: 숨긴 원문 줄을 들여쓰지 않는다.
        if !k.grid_only() && has_sel && !grid.as_ref().is_some_and(|r| r.contains(&line)) {
            return glib::Propagation::Proceed;
        }
        if k.grid_only() && !grid.is_some_and(|r| r.contains(&line)) {
            // 표 밖에서 ↑·↓로 격자 표에 들어가면 같은 x 아래 칸으로 (GTK는 숨긴 원문 줄의 엉뚱한 자리로 간다).
            if let TableKey::Move(mv @ (Move::Up | Move::Down), false) = k
                && !has_sel
                && !self.state.uncommitted()
                && self.enter_grid(mv == Move::Down)
            {
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }
        // 조합 중 Backspace·Delete는 입력기가 조합 글자를 지운다.
        if matches!(k, TableKey::Erase { .. }) && self.state.uncommitted() {
            return glib::Propagation::Proceed;
        }
        let Some(found) = self.locate(line) else {
            return glib::Propagation::Proceed;
        };
        if self.state.composing() {
            // 조합 중에는 입력기가 이 키를 쓸 수 있다: 일본어 변환 확정 `Enter`, 중국어 후보 고르기 화살표 (D68).
            // 먼저 넘기고, 입력기가 쓰지 않는다고 하면 아래로 간다 (ibus는 받아 두었다가 쓰지 않은 키를 다시 보낸다).
            // GTK 기본 입력기의 유니코드 입력·죽은 키는 모르는 키를 삼키므로 넘기지 않는다. `|`도 넘기지 않는다: 입력기가 그대로
            // 확정하면 표가 깨진다 (아래에서 이스케이프해 넣는다).
            if k != TableKey::Pipe
                && let Some(pre) = self.state.pending()
                && is_input_method_preedit(&pre)
                && let Some(ev) = event
                && self.view.im_context_filter_keypress(ev)
            {
                return glib::Propagation::Stop;
            }
            // 키를 먹고 먼저 확정한 뒤(확정한 글자가 칸에 들어감) 그 자리에서 다시 본다.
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

    /// 격자 편집 중인 표 안인가 (TBL-5): 칸 이동·지우기 규칙을 쓴다. 원문으로 보이는 표(D32 큰 표, 리스트 항목 안 표)는 아니다.
    fn grid_at(&self, line: usize) -> bool {
        self.preview
            .as_ref()
            .and_then(|p| p.grid_editing())
            .is_some_and(|r| r.contains(&line))
    }

    /// 조합을 확정한 뒤의 표 키. 키를 이미 먹었으므로 표 규칙이 없으면 `Enter`는 줄바꿈을 직접 넣는다.
    fn key_after_settle(&self, k: TableKey) {
        if !self.allowed() {
            return;
        }
        let (line, byte) = self.cursor();
        if !k.grid_only() && self.view.buffer().has_selection() && !self.grid_at(line) {
            return;
        }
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
            TableKey::Move(mv, extend) => {
                self.grid_move(found, rel, byte, mv, extend);
                true
            }
            TableKey::Erase { back, word } => self.grid_erase(found, rel, byte, back, word),
            TableKey::Pipe => {
                self.grid_insert(found, "|");
                true
            }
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
            // 문서 맨 위 표의 첫 머리글 칸 맨 앞: 표 위에 빈 줄 (격자에서는 줄 맨 앞에 커서를 둘 수 없다, D66).
            TableKey::Enter
                if first == 0
                    && table_edit::at_first_cell_start(&lines, rel, byte)
                    && self.grid_at(line) =>
            {
                self.line_above_table();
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

    // ---- 격자 편집 (TBL-5, D66) ----

    /// 격자 안 커서 이동. 선택이 있는데 `Shift` 없이 `←`·`→`면 선택 처음·끝으로 접는다 (GTK와 같게).
    fn grid_move(&self, found: &Found, rel: usize, byte: usize, mv: Move, extend: bool) {
        let buffer = self.view.buffer();
        let lines = found.refs();
        let first = found.lines.start;
        if extend {
            if let Some((l, b)) = table_edit::extend(&lines, rel, byte, mv)
                && let Some(it) = self.iter_at(first + l, lines[l], b)
            {
                buffer.move_mark(&buffer.get_insert(), &it);
                self.view.scroll_mark_onscreen(&buffer.get_insert());
            }
            return;
        }
        if let Some((a, z)) = buffer.selection_bounds()
            && matches!(mv, Move::Left | Move::Right)
        {
            buffer.place_cursor(if mv == Move::Left { &a } else { &z });
            return;
        }
        match table_edit::step(&lines, rel, byte, mv) {
            Some(Go::To(l, b)) => self.move_cursor(first + l, lines[l], b),
            Some(Go::Above) if first > 0 => {
                if let Some(mut it) = buffer.iter_at_line(first as i32 - 1) {
                    if !it.ends_line() {
                        it.forward_to_line_end();
                    }
                    crate::logging::log("표: 격자 위로 나감");
                    buffer.place_cursor(&it);
                    self.view.scroll_mark_onscreen(&buffer.get_insert());
                }
            }
            Some(Go::Below) if (found.lines.end as i32) < buffer.line_count() => {
                if let Some(it) = buffer.iter_at_line(found.lines.end as i32) {
                    crate::logging::log("표: 격자 아래로 나감");
                    buffer.place_cursor(&it);
                    self.view.scroll_mark_onscreen(&buffer.get_insert());
                }
            }
            _ => {}
        }
    }

    /// 표 밖 커서가 한 화면 줄 아래(`down`)·위로 가면 격자 표에 들어갈 때, 같은 x 아래 칸으로 옮긴다. 옮겼으면 참.
    fn enter_grid(&self, down: bool) -> bool {
        let Some(p) = self.preview.as_ref() else {
            return false;
        };
        let buffer = self.view.buffer();
        let ins = buffer.iter_at_mark(&buffer.get_insert());
        let mut it = ins;
        let moved = if down {
            self.view.forward_display_line(&mut it)
        } else {
            self.view.backward_display_line(&mut it)
        };
        if !moved || it.line() == ins.line() {
            return false;
        }
        let x = self.view.cursor_locations(Some(&ins)).0.x();
        let Some((l, b)) = p.grid_entry(it.line().max(0) as usize, x) else {
            return false;
        };
        let text = self.line_text(l);
        crate::logging::log(&format!(
            "표: {} 격자로 들어감 → {l}:{b}",
            if down { "↓" } else { "↑" }
        ));
        self.move_cursor(l, &text, b as usize);
        true
    }

    /// 격자 지우기. 칸 경계(처음 Backspace·끝 Delete)에서는 아무것도 지우지 않고 키를 먹는다. 글자 하나는 GTK에 맡긴다
    /// (`false`). 여러 칸에 걸친 선택은 지우지 않는다 (파이프가 지워져 칸이 합쳐지지 않게).
    fn grid_erase(&self, found: &Found, rel: usize, byte: usize, back: bool, word: bool) -> bool {
        let buffer = self.view.buffer();
        let lines = found.refs();
        if let Some((a, z)) = buffer.selection_bounds() {
            let g = table_edit::grid_cell(&lines, rel, byte);
            let inside = |it: &gtk::TextIter| {
                let (l, b) = (it.line().max(0) as usize, it.line_index().max(0) as usize);
                g.as_ref().is_some_and(|g| {
                    l == found.lines.start + g.line && g.span.start <= b && b <= g.span.end
                })
            };
            if inside(&a) && inside(&z) {
                return false;
            }
            crate::logging::log("표: 여러 칸에 걸친 선택은 지우지 않음");
            return true;
        }
        match table_edit::erase(&lines, rel, byte, back, word) {
            None => true,
            Some(_) if !word => false,
            Some(r) => {
                let l = found.lines.start + rel;
                if let (Some(mut a), Some(mut z)) = (
                    self.iter_at(l, lines[rel], r.start),
                    self.iter_at(l, lines[rel], r.end),
                ) {
                    buffer.begin_user_action();
                    buffer.delete_interactive(&mut a, &mut z, true);
                    buffer.end_user_action();
                }
                true
            }
        }
    }

    /// 격자 칸에 글 넣기 (선택이 있으면 바꾼다): `|`는 `\|`로, 줄바꿈은 공백으로 ([`table_edit::cell_text`]).
    fn grid_insert(&self, found: &Found, text: &str) {
        let buffer = self.view.buffer();
        let _ = found;
        buffer.begin_user_action();
        buffer.delete_selection(true, true);
        let at = buffer.iter_at_mark(&buffer.get_insert());
        let mut ls = at;
        ls.set_line_offset(0);
        let before = buffer.text(&ls, &at, true);
        let t = table_edit::cell_text(&before, text);
        buffer.insert_interactive_at_cursor(&t, true);
        buffer.end_user_action();
        self.view.scroll_mark_onscreen(&buffer.get_insert());
    }

    /// 붙여넣기를 격자 칸에 넣으면 참 (GTK 기본 붙여넣기를 막는다). 클립보드에 글자가 없으면 그대로 둔다.
    fn paste_into_grid(&self) -> bool {
        if !self.allowed() {
            return false;
        }
        let (line, _) = self.cursor();
        if !self.grid_at(line) {
            return false;
        }
        let cb = self.view.clipboard();
        let (_, has_text, _) = super::image_input::clipboard_kinds(&cb);
        if !has_text {
            return false;
        }
        let w = self.me.clone();
        self.image_input.settle_then("표 붙여넣기", move |_| {
            let w = w.clone();
            glib::MainContext::default().spawn_local(async move {
                let text = cb.read_text_future().await;
                let Some(s) = w.upgrade() else { return };
                let Ok(Some(text)) = text else { return };
                let (line, _) = s.cursor();
                if !s.allowed() || !s.grid_at(line) {
                    return;
                }
                if let Some(found) = s.locate(line) {
                    crate::logging::log(&format!("표: 칸에 붙여넣기 {}바이트", text.len()));
                    s.grid_insert(&found, &text);
                }
            });
        });
        true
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
        let (mut ya, mut ha) = self.view.line_yrange(&a);
        let (mut yb, mut hb) = self.view.line_yrange(&b);
        // 표 오른쪽 끝: 격자(격자 편집 TBL-5)면 격자 테두리, 원문이면 머리글·구분 줄 끝 가운데 먼 쪽 (원문 칸 맞춤 TBL-3으로
        // 행 너비가 같다).
        let grid = self.preview.as_ref().and_then(|p| p.table_box(r.start));
        let right = match grid {
            Some((gx, gy, gw, gh)) => {
                // 머리글 행 높이: 첫 본문 행 줄(받침 줄 다음 행)의 자리 위까지. 모르면 줄 높이.
                let head = buffer
                    .iter_at_line(r.start as i32 + 2)
                    .filter(|_| r.len() > 2)
                    .map(|it| self.view.line_yrange(&it).0 - gy)
                    .filter(|h| *h > 0)
                    .unwrap_or(ha);
                (ya, ha, yb, hb) = (gy, head, gy, gh);
                Some(gx + gw)
            }
            None => match (self.line_end_x(r.start), self.line_end_x(r.start + 1)) {
                (Some(x0), Some(x1)) => Some(x0.max(x1)),
                _ => None,
            },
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

    /// 상단 바 표 버튼에 넣기 창(격자 선택기)을 붙인다.
    pub fn attach_insert(self: &Rc<Self>, button: &gtk::Button) {
        let pop = gtk::Popover::new();
        pop.add_css_class("lmp-tablepop");
        pop.set_position(gtk::PositionType::Bottom);
        // 왼쪽 끝을 버튼에 맞춰 오른쪽·아래로만 늘어난다: 가장자리 칸에 마우스를 올려 격자가 커져도 칸이 마우스 밑에서 밀리지 않게.
        pop.set_halign(gtk::Align::Start);
        // 합성 관리자 없는 X11(투명 창 없음)에서는 그림자·둥근 모서리·화살표 자리가 검게 칠해진다: 평평한 창으로.
        if !pop.display().is_composited() {
            pop.set_has_arrow(false);
            pop.add_css_class("lmp-flat");
        }
        // 창의 부모는 버튼이 아니라 상단 바: 상단 바 버튼은 포커스를 받지 않게(`can-focus` 거짓) 해 두었고, 그 아래 위젯은
        // 모두 포커스를 받을 수 없어 창이 키를 받지 못한다. 화살표는 버튼을 가리키게 한다 ([`Self::toggle_insert`]).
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
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let title = gtk::Label::new(Some("표 삽입"));
        title.add_css_class("lmp-tablepop-title");
        title.set_xalign(0.0);
        title.set_hexpand(true);
        let label = gtk::Label::new(Some(&table_edit::pick_label(DEFAULT_SIZE)));
        label.add_css_class("lmp-tablepop-size");
        label.set_xalign(1.0);
        head.append(&title);
        head.append(&label);
        let area = gtk::DrawingArea::new();
        area.add_css_class("lmp-tablepick");
        area.set_focusable(true);
        area.set_can_focus(true);
        area.set_halign(gtk::Align::Start);
        area.update_property(&[
            gtk::accessible::Property::Label("표 크기"),
            gtk::accessible::Property::Description(
                "화살표로 열·행 수를 고르고 Enter로 넣습니다. 맨 윗줄은 머리글 행입니다.",
            ),
        ]);
        let hint = gtk::Label::new(Some("맨 윗줄은 머리글 · 화살표로 고르고 Enter"));
        hint.add_css_class("lmp-tablepop-hint");
        hint.set_xalign(0.0);
        bx.append(&head);
        bx.append(&area);
        bx.append(&hint);
        pop.set_child(Some(&bx));
        {
            let w = self.me.clone();
            area.set_draw_func(move |_, cr, _, _| {
                if let Some(s) = w.upgrade() {
                    s.draw_pick(cr);
                }
            });
        }
        // 마우스: 칸 위에 올리면 그 크기, 누르면 넣기.
        {
            let motion = gtk::EventControllerMotion::new();
            let w = self.me.clone();
            motion.connect_motion(move |_, x, y| {
                if let Some(s) = w.upgrade() {
                    s.pick_hover(x, y);
                }
            });
            area.add_controller(motion);
            let click = gtk::GestureClick::new();
            click.set_button(gdk::BUTTON_PRIMARY);
            let w = self.me.clone();
            click.connect_released(move |_, _, x, y| {
                if let Some(s) = w.upgrade() {
                    s.pick_hover(x, y);
                    s.insert_from_pop();
                }
            });
            area.add_controller(click);
        }
        // 키: 화살표로 크기, Enter·Space로 넣기 (Esc는 창이 닫는다).
        {
            let key = gtk::EventControllerKey::new();
            key.set_propagation_phase(gtk::PropagationPhase::Capture);
            let w = self.me.clone();
            key.connect_key_pressed(move |_, keyval, _, mods| {
                let Some(s) = w.upgrade() else {
                    return glib::Propagation::Proceed;
                };
                if !keys::effective_mods(mods).is_empty() {
                    return glib::Propagation::Proceed;
                }
                let d = match keyval {
                    gdk::Key::Left | gdk::Key::KP_Left => (-1, 0),
                    gdk::Key::Right | gdk::Key::KP_Right => (1, 0),
                    gdk::Key::Up | gdk::Key::KP_Up => (0, -1),
                    gdk::Key::Down | gdk::Key::KP_Down => (0, 1),
                    gdk::Key::Return
                    | gdk::Key::KP_Enter
                    | gdk::Key::ISO_Enter
                    | gdk::Key::space
                    | gdk::Key::KP_Space => {
                        s.insert_from_pop();
                        return glib::Propagation::Stop;
                    }
                    _ => return glib::Propagation::Proceed,
                };
                s.set_pick(table_edit::pick_step(s.pick.get(), d.0, d.1));
                glib::Propagation::Stop
            });
            pop.add_controller(key);
        }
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
            area,
            label,
        });
        self.set_pick(DEFAULT_SIZE);
    }

    /// 테마 색 (격자 선택기).
    pub fn set_palette(&self, p: &crate::theme::Palette) {
        *self.pick_colors.borrow_mut() = PickColors::new(p);
        if let Some(ip) = self.insert_pop.borrow().as_ref() {
            ip.area.queue_draw();
        }
    }

    /// 격자 선택기 크기를 고른다: 글·접근성 이름·격자 크기(가장자리에 닿으면 늘어남)를 맞춘다.
    fn set_pick(&self, size: (usize, usize)) {
        let changed = self.pick.replace(size) != size;
        let ip = self.insert_pop.borrow();
        let Some(ip) = ip.as_ref() else { return };
        let (vc, vr) = table_edit::pick_view(size);
        let pitch = PICK_CELL + PICK_GAP;
        ip.area
            .set_content_width((vc as f64 * pitch - PICK_GAP).round() as i32);
        ip.area
            .set_content_height(((vr + 1) as f64 * pitch - PICK_GAP).round() as i32);
        let text = table_edit::pick_label(size);
        ip.label.set_text(&text);
        ip.area
            .update_property(&[gtk::accessible::Property::Label(&format!(
                "표 크기: {text}"
            ))]);
        ip.area.queue_draw();
        if changed && ip.pop.is_visible() {
            crate::logging::log(&format!("표 넣기 격자: {text}"));
        }
    }

    /// 마우스가 격자 선택기 (x, y)에 있다: 그 칸까지의 크기.
    fn pick_hover(&self, x: f64, y: f64) {
        if x < 0.0 || y < 0.0 {
            return;
        }
        let pitch = PICK_CELL + PICK_GAP;
        let (vc, vr) = table_edit::pick_view(self.pick.get());
        let col = ((x / pitch) as usize).min(vc - 1);
        let row = ((y / pitch) as usize).min(vr);
        self.set_pick(table_edit::pick_at(col, row));
    }

    /// 격자 선택기 그리기: 고른 칸(머리글 줄은 진하게)은 강조색, 나머지는 빈 칸.
    fn draw_pick(&self, cr: &gtk::cairo::Context) {
        let c = self.pick_colors.borrow().clone();
        let (cols, rows) = self.pick.get();
        let (vc, vr) = table_edit::pick_view((cols, rows));
        let pitch = PICK_CELL + PICK_GAP;
        let set = |cr: &gtk::cairo::Context, col: &gdk::RGBA, a: f64| {
            cr.set_source_rgba(
                col.red() as f64,
                col.green() as f64,
                col.blue() as f64,
                col.alpha() as f64 * a,
            );
        };
        for r in 0..=vr {
            for k in 0..vc {
                let on = k < cols && r <= rows;
                let (x, y) = (k as f64 * pitch + 0.5, r as f64 * pitch + 0.5);
                let (w, h, rad) = (PICK_CELL - 1.0, PICK_CELL - 1.0, 3.0);
                let path = |cr: &gtk::cairo::Context| {
                    cr.new_sub_path();
                    cr.arc(x + w - rad, y + rad, rad, -std::f64::consts::FRAC_PI_2, 0.0);
                    cr.arc(
                        x + w - rad,
                        y + h - rad,
                        rad,
                        0.0,
                        std::f64::consts::FRAC_PI_2,
                    );
                    cr.arc(
                        x + rad,
                        y + h - rad,
                        rad,
                        std::f64::consts::FRAC_PI_2,
                        std::f64::consts::PI,
                    );
                    cr.arc(
                        x + rad,
                        y + rad,
                        rad,
                        std::f64::consts::PI,
                        1.5 * std::f64::consts::PI,
                    );
                    cr.close_path();
                };
                path(cr);
                match (on, r == 0) {
                    (true, true) => set(cr, &c.accent, 0.34),
                    (true, false) => set(cr, &c.accent, 0.16),
                    (false, true) => set(cr, &c.text, 0.07),
                    (false, false) => set(cr, &c.body, 1.0),
                }
                let _ = cr.fill_preserve();
                if on {
                    set(cr, &c.accent, 1.0);
                } else {
                    set(cr, &c.border, 1.0);
                }
                cr.set_line_width(1.0);
                let _ = cr.stroke();
            }
        }
    }

    pub fn insert_open(&self) -> bool {
        self.insert_pop
            .borrow()
            .as_ref()
            .is_some_and(|p| p.pop.is_visible())
    }

    /// 표 버튼: 넣기 창을 열거나 닫는다. 열 때는 편집 영역의 조합을 먼저 확정한다 (D43 ⑪: 늦게 온 확정이 창으로 새지 않게).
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
            s.set_pick(s.last_size.get());
            let pop = s.insert_pop.borrow();
            let Some(p) = pop.as_ref() else { return };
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
            p.area.grab_focus();
            crate::logging::log("표 넣기 창 열기");
            // 시험(마우스로 칸 고르기)이 누를 자리: 배정이 끝난 뒤 창(표면) 기준 격자 왼쪽 위.
            p.area.add_tick_callback(|area, _| {
                let Some(native) = area.native() else {
                    return glib::ControlFlow::Break;
                };
                if area.width() == 0 {
                    return glib::ControlFlow::Continue;
                }
                if let Some(pt) = area.compute_point(&native, &gtk::graphene::Point::new(0.0, 0.0))
                {
                    let (sx, sy) = native.surface_transform();
                    crate::logging::log(&format!(
                        "표 넣기 격자 자리: {:.0},{:.0} 칸 {}",
                        pt.x() as f64 + sx,
                        pt.y() as f64 + sy,
                        PICK_CELL + PICK_GAP
                    ));
                }
                glib::ControlFlow::Break
            });
        });
    }

    fn insert_from_pop(&self) {
        let size = self.pick.get();
        if let Some(p) = self.insert_pop.borrow().as_ref() {
            p.pop.popdown();
        }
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
