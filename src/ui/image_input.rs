//! 이미지 넣기 (IMG-1·3·4·6): `Ctrl+V` 붙여넣기, 끌어다 놓기, 상단 바 이미지 버튼(파일 선택 창).
//!
//! 저장·복사(파일 쓰기, PNG 인코딩)는 `gio::spawn_blocking`으로 메인 스레드 밖에서 하고, 끝나면
//! 요청한 때의 커서 자리(텍스트 마크)에 링크를 **사용자 동작 하나**로 넣는다 → `Ctrl+Z` 한 번에 링크만 지워진다
//! (파일은 IMG-7 정리 때 지워짐).
//!
//! 진행 중인 작업 (D33): 요청부터 링크를 넣을 때까지를 [`ImageInput::pending`]으로 센다 (닫기가 최대 2초 기다림).
//! 작업마다 요청한 때의 **세대 번호**를 기억한다. 문서를 통째로 바꾸면(기록 넣기·바꾸기·`Alt+↑↓`)
//! [`ImageInput::bump_generation`]으로 세대를 올리고, 세대가 다른 작업은 링크를 넣지 않고 안내만 한다
//! (마크가 문서 맨 앞으로 밀려 엉뚱한 글에 섞이지 않게. 만든 파일은 IMG-7 정리 규칙에 맡김).
//! 기록 패널이 열린 동안([`ImageInput::set_hold`]) 끝난 작업은 쌓아 두었다가 패널이 닫힐 때 넣는다.
//!
//! 붙여넣기 우선순위 (IMG-1·3, D-결정 docs/DEV.md "이미지" 절):
//! 1. 클립보드에 파일 목록(`text/uri-list`)이 있고 그중 이미지가 있으면 → 이미지 파일을 복사해 링크.
//!    (파일 관리자는 경로 글자도 같이 넣는 경우가 있어 파일 목록을 먼저 본다.)
//! 2. 글자(`text/plain`)가 있으면 → 글자 (GTK 기본 붙여넣기, 서식 없음 EDIT-8). 오피스 표 복사 대비.
//! 3. 그림(텍스처)이 있으면 → PNG로 저장해 링크.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use super::behavior::EditState;
use crate::images;

/// 넣은 결과 (안내 줄 IMG-6).
#[derive(Debug, Clone)]
pub enum Notice {
    /// 링크를 넣음. `size`는 하나일 때만 (가로×세로), `bytes`는 합계. `rejected`: 이미지가 아니라 뺀 파일 수.
    Inserted {
        count: usize,
        size: Option<(u32, u32)>,
        bytes: u64,
        rejected: usize,
    },
    /// 넣을 이미지가 없음 (이미지가 아닌 파일만).
    Rejected(usize),
    /// 저장 실패.
    Failed(String),
    /// 저장하는 사이 문서가 통째로 바뀌어 링크를 넣지 않음 (D33). 저장한 파일 수.
    Stale(usize),
}

impl Notice {
    /// 안내 줄 문장.
    pub fn message(&self) -> String {
        match self {
            Notice::Inserted {
                count,
                size,
                bytes,
                rejected,
            } => {
                let mut s = if *count == 1 {
                    "이미지를 저장하고 링크를 넣었어요".to_string()
                } else {
                    format!("이미지 {count}개를 저장하고 링크를 넣었어요")
                };
                if let Some((w, h)) = size {
                    s.push_str(&format!(" · {w}×{h}"));
                }
                s.push_str(&format!(" · {}", images::human_size(*bytes)));
                if *rejected > 0 {
                    s.push_str(&format!(" · 이미지가 아닌 파일 {rejected}개는 뺐어요"));
                }
                s
            }
            Notice::Rejected(n) if *n > 1 => {
                format!(
                    "이미지 파일만 넣을 수 있어요 (PNG·JPEG·GIF·WebP). 파일 {n}개를 넣지 않았어요"
                )
            }
            Notice::Rejected(_) => "이미지 파일만 넣을 수 있어요 (PNG·JPEG·GIF·WebP)".to_string(),
            Notice::Failed(e) => format!("이미지를 저장하지 못했어요 ({e})"),
            Notice::Stale(n) if *n > 1 => {
                format!("문서가 바뀌어서 이미지 {n}개의 링크를 넣지 않았어요")
            }
            Notice::Stale(_) => "문서가 바뀌어서 이미지 링크를 넣지 않았어요".to_string(),
        }
    }
}

/// 저장한 파일 하나.
struct Saved {
    path: PathBuf,
    size: Option<(u32, u32)>,
    bytes: u64,
}

enum Job {
    Texture(gdk::Texture),
    Files(Vec<PathBuf>),
}

struct JobResult {
    saved: Vec<Saved>,
    rejected: usize,
    error: Option<String>,
}

type NotifyFn = Box<dyn Fn(Notice)>;

/// 이미지 작업 하나의 자리표: 넣을 자리(마크)와 요청한 때의 세대.
struct Ticket {
    mark: gtk::TextMark,
    generation: u64,
    /// [`ImageInput::pending`]에 세었는가 (파일 선택 창은 파일을 고른 뒤부터 센다).
    counted: bool,
}

pub struct ImageInput {
    view: gtk::TextView,
    dir: Option<PathBuf>,
    state: Rc<EditState>,
    notify: RefCell<Option<NotifyFn>>,
    /// 진행 중인 작업 수 (요청 ~ 결과 처리 전).
    pending: Cell<usize>,
    /// 문서를 통째로 바꿀 때마다 오른다.
    generation: Cell<u64>,
    /// 기록 패널이 열려 있음: 끝난 작업을 넣지 않고 쌓아 둔다.
    hold: Cell<bool>,
    deferred: RefCell<Vec<(JobResult, Ticket)>>,
    me: Weak<Self>,
}

/// 클립보드에 (파일 목록, 글자, 그림)이 있는가. 로그에 형식을 남긴다.
pub fn clipboard_kinds(cb: &gdk::Clipboard) -> (bool, bool, bool) {
    // X11·Wayland 클립보드 형식은 MIME 이름뿐이라, 역직렬화할 수 있는 GType을 더해서 본다.
    let f = cb.formats().union_deserialize_types();
    let has_files = f.contains_type(gdk::FileList::static_type());
    let has_text = f.contains_type(glib::Type::STRING);
    let has_image = f.contains_type(gdk::Texture::static_type());
    crate::logging::log(&format!(
        "붙여넣기 형식: {} (파일 {has_files}, 글자 {has_text}, 그림 {has_image})",
        f.to_str()
    ));
    (has_files, has_text, has_image)
}

impl ImageInput {
    pub fn attach(view: &gtk::TextView, dir: Option<PathBuf>, state: &Rc<EditState>) -> Rc<Self> {
        let this = Rc::new_cyclic(|me| Self {
            view: view.clone(),
            dir,
            state: state.clone(),
            notify: RefCell::new(None),
            pending: Cell::new(0),
            generation: Cell::new(0),
            hold: Cell::new(false),
            deferred: RefCell::new(Vec::new()),
            me: me.clone(),
        });
        {
            let w = this.me.clone();
            view.connect_paste_clipboard(move |v| {
                if let Some(this) = w.upgrade()
                    && this.on_paste()
                {
                    v.stop_signal_emission_by_name("paste-clipboard");
                }
            });
        }
        this.attach_drop();
        this
    }

    pub fn set_notify(&self, f: NotifyFn) {
        *self.notify.borrow_mut() = Some(f);
    }

    fn notify(&self, n: Notice) {
        crate::logging::log(&format!("이미지 넣기 결과: {n:?}"));
        if let Some(f) = self.notify.borrow().as_ref() {
            f(n);
        }
    }

    /// 진행 중인 이미지 작업 수 (닫기가 기다린다, D33). 패널 때문에 쌓아 둔 것은 들어가지 않는다.
    pub fn pending(&self) -> usize {
        self.pending.get()
    }

    /// 문서를 통째로 바꾼다 (기록 넣기·바꾸기·`Alt+↑↓`): 진행 중인 작업은 링크를 넣지 않는다.
    pub fn bump_generation(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
    }

    /// 기록 패널이 열림(`true`)/닫힘(`false`). 닫히면 그동안 끝난 작업의 링크를 넣는다.
    pub fn set_hold(&self, hold: bool) {
        self.hold.set(hold);
        if !hold {
            self.flush();
        }
    }

    /// 쌓아 둔 결과를 지금 넣는다 (패널을 닫을 때, 패널이 열린 채 저장하고 닫을 때).
    pub fn flush(&self) {
        let items: Vec<_> = self.deferred.borrow_mut().drain(..).collect();
        if !items.is_empty() {
            crate::logging::log(&format!("쌓아 둔 이미지 작업 {}개를 넣음", items.len()));
        }
        for (r, t) in items {
            self.apply(r, t);
        }
    }

    /// 자리표를 만든다 (`it` 자리, 없으면 커서 자리). `count`면 바로 진행 중으로 센다.
    fn ticket(&self, it: Option<gtk::TextIter>, count: bool) -> Ticket {
        let b = self.view.buffer();
        let it = it.unwrap_or_else(|| b.iter_at_mark(&b.get_insert()));
        if count {
            self.pending.set(self.pending.get() + 1);
        }
        Ticket {
            mark: b.create_mark(None, &it, true),
            generation: self.generation.get(),
            counted: count,
        }
    }

    /// 진행 중 셈에서 뺀다.
    fn uncount(&self, t: &mut Ticket) {
        if t.counted {
            t.counted = false;
            self.pending.set(self.pending.get().saturating_sub(1));
        }
    }

    /// 넣지 않고 끝낸다 (취소, 실패).
    fn abandon(&self, mut t: Ticket) {
        self.uncount(&mut t);
        self.view.buffer().delete_mark(&t.mark);
    }

    /// 그사이 문서가 통째로 바뀌었는가.
    fn stale(&self, t: &Ticket) -> bool {
        t.generation != self.generation.get()
    }

    /// `Ctrl+V` (IMG-1·3). 이미지로 처리하면 `true` (GTK 기본 붙여넣기를 막는다).
    fn on_paste(&self) -> bool {
        if !self.view.is_editable() {
            return false;
        }
        let cb = self.view.clipboard();
        let (has_files, has_text, has_image) = clipboard_kinds(&cb);
        if has_files {
            let t = self.ticket(None, true);
            let w = self.me.clone();
            glib::MainContext::default().spawn_local(async move {
                let r = cb
                    .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
                    .await;
                let Some(this) = w.upgrade() else { return };
                let files: Vec<PathBuf> = r
                    .ok()
                    .and_then(|v| v.get::<gdk::FileList>().ok())
                    .map(|l| l.files().iter().filter_map(|f| f.path()).collect())
                    .unwrap_or_default();
                let images: Vec<PathBuf> = files
                    .iter()
                    .filter(|p| images::sniff_file(p).is_some())
                    .cloned()
                    .collect();
                if images.is_empty() && has_text {
                    // 이미지가 아닌 파일: 경로 글자를 붙여 넣는다 (GTK 기본 동작과 같게).
                    // 그사이 패널이 열렸거나 문서가 통째로 바뀌었으면 넣지 않는다 (D33).
                    if !this.hold.get() && !this.stale(&t) {
                        let b = this.view.buffer();
                        let at = b.iter_at_mark(&t.mark);
                        b.paste_clipboard(&cb, Some(&at), true);
                    } else {
                        crate::logging::log(
                            "붙여넣기: 그사이 패널·문서가 바뀌어 경로 글자를 넣지 않음",
                        );
                    }
                    this.abandon(t);
                    return;
                }
                this.run(Job::Files(files), t);
            });
            return true;
        }
        if has_text || !has_image {
            return false;
        }
        let t = self.ticket(None, true);
        let w = self.me.clone();
        glib::MainContext::default().spawn_local(async move {
            let r = cb.read_texture_future().await;
            let Some(this) = w.upgrade() else { return };
            match r {
                Ok(Some(tex)) => this.run(Job::Texture(tex), t),
                Ok(None) => this.abandon(t),
                Err(e) => {
                    this.abandon(t);
                    this.notify(Notice::Failed(e.to_string()));
                }
            }
        });
        true
    }

    /// 끌어다 놓기 (IMG-3): 파일 목록·그림. 놓은 자리에 넣는다.
    fn attach_drop(&self) {
        let dt = gtk::DropTarget::new(glib::Type::INVALID, gdk::DragAction::COPY);
        dt.set_types(&[gdk::FileList::static_type(), gdk::Texture::static_type()]);
        dt.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = self.me.clone();
        dt.connect_drop(move |_, value, x, y| {
            let Some(this) = w.upgrade() else {
                return false;
            };
            if !this.view.is_editable() {
                return false;
            }
            let v = &this.view;
            let (bx, by) =
                v.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
            // 글자 위가 아니면(줄 끝 오른쪽 등) 그 줄의 끝(왼쪽 여백이면 처음).
            let it = v.iter_at_location(bx, by).unwrap_or_else(|| {
                let (mut it, _) = v.line_at_y(by);
                if bx >= v.left_margin() && !it.ends_line() {
                    it.forward_to_line_end();
                }
                it
            });
            crate::logging::log(&format!(
                "놓은 자리: ({x:.0}, {y:.0}) → {}:{}",
                it.line(),
                it.line_offset()
            ));
            if let Ok(list) = value.get::<gdk::FileList>() {
                let files: Vec<PathBuf> = list.files().iter().filter_map(|f| f.path()).collect();
                crate::logging::log(&format!("끌어다 놓기: 파일 {}개", files.len()));
                this.run(Job::Files(files), this.ticket(Some(it), true));
                true
            } else if let Ok(tex) = value.get::<gdk::Texture>() {
                crate::logging::log("끌어다 놓기: 그림");
                this.run(Job::Texture(tex), this.ticket(Some(it), true));
                true
            } else {
                false
            }
        });
        self.view.add_controller(dt);
    }

    /// 상단 바 이미지 버튼 (IMG-4): 파일 선택 창 → IMG-3처럼 복사해 넣는다.
    pub fn choose_files(&self, parent: &gtk::Window) {
        if !self.view.is_editable() {
            return;
        }
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("이미지 (PNG·JPEG·GIF·WebP)"));
        for m in ["image/png", "image/jpeg", "image/gif", "image/webp"] {
            filter.add_mime_type(m);
        }
        for s in ["png", "jpg", "jpeg", "gif", "webp"] {
            filter.add_suffix(s);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let d = gtk::FileDialog::builder()
            .title("이미지 넣기")
            .modal(true)
            .accept_label("넣기")
            .build();
        d.set_filters(Some(&filters));
        d.set_default_filter(Some(&filter));
        // 자리와 세대는 지금 정하고, 진행 중 셈은 파일을 고른 뒤부터 (창이 떠 있는 동안 닫기가 기다리지 않게).
        let t = self.ticket(None, false);
        let w = self.me.clone();
        let parent = parent.clone();
        crate::logging::log("파일 선택 창 열기");
        glib::MainContext::default().spawn_local(async move {
            let r = d.open_multiple_future(Some(&parent)).await;
            let Some(this) = w.upgrade() else { return };
            let files: Vec<PathBuf> = match r {
                Ok(model) => (0..model.n_items())
                    .filter_map(|i| model.item(i).and_downcast::<gio::File>())
                    .filter_map(|f| f.path())
                    .collect(),
                Err(e) => {
                    crate::logging::log(&format!("파일 선택 창: {e}"));
                    Vec::new()
                }
            };
            if files.is_empty() {
                this.abandon(t);
                return;
            }
            this.run(Job::Files(files), t);
            this.view.grab_focus();
        });
    }

    /// 저장·복사를 메인 스레드 밖에서 하고, 끝나면 자리표 자리에 링크를 넣는다.
    fn run(&self, job: Job, mut t: Ticket) {
        let Some(dir) = self.dir.clone() else {
            self.abandon(t);
            self.notify(Notice::Failed(
                "이미지 폴더를 정할 수 없음 (HOME 없음)".into(),
            ));
            return;
        };
        if !t.counted {
            t.counted = true;
            self.pending.set(self.pending.get() + 1);
        }
        let w = self.me.clone();
        glib::MainContext::default().spawn_local(async move {
            let started = std::time::Instant::now();
            let r = gio::spawn_blocking(move || do_job(&dir, job))
                .await
                .unwrap_or_else(|_| JobResult {
                    saved: Vec::new(),
                    rejected: 0,
                    error: Some("저장 중 패닉".into()),
                });
            let Some(this) = w.upgrade() else { return };
            crate::logging::log(&format!(
                "이미지 저장 {:.1}ms: {:?}",
                started.elapsed().as_secs_f64() * 1000.0,
                r.saved.iter().map(|s| &s.path).collect::<Vec<_>>()
            ));
            this.finish(r, t);
        });
    }

    /// 작업이 끝났다: 패널이 열려 있으면 쌓아 두고, 아니면 넣는다.
    fn finish(&self, r: JobResult, mut t: Ticket) {
        self.uncount(&mut t);
        if self.hold.get() {
            crate::logging::log("기록 패널이 열려 있어 이미지 링크는 패널을 닫을 때 넣음");
            self.deferred.borrow_mut().push((r, t));
            return;
        }
        self.apply(r, t);
    }

    fn apply(&self, r: JobResult, t: Ticket) {
        let b = self.view.buffer();
        if r.saved.is_empty() {
            self.abandon(t);
            self.notify(match r.error {
                Some(e) => Notice::Failed(e),
                None => Notice::Rejected(r.rejected.max(1)),
            });
            return;
        }
        if self.stale(&t) {
            crate::logging::log(&format!(
                "문서가 통째로 바뀌어 이미지 링크를 넣지 않음: {:?}",
                r.saved.iter().map(|s| &s.path).collect::<Vec<_>>()
            ));
            self.abandon(t);
            self.notify(Notice::Stale(r.saved.len()));
            return;
        }
        let full = b.text(&b.start_iter(), &b.end_iter(), true);
        let n0 = images::next_number(&full);
        let links: Vec<String> = r
            .saved
            .iter()
            .enumerate()
            .map(|(i, s)| images::link(&format!("이미지 {}", n0 + i), &s.path.to_string_lossy()))
            .collect();
        let mut at = b.iter_at_mark(&t.mark);
        self.abandon(t);
        let mut ls = at;
        ls.set_line_offset(0);
        let mut le = at;
        if !le.ends_line() {
            le.forward_to_line_end();
        }
        let before = b.text(&ls, &at, true);
        let after = b.text(&at, &le, true);
        let (text, cursor) = images::insertion(&before, &after, &links);
        let start_off = at.offset();
        // 사용자 동작 하나 → Ctrl+Z 한 번에 링크만 지워진다 (IMG-6).
        // GTK 실행 취소 기록은 바로 뒤에 친 글자를 앞 넣기와 합친다 (그러면 Ctrl+Z가 링크와 친 글자를 같이 지운다).
        // 넣기 + 지우기 두 동작으로 묶어 합쳐지지 않는 묶음으로 만든다: 공백 하나를 더 넣었다가 지운다.
        // 입력기 확정으로 세지 않게 표시한다 (EXIT-9 확정 판정, behavior::EditState::commits).
        self.state.programmatic.set(true);
        b.begin_user_action();
        b.insert(&mut at, &format!("{text} "));
        let mut sp = at;
        sp.backward_char();
        b.delete(&mut sp, &mut at);
        b.end_user_action();
        self.state.programmatic.set(false);
        b.place_cursor(&b.iter_at_offset(start_off + cursor as i32));
        self.view.scroll_mark_onscreen(&b.get_insert());
        crate::logging::log(&format!("이미지 링크 넣음: {text:?}"));
        let count = r.saved.len();
        self.notify(Notice::Inserted {
            count,
            size: if count == 1 { r.saved[0].size } else { None },
            bytes: r.saved.iter().map(|s| s.bytes).sum(),
            rejected: r.rejected,
        });
    }
}

/// 작업 스레드: 그림은 PNG로 인코딩해 저장, 파일은 이미지인지 보고 복사.
fn do_job(dir: &std::path::Path, job: Job) -> JobResult {
    let mut out = JobResult {
        saved: Vec::new(),
        rejected: 0,
        error: None,
    };
    match job {
        Job::Texture(t) => {
            let png = t.save_to_png_bytes();
            match images::save_png(dir, &png) {
                Ok(path) => out.saved.push(Saved {
                    path,
                    size: Some((t.width() as u32, t.height() as u32)),
                    bytes: png.len() as u64,
                }),
                Err(e) => out.error = Some(e.to_string()),
            }
        }
        Job::Files(files) => {
            for f in files {
                match images::copy_in(dir, &f) {
                    Ok((path, _, n)) => {
                        let size = super::image_decode::dimensions(&path);
                        out.saved.push(Saved {
                            path,
                            size,
                            bytes: n,
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::InvalidData => out.rejected += 1,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => out.rejected += 1,
                    Err(e) => out.error = Some(e.to_string()),
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages() {
        let m = Notice::Inserted {
            count: 1,
            size: Some((390, 844)),
            bytes: 96 * 1024,
            rejected: 0,
        }
        .message();
        assert_eq!(m, "이미지를 저장하고 링크를 넣었어요 · 390×844 · 96KB");
        let m = Notice::Inserted {
            count: 2,
            size: None,
            bytes: 2048,
            rejected: 1,
        }
        .message();
        assert_eq!(
            m,
            "이미지 2개를 저장하고 링크를 넣었어요 · 2KB · 이미지가 아닌 파일 1개는 뺐어요"
        );
        assert!(Notice::Rejected(1).message().starts_with("이미지 파일만"));
        assert_eq!(
            Notice::Stale(1).message(),
            "문서가 바뀌어서 이미지 링크를 넣지 않았어요"
        );
        assert!(Notice::Stale(2).message().contains("이미지 2개"));
    }
}
