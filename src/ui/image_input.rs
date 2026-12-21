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
//! 경로만 넣기는 내용을 열지 않는다 (D43 ⑤): 메타데이터(링크는 따라감)로 일반 파일인지만 보고, 이미지인지는 열 수 있을 때만 본다
//! (못 열면 그냥 경로).
//!
//! 넣을 자리 (D43 ③·⑥): 한글 조합 중이면 먼저 확정한 뒤 자리를 정하고, 선택 영역이 있으면 넣을 때 그 선택을 바꾼다
//! (끌어다 놓기는 놓은 자리). 선택 지우기와 넣기는 사용자 동작 하나라 `Ctrl+Z` 한 번에 되돌아간다.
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

/// 프로젝트 폴더 대신 캐시에 저장했을 때 알림에 붙이는 말 (IMG-9).
pub const FALLBACK_NOTICE: &str = "프로젝트 폴더에 쓸 수 없어 캐시 폴더에 저장했어요";

/// 설정 위치(IMG-9)와 지금 작업 폴더·홈으로 저장할 곳을 정한다. 파일 시스템은 읽기만 (홈 정규화).
pub fn save_target(location: images::Location) -> images::SaveTarget {
    let cwd = std::env::current_dir().ok();
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|h| std::fs::canonicalize(&h).unwrap_or(h));
    images::SaveTarget::new(
        location,
        crate::paths::image_dir(&crate::paths::real_env),
        cwd.as_deref(),
        home.as_deref(),
    )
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
    /// 넣을 수 없어 뺀 파일 수 (텍스트·이미지 아님, 일반 파일 아님).
    pub rejected: usize,
    /// 읽기·복사에 실패해 넣지 못한 것의 수 (D43 ⑧).
    pub failed: usize,
    /// 프로젝트 폴더에 쓸 수 없어 캐시 폴더에 저장함 (IMG-9).
    pub fallback: bool,
}

impl Summary {
    /// 넣은 것 요약 + 넣지 못한 것의 수.
    fn message(&self) -> String {
        let mut s = self.inserted();
        if self.rejected > 0 {
            s.push_str(&format!(
                " · 넣을 수 없는 파일 {}개는 뺐어요",
                self.rejected
            ));
        }
        if self.failed > 0 {
            s.push_str(&format!(" · {}개는 읽지 못해 넣지 않았어요", self.failed));
        }
        if self.fallback && self.images > 0 {
            s.push_str(" · ");
            s.push_str(FALLBACK_NOTICE);
        }
        s
    }

    fn inserted(&self) -> String {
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

/// 한도를 넘은 크기와 한도 (안내 줄). 크기는 올림해서 보이고, 그래도 둘이 같게 보이면 바이트로 (D43, "256KB (한도 256KB)" 막기).
fn over_limit_sizes(bytes: u64, limit: u64) -> (String, String) {
    let (a, b) = (images::human_size_ceil(bytes), images::human_size(limit));
    if a == b {
        (
            format!("{}B", group_u64(bytes)),
            format!("{}B", group_u64(limit)),
        )
    } else {
        (a, b)
    }
}

fn group_u64(n: u64) -> String {
    group(n as usize)
}

use crate::counts::group_thousands as group;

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
    /// 넣음 (`Ctrl+Z` 되돌리기). 넣지 못한 것의 수는 요약 안에.
    Inserted { summary: Summary },
    /// 넣을 것이 없음 (모두 거절). 첫 파일 이름과 이유.
    Rejected {
        count: usize,
        first: String,
        reason: Reject,
        /// 이미지 버튼에서 고른 것처럼 이미지만 기대했는가 (예전 문구).
        images_only: bool,
    },
    /// 크기 제한을 넘은 파일(FILE-4)이나, 펜스 블록 안이라 넣을 수 없는 파일(바깥 블록을 닫는 줄이 있음, D45 ⑤)이 있음.
    /// 다른 것은 넣었으면 `inserted`. [경로만 넣기] 버튼을 보인다.
    TooBig {
        files: Vec<TooBig>,
        /// 바깥 펜스 블록을 닫는 줄이 있어 넣지 않은 파일 (D45 ⑤).
        in_code: Vec<PathBuf>,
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
            Notice::Inserted { summary } => summary.message(),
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
                in_code,
                limits,
                inserted,
            } => {
                let code = match in_code.len() {
                    0 => String::new(),
                    1 => format!(
                        "코드 블록 안에는 넣을 수 없어요 · {} · 바깥 블록을 닫는 줄이 있어요",
                        files::display_name(&in_code[0])
                    ),
                    n => format!(
                        "코드 블록 안에는 넣을 수 없어요 · 파일 {n}개에 바깥 블록을 닫는 줄이 있어요"
                    ),
                };
                let mut s = if files.is_empty() {
                    code
                } else if files.len() == 1 {
                    let f = &files[0];
                    let size = match f.lines {
                        Some(n) => format!("{}줄 (한도 {}줄)", group(n), group(limits.max_lines)),
                        None => {
                            let (a, b) = over_limit_sizes(f.bytes, limits.max_bytes);
                            format!("{a} (한도 {b})")
                        }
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
                if !files.is_empty() && !in_code.is_empty() {
                    s.push_str(&format!(
                        " · 코드 블록 안이라 {}개는 넣지 않았어요",
                        in_code.len()
                    ));
                }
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
    /// 파일 내용 블록 (작업 스레드에서 만든 재료, 펜스는 넣을 자리를 보고 정함).
    Text {
        name: String,
        path: PathBuf,
        block: files::ContentBlock,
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
    /// 읽기·복사 실패 (파일마다 하나).
    errors: Vec<String>,
    /// 처리한 파일 수 (안내용).
    total: usize,
    /// 프로젝트 폴더 대신 캐시에 저장한 이유 (IMG-9).
    fallback: Option<String>,
}

type NotifyFn = Box<dyn Fn(Notice)>;
/// 조합 확정을 기다리는 동안 미룬 요청 (D45 ④).
type Queued = Box<dyn FnOnce(&ImageInput)>;

/// 작업 하나의 자리표: 넣을 자리(마크)와 요청한 때의 세대, 넣는 방식.
struct Ticket {
    /// 넣을 자리 (선택 영역이 있었으면 그 시작, 왼쪽 gravity).
    mark: gtk::TextMark,
    /// 요청한 때 선택 영역이 있었으면 그 끝 (왼쪽 gravity: 끝 자리에 친 글자는 범위 밖)과 그때 선택했던 글.
    /// 넣을 때 `mark`..여기의 글이 그 글과 같을 때만 지우고 넣는다 (D43 ⑥, D45 ②). 다르면 지우지 않고 `mark` 자리에 넣기만.
    sel_end: Option<(gtk::TextMark, String)>,
    /// 넣지 않을 항목 (끌어다 놓은·붙여 넣은 목록의 파일이 아닌 URI, D45 ⑥). 넣지 않은 수에 센다.
    skipped: Vec<String>,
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
    /// 이미지를 저장할 곳 (IMG-1·9). 열린 창에서도 설정을 따라 바뀐다 (SET-7).
    target: RefCell<images::SaveTarget>,
    state: Rc<EditState>,
    opts: Cell<FileOptions>,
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
    /// 조합 확정을 기다리는 중 ([`Self::settle_then`]). 그동안 온 붙여넣기·놓기는 `queue`에 차례로 (D45 ④).
    settling: Cell<bool>,
    queue: RefCell<std::collections::VecDeque<Queued>>,
    /// 파일 선택 창이 열려 있음 (D45 ④: 그동안 단축키·버튼 넣기 요청은 무시).
    dialog: Cell<bool>,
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
        target: images::SaveTarget,
        state: &Rc<EditState>,
        opts: FileOptions,
    ) -> Rc<Self> {
        crate::logging::log(&format!("이미지 저장 위치: {}", target.describe()));
        let this = Rc::new_cyclic(|me| Self {
            view: view.clone(),
            target: RefCell::new(target),
            state: state.clone(),
            opts: Cell::new(opts),
            notify: RefCell::new(None),
            pending: Cell::new(0),
            generation: Cell::new(0),
            hold: Cell::new(false),
            deferred: RefCell::new(Vec::new()),
            paste_flip: Cell::new(false),
            settling: Cell::new(false),
            queue: RefCell::new(std::collections::VecDeque::new()),
            dialog: Cell::new(false),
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

    /// 설정이 바뀌었다 (SET-7): 이미지 저장 위치(IMG-9), 파일 넣기 방식·한도(FILE-3·4). 진행 중인 작업은 시작할 때의 값을 쓴다.
    pub fn set_options(&self, target: images::SaveTarget, mode: InsertMode, limits: Limits) {
        crate::logging::log(&format!("이미지 저장 위치: {}", target.describe()));
        *self.target.borrow_mut() = target;
        let o = self.opts.get();
        self.opts.set(FileOptions { mode, limits, ..o });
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

    /// 한글 조합 중이면 먼저 확정한 뒤 `then`을 부른다 (D43 ③·⑪, [`super::behavior::settle_preedit`]).
    /// 조합 중이 아니면 바로 부른다. 넣을 자리(자리표)는 `then` 안에서 정한다: 늦게(비동기로) 오는 확정도 자리 앞에 들어가게.
    /// 기다리는 동안은 진행 중 작업으로 센다 (닫기가 기다림, D33). 그사이 문서가 통째로 바뀌면 조합 문자열을 직접 넣지 않는다.
    /// 이미 확정을 기다리는 중이면 `then`은 그 뒤에 차례대로 부른다 (붙여넣기·놓기를 잇기, D45 ④).
    pub fn settle_then(&self, why: &str, then: impl FnOnce(&ImageInput) + 'static) {
        self.pending.set(self.pending.get() + 1);
        if self.settling.get() {
            crate::logging::log(&format!("조합 확정을 기다리는 중: {why} 요청은 그 뒤에"));
            self.queue.borrow_mut().push_back(Box::new(then));
            return;
        }
        self.settling.set(true);
        let generation = self.generation.get();
        let (wv, wt) = (self.me.clone(), self.me.clone());
        super::behavior::settle_preedit(
            &self.view,
            &self.state,
            why,
            move || {
                wv.upgrade()
                    .is_some_and(|t| t.generation.get() == generation)
            },
            move || {
                let Some(this) = wt.upgrade() else { return };
                this.settling.set(false);
                this.pending.set(this.pending.get().saturating_sub(1));
                then(&this);
                loop {
                    let next = this.queue.borrow_mut().pop_front();
                    let Some(f) = next else { break };
                    this.pending.set(this.pending.get().saturating_sub(1));
                    f(&this);
                }
            },
        );
    }

    /// 조합 확정을 기다리는 중.
    pub fn settling(&self) -> bool {
        self.settling.get()
    }

    /// 단축키·버튼의 새 넣기 요청을 받지 않을 때: 조합 확정을 기다리는 중이거나 파일 선택 창이 열려 있음 (D45 ④).
    pub fn request_busy(&self) -> bool {
        self.settling.get() || self.dialog.get()
    }

    /// 자리표를 만든다 (`it` 자리, 없으면 커서 자리: 선택 영역이 있으면 그 영역). 조합은 [`Self::settle_then`]으로 먼저 확정해 둔다.
    /// `count`면 바로 진행 중으로 센다.
    fn ticket(&self, it: Option<gtk::TextIter>, count: bool, flip: bool) -> Ticket {
        let b = self.view.buffer();
        let (it, sel_end) = match it {
            Some(it) => (it, None),
            None => match b.selection_bounds() {
                Some((s, e)) => {
                    let text = b.text(&s, &e, true).to_string();
                    (s, Some((b.create_mark(None, &e, true), text)))
                }
                None => (b.iter_at_mark(&b.get_insert()), None),
            },
        };
        if count {
            self.pending.set(self.pending.get() + 1);
        }
        Ticket {
            mark: b.create_mark(None, &it, true),
            sel_end,
            skipped: Vec::new(),
            generation: self.generation.get(),
            counted: count,
            mode: self.opts.get().mode.flipped(flip),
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
        let b = self.view.buffer();
        b.delete_mark(&t.mark);
        if let Some((m, _)) = t.sel_end.take() {
            b.delete_mark(&m);
        }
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
            self.settle_then("넣기", move |this| {
                let t = this.ticket(None, true, flip);
                let w = this.me.clone();
                glib::MainContext::default().spawn_local(async move {
                    let r = cb
                        .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
                        .await;
                    let Some(this) = w.upgrade() else { return };
                    let (files, remote) = r
                        .ok()
                        .and_then(|v| v.get::<gdk::FileList>().ok())
                        .map(|l| split_files(&l))
                        .unwrap_or_default();
                    let mut t = t;
                    t.skipped = remote;
                    if files.is_empty() {
                        // 로컬 파일이 없음(원격 URI 등): 글자가 있으면 글자를 붙여 넣는다 (GTK 기본 동작과 같게).
                        // 그사이 패널이 열렸거나 문서가 통째로 바뀌었으면 넣지 않는다 (D33).
                        if has_text && !this.hold.get() && !this.stale(&t) {
                            let b = this.view.buffer();
                            let at = b.iter_at_mark(&t.mark);
                            match t
                                .sel_end
                                .as_ref()
                                .map(|(m, text)| (b.iter_at_mark(m), text))
                            {
                                // 선택 영역이 그대로면 GTK 기본 붙여넣기처럼 선택을 바꾼다 (D45 ②).
                                Some((e, text))
                                    if e.offset() > at.offset()
                                        && b.text(&at, &e, true) == *text =>
                                {
                                    b.select_range(&at, &e);
                                    b.paste_clipboard(&cb, None, true);
                                }
                                _ => b.paste_clipboard(&cb, Some(&at), true),
                            }
                        } else {
                            crate::logging::log("붙여넣기: 넣을 로컬 파일이 없음");
                        }
                        this.abandon(t);
                        return;
                    }
                    this.run(Job::Files(files), t);
                });
            });
            return true;
        }
        if has_text || !has_image {
            return false;
        }
        self.settle_then("넣기", move |this| {
            let t = this.ticket(None, true, false);
            let w = this.me.clone();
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
        });
        true
    }

    /// 끌어다 놓기 (IMG-3, FILE-1): 파일 목록·그림. 놓은 자리에 넣는다. `Shift`를 누르고 놓으면 반대 방식.
    /// 로컬 파일이 하나도 없는 파일 목록(http 링크 등)은 받지 않고 기본 동작(글자 놓기)으로 넘긴다 (D43 ⑧):
    /// 끌어 오는 동안 값을 미리 읽어(preload) 보고 [`gtk::DropTarget::reject`]하면 편집 영역의 글자 놓기가 받는다.
    fn attach_drop(&self) {
        let dt = gtk::DropTarget::new(glib::Type::INVALID, gdk::DragAction::COPY);
        dt.set_types(&[gdk::FileList::static_type(), gdk::Texture::static_type()]);
        dt.set_propagation_phase(gtk::PropagationPhase::Capture);
        dt.set_preload(true);
        dt.connect_value_notify(|dt| {
            let Some(v) = dt.value() else { return };
            if let Ok(list) = v.get::<gdk::FileList>()
                && local_files(&list).is_none()
            {
                crate::logging::log("끌어다 놓기: 로컬 파일이 없는 파일 목록 → 기본 동작");
                dt.reject();
            }
        });
        let w = self.me.clone();
        dt.connect_drop(move |_, value, x, y| {
            let Some(this) = w.upgrade() else {
                return false;
            };
            if !this.view.is_editable() {
                return false;
            }
            let v = &this.view;
            let files = match value.get::<gdk::FileList>() {
                Ok(list) => match local_files(&list) {
                    Some(f) => Some((f, split_files(&list).1)),
                    // 미리 읽기가 끝나기 전에 놓은 경우: 받지 않는다. 이때는 글자 놓기로 넘기지 못하고 놓기가 실패로 끝난다
                    // (`drop`이 불린 뒤라 reject로 넘길 수 없음). 끌어 오는 동안 읽기가 끝나므로 드묾.
                    None => return false,
                },
                Err(_) => None,
            };
            let job = match files {
                Some((files, remote)) => {
                    let flip = shift_held(v);
                    crate::logging::log(&format!(
                        "끌어다 놓기: 파일 {}개{}{}",
                        files.len(),
                        if remote.is_empty() {
                            String::new()
                        } else {
                            format!(", 파일이 아닌 항목 {}개", remote.len())
                        },
                        if flip { " (Shift)" } else { "" }
                    ));
                    (Job::Files(files), flip, remote)
                }
                None => match value.get::<gdk::Texture>() {
                    Ok(tex) => {
                        crate::logging::log("끌어다 놓기: 그림");
                        (Job::Texture(tex), false, Vec::new())
                    }
                    Err(_) => return false,
                },
            };
            // 조합 중이면 먼저 확정한다 (D43 ③·⑪). 놓은 자리는 그 뒤에 좌표로 정한다.
            this.settle_then("넣기", move |this| {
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
                let (job, flip, remote) = job;
                let mut t = this.ticket(Some(it), true, flip);
                t.skipped = remote;
                this.run(job, t);
            });
            true
        });
        self.view.add_controller(dt);
    }

    /// 파일 선택 창 → 고른 파일을 넣는다. 이미지 버튼(IMG-4)은 이미지 필터, 파일 넣기(FILE-1)는 모든 파일.
    /// `flip`: 반대 방식으로 넣기 (Shift + 버튼·단축키). 조합은 부르는 쪽이 [`Self::settle_then`]으로 먼저 확정한다.
    pub fn choose_files(&self, parent: &gtk::Window, kind: Chooser, flip: bool) {
        if !self.view.is_editable() {
            return;
        }
        let d = gtk::FileDialog::builder()
            .title(match kind {
                Chooser::Images => "이미지 삽입",
                Chooser::Files => "파일 삽입",
            })
            .modal(true)
            .accept_label("삽입")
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
        self.dialog.set(true);
        glib::MainContext::default().spawn_local(async move {
            let r = d.open_multiple_future(Some(&parent)).await;
            let Some(this) = w.upgrade() else { return };
            this.dialog.set(false);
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
        self.settle_then("넣기", move |this| {
            let mut t = this.ticket(None, true, false);
            t.mode = InsertMode::Path;
            this.run(Job::Files(files), t);
        });
    }

    /// 무거운 일을 메인 스레드 밖에서 하고, 끝나면 자리표 자리에 넣는다.
    fn run(&self, job: Job, mut t: Ticket) {
        let target = self.target.borrow().clone();
        if matches!(job, Job::Texture(_))
            && target.cache.is_none()
            && target.project_dir().is_none()
        {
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
        let opts = FileOptions {
            mode: t.mode,
            ..self.opts.get()
        };
        let w = self.me.clone();
        glib::MainContext::default().spawn_local(async move {
            let started = std::time::Instant::now();
            let r = gio::spawn_blocking(move || do_job(&target, job, opts))
                .await
                .unwrap_or_else(|_| JobResult {
                    items: Vec::new(),
                    rejected: Vec::new(),
                    too_big: Vec::new(),
                    errors: vec!["작업 중 패닉".into()],
                    total: 0,
                    fallback: None,
                });
            let Some(this) = w.upgrade() else { return };
            crate::logging::log(&format!(
                "첨부 작업 {:.1}ms: 조각 {}개, 거절 {:?}, 너무 큼 {}개, 실패 {:?}",
                started.elapsed().as_secs_f64() * 1000.0,
                r.items.len(),
                r.rejected,
                r.too_big.len(),
                r.errors
            ));
            this.finish(r, t);
        });
    }

    /// 작업이 끝났다: 패널이 열려 있으면 쌓아 두고, 아니면 넣는다.
    fn finish(&self, mut r: JobResult, mut t: Ticket) {
        self.uncount(&mut t);
        // 파일이 아닌 URI는 넣지 않은 수에 센다 (D45 ⑥).
        r.rejected
            .extend(t.skipped.drain(..).map(|u| (u, Reject::NotRegular)));
        if self.hold.get() {
            crate::logging::log("기록 패널이 열려 있어 이미지 링크는 패널을 닫을 때 넣음");
            self.deferred.borrow_mut().push((r, t));
            return;
        }
        self.apply(r, t);
    }

    fn apply(&self, mut r: JobResult, t: Ticket) {
        let limits = self.opts.get().limits;
        if r.items.is_empty() {
            let images_only = t.images_only;
            self.abandon(t);
            let n = if !r.errors.is_empty() {
                Notice::Failed(r.errors.swap_remove(0))
            } else if !r.too_big.is_empty() {
                Notice::TooBig {
                    files: r.too_big,
                    in_code: Vec::new(),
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
        let mut at = b.iter_at_mark(&t.mark);
        // 넣는 블록이 시작하는 줄에서 펜스 코드 블록 안인가 (D43 ⑦). 커서 앞에 글자가 있으면 블록은 다음 줄에서 시작한다.
        // (선택 영역은 넣을 자리 뒤라 지워도 이 값은 같다.)
        let outer = {
            let mut ls = at;
            ls.set_line_offset(0);
            let before = b.text(&ls, &at, true);
            let mut upto = b.text(&b.start_iter(), &ls, true).to_string();
            if !before.trim().is_empty() {
                upto.push_str(&before);
                upto.push('\n');
            }
            crate::markdown::open_fence(&upto)
        };
        // 바깥 블록을 닫는 줄이 있는 내용은 넣지 않는다 (D45 ⑤): 안내 + [경로만 넣기].
        let mut in_code = Vec::new();
        if let Some((c, n)) = outer {
            r.items.retain(|i| match i {
                Item::Text { path, block, .. } if block.closes_outer(c, n) => {
                    in_code.push(path.clone());
                    false
                }
                _ => true,
            });
        }
        if !in_code.is_empty() {
            crate::logging::log(&format!(
                "코드 블록 안: 바깥 블록을 닫는 줄이 있어 넣지 않음 {in_code:?}"
            ));
        }
        if r.items.is_empty() {
            self.abandon(t);
            self.notify(Notice::TooBig {
                files: r.too_big,
                in_code,
                limits,
                inserted: None,
            });
            return;
        }
        let outer = outer.map(|(c, _)| c);
        // 선택했던 글이 그대로일 때만 바꾼다 (D45 ②): 작업하는 사이 그 범위를 고쳤으면 지우지 않고 자리에 넣기만.
        let sel_end = t.sel_end.as_ref().and_then(|(m, text)| {
            let e = b.iter_at_mark(m);
            if e.offset() > at.offset() && b.text(&at, &e, true) == *text {
                Some(e)
            } else {
                crate::logging::log("선택했던 글이 바뀌어 선택을 지우지 않고 넣음");
                None
            }
        });
        self.abandon(t);
        // 사용자 동작 하나 → Ctrl+Z 한 번에 넣은 것 전체(바꾼 선택 영역 포함)가 되돌아간다 (IMG-6, FILE-5, D43 ⑥).
        // GTK 실행 취소 기록은 바로 뒤에 친 글자를 앞 넣기와 합친다 (그러면 Ctrl+Z가 넣은 것과 친 글자를 같이 지운다).
        // 넣기 + 지우기 두 동작으로 묶어 합쳐지지 않는 묶음으로 만든다: 공백 하나를 더 넣었다가 지운다.
        // 입력기 확정으로 세지 않게 표시한다 (EXIT-9 확정 판정, behavior::EditState::commits).
        self.state.programmatic.set(true);
        b.begin_user_action();
        let replaced = match sel_end {
            Some(mut e) if e.offset() > at.offset() => {
                b.delete(&mut at, &mut e);
                true
            }
            _ => false,
        };
        let mut ls = at;
        ls.set_line_offset(0);
        let mut le = at;
        if !le.ends_line() {
            le.forward_to_line_end();
        }
        let before = b.text(&ls, &at, true);
        let after = b.text(&at, &le, true);
        let full = b.text(&b.start_iter(), &b.end_iter(), true);
        let mut next_image = images::next_number(&full);
        let mut summary = Summary {
            rejected: r.rejected.len(),
            failed: r.errors.len(),
            fallback: r.fallback.is_some(),
            ..Default::default()
        };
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
                    ..
                } => {
                    pieces.push(Piece::Block(block.render(outer)));
                    summary.texts.push((name.clone(), *lines, *bytes));
                }
                Item::PathRef(p) => {
                    pieces.push(Piece::Path(files::at_ref(&p.to_string_lossy())));
                    summary.paths.push(files::display_name(p));
                }
            }
        }
        if summary.images != 1 || !summary.texts.is_empty() || !summary.paths.is_empty() {
            summary.image_size = None;
        }
        let eol = if self.opts.get().crlf { "\r\n" } else { "\n" };
        let (text, cursor) = files::compose(&before, &after, &pieces, eol);
        let start_off = at.offset();
        b.insert(&mut at, &format!("{text} "));
        let mut sp = at;
        sp.backward_char();
        b.delete(&mut sp, &mut at);
        b.end_user_action();
        self.state.programmatic.set(false);
        b.place_cursor(&b.iter_at_offset(start_off + cursor as i32));
        self.view.scroll_mark_onscreen(&b.get_insert());
        if replaced {
            crate::logging::log("선택 영역을 넣은 것으로 바꿈");
        }
        if outer.is_some() && !summary.texts.is_empty() {
            crate::logging::log(&format!("코드 블록 안에 넣음: 바깥 펜스 {outer:?}"));
        }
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
        let n = if r.too_big.is_empty() && in_code.is_empty() {
            Notice::Inserted { summary }
        } else {
            Notice::TooBig {
                files: r.too_big,
                in_code,
                limits,
                inserted: Some(summary),
            }
        };
        self.notify(n);
    }
}

/// 파일 목록 중 로컬 경로. 하나도 없으면 `None` (원격 URI만: 기본 동작으로 넘긴다, D43 ⑧).
fn local_files(list: &gdk::FileList) -> Option<Vec<PathBuf>> {
    local_paths(list.files().iter().map(|f| f.path()))
}

/// 파일 목록을 (로컬 경로, 로컬이 아닌 항목의 URI)로 나눈다 (D45 ⑥: 뒤의 것은 넣지 않은 수에 셈).
fn split_files(list: &gdk::FileList) -> (Vec<PathBuf>, Vec<String>) {
    let mut local = Vec::new();
    let mut remote = Vec::new();
    for f in list.files() {
        match f.path() {
            Some(p) => local.push(p),
            None => remote.push(f.uri().to_string()),
        }
    }
    (local, remote)
}

fn local_paths(paths: impl IntoIterator<Item = Option<PathBuf>>) -> Option<Vec<PathBuf>> {
    let v: Vec<PathBuf> = paths.into_iter().flatten().collect();
    (!v.is_empty()).then_some(v)
}

/// 파일 하나를 가른다 (작업 스레드).
fn do_file(dir: &images::SaveTarget, f: &Path, opts: FileOptions, out: &mut JobResult) {
    let name = files::display_name(f);
    if opts.mode == InsertMode::Path {
        do_path(dir, f, name, out);
        return;
    }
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
            out.errors.push(format!("{name}: {e}"));
            return;
        }
    };
    match images::sniff_open(&mut h) {
        Ok(Some(fmt)) => {
            copy_image(dir, &mut h, fmt, out);
            return;
        }
        Ok(None) => {}
        Err(e) => {
            out.errors.push(format!("{name}: {e}"));
            return;
        }
    }
    if let Err(e) = std::io::Seek::rewind(&mut h) {
        out.errors.push(format!("{name}: {e}"));
        return;
    }
    let eol = if opts.crlf { "\r\n" } else { "\n" };
    match files::read_open(&mut h, opts.limits) {
        Ok(t) => out.items.push(Item::Text {
            name,
            path: f.to_path_buf(),
            block: files::ContentBlock::new(f, &t.text, eol),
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
        Err(ReadError::Io(e)) => out.errors.push(format!("{name}: {e}")),
    }
}

/// 경로만 넣기 (D43 ⑤): 내용은 열지 않는다. 메타데이터(링크는 따라감)로 일반 파일인지만 본다.
/// 이미지(§4.9, 넣는 방식과 상관없음)인지는 열 수 있을 때만 머리를 보고, 못 열거나 못 읽으면 그냥 경로로 넣는다.
fn do_path(dir: &images::SaveTarget, f: &Path, name: String, out: &mut JobResult) {
    match std::fs::metadata(f) {
        Ok(m) if m.is_file() => {}
        Ok(_) => {
            out.rejected.push((name, Reject::NotRegular));
            return;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            out.rejected.push((name, Reject::NotRegular));
            return;
        }
        Err(e) => {
            out.errors.push(format!("{name}: {e}"));
            return;
        }
    }
    if let Ok(mut h) = images::open_regular(f)
        && let Ok(Some(fmt)) = images::sniff_open(&mut h)
    {
        copy_image(dir, &mut h, fmt, out);
        return;
    }
    out.items.push(Item::PathRef(f.to_path_buf()));
}

/// 이미지 파일을 이미지 폴더로 복사한다 (§4.9).
fn copy_image(
    target: &images::SaveTarget,
    h: &mut std::fs::File,
    fmt: images::Format,
    out: &mut JobResult,
) {
    match target.save(|dir| images::copy_open_to(dir, h, fmt)) {
        Ok(images::Saved {
            value: (path, bytes),
            fallback,
        }) => {
            if fallback.is_some() {
                out.fallback = fallback;
            }
            let size = super::image_decode::dimensions(&path);
            out.items.push(Item::Image { path, size, bytes });
        }
        Err(e) => out.errors.push(e.to_string()),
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
fn do_job(dir: &images::SaveTarget, job: Job, opts: FileOptions) -> JobResult {
    test_delay();
    let mut out = JobResult {
        items: Vec::new(),
        rejected: Vec::new(),
        too_big: Vec::new(),
        errors: Vec::new(),
        total: 0,
        fallback: None,
    };
    match job {
        Job::Texture(t) => {
            out.total = 1;
            let png = t.save_to_png_bytes();
            match dir.save(|d| images::save_png_to(d, &png)) {
                Ok(images::Saved {
                    value: path,
                    fallback,
                }) => {
                    out.fallback = fallback;
                    out.items.push(Item::Image {
                        path,
                        size: Some((t.width() as u32, t.height() as u32)),
                        bytes: png.len() as u64,
                    });
                }
                Err(e) => out.errors.push(e.to_string()),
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
    fn too_big_sizes_never_look_equal() {
        // 한도를 1바이트 넘어도 "256KB (한도 256KB)"가 아니다 (D43): 크기는 올림.
        let big = |bytes, max_bytes| {
            Notice::TooBig {
                files: vec![TooBig {
                    path: "/w/a.log".into(),
                    bytes,
                    lines: None,
                }],
                in_code: Vec::new(),
                limits: Limits {
                    max_bytes,
                    max_lines: 5000,
                },
                inserted: None,
            }
            .message()
        };
        assert_eq!(
            big(262_145, 262_144),
            "너무 커요 · a.log · 257KB (한도 256KB)"
        );
        // 한도가 반올림으로 올라가 올린 크기와 같게 보이면 바이트로.
        assert_eq!(
            big(1_601, 1_600),
            "너무 커요 · a.log · 1,601B (한도 1,600B)"
        );
        assert_eq!(
            big(1_048_577, 1_048_576),
            "너무 커요 · a.log · 1.1MB (한도 1.0MB)"
        );
        for limit in [1024u64, 1_600, 262_144, 1_000_000, 1_048_576, 16 << 20] {
            for over in [1u64, 2, 100, 1023] {
                let (a, b) = over_limit_sizes(limit + over, limit);
                assert_ne!(a, b, "{limit} + {over}");
            }
        }
    }

    #[test]
    fn drop_without_local_files_falls_through() {
        // 원격 URI만 있는 목록(http 등)은 `None`: 받지 않고 기본 동작(글자)으로 넘긴다 (D43 ⑧).
        assert_eq!(local_paths([None, None]), None);
        assert_eq!(local_paths(std::iter::empty()), None);
        assert_eq!(
            local_paths([None, Some(PathBuf::from("/a")), Some(PathBuf::from("/b"))]),
            Some(vec![PathBuf::from("/a"), PathBuf::from("/b")])
        );
        // GIO가 http URI에서 로컬 경로를 내지 않는지 (DropTarget이 받는 GdkFileList와 같은 GFile).
        let list = gdk::FileList::from_array(&[
            gio::File::for_uri("http://example.com/a.txt"),
            gio::File::for_uri("https://example.com/b.png"),
        ]);
        assert_eq!(local_files(&list), None);
        let list = gdk::FileList::from_array(&[
            gio::File::for_uri("http://example.com/a.txt"),
            gio::File::for_path("/tmp/x.txt"),
        ]);
        assert_eq!(local_files(&list), Some(vec![PathBuf::from("/tmp/x.txt")]));
        // 섞인 목록: 파일이 아닌 항목은 넣지 않은 수로 센다 (D45 ⑥).
        let (local, remote) = split_files(&list);
        assert_eq!(local, vec![PathBuf::from("/tmp/x.txt")]);
        assert_eq!(remote, vec!["http://example.com/a.txt".to_string()]);
    }

    #[test]
    fn path_mode_does_not_need_read_access() {
        // 경로만 넣기 (D43 ⑤): 읽을 수 없는 파일도 메타데이터만으로 경로를 넣는다. FIFO·폴더는 여전히 거절.
        let d = std::env::temp_dir().join(format!("lmp-ii-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let secret = d.join("secret.txt");
        std::fs::write(&secret, "x").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).unwrap();
        let link = d.join("link.txt");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        let fifo = d.join("fifo");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        // SAFETY: 경로 문자열은 NUL로 끝나는 유효한 C 문자열.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let opts = FileOptions {
            mode: InsertMode::Path,
            limits: Limits::default(),
            crlf: false,
        };
        let r = do_job(
            &images::SaveTarget::default(),
            Job::Files(vec![
                secret.clone(),
                link.clone(),
                fifo,
                d.clone(),
                d.join("none"),
            ]),
            opts,
        );
        let paths: Vec<_> = r
            .items
            .iter()
            .map(|i| match i {
                Item::PathRef(p) => p.clone(),
                _ => panic!("경로가 아닌 조각"),
            })
            .collect();
        assert_eq!(paths, vec![secret.clone(), link]);
        assert_eq!(r.rejected.len(), 3);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        // 내용 넣기에서 읽지 못하면 실패로 센다 (root는 권한과 상관없이 읽으므로 root가 아닐 때만).
        // SAFETY: geteuid는 부작용이 없다.
        if unsafe { libc::geteuid() } != 0 {
            let r = do_job(
                &images::SaveTarget::default(),
                Job::Files(vec![secret.clone()]),
                FileOptions {
                    mode: InsertMode::Content,
                    ..opts
                },
            );
            assert_eq!(r.errors.len(), 1);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn messages() {
        let m = Notice::Inserted {
            summary: img(1, Some((390, 844)), 96 * 1024),
        }
        .message();
        assert_eq!(m, "이미지를 저장하고 링크를 넣었어요 · 390×844 · 96KB");
        // IMG-9: 프로젝트 폴더에 쓸 수 없어 캐시에 저장.
        let m = Notice::Inserted {
            summary: Summary {
                fallback: true,
                ..img(1, Some((10, 10)), 100)
            },
        }
        .message();
        assert_eq!(
            m,
            "이미지를 저장하고 링크를 넣었어요 · 10×10 · 100B · 프로젝트 폴더에 쓸 수 없어 캐시 폴더에 저장했어요"
        );
        let m = Notice::Inserted {
            summary: Summary {
                rejected: 1,
                ..img(2, None, 2048)
            },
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
            in_code: Vec::new(),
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
            in_code: Vec::new(),
            limits: Limits::default(),
            inserted: Some(text.clone()),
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
        // 일부만 실패 (D43 ⑧): 요약 뒤에 실패 수.
        let partial = Summary {
            failed: 1,
            ..text.clone()
        };
        assert_eq!(
            partial.message(),
            "파일 내용을 넣었어요 · main.rs · 1,234줄 · 3KB · 1개는 읽지 못해 넣지 않았어요"
        );
        let partial = Summary {
            rejected: 2,
            failed: 1,
            ..img(1, None, 2048)
        };
        assert_eq!(
            partial.message(),
            "이미지를 저장하고 링크를 넣었어요 · 2KB · 넣을 수 없는 파일 2개는 뺐어요 · 1개는 읽지 못해 넣지 않았어요"
        );
        // 너무 큰 파일과 함께여도 실패 수가 보인다.
        let big = Notice::TooBig {
            files: vec![TooBig {
                path: "/w/l.txt".into(),
                bytes: 10,
                lines: Some(6000),
            }],
            in_code: Vec::new(),
            limits: Limits::default(),
            inserted: Some(Summary {
                failed: 1,
                ..text.clone()
            }),
        };
        assert!(
            big.message()
                .ends_with("· 3KB · 1개는 읽지 못해 넣지 않았어요")
        );
        // 펜스 블록 안이라 넣지 않음 (D45 ⑤).
        let code = |in_code: Vec<PathBuf>, files: Vec<TooBig>| {
            Notice::TooBig {
                files,
                in_code,
                limits: Limits::default(),
                inserted: None,
            }
            .message()
        };
        assert_eq!(
            code(vec!["/w/README.md".into()], vec![]),
            "코드 블록 안에는 넣을 수 없어요 · README.md · 바깥 블록을 닫는 줄이 있어요"
        );
        assert_eq!(
            code(vec!["/w/a.md".into(), "/w/b.md".into()], vec![]),
            "코드 블록 안에는 넣을 수 없어요 · 파일 2개에 바깥 블록을 닫는 줄이 있어요"
        );
        assert_eq!(
            code(
                vec!["/w/a.md".into()],
                vec![TooBig {
                    path: "/w/big.log".into(),
                    bytes: 300 * 1024,
                    lines: None,
                }]
            ),
            "너무 커요 · big.log · 300KB (한도 256KB) · 코드 블록 안이라 1개는 넣지 않았어요"
        );
        assert_eq!(group(1_234_567), "1,234,567");
        assert_eq!(group(12), "12");
    }
}
