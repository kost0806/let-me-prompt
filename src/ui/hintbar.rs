//! 하단 안내 줄 (WIN-7, EXIT-8, EXIT-10, §4.7 안내 줄 상태).

use gtk::prelude::*;

use super::icons::{self, Icon};

pub struct HintBar {
    pub root: gtk::Box,
    default_box: gtk::Box,
    count: gtk::Label,
    error_box: gtk::Box,
    error_label: gtk::Label,
    pub retry: gtk::Button,
}

fn kbd(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class("lmp-kbd");
    l.set_valign(gtk::Align::Center);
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
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        default_box.append(&spacer);
        default_box.append(&kbd("Ctrl+Enter"));
        default_box.append(&gtk::Label::new(Some("저장하고 닫기")));
        let sep = gtk::Label::new(Some("·"));
        sep.add_css_class("lmp-sep");
        default_box.append(&sep);
        default_box.append(&kbd("Shift+Esc"));
        default_box.append(&gtk::Label::new(Some("버리고 닫기")));
        root.append(&default_box);

        let error_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        error_box.set_hexpand(true);
        let icon = icons::widget(Icon::Error);
        icon.add_css_class("lmp-error-icon");
        error_box.append(&icon);
        let error_label = gtk::Label::new(None);
        error_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        error_label.set_xalign(0.0);
        error_label.set_hexpand(true);
        error_box.append(&error_label);
        let retry = gtk::Button::with_label("다시 시도");
        retry.add_css_class("lmp-retry");
        retry.set_valign(gtk::Align::Center);
        retry.set_focus_on_click(false);
        error_box.append(&retry);
        error_box.set_visible(false);
        root.append(&error_box);

        Self {
            root,
            default_box,
            count,
            error_box,
            error_label,
            retry,
        }
    }

    pub fn set_line_count(&self, n: usize) {
        self.count.set_text(&format!("마크다운 · {n}줄"));
    }

    /// 오류 상태(빨간색). `retry`가 거짓이면 [다시 시도] 버튼을 숨긴다 (읽기 실패).
    pub fn show_error(&self, message: &str, retry: bool) {
        self.root.add_css_class("lmp-error");
        self.error_label.set_text(message);
        self.error_label.set_tooltip_text(Some(message));
        self.retry.set_visible(retry);
        self.default_box.set_visible(false);
        self.error_box.set_visible(true);
    }
}
