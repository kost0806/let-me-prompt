//! 기록 패널 (HIST-3~6, HIST-8, 시안 History.dc.html).
//!
//! 편집 영역 자리에 뜬다 (`ui/mod.rs`가 `GtkStack`으로 바꿔 끼움). 위에 검색 창, 왼쪽 목록(232px, 행 38px),
//! 오른쪽 미리 보기(라이브 프리뷰 렌더러를 읽기 전용으로) + [☆ 고정] [전체 바꾸기] [커서 위치에 넣기].
//! 제목·정렬·검색·문구는 순수 모듈 [`crate::history_index`]가 정한다.
//!
//! - 기록은 패널을 열 때 읽고(HIST-8), 닫으면 버린다. 시작할 때는 읽지 않는다.
//! - 키(↑↓·Enter·Ctrl+R)는 창의 캡처 단계 처리기(`ui/mod.rs`)가 받아 [`HistoryPanel::move_selection`] 등을 부른다.
//!   그래서 검색 창에 포커스가 있어도 목록이 움직인다 (HIST-5). 목록·미리 보기는 포커스를 받지 않는다.
//! - 넣기는 [`HistoryPanel::on_reuse`]로 받은 함수(편집 창)가 한다.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gio, glib};

use crate::history::HistoryStore;
use crate::history_index::{self, Item, Now, Query};
use crate::markdown::FileMode;
use crate::theme::Palette;

use super::behavior::EditState;
use super::icons::{self, Icon};
use super::preview::{Preview, ViewOpts};
use super::textview::LmpTextView;

/// 목록 너비 (§4.7).
const LIST_WIDTH: i32 = 232;
/// 미리 보기 본문 크기 비율 (§4.7: 12.5px / 본문 14px).
const VIEW_SCALE: f64 = 12.5 / 14.0;
/// 미리 보기 좌우 여백 (시안: padding 12px).
const VIEW_MARGIN: i32 = 12;

/// 패널을 열 때 처음 프레임에 넣는 목록 행 수. 패널은 열기 전에 크기가 정해지지 않아(GtkStack의 숨은 쪽)
/// GtkListView가 넣은 행을 모두 위젯으로 만든다 (200개에 약 40ms 실측). 그래서 처음엔 화면을 채울 만큼만
/// 넣고, 첫 프레임 뒤 나머지를 넣는다 (그때는 보이는 행만 위젯이 된다).
const FIRST_BATCH: usize = 12;
/// 그 뒤 유휴 시간에 한 번에 넣는 행 수.
const LOAD_CHUNK: usize = 24;

thread_local! {
    /// 만든 목록 행 위젯 수 (로그용).
    static ROW_WIDGETS: Cell<usize> = const { Cell::new(0) };
}

/// 다시 쓰기 방법 (HIST-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reuse {
    /// 지금 문서의 커서 위치에 넣기 (`Enter`, [커서 위치에 넣기]).
    AtCursor,
    /// 지금 문서 내용을 통째로 바꾸기 ([전체 바꾸기]).
    ReplaceAll,
}

/// 목록 한 줄: 항목 + 미리 계산한 시각 문구.
struct Row {
    item: Item,
    when_short: String,
    when_long: String,
}

type ReuseFn = Box<dyn Fn(Reuse, String)>;

pub struct HistoryPanel {
    pub root: gtk::Box,
    search_box: gtk::Box,
    pub search: gtk::Text,
    count: gtk::Label,
    notice: gtk::Box,
    /// [설정 열기] 링크 (기록이 꺼져 있을 때, 기존 설정 창 실행 경로로 연결).
    pub settings_links: Vec<gtk::Button>,
    body: gtk::Stack,
    empty_title: gtk::Label,
    empty_text: gtk::Label,
    empty_link: gtk::Button,
    list: gtk::ListView,
    model: gio::ListStore,
    selection: gtk::SingleSelection,
    pmeta: gtk::Label,
    pview: LmpTextView,
    pscroll: gtk::ScrolledWindow,
    preview: Rc<Preview>,
    pin_btn: gtk::Button,
    replace_btn: gtk::Button,
    insert_btn: gtk::Button,
    rows: Rc<RefCell<Vec<Row>>>,
    /// 행마다 하나씩 만들어 두는 목록 객체. 검색으로 다시 거를 때 같은 객체를 넘겨야 GtkListView가
    /// 행 위젯을 다시 만들지 않고 그대로 쓴다 (새 객체면 위젯을 모두 새로 만들어 수십 ms가 든다).
    objs: RefCell<Vec<glib::BoxedAnyObject>>,
    /// 지금 목록에 보이는 행 번호 (`rows` 안 번호).
    shown: RefCell<Vec<usize>>,
    store: RefCell<Option<HistoryStore>>,
    /// 기록 남기기 설정 (꺼져 있으면 안내).
    enabled: Cell<bool>,
    /// 편집 창에 넣을 수 있는가 (파일을 못 읽어 편집을 막았으면 아님).
    editable: Cell<bool>,
    /// 검색 창 조합 중 글자 (ibus 조합 중에도 그 글자까지 넣어 찾는다).
    preedit: RefCell<String>,
    /// 패널을 연 동안 선택을 프로그램이 바꾸는 중 (미리 보기 갱신을 한 번만).
    refreshing: Cell<bool>,
    /// 이번에 연 패널의 목록이 크기를 받았다 (첫 프레임 뒤). 그 전에는 [`FIRST_BATCH`]개만 넣는다.
    list_ready: Cell<bool>,
    /// 연 횟수 (닫은 뒤 늦게 도는 유휴 작업을 무시하려고).
    generation: Cell<u64>,
    on_reuse: RefCell<Option<ReuseFn>>,
    me: Weak<Self>,
}

fn label(text: &str, class: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.add_css_class(class);
    l.set_xalign(0.0);
    l
}

fn hist_button(text: &str) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.add_css_class("lmp-hist-btn");
    b.set_focus_on_click(false);
    b.set_can_focus(false);
    b.set_valign(gtk::Align::Center);
    b
}

fn link_button(text: &str) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.add_css_class("lmp-link");
    b.set_focus_on_click(false);
    b.set_can_focus(false);
    b.set_valign(gtk::Align::Center);
    b
}

/// 지금 시각과 지역 시간대.
fn now() -> Now {
    let offset_s = glib::DateTime::now_local()
        .map(|d| d.utc_offset().as_seconds())
        .unwrap_or(0);
    Now {
        ms: crate::timeutil::now_ms(),
        offset_s,
    }
}

/// 그 시각의 지역 시간대 차이 (서머타임 지역에서는 날짜마다 다르다).
fn offset_at(ms: i64) -> i64 {
    glib::DateTime::from_unix_local(ms.div_euclid(1000))
        .map(|d| d.utc_offset().as_seconds())
        .unwrap_or(0)
}

impl HistoryPanel {
    pub fn new(palette: &Palette) -> Rc<Self> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.add_css_class("lmp-hist");
        root.set_vexpand(true);

        // 검색 창 (30px): 돋보기 · 입력 · "N개". GtkText는 입력기(IME)를 쓰는 기본 입력 위젯이다.
        let search_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        search_box.add_css_class("lmp-hist-search");
        search_box.append(&icons::widget(Icon::Search));
        let search = gtk::Text::new();
        search.set_placeholder_text(Some("기록 검색 (제목과 내용)"));
        search.set_hexpand(true);
        search.set_valign(gtk::Align::Center);
        search.update_property(&[gtk::accessible::Property::Label("기록 검색")]);
        search_box.append(&search);
        let count = gtk::Label::new(None);
        count.add_css_class("lmp-hist-count");
        search_box.append(&count);
        root.append(&search_box);

        // 기록이 꺼져 있을 때 안내 (기록이 남아 있으면 목록 위에).
        let notice = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        notice.add_css_class("lmp-hist-notice");
        let nl = gtk::Label::new(Some(
            "기록이 꺼져 있습니다. 저장 실패·신호 종료 때만 남깁니다.",
        ));
        nl.set_ellipsize(gtk::pango::EllipsizeMode::End);
        nl.set_hexpand(true);
        nl.set_xalign(0.0);
        notice.append(&nl);
        let notice_link = link_button("설정 열기");
        notice.append(&notice_link);
        notice.set_visible(false);
        root.append(&notice);

        // 본문: 목록 + 미리 보기 / 빈 상태.
        let body = gtk::Stack::new();
        body.set_vexpand(true);
        body.set_transition_type(gtk::StackTransitionType::None);

        let content = gtk::Box::new(gtk::Orientation::Horizontal, 10);

        let model = gio::ListStore::new::<glib::BoxedAnyObject>();
        let selection = gtk::SingleSelection::new(Some(model.clone()));
        selection.set_autoselect(true);
        selection.set_can_unselect(false);
        let factory = gtk::SignalListItemFactory::new();
        let list = gtk::ListView::new(Some(selection.clone()), Some(factory.clone()));
        list.add_css_class("lmp-hist-list");
        list.set_can_focus(false);
        list.set_focus_on_click(false);
        list.update_property(&[gtk::accessible::Property::Label("기록 목록")]);
        let lscroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .width_request(LIST_WIDTH)
            .build();
        lscroll.add_css_class("lmp-hist-listscroll");
        lscroll.set_hexpand(false);
        lscroll.set_can_focus(false);
        content.append(&lscroll);

        // 미리 보기.
        let pane = gtk::Box::new(gtk::Orientation::Vertical, 6);
        pane.add_css_class("lmp-hist-preview");
        pane.set_hexpand(true);
        pane.update_property(&[gtk::accessible::Property::Label("미리 보기")]);
        let pmeta = label("", "lmp-hist-pmeta");
        pmeta.set_ellipsize(gtk::pango::EllipsizeMode::End);
        pane.append(&pmeta);
        let pbuffer = gtk::TextBuffer::new(None);
        let pview = LmpTextView::with_buffer(&pbuffer);
        {
            let v: &gtk::TextView = pview.upcast_ref();
            v.add_css_class("lmp-hist-view");
            v.set_editable(false);
            v.set_cursor_visible(false);
            v.set_can_focus(false);
            v.set_focus_on_click(false);
            v.set_wrap_mode(gtk::WrapMode::WordChar);
            v.set_left_margin(VIEW_MARGIN);
            v.set_right_margin(VIEW_MARGIN);
            v.set_top_margin(0);
            v.set_bottom_margin(4);
            super::set_line_spacing(v);
        }
        let pscroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&pview)
            .build();
        pscroll.set_can_focus(false);
        pane.append(&pscroll);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.add_css_class("lmp-hist-buttons");
        let pin_btn = gtk::Button::new();
        pin_btn.add_css_class("lmp-hist-btn");
        pin_btn.add_css_class("lmp-icon-btn");
        pin_btn.set_focus_on_click(false);
        pin_btn.set_can_focus(false);
        pin_btn.set_valign(gtk::Align::Center);
        pin_btn.set_child(Some(&icons::widget(Icon::Star)));
        buttons.append(&pin_btn);
        let sp = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        sp.set_hexpand(true);
        buttons.append(&sp);
        let replace_btn = hist_button("전체 바꾸기");
        replace_btn.set_tooltip_text(Some("지금 문서 내용을 이 기록으로 바꾸기"));
        buttons.append(&replace_btn);
        let insert_btn = hist_button("커서 위치에 넣기");
        insert_btn.add_css_class("lmp-primary");
        insert_btn.set_tooltip_text(Some("커서 위치에 넣기 (Enter)"));
        buttons.append(&insert_btn);
        pane.append(&buttons);
        content.append(&pane);
        body.add_named(&content, Some("content"));

        // 빈 상태 (기록 없음 / 검색 결과 없음 / 기록 꺼짐).
        let empty = gtk::Box::new(gtk::Orientation::Vertical, 6);
        empty.set_valign(gtk::Align::Center);
        empty.set_halign(gtk::Align::Center);
        let empty_title = gtk::Label::new(None);
        empty_title.add_css_class("lmp-hist-empty-title");
        let empty_text = gtk::Label::new(None);
        empty_text.add_css_class("lmp-hist-empty");
        empty_text.set_wrap(true);
        empty_text.set_justify(gtk::Justification::Center);
        empty_text.set_max_width_chars(48);
        let empty_link = link_button("설정 열기");
        empty_link.set_halign(gtk::Align::Center);
        empty.append(&empty_title);
        empty.append(&empty_text);
        empty.append(&empty_link);
        body.add_named(&empty, Some("empty"));
        root.append(&body);

        let state = EditState::new(false, "  ");
        let preview = Preview::attach_with(
            &pview,
            &state,
            FileMode::Markdown,
            palette,
            ViewOpts {
                margin: VIEW_MARGIN,
                read_only: true,
                font_scale: VIEW_SCALE,
                compact: true,
                doc_dir: None,
                width_hint: 0,
                fold_code: 0,
            },
        );

        let this = Rc::new_cyclic(|me| Self {
            root,
            search_box,
            search,
            count,
            notice,
            settings_links: vec![notice_link, empty_link.clone()],
            body,
            empty_title,
            empty_text,
            empty_link,
            list,
            model,
            selection,
            pmeta,
            pview,
            pscroll,
            preview,
            pin_btn,
            replace_btn,
            insert_btn,
            rows: Rc::new(RefCell::new(Vec::new())),
            objs: RefCell::new(Vec::new()),
            shown: RefCell::new(Vec::new()),
            store: RefCell::new(None),
            enabled: Cell::new(true),
            editable: Cell::new(true),
            preedit: RefCell::new(String::new()),
            refreshing: Cell::new(false),
            list_ready: Cell::new(false),
            generation: Cell::new(0),
            on_reuse: RefCell::new(None),
            me: me.clone(),
        });
        this.setup_factory(&factory);
        this.connect();
        this
    }

    fn setup_factory(&self, factory: &gtk::SignalListItemFactory) {
        factory.connect_setup(|_, obj| {
            let Some(li) = obj.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let top = gtk::Box::new(gtk::Orientation::Horizontal, 5);
            let star = icons::widget(Icon::StarFilled);
            star.add_css_class("lmp-pin");
            top.append(&star);
            let title = label("", "lmp-hist-title");
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            title.set_hexpand(true);
            top.append(&title);
            row.append(&top);
            let meta = label("", "lmp-hist-meta");
            meta.set_ellipsize(gtk::pango::EllipsizeMode::End);
            row.append(&meta);
            li.set_child(Some(&row));
            li.set_focusable(false);
            ROW_WIDGETS.with(|c| c.set(c.get() + 1));
        });
        let rows = self.rows.clone();
        factory.connect_bind(move |_, obj| {
            let Some(li) = obj.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let Some(ix) = li
                .item()
                .and_downcast::<glib::BoxedAnyObject>()
                .map(|o| *o.borrow::<usize>())
            else {
                return;
            };
            let rows = rows.borrow();
            let Some(r) = rows.get(ix) else { return };
            let Some(row) = li.child() else { return };
            let Some(top) = row.first_child() else { return };
            let (Some(star), Some(title), Some(meta)) =
                (top.first_child(), top.last_child(), row.last_child())
            else {
                return;
            };
            star.set_visible(r.item.meta.pinned);
            if let Some(t) = title.downcast_ref::<gtk::Label>() {
                t.set_text(&r.item.title);
            }
            if let Some(m) = meta.downcast_ref::<gtk::Label>() {
                m.set_text(&history_index::list_meta(&r.item.meta, &r.when_short));
            }
            row.set_tooltip_text(Some(&r.item.title));
        });
    }

    fn connect(self: &Rc<Self>) {
        let w = self.me.clone();
        self.search.connect_changed(move |_| {
            if let Some(p) = w.upgrade() {
                p.refilter();
            }
        });
        // 확정한 글자가 조합 글자와 같으면 이미 들어간 것이다: 조합 글자를 지우라고 알리지 않는 입력기에서도 검색어에 두 번
        // 들어가지 않게 (D68, `behavior::watch_commits`).
        let w = self.me.clone();
        self.search
            .buffer()
            .connect_local("inserted-text", false, move |a| {
                let p = w.upgrade()?;
                let text = a.get(2)?.get::<&str>().ok()?;
                if *p.preedit.borrow() == text {
                    p.preedit.borrow_mut().clear();
                }
                None
            });
        let w = self.me.clone();
        self.search.connect_preedit_changed(move |_, s| {
            if let Some(p) = w.upgrade() {
                *p.preedit.borrow_mut() = s.to_string();
                p.refilter();
            }
        });
        // 검색 창 포커스 테두리 (시안: 강조색 1.5px + 3px 번짐).
        let focus = gtk::EventControllerFocus::new();
        let sb = self.search_box.clone();
        focus.connect_enter(move |_| sb.add_css_class("lmp-focus"));
        let sb = self.search_box.clone();
        focus.connect_leave(move |_| sb.remove_css_class("lmp-focus"));
        self.search.add_controller(focus);

        let w = self.me.clone();
        self.selection.connect_selected_notify(move |_| {
            if let Some(p) = w.upgrade()
                && !p.refreshing.get()
            {
                p.show_selected();
            }
        });
        // 행을 두 번 누르면 커서 위치에 넣기 (Enter와 같음).
        let w = self.me.clone();
        self.list.connect_activate(move |_, _| {
            if let Some(p) = w.upgrade() {
                p.reuse(Reuse::AtCursor);
            }
        });
        let w = self.me.clone();
        self.pin_btn.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.toggle_pin();
            }
        });
        let w = self.me.clone();
        self.replace_btn.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.reuse(Reuse::ReplaceAll);
            }
        });
        let w = self.me.clone();
        self.insert_btn.connect_clicked(move |_| {
            if let Some(p) = w.upgrade() {
                p.reuse(Reuse::AtCursor);
            }
        });
    }

    /// 넣기를 처리할 함수 (편집 창).
    pub fn on_reuse(&self, f: impl Fn(Reuse, String) + 'static) {
        *self.on_reuse.borrow_mut() = Some(Box::new(f));
    }

    pub fn set_palette(&self, p: &Palette) {
        self.preview.set_palette(p);
    }

    /// 설정이 바뀌었다 (SET-7): 글꼴·글자 크기·문법 강조를 미리 보기에 반영한다.
    pub fn reconfigure(&self, syntax: bool) {
        let v: &gtk::TextView = self.pview.upcast_ref();
        super::set_line_spacing(v);
        self.preview.reconfigure(syntax, 0);
    }

    /// 패널을 연다: 기록을 읽어 목록을 채운다 (HIST-8: 여기서 처음 읽는다).
    pub fn open(&self, store: Option<HistoryStore>, enabled: bool, editable: bool) {
        let t0 = Instant::now();
        let raw = store
            .as_ref()
            .map(|s| s.read_all().unwrap_or_default())
            .unwrap_or_default();
        let t_read = t0.elapsed();
        let now = now();
        let mut items: Vec<Item> = raw.into_iter().map(|(m, b)| Item::new(m, &b)).collect();
        history_index::sort(&mut items);
        // 시간대 차이는 시(hour)마다 한 번만 묻는다 (서머타임은 정시에 바뀐다).
        let mut offsets: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
        let rows: Vec<Row> = items
            .into_iter()
            .map(|item| {
                let ms = item.meta.closed_at_ms;
                let off = *offsets
                    .entry(ms.div_euclid(3_600_000))
                    .or_insert_with(|| offset_at(ms));
                Row {
                    when_short: history_index::when_short(item.meta.closed_at_ms, off, now),
                    when_long: history_index::when_long(item.meta.closed_at_ms, off, now),
                    item,
                }
            })
            .collect();
        let t_index = t0.elapsed();
        let n = rows.len();
        *self.objs.borrow_mut() = (0..n).map(glib::BoxedAnyObject::new).collect();
        *self.rows.borrow_mut() = rows;
        *self.store.borrow_mut() = store;
        self.enabled.set(enabled);
        self.editable.set(editable);
        self.preedit.borrow_mut().clear();
        self.refreshing.set(true);
        self.search.set_text("");
        self.refreshing.set(false);
        let widgets0 = ROW_WIDGETS.with(|c| c.get());
        self.list_ready.set(false);
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        self.refilter();
        if n > FIRST_BATCH {
            // 첫 프레임 뒤(그리기보다 낮은 우선순위) 나머지를 조금씩 넣는다. GtkListView는 보이는 행 말고도
            // 앞뒤로 200개 가까이 위젯을 만들어 두므로 한 번에 넣으면 그동안(약 30ms) 입력이 밀린다.
            let w = self.me.clone();
            let t = Instant::now();
            let before = ROW_WIDGETS.with(|c| c.get());
            glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
                let Some(p) = w.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                if p.generation.get() != generation || p.list_ready.get() {
                    return glib::ControlFlow::Break;
                }
                let have = p.model.n_items() as usize;
                let objs: Vec<glib::BoxedAnyObject> = {
                    let shown = p.shown.borrow();
                    let all = p.objs.borrow();
                    let end = shown.len().min(have + LOAD_CHUNK);
                    shown
                        .get(have..end)
                        .unwrap_or(&[])
                        .iter()
                        .filter_map(|&i| all.get(i).cloned())
                        .collect()
                };
                if objs.is_empty() {
                    p.list_ready.set(true);
                    crate::logging::log(&format!(
                        "기록 목록 나머지 넣기 끝 {:.1}ms 뒤 (행 위젯 {}개 더)",
                        t.elapsed().as_secs_f64() * 1000.0,
                        ROW_WIDGETS.with(|c| c.get()) - before
                    ));
                    return glib::ControlFlow::Break;
                }
                p.refreshing.set(true);
                p.model.splice(have as u32, 0, &objs);
                p.refreshing.set(false);
                glib::ControlFlow::Continue
            });
        } else {
            self.list_ready.set(true);
        }
        crate::logging::log(&format!(
            "기록 행 위젯 {}개 만듦",
            ROW_WIDGETS.with(|c| c.get()) - widgets0
        ));
        crate::logging::log(&format!(
            "기록 패널 열기: {n}개, 읽기 {:.1}ms, 색인 {:.1}ms, 목록 {:.1}ms",
            t_read.as_secs_f64() * 1000.0,
            (t_index - t_read).as_secs_f64() * 1000.0,
            (t0.elapsed() - t_index).as_secs_f64() * 1000.0
        ));
    }

    /// 패널을 닫는다: 읽은 기록을 버린다.
    pub fn close(&self) {
        self.generation.set(self.generation.get() + 1);
        self.refreshing.set(true);
        self.model.remove_all();
        self.rows.borrow_mut().clear();
        self.objs.borrow_mut().clear();
        self.shown.borrow_mut().clear();
        self.search.set_text("");
        self.refreshing.set(false);
        let b = self.pview.buffer();
        b.set_text("");
    }

    fn query_text(&self) -> String {
        let mut q = self.search.text().to_string();
        q.push_str(&self.preedit.borrow());
        q
    }

    /// 검색어로 목록을 다시 거른다. 고른 항목이 남아 있으면 그대로 고른다.
    fn refilter(&self) {
        if self.refreshing.get() {
            return;
        }
        let t0 = Instant::now();
        let qtext = self.query_text();
        let query = Query::new(&qtext);
        let keep = self.selected_row();
        let shown: Vec<usize> = {
            let rows = self.rows.borrow();
            rows.iter()
                .enumerate()
                .filter(|(_, r)| r.item.matches(&query))
                .map(|(i, _)| i)
                .collect()
        };
        let objs: Vec<glib::BoxedAnyObject> = {
            let all = self.objs.borrow();
            let take = if self.list_ready.get() {
                shown.len()
            } else {
                shown.len().min(FIRST_BATCH)
            };
            shown[..take]
                .iter()
                .filter_map(|&i| all.get(i).cloned())
                .collect()
        };
        let pos = keep
            .and_then(|k| shown.iter().position(|&i| i == k))
            .unwrap_or(0) as u32;
        let t_filter = t0.elapsed();
        self.refreshing.set(true);
        // 결과가 없으면 목록 모델은 그대로 두고 빈 상태 화면만 보인다: 모델을 비우면 GtkListView가 행 위젯을
        // 모두 버렸다가 다음 결과에서 새로 만들어 한 번에 수십 ms가 든다 (1,000개 실측). 이때 `shown`은 비어
        // 있으므로 고른 항목은 없다.
        if !objs.is_empty() {
            self.model.splice(0, self.model.n_items(), &objs);
        }
        let shown_len = shown.len();
        *self.shown.borrow_mut() = shown;
        let t_splice = t0.elapsed();
        if !objs.is_empty() {
            self.selection.set_selected(pos);
        }
        self.refreshing.set(false);
        let total = self.rows.borrow().len();
        let n = shown_len;
        self.count.set_text(&format!("{n}개"));
        self.notice.set_visible(!self.enabled.get() && total > 0);
        if n > 0 {
            self.body.set_visible_child_name("content");
            self.list.scroll_to(pos, gtk::ListScrollFlags::NONE, None);
        } else {
            let (title, text, link) = if total > 0 {
                (
                    "맞는 기록이 없습니다".to_string(),
                    format!("‘{}’ — 다른 낱말로 찾아 보세요.", qtext.trim()),
                    false,
                )
            } else if !self.enabled.get() {
                (
                    "기록이 꺼져 있습니다".to_string(),
                    "설정에서 켜면 창을 닫을 때마다 쓴 내용이 여기에 남습니다.".to_string(),
                    true,
                )
            } else {
                (
                    "아직 기록이 없습니다".to_string(),
                    "편집 창을 닫을 때마다 쓴 내용이 여기에 남습니다.".to_string(),
                    false,
                )
            };
            self.empty_title.set_text(&title);
            self.empty_text.set_text(&text);
            self.empty_link.set_visible(link);
            self.body.set_visible_child_name("empty");
        }
        let t_list = t0.elapsed();
        self.show_selected();
        if crate::logging::enabled() {
            crate::logging::log(&format!(
                "기록 검색 {:?}: {n}/{total}개 {:.2}ms (거르기 {:.2}, 목록 바꾸기 {:.2}, 스크롤 {:.2}, 미리 보기 {:.2})",
                qtext,
                t0.elapsed().as_secs_f64() * 1000.0,
                t_filter.as_secs_f64() * 1000.0,
                (t_splice - t_filter).as_secs_f64() * 1000.0,
                (t_list - t_splice).as_secs_f64() * 1000.0,
                (t0.elapsed() - t_list).as_secs_f64() * 1000.0,
            ));
        }
    }

    /// 고른 행의 `rows` 번호.
    fn selected_row(&self) -> Option<usize> {
        let pos = self.selection.selected();
        if pos == gtk::INVALID_LIST_POSITION {
            return None;
        }
        self.shown.borrow().get(pos as usize).copied()
    }

    /// 고른 항목의 미리 보기·메타 줄·버튼을 맞춘다.
    fn show_selected(&self) {
        let sel = self.selected_row();
        let rows = self.rows.borrow();
        let r = sel.and_then(|i| rows.get(i));
        let buffer = self.pview.buffer();
        match r {
            Some(r) => {
                self.pmeta
                    .set_text(&history_index::preview_meta(&r.item.meta, &r.when_long));
                buffer.set_text(&r.item.text);
                buffer.place_cursor(&buffer.start_iter());
                self.pscroll.vadjustment().set_value(0.0);
                let pinned = r.item.meta.pinned;
                self.pin_btn.set_child(Some(&icons::widget(if pinned {
                    Icon::StarFilledBig
                } else {
                    Icon::Star
                })));
                if pinned {
                    self.pin_btn.add_css_class("lmp-pinned");
                } else {
                    self.pin_btn.remove_css_class("lmp-pinned");
                }
                let tip = if pinned {
                    "고정 풀기"
                } else {
                    "고정하기 (오래돼도 지우지 않음)"
                };
                self.pin_btn.set_tooltip_text(Some(tip));
                self.pin_btn
                    .update_property(&[gtk::accessible::Property::Label(tip)]);
                crate::logging::log(&format!("기록 고름: {} {:?}", r.item.meta.id, r.item.title));
            }
            None => {
                self.pmeta.set_text("");
                buffer.set_text("");
            }
        }
        let has = r.is_some();
        self.pin_btn.set_sensitive(has);
        self.replace_btn.set_sensitive(has && self.editable.get());
        self.insert_btn.set_sensitive(has && self.editable.get());
    }

    /// 검색 창에 조합 중인 글자가 있는가. 그동안 `Enter`는 입력기가 받아 확정한다.
    pub fn composing(&self) -> bool {
        !self.preedit.borrow().is_empty()
    }

    /// 조합 중이고 입력기가 ↑·↓를 쓸 수 있는가 (일본어·중국어 후보 고르기, D68). 한글 음절을 조합하는 동안에는 쓰지 않으므로
    /// 바로 목록을 옮긴다.
    pub fn picking_candidate(&self) -> bool {
        self.preedit
            .borrow()
            .chars()
            .any(|c| !crate::locale::is_hangul(c))
    }

    /// ↑/↓ (HIST-5). 끝에서는 멈춘다.
    pub fn move_selection(&self, delta: i32) {
        let n = (self.shown.borrow().len() as u32).min(self.model.n_items());
        if n == 0 {
            return;
        }
        let cur = self.selection.selected();
        let cur = if cur == gtk::INVALID_LIST_POSITION {
            0
        } else {
            cur as i64
        };
        let next = (cur + delta as i64).clamp(0, n as i64 - 1) as u32;
        if next != cur as u32 {
            self.selection.set_selected(next);
        }
        self.list.scroll_to(next, gtk::ListScrollFlags::NONE, None);
    }

    /// 넣기 (HIST-4). 편집 창이 패널을 닫고 버퍼를 바꾼다.
    pub fn reuse(&self, how: Reuse) {
        if !self.editable.get() {
            crate::logging::log("기록 넣기: 편집할 수 없는 문서");
            return;
        }
        let text = {
            let rows = self.rows.borrow();
            match self.selected_row().and_then(|i| rows.get(i)) {
                Some(r) => r.item.insert_text(),
                None => return,
            }
        };
        if let Some(f) = self.on_reuse.borrow().as_ref() {
            f(how, text);
        }
    }

    /// ★ 고정/해제 (HIST-6): 저장소에 바로 쓰고 목록 순서를 다시 맞춘다 (고정이 위).
    pub fn toggle_pin(&self) {
        let Some(ix) = self.selected_row() else {
            return;
        };
        let (id, pinned) = {
            let rows = self.rows.borrow();
            let m = &rows[ix].item.meta;
            (m.id.clone(), !m.pinned)
        };
        let r = self
            .store
            .borrow()
            .as_ref()
            .map(|s| s.set_pinned(&id, pinned));
        crate::logging::log(&format!("기록 고정 {id} → {pinned}: {r:?}"));
        if !matches!(r, Some(Ok(()))) {
            return;
        }
        // 다시 정렬하고 같은 항목을 고른다.
        let mut rows = std::mem::take(&mut *self.rows.borrow_mut());
        rows[ix].item.meta.pinned = pinned;
        rows.sort_by(|a, b| {
            b.item
                .meta
                .pinned
                .cmp(&a.item.meta.pinned)
                .then_with(|| b.item.meta.id.cmp(&a.item.meta.id))
        });
        let new_ix = rows.iter().position(|r| r.item.meta.id == id);
        // 번호가 바뀌었으니 목록 객체도 새로 (같은 객체가 다른 행을 가리키면 옛 위젯이 남는다).
        *self.objs.borrow_mut() = (0..rows.len()).map(glib::BoxedAnyObject::new).collect();
        *self.rows.borrow_mut() = rows;
        // refilter가 "고른 항목 유지"를 하도록 고른 번호를 새 번호로 맞춘 뒤 거른다.
        if let Some(ni) = new_ix {
            let mut shown = self.shown.borrow_mut();
            if let Some(pos) = self
                .selection
                .selected()
                .try_into()
                .ok()
                .filter(|p: &usize| *p < shown.len())
            {
                shown[pos] = ni;
            }
        }
        self.refilter();
    }
}
