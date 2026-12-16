//! 하단 안내 줄 (WIN-7, EXIT-8, EXIT-10, CFG-4, WIN-11, §4.7 안내 줄 상태).
//!
//! 상태는 여럿이 동시에 걸릴 수 있다. 보이는 것은 우선순위가 가장 높은 하나:
//! 오류(빨강) > 경고(노랑) > 정보(파랑) > 기본(회색).

use std::cell::RefCell;

use gtk::prelude::*;

use super::icons::{self, Icon};

pub struct HintBar {
    pub root: gtk::Box,
    default_box: gtk::Box,
    count: gtk::Label,
    /// 기본·경고 상태의 단축키 칩 (설정 단축키를 보여준다).
    chips: Vec<(gtk::Label, gtk::Label)>,
    error_box: gtk::Box,
    error_label: gtk::Label,
    pub retry: gtk::Button,
    warn_box: gtk::Box,
    warn_label: gtk::Label,
    info_box: gtk::Box,
    info_label: gtk::Label,
    info_cmd: gtk::Label,
    pub copy: gtk::Button,
    error: RefCell<Option<String>>,
    warnings: RefCell<Vec<String>>,
    info: RefCell<Option<(String, String)>>,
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
        let count = gtk::Label::new(Some("마크다운 · 0줄"));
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

        Self {
            root,
            default_box,
            count,
            chips: vec![(save_chip, discard_chip), (warn_save, warn_discard)],
            error_box,
            error_label,
            retry,
            warn_box,
            warn_label,
            info_box,
            info_label,
            info_cmd,
            copy,
            error: RefCell::new(None),
            warnings: RefCell::new(Vec::new()),
            info: RefCell::new(None),
        }
    }

    pub fn set_line_count(&self, n: usize) {
        self.count.set_text(&format!("마크다운 · {n}줄"));
    }

    /// 단축키 칩 글자 (설정에서 바꾼 단축키, EXIT-8).
    pub fn set_shortcuts(&self, save: &str, discard: &str) {
        for (s, d) in &self.chips {
            s.set_text(save);
            d.set_text(discard);
        }
    }

    /// 오류 상태(빨간색). `retry`가 거짓이면 [다시 시도] 버튼을 숨긴다 (읽기 실패).
    pub fn show_error(&self, message: &str, retry: bool) {
        self.error_label.set_text(message);
        self.error_label.set_tooltip_text(Some(message));
        self.retry.set_visible(retry);
        *self.error.borrow_mut() = Some(message.to_string());
        self.refresh();
    }

    /// 경고 상태(노란색)를 더한다. 여러 개면 먼저 온 것을 보인다.
    pub fn add_warning(&self, message: &str) {
        self.warnings.borrow_mut().push(message.to_string());
        self.refresh();
    }

    /// 정보 상태(파란색, 2줄).
    pub fn show_info(&self, message: &str, command: &str) {
        *self.info.borrow_mut() = Some((message.to_string(), command.to_string()));
        self.refresh();
    }

    /// 지금 보이는 상태 이름 (로그·테스트용).
    pub fn state_name(&self) -> &'static str {
        if self.error.borrow().is_some() {
            "error"
        } else if !self.warnings.borrow().is_empty() {
            "warning"
        } else if self.info.borrow().is_some() {
            "info"
        } else {
            "default"
        }
    }

    fn refresh(&self) {
        let state = self.state_name();
        for c in ["lmp-error", "lmp-warn", "lmp-info"] {
            self.root.remove_css_class(c);
        }
        self.default_box.set_visible(state == "default");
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
                    self.info_cmd.set_text(cmd);
                    self.info_cmd.set_tooltip_text(Some(cmd));
                }
            }
            _ => {}
        }
        crate::logging::log(&format!("안내 줄 상태: {state}"));
    }
}
