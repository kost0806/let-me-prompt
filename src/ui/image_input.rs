//! 첨부 넣기: 이미지(IMG-1·3·4·6)와 파일 내용(FILE-1~5).
//! `Ctrl+V` 붙여넣기, 끌어다 놓기, 상단 바 이미지·파일 버튼(파일 선택 창), 파일 넣기 단축키.
//!
//! 무거운 일(이미지 PNG 인코딩·복사, 텍스트 파일 읽기)은 `gio::spawn_blocking`으로 메인 스레드 밖에서 하고, 끝나면
//! 요청한 때의 커서 자리(텍스트 마크)에 결과를 **사용자 동작 하나**로 넣는다 → `Ctrl+Z` 한 번에 넣은 것 전체가 지워진다
//! (이미지 파일은 IMG-7 정리 때 지워짐, 원본 파일은 읽기만 함).
//!
//! 진행 중인 작업 (D33): 요청부터 넣을 때까지를 [`ImageInput::pending`]으로 센다 (닫기가 최대 2초 기다림).
//! 작업마다 요청한 때의 **세대 번호**를 기억한다. 문서를 통째로 바꾸면(기록 넣기·바꾸기·`Alt+↑↓`)
//! [`ImageInput::bump_generation`]으로 세대를 올리고, 세대가 다른 작업은 넣지 않고 안내만 한다.
//! 기록 패널이 열린 동안([`ImageInput::set_hold`]) 끝난 작업은 쌓아 두었다가 패널이 닫힐 때 넣는다.
//! 이미지와 파일 넣기가 같은 장치를 쓴다.
//!
//! 파일 하나를 가르는 순서 (작업 스레드, `images::open_regular`로 연 핸들 하나로): 일반 파일이 아니면(폴더·FIFO·장치) 거절 →
//! 머리 바이트가 PNG·JPEG·GIF·WebP면 이미지(§4.9, 넣는 방식과 상관없이 복사 + 링크) → 경로만 넣기면 `@/경로` →
//! 아니면 UTF-8 텍스트로 읽어 코드 블록 (크기 제한, NUL·잘못된 UTF-8 거절). 여러 파일은 고른·놓은 차례대로 넣는다.
//!
//! 붙여넣기 우선순위 (IMG-1·3, FILE-1, docs/DEV.md "이미지"·"파일 넣기" 절):
//! 1. 클립보드에 파일 목록(`text/uri-list`)이 있으면 → 위 순서로 파일마다 넣는다.
//!    (파일 관리자는 경로 글자도 같이 넣는 경우가 있어 파일 목록을 먼저 본다. 로컬 경로가 하나도 없으면 글자로.)
//! 2. 글자(`text/plain`)가 있으면 → 글자 (GTK 기본 붙여넣기, 서식 없음 EDIT-8). 오피스 표 복사 대비.
//! 3. 그림(텍스처)이 있으면 → PNG로 저장해 링크.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use super::behavior::EditState;
use crate::files::{self, InsertMode, Limits, Piece, ReadError};
use crate::images;

/// 파일 넣기 설정 (FILE-3·4)과 문서 줄 끝 규칙 (D19).
#[derive(Debug, Clone, Copy)]
pub struct FileOptions {
    pub mode: InsertMode,
    pub limits: Limits,
    /// 문서가 CRLF 전용이면 참: 넣는 글의 줄 끝을 `\r\n`으로.
    pub crlf: bool,
}

/// 넣은 것 요약.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    pub images: usize,
    /// 이미지가 하나뿐이면 그 크기 (가로×세로).
    pub image_size: Option<(u32, u32)>,
    pub image_bytes: u64,
    /// 내용을 넣은 텍스트 파일: (이름, 줄 수, 바이트).
    pub texts: Vec<(String, usize, u64)>,
    /// 경로만 넣은 파일 이름.
    pub paths: Vec<String>,
}

impl Summary {
    fn message(&self) -> String {
        let (ni, nt, np) = (self.images, self.texts.len(), self.paths.len());
        if nt == 0 && np == 0 {
            // 이미지만 (IMG-6 그대로).
            let mut s = if ni == 1 {
                "이미지를 저장하고 링크를 넣었어요".to_string()
            } else {
                format!("이미지 {ni}개를 저장하고 링크를 넣었어요")
            };
            if let Some((w, h)) = self.image_size {
                s.push_str(&format!(" · {w}×{h}"));
            }
            s.push_str(&format!(" · {}", images::human_size(self.image_bytes)));
            return s;
        }
        if ni == 0 && np == 0 {
            let lines: usize = self.texts.iter().map(|t| t.1).sum();
            let bytes: u64 = self.texts.iter().map(|t| t.2).sum();
            return if nt == 1 {
                format!(
                    "파일 내용을 넣었어요 · {} · {}줄 · {}",
                    self.texts[0].0,
                    group(lines),
                    images::human_size(bytes)
                )
            } else {
                format!(
                    "파일 {nt}개의 내용을 넣었어요 · {}줄 · {}",
                    group(lines),
                    images::human_size(bytes)
                )
            };
        }
        if ni == 0 && nt == 0 {
            return if np == 1 {
                format!("파일 경로를 넣었어요 · {}", self.paths[0])
            } else {
                format!("파일 경로 {np}개를 넣었어요")
            };
        }
        let mut parts = Vec::new();
        if ni > 0 {
            parts.push(format!("이미지 {ni}개"));
        }
        if nt > 0 {
            parts.push(format!("파일 내용 {nt}개"));
        }
        if np > 0 {
            parts.push(format!("파일 경로 {np}개"));
        }
        format!("{}를 넣었어요", parts.join("·"))
    }
}

/// 천 단위 쉼표.
fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 너무 커서 넣지 않은 파일 (FILE-4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooBig {
    pub path: PathBuf,
    pub bytes: u64,
    /// 줄 수로 넘었으면 그 줄 수.
    pub lines: Option<usize>,
}

/// 넣지 못한 파일의 이유.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    /// 이미지도 UTF-8 텍스트도 아님 (NUL, 잘못된 UTF-8, 모르는 이미지 형식).
    NotText,
    /// 일반 파일이 아님 (폴더·FIFO·장치) 또는 없음.
    NotRegular,
}

/// 넣은 결과 (안내 줄 IMG-6, FILE-5).
#[derive(Debug, Clone)]
pub enum Notice {
    /// 넣음 (`Ctrl+Z` 되돌리기). `rejected`: 넣지 못한 파일 수.
    Inserted { summary: Summary, rejected: usize },
    /// 넣을 것이 없음 (모두 거절). 첫 파일 이름과 이유.
    Rejected {
        count: usize,
        first: String,
        reason: Reject,
        /// 이미지 버튼에서 고른 것처럼 이미지만 기대했는가 (예전 문구).
        images_only: bool,
    },
    /// 크기 제한을 넘은 파일이 있음 (FILE-4). 다른 것은 넣었으면 `inserted`. [경로만 넣기] 버튼을 보인다.
    TooBig {
        files: Vec<TooBig>,
        limits: Limits,
        inserted: Option<Summary>,
    },
    /// 저장·읽기 실패.
    Failed(String),
    /// 작업하는 사이 문서가 통째로 바뀌어 넣지 않음 (D33). 작업한 파일 수, 파일(이미지 아닌 것)이 있었는가.
    Stale(usize, bool),
}

impl Notice {
    /// 안내 줄 문장.
    pub fn message(&self) -> String {
        match self {
            Notice::Inserted { summary, rejected } => {
                let mut s = summary.message();
                if *rejected > 0 {
                    s.push_str(&format!(" · 넣을 수 없는 파일 {rejected}개는 뺐어요"));
                }
                s
            }
            Notice::Rejected {
                count,
                first,
                reason,
                images_only,
            } => {
                let what = match (reason, images_only) {
                    (Reject::NotRegular, _) => "일반 파일만 넣을 수 있어요".to_string(),
                    (Reject::NotText, true) => {
                        "이미지 파일만 넣을 수 있어요 (PNG·JPEG·GIF·WebP)".to_string()
                    }
                    (Reject::NotText, false) => {
                        "UTF-8 텍스트나 이미지(PNG·JPEG·GIF·WebP) 파일만 넣을 수 있어요".to_string()
                    }
                };
                if *count > 1 {
                    format!("{what}. 파일 {count}개를 넣지 않았어요")
                } else {
                    format!("{what} · {first}")
                }
            }
            Notice::TooBig {
                files,
                limits,
                inserted,
            } => {
                let mut s = if files.len() == 1 {
                    let f = &files[0];
                    let size = match f.lines {
                        Some(n) => format!("{}줄 (한도 {}줄)", group(n), group(limits.max_lines)),
                        None => format!(
                            "{} (한도 {})",
                            images::human_size(f.bytes),
                            images::human_size(limits.max_bytes)
                        ),
                    };
                    format!("너무 커요 · {} · {size}", files::display_name(&f.path))
                } else {
                    format!(
                        "너무 커요 · 파일 {}개가 한도({} 또는 {}줄)를 넘어요",
                        files.len(),
                        images::human_size(limits.max_bytes),
                        group(limits.max_lines)
                    )
                };
                if let Some(i) = inserted {
                    s.push_str(&format!(" · {}", i.message()));
                }
                s
            }
            Notice::Failed(e) => format!("넣지 못했어요 ({e})"),
            Notice::Stale(n, false) if *n > 1 => {
                format!("문서가 바뀌어서 이미지 {n}개의 링크를 넣지 않았어요")
            }
            Notice::Stale(_, false) => "문서가 바뀌어서 이미지 링크를 넣지 않았어요".to_string(),
            Notice::Stale(n, true) if *n > 1 => {
                format!("문서가 바뀌어서 파일 {n}개를 넣지 않았어요")
            }
            Notice::Stale(_, true) => "문서가 바뀌어서 파일을 넣지 않았어요".to_string(),
        }
    }
}

/// 작업 결과 한 조각 (넣을 차례대로).
enum Item {
    Image {
        path: PathBuf,
        size: Option<(u32, u32)>,
        bytes: u64,
    },
    /// 파일 내용 블록 (작업 스레드에서 다 만든 글).
    Text {
        name: String,
        block: String,
        lines: usize,
        bytes: u64,
    },
    PathRef(PathBuf),
}

enum Job {
    Texture(gdk::Texture),
    Files(Vec<PathBuf>),
}

struct JobResult {
    items: Vec<Item>,
    rejected: Vec<(String, Reject)>,
    too_big: Vec<TooBig>,
    error: Option<String>,
    /// 처리한 파일 수 (안내용).
    total: usize,
}

type NotifyFn = Box<dyn Fn(Notice)>;

/// 작업 하나의 자리표: 넣을 자리(마크)와 요청한 때의 세대, 넣는 방식.
struct Ticket {
    mark: gtk::TextMark,
    generation: u64,
    /// [`ImageInput::pending`]에 세었는가 (파일 선택 창은 파일을 고른 뒤부터 센다).
    counted: bool,
    mode: InsertMode,
    /// 이미지 버튼에서 온 작업 (거절 문구).
    images_only: bool,
}

/// 파일 선택 창 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chooser {
    /// 이미지 버튼 (IMG-4): 이미지 필터.
    Images,
    /// 파일 넣기 버튼·단축키 (FILE-1): 모든 파일.
    Files,
}

pub struct ImageInput {
    view: gtk::TextView,
    dir: Option<PathBuf>,
    state: Rc<EditState>,
    opts: FileOptions,
    notify: RefCell<Option<NotifyFn>>,
    /// 진행 중인 작업 수 (요청 ~ 결과 처리 전).
    pending: Cell<usize>,
    /// 문서를 통째로 바꿀 때마다 오른다.
    generation: Cell<u64>,
    /// 기록 패널이 열려 있음: 끝난 작업을 넣지 않고 쌓아 둔다.
    hold: Cell<bool>,
    deferred: RefCell<Vec<(JobResult, Ticket)>>,
    /// 다음 붙여넣기를 반대 방식으로 (`Ctrl+Shift+V`, FILE-3).
    paste_flip: Cell<bool>,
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

/// 지금 `Shift`를 누르고 있는가 (FILE-3: 버튼 클릭·놓기 때 반대 방식).
pub fn shift_held(w: &impl IsA<gtk::Widget>) -> bool {
    w.as_ref()
        .display()
        .default_seat()
        .and_then(|s| s.keyboard())
        .is_some_and(|k| k.modifier_state().contains(gdk::ModifierType::SHIFT_MASK))
}

impl ImageInput {
    pub fn attach(
        view: &gtk::TextView,
        dir: Option<PathBuf>,
        state: &Rc<EditState>,
        opts: FileOptions,
    ) -> Rc<Self> {
        let this = Rc::new_cyclic(|me| Self {
            view: view.clone(),
            dir,
            state: state.clone(),
            opts,
            notify: RefCell::new(None),
            pending: Cell::new(0),
            generation: Cell::new(0),
            hold: Cell::new(false),
            deferred: RefCell::new(Vec::new()),
            paste_flip: Cell::new(false),
            me: me.clone(),
        });
        {
            let w = this.me.clone();
            view.connect_paste_clipboard(move |v| {
                if let Some(this) = w.upgrade() {
                    let flip = this.paste_flip.replace(false);
                    if this.on_paste(flip) {
                        v.stop_signal_emission_by_name("paste-clipboard");
                    }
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
        crate::logging::log(&format!("넣기 결과: {n:?}"));
        if let Some(f) = self.notify.borrow().as_ref() {
            f(n);
        }
    }

    /// 진행 중인 작업 수 (닫기가 기다린다, D33). 패널 때문에 쌓아 둔 것은 들어가지 않는다.
    pub fn pending(&self) -> usize {
        self.pending.get()
    }

    /// 문서를 통째로 바꾼다 (기록 넣기·바꾸기·`Alt+↑↓`): 진행 중인 작업은 넣지 않는다.
    pub fn bump_generation(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
    }

    /// 기록 패널이 열림(`true`)/닫힘(`false`). 닫히면 그동안 끝난 작업을 넣는다.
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
    fn ticket(&self, it: Option<gtk::TextIter>, count: bool, flip: bool) -> Ticket {
        let b = self.view.buffer();
        let it = it.unwrap_or_else(|| b.iter_at_mark(&b.get_insert()));
        if count {
            self.pending.set(self.pending.get() + 1);
        }
        Ticket {
            mark: b.create_mark(None, &it, true),
            generation: self.generation.get(),
            counted: count,
            mode: self.opts.mode.flipped(flip),
            images_only: false,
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

    /// `Ctrl+Shift+V` (FILE-3): 클립보드 파일을 반대 방식으로 붙여 넣는다. 파일이 없으면 보통 붙여넣기와 같다.
    pub fn paste_flipped(&self) {
        self.paste_flip.set(true);
        self.view.emit_paste_clipboard();
        self.paste_flip.set(false);
    }

    /// `Ctrl+V` (IMG-1·3, FILE-1). 직접 처리하면 `true` (GTK 기본 붙여넣기를 막는다).
    fn on_paste(&self, flip: bool) -> bool {
        if !self.view.is_editable() {
            return false;
        }
        let cb = self.view.clipboard();
        let (has_files, has_text, has_image) = clipboard_kinds(&cb);
        if has_files {
            let t = self.ticket(None, true, flip);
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
                if files.is_empty() {
                    // 로컬 파일이 없음(원격 URI 등): 글자가 있으면 글자를 붙여 넣는다 (GTK 기본 동작과 같게).
                    // 그사이 패널이 열렸거나 문서가 통째로 바뀌었으면 넣지 않는다 (D33).
                    if has_text && !this.hold.get() && !this.stale(&t) {
                        let b = this.view.buffer();
                        let at = b.iter_at_mark(&t.mark);
                        b.paste_clipboard(&cb, Some(&at), true);
                    } else {
                        crate::logging::log("붙여넣기: 넣을 로컬 파일이 없음");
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
        let t = self.ticket(None, true, false);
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

    /// 끌어다 놓기 (IMG-3, FILE-1): 파일 목록·그림. 놓은 자리에 넣는다. `Shift`를 누르고 놓으면 반대 방식.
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
                let flip = shift_held(v);
                crate::logging::log(&format!(
                    "끌어다 놓기: 파일 {}개{}",
                    files.len(),
                    if flip { " (Shift)" } else { "" }
                ));
                this.run(Job::Files(files), this.ticket(Some(it), true, flip));
                true
            } else if let Ok(tex) = value.get::<gdk::Texture>() {
                crate::logging::log("끌어다 놓기: 그림");
                this.run(Job::Texture(tex), this.ticket(Some(it), true, false));
                true
            } else {
                false
            }
        });
        self.view.add_controller(dt);
    }

    /// 파일 선택 창 → 고른 파일을 넣는다. 이미지 버튼(IMG-4)은 이미지 필터, 파일 넣기(FILE-1)는 모든 파일.
    /// `flip`: 반대 방식으로 넣기 (Shift + 버튼·단축키).
    pub fn choose_files(&self, parent: &gtk::Window, kind: Chooser, flip: bool) {
        if !self.view.is_editable() {
            return;
        }
        let d = gtk::FileDialog::builder()
            .title(match kind {
                Chooser::Images => "이미지 넣기",
                Chooser::Files => "파일 넣기",
            })
            .modal(true)
            .accept_label("넣기")
            .build();
        if kind == Chooser::Images {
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
            d.set_filters(Some(&filters));
            d.set_default_filter(Some(&filter));
        }
        // 자리와 세대는 지금 정하고, 진행 중 셈은 파일을 고른 뒤부터 (창이 떠 있는 동안 닫기가 기다리지 않게).
        let mut t = self.ticket(None, false, flip);
        t.images_only = kind == Chooser::Images;
        let w = self.me.clone();
        let parent = parent.clone();
        crate::logging::log(&format!("파일 선택 창 열기 ({kind:?}, {:?})", t.mode));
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

    /// 너무 큰 파일을 경로만 넣는다 (FILE-4 안내 줄 [경로만 넣기]). 지금 커서 자리에.
    pub fn insert_paths(&self, files: Vec<PathBuf>) {
        if !self.view.is_editable() || files.is_empty() {
            return;
        }
        let mut t = self.ticket(None, true, false);
        t.mode = InsertMode::Path;
        self.run(Job::Files(files), t);
    }

    /// 무거운 일을 메인 스레드 밖에서 하고, 끝나면 자리표 자리에 넣는다.
    fn run(&self, job: Job, mut t: Ticket) {
        if matches!(job, Job::Texture(_)) && self.dir.is_none() {
            self.abandon(t);
            self.notify(Notice::Failed(
                "이미지 폴더를 정할 수 없음 (HOME 없음)".into(),
            ));
            return;
        }
        if !t.counted {
            t.counted = true;
            self.pending.set(self.pending.get() + 1);
        }
        let dir = self.dir.clone();
        let opts = FileOptions {
            mode: t.mode,
            ..self.opts
        };
        let w = self.me.clone();
        glib::MainContext::default().spawn_local(async move {
            let started = std::time::Instant::now();
            let r = gio::spawn_blocking(move || do_job(dir.as_deref(), job, opts))
                .await
                .unwrap_or_else(|_| JobResult {
                    items: Vec::new(),
                    rejected: Vec::new(),
                    too_big: Vec::new(),
                    error: Some("작업 중 패닉".into()),
                    total: 0,
                });
            let Some(this) = w.upgrade() else { return };
            crate::logging::log(&format!(
                "첨부 작업 {:.1}ms: 조각 {}개, 거절 {:?}, 너무 큼 {}개",
                started.elapsed().as_secs_f64() * 1000.0,
                r.items.len(),
                r.rejected,
                r.too_big.len()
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
        let limits = self.opts.limits;
        if r.items.is_empty() {
            let images_only = t.images_only;
            self.abandon(t);
            let n = if let Some(e) = r.error {
                Notice::Failed(e)
            } else if !r.too_big.is_empty() {
                Notice::TooBig {
                    files: r.too_big,
                    limits,
                    inserted: None,
                }
            } else {
                let (first, reason) = r
                    .rejected
                    .first()
                    .cloned()
                    .unwrap_or_else(|| (String::new(), Reject::NotText));
                Notice::Rejected {
                    count: r.rejected.len().max(1),
                    first,
                    reason,
                    images_only,
                }
            };
            self.notify(n);
            return;
        }
        if self.stale(&t) {
            crate::logging::log(&format!(
                "문서가 통째로 바뀌어 이미지 링크를 넣지 않음: 조각 {}개",
                r.items.len()
            ));
            self.abandon(t);
            let files = r.items.iter().any(|i| !matches!(i, Item::Image { .. }));
            self.notify(Notice::Stale(r.total.max(r.items.len()), files));
            return;
        }
        let b = self.view.buffer();
        let full = b.text(&b.start_iter(), &b.end_iter(), true);
        let mut next_image = images::next_number(&full);
        let mut summary = Summary::default();
        let mut pieces = Vec::with_capacity(r.items.len());
        for it in &r.items {
            match it {
                Item::Image { path, size, bytes } => {
                    pieces.push(Piece::Line(images::link(
                        &format!("이미지 {next_image}"),
                        &path.to_string_lossy(),
                    )));
                    next_image += 1;
                    summary.images += 1;
                    summary.image_size = *size;
                    summary.image_bytes += bytes;
                }
                Item::Text {
                    name,
                    block,
                    lines,
                    bytes,
                } => {
                    pieces.push(Piece::Block(block.clone()));
                    summary.texts.push((name.clone(), *lines, *bytes));
                }
                Item::PathRef(p) => {
                    pieces.push(Piece::Line(files::at_ref(&p.to_string_lossy())));
                    summary.paths.push(files::display_name(p));
                }
            }
        }
        if summary.images != 1 || !summary.texts.is_empty() || !summary.paths.is_empty() {
            summary.image_size = None;
        }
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
        let eol = if self.opts.crlf { "\r\n" } else { "\n" };
        let (text, cursor) = files::compose(&before, &after, &pieces, eol);
        let start_off = at.offset();
        // 사용자 동작 하나 → Ctrl+Z 한 번에 넣은 것 전체가 지워진다 (IMG-6, FILE-5).
        // GTK 실행 취소 기록은 바로 뒤에 친 글자를 앞 넣기와 합친다 (그러면 Ctrl+Z가 넣은 것과 친 글자를 같이 지운다).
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
        if summary.images > 0 {
            crate::logging::log(&format!("이미지 링크 넣음: {text:?}"));
        }
        if !summary.texts.is_empty() || !summary.paths.is_empty() {
            crate::logging::log(&format!(
                "파일 넣음 (내용 {}, 경로 {}): {} 글자",
                summary.texts.len(),
                summary.paths.len(),
                text.chars().count()
            ));
        }
        let n = if r.too_big.is_empty() {
            Notice::Inserted {
                summary,
                rejected: r.rejected.len(),
            }
        } else {
            Notice::TooBig {
                files: r.too_big,
                limits,
                inserted: Some(summary),
            }
        };
        self.notify(n);
    }
}

/// 파일 하나를 가른다 (작업 스레드).
fn do_file(dir: Option<&Path>, f: &Path, opts: FileOptions, out: &mut JobResult) {
    let name = files::display_name(f);
    let mut h = match images::open_regular(f) {
        Ok(h) => h,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::InvalidData | std::io::ErrorKind::NotFound
            ) =>
        {
            out.rejected.push((name, Reject::NotRegular));
            return;
        }
        Err(e) => {
            out.error = Some(format!("{name}: {e}"));
            return;
        }
    };
    match images::sniff_open(&mut h) {
        Ok(Some(fmt)) => {
            let Some(dir) = dir else {
                out.error = Some("이미지 폴더를 정할 수 없음 (HOME 없음)".into());
                return;
            };
            match images::copy_open(dir, &mut h, fmt) {
                Ok((path, bytes)) => {
                    let size = super::image_decode::dimensions(&path);
                    out.items.push(Item::Image { path, size, bytes });
                }
                Err(e) => out.error = Some(e.to_string()),
            }
            return;
        }
        Ok(None) => {}
        Err(e) => {
            out.error = Some(format!("{name}: {e}"));
            return;
        }
    }
    if opts.mode == InsertMode::Path {
        out.items.push(Item::PathRef(f.to_path_buf()));
        return;
    }
    if let Err(e) = std::io::Seek::rewind(&mut h) {
        out.error = Some(format!("{name}: {e}"));
        return;
    }
    let eol = if opts.crlf { "\r\n" } else { "\n" };
    match files::read_open(&mut h, opts.limits) {
        Ok(t) => out.items.push(Item::Text {
            name,
            block: files::content_block(f, &t.text, eol),
            lines: t.lines,
            bytes: t.bytes,
        }),
        Err(ReadError::TooBig { bytes, lines }) => out.too_big.push(TooBig {
            path: f.to_path_buf(),
            bytes,
            lines,
        }),
        Err(ReadError::Binary | ReadError::NotUtf8) => out.rejected.push((name, Reject::NotText)),
        Err(ReadError::NotRegular) => out.rejected.push((name, Reject::NotRegular)),
        Err(ReadError::Io(e)) => out.error = Some(format!("{name}: {e}")),
    }
}

/// 시험용 장치: `LMP_TEST_ATTACH_DELAY_MS`가 있으면 작업 스레드가 그만큼 늦게 끝난다 (패널 hold·닫기 대기 D33을
/// 통합 테스트로 재현하려고. 없으면 아무 일도 없음, 릴리스 포함).
fn test_delay() {
    static MS: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let ms = *MS.get_or_init(|| {
        std::env::var("LMP_TEST_ATTACH_DELAY_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    });
    if ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

/// 작업 스레드: 그림은 PNG로 인코딩해 저장, 파일은 차례대로 가른다.
fn do_job(dir: Option<&Path>, job: Job, opts: FileOptions) -> JobResult {
    test_delay();
    let mut out = JobResult {
        items: Vec::new(),
        rejected: Vec::new(),
        too_big: Vec::new(),
        error: None,
        total: 0,
    };
    match job {
        Job::Texture(t) => {
            out.total = 1;
            let Some(dir) = dir else {
                out.error = Some("이미지 폴더를 정할 수 없음 (HOME 없음)".into());
                return out;
            };
            let png = t.save_to_png_bytes();
            match images::save_png(dir, &png) {
                Ok(path) => out.items.push(Item::Image {
                    path,
                    size: Some((t.width() as u32, t.height() as u32)),
                    bytes: png.len() as u64,
                }),
                Err(e) => out.error = Some(e.to_string()),
            }
        }
        Job::Files(list) => {
            out.total = list.len();
            for f in list {
                do_file(dir, &f, opts, &mut out);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(n: usize, size: Option<(u32, u32)>, bytes: u64) -> Summary {
        Summary {
            images: n,
            image_size: size,
            image_bytes: bytes,
            ..Default::default()
        }
    }

    #[test]
    fn messages() {
        let m = Notice::Inserted {
            summary: img(1, Some((390, 844)), 96 * 1024),
            rejected: 0,
        }
        .message();
        assert_eq!(m, "이미지를 저장하고 링크를 넣었어요 · 390×844 · 96KB");
        let m = Notice::Inserted {
            summary: img(2, None, 2048),
            rejected: 1,
        }
        .message();
        assert_eq!(
            m,
            "이미지 2개를 저장하고 링크를 넣었어요 · 2KB · 넣을 수 없는 파일 1개는 뺐어요"
        );
        let text = Summary {
            texts: vec![("main.rs".into(), 1234, 3000)],
            ..Default::default()
        };
        assert_eq!(
            Notice::Inserted {
                summary: text.clone(),
                rejected: 0
            }
            .message(),
            "파일 내용을 넣었어요 · main.rs · 1,234줄 · 3KB"
        );
        let path = Summary {
            paths: vec!["a.log".into()],
            ..Default::default()
        };
        assert_eq!(path.message(), "파일 경로를 넣었어요 · a.log");
        let mixed = Summary {
            images: 1,
            texts: vec![("a".into(), 1, 1)],
            ..Default::default()
        };
        assert_eq!(mixed.message(), "이미지 1개·파일 내용 1개를 넣었어요");
        let r = |reason, images_only| Notice::Rejected {
            count: 1,
            first: "x.bin".into(),
            reason,
            images_only,
        };
        assert!(
            r(Reject::NotText, true)
                .message()
                .starts_with("이미지 파일만")
        );
        assert_eq!(
            r(Reject::NotText, false).message(),
            "UTF-8 텍스트나 이미지(PNG·JPEG·GIF·WebP) 파일만 넣을 수 있어요 · x.bin"
        );
        assert!(
            r(Reject::NotRegular, false)
                .message()
                .starts_with("일반 파일만")
        );
        let big = Notice::TooBig {
            files: vec![TooBig {
                path: "/w/big.log".into(),
                bytes: 300 * 1024,
                lines: None,
            }],
            limits: Limits::default(),
            inserted: None,
        };
        assert_eq!(big.message(), "너무 커요 · big.log · 300KB (한도 256KB)");
        let big = Notice::TooBig {
            files: vec![TooBig {
                path: "/w/l.txt".into(),
                bytes: 10,
                lines: Some(6000),
            }],
            limits: Limits::default(),
            inserted: Some(text),
        };
        assert_eq!(
            big.message(),
            "너무 커요 · l.txt · 6,000줄 (한도 5,000줄) · 파일 내용을 넣었어요 · main.rs · 1,234줄 · 3KB"
        );
        assert_eq!(
            Notice::Stale(1, false).message(),
            "문서가 바뀌어서 이미지 링크를 넣지 않았어요"
        );
        assert!(Notice::Stale(2, false).message().contains("이미지 2개"));
        assert_eq!(
            Notice::Stale(1, true).message(),
            "문서가 바뀌어서 파일을 넣지 않았어요"
        );
        assert_eq!(group(1_234_567), "1,234,567");
        assert_eq!(group(12), "12");
    }
}
