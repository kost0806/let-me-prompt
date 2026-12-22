//! 라이브 프리뷰 GTK 계층 (MD-*, MD-R*).
//!
//! 무엇을 어떻게 보일지는 [`crate::preview`](순수 모듈)가 정하고, 여기서는
//! 1. 버퍼가 바뀌거나 커서·선택이 움직이면 다시 칠하기를 예약하고 (유휴 시간, 그리기 전에 실행),
//! 2. 줄마다 "지금 칠해진 상태"를 기억해 **바뀐 줄만** 태그를 지웠다 다시 붙이고 (NFR-3),
//! 3. 태그로 못 하는 장식(배경·체크박스 등)을 `snapshot_layer`에 그린다.
//!
//! 버퍼 문자열은 건드리지 않는다. 태그(`invisible` 포함)만 붙였다 뗀다 (INT-5, docs/DEV.md 1번).
//! 예외는 사용자가 체크박스를 누를 때의 `[ ]`↔`[x]` 토글(MD-6)뿐이고, 이건 사용자 편집이다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gdk, glib, graphene, gsk};

use crate::markdown::FileMode;
use crate::preview::{
    Analysis, Deco, LineRender, Style, UnitKind, analyze, analyze_with_lines, fit_offset,
    lines_from_lengths, split_lines,
};
use crate::syntax::Tok;
use crate::table_edit;
use crate::theme::Palette;

use super::behavior::EditState;
use super::blocks::{Active, BlockCache, BlockColors, BlockView, CellEdit, FontBase};
use super::image_thumbs::{self, ImageThumbs};
use super::textview::LmpTextView;

/// 본문 글자 크기 (CSS 14px) 기준 비율. §4.7: 제목 1 20px, 제목 2 15.5px, 코드 12.5px, 표 13px.
const H_SCALE: [f64; 6] = [20.0 / 14.0, 15.5 / 14.0, 14.5 / 14.0, 1.0, 1.0, 1.0];
/// 기록 미리 보기(§4.7: 제목 15px · 본문 12.5px, 시안 History 제목 2·3은 13px 안팎) 제목 비율.
const H_SCALE_COMPACT: [f64; 6] = [15.0 / 12.5, 13.5 / 12.5, 13.0 / 12.5, 1.0, 1.0, 1.0];
/// 기록 미리 보기에서 빈 줄 높이 비율 (문단 사이를 좁혀 한 화면에 더 보이게, 시안 History).
const BLANK_SCALE_COMPACT: f64 = 0.45;
const CODE_SCALE: f64 = 12.5 / 14.0;
const TABLE_SCALE: f64 = super::blocks::TABLE_SCALE;
/// 편집 영역 좌우 여백 (ui/mod.rs의 set_left_margin과 같은 값). 기록 패널 미리 보기는 따로 준다.
pub const MARGIN: i32 = 20;
/// 원문 줄 배경이 글자 밖으로 나오는 폭 (시안: margin 0 -8px).
const BG_OUTSET: f32 = 8.0;
const QUOTE_STEP: i32 = 14;
const CODE_INSET: i32 = 8;
const CHECKBOX: f32 = 14.0;
/// 숨긴 기호의 글자 크기 비율 (14px × 0.02 ≈ 0.3px: 화면에서 사실상 너비 0).
const HIDDEN_SCALE: f64 = 0.02;

/// 바탕 태그 (속성 없음) 개수. 모든 줄 시작에 태그 경계가 오도록 이웃 줄과 다른 바탕 태그를 붙인다.
///
/// GTK 4.14 `GtkTextLayout`은 줄 표시를 만들 때 "직전에 계산한 스타일"을 캐시해 두고, 태그 경계를 만나기
/// 전까지 그 스타일을 쓴다. 검증 루프(wrap loop) 안에서는 이 캐시가 줄을 넘어 이어지는데, 그사이 일부 줄의
/// 표시가 다른 경로(장식을 그리려고 부르는 `iter_location` 등)로 먼저 만들어져 있으면 건너뛴 줄의 끝 스타일
/// 대신 엉뚱한 줄(예: 제목)의 스타일이 다음 줄에 새어 들어간다 (실제로 `1. 번호` 줄이 제목처럼 보였다).
/// 줄 시작마다 태그 경계가 있으면 GTK가 캐시를 버리고 다시 계산한다.
const BASE_TAGS: usize = 3;
const NO_BASE: u8 = u8::MAX;
/// 위치 맞추기 걸음(`Preview::walk`)이 한 프레임에 쓸 수 있는 시간. 넘으면 다음 프레임에 이어 간다.
const WALK_BUDGET: std::time::Duration = std::time::Duration::from_millis(24);
/// 커서를 보이게 한 뒤 스크롤 값·범위가 몇 프레임 그대로면 따라가기를 그만두는가 (`Preview::track_follow`).
const FOLLOW_STABLE: u8 = 2;
/// 따라가기 중 마지막으로 본 스크롤 값·범위(`upper`)·프레임, 그대로였던 프레임 수, 시작 시각.
type FollowTrack = (f64, f64, i64, u8, Instant);
/// 커서를 보이게 한 뒤 다시 보는 가장 긴 시간 (화면이 그보다 오래 움직여도 그만둔다).
const FOLLOW_MAX: std::time::Duration = std::time::Duration::from_millis(2500);
/// PageUp/PageDown 뒤 스크롤 애니메이션이 멈추기를 기다리는 가장 긴 시간.
const SETTLE_MAX: std::time::Duration = std::time::Duration::from_millis(600);
/// `remeasure`가 줄을 다시 칠한 뒤 이 시간 안에 온 커서 이동도 직접 보이게 한다 (GTK가 그 줄들을 유휴 시간에 다 재기 전).
const FOLLOW_AFTER_REMEASURE: std::time::Duration = std::time::Duration::from_millis(500);

/// 접은 줄 높이 캐시(`Preview::folded`)에 두는 블록 수 상한.
const FOLDED_CACHE: usize = 256;

/// 구조가 크게 바뀐 입력(펜스 열기 등) 뒤 바로 칠할 범위: 보이는 줄 위아래로 이만큼 (NFR-3).
/// 나머지는 유휴 시간에 나눠 칠한다 ([`Preview::sweep_step`]).
const NEAR_LINES: usize = 60;
/// 유휴 시간 한 번에 쓰는 최대 시간 (ms). 다음 키 입력을 이 이상 늦추지 않는다.
const SWEEP_BUDGET_MS: f64 = 4.0;
/// 화면에 보이는 줄(또는 격자 하나) 하나가 차지하는 최소 높이로 잡는 값 (px). 보이는 줄 범위의 끝을 이것으로 묶는다
/// ([`Preview::near_lines`]). 본문 줄은 약 23px, 작은 글꼴(코드·원문 표·기록 미리 보기의 빈 줄)도 10px을 넘는다.
/// 표 격자는 받침 줄부터 그리고 그 자리를 표 줄마다 행 높이만큼 나눠 잡는다 (`blocks::fold_pixels`). 행 높이는 줄마다
/// 다르고 접은 글자 높이(배율·글꼴에 따라 0~2px)만 남는 줄도 있어, 격자 하나(받침 줄 + 접힌 줄)를 한 단위로 센다
/// (D45 ①: 200행 격자를 줄로 세면 화면 안 줄을 빠뜨렸다).
/// 그보다 낮은 줄(숨긴 setext 밑줄·이미지 줄)은 한 줄씩이라 이 값이면 넉넉하다.
const MIN_LINE_PX: i32 = 8;

struct Colors {
    text: gdk::RGBA,
    accent: gdk::RGBA,
    raw_bg: gdk::RGBA,
    code_bg: gdk::RGBA,
    preedit_bg: gdk::RGBA,
    line: gdk::RGBA,
    on_accent: gdk::RGBA,
    muted: gdk::RGBA,
    /// 찾기 결과 바탕 (EDIT-9).
    find: gdk::RGBA,
    block: BlockColors,
}

fn rgba(s: &str) -> gdk::RGBA {
    gdk::RGBA::parse(s).unwrap_or(gdk::RGBA::BLACK)
}

impl Colors {
    fn new(p: &Palette) -> Self {
        Self {
            text: rgba(p.text),
            accent: rgba(p.accent),
            raw_bg: rgba(p.raw_line_bg),
            code_bg: rgba(p.code_bg),
            preedit_bg: rgba(p.preedit_bg),
            line: rgba(p.table_border),
            on_accent: rgba(p.editor_bg),
            muted: rgba(p.muted),
            find: rgba(p.find_match),
            block: BlockColors {
                text: rgba(p.text),
                border: rgba(p.table_border),
                head_bg: rgba(p.table_head_bg),
                muted: rgba(p.muted),
                code_bg: rgba(&crate::theme::code_tag_bg(p)),
                find: rgba(p.find_match),
                // 편집 영역 선택과 같은 색 (theme.rs `textview.lmp-editor > text > selection`). 캐럿은 GTK가 그리는 편집 영역
                // 캐럿처럼 글자 색 (GTK 4.14는 TextView 노드의 `caret-color`를 쓴다: 기본값 = 글자 색).
                sel: {
                    let mut c = rgba(p.accent);
                    c.set_alpha(0.25);
                    c
                },
                caret: rgba(p.text),
                preedit_bg: rgba(p.preedit_bg),
            },
        }
    }
}

/// 원문 표 줄의 칸 맞춤 여백: (시작 바이트, 끝 바이트, 늘릴 px).
type Pads = Vec<(u32, u32, i32)>;
/// 블록에 칠할 찾기 결과 ([`super::blocks::Marks`]).
type BlockMarks = Vec<(usize, Range<u32>)>;
/// 그릴 블록 (표시물, x, y, 찾기 결과, 격자 편집 상태): 코드 블록 배경을 다 칠한 뒤 그린다 (`paint`).
type BlockDraw = (
    Rc<dyn BlockView>,
    f32,
    f32,
    Option<BlockMarks>,
    Option<CellEdit>,
);

/// 격자 편집 (TBL-5, D66): 커서(선택 두 끝)가 든 표와 활성 칸. 커서가 표 안이어도 표는 격자로 남고(원문으로 바꾸지 않음),
/// 활성 칸만 원문 글자로 보인다. 버퍼 커서는 숨긴 표 줄(원문) 위에 있고, 캐럿은 격자 칸 안에 직접 그린다.
#[derive(Debug, Clone, PartialEq, Eq)]
struct GridEdit {
    /// 표 줄 범위 (버퍼 줄).
    lines: Range<usize>,
    /// 활성 칸 (표 모델 행·열, 원문 글자, 줄 기준 시작 바이트).
    active: Active,
    /// 활성 칸이 있는 버퍼 줄과 칸 안 범위 (줄 기준 바이트, `table_edit::cell_span`).
    line: usize,
    span: Range<usize>,
    /// 커서가 칸 밖(파이프·여백·구분 줄)이면 맞출 자리 (버퍼 줄, 바이트).
    snap: Option<(usize, usize)>,
}

/// 칠할 찾기 결과 (EDIT-9, [`Preview::set_find_marks`]). 위치는 문서 처음부터 센 글자 수, 앞에서부터 차례.
pub struct FindMarks {
    pub hits: Rc<Vec<Range<usize>>>,
    /// 지금 결과 (버퍼 선택이 그 결과다): 선택 색으로 보이므로 칠하지 않는다.
    pub current: Option<usize>,
}

/// 접은 줄 높이·격자 크기를 정하는 Pango 컨텍스트 상태 ([`Preview::metrics`]). 컨텍스트 `serial`은 높이와 상관없는 변경
/// (창이 뜰 때 TextView 줄 배치 컨텍스트에 CSS 글꼴이 들어가는 것 등)에도 바뀌어, 그것만 보면 시작할 때마다 격자를 다시 만들었다.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Metrics {
    font_maps: (usize, usize),
    /// 글꼴 맵의 변경 번호: 시험 글자 밖의 글꼴 구성 변경(fontconfig 다시 읽기 등)도 잡는다.
    map_serials: (u32, u32),
    round: (bool, bool),
    font: String,
    /// 본문 글꼴 메트릭 (위젯 기본 컨텍스트: 격자를 잼).
    body: [i32; 4],
    /// 시험 글자 높이·너비 (Pango 단위): 줄 배치 컨텍스트의 0.02배·원래 크기, 위젯 기본 컨텍스트의 원래 크기.
    probe: [i32; 5],
}

/// 줄 하나에 칠한 것: 순수 모듈의 결과 + GTK 계층이 잰 값 (블록 자리 높이, 원문 표 칸 여백).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Painted {
    r: LineRender,
    /// 블록 대체 받침 줄이면 잡은 높이 px (`pixels-above-lines`), 아니면 0.
    block_h: i32,
    /// 격자로 접은 표의 받침 줄 아닌 줄이면 그 행 자리 px (`pixels-above-lines`, `fold_pixels`), 아니면 0.
    fold_h: i32,
    /// 격자 받침 줄이면 표 줄마다 잡은 자리 전체 (`fold_pixels`): 이것이 바뀌면 표의 다른 줄도 한꺼번에 다시 칠한다.
    slots: Option<Rc<[i32]>>,
    /// 원문 상태 표 줄의 칸 맞춤 여백 (TBL-3): (글자 범위 시작, 끝, 글자마다 더할 px).
    pads: Pads,
    /// 이미지 줄인데 파일을 찾을 수 없음: 줄 아래에 안내를 쓴다 (IMG-5).
    note: bool,
}

/// `line` 끝(다음 줄 시작)에 바탕 태그 경계가 있다: 다음 줄이 없거나, 칠해져 있고 바탕 태그가 다르다 ([`Preview::clear_tags`]).
fn boundary_after(inner: &Inner, line: usize) -> bool {
    match inner.applied.get(line + 1) {
        None => true,
        Some(a) => a.is_some() && inner.bases.get(line + 1) != inner.bases.get(line),
    }
}

struct Inner {
    analysis: Analysis,
    /// 줄마다 지금 버퍼에 칠해져 있는 상태. `None` = 편집으로 흐트러져 다시 칠해야 함.
    applied: Vec<Option<Painted>>,
    /// 줄마다 붙인 바탕 태그 번호 (`NO_BASE` = 모름). [`BASE_TAGS`] 참고.
    bases: Vec<u8>,
    /// 지금 원문으로 보이는 줄.
    raw: Range<usize>,
    text_dirty: bool,
    /// 분석한 원문 (코드 블록 강조가 블록 글자를 읽는다, SYN-1).
    text: String,
}

pub struct Preview {
    view: gtk::TextView,
    state: Rc<EditState>,
    mode: FileMode,
    tags: HashMap<Style, gtk::TextTag>,
    base_tags: Vec<gtk::TextTag>,
    inner: RefCell<Inner>,
    colors: RefCell<Colors>,
    scheduled: Cell<bool>,
    /// insert-text/delete-range 앞에서 잰 (줄, 버퍼 줄 수).
    pending_edits: RefCell<Vec<(usize, usize)>>,
    /// 원문↔렌더링 전환 전 커서 줄의 화면 위치 (줄, 보이는 영역 위에서부터의 y).
    /// 다음 레이아웃 뒤 같은 자리로 스크롤을 맞춘다 (MD-R3: 클릭 뒤 화면이 튀지 않게).
    anchor: Cell<Option<(i32, i32)>>,
    /// 위치를 맞추기 전 위에서부터 지금 재게 할 첫 줄 (`restore_anchor`): 화면 위에서 높이가 바뀐 줄 (`remeasure`).
    walk_from: Cell<Option<i32>>,
    /// 지난 프레임에서 시간이 모자라 멈춘 걸음의 다음 시작 줄 (`walk`, 이번엔 여기서부터 이어 간다).
    walk_resume: Cell<Option<i32>>,
    /// 이 프레임(프레임 시계 번호)에는 이어 걷지 않는다 ([`Preview::walk_next_frame`]).
    walk_hold: Cell<Option<i64>>,
    /// 다시 잰 프레임에 커서가 움직였다 (키 이동): 화면 위 줄을 그 자리에 둔 다음 커서를 화면 안으로 ([`Self::reveal_cursor`]).
    follow_cursor: Cell<bool>,
    /// 커서를 보이게 한 뒤 스크롤 값·범위(`upper`)가 [`FOLLOW_STABLE`]프레임 그대로일 때까지([`FOLLOW_MAX`]까지) 프레임마다 커서가
    /// 화면 밖으로 밀렸는지 본다: (지난 프레임의 스크롤 값, upper, 프레임, 그대로인 프레임 수, 시작한 때).
    follow_track: Cell<Option<FollowTrack>>,
    /// 마지막으로 `remeasure`가 줄을 다시 칠한 때 ([`FOLLOW_AFTER_REMEASURE`]).
    remeasured_at: Cell<Option<Instant>>,
    /// 지난번 그린 뒤 온 커서 이동 키의 단위 (`move-cursor`: 커서가 이미 문서 끝이라 그대로인 Ctrl+End도 GTK는 커서로
    /// 스크롤한다). 커서 따라가기는 이 키로만 시작한다: 입력·클릭·선택 끌기·IME로 커서가 움직인 것은 GTK에 맡긴다.
    cursor_key: Cell<Option<gtk::MovementStep>>,
    /// 지난번 칠한(`render`) 뒤 커서 이동 키가 왔다: 선택을 늘리는 키(Shift+Ctrl+End)로 표들이 원문이 되면 GTK가 그 전 높이로
    /// 스크롤해 커서가 화면 밖에 남는다 ([`Self::render`]).
    keyed_render: Cell<bool>,
    /// 마지막으로 `reveal_cursor`를 부른 프레임 (프레임마다 한 번까지: 같은 프레임에서 되풀이되는 레이아웃 단계마다 부르면
    /// 창이 뜨기 전 첫 프레임에 스크롤이 수렴하지 않아 GDK가 배정을 포기하고 창이 검게 남았다).
    revealed_frame: Cell<Option<i64>>,
    /// PageUp/PageDown 뒤 GTK의 스크롤 애니메이션이 멈출 때를 기다린다: (지난 프레임의 스크롤 값, 프레임, 기다리기 시작한 때).
    settle: Cell<Option<(f64, i64, Instant)>>,
    /// 스크롤 막대에 따라가기 멈춤 처리기를 붙였다 (창이 뜰 때마다 붙지 않게).
    bar_hooked: Cell<bool>,
    /// 지난번 그린 화면의 맨 위 줄과 그 줄의 화면 위 y (`remeasure`가 글꼴 지표가 바뀐 프레임의 고정 줄로 쓴다: 그 프레임에는
    /// 우리 처리기보다 먼저 도는 GtkRoot의 레이아웃 처리기가 줄을 다시 재며 이미 화면을 밀어 놓았다).
    painted_top: Cell<Option<(i32, i32)>>,
    /// 문서 맨 위에서 위로 스크롤할 수 없어 대신 늘린 위 여백 px (결함 B2). 스크롤로 접을 수 있으면 접는다.
    top_extra: Cell<i32>,
    base_top: i32,
    /// 문서 끝에서 아래로 스크롤할 수 없어 늘린 아래 여백 px. 화면 밖으로 나가면 접는다.
    bottom_extra: Cell<i32>,
    base_bottom: i32,
    /// 여백 접기(`fold_extras`)를 유휴 시간에 하기로 예약했다.
    fold_scheduled: Cell<bool>,
    /// 블록 대체 표시물 캐시 (표 격자).
    blocks: RefCell<BlockCache>,
    /// 이미지 썸네일 (MD-12, IMG-5): 디코딩 상태와 표시물.
    images: Rc<ImageThumbs>,
    /// "이미지를 찾을 수 없음" 자리 (줄 아래 여백).
    note_tag: gtk::TextTag,
    /// 격자 편집 중 커서가 있는 숨긴 표 줄의 조합 글자 크기 태그 (D67, [`Self::place_ime_tag`]).
    ime_tag: gtk::TextTag,
    /// `ime_tag`에 넣은 글자 크기 (Pango 단위 크기, 절대 크기인가): 본문 글꼴이 바뀌면 다시 넣는다.
    ime_font: Cell<Option<(i32, bool)>>,
    /// 원문 상태 표의 칸 여백 캐시 (`Table::key` → 줄별 여백). 여백은 줄 기준 바이트라 열쇠가 줄 앞 접두까지 가려야 한다
    /// (`TableBuilder::finish`).
    raw_pads: RefCell<HashMap<u64, Rc<Vec<Pads>>>>,
    /// 높이·여백 값마다 하나씩 만드는 태그.
    height_tags: RefCell<HashMap<i32, gtk::TextTag>>,
    fold_tags: RefCell<HashMap<i32, gtk::TextTag>>,
    pad_tags: RefCell<HashMap<i32, gtk::TextTag>>,
    font_base: RefCell<Option<Rc<FontBase>>>,
    /// 블록 단위(열쇠: 표·이미지 `key`)의 줄마다 접은 높이 px ([`Self::folded_heights`]). 잰 Pango 컨텍스트가
    /// 바뀌면(배율·글꼴 설정) 다시 잰다 ([`Self::remeasure`]).
    folded: RefCell<HashMap<u64, Rc<[i32]>>>,
    /// `folded`를 잰 Pango 컨텍스트 상태 ([`Self::context_serials`]; 없음: 아직 안 잼).
    measured: RefCell<Option<([usize; 4], Metrics)>>,
    /// 레이아웃 단계에서 본 편집 영역 너비 ([`Self::remeasure`]; 0: 아직 모름).
    layout_width: Cell<i32>,
    /// 창이 뜨기 전 편집 영역 너비 짐작 ([`ViewOpts::width_hint`]; 0: 모름).
    width_hint: i32,
    /// 나머지 줄 칠하기: 다음에 볼 줄 (없으면 할 일 없음).
    sweep: Cell<Option<usize>>,
    /// 지금 훑기가 문서 맨 위(0)부터다: 끝나면 문서의 모든 블록을 한 번씩 본 것이라 캐시를 정리해도 된다.
    /// 중간(보이는 곳 아래)부터 시작한 훑기 끝에 정리하면 위쪽에 아직 있는 블록 캐시까지 버린다 (M4 리뷰 12c).
    sweep_full: Cell<bool>,
    sweep_scheduled: Cell<bool>,
    /// 마지막으로 그린 편집 영역 너비 (바뀌면 블록 크기를 다시 잰다).
    last_width: Cell<i32>,
    /// 좌우 여백 px (편집 창 [`MARGIN`], 기록 미리 보기는 더 좁게).
    margin: i32,
    /// 읽기 전용 미리 보기 (기록 패널 HIST-3): 원문 줄이 없고(모두 렌더링), 클릭으로 바꾸지 않는다.
    read_only: bool,
    /// 본문 글자 크기 비율 (기록 미리 보기 12.5/14). 블록(표) 여백 계산에 쓴다.
    font_scale: f64,
    /// 제목 크기 비율 (편집 창 [`H_SCALE`], 기록 미리 보기 [`H_SCALE_COMPACT`]).
    h_scale: [f64; 6],
    /// 기록 미리 보기: 빈 줄을 낮게 접는 태그.
    blank_tag: Option<gtk::TextTag>,
    /// 코드 블록 문법 강조 (SYN-1~4): 켜짐(설정, 열린 창에서도 바뀜 SET-7), 블록 토큰 캐시.
    syntax_on: Cell<bool>,
    syntax: RefCell<crate::syntax::Cache>,
    /// 창이 뜨기 전 첫 칠하기에서 강조할 줄 (나머지는 창이 뜬 뒤, SYN-4): 처음 보일 문서 맨 위와 커서 근처.
    /// `None` = 모든 줄.
    syntax_only: Cell<Option<[Range<usize>; 2]>>,
    /// 첫 칠하기에서 강조를 미룬 줄이 있다: 창이 뜨면 다시 훑는다.
    syntax_deferred: Cell<bool>,
    /// 찾기 결과 (EDIT-9). 찾기 상자가 닫혀 있으면 `None`.
    find: RefCell<Option<Rc<FindMarks>>>,
    /// 코드 블록 접기 기준 줄 수 (MD-14, 0 = 끔). 열린 창에서도 바뀐다 (SET-7).
    fold_code: Cell<usize>,
    /// 격자 편집 중인 표와 칸 (TBL-5). 지난번 칠하기(`render`)에서 정한 것.
    grid: RefCell<Option<GridEdit>>,
    /// 격자 칸을 눌러 끌기 시작한 원문 자리 (버퍼 줄, 바이트): 끄는 동안 그 칸 안에서 선택을 늘린다.
    drag_from: Cell<Option<(usize, usize)>>,
    me: Weak<Self>,
}

/// 읽기 전용 미리 보기 설정 ([`Preview::attach_with`]).
pub struct ViewOpts {
    pub margin: i32,
    pub read_only: bool,
    pub font_scale: f64,
    /// 제목을 작게, 빈 줄을 낮게 (기록 미리 보기, §4.7).
    pub compact: bool,
    /// 편집 중인 파일의 폴더 (이미지 상대 경로 기준, IMG-5). 기록 미리 보기는 `None`.
    pub doc_dir: Option<PathBuf>,
    /// 창이 뜨기 전 편집 영역 너비 짐작 px (0: 모름). 첫 칠하기가 이 너비로 격자를 만든다 ([`Preview::view_width`]).
    pub width_hint: i32,
    /// 내용 줄이 이보다 많은 코드 블록을 커서 밖에서 접는다 (MD-14, 설정 `fold_code_lines`). 0 = 끔.
    /// 읽기 전용 미리 보기는 접지 않는다 (펼칠 수 없으므로).
    pub fold_code: usize,
}

impl Preview {
    /// 버퍼에 처음 내용을 넣은 뒤, 다른 `insert-text` 처리기(behavior)보다 **먼저** 붙여야 한다.
    /// (리스트 이어쓰기가 insert-text 뒤에서 또 글을 넣을 때 줄 추적 순서가 맞도록.)
    /// `doc_dir`: 편집 중인 파일의 폴더 (이미지 상대 경로 기준). `width_hint`: 창이 뜨기 전 편집 영역 너비 짐작,
    /// `fold_code`: 코드 블록 접기 기준 줄 수 ([`ViewOpts`]).
    pub fn attach(
        view: &LmpTextView,
        state: &Rc<EditState>,
        mode: FileMode,
        palette: &Palette,
        doc_dir: Option<PathBuf>,
        width_hint: i32,
        fold_code: usize,
    ) -> Rc<Self> {
        Self::attach_with(
            view,
            state,
            mode,
            palette,
            ViewOpts {
                margin: MARGIN,
                read_only: false,
                font_scale: 1.0,
                compact: false,
                doc_dir,
                width_hint,
                fold_code,
            },
        )
    }

    /// 여백·읽기 전용을 정해 붙인다. 기록 패널의 미리 보기가 같은 렌더러를 읽기 전용으로 쓴다 (HIST-3).
    pub fn attach_with(
        view: &LmpTextView,
        state: &Rc<EditState>,
        mode: FileMode,
        palette: &Palette,
        opts: ViewOpts,
    ) -> Rc<Self> {
        let buffer = view.buffer();
        let base_tags = (0..BASE_TAGS)
            .map(|i| {
                let t = gtk::TextTag::new(Some(&format!("lmp-base-{i}")));
                buffer.tag_table().add(&t);
                t
            })
            .collect();
        let h_scale = if opts.compact {
            H_SCALE_COMPACT
        } else {
            H_SCALE
        };
        let tags = create_tags(&buffer, opts.margin, &h_scale);
        let blank_tag = opts.compact.then(|| {
            let t = gtk::TextTag::new(Some("lmp-blank"));
            t.set_scale(BLANK_SCALE_COMPACT);
            buffer.tag_table().add(&t);
            t
        });
        let note_tag = gtk::TextTag::new(Some("lmp-img-note"));
        note_tag.set_pixels_below_lines(image_thumbs::NOTE_H);
        buffer.tag_table().add(&note_tag);
        // 숨김 배율(×0.02)을 되돌리는 배율과 그만큼 줄인 글자 크기(`place_ime_tag`가 넣음): 줄 글자는 그대로이고 조합 글자만 작다.
        let ime_tag = gtk::TextTag::new(Some("lmp-grid-ime"));
        ime_tag.set_scale(1.0 / HIDDEN_SCALE);
        buffer.tag_table().add(&ime_tag);
        let images = ImageThumbs::new(opts.doc_dir);
        images.set_scale(view.scale_factor());
        let this = Rc::new_cyclic(|me| Self {
            view: view.clone().upcast(),
            state: state.clone(),
            mode,
            tags,
            base_tags,
            inner: RefCell::new(Inner {
                analysis: analyze("", mode),
                applied: Vec::new(),
                bases: Vec::new(),
                raw: 0..0,
                text_dirty: true,
                text: String::new(),
            }),
            colors: RefCell::new(Colors::new(palette)),
            scheduled: Cell::new(false),
            pending_edits: RefCell::new(Vec::new()),
            anchor: Cell::new(None),
            walk_from: Cell::new(None),
            walk_resume: Cell::new(None),
            walk_hold: Cell::new(None),
            follow_cursor: Cell::new(false),
            follow_track: Cell::new(None),
            remeasured_at: Cell::new(None),
            cursor_key: Cell::new(None),
            keyed_render: Cell::new(false),
            revealed_frame: Cell::new(None),
            settle: Cell::new(None),
            bar_hooked: Cell::new(false),
            painted_top: Cell::new(None),
            top_extra: Cell::new(0),
            base_top: view.top_margin(),
            bottom_extra: Cell::new(0),
            base_bottom: view.bottom_margin(),
            fold_scheduled: Cell::new(false),
            blocks: RefCell::new(BlockCache::default()),
            images: images.clone(),
            note_tag,
            ime_tag,
            ime_font: Cell::new(None),
            raw_pads: RefCell::new(HashMap::new()),
            height_tags: RefCell::new(HashMap::new()),
            fold_tags: RefCell::new(HashMap::new()),
            pad_tags: RefCell::new(HashMap::new()),
            font_base: RefCell::new(None),
            folded: RefCell::new(HashMap::new()),
            measured: RefCell::new(None),
            layout_width: Cell::new(opts.width_hint.max(0)),
            width_hint: opts.width_hint.max(0),
            sweep: Cell::new(None),
            sweep_full: Cell::new(false),
            sweep_scheduled: Cell::new(false),
            last_width: Cell::new(opts.width_hint.max(0)),
            margin: opts.margin,
            read_only: opts.read_only,
            font_scale: opts.font_scale,
            h_scale,
            blank_tag,
            syntax_on: Cell::new(crate::syntax::enabled()),
            syntax: RefCell::new(crate::syntax::Cache::default()),
            syntax_only: Cell::new(None),
            syntax_deferred: Cell::new(false),
            find: RefCell::new(None),
            fold_code: Cell::new(if opts.read_only { 0 } else { opts.fold_code }),
            grid: RefCell::new(None),
            drag_from: Cell::new(None),
            me: me.clone(),
        });
        this.set_palette(palette);
        this.connect_buffer(&buffer);
        {
            let w = Rc::downgrade(&this);
            images.set_on_ready(Box::new(move |path| {
                if let Some(p) = w.upgrade() {
                    p.refresh_image(path);
                }
            }));
        }

        {
            let w = Rc::downgrade(&this);
            this.state.ime.connect_changed(move |was, s| {
                if let Some(p) = w.upgrade() {
                    if s.is_empty() {
                        p.schedule(); // 조합이 끝났다: 미뤄 둔 다시 칠하기 (MD-R5)
                    } else if p.grid.borrow().is_some() {
                        // 격자 편집 중: 조합 글자로 칸 크기를 다시 잰다 (D67).
                        p.schedule();
                    } else if !was && p.scheduled.get() {
                        // 조합 시작인데 다시 칠하기가 밀려 있다 (예: 클릭 직후 바로 입력):
                        // 지금 칠해 커서 줄을 원문으로 만든 뒤 고정한다 (조합 중에도 이번 한 번은 칠한다).
                        // `was`가 거짓이므로 아직 조합 전으로 보고 칠한다: 커서 줄이 원문이 된다.
                        p.render_now(false);
                    }
                    p.view.queue_draw(); // 조합 글자 배경
                }
            });
        }
        {
            let w: Weak<Self> = Rc::downgrade(&this);
            view.set_painter(Box::new(move |v, layer, snap| {
                if let Some(p) = w.upgrade() {
                    p.paint(v, layer, snap);
                }
            }));
        }
        this.attach_click();
        this.attach_anchor();
        {
            let w = Rc::downgrade(&this);
            view.connect_move_cursor(move |v, step, count, extend| {
                if let Some(p) = w.upgrade() {
                    p.cursor_key.set(Some(step));
                    p.keyed_render.set(true);
                    if step == gtk::MovementStep::Words
                        && p.word_move(v.upcast_ref(), count, extend)
                    {
                        v.stop_signal_emission_by_name("move-cursor");
                    }
                }
            });
        }
        // 복사·잘라내기 (MD-14): 선택이 바뀐 뒤의 다시 칠하기가 아직이면 먼저 한다. GTK는 클립보드 글(text/plain)을 보이는
        // 글자로만 만들어(`get_visible_text`), 접은 코드 블록 가운데 줄(`invisible`)이 펼쳐지기 전이면 빠졌다
        // (`Ctrl+A` 바로 뒤 `Ctrl+C`).
        for sig in ["copy-clipboard", "cut-clipboard"] {
            let w = Rc::downgrade(&this);
            view.connect_local(sig, false, move |_| {
                if let Some(p) = w.upgrade()
                    && p.scheduled.get()
                {
                    p.render();
                }
                None
            });
        }
        {
            // 사용자가 직접 스크롤하면(휠·터치패드·스크롤 막대) 커서 따라가기를 그만둔다: 화면 밖으로 내린 것을 되돌리지 않게.
            let w = Rc::downgrade(&this);
            let sc = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
            sc.set_propagation_phase(gtk::PropagationPhase::Capture);
            sc.connect_scroll(move |_, _, _| {
                if let Some(p) = w.upgrade() {
                    p.stop_follow();
                }
                glib::Propagation::Proceed
            });
            view.add_controller(sc);
            let w = Rc::downgrade(&this);
            view.connect_map(move |v| {
                let Some(bar) = v
                    .parent()
                    .and_then(|s| s.downcast::<gtk::ScrolledWindow>().ok())
                    .map(|s| s.vscrollbar())
                else {
                    return;
                };
                let Some(p) = w.upgrade() else { return };
                if p.bar_hooked.replace(true) {
                    return;
                }
                let g = gtk::GestureClick::new();
                g.set_propagation_phase(gtk::PropagationPhase::Capture);
                let w = w.clone();
                g.connect_pressed(move |_, _, _, _| {
                    if let Some(p) = w.upgrade() {
                        p.stop_follow();
                    }
                });
                bar.add_controller(g);
            });
        }
        {
            // 첫 칠하기에서 미룬 문법 강조를 창이 뜬 뒤 유휴 시간에 (SYN-4).
            let w = Rc::downgrade(&this);
            view.connect_map(move |_| {
                if let Some(p) = w.upgrade()
                    && p.syntax_deferred.replace(false)
                {
                    p.resweep();
                }
            });
        }
        this.render();
        this
    }

    /// 원문 줄 범위에 접는 코드 블록(MD-14)이 있다: 커서 밖이면 접혀 있던 줄이 원문으로 펼쳐진다.
    fn raw_folds(analysis: &Analysis, raw: &Range<usize>) -> bool {
        analysis.units.iter().any(|u| {
            u.lines.start < raw.end && raw.start < u.lines.end && analysis.fold(u).is_some()
        })
    }

    /// 낱말 단위 커서 이동 (`Ctrl+←/→`): 접은 코드 블록(MD-14) 가운데 줄은 `invisible`이라 GTK의 이동(보이는 낱말만 셈)이
    /// 그 줄을 건너뛰어 블록 앞쪽의 숨김 줄(받침 줄)까지 갔다. 숨은 줄을 건너는 이동만 보이지 않는 글자도 세어 직접 하고
    /// `true`를 돌려준다 (그 밖에는 GTK에 맡김). 커서가 들어가면 블록은 펼쳐진다.
    fn word_move(&self, v: &gtk::TextView, count: i32, extend: bool) -> bool {
        if count == 0 {
            return false;
        }
        let b = v.buffer();
        let mut start = b.iter_at_mark(&b.get_insert());
        // Shift 없이 움직일 때 선택이 있으면 GTK처럼 방향 쪽 선택 끝에서 센다 (`gtk_text_view_move_cursor`).
        if !extend && let Some((a, z)) = b.selection_bounds() {
            start = if count < 0 { a } else { z };
        }
        let (mut seen, mut all) = (start, start);
        if count > 0 {
            seen.forward_visible_word_ends(count);
            all.forward_word_ends(count);
        } else {
            seen.backward_visible_word_starts(-count);
            all.backward_word_starts(-count);
        }
        if seen == all {
            return false;
        }
        if extend {
            b.move_mark(&b.get_insert(), &all);
        } else {
            b.place_cursor(&all);
        }
        v.scroll_mark_onscreen(&b.get_insert());
        crate::logging::log(&format!(
            "코드 접기: 낱말 이동 {}:{} → {}:{}",
            start.line(),
            start.line_offset(),
            all.line(),
            all.line_offset()
        ));
        true
    }

    /// 커서 줄 위치 고정: 프레임 시계의 레이아웃 단계에서, GTK가 창 크기를 배정하며 줄 높이를 다시 잰 **뒤**에
    /// 차이만큼 스크롤한다. 창(GtkRoot)의 레이아웃 처리기는 크기 배정이 필요할 때마다 새로 붙어 우리 것보다 뒤에 불리므로
    /// `connect_after`로 붙인다. 고정할 줄을 기억할 때 `queue_allocate`로 이번 프레임에 TextView가 크기 배정(=화면 줄 검증,
    /// `gtk_text_view_validate_onscreen`)을 받게 한다. 둘이 없으면 태그를 바꾼 뒤 GTK의 검증 유휴(idle)보다 프레임이 먼저 오는
    /// 때 바뀌기 전 줄 높이로 재서 엉뚱하게 스크롤했다 (G3, `table_click_cell` "72 → 52", docs/DEV.md 9절).
    fn attach_anchor(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.view.connect_map(move |v| {
            let Some(clock) = v.frame_clock() else { return };
            let w2 = w.clone();
            clock.connect_local("layout", true, move |_| {
                if let Some(p) = w2.upgrade() {
                    // 다시 칠했으면 위치 맞추기는 GTK가 바뀐 줄을 다시 잰 다음 레이아웃 단계에서 (`remeasure`가 요청).
                    if !p.remeasure() {
                        p.restore_anchor();
                    }
                }
                None
            });
            // 늘려 둔 여백은 화면 밖으로 나가면 접는다 (화면은 그대로).
            // 신호 안에서 바로 접지 않는다: GtkTextView는 줄 높이를 다시 재는 도중(validate_onscreen)에도
            // 스크롤 값을 바꾸는데, 그때 여백을 바꾸면 레이아웃 전체가 무효가 되어 GTK가
            // `priv->onscreen_validated` 단언으로 abort한다 (실측, F2). 그래서 다음 유휴 시간에 접는다.
            if let Some(adj) = v.vadjustment() {
                let w3 = w.clone();
                adj.connect_value_changed(move |adj| {
                    if let Some(p) = w3.upgrade() {
                        p.schedule_fold(adj);
                    }
                });
            }
        });
    }

    fn set_top_extra(&self, v: i32) {
        self.top_extra.set(v.max(0));
        self.view.set_top_margin(self.base_top + v.max(0));
    }

    fn set_bottom_extra(&self, v: i32) {
        self.bottom_extra.set(v.max(0));
        self.view.set_bottom_margin(self.base_bottom + v.max(0));
    }

    fn schedule_fold(&self, adj: &gtk::Adjustment) {
        if (self.top_extra.get() == 0 && self.bottom_extra.get() == 0) || self.fold_scheduled.get()
        {
            return;
        }
        self.fold_scheduled.set(true);
        let w = self.me.clone();
        let adj = adj.downgrade();
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let Some(p) = w.upgrade() {
                p.fold_scheduled.set(false);
                if let Some(adj) = adj.upgrade() {
                    p.fold_extras(&adj);
                }
            }
            glib::ControlFlow::Break
        });
    }

    /// 위 여백: 그만큼 아래로 스크롤해 있으면 여백을 없애고 스크롤을 같은 만큼 줄인다.
    /// 아래 여백: 화면 아래로 벗어났으면 없앤다.
    fn fold_extras(&self, adj: &gtk::Adjustment) {
        let top = self.top_extra.get();
        if top > 0 && adj.value() >= top as f64 {
            self.set_top_extra(0);
            adj.set_value(adj.value() - top as f64);
        }
        let bottom = self.bottom_extra.get();
        if bottom > 0 && adj.value() + adj.page_size() <= adj.upper() - bottom as f64 {
            self.set_bottom_extra(0);
        }
    }

    /// 커서 줄을 전환 전 화면 위치로 되돌린다 (MD-R3, 결함 B2). 스크롤로 안 되는 만큼은 여백으로:
    /// 문서 맨 위에서 위로 스크롤할 수 없으면 위 여백을 늘리고, 문서 끝에서 아래로 스크롤할 수 없으면
    /// 아래 여백을 늘린다. 반대로 움직일 때는 늘려 둔 여백부터 쓴다.
    fn restore_anchor(&self) {
        // 이번 프레임에 시간이 다 돼 멈춘 걸음은 다음 프레임에 (`walk_next_frame`).
        if let Some(f) = self.walk_hold.get() {
            if self
                .view
                .frame_clock()
                .is_some_and(|c| c.frame_counter() == f)
            {
                return;
            }
            self.walk_hold.set(None);
        }
        // 걸음 시작 줄은 들어오자마자 가져간다: 아래에서 일찍 돌아가도 묵은 값이 다음 고정에 남지 않게.
        let walk_from = self.walk_from.take();
        let resume = self.walk_resume.take();
        // 다시 칠한 뒤 GTK가 그 줄들을 아직 다 재지 않았을 동안(`FOLLOW_AFTER_REMEASURE`) 온 커서 이동 키도: GTK는 그 키의 커서
        // 스크롤을 추정 높이로 계산해(애니메이션 목표) 끝 줄이 화면 아래 5,000px에 남았다 (부하가 있을 때 배율 변경 직후 Ctrl+End).
        // 따라가기는 커서 이동 키로만 시작하고(`cursor_key`), 창이 뜨기 전에는 하지 않는다.
        let key = self.cursor_key.get();
        let recent = self
            .remeasured_at
            .get()
            .is_some_and(|t| t.elapsed() < FOLLOW_AFTER_REMEASURE);
        let mapped = self.view.is_mapped();
        let follow = (self.follow_cursor.take() || (key.is_some() && recent)) && mapped;
        if let Some((line, rel)) = self.anchor.take() {
            self.restore_line(line, rel, walk_from, resume, follow);
        }
        if !mapped || self.anchor.get().is_some() {
            return;
        }
        let Some(frame) = self.view.frame_clock().map(|c| c.frame_counter()) else {
            return;
        };
        if follow {
            if key == Some(gtk::MovementStep::Pages) {
                // PageUp/PageDown: GTK가 화면을 한 쪽 움직이는 애니메이션을 끝낸 뒤에 본다 (중간에 고치면 애니메이션과 싸웠다).
                let v = self.view.vadjustment().map_or(0.0, |a| a.value());
                self.settle.set(Some((v, frame, Instant::now())));
                return;
            }
            self.reveal_once(frame);
            self.track_follow(frame);
        } else if let Some((v0, f0, t0)) = self.settle.get() {
            let v = self.view.vadjustment().map_or(0.0, |a| a.value());
            if frame > f0 {
                if (v - v0).abs() < 0.5 || t0.elapsed() > SETTLE_MAX {
                    self.settle.set(None);
                    self.reveal_once(frame);
                    self.track_follow(frame);
                } else {
                    self.settle.set(Some((v, frame, t0)));
                }
            }
        } else if let Some((v0, u0, f0, stable, t0)) = self.follow_track.get()
            && frame > f0
        {
            if t0.elapsed() > FOLLOW_MAX {
                self.follow_track.set(None);
                return;
            }
            self.reveal_once(frame);
            let (v, u) = self.adj_state();
            let stable = if (v - v0).abs() < 0.5 && (u - u0).abs() < 0.5 {
                stable + 1
            } else {
                0
            };
            self.follow_track
                .set((stable < FOLLOW_STABLE).then_some((v, u, frame, stable, t0)));
        }
    }

    fn adj_state(&self) -> (f64, f64) {
        self.view
            .vadjustment()
            .map_or((0.0, 0.0), |a| (a.value(), a.upper()))
    }

    /// 커서를 보이게 한 뒤 화면이 멈출 때까지 따라간다: GTK가 남은 줄(원문이 된 표 행 등)을 유휴 시간에 재며 화면 고정 보정
    /// (위 여백 12px + 바뀐 높이)으로 화면을 밀면 커서가 다시 화면 밖으로 나갔다. 3프레임만 보던 빌드는 표 50개 문서에서
    /// Shift+Ctrl+End 뒤 끝 줄이 200이 아니라 392~524에 남았다 (커서가 이미 문서 끝인데 Ctrl+End면 200 → 212).
    fn track_follow(&self, frame: i64) {
        let (v, u) = self.adj_state();
        self.follow_track
            .set(Some((v, u, frame, 0, Instant::now())));
    }

    /// 프레임마다 한 번까지 [`Self::reveal_cursor`].
    fn reveal_once(&self, frame: i64) {
        if self.revealed_frame.replace(Some(frame)) != Some(frame) {
            self.reveal_cursor();
        }
    }

    /// 커서 따라가기를 그만둔다 (사용자가 직접 스크롤함).
    fn stop_follow(&self) {
        self.follow_cursor.set(false);
        self.follow_track.set(None);
        self.settle.set(None);
        self.cursor_key.set(None);
    }

    /// 화면 위에서 시작한 높이 바뀐 줄을 한 화면씩 스크롤하며 지금 재게 한다 (`start`부터 `line`이 화면에 들 때까지).
    /// 한 걸음은 한 화면을 잰다. 줄 하나가 한 화면보다 높아도(칸이 아주 길게 감긴 원문 표 행) 걸음 두 번마다 줄을 하나 이상
    /// 지나므로(아래), 걸음 수를 그 사이 줄 수의 두 배로 묶어도 늘 `line`에 닿는다. 한 프레임에 [`WALK_BUDGET`]보다 오래
    /// 걸리면 멈추고 다음 시작 줄을 돌려준다 (다음 프레임에 이어 간다: 아주 긴 문서에서 한 프레임이 수백 ms 멈췄다).
    fn walk(&self, start: i32, line: i32, adj: &gtk::Adjustment) -> Option<i32> {
        let v = &self.view;
        let buffer = v.buffer();
        let (Some(sit), Some(_)) = (buffer.iter_at_line(start), buffer.iter_at_line(line)) else {
            return None;
        };
        let t0 = Instant::now();
        let page = adj.page_size().max(1.0);
        let mut y = v.line_yrange(&sit).0 as f64;
        for _ in 0..=2 * (line - start).max(0) {
            // 스크롤 범위(upper)도 아직 안 잰 줄의 묵은 높이로 짧을 수 있다 (펼친 접은 코드 블록의 가운데 줄은 높이 0이었다,
            // MD-14): 범위에 막혀 스크롤하지 못하면 GTK가 줄을 재지 않는다. 이번 걸음만큼 넓힌다 (다음 크기 배정에서 GTK가 다시 정함).
            if adj.upper() < y + page {
                adj.set_upper(y + page);
            }
            adj.set_value(y);
            // 끝: 화면 아래 끝에 걸친 줄(이번에 잰 줄)이 `line`에 닿았다. `line`의 y로 보지 않는다: 그 위에 아직 안 잰 줄이
            // 묵은 높이로 남아 있으면 y가 작게 나온다.
            if v.line_at_y((y + page) as i32 - 1).0.line() >= line || adj.value() < y - 0.5 {
                break;
            }
            // 다음 걸음은 화면 아래 끝에 걸친 줄의 시작으로 (그 위 줄은 이번에 다 쟀다). 그 줄이 화면을 통째로 덮으면
            // (이번에 잰 줄) 그 끝으로. 걸음 두 번마다 줄을 하나 이상 지난다. 아직 안 잰 줄의 끝(추정 높이)으로는 가지 않는다:
            // 그 사이 줄을 건너뛰면 나중에 재어지며 다시 밀린다.
            // 화면 마지막 픽셀의 줄: 화면 아래 끝 y에는 높이 0인 아직 안 잰 줄이 겹쳐 있어 그 뒤 줄이 나온다.
            let (bit, _) = v.line_at_y((y + page) as i32 - 1);
            let (by, bh) = v.line_yrange(&bit);
            y = if (by as f64) > y {
                by as f64
            } else {
                (by + bh) as f64
            };
            if t0.elapsed() >= WALK_BUDGET {
                // 다음 프레임은 이번에 다 잰 줄 다음부터 (화면 아래 끝에 걸친 줄).
                let (nit, _) = v.line_at_y(y as i32);
                return Some(nit.line().clamp(start, line));
            }
        }
        None
    }

    /// 멈춘 걸음을 다음 프레임에 이어 간다: 고정할 줄·이어 갈 줄·커서 보이게를 지금 다시 걸되 이번 프레임에는 쓰지 않게
    /// 막고(`walk_hold`: 같은 프레임에서 되풀이되는 레이아웃 단계가 바로 이어 걸면 한 프레임이 그대로 길어졌다), 그린 뒤
    /// 유휴 시간에 다음 프레임의 레이아웃 단계를 요청한다. 그사이 GTK가 유휴 시간에 줄을 재며 화면을 밀어도 다음 프레임은
    /// 그리기 전에 고정 줄로 되돌린다.
    fn walk_next_frame(&self, anchor: Option<(i32, i32)>, resume: Option<i32>, follow: bool) {
        let Some(clock) = self.view.frame_clock() else {
            return;
        };
        if anchor.is_some() {
            self.anchor.set(anchor);
            self.walk_resume.set(resume);
        }
        if follow {
            self.follow_cursor.set(true);
        }
        self.walk_hold.set(Some(clock.frame_counter()));
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            clock.request_phase(gtk::gdk::FrameClockPhase::LAYOUT);
            glib::ControlFlow::Break
        });
    }

    /// 커서(insert)가 화면 밖이면 그 사이 줄을 재며 커서까지 가서 최소한으로 스크롤해 보이게 한다 (`scroll_mark_onscreen`과
    /// 같은 자리). 접은 줄 높이를 다시 잰 프레임에 키로 커서를 옮기면 GTK가 미뤄 둔 커서 스크롤을 아직 안 잰 줄(추정 높이)로
    /// 계산해 커서가 수천 px 밖에 남았다 (Ctrl+End). 다 재기 전에 시간이 다 되면 다음 프레임에 이어 간다.
    fn reveal_cursor(&self) {
        let v = &self.view;
        let Some(adj) = v.vadjustment() else { return };
        let buffer = v.buffer();
        let ins = buffer.iter_at_mark(&buffer.get_insert());
        let line = ins.line();
        let r = v.iter_location(&ins);
        let vis = v.visible_rect();
        let above = r.y() < vis.y();
        if !above && r.y() + r.height() <= vis.y() + vis.height() {
            return;
        }
        let (top_it, _) = v.line_at_y(vis.y());
        let from = top_it.line().min(line);
        if self.walk(from, line, &adj).is_some() {
            // 아직 다 재지 못했다: 지금까지 잰 높이로 커서를 보이게 하고 다음 프레임에 다시 본다.
            self.walk_next_frame(None, None, true);
        }
        // 걸음이 어디서 멈췄든 GTK의 커서 스크롤(GTK 4.14 `_gtk_text_view_scroll_to_iter`, 여유 0)과 같은 자리로: 커서가 화면
        // 위에 있었으면 커서 칸 위를 화면 맨 위에(위 여백은 가려짐), 아래에 있었으면 커서 칸 아래에 아래 여백만큼 남기고. 걸음이 남긴
        // 자리를 그대로 두면 Ctrl+Home 뒤 첫 줄이 GTK가 처리할 때(y=−1, 위 여백 12px + 줄 위 간격 1px 가려짐)와 13px,
        // Ctrl+End 뒤 끝 줄이 12px 달라, 키가 배율 바뀐 프레임에 들었느냐에 따라 자리가 갈렸다 (CI `table_grid_scale_keys`).
        let r = v.iter_location(&ins);
        let vis = v.visible_rect();
        let d = if above {
            r.y() - vis.y()
        } else {
            r.y() + r.height() - vis.y() - vis.height()
        };
        if d != 0 {
            crate::logging::log(&format!(
                "커서 보이게: 줄 {line} {d}px (스크롤 {:.0})",
                adj.value()
            ));
            adj.set_value(adj.value() + d as f64);
        }
    }

    /// 줄 `line`을 화면 위에서 `rel` px 자리로 (`restore_anchor`).
    fn restore_line(
        &self,
        line: i32,
        rel: i32,
        walk_from: Option<i32>,
        resume: Option<i32>,
        follow: bool,
    ) {
        let v = &self.view;
        let Some(it) = v.buffer().iter_at_line(line) else {
            return;
        };
        let Some(adj) = v.vadjustment() else { return };
        let measure = || (v.line_yrange(&it).0 - v.visible_rect().y()) - rel;
        // 커서 줄이 든 표가 화면 위에서 시작하면, 표 첫 줄부터 커서 줄까지를 한 화면씩 스크롤하며 지금 재게 한다
        // (위에서 아래로: 재는 줄이 늘 첫 문단 아래라 GTK의 화면 고정 보정이 끼지 않는다). 그 보정은 위 여백(`top_margin`)이
        // 있으면 한 번에 그만큼 화면을 밀어(GTK 4.14 `changed_handler`가 `yoffset`을 스크롤 값으로 그대로 씀), 화면 위 표 줄이
        // 나중에 재어질 때마다 맞춰 둔 커서 줄이 12px씩 밀렸다 (격자 표 아래쪽 행을 눌렀을 때, D45 ①).
        // 접은 줄 높이를 다시 잰 뒤(`remeasure`)에는 높이가 바뀐 첫 줄(`walk_from`)부터. 지난 프레임에 멈춘 걸음은 그 자리부터.
        // 접은 코드 블록(MD-14)은 화면 안에서 시작해도 잰다: 가운데 줄이 접혀 있던 높이 0으로 남아 있으면 펼친 블록 끝(닫는
        // 펜스)에 들어올 때 커서 줄이 그만큼(블록 길이) 나중에 아래로 밀렸다.
        let (unit_start, fold) = self
            .inner
            .try_borrow()
            .ok()
            .and_then(|inner| {
                let u = inner
                    .analysis
                    .unit(inner.analysis.block_unit_of(line as usize)?)?;
                Some((
                    Some(inner.analysis.block_lines(u).start as i32),
                    inner.analysis.fold(u).is_some(),
                ))
            })
            .unwrap_or((None, false));
        let start = resume.or(match (unit_start, walk_from) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        });
        if let Some(start) = start.filter(|s| *s <= line)
            && let Some(sit) = v.buffer().iter_at_line(start)
            && (fold || v.line_yrange(&sit).0 < v.visible_rect().y())
            && let Some(next) = self.walk(start, line, &adj)
        {
            // 시간이 다 됐다: 이번 프레임은 지금까지 잰 높이로 맞추고, 다음 프레임에 이어 재며 다시 맞춘다.
            self.walk_next_frame(Some((line, rel)), Some(next), follow);
        }
        let delta = measure();
        if delta == 0 {
            return;
        }
        let mut want = adj.value() + delta as f64;
        let mut top = self.top_extra.get();
        if delta > 0 && top > 0 {
            let k = delta.min(top);
            top -= k;
            want -= k as f64;
        }
        if want < 0.0 {
            top += (-want).round() as i32;
            want = 0.0;
        }
        let max = (adj.upper() - adj.page_size()).max(0.0);
        let mut bottom = self.bottom_extra.get();
        if want > max + 0.5 {
            // 스크롤 범위(upper)는 max(화면 높이, 내용 높이 + 위·아래 여백)이다. 문서가 화면보다 짧으면
            // upper가 화면 높이에 붙어 있어 모자란 만큼만 더해서는 늘지 않는다 (글꼴 구성에 따라 원문 줄이
            // 격자 행보다 몇 px 높아 아래로 밀릴 때 실제로 그랬다, F2). 그래서 내용 높이에서 바로 계산한다:
            // upper가 want + 화면 높이가 되게 하는 아래 여백.
            let (ey, eh) = v.line_yrange(&v.buffer().end_iter());
            let content = (ey + eh + self.base_top + top + self.base_bottom) as f64;
            bottom = bottom.max((want + adj.page_size() - content).ceil() as i32);
        }
        crate::logging::log(&format!(
            "커서 줄 위치 고정: 줄 {line} {delta}px (스크롤 {:.0} → {want:.0}, 위 여백 +{top}, 아래 여백 +{bottom})",
            adj.value()
        ));
        if top != self.top_extra.get() {
            self.set_top_extra(top);
        }
        if bottom != self.bottom_extra.get() {
            self.set_bottom_extra(bottom);
            // GtkTextView는 늘어난 여백을 다음 크기 배정에서야 스크롤 범위에 넣는다. 그때까지 기다리면 한 프레임이
            // 밀린 자리로 그려지고, 기다리는 횟수가 프레임 타이밍에 달린다. 범위를 지금 같은 값(내용 + 여백)으로 넓혀 바로 스크롤한다.
            let upper = want + adj.page_size();
            if adj.upper() < upper {
                adj.set_upper(upper);
            }
        }
        if (want - adj.value()).abs() >= 1.0 {
            adj.set_value(want);
        }
    }

    /// 줄이 지금 화면에 보이는 y (버퍼 좌표). 블록으로 그려진 줄은 블록 안 그 행의 y.
    fn visual_line_y(&self, inner: &Inner, line: usize) -> Option<i32> {
        let buffer = self.view.buffer();
        if let Some(uid) = inner.analysis.block_unit_of(line)
            && let Some(u) = inner.analysis.unit(uid)
            && let anchor = inner.analysis.block_lines(u).start
            && let Some(Some(p)) = inner.applied.get(anchor)
            && p.block_h > 0
            && let Some(b) = self.block_for(&inner.analysis, uid, &p.r)
            && let Some(off) = b.line_y(line - anchor)
        {
            let it = buffer.iter_at_line(anchor as i32)?;
            return Some(self.view.line_yrange(&it).0 + off);
        }
        let it = buffer.iter_at_line(line as i32)?;
        Some(self.view.line_yrange(&it).0)
    }

    fn connect_buffer(self: &Rc<Self>, buffer: &gtk::TextBuffer) {
        // 편집 전: 어느 줄이 바뀌는지와 줄 수를 잰다.
        let w = Rc::downgrade(self);
        buffer.connect_local("insert-text", false, move |args| {
            let p = w.upgrade()?;
            let iter = args.get(1)?.get::<gtk::TextIter>().ok()?;
            let b = iter.buffer();
            p.pending_edits
                .borrow_mut()
                .push((iter.line().max(0) as usize, b.line_count().max(1) as usize));
            None
        });
        let w = Rc::downgrade(self);
        buffer.connect_local("insert-text", true, move |args| {
            let p = w.upgrade()?;
            let b = args.first()?.get::<gtk::TextBuffer>().ok()?;
            p.after_edit(&b);
            None
        });
        let w = Rc::downgrade(self);
        buffer.connect_local("delete-range", false, move |args| {
            let p = w.upgrade()?;
            let a = args.get(1)?.get::<gtk::TextIter>().ok()?;
            let c = args.get(2)?.get::<gtk::TextIter>().ok()?;
            let b = a.buffer();
            let line = a.line().min(c.line()).max(0) as usize;
            p.pending_edits
                .borrow_mut()
                .push((line, b.line_count().max(1) as usize));
            None
        });
        let w = Rc::downgrade(self);
        buffer.connect_local("delete-range", true, move |args| {
            let p = w.upgrade()?;
            let b = args.first()?.get::<gtk::TextBuffer>().ok()?;
            p.after_edit(&b);
            None
        });
        let w = Rc::downgrade(self);
        buffer.connect_mark_set(move |b, _, mark| {
            if let Some(p) = w.upgrade()
                && (mark == &b.get_insert() || mark == &b.selection_bound())
            {
                p.schedule();
            }
        });
    }

    /// 편집 뒤: 줄 상태 목록을 버퍼 줄에 맞춰 늘이거나 줄이고, 바뀐 근처 줄을 흐트러진 것으로 표시.
    fn after_edit(self: &Rc<Self>, b: &gtk::TextBuffer) {
        let Some((line, before)) = self.pending_edits.borrow_mut().pop() else {
            return;
        };
        let after = b.line_count().max(1) as usize;
        let mut inner = self.inner.borrow_mut();
        inner.text_dirty = true;
        let Inner { applied, bases, .. } = &mut *inner;
        if applied.len() == before && bases.len() == before {
            let at = (line + 1).min(applied.len());
            if after > before {
                applied.splice(at..at, std::iter::repeat_n(None, after - before));
                bases.splice(at..at, std::iter::repeat_n(NO_BASE, after - before));
            } else if before > after {
                let end = (at + (before - after)).min(applied.len());
                applied.drain(at..end);
                bases.drain(at..end);
            }
            let lo = line.saturating_sub(1);
            let hi = (line + 1 + after.saturating_sub(before)).min(applied.len().saturating_sub(1));
            for a in applied.iter_mut().take(hi + 1).skip(lo) {
                *a = None;
            }
        } else {
            // 추적이 어긋났다 (있으면 안 되지만): 전부 다시 칠한다.
            applied.clear();
            bases.clear();
        }
        drop(inner);
        self.schedule();
    }

    /// 다시 칠하기를 예약한다. 이벤트 처리 뒤, 화면을 그리기 전에 한 번만 돈다.
    fn schedule(self: &Rc<Self>) {
        if self.scheduled.replace(true) {
            return;
        }
        let w = Rc::downgrade(self);
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let Some(p) = w.upgrade() {
                p.scheduled.set(false);
                p.render();
            }
            glib::ControlFlow::Break
        });
    }

    fn render(&self) {
        // MD-R5: 조합 중에는 다시 칠하지 않는다 (조합 중인 줄 레이아웃 고정). 조합이 끝나면 다시 예약된다.
        // 격자 편집 중은 예외다 (D67): 커서 줄은 숨긴 원문 줄이라 칠해도 화면의 줄 모양이 바뀌지 않고, 격자는 확정된 글자와
        // 조합 중인 글자로 칸 크기를 다시 재야 한다. GNOME Wayland(mutter + ibus)는 음절을 확정하며 다음 조합을 같은 때 보내
        // 단어를 다 칠 때까지 조합이 끝나지 않는다. 그동안 칠하지 않으면 확정이 비운 받침 줄(머리글) 상태(`after_edit`)가
        // 채워지지 않아 격자가 통째로 사라졌고, 본문 칸은 늘지 않고 칸 안에서 줄바꿈되었다.
        let composing = self.state.composing();
        if composing && self.grid.borrow().is_none() {
            return;
        }
        self.render_now(composing);
    }

    /// 다시 칠한다. `composing`이면 원문 줄로 바꾸지 않고(MD-R5) 격자 칸 크기에 조합 글자를 넣는다(D67). 조합이 막 시작될 때
    /// 밀려 있던 다시 칠하기는 조합 전 상태로 칠하도록 거짓을 준다 (위젯의 조합 상태는 이미 새 값이다, [`Self::render`]).
    fn render_now(&self, composing: bool) {
        let t0 = Instant::now();
        let buffer = self.view.buffer();
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return;
        };
        let text_changed = inner.text_dirty;
        if text_changed {
            let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
            inner.analysis = analyze_with_lines(&text, self.mode, buffer_lines(&buffer, &text));
            // 긴 코드 블록 접기 (MD-14): 어디를 접을지만 정한다 (커서 안이면 `raw`라 펼쳐 보임).
            inner.analysis.fold_code(&text, self.fold_code.get());
            inner.text = text.into();
            inner.text_dirty = false;
        }
        let t_parse = t0.elapsed();
        let n = inner.analysis.line_count();
        let reset = inner.applied.len() != n
            || inner.bases.len() != n
            || buffer.line_count().max(1) as usize != n;
        if reset {
            inner.applied = vec![None; n];
            inner.bases = vec![NO_BASE; n];
        }

        let ins = buffer.iter_at_mark(&buffer.get_insert());
        let sel = buffer.iter_at_mark(&buffer.selection_bound());
        let (l0, l1) = (ins.line().max(0) as usize, sel.line().max(0) as usize);
        // 격자 편집 (TBL-5, D66): 선택 두 끝이 같은 격자 표 안이면 표를 원문으로 바꾸지 않는다 (원문 줄 없음).
        let ins_byte = ins.line_index().max(0) as usize;
        let mut grid = if self.read_only {
            None
        } else {
            Self::grid_state(&inner, l0, ins_byte, l1)
        };
        // 조합 중이면 조합 글자를 활성 칸 크기에 넣는다 (D67): 확정 전에도 칸이 늘어난다.
        if composing
            && let Some(g) = grid.as_mut()
            && l0 == g.line
            && g.span.start <= ins_byte
            && ins_byte <= g.span.end
        {
            g.active.preedit = self
                .state
                .ime
                .pending()
                .map(|pre| (ins_byte - g.span.start, pre));
        }
        // 조합 중에는 원문 줄로 바꾸지 않는다 (MD-R5): 확정으로 격자 편집을 할 수 없게 되더라도 조합이 끝난 뒤에 바꾼다.
        let raw = if self.read_only || grid.is_some() || composing {
            0..0
        } else {
            inner.analysis.raw_lines(l0.min(l1), l0.max(l1))
        };
        let old_grid = self.grid.replace(grid.clone());
        let grid_moved = old_grid.as_ref().map(|g| (&g.lines, &g.active))
            != grid.as_ref().map(|g| (&g.lines, &g.active));
        if grid_moved {
            match &grid {
                Some(g) => crate::logging::log(&format!(
                    "격자 편집: 줄 {} 칸 ({}, {}) {:?}{}",
                    g.line,
                    g.active.row,
                    g.active.col,
                    g.active.raw,
                    g.active
                        .preedit
                        .as_ref()
                        .map(|(k, p)| format!(" 조합 {p:?} @{k}"))
                        .unwrap_or_default()
                )),
                None => crate::logging::log("격자 편집: 끝"),
            }
            if grid.is_some() != old_grid.is_some() {
                // GTK 캐럿·선택은 숨긴 원문 줄 위에 그려진다: 격자 편집 중에는 CSS로 감춘다 (theme.rs `lmp-grid-edit`).
                if grid.is_some() {
                    self.view.add_css_class("lmp-grid-edit");
                } else {
                    self.view.remove_css_class("lmp-grid-edit");
                }
            }
        }
        let old_raw = inner.raw.clone();
        let keyed = self.keyed_render.take();
        // 커서만 움직여 원문 줄이 바뀌면, 바뀌기 전 새 커서 줄이 보이던 화면 위치를 기억한다 (MD-R3).
        // 표 격자 안을 눌렀으면 격자에서 그 행이 있던 자리다.
        if !text_changed && raw != old_raw && self.view.is_mapped() {
            let vis = self.view.visible_rect();
            let y = self.visual_line_y(&inner, ins.line().max(0) as usize);
            // 그 사이 높이가 바뀌는 때만(표·이미지 단위가 격자 ↔ 원문으로 바뀜): 보통 줄만 원문이 바뀌면 GTK가 제 스크롤(애니메이션)로
            // 커서에 간다. 커서 줄이 바뀔 때마다 걸던 빌드는 표 없는 문서에서도 화면 밖으로 가는 키마다 애니메이션 없이 한 번에 뛰었다.
            let cursor_line = ins.line().max(0) as usize;
            let flips = inner.analysis.units.iter().any(|u| {
                let hit = |r: &Range<usize>| u.lines.start < r.end && r.start < u.lines.end;
                u.block.is_some() && u.lines.start <= cursor_line && hit(&raw) != hit(&old_raw)
            });
            if keyed && flips && !y.is_some_and(|y| y >= vis.y() && y < vis.y() + vis.height()) {
                // 키로 커서가 화면 밖으로 가며 원문 줄이 바뀌었다 (Shift+Ctrl+End로 선택이 표들을 덮어 모두 원문이 됨 등):
                // GTK는 바뀌기 전 높이로 커서에 스크롤했으므로, 다시 칠한 뒤 그 사이를 재며 커서를 보이게 한다.
                self.follow_cursor.set(true);
                self.view.queue_allocate();
                if let Some(c) = self.view.frame_clock() {
                    c.request_phase(gtk::gdk::FrameClockPhase::LAYOUT);
                }
            }
            if let Some(y) = y
                && y >= vis.y()
                && y < vis.y() + vis.height()
            {
                self.anchor.set(Some((ins.line(), y - vis.y())));
                // 멈춰 둔 걸음이 있으면 버린다: 새 고정 줄은 그 표 첫 줄부터 다시 잰다.
                self.walk_resume.set(None);
                self.walk_hold.set(None);
                // 이번 프레임 레이아웃에서 TextView가 바뀐 줄 높이를 다시 재게 한다 (`attach_anchor`).
                self.view.queue_allocate();
                if let Some(c) = self.view.frame_clock() {
                    c.request_phase(gtk::gdk::FrameClockPhase::LAYOUT);
                }
            }
        }

        let mut painted = 0;
        if text_changed {
            // 구조가 크게 바뀌어도(펜스 열기) 보이는 근처와 커서 근처만 지금 칠하고 나머지는 유휴 시간에 (NFR-3, D43 ②).
            // 큰 삽입 뒤에는 화면이 커서(넣은 끝)로 스크롤되므로 커서 근처도 지금 칠한다.
            let mapped = self.view.is_mapped();
            // 커서 근처는 커서(insert 표지) 줄만 본다: 선택이 문서 전체에 걸쳐도 상한을 지킨다 (원문 줄은 아래에서 따로).
            let (near, cursor) = if mapped && !reset {
                (
                    self.near_lines(&inner.analysis, &raw, n),
                    l0.saturating_sub(NEAR_LINES)..(l0 + NEAR_LINES + 1).min(n),
                )
            } else {
                (0..n, 0..0)
            };
            // 창이 뜨기 전 전체 칠하기 (SYN-4): 문법 강조는 처음 보일 곳(문서 맨 위)과 커서 근처만 지금, 나머지는
            // 창이 뜬 뒤 유휴 시간에 (`connect_map` → resweep). 긴 코드 블록 문서에서 첫 프레임을 늦추지 않게.
            if !mapped && self.syntax_on.get() {
                let c = l0.min(l1);
                self.syntax_only.set(Some([
                    0..2 * NEAR_LINES,
                    c.saturating_sub(NEAR_LINES)..c + 2 * NEAR_LINES,
                ]));
            }
            let extra = cursor.start.max(near.end).min(cursor.end)..cursor.end;
            let before = cursor.start..cursor.end.min(near.start);
            for line in before.chain(near.clone()).chain(extra) {
                painted += self.paint_line(&buffer, &mut inner, line, &raw) as usize;
            }
            self.syntax_only.set(None);
            // 보이는 곳 밖의 원문 줄 (SYN-4): 원문 줄 범위가 그대로면(커서가 같은 블록 안에서 입력) 모두,
            // 바뀌었으면 보이는 곳 아래 줄은 유휴 시간에 칠한다 (위 줄은 화면 위치에 영향이 있어 지금).
            // 긴 코드 블록 안 입력·펜스 치기마다 블록 전체의 강조 태그를 다시 붙이지 않게.
            if raw != old_raw {
                // 접는 코드 블록이 펼쳐지면(MD-14) 보이는 곳 위 원문 줄은 높이만 지금 바꾸고 문법 강조(색)는 미룬다: 줄마다
                // 강조까지 칠하면 2,000줄 블록에 실행 취소로 들어갈 때 100ms가 넘었다. 남은 줄은 아래 줄마다 칠하기가 맡는다.
                let mut up = raw.start..near.start.min(raw.end);
                if mapped && up.len() > 1 && Self::raw_folds(&inner.analysis, &raw) {
                    self.syntax_only.set(Some([near.clone(), cursor.clone()]));
                    painted += self.paint_code_runs(&buffer, &mut inner, up.clone(), &raw);
                    for line in up.clone() {
                        if !cursor.contains(&line) {
                            painted += self.paint_line(&buffer, &mut inner, line, &raw) as usize;
                        }
                    }
                    self.syntax_only.set(None);
                    self.syntax_deferred.set(false);
                } else {
                    up = 0..0;
                }
                for line in raw.clone().chain(old_raw.start.min(n)..old_raw.end.min(n)) {
                    if line < near.start && !cursor.contains(&line) && !up.contains(&line) {
                        painted += self.paint_line(&buffer, &mut inner, line, &raw) as usize;
                    }
                }
                // 편집(실행 취소·바꾸기)으로 커서가 화면 아래 접은 코드 블록 깊은 곳에 들어갔으면(MD-14) 보이는 곳과 커서 사이
                // 원문 줄의 높이(숨김 → 원문)도 지금 바꾼다: 높이 0으로 남겨 두면 유휴 칠하기가 펼칠 때 커서 줄을 화면 밖으로
                // 밀었다. 문법 강조(색)는 미룬다 (아래 훑기).
                let gap = near.end.max(raw.start)..cursor.start.min(raw.end);
                if mapped && !gap.is_empty() && Self::raw_folds(&inner.analysis, &raw) {
                    self.syntax_only.set(Some([near.clone(), cursor.clone()]));
                    painted += self.paint_code_runs(&buffer, &mut inner, gap.clone(), &raw);
                    for line in gap {
                        painted += self.paint_line(&buffer, &mut inner, line, &raw) as usize;
                    }
                    self.syntax_only.set(None);
                    self.syntax_deferred.set(false);
                    // GTK는 바뀌기 전 높이(0)로 커서에 스크롤했다: 다시 칠한 줄을 재며 커서를 보이게 한다 (키로 표를 지날 때와 같음).
                    self.follow_cursor.set(true);
                    self.view.queue_allocate();
                    if let Some(c) = self.view.frame_clock() {
                        c.request_phase(gtk::gdk::FrameClockPhase::LAYOUT);
                    }
                }
            }
            if near != (0..n) {
                self.sweep.set(Some(0));
                self.sweep_full.set(true);
            } else {
                self.sweep.set(None);
                self.syntax.borrow_mut().prune();
            }
        } else {
            // 커서만 움직임: 보이는 곳 아래의 원문 줄은 유휴 시간에 (위와 같은 이유, 긴 코드 블록에 드나들 때).
            // 커서 줄과 그 위의 원문 줄은 늘 지금: 위 줄 높이가 나중에 바뀌면 이번 프레임에 한 번 맞춘 커서 줄 위치(G3
            // `restore_anchor`)가 밀린다 (D45 ①, 큰 표 격자 아래쪽 행을 누를 때).
            let below = if self.view.is_mapped() {
                self.near_lines(&inner.analysis, &raw, n)
                    .end
                    .max(l0.max(l1) + 1)
            } else {
                n
            };
            let mut later = false;
            // 긴 접은 코드 블록(MD-14)을 펼칠 때: 보이는 근처·커서 근처 밖 줄의 문법 강조(색만, 높이와 상관없음)는 유휴 시간에.
            // 줄 높이(숨김 → 원문)는 화면 위치 때문에 지금 칠한다.
            let fold_open = self.syntax_on.get()
                && self.view.is_mapped()
                && raw.len() > 2 * NEAR_LINES
                && Self::raw_folds(&inner.analysis, &raw);
            if fold_open {
                let near = self.near_lines(&inner.analysis, &raw, n);
                self.syntax_only.set(Some([
                    near,
                    l0.saturating_sub(NEAR_LINES)..(l0 + NEAR_LINES + 1).min(n),
                ]));
                painted +=
                    self.paint_code_runs(&buffer, &mut inner, raw.start..raw.end.min(below), &raw);
            }
            for line in (old_raw.start.min(n)..old_raw.end.min(n)).chain(raw.clone()) {
                if line < below {
                    painted += self.paint_line(&buffer, &mut inner, line, &raw) as usize;
                } else {
                    later = true;
                }
            }
            self.syntax_only.set(None);
            let from = if fold_open && self.syntax_deferred.replace(false) {
                later = true;
                raw.start.min(below)
            } else {
                below
            };
            if later {
                match self.sweep.get() {
                    // 이미 훑는 중: 더 앞에서 다시 (맨 위부터였으면 그대로 맨 위부터인 셈).
                    Some(p) => self.sweep.set(Some(p.min(from))),
                    None => {
                        self.sweep.set(Some(from));
                        self.sweep_full.set(false);
                    }
                }
            }
        }
        // 활성 칸이 바뀌면(칸 이동·칸 글자 바뀜) 그 표의 격자가 바뀐다 (원문 칸의 크기): 표 줄 자리를 다시 잡는다.
        if grid_moved {
            let mut lines: Vec<usize> = Vec::new();
            for g in old_grid.iter().chain(grid.iter()) {
                lines.extend(g.lines.start.min(n)..g.lines.end.min(n));
            }
            for line in lines {
                painted += self.paint_line(&buffer, &mut inner, line, &raw) as usize;
            }
        }
        inner.raw = raw;
        drop(inner);
        // 커서가 격자 표의 칸 밖(파이프·여백·구분 줄: 실행 취소·찾기·GTK 키 이동 뒤)이면 칸 안으로 (선택이 없을 때만).
        // 조합 중에는 옮기지 않는다: 커서를 옮기면 입력기가 조합을 놓친다 (조합 중 커서는 친 자리라 칸 안이다).
        if let Some((l, b)) = grid.as_ref().and_then(|g| g.snap)
            && !buffer.has_selection()
            && !composing
            && let Some(it) = buffer.iter_at_line_index(l as i32, b as i32)
        {
            crate::logging::log(&format!("격자 편집: 커서를 칸 안으로 {l}:{b}"));
            buffer.place_cursor(&it);
        }
        self.place_ime_tag(&buffer, grid.as_ref().map(|g| g.line));
        if self.sweep.get().is_some() {
            self.schedule_sweep();
        }
        self.log_tags(&buffer);
        self.view.queue_draw();
        if crate::logging::enabled() && (painted > 0 || text_changed) {
            crate::logging::log(&format!(
                "프리뷰: {:.2}ms (분석 {:.2}ms, 다시 칠한 줄 {painted}/{n})",
                t0.elapsed().as_secs_f64() * 1000.0,
                t_parse.as_secs_f64() * 1000.0,
            ));
        }
    }

    /// 보이는 줄 위아래 [`NEAR_LINES`]줄.
    ///
    /// 보이는 영역 아래 끝의 줄은 화면 높이에 들어갈 수 있는 줄 수([`MIN_LINE_PX`])로 묶는다. 방금 넣은 줄은 GTK가
    /// 높이를 재기(검증) 전이라 높이가 0이어서, 큰 삽입 직후 `line_at_y(아래 끝)`이 넣은 줄을 모두 건너뛴 문서 끝 줄을
    /// 돌려주곤 했다 (4,000줄 넣기의 약 40%에서 범위가 `0..n` → 문서 전체를 동기로 칠함, M4 리뷰 2).
    /// 격자로 접은 표는 한 단위로 센다 (`raw`: 지금 원문으로 보이는 줄. 그 안의 표는 접히지 않음).
    fn near_lines(&self, analysis: &Analysis, raw: &Range<usize>, n: usize) -> Range<usize> {
        let v = &self.view;
        let vis = v.visible_rect();
        let (top, _) = v.line_at_y(vis.y());
        let (bot, _) = v.line_at_y(vis.y() + vis.height());
        let top = top.line().max(0) as usize;
        let fit = (vis.height().max(0) / MIN_LINE_PX) as usize + 1;
        let mut limit = top;
        for _ in 0..fit {
            if limit >= n {
                break;
            }
            limit = match analysis.block_unit_of(limit).and_then(|u| analysis.unit(u)) {
                Some(u) if !raw.contains(&limit) => u.lines.end.max(limit + 1),
                _ => limit + 1,
            };
        }
        let bot = (bot.line().max(0) as usize).clamp(top, limit.max(top));
        let a = top.saturating_sub(NEAR_LINES);
        let b = (bot + NEAR_LINES + 1).min(n);
        a..b.max(a)
    }

    /// 나머지 줄 칠하기 예약 (기본 유휴 우선순위: 입력·그리기·GTK 레이아웃 검증보다 뒤).
    fn schedule_sweep(&self) {
        if self.sweep_scheduled.replace(true) {
            return;
        }
        let w = self.me.clone();
        glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            let Some(p) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if p.sweep_step() {
                glib::ControlFlow::Continue
            } else {
                p.sweep_scheduled.set(false);
                glib::ControlFlow::Break
            }
        });
    }

    /// 나머지 줄을 시간 예산만큼 칠한다. 더 할 일이 있으면 `true`.
    fn sweep_step(&self) -> bool {
        let Some(mut pos) = self.sweep.get() else {
            return false;
        };
        // 조합 중에는 멈춘다 (조합이 끝나면 render가 다시 예약한다).
        if self.state.composing() {
            return false;
        }
        let t0 = Instant::now();
        let buffer = self.view.buffer();
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return true;
        };
        if inner.text_dirty {
            // 아직 반영 안 된 편집이 있다: 다음 render가 다시 시작한다.
            return false;
        }
        let n = inner.analysis.line_count();
        let raw = inner.raw.clone();
        let mut painted = 0;
        let over = || t0.elapsed().as_secs_f64() * 1000.0 > SWEEP_BUDGET_MS;
        // 지금 보이는 곳에 아직 칠하지 않은 줄(큰 삽입·전체 바꾸기로 생긴 줄)이 있으면 먼저. 줄 높이가 검증된 뒤라
        // 보이는 범위가 맞다.
        if self.view.is_mapped() {
            for line in self.near_lines(&inner.analysis, &raw, n) {
                if inner.applied[line].is_none() {
                    painted += self.paint_line(&buffer, &mut inner, line, &raw) as usize;
                    if over() {
                        break;
                    }
                }
            }
        }
        // 예산은 줄마다 본다: 줄 하나는 길어야 수십 µs라 넘어도 조금이다.
        while pos < n && !over() {
            painted += self.paint_line(&buffer, &mut inner, pos, &raw) as usize;
            pos += 1;
        }
        drop(inner);
        let done = pos >= n;
        self.sweep.set(if done { None } else { Some(pos) });
        if done && self.sweep_full.replace(false) {
            self.blocks.borrow_mut().prune();
            self.syntax.borrow_mut().prune();
        }
        if painted > 0 {
            self.view.queue_draw();
        }
        // 마지막 걸음은 칠한 줄이 없어도 기록한다: 앞 걸음이 예산에 걸려 끊겼으면 그 걸음들이 칠한 것이 아직 기록되지 않았다.
        if done {
            self.log_tags(&buffer);
        }
        if crate::logging::enabled() && painted > 0 {
            crate::logging::log(&format!(
                "프리뷰 나머지: {:.2}ms (다시 칠한 줄 {painted}, {pos}/{n})",
                t0.elapsed().as_secs_f64() * 1000.0
            ));
        }
        !done
    }

    /// 문서 전체를 다시 훑게 한다 (편집 영역 너비가 바뀌어 블록 크기가 달라질 때).
    fn resweep(&self) {
        if self.sweep.get().is_none() {
            self.sweep.set(Some(0));
            self.sweep_full.set(true);
        }
        self.schedule_sweep();
    }

    /// 줄 하나를 다시 계산하고, 칠해진 것과 다르면 태그를 바꾼다. 바꿨으면 `true`.
    fn paint_line(
        &self,
        buffer: &gtk::TextBuffer,
        inner: &mut Inner,
        line: usize,
        raw: &Range<usize>,
    ) -> bool {
        // 접은 코드 블록 가운데 줄 (MD-14): 보이지 않으니 범위째 한꺼번에 칠한다. 줄마다 칠하면 큰 삽입 뒤 보이는 근처에
        // 접힌 수천 줄이 다 들어가 상한(D43 ②)을 넘고, 블록 밖 입력마다 줄마다 다시 계산했다.
        if !raw.contains(&line)
            && let Some(mid) = inner.analysis.fold_middle(line)
        {
            let done = |a: &Option<Painted>| {
                a.as_ref().is_some_and(|a| {
                    !a.r.raw && a.r.spans.len() == 1 && a.r.spans[0].style == Style::Invisible
                })
            };
            if done(&inner.applied[line]) {
                return false;
            }
            let end = (line..mid.end)
                .find(|l| done(&inner.applied[*l]))
                .unwrap_or(mid.end);
            self.paint_hidden(buffer, inner, line..end);
            return true;
        }
        let p = self.compute(inner, line, raw.contains(&line));
        if inner.applied[line].as_ref() == Some(&p) {
            return false;
        }
        // 원문/렌더링 표시(`raw`)만 바뀌었으면 태그는 그대로 둔다: 원문 줄 배경은 장식으로 그린다 (paint).
        // 커서가 긴 코드 블록에 드나들 때 블록 전체(강조 태그 포함)를 다시 붙이지 않게 (SYN-4).
        // 이미 칠한 격자의 줄 자리가 바뀌면(편집 영역 너비 변경으로 행이 다시 감김, 배율·글꼴 변경) 그 표의 다른 줄 자리도
        // 한꺼번에 다시 잡는다 (`fold_pixels`: 유휴 시간에 나눠 칠하면 그사이 프레임에서 격자와 줄 자리가 어긋난다).
        // 받침 줄 자리(머리글 행)만 보면 본문 행이 다시 감길 때 놓친다: 자리 전체를 비교한다.
        let regrid = p.slots.is_some()
            && inner.applied[line]
                .as_ref()
                .is_some_and(|o| o.slots.is_some() && o.slots != p.slots);
        if let Some(old) = inner.applied[line].as_mut()
            && old.r.spans == p.r.spans
            && old.r.decos == p.r.decos
            && old.block_h == p.block_h
            && old.fold_h == p.fold_h
            && old.pads == p.pads
            && old.note == p.note
        {
            old.r.raw = p.r.raw;
            old.slots = p.slots;
            if regrid {
                self.regrid(buffer, inner, line, raw);
            }
            return true;
        }
        let prev = if line > 0 {
            inner.bases[line - 1]
        } else {
            NO_BASE
        };
        let next = inner.bases.get(line + 1).copied().unwrap_or(NO_BASE);
        let base = (0..BASE_TAGS as u8)
            .find(|b| *b != prev && *b != next)
            .unwrap_or(0);
        // 다음 줄이 칠해져 있으면 그 시작에 바탕 태그 경계가 있다 (`remove_all_tags`가 빨리 멈춤, `clear_tags`).
        // 한꺼번에 칠한 접은 코드 블록 가운데 줄(`paint_hidden`)은 바탕 태그가 같아 경계가 없다: 펼칠 때 줄마다 그 덩어리
        // 끝까지 훑어 2,000줄 블록에 들어가는 데 160ms 걸렸다.
        let next_painted = boundary_after(inner, line);
        self.apply_line(buffer, line, &p, base, next_painted);
        if p.block_h > 0 && crate::logging::enabled() {
            self.log_fold(&inner.analysis, &p.r);
        }
        inner.applied[line] = Some(p);
        inner.bases[line] = base;
        if regrid {
            self.regrid(buffer, inner, line, raw);
        }
        true
    }

    /// 접은 코드 블록 가운데 줄 `lines`를 한꺼번에 칠한다 ([`Self::paint_line`]): 가운데 줄은 `invisible` 하나뿐이다
    /// (`Analysis::resolve`).
    fn paint_hidden(&self, buffer: &gtk::TextBuffer, inner: &mut Inner, lines: Range<usize>) {
        let ps = lines
            .clone()
            .map(|l| self.compute(inner, l, false))
            .collect();
        self.paint_run(buffer, inner, lines, &[Style::Invisible], ps);
    }

    /// 줄마다 태그가 `style` 하나(줄 전체)뿐인 연속한 줄 `lines`를 한꺼번에 칠한다: 태그를 범위째 떼고 바탕 태그 하나와
    /// `style`만 붙인다 (`ps`: 줄마다 칠한 결과). 줄마다 붙이는 것과 보이는 결과가 같다. 바탕 태그가 하나라 줄 사이에
    /// 경계가 없으니 이 줄들을 나중에 하나씩 칠할 때는 태그마다 찾아 뗀다 (`boundary_after`).
    fn paint_run(
        &self,
        buffer: &gtk::TextBuffer,
        inner: &mut Inner,
        lines: Range<usize>,
        styles: &[Style],
        ps: Vec<Painted>,
    ) {
        let Some(start) = buffer.iter_at_line(lines.start as i32) else {
            return;
        };
        let end = buffer
            .iter_at_line(lines.end as i32)
            .filter(|_| lines.end < inner.applied.len())
            .unwrap_or_else(|| buffer.end_iter());
        let prev = lines
            .start
            .checked_sub(1)
            .map_or(NO_BASE, |l| inner.bases[l]);
        let next = inner.bases.get(lines.end).copied().unwrap_or(NO_BASE);
        let base = (0..BASE_TAGS as u8)
            .find(|b| *b != prev && *b != next)
            .unwrap_or(0);
        let next_painted = boundary_after(inner, lines.end - 1);
        self.clear_tags(buffer, &start, &end, next_painted);
        buffer.apply_tag(&self.base_tags[base as usize], &start, &end);
        for style in styles {
            if let Some(tag) = self.tags.get(style) {
                buffer.apply_tag(tag, &start, &end);
            }
        }
        for (l, p) in lines.zip(ps) {
            // 줄 일부 구간(인용 줄의 `> ` 기호 등)은 줄마다 붙인다.
            if p.r.spans.iter().any(|sp| !styles.contains(&sp.style))
                && let Some(lt) = LineText::get(buffer, l as i32)
            {
                for sp in p.r.spans.iter().filter(|sp| !styles.contains(&sp.style)) {
                    if let Some(tag) = self.tags.get(&sp.style) {
                        let at = |off: u32| lt.iter(buffer, off, lt.text.len(), "칠하기");
                        buffer.apply_tag(tag, &at(sp.start), &at(sp.end));
                    }
                }
            }
            inner.applied[l] = Some(p);
            inner.bases[l] = base;
        }
    }

    /// 긴 접은 코드 블록(MD-14)을 펼칠 때 `lines` 가운데 문법 강조를 미룬 내용 줄(태그가 `CodeBlock` 하나)을 이어진 덩어리째
    /// 칠한다 ([`Self::paint_run`]). 줄마다 칠하면 2,000줄 블록에 들어가는 데 한 프레임이 60ms를 넘었다. 칠한 줄 수.
    fn paint_code_runs(
        &self,
        buffer: &gtk::TextBuffer,
        inner: &mut Inner,
        lines: Range<usize>,
        raw: &Range<usize>,
    ) -> usize {
        // 덩어리로 칠할 수 있는 줄: 모든 구간이 줄 전체를 덮고(`CodeBlock`, 인용 안이면 `Quote`도) 블록 자리·여백·안내가 없다.
        // 덩어리로 칠할 수 있는 줄: `CodeBlock`이 줄 전체를 덮고 블록 자리·여백·안내가 없다. 줄 전체 구간(`CodeBlock`, 인용
        // 안이면 `Quote`)은 덩어리째, 나머지 줄 일부 구간(`> ` 기호)은 줄마다 붙인다 (`paint_run`). 줄 전체 구간이 같은 줄끼리 묶는다.
        let whole = |p: &Painted, len: usize| -> Option<Vec<Style>> {
            let full = |sp: &&crate::preview::Span| sp.start == 0 && sp.end as usize == len;
            let ok =
                p.r.spans
                    .iter()
                    .filter(full)
                    .any(|sp| sp.style == Style::CodeBlock)
                    && p.block_h == 0
                    && p.fold_h == 0
                    && p.pads.is_empty()
                    && !p.note;
            ok.then(|| p.r.spans.iter().filter(full).map(|sp| sp.style).collect())
        };
        let mut painted = 0;
        let mut run: Vec<Painted> = Vec::new();
        let mut run_styles: Vec<Style> = Vec::new();
        let mut run_start = lines.start;
        let flush = |inner: &mut Inner,
                     run: &mut Vec<Painted>,
                     styles: &[Style],
                     at: usize,
                     painted: &mut usize| {
            if run.len() > 1 {
                *painted += run.len();
                self.paint_run(
                    buffer,
                    inner,
                    at..at + run.len(),
                    styles,
                    std::mem::take(run),
                );
            }
            run.clear();
        };
        for l in lines {
            let p = self.compute(inner, l, raw.contains(&l));
            let len = inner.analysis.line_len(l);
            match whole(&p, len).filter(|_| inner.applied[l].as_ref() != Some(&p)) {
                Some(st) => {
                    if run.is_empty() || st != run_styles {
                        flush(inner, &mut run, &run_styles, run_start, &mut painted);
                        run_start = l;
                        run_styles = st;
                    }
                    run.push(p);
                }
                None => flush(inner, &mut run, &run_styles, run_start, &mut painted),
            }
        }
        flush(inner, &mut run, &run_styles, run_start, &mut painted);
        painted
    }

    /// 로그 "코드 접기: 줄 N 숨김 M줄 (접은 줄 a..b)": 접은 코드 블록의 받침 줄을 접힌 모양으로 칠했다 (MD-14, 통합 테스트).
    /// N은 블록 여는 펜스 줄.
    fn log_fold(&self, analysis: &Analysis, r: &LineRender) {
        for d in &r.decos {
            if let Deco::Block { unit, .. } = d
                && let Some(u) = analysis.unit(*unit)
                && let Some(f) = analysis.fold(u)
            {
                crate::logging::log(&format!(
                    "코드 접기: 줄 {} 숨김 {}줄 (접은 줄 {}..{})",
                    u.lines.start, f.hidden, f.lines.start, f.lines.end
                ));
            }
        }
    }

    /// 격자 받침 줄 `line`의 자리가 바뀐 뒤: 그 표의 이미 칠한 다른 줄을 지금 다시 칠한다 ([`Self::paint_line`]).
    fn regrid(&self, buffer: &gtk::TextBuffer, inner: &mut Inner, line: usize, raw: &Range<usize>) {
        if let Some(u) = inner
            .analysis
            .block_unit_of(line)
            .and_then(|uid| inner.analysis.unit(uid))
            .filter(|u| u.kind == UnitKind::Table && u.lines.start == line)
        {
            for l in u.lines.clone().skip(1) {
                if inner.applied[l].is_some() {
                    self.paint_line(buffer, inner, l, raw);
                }
            }
        }
    }

    /// 순수 모듈 결과에 GTK 계층이 재는 값(블록 높이, 원문 표 칸 여백)을 더한다.
    fn compute(&self, inner: &Inner, line: usize, raw: bool) -> Painted {
        let mut r = inner.analysis.resolve(line, raw);
        let mut block_h = 0;
        let mut slots = None;
        for d in &r.decos {
            if let Deco::Block { unit, key } = d
                && let Some(b) = self.block_for(&inner.analysis, *unit, &r)
                && let Some(u) = inner.analysis.unit(*unit)
            {
                // 블록은 받침 줄 맨 위부터 그린다. 자리는 단위 줄마다 나눠 잡아 블록이 접은 줄까지 덮는다
                // (`fold_pixels`: 받침 줄에만 잡으면 접은 줄이 블록 아래에 줄마다 약 2px씩 빈칸으로 남았다).
                let lines = inner.analysis.block_lines(u);
                let folded = if u.kind == UnitKind::CodeBlock {
                    // 접은 코드 블록의 가운데 줄은 `invisible`이라 높이 0: 받침 줄·마지막 줄만 잰다 (수천 줄을 한 레이아웃에
                    // 배치하면 4,000줄에 1.5초 걸렸다).
                    let (a, z) = (lines.start, lines.end - 1);
                    let mut v = vec![0; lines.len()];
                    v[0] = self.folded_heights(inner, a..a + 1, key.rotate_left(1))[0];
                    if z > a {
                        v[z - a] = self.folded_heights(inner, z..z + 1, key.rotate_left(2))[0];
                    }
                    v.into()
                } else {
                    self.folded_heights(inner, lines, *key)
                };
                let px = b.fold_px(&folded);
                block_h = px.first().map_or(1, |v| (*v).max(1));
                slots = Some(px);
            }
        }
        // 격자로 접은 표의 받침 줄 아닌 줄: 그 행 자리 (`fold_pixels`).
        let mut fold_h = 0;
        if block_h == 0
            && !r.raw
            && let Some(uid) = inner.analysis.block_unit_of(line)
            && let Some(u) = inner.analysis.unit(uid)
            && u.kind == UnitKind::Table
            && line > u.lines.start
        {
            let ar = inner.analysis.resolve(u.lines.start, false);
            if !ar.raw
                && let Some(t) = inner.analysis.table(u)
                && let Some(b) = self.block_for(&inner.analysis, uid, &ar)
            {
                fold_h = b
                    .fold_px(&self.folded_heights(inner, u.lines.clone(), t.key))
                    .get(line - u.lines.start)
                    .copied()
                    .unwrap_or(0);
            }
        }
        // 이미지 줄 (IMG-5): 썸네일이 아직 없으면(디코딩 중·찾을 수 없음) 원문 링크로 보인다.
        let mut note = false;
        if let Some(path) = self.image_path(&inner.analysis, line) {
            note = matches!(self.images.status(&path), image_thumbs::Status::Missing);
            if !raw && block_h == 0 {
                r = inner.analysis.resolve(line, true);
                r.raw = false;
            }
        }
        let pads = if raw {
            self.raw_table_pads(&inner.analysis, line)
        } else {
            Vec::new()
        };
        // 코드 블록 문법 강조 (SYN-1): 커서가 블록 안(원문)이어도 그대로 칠한다.
        let only = self.syntax_only.take();
        // 이미 강조가 칠해진 줄은 미루지 않는다: 미루면 그 줄의 강조를 뗐다가 유휴 시간에 다시 붙였다 (펼친 긴 접은 코드
        // 블록 안에서 커서를 움직일 때마다 1,400여 줄).
        let now = only
            .as_ref()
            .is_none_or(|rs| rs.iter().any(|r| r.contains(&line)))
            || inner.applied.get(line).is_some_and(|a| {
                a.as_ref()
                    .is_some_and(|a| a.r.spans.iter().any(|s| matches!(s.style, Style::Syn(_))))
            });
        self.syntax_only.set(only);
        // 접은 코드 블록 줄(MD-14)은 보이지 않으니 칠하지 않는다 (태그가 적어 블록 밖 입력의 `buffer.text`도 가볍다).
        let collapsed = !raw
            && r.spans
                .iter()
                .any(|s| matches!(s.style, Style::Collapse | Style::Invisible));
        if let Some((cb, idx, _)) = inner
            .analysis
            .code_line(line)
            .filter(|_| self.syntax_on.get() && !collapsed)
            && (now || {
                self.syntax_deferred.set(true);
                false
            })
        {
            let toks = self.syntax.borrow_mut().get(cb.key, || {
                let t0 = Instant::now();
                let v = crate::syntax::highlight_lines(
                    cb.lang,
                    inner.analysis.code_texts(cb, &inner.text),
                );
                crate::logging::log(&format!(
                    "문법 강조: {:?} {}줄 {:.2}ms",
                    cb.lang,
                    v.len(),
                    t0.elapsed().as_secs_f64() * 1000.0
                ));
                v
            });
            if let Some(lt) = toks.get(idx) {
                r.spans.extend(inner.analysis.syntax_spans(line, lt));
            }
        }
        Painted {
            r,
            block_h,
            fold_h,
            slots,
            pads,
            note,
        }
    }

    /// 이미지 줄이면 읽을 파일 경로.
    fn image_path(&self, analysis: &Analysis, line: usize) -> Option<PathBuf> {
        let unit = analysis.unit_of(line)?;
        if unit.kind != UnitKind::Image {
            return None;
        }
        self.images.path_of(&analysis.image(unit)?.url)
    }

    /// 썸네일 디코딩이 끝났다: 그 이미지를 쓰는 줄만 다시 칠한다 (IMG-5).
    fn refresh_image(&self, path: &Path) {
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            // 칠하는 중이면 잠시 뒤에.
            let w = self.me.clone();
            let path = path.to_path_buf();
            glib::idle_add_local_once(move || {
                if let Some(p) = w.upgrade() {
                    p.refresh_image(&path);
                }
            });
            return;
        };
        if inner.text_dirty {
            // 곧 render가 다시 칠한다 (applied를 비워 바뀐 상태를 반영하게).
            return;
        }
        let lines: Vec<usize> = inner
            .analysis
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::Image)
            .filter(|u| {
                inner
                    .analysis
                    .image(u)
                    .and_then(|i| self.images.path_of(&i.url))
                    .is_some_and(|p| p == path)
            })
            .map(|u| u.lines.start)
            .collect();
        let buffer = self.view.buffer();
        let raw = inner.raw.clone();
        let mut painted = 0;
        for l in lines {
            if l < inner.applied.len() {
                inner.applied[l] = None;
                painted += self.paint_line(&buffer, &mut inner, l, &raw) as usize;
            }
        }
        drop(inner);
        if painted > 0 {
            self.view.queue_draw();
            self.log_tags(&buffer);
        }
        crate::logging::log(&format!(
            "썸네일 반영: {} (다시 칠한 줄 {painted})",
            path.display()
        ));
    }

    /// 블록 단위 줄마다, 줄 전체를 접었을 때(`Hidden` + `Collapse`) GTK에서 그 줄이 글자만으로 차지하는 높이 px.
    ///
    /// GtkTextLayout은 줄 높이를 Pango 논리 높이의 **반올림**(`PANGO_PIXELS`, gtktextlayout.c `display->height`)으로 정한다.
    /// 0.02배 글자의 논리 높이는 글꼴·대체 글꼴·화면 배율에 따라 소수 px이다 (배율 1: 2.00~2.01px, 배율 2: 0.32~0.40px).
    /// 그래서 줄마다 같은 컨텍스트·속성으로 Pango 레이아웃을 만들어 같은 식으로 반올림한다 (올림인 `pixel_size`를 쓰던 첫
    /// 구현은 한글 없는 본문 글꼴이나 배율 2에서 줄마다 1px 크게 잡아, 200행 표 뒤 글이 격자를 201px 덮었다).
    /// 결과는 열쇠(`key`: 줄 글자 전체를 가린 표·이미지 열쇠)별로 캐시한다.
    fn folded_heights(&self, inner: &Inner, lines: Range<usize>, key: u64) -> Rc<[i32]> {
        if let Some(v) = self.folded.borrow().get(&key)
            && v.len() == lines.len()
        {
            return v.clone();
        }
        // TextView가 줄 높이를 재는 바로 그 컨텍스트로 잰다. GTK 4.14 TextView는 화면 배율이 바뀌어도 이 컨텍스트를 바로 바꾸지
        // 않아(스타일·시스템 설정이 바뀔 때만 `gtk_text_view_update_pango_contexts`) 위젯 기본 컨텍스트와 다를 수 있다.
        // 글꼴은 위젯 기본 컨텍스트의 것(CSS 글꼴 = TextView 기본 글자 스타일): 창이 뜨기 전에는 줄 배치 컨텍스트에
        // 아직 CSS 글꼴이 들어가 있지 않다 ("Sans"). 줄 배치는 그 컨텍스트가 아니라 기본 글자 스타일의 글꼴로 한다.
        if self.measured.borrow().is_none() {
            let m = (self.context_serials(), self.metrics());
            *self.measured.borrow_mut() = Some(m);
        }
        let layout = gtk::pango::Layout::new(&self.view.ltr_context());
        layout.set_font_description(self.view.pango_context().font_description().as_ref());
        let attrs = gtk::pango::AttrList::new();
        attrs.insert(gtk::pango::AttrFloat::new_scale(HIDDEN_SCALE));
        attrs.insert(gtk::pango::AttrInt::new_letter_spacing(0));
        layout.set_attributes(Some(&attrs));
        let px = |h: i32| (h.max(0) + gtk::pango::SCALE / 2) / gtk::pango::SCALE;
        let texts: Vec<&str> = lines
            .map(|l| {
                inner
                    .analysis
                    .lines
                    .get(l)
                    .and_then(|ln| inner.text.get(ln.start..ln.end))
                    .unwrap_or("")
            })
            .collect();
        // 줄마다 레이아웃을 만들면 표가 많은 문서에서 첫 칠하기가 눈에 띄게 늘었다: 표 하나를 줄바꿈으로 이어 한 번에 배치하고
        // 줄(문단)마다 논리 높이를 읽는다 (너비 제한이 없어 문단 하나가 배치 줄 하나). 줄 수가 안 맞으면(줄 안의 다른 문단
        // 구분 문자) 줄마다 잰다.
        layout.set_text(&texts.join("\n"));
        let mut v: Vec<i32> = Vec::with_capacity(texts.len());
        let mut it = layout.iter();
        loop {
            v.push(px(it.line_extents().1.height()));
            if !it.next_line() {
                break;
            }
        }
        if v.len() != texts.len() {
            v = texts
                .iter()
                .map(|t| {
                    layout.set_text(t);
                    px(layout.extents().1.height())
                })
                .collect();
        }
        let v: Rc<[i32]> = v.into();
        crate::logging::log(&format!(
            "접은 줄 높이: {}줄 {:?}px",
            v.len(),
            v.iter().min().zip(v.iter().max())
        ));
        let mut cache = self.folded.borrow_mut();
        // 표를 고칠 때마다 열쇠가 바뀐다: 지난 열쇠가 쌓이지 않게 넘치면 비운다 (다시 재는 값은 줄 수에 비례해 싸다).
        if cache.len() >= FOLDED_CACHE {
            cache.clear();
        }
        cache.insert(key, v.clone());
        v
    }

    /// 접은 줄 높이·격자를 잰 Pango 컨텍스트(TextView 줄 배치용 `ltr_context`, 위젯 기본 컨텍스트)와 그 `serial`.
    /// GTK가 컨텍스트를 바꿔 끼우면 `serial`이 같아도 다른 것이라 주소도 본다.
    fn context_serials(&self) -> [usize; 4] {
        let (l, d) = (self.view.ltr_context(), self.view.pango_context());
        [
            l.as_ptr() as usize,
            l.serial() as usize,
            d.as_ptr() as usize,
            d.serial() as usize,
        ]
    }

    /// 접은 줄 높이·격자 크기에 들어가는 컨텍스트 상태 ([`Metrics`]): 글꼴 맵, 글리프 위치 반올림, 본문 글꼴과 그 메트릭,
    /// 시험 글자의 크기 (해상도·힌팅·메트릭 힌팅이 여기에 드러난다).
    fn metrics(&self) -> Metrics {
        let ltr = self.view.ltr_context();
        let def = self.view.pango_context();
        let desc = def.font_description().unwrap_or_default();
        let m = def.metrics(Some(&desc), None);
        let probe = |ctx: &gtk::pango::Context, scale: Option<f64>| {
            let l = gtk::pango::Layout::new(ctx);
            l.set_font_description(Some(&desc));
            if let Some(sc) = scale {
                let a = gtk::pango::AttrList::new();
                a.insert(gtk::pango::AttrFloat::new_scale(sc));
                l.set_attributes(Some(&a));
            }
            l.set_text("|가a😀");
            let e = l.extents().1;
            (e.width(), e.height())
        };
        let tiny = probe(&ltr, Some(HIDDEN_SCALE));
        let full = probe(&ltr, None);
        let grid = probe(&def, None);
        let fm = |c: &gtk::pango::Context| c.font_map().map_or(0, |f| f.as_ptr() as usize);
        let ms = |c: &gtk::pango::Context| c.font_map().map_or(0, |f| f.serial());
        Metrics {
            font_maps: (fm(&ltr), fm(&def)),
            map_serials: (ms(&ltr), ms(&def)),
            round: (
                ltr.is_round_glyph_positions(),
                def.is_round_glyph_positions(),
            ),
            font: desc.to_string(),
            body: [
                m.ascent(),
                m.descent(),
                m.height(),
                m.approximate_char_width(),
            ],
            probe: [tiny.1, full.0, full.1, grid.0, grid.1],
        }
    }

    /// 레이아웃 단계마다 (`attach_anchor`, GTK가 스타일을 갱신하고 크기를 배정한 뒤, 그리기 전): 잰 뒤 Pango 컨텍스트가
    /// 높이에 드러나게 바뀌었으면(화면 배율·글꼴·힌팅·DPI) 접은 줄 높이·격자·이미지 자리·원문 표 여백을 다시 재고, 이미 칠한
    /// 블록 단위 줄 중 자리가 달라진 줄만 지금 다시 칠한 뒤 같은 프레임에서 다시 배정받게 한다 — 바뀐 컨텍스트로 그리는 첫
    /// 프레임부터 자리가 맞다. 화면 맨 위 줄 위치는 다음 레이아웃 단계에서 되돌린다 (`restore_anchor`: 화면 위 줄 높이가 바뀌면
    /// GTK의 화면 고정 보정이 줄마다 위 여백만큼 밀었다). 다시 칠했으면 `true` (docs/DEV.md 9절 "표 격자").
    fn remeasure(&self) -> bool {
        let t0 = Instant::now();
        let now = self.context_serials();
        let measured = self.measured.borrow().clone();
        let metrics = match measured {
            Some((serials, old)) if serials != now => {
                let new = self.metrics();
                if new == old {
                    // 높이와 상관없는 변경 (창이 뜰 때 줄 배치 컨텍스트에 CSS 글꼴이 들어감 등).
                    *self.measured.borrow_mut() = Some((now, new));
                    false
                } else {
                    true
                }
            }
            _ => false,
        };
        // 편집 영역 너비가 바뀌었으면(창이 처음 뜰 때 포함: 그 전 칠하기는 너비 제한 없이 쟀다) 화면에 보이는 블록 단위만 지금
        // 다시 칠한다. 격자는 그릴 때 새 너비로 다시 만들어지므로, 유휴 시간의 다시 훑기(`resweep`)를 기다리면 그사이 프레임에서
        // 격자와 줄 자리가 어긋났다. 나머지 줄은 그 다시 훑기가 칠한다.
        let w = self.view.width();
        let widened = w > 0 && self.layout_width.replace(w) != w;
        if !metrics && !widened {
            return false;
        }
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return false;
        };
        if metrics {
            *self.measured.borrow_mut() = None;
            self.folded.borrow_mut().clear();
            self.blocks.borrow_mut().clear();
            self.raw_pads.borrow_mut().clear();
            self.images.clear_blocks();
            *self.font_base.borrow_mut() = None;
        }
        if inner.text_dirty {
            // 곧 render가 모두 다시 칠한다.
            return false;
        }
        let near = if metrics {
            0..inner.applied.len()
        } else {
            let raw = inner.raw.clone();
            self.near_lines(&inner.analysis, &raw, inner.applied.len())
        };
        let v = &self.view;
        let vis = v.visible_rect();
        // 화면 맨 위 줄: 글꼴 지표가 바뀌었으면(DPI 등) 지난번 그린 화면의 것. 이번 프레임에는 GTK가 모든 줄을 무효로 하고
        // 우리보다 먼저 화면 줄을 다시 재며(GtkRoot 레이아웃 처리기) 화면을 이미 밀어 놓아, 지금 화면 위 줄을 잡으면 그 밀린
        // 자리를 지켰다 (5천 줄 문서 +19px, 2만 줄 +75px).
        let (top, rel) = self
            .painted_top
            .get()
            .filter(|_| metrics)
            .unwrap_or_else(|| {
                let (top_it, _) = v.line_at_y(vis.y());
                (top_it.line(), v.line_yrange(&top_it).0 - vis.y())
            });
        // 너비만 바뀌었으면 화면 아래 밖에서 시작하는 단위는 유휴 다시 훑기에 맡긴다: 그리지도 않고 화면 위 줄 자리에도 상관없다
        // (창 크기를 끄는 동안 프레임마다 격자를 만들지 않게).
        let buffer = v.buffer();
        let below = |start: usize| {
            !metrics
                && buffer
                    .iter_at_line(start as i32)
                    .is_some_and(|it| v.line_yrange(&it).0 >= vis.y() + vis.height())
        };
        let lines: Vec<usize> = inner
            .analysis
            .units
            .iter()
            .filter(|u| u.block.is_some())
            .map(|u| inner.analysis.block_lines(u))
            .filter(|ls| ls.start < near.end && ls.end > near.start)
            .filter(|ls| !below(ls.start))
            .flatten()
            .filter(|l| inner.applied.get(*l).is_some_and(|a| a.is_some()))
            .collect();
        let raw = inner.raw.clone();
        let mut painted = 0;
        let mut first = None;
        for l in lines {
            if self.paint_line(&buffer, &mut inner, l, &raw) {
                painted += 1;
                first.get_or_insert(l as i32);
            }
        }
        drop(inner);
        if painted > 0 {
            self.remeasured_at.set(Some(Instant::now()));
            // 화면 맨 위 줄을 그 자리에 (커서 줄 고정이 걸려 있으면 그것을 따른다). 그 위에서 다시 칠한 첫 줄부터 위에서
            // 아래로 지금 재게 한다(`restore_anchor`): 안 그러면 GTK가 그 줄들을 유휴 시간에 재는 동안 화면 위에서 시작한
            // 격자가 아직 추정인 받침 줄 자리에 그려지고(너비 변경 뒤 1~3프레임), 잴 때마다 화면이 위 여백만큼 밀렸다.
            if self.anchor.get().is_none() {
                self.anchor.set(Some((top, rel)));
                // 지난 프레임 뒤 키로 커서가 움직였다: GTK가 미뤄 둔 커서 스크롤은 다시 칠한 줄을 아직 재지 않은 높이로
                // 계산하므로, 화면 맨 위 줄을 되돌린 다음 커서를 직접 보이게 한다 (`reveal_cursor`).
                if self.cursor_key.get().is_some() {
                    self.follow_cursor.set(true);
                }
            }
            if let Some(f) = first.filter(|f| *f <= top) {
                self.walk_from
                    .set(Some(self.walk_from.get().map_or(f, |w| w.min(f))));
            }
            // 프레임 시계는 레이아웃 단계를 요청이 없어질 때까지(최대 4번) 되풀이한다: 이번 프레임 안에서 다시 잰다.
            v.queue_allocate();
            if let Some(c) = v.frame_clock() {
                c.request_phase(gtk::gdk::FrameClockPhase::LAYOUT);
            }
        }
        if metrics {
            crate::logging::log(&format!(
                "접은 줄 높이 다시 잼: 배율 {}, 다시 칠한 줄 {painted}, 화면 맨 위 줄 {top} ({:.2}ms)",
                v.scale_factor(),
                t0.elapsed().as_secs_f64() * 1000.0
            ));
        } else if painted > 0 {
            crate::logging::log(&format!(
                "너비 {w}: 보이는 블록 줄 {painted}개 다시 칠함 ({:.2}ms)",
                t0.elapsed().as_secs_f64() * 1000.0
            ));
        }
        painted > 0
    }

    /// 편집 영역 너비: 크기를 배정받기 전(창이 뜨기 전 첫 칠하기)에는 짐작([`ViewOpts::width_hint`]). 짐작이 맞으면 창이 뜰 때
    /// 격자를 다시 만들지 않는다 (`remeasure`의 너비 비교, 그리기의 `last_width`). 틀리면 그 둘이 고친다.
    fn view_width(&self) -> i32 {
        let w = self.view.width();
        if w > 0 { w } else { self.width_hint }
    }

    fn font_base(&self) -> Rc<FontBase> {
        if let Some(f) = self.font_base.borrow().as_ref() {
            return f.clone();
        }
        let ctx = self.view.pango_context();
        let body = ctx.font_description().unwrap_or_default();
        let fonts = crate::theme::fonts();
        let f = Rc::new(FontBase {
            body,
            mono_family: fonts.mono_pango(),
            size_px: fonts.size as f64 * self.font_scale,
        });
        *self.font_base.borrow_mut() = Some(f.clone());
        f
    }

    /// 단위 `uid`의 블록 표시물 (`r`: 받침 줄의 결과, 왼쪽 여백을 정하는 데 씀).
    fn block_for(
        &self,
        analysis: &Analysis,
        uid: u32,
        r: &LineRender,
    ) -> Option<Rc<dyn BlockView>> {
        let unit = analysis.unit(uid)?;
        let w = self.view_width();
        let avail = (w > 0).then(|| w - left_margin(r, self.margin) - self.margin);
        let base = self.font_base();
        if unit.kind == UnitKind::Image {
            return self.images.block(
                analysis.image(unit)?,
                &self.view.pango_context(),
                &base,
                avail,
            );
        }
        let accent = self.colors.borrow().accent;
        let active = self
            .grid
            .borrow()
            .as_ref()
            .filter(|g| g.lines.start == unit.lines.start)
            .map(|g| g.active.clone());
        self.blocks.borrow_mut().get(
            analysis,
            unit,
            &self.view.pango_context(),
            &base,
            &accent,
            avail,
            active.as_ref(),
        )
    }

    /// 격자 편집 상태 (TBL-5): 선택 두 끝(`ins_line`·`sel_line`)이 같은 격자 표(D32로 원문인 큰 표, 리스트 항목 안 표 빼고) 안이면
    /// 그 표와 커서가 든 칸.
    fn grid_state(
        inner: &Inner,
        ins_line: usize,
        ins_byte: usize,
        sel_line: usize,
    ) -> Option<GridEdit> {
        let a = &inner.analysis;
        let uid = a.block_unit_of(ins_line)?;
        let u = a.unit(uid)?;
        if u.kind != UnitKind::Table || !u.lines.contains(&sel_line) {
            return None;
        }
        let table = a.table(u)?;
        let texts: Vec<&str> = u
            .lines
            .clone()
            .map(|l| {
                a.line_bytes(l)
                    .and_then(|r| inner.text.get(r))
                    .unwrap_or("")
            })
            .collect();
        if !table_edit::editable(&texts) {
            return None;
        }
        let rel = ins_line - u.lines.start;
        let g = table_edit::grid_cell(&texts, rel, ins_byte)?;
        let row = table.row_of_line(u.lines.start + g.line)?;
        let line = u.lines.start + g.line;
        let snap = table_edit::snap(&texts, rel, ins_byte)
            .filter(|&(l, b)| (l, b) != (rel, ins_byte))
            .map(|(l, b)| (u.lines.start + l, b));
        Some(GridEdit {
            lines: u.lines.clone(),
            active: Active {
                row,
                col: g.cell,
                raw: texts[g.line][g.span.clone()].to_string(),
                start: g.span.start as u32,
                preedit: None,
            },
            line,
            span: g.span,
            snap,
        })
    }

    /// 격자 편집 중인 표의 줄 범위 (TBL-5). 표 안 키(ui/table_tools.rs)가 칸 이동 규칙을 쓸지 정한다.
    /// 밀린 다시 칠하기가 있으면 먼저 한다 (방금 친 글자·새 행이 반영되게).
    pub fn grid_editing(&self) -> Option<Range<usize>> {
        if self.scheduled.get() && !self.state.composing() {
            self.scheduled.set(false);
            self.render();
        }
        self.grid.borrow().as_ref().map(|g| g.lines.clone())
    }

    /// 줄 `first`에서 시작하는 표 격자의 테두리 상자 (버퍼 좌표 x, y, 너비, 높이). 격자로 그려지지 않았으면 `None` (TBL-8 막대 자리).
    pub fn table_box(&self, first: usize) -> Option<(i32, i32, i32, i32)> {
        let inner = self.inner.try_borrow().ok()?;
        let uid = inner.analysis.block_unit_of(first)?;
        let unit = inner.analysis.unit(uid)?;
        if unit.kind != UnitKind::Table || unit.lines.start != first {
            return None;
        }
        let p = inner.applied.get(first)?.as_ref()?;
        if p.block_h <= 0 || p.r.raw {
            return None;
        }
        let b = self.block_for(&inner.analysis, uid, &p.r)?;
        let (gx, gy, gw, gh) = b.grid_box()?;
        let it = self.view.buffer().iter_at_line(first as i32)?;
        let (top, _) = self.view.line_yrange(&it);
        let x = self.view.iter_location(&it).x();
        Some((
            x + gx.round() as i32,
            top + gy.round() as i32,
            gw.round() as i32,
            gh.round() as i32,
        ))
    }

    /// 표 밖에서 `↑`·`↓`로 격자 표에 들어갈 자리 (TBL-5): 표 줄 `line`(들어갈 행)에서 버퍼 x좌표 `x` 아래 칸의 원문 위치.
    /// 격자 편집할 수 없는 표(원문으로 보이는 큰 표, 리스트 항목 안 표)면 `None` (GTK 기본 이동).
    pub fn grid_entry(&self, line: usize, x: i32) -> Option<(usize, u32)> {
        let (first, texts) = self.grid_lines(line)?;
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        if !table_edit::editable(&refs) {
            return None;
        }
        let inner = self.inner.try_borrow().ok()?;
        let uid = inner.analysis.block_unit_of(first)?;
        let p = inner.applied.get(first)?.as_ref()?;
        if p.block_h <= 0 || p.r.raw {
            return None;
        }
        let b = self.block_for(&inner.analysis, uid, &p.r)?;
        let y = b.line_y(line - first)? + 2;
        let it = self.view.buffer().iter_at_line(first as i32)?;
        let x0 = self.view.iter_location(&it).x();
        let (rel, byte) = b.hit((x - x0) as f64, y as f64);
        Some((first + rel, byte))
    }

    /// 그릴 격자 편집 상태 (캐럿·선택·조합 글자, [`CellEdit`]).
    fn cell_edit(&self, buffer: &gtk::TextBuffer, g: &GridEdit) -> CellEdit {
        let ins = buffer.iter_at_mark(&buffer.get_insert());
        let bound = buffer.iter_at_mark(&buffer.selection_bound());
        // 활성 칸의 지금 글자: 조합 중에는 다시 칠하지 않아(MD-R5) 격자가 늦을 수 있다 (그사이 확정된 한글).
        let (span, text) = match LineText::get(buffer, g.line as i32) {
            Some(lt) => {
                let line = &lt.text[..lt.content];
                let row = table_edit::parse_row(line);
                match row.cells.get(g.active.col) {
                    Some(c) => {
                        // 커서가 이 줄이면 친 공백 위 커서까지 (`table_edit::cell_span_at`, 다시 칠하기와 같은 범위).
                        let span = if ins.line().max(0) as usize == g.line {
                            table_edit::cell_span_at(line, c, ins.line_index().max(0) as usize)
                        } else {
                            table_edit::cell_span(line, c)
                        };
                        let t = &line[span.clone()];
                        (span.clone(), (t != g.active.raw).then(|| t.to_string()))
                    }
                    None => (g.span.clone(), None),
                }
            }
            None => (g.span.clone(), None),
        };
        let in_cell = |it: &gtk::TextIter| {
            let b = it.line_index().max(0) as usize;
            (it.line().max(0) as usize == g.line && span.start <= b && b <= span.end)
                .then(|| b - span.start)
        };
        let caret = in_cell(&ins);
        let mut sel = None;
        let mut marks = Vec::new();
        if ins != bound {
            match (caret, in_cell(&bound)) {
                (Some(a), Some(b)) => sel = Some(a.min(b)..a.max(b)),
                _ => {
                    // 여러 칸에 걸친 선택: 줄마다 선택된 원문 범위 (격자가 찾기 결과처럼 칠한다).
                    let (a, z) = if ins.offset() < bound.offset() {
                        (ins, bound)
                    } else {
                        (bound, ins)
                    };
                    for line in a.line().max(0) as usize..=z.line().max(0) as usize {
                        let start = if line == a.line() as usize {
                            a.line_index().max(0) as u32
                        } else {
                            0
                        };
                        let end = if line == z.line() as usize {
                            z.line_index().max(0) as u32
                        } else {
                            u32::MAX
                        };
                        if line >= g.lines.start && line < g.lines.end {
                            marks.push((line - g.lines.start, start..end));
                        }
                    }
                }
            }
        }
        let preedit = self.state.ime.pending();
        CellEdit {
            caret,
            sel,
            marks,
            preedit,
            text,
        }
    }

    /// 원문 상태 표 줄의 칸 맞춤 여백 (TBL-3): 칸 끝 글자에 `letter-spacing`을 더해 파이프 위치를 맞춘다.
    /// 글자 너비는 원문 표 글꼴(고정폭 13px, 한글은 대체 글꼴)로 Pango가 잰다.
    fn raw_table_pads(&self, analysis: &Analysis, line: usize) -> Pads {
        let Some(uid) = analysis.block_unit_of(line) else {
            return Vec::new();
        };
        let Some(unit) = analysis.unit(uid) else {
            return Vec::new();
        };
        let Some(table) = analysis.table(unit) else {
            return Vec::new();
        };
        let key = table.key;
        let cached = self.raw_pads.borrow().get(&key).cloned();
        let all = match cached {
            Some(v) => v,
            None => {
                let v = Rc::new(self.measure_raw_pads(unit.lines.clone()));
                let mut c = self.raw_pads.borrow_mut();
                if c.len() > 16 {
                    c.clear();
                }
                c.insert(key, v.clone());
                v
            }
        };
        all.get(line - unit.lines.start)
            .cloned()
            .unwrap_or_default()
    }

    fn measure_raw_pads(&self, lines: Range<usize>) -> Vec<Pads> {
        let buffer = self.view.buffer();
        let base = self.font_base();
        let mut desc = base.body.clone();
        desc.set_family(&base.mono_family);
        let size = (desc.size() as f64 * TABLE_SCALE).round();
        if desc.is_size_absolute() {
            desc.set_absolute_size(size);
        } else {
            desc.set_size(size as i32);
        }
        let layout = gtk::pango::Layout::new(&self.view.pango_context());
        layout.set_font_description(Some(&desc));
        let mut texts = Vec::new();
        for l in lines {
            let Some(a) = buffer.iter_at_line(l as i32) else {
                texts.push(String::new());
                continue;
            };
            let mut b = a;
            if !b.ends_line() {
                b.forward_to_line_end();
            }
            texts.push(buffer.text(&a, &b, true).to_string());
        }
        let segs: Vec<Vec<Range<usize>>> = texts
            .iter()
            .map(|t| crate::table::row_segments(t))
            .collect();
        let mut widths = Vec::new();
        let mut pipes = Vec::new();
        for (t, ss) in texts.iter().zip(&segs) {
            widths.push(
                ss.iter()
                    .map(|s| {
                        layout.set_text(&t[s.clone()]);
                        layout.extents().1.width() as f64 / gtk::pango::SCALE as f64
                    })
                    .collect::<Vec<_>>(),
            );
            pipes.push(
                ss.iter()
                    .map(|s| t.as_bytes().get(s.end) == Some(&b'|'))
                    .collect::<Vec<_>>(),
            );
        }
        let pads = crate::table::raw_pads(&widths, &pipes);
        texts
            .iter()
            .zip(&segs)
            .zip(&pads)
            .map(|((t, ss), ps)| {
                let mut out = Vec::new();
                for (s, &p) in ss.iter().zip(ps) {
                    if p > 0 && s.end > s.start {
                        pad_segment(&t[s.clone()], s.start as u32, p, &mut out);
                    }
                }
                out
            })
            .collect()
    }

    /// 디버그: `LMP_LOG_TAGS=1`이면 태그 상태를 로그에 남긴다 (통합 테스트가 원문/렌더링 상태를 확인하는 데 씀).
    /// 형식: `[줄:줄안바이트 '글자' ["태그", ...]]` 태그 경계마다.
    fn log_tags(&self, buffer: &gtk::TextBuffer) {
        if !(crate::logging::enabled() && std::env::var_os("LMP_LOG_TAGS").is_some()) {
            return;
        }
        let mut it = buffer.start_iter();
        let mut out = String::new();
        loop {
            let names: Vec<String> = it
                .tags()
                .iter()
                .filter_map(|t| t.name().map(|n| n.to_string()))
                .collect();
            out.push_str(&format!(
                "[{}:{} {:?} {:?}]",
                it.line(),
                it.line_index(),
                it.char(),
                names
            ));
            if !it.forward_to_tag_toggle(None::<&gtk::TextTag>) {
                break;
            }
        }
        crate::logging::log(&format!("태그 {out}"));
    }

    fn apply_line(
        &self,
        buffer: &gtk::TextBuffer,
        line: usize,
        p: &Painted,
        base: u8,
        next_painted: bool,
    ) {
        let li = line as i32;
        let Some(start) = buffer.iter_at_line(li) else {
            return;
        };
        let mut end = start;
        if !end.forward_line() {
            end = buffer.end_iter();
        }
        self.clear_tags(buffer, &start, &end, next_painted);
        buffer.apply_tag(&self.base_tags[base as usize], &start, &end);
        let Some(lt) = LineText::get(buffer, li) else {
            return;
        };
        if let Some(t) = &self.blank_tag
            && p.r.spans.is_empty()
            && p.block_h == 0
            && p.fold_h == 0
            && lt.text.trim().is_empty()
        {
            buffer.apply_tag(t, &start, &end);
        }
        let at = |off: u32| lt.iter(buffer, off, lt.text.len(), "칠하기");
        for s in &p.r.spans {
            let Some(tag) = self.tags.get(&s.style) else {
                continue;
            };
            buffer.apply_tag(tag, &at(s.start), &at(s.end));
        }
        if p.note {
            buffer.apply_tag(&self.note_tag, &start, &end);
        }
        if p.block_h > 0 {
            let tag = self.pool_tag(&self.height_tags, p.block_h, "lmp-blockh", |t, v| {
                t.set_pixels_above_lines(v);
            });
            buffer.apply_tag(&tag, &start, &end);
        }
        if p.fold_h > 0 {
            let tag = self.pool_tag(&self.fold_tags, p.fold_h, "lmp-foldh", |t, v| {
                t.set_pixels_above_lines(v);
            });
            buffer.apply_tag(&tag, &start, &end);
        }
        for &(a, b, px) in &p.pads {
            let tag = self.pool_tag(&self.pad_tags, px, "lmp-pad", |t, v| {
                t.set_letter_spacing(v * gtk::pango::SCALE);
            });
            buffer.apply_tag(&tag, &at(a), &at(b));
        }
    }

    /// 격자 편집 중이면 커서가 있는 숨긴 표 줄(`line`)에만 조합 글자 크기 태그를 두고, 아니면 뗀다 (D67).
    ///
    /// GTK(4.14 `add_preedit_attrs`)는 조합 글자에 줄의 글꼴(`style->font`)만 넣고 배율(`font_scale`)은 넣지 않아, 숨긴 줄
    /// (×[`HIDDEN_SCALE`])에서도 조합 글자가 제 크기로 놓였다: 줄이 높아져 아래 글이 내려가고, 입력기가 준 모양
    /// (ibus-hangul: 검은 바탕 흰 글자)이 표 위에 보였다. 이 태그는 배율을 되돌리고(×50) 글자 크기를 그만큼 줄인다(×0.02):
    /// 줄 글자는 크기가 같고(0.02×50은 정확히 1.0, 줄인 크기는 Pango처럼 정수로 버린다) 조합 글자만 작아진다.
    fn place_ime_tag(&self, buffer: &gtk::TextBuffer, line: Option<usize>) {
        let tag = &self.ime_tag;
        if let Some(desc) = self.view.pango_context().font_description() {
            let key = (desc.size(), desc.is_size_absolute());
            if key.0 > 0 && self.ime_font.get() != Some(key) {
                self.ime_font.set(Some(key));
                let mut small = gtk::pango::FontDescription::new();
                let size = f64::from(key.0) * HIDDEN_SCALE;
                if key.1 {
                    small.set_absolute_size(size);
                } else {
                    small.set_size(size as i32);
                }
                tag.set_font_desc(Some(&small));
            }
        }
        // 줄인 글자 크기 없이 배율만 넣으면 숨긴 줄 글자가 제 크기가 된다.
        let want = line
            .filter(|_| self.ime_font.get().is_some())
            .and_then(|l| {
                let s = buffer.iter_at_line(l as i32)?;
                let mut e = s;
                e.forward_line(); // 마지막 줄이면 버퍼 끝
                Some((s.offset(), e.offset()))
            });
        let mut it = buffer.start_iter();
        let present = it.starts_tag(Some(tag)) || it.forward_to_tag_toggle(Some(tag));
        let single = present.then(|| {
            let s = it.offset();
            it.forward_to_tag_toggle(Some(tag));
            let e = it.offset();
            (!it.forward_to_tag_toggle(Some(tag))).then_some((s, e))
        });
        if (!present && want.is_none()) || (want.is_some() && single.flatten() == want) {
            return;
        }
        if present {
            buffer.remove_tag(tag, &buffer.start_iter(), &buffer.end_iter());
        }
        if let Some((s, e)) = want {
            buffer.apply_tag(tag, &buffer.iter_at_offset(s), &buffer.iter_at_offset(e));
        }
    }

    /// 줄의 태그를 모두 뗀다 (버퍼의 태그는 모두 프리뷰 것).
    ///
    /// `gtk_text_buffer_remove_all_tags`는 범위 안 태그 경계를 `forward_to_tag_toggle(NULL)`로 찾는데, 태그를 정하지 않은
    /// 찾기는 B-트리의 태그 요약을 못 써 다음 경계가 나올 때까지 **줄을 하나씩** 넘긴다. 아래가 아직 칠하지 않은 줄뿐이면
    /// (창이 뜨기 전 첫 칠하기, 큰 삽입으로 생긴 줄) 줄마다 문서 끝까지 훑어 전체가 줄 수의 제곱이 됐다
    /// (4,000줄 275ms, 16,000줄 4.2초, 40,000줄 26초). 다음 줄이 칠해져 있으면 그 시작에 바탕 태그 경계가 있어 바로 멈추므로
    /// 그대로 쓰고, 아니면 태그마다 따로 찾는다 (태그를 정한 찾기는 B-트리 요약으로 건너뛴다).
    fn clear_tags(
        &self,
        buffer: &gtk::TextBuffer,
        start: &gtk::TextIter,
        end: &gtk::TextIter,
        next_painted: bool,
    ) {
        if next_painted {
            buffer.remove_all_tags(start, end);
            return;
        }
        let on = start.tags();
        let pools = [
            self.height_tags.borrow(),
            self.fold_tags.borrow(),
            self.pad_tags.borrow(),
        ];
        let all = self
            .base_tags
            .iter()
            .chain(self.tags.values())
            .chain(self.blank_tag.iter())
            .chain([&self.note_tag, &self.ime_tag])
            .chain(pools.iter().flat_map(|p| p.values()));
        for t in all {
            let mut it = *start;
            if on.contains(t) || (it.forward_to_tag_toggle(Some(t)) && it < *end) {
                buffer.remove_tag(t, start, end);
            }
        }
    }

    /// 값마다 하나씩 만드는 태그 (블록 높이, 칸 여백). 나중에 만든 태그라 우선순위가 가장 높다.
    fn pool_tag(
        &self,
        pool: &RefCell<HashMap<i32, gtk::TextTag>>,
        v: i32,
        prefix: &str,
        set: impl Fn(&gtk::TextTag, i32),
    ) -> gtk::TextTag {
        if let Some(t) = pool.borrow().get(&v) {
            return t.clone();
        }
        let t = gtk::TextTag::new(Some(&format!("{prefix}-{v}")));
        set(&t, v);
        self.view.buffer().tag_table().add(&t);
        pool.borrow_mut().insert(v, t.clone());
        t
    }

    /// 설정이 바뀌었다 (열린 편집 창에 바로 반영, SET-7): 고정폭 글꼴·글자 크기([`crate::theme::fonts`]), 문법 강조,
    /// 코드 블록 접기 기준. 고정폭 태그의 글꼴을 바꾸고 글꼴에 매인 캐시(격자·접은 줄 높이·원문 표 여백·이미지 자리·토큰)를
    /// 버린 뒤 문서 전체를 다시 칠한다 (글을 고친 것처럼: 결과가 달라진 줄만 태그를 다시 붙인다). 본문 글꼴·크기는 CSS가
    /// 바꾸고, Pango 컨텍스트가 바뀐 프레임에 [`Self::remeasure`]가 따라간다.
    pub fn reconfigure(self: &Rc<Self>, syntax: bool, fold_code: usize) {
        let mono = crate::theme::fonts().mono_pango();
        for s in [
            Style::Table,
            Style::CodeBlock,
            Style::CodeFence,
            Style::Code,
            Style::TaskBox,
            Style::RawMarker,
        ] {
            if let Some(t) = self.tags.get(&s) {
                t.set_family(Some(&mono));
            }
        }
        self.syntax_on.set(syntax);
        if !self.read_only {
            self.fold_code.set(fold_code);
        }
        *self.syntax.borrow_mut() = crate::syntax::Cache::default();
        self.blocks.borrow_mut().clear();
        self.folded.borrow_mut().clear();
        self.raw_pads.borrow_mut().clear();
        self.images.clear_blocks();
        *self.font_base.borrow_mut() = None;
        if let Ok(mut inner) = self.inner.try_borrow_mut() {
            inner.text_dirty = true;
        }
        crate::logging::log(&format!(
            "프리뷰 설정 바뀜: 문법 강조 {syntax}, 접기 {}, 고정폭 {mono}",
            self.fold_code.get()
        ));
        self.view.queue_draw();
        self.schedule();
    }

    /// 테마가 바뀌면 태그 색과 장식 색을 바꾼다.
    pub fn set_palette(&self, p: &Palette) {
        *self.colors.borrow_mut() = Colors::new(p);
        // 표 격자의 링크 색은 레이아웃에 들어 있다: 다시 만든다.
        self.blocks.borrow_mut().clear();
        self.folded.borrow_mut().clear();
        self.images.clear_blocks();
        let fg = |s: Style, c: &str| {
            if let Some(t) = self.tags.get(&s) {
                t.set_foreground_rgba(Some(&rgba(c)));
            }
        };
        fg(Style::Syntax, p.syntax);
        fg(Style::LinkPath, p.link_path);
        fg(Style::Muted, p.muted);
        fg(Style::CodeFence, p.syntax);
        fg(Style::Link, p.accent);
        fg(Style::Comment, p.muted);
        for d in 1..=3 {
            fg(Style::Quote(d), p.muted);
        }
        if let Some(t) = self.tags.get(&Style::Code) {
            // 반투명 (편집 영역 배경 위에서는 code_bg): 태그 배경은 찾기 결과 위에 그려지므로 가리지 않게 (EDIT-9).
            t.set_background_rgba(Some(&rgba(&crate::theme::code_tag_bg(p))));
        }
        for (tok, c) in [
            (Tok::Keyword, p.syn_keyword),
            (Tok::Str, p.syn_string),
            (Tok::Comment, p.syn_comment),
            (Tok::Num, p.syn_number),
            (Tok::Type, p.syn_type),
            (Tok::Func, p.syn_func),
        ] {
            fg(Style::Syn(tok), c);
        }
        self.view.queue_draw();
    }

    /// 찾기 결과를 칠한다 (EDIT-9). `None`이면 지운다.
    pub fn set_find_marks(&self, marks: Option<Rc<FindMarks>>) {
        *self.find.borrow_mut() = marks;
        self.view.queue_draw();
    }

    /// 줄 `line`이 든 블록 단위 (표 편집 TBL-7·8): (줄 범위, 종류). 분석이 지금 버퍼보다 늦으면(편집 뒤 다시 칠하기 전,
    /// 조합 중) `None`이고, 분석은 지금 것이지만 그 줄이 여러 줄 단위가 아니면 `Some(None)`.
    pub fn unit_at(&self, line: usize) -> Option<Option<(Range<usize>, UnitKind)>> {
        let inner = self.inner.try_borrow().ok()?;
        if inner.text_dirty {
            return None;
        }
        Some(
            inner
                .analysis
                .unit_of(line)
                .map(|u| (u.lines.clone(), u.kind)),
        )
    }

    /// 프로그램이 선택을 옮겼다 (찾기의 다음·이전 결과, EDIT-9): 커서 이동 키처럼 다룬다. 선택이 화면 밖으로 가며 표가 원문이
    /// 되면 다시 칠한 뒤 그 사이를 재며 커서(선택 끝)를 보이게 한다 ([`Self::render`]의 `keyed`). 스크롤은 부르는 쪽이 한다.
    pub fn follow_selection(&self) {
        self.keyed_render.set(true);
        self.cursor_key.set(Some(gtk::MovementStep::DisplayLines));
    }

    /// 화면 위 여백을 `px`만큼 늘린다: 문서 맨 위 줄이 찾기 상자에 가려 더 위로 스크롤할 수 없을 때 (VS Code처럼, EDIT-9).
    /// 늘린 여백은 그만큼 아래로 스크롤하면 접힌다 ([`Self::fold_extras`]).
    pub fn add_top_room(&self, px: i32) {
        if px > 0 {
            self.set_top_extra(self.top_extra.get() + px);
        }
    }

    /// [`Self::add_top_room`]으로 늘린 위 여백을 거둔다 (찾기 상자를 닫음). 그새 스크롤로 접혔으면 남은 만큼만. 그만큼 아래로
    /// 스크롤해 있으면 화면은 그대로 둔다.
    pub fn release_top_room(&self, px: i32) {
        let cut = px.min(self.top_extra.get());
        if cut <= 0 {
            return;
        }
        self.set_top_extra(self.top_extra.get() - cut);
        if let Some(adj) = self.view.vadjustment()
            && adj.value() >= cut as f64
        {
            adj.set_value(adj.value() - cut as f64);
        }
    }

    /// 보이는 줄(시작 iter `it`)의 찾기 결과를 칠한다. 글자 자리가 없는(숨긴 기호뿐인) 결과는 건너뛴다.
    fn paint_find_line(
        &self,
        view: &gtk::TextView,
        buffer: &gtk::TextBuffer,
        it: &gtk::TextIter,
        marks: &FindMarks,
        color: &gdk::RGBA,
        snap: &gtk::Snapshot,
    ) {
        let ls = it.offset().max(0) as usize;
        let mut end = *it;
        if !end.ends_line() {
            end.forward_to_line_end();
        }
        let le = end.offset().max(0) as usize;
        let first = marks.hits.partition_point(|h| h.end <= ls);
        for (i, h) in marks.hits.iter().enumerate().skip(first) {
            if h.start >= le {
                break;
            }
            if Some(i) == marks.current {
                continue;
            }
            let (a, b) = (h.start.max(ls), h.end.min(le));
            let mut c = buffer.iter_at_offset(a as i32);
            let mut runs: Vec<(i32, i32, i32, i32)> = Vec::new();
            while (c.offset().max(0) as usize) < b && !c.ends_line() {
                let r = view.iter_location(&c);
                match runs.last_mut() {
                    Some(last) if last.2 == r.y() => {
                        last.1 = last.1.max(r.x() + r.width());
                        last.3 = last.3.max(r.height());
                    }
                    _ => runs.push((r.x(), r.x() + r.width(), r.y(), r.height())),
                }
                if !c.forward_char() {
                    break;
                }
            }
            for (x0, x1, y, hh) in runs {
                if x1 - x0 < 1 || hh < 4 {
                    continue;
                }
                fill_rounded(
                    snap,
                    x0 as f32 - 1.0,
                    y as f32,
                    (x1 - x0) as f32 + 2.0,
                    hh as f32,
                    2.0,
                    color,
                );
            }
        }
    }

    /// 블록 단위(`lines`)의 줄마다 찾기 결과의 줄 안 바이트 범위 (단위 첫 줄부터 센 줄). 격자에 칠한다.
    fn block_marks(
        buffer: &gtk::TextBuffer,
        lines: &Range<usize>,
        marks: &FindMarks,
    ) -> Vec<(usize, Range<u32>)> {
        let mut out = Vec::new();
        for line in lines.clone() {
            let (Some(lt), Some(it)) = (
                LineText::get(buffer, line as i32),
                buffer.iter_at_line(line as i32),
            ) else {
                continue;
            };
            let ls = it.offset().max(0) as usize;
            let le = ls + lt.text.chars().count();
            let first = marks.hits.partition_point(|h| h.end <= ls);
            let byte_at = |ci: usize| {
                lt.text
                    .char_indices()
                    .nth(ci)
                    .map_or(lt.text.len(), |(b, _)| b) as u32
            };
            for h in marks.hits.iter().skip(first) {
                if h.start >= le {
                    break;
                }
                let (a, b) = (h.start.max(ls) - ls, h.end.min(le) - ls);
                if a < b {
                    out.push((line - lines.start, byte_at(a)..byte_at(b)));
                }
            }
        }
        out
    }

    /// 접은 코드 블록 줄(`lines`) 안 찾기 결과 (MD-14): 결과마다 빈 항목 하나 (막대는 개수만 쓴다). 결과는 앞에서부터
    /// 차례라 글자 위치로 둘로 나눠 찾는다 (긴 블록이라도 줄마다 읽지 않음).
    fn fold_marks(
        buffer: &gtk::TextBuffer,
        lines: &Range<usize>,
        marks: &FindMarks,
    ) -> Vec<(usize, Range<u32>)> {
        let Some(a) = buffer.iter_at_line(lines.start as i32) else {
            return Vec::new();
        };
        let end = buffer
            .iter_at_line(lines.end as i32)
            .unwrap_or_else(|| buffer.end_iter());
        let (a, b) = (a.offset().max(0) as usize, end.offset().max(0) as usize);
        let first = marks.hits.partition_point(|h| h.end <= a);
        let last = marks.hits.partition_point(|h| h.start < b);
        vec![(0, 0..0); last.saturating_sub(first)]
    }

    // --- 장식 그리기 ----------------------------------------------------------

    fn paint(&self, view: &gtk::TextView, layer: gtk::TextViewLayer, snap: &gtk::Snapshot) {
        if layer == gtk::TextViewLayer::AboveText {
            self.paint_above(view, snap);
            return;
        }
        let Ok(inner) = self.inner.try_borrow() else {
            return;
        };
        let c = self.colors.borrow();
        let buffer = view.buffer();
        self.cursor_key.set(None);
        {
            let vis = view.visible_rect();
            let (it, _) = view.line_at_y(vis.y());
            self.painted_top
                .set(Some((it.line(), view.line_yrange(&it).0 - vis.y())));
        }
        let width = view.width() as f32;
        if view.width() != self.last_width.get() {
            // 너비가 바뀌면 블록(넓은 표의 줄바꿈) 크기가 달라질 수 있다: 다시 훑는다.
            self.last_width.set(view.width());
            // 처음 너비를 알게 됐을 때도 (창을 띄우기 전에는 너비 제한 없이 쟀다).
            if self.blocks.borrow().len() > 0 || self.images.has_blocks() {
                self.resweep();
            }
        }
        if !self.images.started() {
            // 첫 프레임을 그린 뒤 썸네일 디코딩을 시작한다 (NFR-2).
            let w = self.me.clone();
            glib::idle_add_local_full(glib::Priority::LOW, move || {
                if let Some(p) = w.upgrade() {
                    p.images.set_scale(p.view.scale_factor());
                    p.images.start();
                }
                glib::ControlFlow::Break
            });
        }
        let bg_x = self.margin as f32 - BG_OUTSET;
        let bg_w = (width - 2.0 * bg_x).max(0.0);
        let vis = view.visible_rect();
        let bottom = vis.y() + vis.height();
        let find = self.find.borrow().clone().filter(|m| !m.hits.is_empty());
        // 찾기 결과를 글자로 칠할 줄 (격자·이미지로 접은 줄은 블록이 칠하거나 건너뛴다).
        let mut find_lines: Vec<gtk::TextIter> = Vec::new();

        // 보이는 줄을 훑으며 코드 블록 배경 구간과 장식을 모은다.
        let mut decos: Vec<(gtk::TextIter, i32, i32, Deco)> = Vec::new();
        let mut notes: Vec<(f32, f32)> = Vec::new();
        let mut code_runs: Vec<(i32, i32)> = Vec::new();
        let mut run: Option<(i32, i32)> = None;
        let (mut it, _) = view.line_at_y(vis.y());
        // 블록은 접은 줄까지 덮는다 (`compute`): 보이는 영역 맨 위가 접은 줄이면 받침 줄부터 훑어야 블록을 그린다.
        if let Some(uid) = inner.analysis.block_unit_of(it.line().max(0) as usize)
            && let Some(u) = inner.analysis.unit(uid)
            && let anchor = inner.analysis.block_lines(u).start
            && let Some(Some(p)) = inner.applied.get(anchor)
            && p.block_h > 0
            && !p.r.raw
            && let Some(a) = buffer.iter_at_line(anchor as i32)
        {
            it = a;
        }
        // 블록은 코드 블록 배경 다음에 그린다: 접은 코드 블록의 막대(MD-14)는 이어 그린 배경 위에 있다.
        let mut blocks: Vec<BlockDraw> = Vec::new();
        loop {
            let line = it.line().max(0) as usize;
            let (y, h) = view.line_yrange(&it);
            if y > bottom {
                break;
            }
            let mut code = false;
            // 접은 코드 블록(MD-14)의 받침 줄이면 그 블록의 마지막 접은 줄로 건너뛴다: 사이 줄은 숨긴 글자와 배경뿐이다
            // (긴 블록에서 프레임마다 수천 줄을 훑지 않게).
            let mut skip_to = None;
            if find.is_some() {
                let folded = inner
                    .applied
                    .get(line)
                    .and_then(|p| p.as_ref())
                    .is_some_and(|p| {
                        !p.r.raw
                            && (p.block_h > 0
                                || p.fold_h > 0
                                || p.r
                                    .spans
                                    .iter()
                                    .any(|s| matches!(s.style, Style::Collapse | Style::Invisible)))
                    });
                if !folded {
                    find_lines.push(it);
                }
            }
            if let Some(Some(p)) = inner.applied.get(line) {
                if let Some(path) = self.image_path(&inner.analysis, line) {
                    // 보이는 이미지를 먼저 디코딩한다.
                    self.images.promote(&path);
                    if p.note {
                        let x = view.iter_location(&it).x() as f32;
                        notes.push((x, (y + h - image_thumbs::NOTE_H) as f32));
                    }
                }
                for d in &p.r.decos {
                    match d {
                        Deco::CodeBg => code = true,
                        Deco::Block { unit, .. } => {
                            if let Some(b) = self.block_for(&inner.analysis, *unit, &p.r) {
                                let x = view.iter_location(&it).x() as f32;
                                let marks =
                                    find.as_ref().zip(inner.analysis.unit(*unit)).map(|(m, u)| {
                                        match u.kind {
                                            // 접은 코드 블록: 글자를 칠할 수 없어 개수만 (줄이 많아 줄마다 읽지 않는다).
                                            UnitKind::CodeBlock => Self::fold_marks(
                                                &buffer,
                                                &inner.analysis.block_lines(u),
                                                m,
                                            ),
                                            _ => Self::block_marks(&buffer, &u.lines, m),
                                        }
                                    });
                                let edit = self
                                    .grid
                                    .borrow()
                                    .as_ref()
                                    .filter(|g| {
                                        inner
                                            .analysis
                                            .unit(*unit)
                                            .is_some_and(|u| u.lines.start == g.lines.start)
                                    })
                                    .map(|g| self.cell_edit(&buffer, g));
                                blocks.push((
                                    b,
                                    x,
                                    y as f32,
                                    marks.filter(|m| !m.is_empty()),
                                    edit,
                                ));
                            }
                            if let Some(u) = inner.analysis.unit(*unit)
                                && u.kind == UnitKind::CodeBlock
                            {
                                skip_to = Some(inner.analysis.block_lines(u).end - 1);
                            }
                        }
                        _ => decos.push((it, y, h, *d)),
                    }
                }
            }
            match (&mut run, code) {
                (Some((_, end)), true) => *end = y + h,
                (None, true) => run = Some((y, y + h)),
                (Some(_), false) => code_runs.extend(run.take()),
                (None, false) => {}
            }
            if let Some(l) = skip_to.filter(|l| *l > line)
                && let Some(next) = buffer.iter_at_line(l as i32)
            {
                it = next;
                continue;
            }
            if !it.forward_line() {
                break;
            }
        }
        code_runs.extend(run);
        for (y0, y1) in code_runs {
            fill_rounded(
                snap,
                bg_x,
                y0 as f32,
                bg_w,
                (y1 - y0) as f32,
                6.0,
                &c.code_bg,
            );
        }
        for (b, x, y, marks, edit) in blocks {
            match (marks, edit) {
                (m, Some(e)) => b.draw_edit(snap, x, y, &c.block, m.as_deref().unwrap_or(&[]), &e),
                (Some(m), None) => b.draw_marked(snap, x, y, &c.block, &m),
                (None, None) => b.draw(snap, x, y, &c.block),
            }
        }

        // 원문 줄 배경 (MD-R2).
        if view.is_editable() && inner.raw.start < inner.raw.end {
            let first = buffer.iter_at_line(inner.raw.start as i32);
            let last = buffer.iter_at_line(inner.raw.end as i32 - 1);
            if let (Some(a), Some(b)) = (first, last) {
                let (y0, _) = view.line_yrange(&a);
                let (y1, h1) = view.line_yrange(&b);
                if y1 + h1 >= vis.y() && y0 <= bottom {
                    let h = (y1 + h1 - y0) as f32;
                    fill_rounded(snap, bg_x, y0 as f32, bg_w, h, 4.0, &c.raw_bg);
                }
            }
        }

        // 찾기 결과 (EDIT-9): 원문 줄 배경 위, 글자 아래.
        if let Some(m) = &find {
            for it in &find_lines {
                self.paint_find_line(view, &buffer, it, m, &c.find, snap);
            }
        }

        if !notes.is_empty() {
            let base = self.font_base();
            let ctx = view.pango_context();
            for (x, y) in notes {
                image_thumbs::draw_missing(snap, &ctx, &base, x, y, &c.muted);
            }
        }

        for (it, y, h, d) in decos {
            let line = it.line();
            let at = |off: u32| glyph_rect(view, &buffer, line, off);
            match d {
                Deco::Bullet { at: off } => {
                    if let Some(r) = at(off) {
                        let cx = r.x() as f32 + r.width() as f32 / 2.0;
                        let cy = r.y() as f32 + r.height() as f32 / 2.0;
                        fill_rounded(snap, cx - 2.5, cy - 2.5, 5.0, 5.0, 2.5, &c.text);
                    }
                }
                Deco::Checkbox { start, checked, .. } => {
                    if let Some(r) = at(start) {
                        let (x, y) = checkbox_origin(&r);
                        draw_checkbox(snap, x, y, checked, &c);
                    }
                }
                Deco::QuoteBar { depth } => {
                    for k in 0..depth as i32 {
                        let x = (self.margin + k * QUOTE_STEP) as f32 + 1.0;
                        snap.append_color(
                            &c.line,
                            &graphene::Rect::new(x, y as f32, 3.0, h as f32),
                        );
                    }
                }
                Deco::Rule => {
                    let cy = y as f32 + h as f32 / 2.0;
                    let x0 = self.margin as f32;
                    let w = (width - 2.0 * x0).max(0.0);
                    snap.append_color(&c.line, &graphene::Rect::new(x0, cy.floor(), w, 1.0));
                }
                Deco::CodeBg | Deco::Block { .. } => {}
            }
        }

        // 조합 중 글자 배경 (MD-R5). 조합 글자는 커서 자리에 끼워 그려진다: 커서 자리의 글자 위치가
        // 조합 글자의 시작, 조합 커서(GTK가 그리는 캐럿, 보통 조합 글자 끝)가 끝이다.
        // GTK 4.14에는 TextView 조합 글자 모양을 바꾸는 API·CSS 노드가 없어서 밑줄은 입력기가 준 그대로다.
        // 격자 편집 중이면 조합 글자는 격자 칸 안에 그린다 (`CellEdit::preedit`): GTK 조합 글자는 숨긴 원문 줄 위에 있다.
        if self.state.composing() && self.grid.borrow().is_none() {
            let ins = buffer.iter_at_mark(&buffer.get_insert());
            let start = view.iter_location(&ins);
            let (strong, _) = view.cursor_locations(Some(&ins));
            if strong.x() > start.x() && strong.y() == start.y() {
                fill_rounded(
                    snap,
                    start.x() as f32,
                    start.y() as f32,
                    (strong.x() - start.x()) as f32,
                    start.height() as f32,
                    2.0,
                    &c.preedit_bg,
                );
            }
        }
        self.log_line_y(view);
    }

    /// 디버그 `LMP_LOG_LINE_Y=줄,줄,…`: 그릴 때마다 그 줄들이 화면(보이는 영역 위) 기준 어디에 있는지 로그.
    /// 블록으로 그려진 줄은 블록 안 그 행 위치 (통합 테스트가 클릭 뒤 화면이 밀리지 않는지 본다).
    fn log_line_y(&self, view: &gtk::TextView) {
        let Some(v) = std::env::var_os("LMP_LOG_LINE_Y") else {
            return;
        };
        if !crate::logging::enabled() {
            return;
        }
        let Ok(inner) = self.inner.try_borrow() else {
            return;
        };
        let vis = view.visible_rect();
        let out: Vec<String> = v
            .to_string_lossy()
            .split(',')
            .filter_map(|l| l.trim().parse::<usize>().ok())
            .map(|l| {
                let y = self.visual_line_y(&inner, l).map(|y| y - vis.y());
                format!("{l}={}", y.map_or("?".into(), |y| y.to_string()))
            })
            .collect();
        crate::logging::log(&format!("줄 위치 {}", out.join(" ")));
    }

    /// 글자 위 층: 취소선. Pango 1.52.1은 굵은 한글 글자 묶음 가운데에 취소선 속성이 걸리면 선을 그리지 않는다
    /// (pango-view로도 재현, docs/DEV.md 9절) — 그래서 태그로 그리지 않고 여기서 직접 그린다.
    fn paint_above(&self, view: &gtk::TextView, snap: &gtk::Snapshot) {
        let Ok(inner) = self.inner.try_borrow() else {
            return;
        };
        let c = self.colors.borrow();
        let buffer = view.buffer();
        let vis = view.visible_rect();
        let bottom = vis.y() + vis.height();
        let mut metrics: Option<(f64, f64, f64)> = None; // (ascent, 선 위치, 두께) 본문 글자 기준 px
        let (mut it, _) = view.line_at_y(vis.y());
        loop {
            let line = it.line();
            let (y, _) = view.line_yrange(&it);
            if y > bottom {
                break;
            }
            if let Some(Some(p)) = inner.applied.get(line.max(0) as usize)
                && p.r.spans.iter().any(|s| s.style == Style::Strike)
            {
                let (asc, pos, thick) = *metrics.get_or_insert_with(|| strike_metrics(view));
                let mut scale = 1.0;
                let mut color = &c.text;
                for s in &p.r.spans {
                    match s.style {
                        Style::Heading(h) => scale = self.h_scale[h as usize - 1],
                        Style::Muted | Style::Quote(_) | Style::Comment => color = &c.muted,
                        _ => {}
                    }
                }
                for s in p.r.spans.iter().filter(|s| s.style == Style::Strike) {
                    for (x0, x1, top) in char_runs(view, &buffer, line, s.start, s.end) {
                        let yy = (top as f64 + (asc - pos) * scale).round() as f32;
                        let hh = (thick * scale).round().max(1.0) as f32;
                        snap.append_color(
                            color,
                            &graphene::Rect::new(x0 as f32, yy, (x1 - x0) as f32, hh),
                        );
                    }
                }
            }
            if !it.forward_line() {
                break;
            }
        }
    }

    // --- 클릭: 체크박스 (MD-6), 블록 (MD-R6) ------------------------------------

    fn attach_click(self: &Rc<Self>) {
        let g = gtk::GestureClick::new();
        g.set_button(gdk::BUTTON_PRIMARY);
        g.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        g.connect_pressed(move |g, n, x, y| {
            let Some(p) = w.upgrade() else { return };
            let _ = n; // 빠르게 두 번 눌러도 누를 때마다 토글 (두 번째 누름을 GTK 단어 선택에 넘기지 않음)
            if !p.view.is_editable() {
                return;
            }
            if let Some(off) = p.checkbox_at(x, y) {
                g.set_state(gtk::EventSequenceState::Claimed);
                p.toggle_checkbox(off);
            } else if let Some((line, byte, kind)) = p.block_at(x, y) {
                // 표 격자 클릭 → 그 셀 글자의 원문 위치로 커서 (표는 격자 그대로, 그 칸이 원문으로 보인다: TBL-5·MD-R6).
                // 두 번 누르면 칸 안 단어, 세 번 누르면 칸 글자 전체를 고른다. 끌면 그 칸 안에서 선택 ([`Self::drag_select`]).
                // 접은 코드 블록 막대 → 숨은 첫 줄 처음 (블록이 펼쳐진다, MD-14).
                g.set_state(gtk::EventSequenceState::Claimed);
                let buffer = p.view.buffer();
                if let Some(lt) = LineText::get(&buffer, line as i32) {
                    let it = lt.iter(&buffer, byte, lt.content, "블록 클릭");
                    let what = if kind == UnitKind::CodeBlock {
                        "코드 접기 막대 클릭"
                    } else {
                        "블록 클릭"
                    };
                    crate::logging::log(&format!("{what} → {line}:{byte}"));
                    p.view.grab_focus();
                    if kind == UnitKind::Table && n >= 2 && p.select_in_cell(line, byte, n >= 3) {
                        return;
                    }
                    buffer.place_cursor(&it);
                    if kind == UnitKind::Table {
                        p.drag_from.set(Some((line, byte as usize)));
                    }
                }
            }
        });
        // 격자 칸 안 끌어 고르기 (TBL-5): 누름을 가져간 위 처리기와 한 묶음이라 같은 누름을 받는다.
        let d = gtk::GestureDrag::new();
        d.set_button(gdk::BUTTON_PRIMARY);
        d.set_propagation_phase(gtk::PropagationPhase::Capture);
        d.group_with(&g);
        let w = Rc::downgrade(self);
        d.connect_drag_update(move |d, dx, dy| {
            let Some(p) = w.upgrade() else { return };
            if let (Some(from), Some((sx, sy))) = (p.drag_from.get(), d.start_point()) {
                // 격자 밖으로 끌면 끈 쪽(아래·오른쪽이면 칸 끝, 위·왼쪽이면 칸 처음)으로.
                let to = match p.block_at(sx + dx, sy + dy) {
                    Some((line, byte, UnitKind::Table)) => (line, byte as usize),
                    _ if dy > 0.0 || (dy == 0.0 && dx > 0.0) => (usize::MAX, 0),
                    _ => (0, 0),
                };
                p.drag_select(from, to);
            }
        });
        let w = Rc::downgrade(self);
        d.connect_drag_end(move |_, _, _| {
            if let Some(p) = w.upgrade() {
                p.drag_from.set(None);
            }
        });
        self.view.add_controller(g);
        self.view.add_controller(d);
    }

    /// 줄 `line`이 든 격자 표의 (첫 줄, 줄 글들). 글은 지금 버퍼에서 읽는다 (줄 끝 문자 없이).
    fn grid_lines(&self, line: usize) -> Option<(usize, Vec<String>)> {
        let lines = {
            let inner = self.inner.try_borrow().ok()?;
            let u = inner.analysis.unit(inner.analysis.block_unit_of(line)?)?;
            if u.kind != UnitKind::Table {
                return None;
            }
            u.lines.clone()
        };
        let buffer = self.view.buffer();
        let texts = lines
            .clone()
            .map(|l| {
                LineText::get(&buffer, l as i32)
                    .map(|t| t.text[..t.content].to_string())
                    .unwrap_or_default()
            })
            .collect();
        Some((lines.start, texts))
    }

    /// 격자 칸 안 선택 (두 번 누르기: 단어, 세 번: 칸 글자 전체). 골랐으면 참.
    fn select_in_cell(&self, line: usize, byte: u32, whole: bool) -> bool {
        let Some((first, texts)) = self.grid_lines(line) else {
            return false;
        };
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let Some((l, r)) = table_edit::select_at(&refs, line - first, byte as usize, whole) else {
            return false;
        };
        let buffer = self.view.buffer();
        let (Some(a), Some(z)) = (
            buffer.iter_at_line_index((first + l) as i32, r.start as i32),
            buffer.iter_at_line_index((first + l) as i32, r.end as i32),
        ) else {
            return false;
        };
        crate::logging::log(&format!(
            "격자 칸 고르기 ({}): {}:{}..{}",
            if whole { "칸" } else { "단어" },
            first + l,
            r.start,
            r.end
        ));
        buffer.select_range(&z, &a);
        self.drag_from.set(None);
        true
    }

    /// 격자 칸에서 끌어 고르기: 누른 칸을 넘지 않는다 ([`table_edit::drag_to`]).
    fn drag_select(&self, from: (usize, usize), to: (usize, usize)) {
        let Some((first, texts)) = self.grid_lines(from.0) else {
            return;
        };
        // 표 밖(위·아래)은 표 첫 줄 앞·마지막 줄 뒤로 여긴다.
        let rel = |l: usize| l.saturating_sub(first).min(texts.len());
        let to = match to.0 {
            l if l < first => (0, 0),
            l if l >= first + texts.len() => (texts.len(), 0),
            l => (rel(l), to.1),
        };
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let Some((l, b)) = table_edit::drag_to(&refs, (from.0 - first, from.1), to) else {
            return;
        };
        let buffer = self.view.buffer();
        let (Some(ins), Some(bound)) = (
            buffer.iter_at_line_index((first + l) as i32, b as i32),
            buffer.iter_at_line_index(from.0 as i32, from.1 as i32),
        ) else {
            return;
        };
        if buffer.iter_at_mark(&buffer.get_insert()) != ins {
            buffer.select_range(&ins, &bound);
        }
    }

    /// 위젯 좌표가 블록(표 격자·썸네일·접은 코드 블록 막대) 위면 그 자리의 원문 위치 (버퍼 줄, 줄 안 바이트, 단위 종류).
    fn block_at(&self, x: f64, y: f64) -> Option<(usize, u32, UnitKind)> {
        let v = &self.view;
        let (bx, by) = v.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let (it, _) = v.line_at_y(by);
        let inner = self.inner.try_borrow().ok()?;
        let uid = inner.analysis.block_unit_of(it.line().max(0) as usize)?;
        let unit = inner.analysis.unit(uid)?;
        let anchor = inner.analysis.block_lines(unit).start;
        let p = inner.applied.get(anchor)?.as_ref()?;
        if p.block_h <= 0 || p.r.raw {
            return None;
        }
        let b = self.block_for(&inner.analysis, uid, &p.r)?;
        let ait = v.buffer().iter_at_line(anchor as i32)?;
        let (top, _) = v.line_yrange(&ait);
        let x0 = v.iter_location(&ait).x();
        let (rel, byte) = b.hit((bx - x0) as f64, (by - top) as f64);
        Some((anchor + rel, byte, unit.kind))
    }

    /// 위젯 좌표 (x, y)가 렌더링된 체크박스 위면 그 `[`의 (줄, 줄 안 바이트).
    fn checkbox_at(&self, x: f64, y: f64) -> Option<(i32, u32)> {
        let v = &self.view;
        let (bx, by) = v.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let (it, _) = v.line_at_y(by);
        let line = it.line();
        let inner = self.inner.try_borrow().ok()?;
        let r = &inner.applied.get(line as usize)?.as_ref()?.r;
        if r.raw {
            return None;
        }
        let buffer = v.buffer();
        for d in &r.decos {
            if let Deco::Checkbox { start, .. } = d {
                let (cx, cy) = checkbox_origin(&glyph_rect(v, &buffer, line, *start)?);
                let pad = 3.0;
                let (fx, fy) = (bx as f32, by as f32);
                if fx >= cx - pad
                    && fx <= cx + CHECKBOX + pad
                    && fy >= cy - pad
                    && fy <= cy + CHECKBOX + pad
                {
                    return Some((line, *start));
                }
            }
        }
        None
    }

    /// `[ ]` ↔ `[x]`. 사용자 편집이므로 실행 취소 한 번으로 되돌릴 수 있다.
    fn toggle_checkbox(&self, (line, start): (i32, u32)) {
        let buffer = self.view.buffer();
        let Some(lt) = LineText::get(&buffer, line) else {
            return;
        };
        // 위치가 어긋났으면(버그) 엉뚱한 글자를 바꾸지 않게 `[ ]`·`[x]`인지 확인한다.
        let inner = start as usize + 1;
        let ok = lt.text.as_bytes().get(start as usize) == Some(&b'[')
            && matches!(lt.text.as_bytes().get(inner), Some(b' ' | b'x' | b'X'))
            && inner < lt.content;
        if !ok {
            crate::logging::log(&format!("체크박스 위치가 맞지 않아 건너뜀: {line}:{start}"));
            return;
        }
        let mut a = lt.iter(&buffer, inner as u32, lt.content, "체크박스");
        let mut b = a;
        b.forward_char();
        let new = if a.char() == ' ' { "x" } else { " " };
        buffer.begin_user_action();
        buffer.delete(&mut a, &mut b);
        buffer.insert(&mut a, new);
        buffer.end_user_action();
    }
}

/// 줄 안 바이트 `off` 글자가 화면에 그려진 자리 (버퍼 좌표).
fn glyph_rect(
    view: &gtk::TextView,
    buffer: &gtk::TextBuffer,
    line: i32,
    off: u32,
) -> Option<gdk::Rectangle> {
    let lt = LineText::get(buffer, line)?;
    let i = lt.iter(buffer, off, lt.text.len(), "글자 자리");
    Some(view.iter_location(&i))
}

/// 버퍼 줄 하나의 원문과 경계. GTK에 줄 안 바이트 위치를 넘길 때는 모두 [`LineText::iter`]를 거친다 (NFR-8):
/// GTK는 글자 가운데 위치를 받으면 abort하고, 그러면 쓰던 글이 저장도 기록도 되지 않는다.
struct LineText {
    line: i32,
    /// 줄 원문 (줄 끝 문자 포함).
    text: glib::GString,
    /// 내용 끝 (줄 끝 문자 앞, 바이트).
    content: usize,
    /// 다음 줄 시작 (마지막 줄이면 버퍼 끝).
    end: gtk::TextIter,
}

impl LineText {
    fn get(buffer: &gtk::TextBuffer, line: i32) -> Option<Self> {
        if line < 0 || line >= buffer.line_count() {
            return None;
        }
        let start = buffer.iter_at_line(line)?;
        let mut end = start;
        if !end.forward_line() {
            end = buffer.end_iter();
        }
        let mut ce = start;
        if !ce.ends_line() {
            ce.forward_to_line_end();
        }
        let content = if ce.line() == line {
            ce.line_index().max(0) as usize
        } else {
            0
        };
        let text = buffer.text(&start, &end, true);
        Some(Self {
            line,
            content: content.min(text.len()),
            text,
            end,
        })
    }

    /// 줄 안 바이트 `off`의 iter. `max`(줄 길이 이하)를 넘거나 글자 가운데면 앞쪽 글자 경계로 내리고 로그에 남긴다.
    /// 줄 끝 문자 뒤(줄 길이)는 다음 줄 시작.
    fn iter(&self, buffer: &gtk::TextBuffer, off: u32, max: usize, why: &str) -> gtk::TextIter {
        let (o, fixed) = fit_offset(&self.text, off as usize, max);
        if fixed {
            crate::logging::log(&format!(
                "줄 안 위치 보정 ({why}): 줄 {} 바이트 {off} → {o} (줄 길이 {}, 내용 {})",
                self.line,
                self.text.len(),
                self.content
            ));
        }
        if o >= self.text.len() {
            return self.end;
        }
        buffer
            .iter_at_line_index(self.line, o as i32)
            .unwrap_or(self.end)
    }
}

/// 버퍼의 실제 줄 경계 (줄별 바이트 수). GTK는 글을 넣을 때 줄을 끊으므로 문자열만으로는 알 수 없다
/// (단독 `\r` 뒤에 `\n`을 넣으면 `\r\n`이어도 두 줄). 맞지 않으면(있어서는 안 됨) 문자열 규칙으로.
fn buffer_lines(buffer: &gtk::TextBuffer, text: &str) -> Vec<crate::preview::Line> {
    let n = buffer.line_count().max(1) as usize;
    // 줄 시작의 글자 위치(char offset)를 모아 원문에서 바이트로 바꾼다. `bytes_in_line`은 그 줄의 태그 경계
    // 조각을 모두 훑어서, 코드 블록 강조 태그가 많은 문서(2,000줄)에서 줄마다 부르면 입력마다 2ms 넘게 들었다 (SYN-4).
    // 줄 시작 글자 위치는 GTK B-트리가 줄 단위로 세어 두므로 조각을 훑지 않는다.
    let mut starts = Vec::with_capacity(n);
    let mut it = buffer.start_iter();
    for _ in 0..n {
        starts.push(it.offset().max(0) as usize);
        it.forward_line();
    }
    let mut lens = Vec::with_capacity(n);
    let mut chars = text
        .char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(text.len()));
    let (mut ci, mut cb) = (0usize, chars.next().unwrap_or(0));
    let mut prev = 0usize;
    for &c in starts.iter().skip(1) {
        while ci < c {
            ci += 1;
            cb = chars.next().unwrap_or(text.len());
        }
        lens.push(cb - prev);
        prev = cb;
    }
    lens.push(text.len().saturating_sub(prev));
    lines_from_lengths(text, &lens).unwrap_or_else(|| {
        crate::logging::log(&format!(
            "버퍼 줄 길이가 원문과 맞지 않음 (줄 {n}, 합 {} / {}): 문자열로 나눔",
            lens.iter().sum::<usize>(),
            text.len()
        ));
        split_lines(text)
    })
}

/// 칸(`seg`, 줄 안 시작 `base`) 끝에 `pad` px를 더하는 letter-spacing 구간을 `out`에 넣는다 (TBL-3).
///
/// Pango는 letter-spacing을 글자 묶음 양쪽에 반씩 나눠 넣으므로, 보이는 글자 하나에만 주면 그 글자가 칸 가운데로
/// 밀려 보인다. 그래서 칸 끝이 공백이면 그 공백에, 구분 줄 칸(`---`, `:-:`)이면 글자 전체에 고르게 나눠 주고
/// (점선처럼 퍼진다), 그 밖에는 마지막 글자에 준다.
fn pad_segment(seg: &str, base: u32, pad: i32, out: &mut Pads) {
    let Some(last) = seg.chars().next_back() else {
        return;
    };
    let end = base + seg.len() as u32;
    let last_start = end - last.len_utf8() as u32;
    let trimmed = seg.trim();
    if !last.is_whitespace()
        && !trimmed.is_empty()
        && trimmed.bytes().all(|c| c == b'-' || c == b':')
    {
        let n = seg.chars().count() as i32;
        let each = pad / n;
        let rest = pad - each * (n - 1);
        if each > 0 && n > 1 {
            out.push((base, last_start, each));
        }
        out.push((last_start, end, rest));
        return;
    }
    out.push((last_start, end, pad));
}

/// 렌더링된 줄의 왼쪽 여백 (인용 깊이 반영). 블록이 쓸 수 있는 너비를 정한다.
fn left_margin(r: &LineRender, margin: i32) -> i32 {
    let depth = r
        .spans
        .iter()
        .filter_map(|s| match s.style {
            Style::Quote(d) => Some(d as i32),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    margin + QUOTE_STEP * depth
}

/// 본문 글꼴의 (ascent, 취소선 위치(기준선 위), 두께) px.
fn strike_metrics(view: &gtk::TextView) -> (f64, f64, f64) {
    let ctx = view.pango_context();
    let m = ctx.metrics(ctx.font_description().as_ref(), None);
    let px = |v: i32| v as f64 / gtk::pango::SCALE as f64;
    (
        px(m.ascent()),
        px(m.strikethrough_position()),
        px(m.strikethrough_thickness()).max(1.0),
    )
}

/// 줄 안 바이트 `[start, end)`를 화면 줄마다 (x 시작, x 끝, 그 화면 줄 위 y)로 (버퍼 좌표).
fn char_runs(
    view: &gtk::TextView,
    buffer: &gtk::TextBuffer,
    line: i32,
    start: u32,
    end: u32,
) -> Vec<(i32, i32, i32)> {
    let mut out: Vec<(i32, i32, i32)> = Vec::new();
    let Some(lt) = LineText::get(buffer, line) else {
        return out;
    };
    let mut it = lt.iter(buffer, start, lt.text.len(), "취소선");
    while it.line() == line && (it.line_index() as u32) < end && !it.ends_line() {
        let r = view.iter_location(&it);
        match out.last_mut() {
            Some(last) if last.2 == r.y() => last.1 = last.1.max(r.x() + r.width()),
            _ => out.push((r.x(), r.x() + r.width(), r.y())),
        }
        if !it.forward_char() {
            break;
        }
    }
    out
}

/// 체크박스 상자의 왼쪽 위 (버퍼 좌표). `r`은 `[` 글자 자리.
fn checkbox_origin(r: &gdk::Rectangle) -> (f32, f32) {
    let x = r.x() as f32 + 1.0;
    let y = r.y() as f32 + (r.height() as f32 - CHECKBOX) / 2.0;
    (x, y.round())
}

fn fill_rounded(snap: &gtk::Snapshot, x: f32, y: f32, w: f32, h: f32, r: f32, color: &gdk::RGBA) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let rect = graphene::Rect::new(x, y, w, h);
    let rr = gsk::RoundedRect::from_rect(rect, r.min(w / 2.0).min(h / 2.0));
    snap.push_rounded_clip(&rr);
    snap.append_color(color, &rect);
    snap.pop();
}

fn draw_checkbox(snap: &gtk::Snapshot, x: f32, y: f32, checked: bool, c: &Colors) {
    let s = CHECKBOX;
    let rect = graphene::Rect::new(x, y, s, s);
    let rr = gsk::RoundedRect::from_rect(rect, 3.0);
    if checked {
        snap.push_rounded_clip(&rr);
        snap.append_color(&c.accent, &rect);
        snap.pop();
        let cr = snap.append_cairo(&rect);
        cr.set_source_rgba(
            c.on_accent.red() as f64,
            c.on_accent.green() as f64,
            c.on_accent.blue() as f64,
            1.0,
        );
        cr.set_line_width(1.8);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        let (x, y) = (x as f64, y as f64);
        cr.move_to(x + 3.5, y + 7.2);
        cr.line_to(x + 6.0, y + 9.8);
        cr.line_to(x + 10.6, y + 4.4);
        let _ = cr.stroke();
    } else {
        snap.append_border(&rr, &[1.5; 4], &[c.accent; 4]);
    }
}

/// 태그를 만든다. 나중에 만든 태그가 우선순위가 높다: 줄 단위(인용·코드·제목) → 글자 단위 → 기호·숨김.
fn create_tags(
    buffer: &gtk::TextBuffer,
    margin: i32,
    h_scale: &[f64; 6],
) -> HashMap<Style, gtk::TextTag> {
    let table = buffer.tag_table();
    let mut map = HashMap::new();
    let mut add = |style: Style, f: &dyn Fn(&gtk::TextTag)| {
        let t = gtk::TextTag::new(Some(&format!("lmp-{style:?}")));
        f(&t);
        table.add(&t);
        map.insert(style, t);
    };
    for d in 1..=3u8 {
        add(Style::Quote(d), &|t| {
            t.set_left_margin(margin + QUOTE_STEP * d as i32);
        });
    }
    add(Style::Comment, &|_| {});
    // 블록으로 접는 줄: 줄 간격 0. 받침 줄의 자리(pixels-above)는 높이별 태그가 덮어쓴다 (나중에 만든 태그가 우선).
    add(Style::Collapse, &|t| {
        t.set_pixels_above_lines(0);
        t.set_pixels_below_lines(0);
        t.set_pixels_inside_wrap(0);
    });
    add(Style::Table, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(TABLE_SCALE);
    });
    add(Style::CodeBlock, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(CODE_SCALE);
        t.set_left_margin(margin + CODE_INSET);
        t.set_right_margin(margin + CODE_INSET);
    });
    add(Style::CodeFence, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(CODE_SCALE);
        t.set_left_margin(margin + CODE_INSET);
        t.set_right_margin(margin + CODE_INSET);
    });
    for h in 1..=6u8 {
        add(Style::Heading(h), &|t| {
            t.set_scale(h_scale[h as usize - 1]);
            t.set_weight(700);
            t.set_pixels_below_lines(match h {
                1 => 4,
                2 => 2,
                _ => 1,
            });
        });
    }
    add(Style::Muted, &|_| {});
    add(Style::Strong, &|t| t.set_weight(700));
    add(Style::Emph, &|t| t.set_style(gtk::pango::Style::Italic));
    // 취소선은 태그 속성으로 그리지 않고 글자 위 층에 직접 그린다 (Pango 1.52.1 버그, paint_above).
    add(Style::Strike, &|_| {});
    add(Style::Link, &|t| {
        t.set_underline(gtk::pango::Underline::Single)
    });
    add(Style::Code, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(CODE_SCALE);
    });
    // 코드 블록 문법 강조 (SYN-1): 색만 (set_palette). 인용 글자색(Quote)보다 나중이라 우선한다.
    for tok in Tok::ALL {
        add(Style::Syn(tok), &|_| {});
    }
    add(Style::Syntax, &|_| {});
    add(Style::LinkPath, &|_| {});
    add(Style::Conceal, &|t| {
        t.set_foreground_rgba(Some(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.001)));
    });
    // `[ ]`·`[x]` 자리를 같은 너비(상자 14px + 간격 약 8px)로: 작은 고정폭 글꼴.
    add(Style::TaskBox, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(0.75);
    });
    // 원문 줄의 `- [ ]`: 고정폭으로 기호 사이를 넓힌다 (결함 B4, 바이트는 그대로).
    add(Style::RawMarker, &|t| {
        t.set_family(Some(&crate::theme::fonts().mono_pango()));
        t.set_scale(TABLE_SCALE);
    });
    add(Style::BulletSlot, &|t| {
        t.set_letter_spacing(4 * gtk::pango::SCALE)
    });
    add(Style::Indent, &|t| {
        t.set_letter_spacing(5 * gtk::pango::SCALE)
    });
    // 숨김: `invisible` 대신 아주 작은 투명 글자. GTK 4.14는 `invisible` 글자를 Pango 레이아웃에서 빼면서도
    // 클릭 위치 → 버퍼 위치(`iter_at_location`), 버퍼 위치 → 화면 위치(`iter_location`) 변환에서는 숨긴 글자를
    // 빼지 않고 원문 바이트 위치를 그대로 써서, 숨긴 기호가 앞에 있으면 클릭한 글자보다 앞쪽에 커서가 간다
    // (MD-R6 위반, 실측). 글자를 레이아웃에 남겨 두면 두 변환이 모두 맞다. docs/DEV.md "숨김 방식".
    add(Style::Hidden, &|t| {
        t.set_scale(HIDDEN_SCALE);
        t.set_foreground_rgba(Some(&gdk::RGBA::new(0.0, 0.0, 0.0, 0.001)));
        t.set_letter_spacing(0);
    });
    // 접은 코드 블록의 가운데 줄 (MD-14): 높이 0. 화면에 없고 누를 수도 없는 줄이라 위 "숨김" 문제(클릭 위치)와 상관없다.
    add(Style::Invisible, &|t| t.set_invisible(true));
    map
}
