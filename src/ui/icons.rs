//! 상단 바·안내 줄 아이콘. 시안(Main.dc.html)의 SVG 경로를 cairo로 그대로 옮겼다.
//! 선 색은 위젯의 CSS `color`를 따르고, 강조 부분은 [`set_accent`] 값을 쓴다.

use std::cell::Cell;
use std::f64::consts::PI;

use gtk::prelude::*;
use gtk::{cairo, gdk};

thread_local! {
    static ACCENT: Cell<(f64, f64, f64)> = const { Cell::new((0x1c as f64 / 255.0, 0x71 as f64 / 255.0, 0xd8 as f64 / 255.0)) };
}

/// `#rrggbb` 형식의 강조색을 정한다.
pub fn set_accent(hex: &str) {
    if let Ok(c) = gdk::RGBA::parse(hex) {
        ACCENT.with(|a| a.set((c.red() as f64, c.green() as f64, c.blue() as f64)));
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    /// 앱 아이콘 (말풍선 + 강조색 커서), 16px.
    App,
    /// 이미지 넣기, 14px.
    Image,
    /// 파일 넣기 (접힌 귀퉁이 문서 + 글줄), 14px (FILE-1). 시안에 없어 이미지 아이콘과 같은 선 굵기로 그림.
    File,
    /// 기록 (시계), 14px.
    History,
    /// 설정 (슬라이더), 14px.
    Settings,
    /// 닫기 ✕, 10px.
    Close,
    /// 오류 (원 + ✕), 14px.
    Error,
    /// 경고 (삼각형 + !), 14px. 안내 줄 경고 상태 (CFG-4).
    Warning,
    /// 정보 (원 + i), 14px. 안내 줄 정보 상태 (WIN-11).
    Info,
    /// 켜져 있음 (채운 원 + 흰 체크), 14px. 설정 창 가운데 배치 상태.
    Ok,
    /// −, 10px (설정 창 줄이기 버튼).
    Minus,
    /// +, 10px (설정 창 늘리기 버튼).
    Plus,
    /// 돋보기, 13px (기록 검색 창).
    Search,
    /// 빈 별, 13px (기록 미리 보기 [☆ 고정] 버튼).
    Star,
    /// 채운 별, 11px (고정한 기록, 색은 CSS `color`).
    StarFilled,
    /// 채운 별, 13px ([☆ 고정] 버튼이 눌린 상태).
    StarFilledBig,
    /// 완료 (원 + 체크, 선), 14px. 안내 줄 "이미지를 저장했어요" (IMG-6, 시안 ImagePaste).
    Saved,
    /// 찾기 (돋보기), 14px. 상단 바 찾기 버튼 (EDIT-9, 시안 Find).
    Find,
    /// 펼침 화살표 `›`, 12px. 찾기 상자의 바꾸기 열기 (닫혀 있음).
    ChevronRight,
    /// 펼침 화살표 `⌄`, 12px. 바꾸기가 열려 있음.
    ChevronDown,
    /// 위 화살표 `⌃`, 14px. 이전 결과.
    ArrowUp,
    /// 아래 화살표 `⌄`, 14px. 다음 결과.
    ArrowDown,
    /// 표 (칸 넷), 14px. 상단 바 표 넣기 버튼 (TBL-6). 시안에 없어 이미지 아이콘과 같은 선 굵기로 그림.
    Table,
    /// 표 도구 막대 (TBL-8): 위에 행 넣기 (아래 행 + 위 `+`), 14px.
    RowAbove,
    /// 아래에 행 넣기 (위 행 + 아래 `+`), 14px.
    RowBelow,
    /// 왼쪽에 열 넣기 (오른쪽 열 + 왼쪽 `+`), 14px.
    ColLeft,
    /// 오른쪽에 열 넣기 (왼쪽 열 + 오른쪽 `+`), 14px.
    ColRight,
    /// 행 지우기 (행 + 아래 `×`), 14px.
    RowDelete,
    /// 열 지우기 (열 + 오른쪽 `×`), 14px.
    ColDelete,
}

impl Icon {
    fn size(self) -> i32 {
        match self {
            Icon::App => 16,
            Icon::Close | Icon::Minus | Icon::Plus => 10,
            Icon::Search | Icon::Star | Icon::StarFilledBig => 13,
            Icon::StarFilled => 11,
            Icon::ChevronRight | Icon::ChevronDown => 12,
            _ => 14,
        }
    }
}

pub fn widget(icon: Icon) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    let s = icon.size();
    area.set_content_width(s);
    area.set_content_height(s);
    area.set_halign(gtk::Align::Center);
    area.set_valign(gtk::Align::Center);
    area.set_can_target(false);
    area.add_css_class("lmp-icon");
    area.set_draw_func(move |a, cr, _w, _h| draw(icon, &a.color(), cr));
    area
}

fn draw(icon: Icon, fg: &gdk::RGBA, cr: &cairo::Context) {
    cr.set_source_rgba(
        fg.red() as f64,
        fg.green() as f64,
        fg.blue() as f64,
        fg.alpha() as f64,
    );
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    let _ = match icon {
        Icon::App => draw_app(cr),
        Icon::Image => draw_image(cr),
        Icon::File => draw_file(cr),
        Icon::History => draw_history(cr),
        Icon::Settings => draw_settings(cr),
        Icon::Close => draw_close(cr),
        Icon::Error => draw_error(cr),
        Icon::Warning => draw_warning(cr),
        Icon::Info => draw_info(cr),
        Icon::Ok => draw_ok(cr),
        Icon::Minus => draw_pm(cr, false),
        Icon::Plus => draw_pm(cr, true),
        Icon::Search => draw_search(cr),
        Icon::Star => draw_star(cr, 13.0, false),
        Icon::StarFilled => draw_star(cr, 11.0, true),
        Icon::StarFilledBig => draw_star(cr, 13.0, true),
        Icon::Saved => draw_saved(cr),
        Icon::Find => draw_find(cr),
        Icon::ChevronRight => draw_chevron(cr, false),
        Icon::ChevronDown => draw_chevron(cr, true),
        Icon::ArrowUp => draw_arrow(cr, true),
        Icon::ArrowDown => draw_arrow(cr, false),
        Icon::Table => draw_table(cr),
        Icon::RowAbove => draw_table_op(cr, Part::Row, Mark::Plus, false),
        Icon::RowBelow => draw_table_op(cr, Part::Row, Mark::Plus, true),
        Icon::ColLeft => draw_table_op(cr, Part::Col, Mark::Plus, false),
        Icon::ColRight => draw_table_op(cr, Part::Col, Mark::Plus, true),
        Icon::RowDelete => draw_table_op(cr, Part::Row, Mark::Cross, true),
        Icon::ColDelete => draw_table_op(cr, Part::Col, Mark::Cross, true),
    };
}

fn draw_app(cr: &cairo::Context) -> Result<(), cairo::Error> {
    // M3 2.5h10a1.5 1.5 0 0 1 1.5 1.5v6A1.5 1.5 0 0 1 13 11.5H7l-3 2.5v-2.5H3A1.5 1.5 0 0 1 1.5 10V4A1.5 1.5 0 0 1 3 2.5z
    cr.set_line_width(1.4);
    cr.new_path();
    cr.move_to(3.0, 2.5);
    cr.line_to(13.0, 2.5);
    cr.arc(13.0, 4.0, 1.5, -PI / 2.0, 0.0);
    cr.line_to(14.5, 10.0);
    cr.arc(13.0, 10.0, 1.5, 0.0, PI / 2.0);
    cr.line_to(7.0, 11.5);
    cr.line_to(4.0, 14.0);
    cr.line_to(4.0, 11.5);
    cr.line_to(3.0, 11.5);
    cr.arc(3.0, 10.0, 1.5, PI / 2.0, PI);
    cr.line_to(1.5, 4.0);
    cr.arc(3.0, 4.0, 1.5, PI, 1.5 * PI);
    cr.close_path();
    cr.stroke()?;
    // M8 5v4 (강조색)
    let (r, g, b) = ACCENT.with(|a| a.get());
    cr.set_source_rgb(r, g, b);
    cr.set_line_width(1.6);
    cr.move_to(8.0, 5.0);
    cr.line_to(8.0, 9.0);
    cr.stroke()
}

fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

fn draw_image(cr: &cairo::Context) -> Result<(), cairo::Error> {
    cr.set_line_width(1.4);
    rounded_rect(cr, 1.5, 2.5, 11.0, 9.0, 1.5);
    cr.stroke()?;
    cr.set_line_width(1.3);
    cr.move_to(3.5, 9.5);
    cr.line_to(6.0, 6.7);
    cr.line_to(8.0, 8.7);
    cr.line_to(9.4, 7.3);
    cr.line_to(11.0, 9.5);
    cr.stroke()?;
    cr.arc(9.3, 5.3, 0.9, 0.0, 2.0 * PI);
    cr.fill()
}

fn draw_file(cr: &cairo::Context) -> Result<(), cairo::Error> {
    // M3.8 1.5h4.9l3 3v7.3a1.2 1.2 0 0 1-1.2 1.2H3.8a1.2 1.2 0 0 1-1.2-1.2V2.7a1.2 1.2 0 0 1 1.2-1.2z, 귀퉁이 M8.5 1.7v2.9h2.9
    cr.set_line_width(1.4);
    cr.new_path();
    cr.move_to(3.8, 1.5);
    cr.line_to(8.7, 1.5);
    cr.line_to(11.7, 4.5);
    cr.line_to(11.7, 11.8);
    cr.arc(10.5, 11.8, 1.2, 0.0, PI / 2.0);
    cr.line_to(3.8, 13.0);
    cr.arc(3.8, 11.8, 1.2, PI / 2.0, PI);
    cr.line_to(2.6, 2.7);
    cr.arc(3.8, 2.7, 1.2, PI, 1.5 * PI);
    cr.close_path();
    cr.stroke()?;
    cr.set_line_width(1.2);
    cr.move_to(8.5, 1.8);
    cr.line_to(8.5, 4.7);
    cr.line_to(11.4, 4.7);
    cr.stroke()?;
    cr.set_line_width(1.3);
    cr.move_to(4.8, 7.6);
    cr.line_to(9.5, 7.6);
    cr.move_to(4.8, 10.2);
    cr.line_to(8.2, 10.2);
    cr.stroke()
}

fn draw_history(cr: &cairo::Context) -> Result<(), cairo::Error> {
    cr.set_line_width(1.4);
    // M2.3 7a4.7 4.7 0 1 0 1.38-3.32 : 왼쪽에서 시작해 반시계로 돌아 왼쪽 위에서 끝나는 호.
    cr.new_path();
    cr.arc_negative(7.0, 7.0, 4.7, PI, 1.25 * PI);
    cr.stroke()?;
    cr.move_to(3.6, 1.5);
    cr.line_to(3.6, 3.7);
    cr.line_to(5.8, 3.7);
    cr.stroke()?;
    cr.move_to(7.0, 4.6);
    cr.line_to(7.0, 7.0);
    cr.line_to(8.7, 8.1);
    cr.stroke()
}

fn draw_settings(cr: &cairo::Context) -> Result<(), cairo::Error> {
    cr.set_line_width(1.4);
    for (x1, y, x2) in [
        (2.0, 4.0, 8.4),
        (11.6, 4.0, 12.0),
        (2.0, 10.0, 2.4),
        (5.6, 10.0, 12.0),
    ] {
        cr.move_to(x1, y);
        cr.line_to(x2, y);
        cr.stroke()?;
    }
    cr.new_sub_path();
    cr.arc(10.0, 4.0, 1.6, 0.0, 2.0 * PI);
    cr.stroke()?;
    cr.new_sub_path();
    cr.arc(4.0, 10.0, 1.6, 0.0, 2.0 * PI);
    cr.stroke()
}

fn draw_close(cr: &cairo::Context) -> Result<(), cairo::Error> {
    cr.set_line_width(1.5);
    cr.move_to(1.5, 1.5);
    cr.line_to(8.5, 8.5);
    cr.move_to(8.5, 1.5);
    cr.line_to(1.5, 8.5);
    cr.stroke()
}

fn draw_error(cr: &cairo::Context) -> Result<(), cairo::Error> {
    cr.set_line_width(1.4);
    cr.new_sub_path();
    cr.arc(7.0, 7.0, 5.8, 0.0, 2.0 * PI);
    cr.stroke()?;
    cr.move_to(4.9, 4.9);
    cr.line_to(9.1, 9.1);
    cr.move_to(9.1, 4.9);
    cr.line_to(4.9, 9.1);
    cr.stroke()
}

fn draw_warning(cr: &cairo::Context) -> Result<(), cairo::Error> {
    // M7 1.5l6 10.5H1z, M7 5.5v3, M7 10.2v.1
    cr.set_line_width(1.4);
    cr.move_to(7.0, 1.5);
    cr.line_to(13.0, 12.0);
    cr.line_to(1.0, 12.0);
    cr.close_path();
    cr.stroke()?;
    cr.move_to(7.0, 5.5);
    cr.line_to(7.0, 8.5);
    cr.move_to(7.0, 10.2);
    cr.line_to(7.0, 10.3);
    cr.stroke()
}

fn draw_info(cr: &cairo::Context) -> Result<(), cairo::Error> {
    // 원 r5.8, M7 6.3v3.6, M7 4.2v.1
    cr.set_line_width(1.4);
    cr.new_sub_path();
    cr.arc(7.0, 7.0, 5.8, 0.0, 2.0 * PI);
    cr.stroke()?;
    cr.move_to(7.0, 6.3);
    cr.line_to(7.0, 9.9);
    cr.move_to(7.0, 4.2);
    cr.line_to(7.0, 4.3);
    cr.stroke()
}

fn draw_ok(cr: &cairo::Context) -> Result<(), cairo::Error> {
    // 채운 원 r6 (CSS color) + 흰 체크 M4.2 7.2l1.9 1.9 3.7-4
    cr.new_sub_path();
    cr.arc(7.0, 7.0, 6.0, 0.0, 2.0 * PI);
    cr.fill()?;
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.set_line_width(1.6);
    cr.move_to(4.2, 7.2);
    cr.line_to(6.1, 9.1);
    cr.line_to(9.8, 5.1);
    cr.stroke()
}

fn draw_saved(cr: &cairo::Context) -> Result<(), cairo::Error> {
    // 원 r5.8 + M4.4 7.2l1.8 1.8 3.4-3.8
    cr.set_line_width(1.4);
    cr.new_sub_path();
    cr.arc(7.0, 7.0, 5.8, 0.0, 2.0 * PI);
    cr.stroke()?;
    cr.move_to(4.4, 7.2);
    cr.line_to(6.2, 9.0);
    cr.line_to(9.6, 5.2);
    cr.stroke()
}

fn draw_pm(cr: &cairo::Context, plus: bool) -> Result<(), cairo::Error> {
    cr.set_line_width(1.5);
    cr.move_to(2.0, 5.0);
    cr.line_to(8.0, 5.0);
    if plus {
        cr.move_to(5.0, 2.0);
        cr.line_to(5.0, 8.0);
    }
    cr.stroke()
}

fn draw_search(cr: &cairo::Context) -> Result<(), cairo::Error> {
    // 원 (5.5, 5.5) r4, M8.6 8.6l3 3 (시안 History 검색 창)
    cr.set_line_width(1.4);
    cr.new_sub_path();
    cr.arc(5.5, 5.5, 4.0, 0.0, 2.0 * PI);
    cr.stroke()?;
    cr.move_to(8.6, 8.6);
    cr.line_to(11.6, 11.6);
    cr.stroke()
}

fn draw_find(cr: &cairo::Context) -> Result<(), cairo::Error> {
    // 원 (6, 6) r4.2, M9.2 9.2l3.3 3.3 (시안 Find 상단 바)
    cr.set_line_width(1.4);
    cr.new_sub_path();
    cr.arc(6.0, 6.0, 4.2, 0.0, 2.0 * PI);
    cr.stroke()?;
    cr.move_to(9.2, 9.2);
    cr.line_to(12.5, 12.5);
    cr.stroke()
}

/// M4.5 2.5L8 6 4.5 9.5 (시안 Find 안 B). 열림이면 가운데를 축으로 90° 돌린다.
fn draw_chevron(cr: &cairo::Context, open: bool) -> Result<(), cairo::Error> {
    cr.set_line_width(1.5);
    if open {
        cr.translate(6.0, 6.0);
        cr.rotate(PI / 2.0);
        cr.translate(-6.0, -6.0);
    }
    cr.move_to(4.5, 2.5);
    cr.line_to(8.0, 6.0);
    cr.line_to(4.5, 9.5);
    cr.stroke()
}

/// 위: M3.5 8.8L7 5.3l3.5 3.5, 아래: M3.5 5.2L7 8.7l3.5-3.5 (시안 Find).
fn draw_arrow(cr: &cairo::Context, up: bool) -> Result<(), cairo::Error> {
    cr.set_line_width(1.5);
    let (a, b) = if up { (8.8, 5.3) } else { (5.2, 8.7) };
    cr.move_to(3.5, a);
    cr.line_to(7.0, b);
    cr.line_to(10.5, a);
    cr.stroke()
}

/// 별 (시안 History, viewBox 12). `size` px로 늘려 그린다. 채운 별과 빈 별은 시안 경로가 조금 다르다.
fn draw_star(cr: &cairo::Context, size: f64, filled: bool) -> Result<(), cairo::Error> {
    const OUTLINE: [(f64, f64); 10] = [
        (6.0, 1.2),
        (7.45, 4.15),
        (10.7, 4.62),
        (8.35, 6.92),
        (8.9, 10.16),
        (6.0, 8.63),
        (3.1, 10.16),
        (3.65, 6.92),
        (1.3, 4.62),
        (4.55, 4.15),
    ];
    const FILLED: [(f64, f64); 10] = [
        (6.0, 0.9),
        (7.55, 4.1),
        (11.05, 4.6),
        (8.5, 7.05),
        (9.12, 10.55),
        (6.0, 8.9),
        (2.88, 10.55),
        (3.5, 7.05),
        (0.95, 4.6),
        (4.45, 4.1),
    ];
    cr.save()?;
    cr.scale(size / 12.0, size / 12.0);
    let pts = if filled { &FILLED } else { &OUTLINE };
    cr.new_path();
    for (i, (x, y)) in pts.iter().enumerate() {
        if i == 0 {
            cr.move_to(*x, *y);
        } else {
            cr.line_to(*x, *y);
        }
    }
    cr.close_path();
    let r = if filled {
        cr.fill()
    } else {
        cr.set_line_width(1.1);
        cr.stroke()
    };
    cr.restore()?;
    r
}

/// 표: 둥근 사각형 + 머리글 아래 줄·가운데 줄 + 가운데 세로줄.
fn draw_table(cr: &cairo::Context) -> Result<(), cairo::Error> {
    cr.set_line_width(1.4);
    rounded_rect(cr, 1.5, 2.5, 11.0, 9.0, 1.5);
    cr.stroke()?;
    cr.set_line_width(1.2);
    cr.move_to(1.5, 5.6);
    cr.line_to(12.5, 5.6);
    cr.move_to(1.5, 8.6);
    cr.line_to(12.5, 8.6);
    cr.move_to(7.0, 2.5);
    cr.line_to(7.0, 11.5);
    cr.stroke()
}

#[derive(Clone, Copy)]
enum Part {
    Row,
    Col,
}

#[derive(Clone, Copy)]
enum Mark {
    Plus,
    Cross,
}

/// 표 도구 막대 아이콘: 칸 둘로 나뉜 행(또는 열) 하나와 그 옆의 `+`(넣기)·`×`(지우기).
/// `after`면 표시가 행 아래(열 오른쪽), 아니면 위(왼쪽)에 있고 행·열은 반대쪽에 붙는다.
fn draw_table_op(
    cr: &cairo::Context,
    part: Part,
    mark: Mark,
    after: bool,
) -> Result<(), cairo::Error> {
    // 행: 너비 11 × 높이 5. 표시는 남은 쪽 가운데.
    let (band, sign) = if after { (1.5, 10.3) } else { (7.5, 3.7) };
    cr.save()?;
    if let Part::Col = part {
        // 열은 행을 대각선(y = x)으로 뒤집은 모양.
        cr.transform(cairo::Matrix::new(0.0, 1.0, 1.0, 0.0, 0.0, 0.0));
    }
    cr.set_line_width(1.4);
    rounded_rect(cr, 1.5, band, 11.0, 5.0, 1.2);
    cr.stroke()?;
    cr.set_line_width(1.2);
    cr.move_to(7.0, band);
    cr.line_to(7.0, band + 5.0);
    cr.stroke()?;
    cr.set_line_width(1.5);
    match mark {
        Mark::Plus => {
            cr.move_to(7.0 - 2.3, sign);
            cr.line_to(7.0 + 2.3, sign);
            cr.move_to(7.0, sign - 2.3);
            cr.line_to(7.0, sign + 2.3);
        }
        Mark::Cross => {
            cr.move_to(7.0 - 1.8, sign - 1.8);
            cr.line_to(7.0 + 1.8, sign + 1.8);
            cr.move_to(7.0 + 1.8, sign - 1.8);
            cr.line_to(7.0 - 1.8, sign + 1.8);
        }
    }
    cr.stroke()?;
    cr.restore()
}
