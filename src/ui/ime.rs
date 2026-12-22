//! 입력기(IME)와 위젯을 잇는 GTK 계층: 조합 문자열(preedit)과 확정(commit)을 지켜보고, 필요할 때 확정을 요청한다.
//!
//! 입력기마다 다른 규칙은 [`crate::ime`]의 [`InputMethod`]에 있다. 여기서는 GTK가 고른 입력기 모듈로 규칙을 정하고
//! ([`current`]), 편집 영역(GtkTextView)과 한 줄 칸(찾기 칸·기록 검색 창, GtkText)에 같은 절차를 쓴다.
//!
//! - [`Composition`]: 위젯 하나의 조합 상태. `preedit-changed`로 조합 문자열을, 위젯에 들어온 글자로 확정 횟수를 센다.
//!   다른 모듈은 조합이 바뀌는 것을 [`Composition::connect_changed`]로 듣는다.
//!   확정한 글자가 두 번 들어가지 않게 막고, 입력기가 지우지 않은 조합 글자를 지운다 (D68).
//! - [`Settle`]: 확정 요청 하나. 입력기를 reset하고, 확정이 들어오기를 기다리고, 끝내 안 들어오면 조합 문자열을 직접 넣는다.
//!   [`settle_then`]이 이것을 타이머로 돌린다. 닫기 흐름은 이미지 저장 기다리기와 함께 직접 돌린다 (`Editor::request_close`).
//!
//! 이 모듈 밖 제품 코드는 `preedit-changed`, `reset_im_context`, `IMContext`를 쓰지 않는다 (시험 `ime_calls_stay_in_ime`).
//! 그래서 입력기를 잇는 방식을 바꿀 때(예: GTK 입력기 모듈 대신 입력기 프로그램과 직접 이야기하기) 바꿀 곳이 여기로 모인다.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::ime::{self as rules, InputMethod};

thread_local! {
    static CURRENT: Cell<Option<&'static dyn InputMethod>> = const { Cell::new(None) };
}

/// 지금 입력기의 규칙. 처음 조합이 시작될 때 그 위젯에서 GTK가 고른 모듈을 읽어 정한다 (그 전에는 [`rules::OTHER`]).
/// GTK는 디스플레이마다 모듈을 한 번 고르므로 프로세스에서 한 번만 읽는다.
pub fn current() -> &'static dyn InputMethod {
    CURRENT.with(Cell::get).unwrap_or(&rules::OTHER)
}

/// 확정한 조합 글자를 이만큼 기억한다 ([`Composition::inserting`]). 이만큼 지나도 화면에 남아 있으면 지운다.
/// 지우는 입력기는 확정과 같은 때 지우고, 두 번 확정하는 입력기도 같은 때 두 번 확정한다.
const PREEDIT_CLEAR_WAIT: Duration = Duration::from_millis(60);

/// 이 위젯의 입력기 문맥. GtkTextView·GtkText는 자기 키 컨트롤러에 붙여 두므로 거기서 읽는다. `observe_controllers`의
/// 목록을 쥐고 있는 동안은 GTK가 컨트롤러 변화를 따로 세므로 한 번 읽고 바로 놓는다.
fn context(widget: &gtk::Widget) -> Option<gtk::IMMulticontext> {
    let list = widget.observe_controllers();
    (0..list.n_items()).find_map(|i| {
        list.item(i)
            .and_downcast::<gtk::EventControllerKey>()?
            .im_context()
            .and_downcast::<gtk::IMMulticontext>()
    })
}

fn detect(widget: &gtk::Widget) {
    if CURRENT.with(Cell::get).is_some() {
        return;
    }
    // GTK가 이 위젯에 고른 입력기 모듈 이름.
    let id = context(widget).map(|c| c.context_id());
    let im = id.as_deref().map_or(&rules::OTHER as _, rules::for_module);
    crate::logging::log(&format!(
        "입력기: {} (GTK 모듈 {})",
        im.name(),
        id.as_deref().unwrap_or("모름")
    ));
    CURRENT.with(|c| c.set(Some(im)));
}

/// 조합을 받는 위젯.
enum Widget {
    /// 편집 영역. 확정은 커서 자리에 들어오고, 직접 넣기도 커서 자리에 한다.
    View(glib::WeakRef<gtk::TextView>),
    /// 한 줄 칸 (찾기 칸, 기록 검색 창).
    Field(glib::WeakRef<gtk::Text>),
}

type Listener = Box<dyn Fn(bool, &str)>;

/// 위젯 하나의 조합 상태.
pub struct Composition {
    /// 로그 앞머리 (편집 영역 `""`, 찾기 칸 `"찾기: "`, 기록 검색 창 `"기록 검색: "`).
    label: &'static str,
    widget: RefCell<Option<Widget>>,
    /// 지금 조합 중인 글자 (`preedit-changed`로 추적).
    preedit: RefCell<String>,
    /// 입력기가 확정해(commit) 위젯에 넣은 횟수. 편집 영역은 프로그램이 넣은 것을 세지 않는다 ([`Self::attach_view`]).
    /// 조합 중 닫을 때 입력기가 확정했는지(EXIT-9)를 글 전체 비교가 아니라 이것으로 본다
    /// (그사이 이미지 링크가 들어와도 헷갈리지 않게).
    commits: Cell<u64>,
    /// 방금 확정되어 위젯에 들어간 조합 글자 ([`Self::inserting`]). 새 조합이 시작되거나 [`PREEDIT_CLEAR_WAIT`]가 지나면 비운다.
    /// 앞의 수는 그 확정의 [`Self::commits`] (그사이 새로 확정했는지 본다).
    committed: RefCell<Option<(u64, String)>>,
    listeners: RefCell<Vec<Listener>>,
}

impl Composition {
    pub fn new(label: &'static str) -> Rc<Self> {
        Rc::new(Self {
            label,
            widget: RefCell::new(None),
            preedit: RefCell::new(String::new()),
            commits: Cell::new(0),
            committed: RefCell::new(None),
            listeners: RefCell::new(Vec::new()),
        })
    }

    /// 편집 영역에 붙인다. GtkTextView는 입력기 확정을 받으면 커서 자리에 넣으므로 버퍼의 넣기를 확정으로 센다.
    /// `user_insert()`가 거짓일 때 넣은 것(프로그램이 넣은 것: 기록 넣기·처음 내용·보조 동작·이미지 링크)은 빼고 센다.
    /// 두 번 온 확정을 막을 수 있게 다른 `insert-text` 처리기(프리뷰, 글자 수)보다 먼저 붙인다.
    pub fn attach_view(
        self: &Rc<Self>,
        view: &gtk::TextView,
        user_insert: impl Fn() -> bool + 'static,
    ) {
        *self.widget.borrow_mut() = Some(Widget::View(view.downgrade()));
        let me = Rc::downgrade(self);
        view.connect_preedit_changed(move |v, s| {
            if let Some(c) = me.upgrade() {
                c.preedit_changed(v.upcast_ref(), s);
            }
        });
        let me = Rc::downgrade(self);
        view.buffer()
            .connect_local("insert-text", false, move |args| {
                let c = me.upgrade().filter(|_| user_insert())?;
                let text = args.get(2)?.get::<&str>().ok()?;
                if !c.inserting(text) {
                    let buffer = args.first()?.get::<gtk::TextBuffer>().ok()?;
                    buffer.stop_signal_emission_by_name("insert-text");
                }
                None
            });
    }

    /// 한 줄 칸에 붙인다. 칸에 들어온 글자를 확정으로 센다 (칸은 프로그램이 조합 중에 넣지 않는다).
    pub fn attach_field(self: &Rc<Self>, text: &gtk::Text) {
        *self.widget.borrow_mut() = Some(Widget::Field(text.downgrade()));
        let me = Rc::downgrade(self);
        text.connect_preedit_changed(move |t, s| {
            if let Some(c) = me.upgrade() {
                c.preedit_changed(t.upcast_ref(), s);
            }
        });
        let me = Rc::downgrade(self);
        text.connect_insert_text(move |t, s, _| {
            if let Some(c) = me.upgrade()
                && !c.inserting(s)
            {
                t.stop_signal_emission_by_name("insert-text");
            }
        });
    }

    /// 입력기가 확정한 `text`가 위젯에 들어가려 한다. 넣지 않아야 하면 거짓 (D68).
    ///
    /// 확정한 뒤 조합 글자를 지우라고 알리지 않는 입력기가 있다 (ibus의 중국어 libpinyin, 베트남어 Unikey). 그 조합 글자는
    /// 화면에 남고, ibus의 GTK 모듈은 다음 reset 때(커서 옮기기, `Tab`, 닫기) 그것을 한 번 더 확정해 글자가 두 번 들어간다.
    /// 그래서:
    /// - 확정한 글자가 지금 조합 글자로 시작하면(`nâm`, 빈칸까지 `nâm `) 조합 글자는 이미 들어간 것이다: 닫을 때 다시 넣지 않는다.
    /// - 새 조합 없이 바로 이어서 그 조합 글자만 또 확정하면 넣지 않는다.
    /// - 화면에 남은 조합 글자는 잠시 뒤 지운다.
    ///
    /// 같은 글자를 이어 치는 것(`ㅋㅋㅋ`)은 그대로 들어간다: 확정할 때마다 새 조합이 `preedit-changed`로 온다.
    fn inserting(self: &Rc<Self>, text: &str) -> bool {
        if matches!(&*self.committed.borrow(), Some((_, c)) if c == text) {
            crate::logging::log(&format!(
                "{}입력기가 방금 확정한 조합 글자를 또 확정함: 넣지 않음",
                self.label
            ));
            return false;
        }
        let at = self.commits.get().wrapping_add(1);
        self.commits.set(at);
        let preedit = self.preedit.borrow().clone();
        if !preedit.is_empty() && text.starts_with(&preedit) {
            *self.committed.borrow_mut() = Some((at, preedit));
            let me = Rc::downgrade(self);
            glib::timeout_add_local_once(PREEDIT_CLEAR_WAIT, move || {
                // 그사이 다른 조합을 확정했으면 그 확정이 다시 센다.
                if let Some(c) = me.upgrade()
                    && matches!(&*c.committed.borrow(), Some((n, _)) if *n == at)
                {
                    c.clear_committed();
                }
            });
        }
        true
    }

    /// 확정한 조합 글자가 아직 화면에 남아 있으면 지우고, 그 글자를 잊는다 (없으면 아무 일도 없음).
    fn clear_committed(&self) {
        if self.committed.borrow().is_none() {
            return;
        }
        if self.composing() {
            crate::logging::log(&format!(
                "{}입력기가 지우지 않은 조합 글자를 지움",
                self.label
            ));
            self.reset();
            if self.composing() && self.committed.borrow().is_some() {
                // reset해도 알리지 않는 입력기: 듣는 쪽(프리뷰·경로 목록)에는 끝났다고 알린다.
                self.set_preedit("");
            }
        }
        *self.committed.borrow_mut() = None;
    }

    /// 입력기에 조합을 끝내라고 한다. 확정하는 입력기는 이 안에서, 또는 나중에 확정한다.
    fn reset(&self) {
        match self.widget.borrow().as_ref() {
            Some(Widget::View(v)) => {
                if let Some(v) = v.upgrade() {
                    v.reset_im_context();
                }
            }
            // GtkText는 공개 reset이 없다. 커서 자리를 다시 고르면 reset하지만, 앞 글자를 확정하며 새 조합을 시작한
            // 키(한글 "한" 다음 "글"의 ㄱ) 뒤에는 할 것이 없다고 보고 건너뛰므로 입력기 문맥에 바로 한다.
            Some(Widget::Field(t)) => {
                if let Some(c) = t.upgrade().and_then(|t| context(t.upcast_ref())) {
                    c.reset();
                }
            }
            None => {}
        }
    }

    fn preedit_changed(&self, widget: &gtk::Widget, s: &str) {
        detect(widget);
        if !s.is_empty() {
            *self.committed.borrow_mut() = None; // 새 조합
        }
        self.set_preedit(s);
    }

    fn set_preedit(&self, s: &str) {
        let was = self.composing();
        *self.preedit.borrow_mut() = s.to_owned();
        for f in self.listeners.borrow().iter() {
            f(was, s);
        }
    }

    /// 조합이 바뀔 때마다 `f(바뀌기 전에 조합 중이었나, 지금 조합 문자열)`을 부른다 (빈 글이면 조합이 끝남).
    /// 부를 때는 [`Self::composing`]·[`Self::pending`]이 이미 새 값이다. 붙인 차례대로 부른다.
    pub fn connect_changed(&self, f: impl Fn(bool, &str) + 'static) {
        self.listeners.borrow_mut().push(Box::new(f));
    }

    /// 조합 글자가 화면에 있다 (확정했지만 입력기가 아직 지우지 않은 것도: 줄을 다시 칠하지 않는 MD-R5 등).
    pub fn composing(&self) -> bool {
        !self.preedit.borrow().is_empty()
    }

    /// 아직 확정하지 않은 조합 글자가 있다.
    pub fn uncommitted(&self) -> bool {
        self.composing() && self.committed.borrow().is_none()
    }

    /// 아직 확정하지 않은 조합 문자열 그대로.
    pub fn pending(&self) -> Option<String> {
        self.uncommitted().then(|| self.preedit.borrow().clone())
    }

    /// 칸의 글에 끼워 볼 조합 글자 (찾기·기록 검색어). 글자가 아니라 입력 과정인 문자열(D32)이면 빈 글.
    pub fn typed_preedit(&self) -> String {
        self.pending()
            .filter(|p| !current().is_entry_sequence(p))
            .unwrap_or_default()
    }

    /// 조합 중이고 입력기가 `Tab`·↑·↓를 쓸 수 있는가 (일본어·중국어 후보 고르기, D68). 한글 음절을 조합하는 동안에는
    /// 쓰지 않는다.
    pub fn picking_candidate(&self) -> bool {
        self.pending()
            .is_some_and(|p| !p.chars().all(crate::locale::is_hangul))
    }

    /// 조합 중이면 앱이 쓰려는 키를 입력기에 먼저 보인다 (D68: 일본어 변환 확정 `Enter`, 중국어 후보 고르기 화살표).
    /// 입력기가 썼으면 참. 쓰지 않은 키는 앱이 처리한다 (ibus는 받아 두었다가 쓰지 않은 키를 다시 보낸다).
    pub fn offer_key(&self, event: &gdk::Event) -> bool {
        if !self.pending().is_some_and(|p| current().takes_keys(&p)) {
            return false;
        }
        match self.widget.borrow().as_ref() {
            Some(Widget::View(v)) => v
                .upgrade()
                .is_some_and(|v| v.im_context_filter_keypress(event)),
            _ => false,
        }
    }

    /// 추적해 둔 조합 문자열을 잊는다 (닫았다 다시 여는 패널의 검색 창).
    pub fn forget(&self) {
        self.preedit.borrow_mut().clear();
        *self.committed.borrow_mut() = None;
    }

    /// 조합 중이면 입력기에 확정을 요청(reset)하고 기다림을 시작한다. 조합 중이 아니거나 위젯이 없거나
    /// 편집 영역을 편집할 수 없으면 `None`. `start(조합 문자열)`은 reset 전에 부른다 (로그).
    pub fn begin_settle(self: &Rc<Self>, start: impl FnOnce(&str)) -> Option<Settle> {
        // 확정한 글자가 화면에 남아 있으면 먼저 지운다: 남겨 두면 다음에 커서나 포커스를 옮길 때 입력기가 그 자리에 또 확정한다.
        self.clear_committed();
        let pending = self.pending()?;
        let commits = self.commits.get();
        let mut at = 0;
        match self.widget.borrow().as_ref()? {
            Widget::View(v) => {
                let v = v.upgrade()?;
                if !v.is_editable() {
                    return None;
                }
                start(&pending);
                self.reset();
                test_late_commit(&v, &pending);
            }
            Widget::Field(t) => {
                let t = t.upgrade()?;
                start(&pending);
                at = t.position();
                self.reset();
            }
        }
        Some(Settle {
            comp: self.clone(),
            pending,
            commits,
            at,
            started: Instant::now(),
            wait: current().commit_wait(),
        })
    }

    fn alive(&self) -> bool {
        match self.widget.borrow().as_ref() {
            Some(Widget::View(v)) => v.upgrade().is_some(),
            Some(Widget::Field(t)) => t.upgrade().is_some(),
            None => false,
        }
    }
}

/// 확정 요청 하나 ([`Composition::begin_settle`]).
pub struct Settle {
    comp: Rc<Composition>,
    /// 확정을 요청할 때의 조합 문자열.
    pending: String,
    /// 확정을 요청할 때의 확정 횟수.
    commits: u64,
    /// 칸: 확정을 요청할 때의 커서 자리 (직접 넣을 자리).
    at: i32,
    started: Instant,
    wait: Duration,
}

impl Settle {
    /// 확정이 들어왔다: 요청 뒤로 확정이 들어왔고 확정하지 않은 조합 글자가 없다.
    /// 확정과 조합 지우기의 차례는 입력기마다 다르므로 둘 다 본다 (ibus: 지우기 → 확정, fcitx5: 확정 → 지우기).
    pub fn committed(&self) -> bool {
        self.comp.commits.get() != self.commits && !self.comp.uncommitted()
    }

    /// 기다릴 만큼 기다렸다 ([`InputMethod::commit_wait`]).
    pub fn expired(&self) -> bool {
        self.started.elapsed() >= self.wait
    }

    /// 기다림을 끝낸다. 요청 뒤로 확정이 들어오지 않았으면 조합 문자열을 직접 넣는다. 글자가 아니라 입력 과정인
    /// 문자열(D32)은 넣지 않는다. 편집 영역은 그때도 조합이 남아 있어도 넣고(닫을 때 글자를 잃지 않게, EXIT-9),
    /// 칸은 넣지 않고 넘어간다 (남은 조합은 입력기가 마저 확정한다).
    pub fn finish(self) {
        let label = self.comp.label;
        if self.comp.commits.get() != self.commits {
            return;
        }
        if current().is_entry_sequence(&self.pending) {
            crate::logging::log(&format!(
                "{label}유니코드 입력 중 문자열 {:?}은 넣지 않음",
                self.pending
            ));
            return;
        }
        match self.comp.widget.borrow().as_ref() {
            Some(Widget::View(v)) => {
                if let Some(v) = v.upgrade() {
                    crate::logging::log(&format!(
                        "{label}입력기가 확정하지 않아 조합 문자열을 직접 넣음"
                    ));
                    v.buffer().insert_at_cursor(&self.pending);
                }
            }
            Some(Widget::Field(t)) => {
                let Some(t) = t.upgrade() else { return };
                if self.comp.composing() {
                    crate::logging::log(&format!("{label}조합이 끝나지 않은 채로 넘어감"));
                    return;
                }
                crate::logging::log(&format!(
                    "{label}입력기가 확정하지 않아 조합 문자열을 칸에 직접 넣음"
                ));
                let mut at = self.at;
                t.insert_text(&self.pending, &mut at);
                t.set_position(at);
            }
            None => {}
        }
    }
}

/// 조합 중이면 먼저 확정한 뒤 `then`을 부른다 (D43 ③·⑪). 조합 중이 아니면 바로 부른다.
///
/// 입력기를 reset한다. 확정하는 입력기는 reset 안에서(동기) 넣기도 하고(ibus·fcitx5 GTK 모듈), GNOME Wayland
/// text-input처럼 다음 메인 루프 이후에(비동기) 넣기도 한다. 그래서 바로 넣지 않고:
/// 1. reset 안에서 확정이 들어왔으면 바로 `then`.
/// 2. 아니면 [`InputMethod::commit_wait`]까지 10ms마다 확정을 기다린다. 들어오면 `then`.
/// 3. 끝내 안 들어오면(확정하지 않고 지우는 입력기) 조합 문자열을 직접 넣고 `then` ([`Settle::finish`]).
///
/// 넣을 자리는 `then` 안에서 정하므로, 늦게 온 확정도 넣을 자리 앞에 들어가고 직접 넣기와 겹치지 않는다
/// (기다림을 넘겨 더 늦게 오는 확정은 막지 못한다: 닫기 경로와 같은 한계).
/// `valid`가 거짓이면(그사이 문서가 통째로 바뀜) 직접 넣지 않는다. 위젯이 사라지면 `then`도 부르지 않는다.
pub fn settle_then(
    comp: &Rc<Composition>,
    why: &str,
    valid: impl Fn() -> bool + 'static,
    then: impl FnOnce() + 'static,
) {
    let label = comp.label;
    let start = |p: &str| {
        crate::logging::log(&format!("{label}조합 중 {why}: {p:?} 먼저 확정"));
    };
    let Some(settle) = comp.begin_settle(start) else {
        then();
        return;
    };
    if settle.committed() {
        crate::logging::log(&format!("{label}조합 확정: reset 안에서 들어옴"));
        then();
        return;
    }
    let mut settle = Some(settle);
    let mut then = Some(then);
    glib::timeout_add_local(Duration::from_millis(10), move || {
        let done = match &settle {
            Some(s) if s.comp.alive() => s.committed() || s.expired(),
            _ => return glib::ControlFlow::Break,
        };
        if !done {
            return glib::ControlFlow::Continue;
        }
        let Some(s) = settle.take() else {
            return glib::ControlFlow::Break;
        };
        if s.committed() {
            crate::logging::log(&format!(
                "{label}조합 확정: 늦게 들어옴 ({:.0}ms)",
                s.started.elapsed().as_secs_f64() * 1000.0
            ));
        } else if valid() {
            s.finish();
        }
        if let Some(f) = then.take() {
            f();
        }
        glib::ControlFlow::Break
    });
}

/// 시험용 장치: `LMP_TEST_LATE_COMMIT_MS`가 있으면 편집 영역 reset 뒤 그만큼 지나서 조합 문자열을 입력기 확정처럼
/// 커서 자리에 넣는다 (GNOME Wayland text-input + ibus-hangul처럼 늦게 확정하는 입력기 흉내, D43 ⑪ 통합 테스트용.
/// 없으면 아무 일도 없음).
fn test_late_commit(view: &gtk::TextView, pending: &str) {
    static MS: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    let ms = *MS.get_or_init(|| {
        std::env::var("LMP_TEST_LATE_COMMIT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
    });
    let Some(ms) = ms else { return };
    if pending.is_empty() || current().is_entry_sequence(pending) {
        return;
    }
    let (view, text) = (view.downgrade(), pending.to_owned());
    glib::timeout_add_local_once(Duration::from_millis(ms), move || {
        if let Some(v) = view.upgrade() {
            crate::logging::log(&format!("시험용 늦은 확정: {text:?}"));
            // GtkTextView가 입력기 commit을 받을 때처럼 커서 자리에 사용자 입력으로 넣는다 (확정 횟수에 셈).
            v.buffer().insert_interactive_at_cursor(&text, true);
        }
    });
}

#[cfg(test)]
mod tests {
    /// 이 모듈 밖 제품 코드에 있으면 안 되는 입력기 호출.
    const FORBIDDEN: &[&str] = &[
        "preedit_changed",
        "preedit-changed",
        "reset_im_context",
        "IMContext",
        "IMMulticontext",
        "im_context",
        "im-module",
        "GTK_IM_MODULE",
    ];

    /// 제품 코드(파일 끝 `#[cfg(test)] mod tests` 앞, 주석 줄 빼고)에서 입력기에 닿는 호출은 이 모듈에만 있다.
    #[test]
    fn ime_calls_stay_in_ime() {
        let mut bad = Vec::new();
        for (rel, n, code) in crate::testutil::product_lines() {
            if rel == std::path::Path::new("ui/ime.rs") {
                continue;
            }
            for p in FORBIDDEN {
                if code.contains(p) {
                    bad.push(format!("{}:{n}: {p}", rel.display()));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "ui/ime.rs 밖의 입력기 호출:\n{}",
            bad.join("\n")
        );
    }
}
