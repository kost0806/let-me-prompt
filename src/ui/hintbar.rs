//! 하단 안내 줄 (WIN-7, EXIT-8, EXIT-10, CFG-4, WIN-11, §4.7 안내 줄 상태).
//!
//! 상태는 여럿이 동시에 걸릴 수 있다. 보이는 것은 우선순위가 가장 높은 하나 (D36, [`pick_state`]):
//! 잠깐 알림(IMG-6 "이미지를 저장했어요" 등, 몇 초 뒤 사라짐) > 오류(빨강) > 기록 패널(회색, HIST-5) >
//! 찾기(회색, EDIT-9: 찾기 상자의 입력 칸에 포커스가 있을 때) > 경고(노랑) > 정보(파랑) > 기본(회색).
//! 잠깐 알림은 방금 한 동작의 결과라 오류 위에도 잠깐 보이고, 사라지면 그 아래 상태(오류가 걸려 있으면 오류)로 돌아간다.
//! 저장 실패 오류([다시 시도])는 패널 위에서도 보여야 해서 패널보다 위다. 저장 실패 오류는 다시 시도나 닫기 저장이
//! 성공하면 내린다 ([`HintBar::clear_error`]).
//! 기록 패널이 열린 동안은 잠깐 알림의 `Ctrl+Z 되돌리기` 칩을 숨긴다 (그때 `Ctrl+Z`는 검색 칸으로 간다, D33).

use std::cell::{Cell, RefCell};

use gtk::prelude::*;

use super::icons::{self, Icon};

pub struct HintBar {
    pub root: gtk::Box,
    default_box: gtk::Box,
    count: gtk::Label,
    /// 지금 보이는 줄 수·글자 수 (창 너비가 바뀌면 다시 쓴다).
    counts: Cell<Option<Counts>>,
    /// 지금 보이는 줄인 정도 ([`count_variants`]의 번호). 바뀔 때만 로그를 남긴다.
    count_level: Cell<Option<usize>>,
    /// 기본·경고 상태의 단축키 칩 (설정 단축키를 보여준다).
    chips: Vec<(gtk::Label, gtk::Label)>,
    error_box: gtk::Box,
    error_label: gtk::Label,
    pub retry: gtk::Button,
    warn_box: gtk::Box,
    warn_label: gtk::Label,
    info_box: gtk::Box,
    /// 정보 상태의 첫 줄 (아이콘 · 문구 · [명령 복사]). 시험이 버튼 자리를 여기서 구한다.
    info_line: gtk::Box,
    info_label: gtk::Label,
    info_cmd: gtk::Label,
    pub copy: gtk::Button,
    panel_box: gtk::Box,
    panel_label: gtk::Label,
    panel_close_chip: gtk::Label,
    /// 기록 패널이 열려 있음 (보관 한도 값).
    panel: RefCell<Option<usize>>,
    find_box: gtk::Box,
    find_enter: gtk::Label,
    /// `Shift+Enter 이전` (찾을 글 칸에서만).
    find_prev: Vec<gtk::Widget>,
    find_close: gtk::Label,
    /// 찾기 상자의 입력 칸에 포커스가 있음 (EDIT-9).
    find: RefCell<Option<FindHint>>,
    flash_box: gtk::Box,
    flash_ok: gtk::DrawingArea,
    flash_warn: gtk::DrawingArea,
    flash_label: gtk::Label,
    flash_undo: gtk::Box,
    /// 잠깐 알림의 동작 버튼 (FILE-4 "경로만 넣기"). 누르면 할 일은 부르는 쪽이 붙인다.
    pub flash_action: gtk::Button,
    flash: RefCell<Option<Flash>>,
    flash_gen: Cell<u32>,
    /// 저장 알림([`FlashKind::Done`])이 보이는지가 바뀔 수 있을 때 부른다 (상단 바 이미지 버튼 강조, 시안 ImagePaste).
    done_watch: RefCell<Option<DoneWatch>>,
    error: RefCell<Option<String>>,
    warnings: RefCell<Vec<String>>,
    /// 정보 상태의 문구와 명령. 명령이 없으면 명령 줄과 [명령 복사]를 숨긴다 (D47).
    info: RefCell<Option<(String, Option<String>)>>,
}

/// [`HintBar::set_done_watch`]에 넘기는 것.
type DoneWatch = Box<dyn Fn(bool)>;

/// 찾기 상태 (EDIT-9, 시안 Find): 어느 칸에 포커스가 있고 상자를 무엇으로 닫는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindHint {
    /// 바꿀 글 칸 (`Enter` = 바꾸고 다음). 아니면 찾을 글 칸 (`Enter` = 다음, `Shift+Enter` = 이전).
    pub replace_field: bool,
    /// 닫는 단축키 표기 (찾기 `Ctrl+F`, 바꾸기 `Ctrl+H`).
    pub close: &'static str,
}

/// 잠깐 알림의 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashKind {
    /// 파란색 + 체크 (이미지 저장, IMG-6). 보이는 동안 상단 바의 이미지·파일 버튼을 강조한다.
    Done,
    /// 파란색 + 체크, 버튼 강조 없음 (찾아 바꾸기 "N곳을 바꿨어요", EDIT-9).
    Changed,
    /// 노란색 + 경고 (이미지가 아닌 파일 거절 등).
    Warn,
}

struct Flash {
    kind: FlashKind,
    message: String,
    /// `Ctrl+Z 되돌리기` 칩을 보이는가.
    undo: bool,
    /// 동작 버튼 글자 (없으면 숨김).
    action: Option<String>,
}

fn kbd(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class("lmp-kbd");
    l.set_valign(gtk::Align::Center);
    l
}

fn spacer() -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    b.set_hexpand(true);
    b
}

fn message_label() -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l.set_xalign(0.0);
    l
}

impl HintBar {
    pub fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("lmp-hintbar");

        let default_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        default_box.set_hexpand(true);
        let count = gtk::Label::new(Some("마크다운 · 0줄 · 0자"));
        // 이 칸이 창을 넓히지 않게 최소 너비를 정해 둔다 (예전 "마크다운 · 0줄" 정도).
        // 보통은 [`HintBar::fit_counts`]가 자리에 맞는 짧은 문구를 골라 잘리지 않는다. 그래도 넘치면 말줄임.
        count.set_ellipsize(gtk::pango::EllipsizeMode::End);
        count.set_width_chars(COUNT_MIN_CHARS);
        count.set_xalign(0.0);
        default_box.append(&count);
        default_box.append(&spacer());
        let save_chip = kbd("Ctrl+Enter");
        default_box.append(&save_chip);
        default_box.append(&gtk::Label::new(Some("저장하고 닫기")));
        let sep = gtk::Label::new(Some("·"));
        sep.add_css_class("lmp-sep");
        default_box.append(&sep);
        let discard_chip = kbd("Shift+Esc");
        default_box.append(&discard_chip);
        default_box.append(&gtk::Label::new(Some("버리고 닫기")));
        root.append(&default_box);

        // 오류 (EXIT-10, INT-3 ①).
        let error_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        error_box.set_hexpand(true);
        let icon = icons::widget(Icon::Error);
        icon.add_css_class("lmp-error-icon");
        error_box.append(&icon);
        let error_label = message_label();
        error_label.set_hexpand(true);
        error_box.append(&error_label);
        let retry = gtk::Button::with_label("다시 시도");
        retry.add_css_class("lmp-retry");
        retry.set_valign(gtk::Align::Center);
        retry.set_focus_on_click(false);
        error_box.append(&retry);
        error_box.set_visible(false);
        root.append(&error_box);

        // 경고 (CFG-4, 설정 파일 값 오류): 아이콘 + 문장 + 단축키 칩만.
        let warn_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        warn_box.set_hexpand(true);
        let icon = icons::widget(Icon::Warning);
        icon.add_css_class("lmp-warn-icon");
        warn_box.append(&icon);
        let warn_label = message_label();
        warn_label.set_hexpand(true);
        warn_box.append(&warn_label);
        let warn_save = kbd("Ctrl+Enter");
        let warn_discard = kbd("Shift+Esc");
        warn_save.set_tooltip_text(Some("저장하고 닫기"));
        warn_discard.set_tooltip_text(Some("버리고 닫기"));
        warn_box.append(&warn_save);
        warn_box.append(&warn_discard);
        warn_box.set_visible(false);
        root.append(&warn_box);

        // 정보 (WIN-11): 두 줄. 문장 + [명령 복사] / 명령.
        let info_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        info_box.set_hexpand(true);
        let line1 = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let icon = icons::widget(Icon::Info);
        icon.add_css_class("lmp-info-icon");
        line1.append(&icon);
        let info_label = message_label();
        info_label.set_hexpand(true);
        line1.append(&info_label);
        let copy = gtk::Button::with_label("명령 복사");
        copy.add_css_class("lmp-info-btn");
        copy.set_valign(gtk::Align::Center);
        copy.set_focus_on_click(false);
        line1.append(&copy);
        info_box.append(&line1);
        let info_cmd = gtk::Label::new(None);
        info_cmd.add_css_class("lmp-info-cmd");
        info_cmd.set_xalign(0.0);
        info_cmd.set_selectable(false);
        info_cmd.set_ellipsize(gtk::pango::EllipsizeMode::End);
        info_box.append(&info_cmd);
        info_box.set_visible(false);
        root.append(&info_box);

        // 기록 패널 (HIST-5, 시안 History): "기록 · 최근 N개까지" + ↑↓ 고르기 · Enter 넣기 · Ctrl+R 닫기.
        let panel_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        panel_box.set_hexpand(true);
        let panel_label = gtk::Label::new(None);
        panel_label.add_css_class("lmp-hist-hint");
        panel_box.append(&panel_label);
        panel_box.append(&spacer());
        let panel_close_chip = kbd("Ctrl+R");
        let items: [(gtk::Label, &str); 3] = [
            (kbd("↑↓"), "고르기"),
            (kbd("Enter"), "넣기"),
            (panel_close_chip.clone(), "닫기"),
        ];
        for (i, (chip, what)) in items.into_iter().enumerate() {
            if i > 0 {
                let sep = gtk::Label::new(Some("·"));
                sep.add_css_class("lmp-sep");
                panel_box.append(&sep);
            }
            panel_box.append(&chip);
            panel_box.append(&gtk::Label::new(Some(what)));
        }
        panel_box.set_visible(false);
        root.append(&panel_box);
        // 찾기 (EDIT-9, 시안 Find): "찾기 · 마크다운 원문에서" + Enter 다음 · Shift+Enter 이전 · Ctrl+F 닫기.
        let find_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        find_box.set_hexpand(true);
        let find_label = gtk::Label::new(Some("찾기 · 마크다운 원문에서"));
        find_label.add_css_class("lmp-hist-hint");
        find_box.append(&find_label);
        find_box.append(&spacer());
        find_box.append(&kbd("Enter"));
        let find_enter = gtk::Label::new(Some("다음"));
        find_box.append(&find_enter);
        let sep = gtk::Label::new(Some("·"));
        sep.add_css_class("lmp-sep");
        let prev_chip = kbd("Shift+Enter");
        let prev_label = gtk::Label::new(Some("이전"));
        let find_prev: Vec<gtk::Widget> =
            vec![sep.upcast(), prev_chip.upcast(), prev_label.upcast()];
        for w in &find_prev {
            find_box.append(w);
        }
        let sep = gtk::Label::new(Some("·"));
        sep.add_css_class("lmp-sep");
        find_box.append(&sep);
        let find_close = kbd("Ctrl+F");
        find_box.append(&find_close);
        find_box.append(&gtk::Label::new(Some("닫기")));
        find_box.set_visible(false);
        root.append(&find_box);
        // 잠깐 알림 (IMG-6, 시안 ImagePaste): 아이콘 + 문장 + [Ctrl+Z 되돌리기].
        let flash_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        flash_box.set_hexpand(true);
        let flash_ok = icons::widget(Icon::Saved);
        flash_ok.add_css_class("lmp-info-icon");
        flash_box.append(&flash_ok);
        let flash_warn = icons::widget(Icon::Warning);
        flash_warn.add_css_class("lmp-warn-icon");
        flash_box.append(&flash_warn);
        let flash_label = message_label();
        flash_label.set_hexpand(true);
        flash_box.append(&flash_label);
        let flash_undo = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        flash_undo.append(&kbd("Ctrl+Z"));
        flash_undo.append(&gtk::Label::new(Some("되돌리기")));
        flash_box.append(&flash_undo);
        let flash_action = gtk::Button::with_label("");
        flash_action.add_css_class("lmp-flash-btn");
        flash_action.set_valign(gtk::Align::Center);
        flash_action.set_focus_on_click(false);
        flash_action.set_can_focus(false);
        flash_action.set_visible(false);
        flash_box.append(&flash_action);
        flash_box.set_visible(false);
        root.append(&flash_box);

        Self {
            root,
            panel_box,
            panel_label,
            panel_close_chip,
            panel: RefCell::new(None),
            find_box,
            find_enter,
            find_prev,
            find_close,
            find: RefCell::new(None),
            default_box,
            count,
            counts: Cell::new(None),
            count_level: Cell::new(None),
            chips: vec![(save_chip, discard_chip), (warn_save, warn_discard)],
            error_box,
            error_label,
            retry,
            warn_box,
            warn_label,
            info_box,
            info_line: line1,
            info_label,
            info_cmd,
            copy,
            flash_box,
            flash_ok,
            flash_warn,
            flash_label,
            flash_undo,
            flash_action,
            flash: RefCell::new(None),
            flash_gen: Cell::new(0),
            done_watch: RefCell::new(None),
            error: RefCell::new(None),
            warnings: RefCell::new(Vec::new()),
            info: RefCell::new(None),
        }
    }

    /// 왼쪽 상태 "마크다운 · N줄 · M자 (선택 K자)" (WIN-7, D59). 값이 바뀔 때만 다시 쓰고 로그를 남긴다.
    pub fn set_counts(&self, counts: Counts) {
        if self.counts.replace(Some(counts)) == Some(counts) {
            return;
        }
        crate::logging::log(&format!("안내 줄 글자 수: {}", count_variants(counts)[1]));
        self.fit_counts();
    }

    /// 지금 칸 너비에 들어가는 가장 긴 문구를 고른다 ([`count_variants`]).
    /// 창 너비가 바뀔 때도 부른다. 안내 줄 위젯만 재므로 짧다 (NFR-3).
    pub fn fit_counts(&self) {
        let Some(c) = self.counts.get() else { return };
        if !self.default_box.is_visible() {
            // 다른 상태가 보이는 중: 기본 상태로 돌아올 때 고른다 (refresh).
            return;
        }
        let variants = count_variants(c);
        let width = self.root.width();
        let level = if width <= 0 {
            // 아직 배치 전: 긴 문구로 두고, 창이 뜬 뒤 다시 고른다.
            0
        } else {
            // 칸 말고 나머지(칩, 여백)가 차지하는 너비를 빼면 칸에 줄 수 있는 너비.
            let (_, root_nat, _, _) = self.root.measure(gtk::Orientation::Horizontal, -1);
            let (_, count_nat, _, _) = self.count.measure(gtk::Orientation::Horizontal, -1);
            let avail = width - (root_nat - count_nat);
            variants
                .iter()
                .position(|v| self.count.create_pango_layout(Some(v)).pixel_size().0 <= avail)
                .unwrap_or(variants.len() - 1)
        };
        self.count.set_text(&variants[level]);
        if self.count_level.replace(Some(level)) != Some(level) {
            crate::logging::log(&format!(
                "안내 줄 글자 수 칸: {level} ({})",
                variants[level]
            ));
        }
    }

    /// 단축키 칩 글자 (설정에서 바꾼 단축키, EXIT-8).
    pub fn set_shortcuts(&self, save: &str, discard: &str) {
        for (s, d) in &self.chips {
            s.set_text(save);
            d.set_text(discard);
        }
        self.fit_counts();
    }

    /// 기록 패널 상태 (HIST-5). `limit` = 설정의 보관 개수, `close` = 기록 열기/닫기 단축키 표기.
    /// `None`이면 패널 상태를 끈다.
    pub fn set_panel(&self, limit: Option<usize>, close: &str) {
        if let Some(n) = limit {
            self.panel_label.set_text(&format!("기록 · 최근 {n}개까지"));
            self.panel_close_chip.set_text(close);
        }
        *self.panel.borrow_mut() = limit;
        self.refresh();
    }

    /// 찾기 상태 (EDIT-9): 찾기 상자의 입력 칸에 포커스가 있는 동안. `None`이면 끈다.
    pub fn set_find(&self, find: Option<FindHint>) {
        if *self.find.borrow() == find {
            return;
        }
        if let Some(f) = find {
            self.find_enter.set_text(if f.replace_field {
                "바꾸고 다음"
            } else {
                "다음"
            });
            for w in &self.find_prev {
                w.set_visible(!f.replace_field);
            }
            self.find_close.set_text(f.close);
        }
        *self.find.borrow_mut() = find;
        self.refresh();
    }

    /// 오류 상태(빨간색). `retry`가 거짓이면 [다시 시도] 버튼을 숨긴다 (읽기 실패).
    pub fn show_error(&self, message: &str, retry: bool) {
        self.error_label.set_text(message);
        self.error_label.set_tooltip_text(Some(message));
        self.retry.set_visible(retry);
        *self.error.borrow_mut() = Some(message.to_string());
        self.refresh();
    }

    /// 오류 상태를 내린다 (저장 실패 뒤 다시 시도·닫기 저장이 성공했을 때, D36).
    pub fn clear_error(&self) {
        if self.error.borrow_mut().take().is_some() {
            self.refresh();
        }
    }

    /// 경고 상태(노란색)를 더한다. 여러 개면 먼저 온 것을 보인다.
    pub fn add_warning(&self, message: &str) {
        self.warnings.borrow_mut().push(message.to_string());
        self.refresh();
    }

    /// 그 경고를 내린다 (한 번만 보일 안내를 본 뒤, D30).
    pub fn remove_warning(&self, message: &str) {
        self.warnings.borrow_mut().retain(|m| m != message);
        self.refresh();
    }

    /// 정보 상태(파란색, 명령이 있으면 2줄 + [명령 복사], 없으면 문구 1줄).
    pub fn show_info(&self, message: &str, command: Option<&str>) {
        *self.info.borrow_mut() = Some((message.to_string(), command.map(str::to_string)));
        self.refresh();
    }

    /// 지금 정보 상태의 명령 ([명령 복사]가 복사할 것). 정보 상태나 명령이 없으면 `None`.
    pub fn info_command(&self) -> Option<String> {
        self.info.borrow().as_ref().and_then(|(_, c)| c.clone())
    }

    /// 잠깐 알림을 보인다. 돌려주는 값을 [`Self::end_flash`]에 넘기면 (그사이 새 알림이 없을 때만) 거둔다.
    pub fn flash(&self, kind: FlashKind, message: &str, undo: bool) -> u32 {
        self.flash_with_action(kind, message, undo, None)
    }

    /// 동작 버튼이 있는 잠깐 알림 (FILE-4 [경로만 넣기]). 버튼 처리는 [`Self::flash_action`]에 붙인다.
    pub fn flash_with_action(
        &self,
        kind: FlashKind,
        message: &str,
        undo: bool,
        action: Option<&str>,
    ) -> u32 {
        crate::logging::log(&format!("안내 줄 알림: {message}"));
        *self.flash.borrow_mut() = Some(Flash {
            kind,
            message: message.to_string(),
            undo,
            action: action.map(str::to_string),
        });
        let g = self.flash_gen.get().wrapping_add(1);
        self.flash_gen.set(g);
        self.refresh();
        g
    }

    /// `generation`이 지금 알림이면 거둔다 (`None`이면 무엇이든).
    pub fn end_flash(&self, generation: Option<u32>) {
        if self.flash.borrow().is_none() {
            return;
        }
        if generation.is_some_and(|g| g != self.flash_gen.get()) {
            return;
        }
        *self.flash.borrow_mut() = None;
        self.refresh();
    }

    /// 저장 알림이 보이는지 알려 줄 곳 ([`Self::flash`]·[`Self::end_flash`] 뒤 등 상태를 다시 정할 때마다 부른다).
    pub fn set_done_watch(&self, f: DoneWatch) {
        *self.done_watch.borrow_mut() = Some(f);
    }

    /// 지금 `Ctrl+Z 되돌리기` 알림이 보이는가.
    pub fn flash_has_undo(&self) -> bool {
        self.flash.borrow().as_ref().is_some_and(|f| f.undo)
    }

    /// 지금 보이는 상태 이름 (로그·테스트용).
    pub fn state_name(&self) -> &'static str {
        pick_state(
            self.flash.borrow().is_some(),
            self.error.borrow().is_some(),
            self.panel.borrow().is_some(),
            self.find.borrow().is_some(),
            !self.warnings.borrow().is_empty(),
            self.info.borrow().is_some(),
        )
    }

    /// 정보 상태가 배치된 뒤(다음다음 프레임) 실제 모습을 로그로 남긴다 (로그·테스트용):
    /// "안내 줄 정보: 명령 복사 버튼 보임|숨김, 첫 줄 x,y,w,h" (창 기준). 버튼은 첫 줄 오른쪽 끝, 세로 가운데에 있다.
    fn log_info_layout(&self) {
        let line = self.info_line.clone();
        let copy = self.copy.clone();
        let ticks = Cell::new(0u8);
        self.root.add_tick_callback(move |_, _| {
            ticks.set(ticks.get() + 1);
            if ticks.get() < 2 {
                return gtk::glib::ControlFlow::Continue;
            }
            let shown = copy.is_mapped() && copy.width() > 0;
            let bounds = line
                .root()
                .and_then(|r| line.compute_bounds(&r))
                .map(|b| {
                    format!(
                        "{:.0},{:.0},{:.0},{:.0}",
                        b.x(),
                        b.y(),
                        b.width(),
                        b.height()
                    )
                })
                .unwrap_or_else(|| "없음".into());
            crate::logging::log(&format!(
                "안내 줄 정보: 명령 복사 버튼 {}, 첫 줄 {bounds}",
                if shown { "보임" } else { "숨김" }
            ));
            gtk::glib::ControlFlow::Break
        });
    }

    fn refresh(&self) {
        let state = self.state_name();
        for c in ["lmp-error", "lmp-warn", "lmp-info", "lmp-notice"] {
            self.root.remove_css_class(c);
        }
        self.flash_box.set_visible(state == "notice");
        if let Some(f) = self.done_watch.borrow().as_ref() {
            let done = state == "notice"
                && self
                    .flash
                    .borrow()
                    .as_ref()
                    .is_some_and(|f| f.kind == FlashKind::Done);
            f(done);
        }
        self.default_box.set_visible(state == "default");
        if state == "default" {
            self.fit_counts();
        }
        self.panel_box.set_visible(state == "panel");
        self.find_box.set_visible(state == "find");
        self.error_box.set_visible(state == "error");
        self.warn_box.set_visible(state == "warning");
        self.info_box.set_visible(state == "info");
        match state {
            "error" => self.root.add_css_class("lmp-error"),
            "warning" => {
                self.root.add_css_class("lmp-warn");
                if let Some(m) = self.warnings.borrow().first() {
                    self.warn_label.set_text(m);
                    self.warn_label.set_tooltip_text(Some(m));
                }
            }
            "info" => {
                self.root.add_css_class("lmp-info");
                if let Some((m, cmd)) = self.info.borrow().as_ref() {
                    self.info_label.set_text(m);
                    let cmd = cmd.as_deref();
                    self.info_cmd.set_text(cmd.unwrap_or(""));
                    self.info_cmd.set_tooltip_text(cmd);
                    self.info_cmd.set_visible(cmd.is_some());
                    self.copy.set_visible(cmd.is_some());
                    self.log_info_layout();
                }
            }
            "notice" => {
                if let Some(f) = self.flash.borrow().as_ref() {
                    let done = f.kind != FlashKind::Warn;
                    self.root.add_css_class("lmp-notice");
                    self.root
                        .add_css_class(if done { "lmp-info" } else { "lmp-warn" });
                    self.flash_ok.set_visible(done);
                    self.flash_warn.set_visible(!done);
                    self.flash_label.set_text(&f.message);
                    self.flash_label.set_tooltip_text(Some(&f.message));
                    // 패널이 열린 동안 Ctrl+Z는 검색 칸으로 가므로 되돌리기 칩을 보이지 않는다.
                    self.flash_undo
                        .set_visible(f.undo && self.panel.borrow().is_none());
                    match &f.action {
                        Some(a) => {
                            self.flash_action.set_label(a);
                            self.flash_action.set_visible(true);
                        }
                        None => self.flash_action.set_visible(false),
                    }
                }
            }
            _ => {}
        }
        crate::logging::log(&format!("안내 줄 상태: {state}"));
    }
}

/// 안내 줄 왼쪽 칸에 보일 값 (WIN-7, D59).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    /// 줄 수 ([`crate::markdown::line_count`]와 같은 규칙).
    pub lines: usize,
    /// 글자 수 ([`text_chars`] 규칙).
    pub chars: usize,
    /// 선택한 글자 수. 선택이 없으면 `None`.
    pub selected: Option<usize>,
}

/// 줄바꿈 글자(`\n`, `\r`) 수. 글자 수는 전체 글자에서 이것을 뺀다.
pub fn break_chars(text: &str) -> usize {
    text.bytes().filter(|&b| b == b'\n' || b == b'\r').count()
}

/// 글자 수 규칙: 유니코드 글자(char) 수에서 줄바꿈 글자(`\n`, `\r`)를 뺀다. 공백은 센다.
pub fn text_chars(text: &str) -> usize {
    text.chars().count() - break_chars(text)
}

/// 천 단위 쉼표 (`1234` → `1,234`).
pub fn group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 글자 수 칸의 최소 너비 (글자 수 단위, 말줄임할 때). 이 칸이 가장 작은 창을 예전보다 넓히지 않을 만큼.
const COUNT_MIN_CHARS: i32 = 11;

/// 안내 줄 왼쪽 문구들, 긴 것부터. 칸에 들어가는 가장 긴 것을 보인다 (좁은 창, D59).
/// 0: `마크다운 · 12줄 · 340자 (선택 25자)` → 1: `12줄 · 340자 (선택 25자)` →
/// 선택이 있으면 2: `340자 (선택 25자)` → 3: `선택 25자`, 없으면 2: `340자`.
pub fn count_variants(c: Counts) -> Vec<String> {
    let lines = format!("{}줄", group_thousands(c.lines));
    let chars = format!("{}자", group_thousands(c.chars));
    match c.selected {
        Some(k) => {
            let sel = format!("선택 {}자", group_thousands(k));
            vec![
                format!("마크다운 · {lines} · {chars} ({sel})"),
                format!("{lines} · {chars} ({sel})"),
                format!("{chars} ({sel})"),
                sel,
            ]
        }
        None => vec![
            format!("마크다운 · {lines} · {chars}"),
            format!("{lines} · {chars}"),
            chars,
        ],
    }
}

/// 보이는 상태 (D36, D55): 잠깐 알림 > 오류 > 기록 패널 > 찾기 > 경고 > 정보 > 기본.
pub fn pick_state(
    flash: bool,
    error: bool,
    panel: bool,
    find: bool,
    warning: bool,
    info: bool,
) -> &'static str {
    if flash {
        "notice"
    } else if error {
        "error"
    } else if panel {
        "panel"
    } else if find {
        "find"
    } else if warning {
        "warning"
    } else if info {
        "info"
    } else {
        "default"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_text() {
        let c = Counts {
            lines: 12,
            chars: 340,
            selected: None,
        };
        assert_eq!(
            count_variants(c),
            ["마크다운 · 12줄 · 340자", "12줄 · 340자", "340자"]
        );
        let c = Counts {
            lines: 1234,
            chars: 1_234_567,
            selected: Some(25),
        };
        assert_eq!(
            count_variants(c),
            [
                "마크다운 · 1,234줄 · 1,234,567자 (선택 25자)",
                "1,234줄 · 1,234,567자 (선택 25자)",
                "1,234,567자 (선택 25자)",
                "선택 25자"
            ]
        );
        assert_eq!(count_variants(Counts::default())[0], "마크다운 · 0줄 · 0자");
    }

    #[test]
    fn thousands() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1000), "1,000");
        assert_eq!(group_thousands(12345), "12,345");
        assert_eq!(group_thousands(123456), "123,456");
        assert_eq!(group_thousands(1234567), "1,234,567");
    }

    #[test]
    fn chars_rule() {
        // 한글 음절 하나 = 1자, 공백은 센다, 줄바꿈(\n, CRLF의 \r)은 세지 않는다.
        assert_eq!(text_chars(""), 0);
        assert_eq!(text_chars("한글 abc"), 6);
        assert_eq!(text_chars("가\n나\n"), 2);
        assert_eq!(text_chars("a\r\nb\r\n"), 2);
        assert_eq!(text_chars("a\rb"), 2);
        assert_eq!(text_chars("  \t"), 3);
        assert_eq!(break_chars("a\r\nb\nc\r"), 4);
    }

    #[test]
    fn priority() {
        // 잠깐 알림은 오류 위에 잠깐 보이고 (L4), 사라지면 오류로 돌아간다.
        assert_eq!(pick_state(true, true, true, true, true, true), "notice");
        assert_eq!(pick_state(false, true, true, true, true, true), "error");
        assert_eq!(pick_state(false, false, true, true, true, true), "panel");
        assert_eq!(pick_state(false, false, false, true, true, true), "find");
        assert_eq!(
            pick_state(false, false, false, false, true, true),
            "warning"
        );
        assert_eq!(pick_state(false, false, false, false, false, true), "info");
        assert_eq!(
            pick_state(false, false, false, false, false, false),
            "default"
        );
        // 오류를 내리면 그 아래 상태.
        assert_eq!(
            pick_state(false, false, false, false, true, false),
            "warning"
        );
        assert_eq!(pick_state(true, false, true, false, false, false), "notice");
        // 찾기 칸에 포커스가 있어도 "N곳을 바꿨어요" 알림과 저장 실패 오류는 보인다.
        assert_eq!(pick_state(true, false, false, true, false, false), "notice");
        assert_eq!(pick_state(false, true, false, true, false, false), "error");
    }
}
