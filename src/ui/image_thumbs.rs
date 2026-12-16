//! 이미지 썸네일 (MD-12, IMG-5): 블록 대체(docs/DEV.md 9절)의 이미지 종류.
//!
//! - 상태: 경로마다 `Pending`(디코딩 대기·중) / `Ready`(텍스처) / `Missing`(없거나 못 읽음).
//!   처음 물어볼 때 대기열에 넣고, 첫 프레임을 그린 뒤([`ImageThumbs::start`]) 하나씩 `gio::spawn_blocking`으로
//!   메인 스레드 밖에서 디코딩한다 (NFR-2·NFR-3). 화면에 보이는 것은 [`ImageThumbs::promote`]로 먼저 한다.
//!   끝나면 `on_ready(경로)`로 알린다 → 라이브 프리뷰가 그 이미지 줄만 다시 칠한다.
//! - 표시물 [`ImageBlock`]: 썸네일(최대 높이 [`THUMB_MAX_H`] + 테두리 1px, 비율 유지, 모서리 6px)과 오른쪽 아래
//!   설명 "이미지 1 · 1280×720" (시안 ImagePaste). 누르면 그 줄 처음으로 커서 (MD-R6).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gdk, gio, glib, graphene, gsk, pango};

use crate::preview::ImageRef;

use super::blocks::{BlockColors, BlockView, FontBase};

/// 썸네일 그림 최대 높이 px (테두리 1px씩 더해 110px, §4.7 "약 110px").
pub const THUMB_MAX_H: u32 = 108;
/// "이미지를 찾을 수 없음" 줄에 더하는 아래 여백 px (그 자리에 안내를 쓴다).
pub const NOTE_H: i32 = 18;
pub const MISSING_TEXT: &str = "이미지를 찾을 수 없음";
/// 없던 파일을 다시 확인하는 간격.
const MISSING_RECHECK: Duration = Duration::from_secs(3);
const CAPTION_GAP: f64 = 10.0;

pub struct Thumb {
    pub texture: gdk::Texture,
    /// 원본 크기.
    pub width: u32,
    pub height: u32,
}

pub enum Status {
    Ready(Rc<Thumb>),
    Pending,
    Missing,
}

enum State {
    Pending,
    Ready(Rc<Thumb>),
    Missing(Instant),
}

type ReadyFn = Box<dyn Fn(&Path)>;
type BlockKey = (u64, Option<i32>);

pub struct ImageThumbs {
    /// 상대 경로 기준 (편집 중인 파일의 폴더, 없으면 작업 폴더).
    base: Option<PathBuf>,
    home: Option<PathBuf>,
    states: RefCell<HashMap<PathBuf, State>>,
    queue: RefCell<VecDeque<PathBuf>>,
    started: Cell<bool>,
    running: Cell<bool>,
    /// 화면 배율 (디코딩 크기).
    scale: Cell<i32>,
    on_ready: RefCell<Option<ReadyFn>>,
    /// (이미지 내용 값, 쓸 수 있는 너비) → 표시물.
    blocks: RefCell<HashMap<BlockKey, Rc<ImageBlock>>>,
    me: Weak<Self>,
}

impl ImageThumbs {
    pub fn new(base: Option<PathBuf>) -> Rc<Self> {
        let base = base.or_else(|| std::env::current_dir().ok());
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        Rc::new_cyclic(|me| Self {
            base,
            home,
            states: RefCell::new(HashMap::new()),
            queue: RefCell::new(VecDeque::new()),
            started: Cell::new(false),
            running: Cell::new(false),
            scale: Cell::new(1),
            on_ready: RefCell::new(None),
            blocks: RefCell::new(HashMap::new()),
            me: me.clone(),
        })
    }

    pub fn set_on_ready(&self, f: ReadyFn) {
        *self.on_ready.borrow_mut() = Some(f);
    }

    pub fn set_scale(&self, s: i32) {
        self.scale.set(s.clamp(1, 3));
    }

    /// 링크 대상 → 읽을 파일 (`http:` 등은 `None`).
    pub fn path_of(&self, url: &str) -> Option<PathBuf> {
        crate::images::local_path(url, self.base.as_deref(), self.home.as_deref())
    }

    pub fn started(&self) -> bool {
        self.started.get()
    }

    /// 첫 프레임 뒤에 부른다: 쌓아 둔 디코딩을 시작한다.
    pub fn start(&self) {
        if self.started.replace(true) {
            return;
        }
        crate::logging::log(&format!(
            "썸네일 디코딩 시작 (대기 {})",
            self.queue.borrow().len()
        ));
        self.pump();
    }

    /// 이 파일의 상태. 모르면(또는 없던 파일을 다시 볼 때가 되면) 디코딩을 예약한다.
    pub fn status(&self, path: &Path) -> Status {
        let mut states = self.states.borrow_mut();
        match states.get(path) {
            Some(State::Ready(t)) => return Status::Ready(t.clone()),
            Some(State::Pending) => return Status::Pending,
            Some(State::Missing(at)) if at.elapsed() < MISSING_RECHECK => return Status::Missing,
            Some(State::Missing(_)) => {
                // 다시 확인하는 동안에도 "찾을 수 없음"으로 둔다 (깜박이지 않게).
                states.insert(path.to_path_buf(), State::Missing(Instant::now()));
                drop(states);
                self.queue.borrow_mut().push_back(path.to_path_buf());
                self.pump();
                return Status::Missing;
            }
            None => {}
        }
        states.insert(path.to_path_buf(), State::Pending);
        drop(states);
        self.queue.borrow_mut().push_back(path.to_path_buf());
        self.pump();
        Status::Pending
    }

    /// 화면에 보이는 이미지를 대기열 맨 앞으로.
    pub fn promote(&self, path: &Path) {
        let mut q = self.queue.borrow_mut();
        if let Some(i) = q.iter().position(|p| p == path)
            && i > 0
        {
            let p = q.remove(i).expect("있는 위치");
            q.push_front(p);
        }
    }

    fn pump(&self) {
        if !self.started.get() || self.running.get() || self.queue.borrow().is_empty() {
            return;
        }
        self.running.set(true);
        let w = self.me.clone();
        glib::MainContext::default().spawn_local(async move {
            loop {
                let Some(this) = w.upgrade() else { return };
                let Some(path) = this.queue.borrow_mut().pop_front() else {
                    this.running.set(false);
                    return;
                };
                let max_h = THUMB_MAX_H * this.scale.get() as u32;
                drop(this);
                let p = path.clone();
                let t = Instant::now();
                let r = gio::spawn_blocking(move || super::image_decode::decode(&p, 4096, max_h))
                    .await
                    .unwrap_or_else(|_| Err("디코딩 중 패닉".into()));
                let Some(this) = w.upgrade() else { return };
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                let state = match r {
                    Ok(d) => {
                        crate::logging::log(&format!(
                            "썸네일: {} {}×{} {:?} ({ms:.1}ms)",
                            path.display(),
                            d.width,
                            d.height,
                            d.format
                        ));
                        State::Ready(Rc::new(Thumb {
                            texture: d.texture,
                            width: d.width,
                            height: d.height,
                        }))
                    }
                    Err(e) => {
                        crate::logging::log(&format!(
                            "썸네일 없음: {} ({e}, {ms:.1}ms)",
                            path.display()
                        ));
                        State::Missing(Instant::now())
                    }
                };
                let was_missing =
                    matches!(this.states.borrow().get(&path), Some(State::Missing(_)));
                let now_missing = matches!(state, State::Missing(_));
                this.states.borrow_mut().insert(path.clone(), state);
                // 계속 없으면 다시 칠할 것이 없다.
                if !(was_missing && now_missing)
                    && let Some(cb) = this.on_ready.borrow().as_ref()
                {
                    cb(&path);
                }
            }
        });
    }

    /// 썸네일 표시물 (준비됐을 때만). `avail`: 쓸 수 있는 너비.
    pub fn block(
        &self,
        img: &ImageRef,
        ctx: &pango::Context,
        base: &FontBase,
        avail: Option<i32>,
    ) -> Option<Rc<dyn BlockView>> {
        let path = self.path_of(&img.url)?;
        let Status::Ready(thumb) = self.status(&path) else {
            return None;
        };
        let k = (img.key, avail);
        if let Some(b) = self.blocks.borrow().get(&k)
            && Rc::ptr_eq(&b.thumb, &thumb)
        {
            return Some(b.clone());
        }
        let b = Rc::new(ImageBlock::build(thumb, &img.alt, ctx, base, avail));
        let mut m = self.blocks.borrow_mut();
        if m.len() > 256 {
            m.clear();
        }
        m.insert(k, b.clone());
        Some(b)
    }

    pub fn has_blocks(&self) -> bool {
        !self.blocks.borrow().is_empty()
    }

    /// 테마·글꼴이 바뀌면 (설명 글자 레이아웃) 다시 만든다.
    pub fn clear_blocks(&self) {
        self.blocks.borrow_mut().clear();
    }
}

/// 썸네일 + 설명.
pub struct ImageBlock {
    thumb: Rc<Thumb>,
    /// 그림 크기 (테두리 안).
    w: f64,
    h: f64,
    caption: Option<pango::Layout>,
    margin_top: f64,
    margin_bottom: f64,
}

fn small_font(base: &FontBase, px: f64) -> pango::FontDescription {
    let mut d = base.body.clone();
    // 본문 14px 기준 비율 (본문 글자 크기 설정에 따라 같이 커진다).
    let size = (d.size() as f64 * px / 14.0).round();
    let _ = base.size_px;
    if d.is_size_absolute() {
        d.set_absolute_size(size);
    } else {
        d.set_size(size as i32);
    }
    d
}

impl ImageBlock {
    fn build(
        thumb: Rc<Thumb>,
        alt: &str,
        ctx: &pango::Context,
        base: &FontBase,
        avail: Option<i32>,
    ) -> Self {
        let max_w = avail.map_or(4096, |a| (a - 2).max(16) as u32);
        let (w, h) = crate::images::thumb_size(thumb.width, thumb.height, max_w, THUMB_MAX_H);
        // 설명 (시안: 11px, 보조 색, 그림 오른쪽 아래). 자리가 없으면 그리지 않는다.
        let text = if alt.trim().is_empty() {
            format!("{}×{}", thumb.width, thumb.height)
        } else {
            format!("{} · {}×{}", alt.trim(), thumb.width, thumb.height)
        };
        let layout = pango::Layout::new(ctx);
        layout.set_font_description(Some(&small_font(base, 11.0)));
        layout.set_text(&text);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        let room = avail.map_or(f64::MAX, |a| a as f64 - (w as f64 + 2.0 + CAPTION_GAP));
        let caption = if room >= 60.0 {
            if room < f64::MAX {
                layout.set_width((room * pango::SCALE as f64) as i32);
            }
            Some(layout)
        } else {
            None
        };
        Self {
            thumb,
            w: w as f64,
            h: h as f64,
            caption,
            margin_top: 6.0,
            margin_bottom: 4.0,
        }
    }
}

impl BlockView for ImageBlock {
    fn height(&self) -> i32 {
        (self.margin_top + self.h + 2.0 + self.margin_bottom).ceil() as i32
    }

    fn draw(&self, snap: &gtk::Snapshot, x: f32, y: f32, c: &BlockColors) {
        let top = y + self.margin_top as f32;
        let outer = graphene::Rect::new(x, top, self.w as f32 + 2.0, self.h as f32 + 2.0);
        let rr = gsk::RoundedRect::from_rect(outer, 6.0);
        snap.push_rounded_clip(&rr);
        snap.append_color(&c.head_bg, &outer);
        snap.append_scaled_texture(
            &self.thumb.texture,
            gsk::ScalingFilter::Trilinear,
            &graphene::Rect::new(x + 1.0, top + 1.0, self.w as f32, self.h as f32),
        );
        snap.pop();
        snap.append_border(&rr, &[1.0; 4], &[c.border; 4]);
        if let Some(l) = &self.caption {
            let (_, logical) = l.extents();
            let ch = logical.height() as f32 / pango::SCALE as f32;
            snap.save();
            snap.translate(&graphene::Point::new(
                x + self.w as f32 + 2.0 + CAPTION_GAP as f32,
                top + self.h as f32 + 2.0 - ch,
            ));
            snap.append_layout(l, &c.muted);
            snap.restore();
        }
    }

    fn hit(&self, _x: f64, _y: f64) -> (usize, u32) {
        (0, 0)
    }

    fn line_y(&self, rel_line: usize) -> Option<i32> {
        (rel_line == 0).then_some(self.margin_top as i32)
    }
}

/// 원문 이미지 줄 아래 "이미지를 찾을 수 없음" (IMG-5). `(x, y)`는 안내 자리 왼쪽 위.
pub fn draw_missing(
    snap: &gtk::Snapshot,
    ctx: &pango::Context,
    base: &FontBase,
    x: f32,
    y: f32,
    color: &gdk::RGBA,
) {
    let l = pango::Layout::new(ctx);
    l.set_font_description(Some(&small_font(base, 11.0)));
    l.set_text(MISSING_TEXT);
    snap.save();
    snap.translate(&graphene::Point::new(x, y));
    snap.append_layout(&l, color);
    snap.restore();
}
