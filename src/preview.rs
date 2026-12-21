//! 라이브 프리뷰 분석 (MD-1~10, MD-R1~R6) — GTK와 무관한 순수 모듈.
//!
//! 흐름: `원문 → analyze() → Analysis` (문서가 바뀔 때마다 한 번),
//! 그다음 `Analysis::raw_lines(커서·선택 줄)`로 원문으로 보일 줄 범위를 정하고,
//! 줄마다 `Analysis::resolve(줄, 원문인가)`로 **스타일 구간 목록**([`LineRender`])을 얻는다.
//! GTK 계층은 이 목록을 `GtkTextTag`로 옮기기만 한다. 원문은 절대 바꾸지 않는다 (INT-5).
//!
//! - 줄 번호는 곧 버퍼 줄 번호이고, 줄 안 위치는 **줄 시작 기준 바이트**(`iter_at_line_index`와 같은 단위)다.
//!   GTK는 글을 넣는 순간에 줄을 끊으므로(단독 `\r` 뒤에 나중에 `\n`이 들어오면 문자열은 `\r\n`이어도 두 줄)
//!   줄 경계는 문자열만으로 알 수 없다. 그래서 GTK 계층은 버퍼의 줄별 바이트 수로 [`lines_from_lengths`]를 만들어
//!   [`analyze_with_lines`]에 넘긴다. [`split_lines`]는 한 번에 넣은 글(파일을 처음 열 때)의 GTK 규칙이다.
//! - 강조 규칙은 pulldown-cmark(CommonMark)를 그대로 따른다. 예: `**결과(예시)**를`은 닫는 `**`
//!   앞이 문장 부호이고 뒤가 글자라 굵게가 되지 않는다 (테스트 `korean_punctuation_flanking`).
//! - 덜 끝난 문법(`**굵`)은 파서가 글자로 보므로 저절로 원문 그대로다 (MD-R4).
//!   내용이 빈 요소(`#`만, `[](url)`)는 기호를 숨기지 않는다 (숨기면 글이 사라진 것처럼 보임).

use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};

use crate::lang::Lang;
use crate::markdown::{FileMode, parser_options};
use crate::syntax::{LineTokens, Tok};
use crate::table::{Table, TableBuilder};

/// 버퍼 줄 하나. `start..end`가 내용, `end..next`가 줄 끝 문자(없을 수 있음).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub next: usize,
}

/// GtkTextBuffer와 같은 규칙으로 줄을 나눈다. 항상 한 줄 이상이고, 끝이 줄바꿈이면 마지막에 빈 줄이 있다.
pub fn split_lines(text: &str) -> Vec<Line> {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 40 + 1);
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        let term = match b[i] {
            b'\n' => 1,
            b'\r' if b.get(i + 1) == Some(&b'\n') => 2,
            b'\r' => 1,
            0xE2 if b.get(i + 1) == Some(&0x80) && b.get(i + 2) == Some(&0xA9) => 3, // U+2029
            _ => 0,
        };
        if term == 0 {
            i += 1;
            continue;
        }
        out.push(Line {
            start,
            end: i,
            next: i + term,
        });
        i += term;
        start = i;
    }
    out.push(Line {
        start,
        end: b.len(),
        next: b.len(),
    });
    out
}

/// GTK 줄 하나의 바이트(`bytes_in_line`, 줄 끝 문자 포함)에서 내용 끝: GTK `ends_line`과 같게
/// 처음 나오는 `\r`·`\n`·U+2029 앞.
fn content_end(line: &[u8]) -> usize {
    let mut i = 0;
    while i < line.len() {
        match line[i] {
            b'\r' | b'\n' => return i,
            0xE2 if line.get(i + 1) == Some(&0x80) && line.get(i + 2) == Some(&0xA9) => return i,
            _ => i += 1,
        }
    }
    line.len()
}

/// 버퍼가 알려 준 줄별 바이트 수(`GtkTextIter::bytes_in_line`, 줄 끝 문자 포함)로 줄 목록을 만든다.
/// 합이 문자열 길이와 다르거나 줄 시작이 글자 경계가 아니면 `None` (호출하는 쪽이 [`split_lines`]로 대신한다).
pub fn lines_from_lengths(text: &str, lens: &[usize]) -> Option<Vec<Line>> {
    if lens.is_empty() || lens.iter().sum::<usize>() != text.len() {
        return None;
    }
    let mut out = Vec::with_capacity(lens.len());
    let mut start = 0;
    for &n in lens {
        let next = start + n;
        if !text.is_char_boundary(start) || !text.is_char_boundary(next) {
            return None;
        }
        out.push(Line {
            start,
            end: start + content_end(&text.as_bytes()[start..next]),
            next,
        });
        start = next;
    }
    Some(out)
}

/// GTK에 넘길 줄 안 바이트 위치를 안전하게 (NFR-8): `max`(줄 길이 이하)를 넘지 않게 자르고, 글자 가운데면
/// 가장 가까운 앞쪽 글자 경계로 내린다. GTK는 글자 가운데 위치를 받으면 프로세스를 abort하므로, 위치 계산에
/// 버그가 있어도 표시가 조금 틀리는 데서 그치게 한다. (보정한 위치, 보정했는가).
pub fn fit_offset(line: &str, off: usize, max: usize) -> (usize, bool) {
    let mut o = off.min(max).min(line.len());
    while !line.is_char_boundary(o) {
        o -= 1;
    }
    (o, o != off)
}

/// 화면 스타일 (GtkTextTag 하나에 대응).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    /// 제목 1~6 (줄 전체).
    Heading(u8),
    Strong,
    Emph,
    Strike,
    /// 인라인 코드 내용 (백틱 제외).
    Code,
    /// 코드 블록 내용 줄 (줄 전체).
    CodeBlock,
    /// 코드 블록 펜스 줄 (줄 전체, 흐리게).
    CodeFence,
    /// 링크 텍스트.
    Link,
    /// 원문 이미지 링크 줄의 경로 (`](`와 `)` 사이, 시안 ImagePaste).
    LinkPath,
    /// 원문 기호를 보조 색으로 보인다 (원문 줄).
    Syntax,
    /// 숨김. 렌더링된 줄의 기호 (GTK에서는 아주 작은 투명 글자, ui/preview.rs 참고).
    Hidden,
    /// 자리는 차지하되 글자를 투명하게 (글머리표·체크박스를 그 위에 그린다).
    Conceal,
    /// 체크박스 자리 `[ ]`의 너비를 상자 크기에 맞춘다.
    TaskBox,
    /// 글머리표 자리 뒤 간격을 넓힌다.
    BulletSlot,
    /// 렌더링된 리스트 줄의 앞 들여쓰기 공백을 넓힌다 (MD-5 들여쓰기 단계).
    Indent,
    /// 인용 줄 (깊이 1~3, 줄 전체): 왼쪽 여백 + 흐린 글자.
    Quote(u8),
    /// 보조 색 (체크된 항목).
    Muted,
    /// 원문 상태 표 줄 (줄 전체, 고정폭, TBL-2). 커서 밖 표는 격자로 그린다 ([`Deco::Block`]).
    Table,
    /// 블록 대체(표 격자 등)로 접는 줄: 줄 간격 0 (글자는 [`Style::Hidden`]).
    Collapse,
    /// 접은 코드 블록(MD-14)의 가운데 줄: GTK `invisible`로 높이 0. 숨긴 글자만으로도 줄마다 약 2px이라 수십~수천 줄이면
    /// 한 줄 높이 막대보다 길어진다. 받침 줄과 마지막 줄은 남겨 ↓·↑로 블록에 들어올 수 있게 한다 (높이 0인 줄은 GTK가
    /// 커서 이동에서 건너뛴다, docs/DEV.md 20절).
    Invisible,
    /// 원문 줄의 할 일 표지 `- [ ]` (고정폭: 비례 글꼴에서 기호 사이가 좁아 보이는 것을 막는다).
    RawMarker,
    /// git 메시지 주석 줄 (INT-11).
    Comment,
    /// 코드 블록 문법 강조 (MD-11, SYN-1). 분석([`Analysis::resolve`])은 만들지 않고, GTK 계층이
    /// [`Analysis::code_line`]·[`Analysis::syntax_spans`]로 토큰을 더한다 (블록별 캐시).
    Syn(Tok),
}

/// 줄 위에 따로 그리는 것 (TextView `snapshot_layer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deco {
    /// 글머리표: 이 바이트 위치 글자 자리에 점.
    Bullet { at: u32 },
    /// 체크박스: `[`부터 `]`까지 자리에 상자.
    Checkbox { start: u32, end: u32, checked: bool },
    /// 인용 세로줄.
    QuoteBar { depth: u8 },
    /// 구분선.
    Rule,
    /// 코드 블록 배경.
    CodeBg,
    /// 블록 대체 (docs/DEV.md 9절): 이 줄(단위의 첫 줄, 받침 줄) 위에 단위 `unit`을 다른 표시물로 그린다.
    /// 단위의 줄은 모두 숨기고 접는다. 자리(높이)는 GTK 계층이 표시물 크기를 재서 잡는다.
    /// `key`는 내용이 바뀌면 바뀌는 값 (같은 줄이라도 다시 재게 한다).
    Block { unit: u32, key: u64 },
}

/// 줄 시작 기준 바이트 구간 + 스타일. `end`는 줄 끝 문자까지 덮을 수 있다 (줄 단위 스타일).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub style: Style,
}

/// 줄 하나를 어떻게 보일지.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LineRender {
    /// 원문으로 보이는 줄 (옅은 강조색 배경, MD-R2).
    pub raw: bool,
    pub spans: Vec<Span>,
    pub decos: Vec<Deco>,
}

/// 줄 단위 블록 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineBlock {
    Heading(u8),
    SetextHeading(u8),
    SetextUnderline,
    CodeBlock,
    CodeFence,
    Table,
    /// 이미지만 있는 줄 (MD-12, IMG-5): 커서 밖이면 썸네일.
    Image,
}

/// 분석 단계의 줄 안 표시 (원문/렌더링 결정 전).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Syntax,
    /// 이미지 링크의 경로 (원문에서 [`Style::LinkPath`]).
    LinkPath,
    Strong,
    Emph,
    Strike,
    Code,
    Link,
    Bullet,
    Number,
    TaskBox(bool),
    /// 할 일 항목의 `- ` (원문에서 고정폭, 렌더링에서 숨김).
    TaskLead,
    TaskDone,
    Rule,
    Indent,
}

/// 여러 줄을 한 단위로 원문 전환하는 블록 (MD-R2).
/// 표·이미지처럼 "블록을 다른 표시물로 바꾸기"(TBL-1, IMG-5)도 이 단위에 붙인다 (docs/DEV.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    pub lines: Range<usize>,
    pub kind: UnitKind,
    /// 블록 대체 내용: `UnitKind::Table`이면 [`Analysis::table`]의 번호,
    /// `UnitKind::Image`이면 [`Analysis::image`]의 번호, `UnitKind::CodeBlock`이면 [`Analysis::fold`]의 번호
    /// (긴 코드 블록 접기, MD-14: 블록의 뒷부분만 대체한다, [`Analysis::block_lines`]).
    pub block: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    CodeBlock,
    Table,
    SetextHeading,
    /// 이미지만 있는 줄 하나 (MD-12, IMG-5).
    Image,
}

/// 이미지만 있는 줄의 이미지 (MD-12). 경로 해석·파일 읽기는 GTK 계층이 한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRef {
    /// 링크 대상 그대로 (`<...>`·이스케이프는 푼 값).
    pub url: String,
    /// 설명 글자 (강조 기호 뺀 값).
    pub alt: String,
    /// 내용 값 (url + 설명). 블록 캐시 열쇠.
    pub key: u64,
}

/// 긴 코드 블록 접기 (MD-14, D59): 내용 줄이 기준보다 많은 펜스 코드 블록은 커서 밖에서 앞 [`FOLD_KEEP`]줄만 보이고
/// 나머지 내용 줄과 닫는 펜스 줄을 접어 그 자리에 막대 하나를 그린다. 표시만 바꾼다 (INT-5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeFold {
    /// 접는 줄: 앞 [`FOLD_KEEP`]줄 다음 내용 줄부터 블록 끝까지 (닫는 펜스가 있으면 그 줄까지). 첫 줄이 받침 줄이다.
    pub lines: Range<usize>,
    /// 숨은 내용 줄 수 (닫는 펜스는 세지 않음). 막대 문구 [`fold_label`]의 N.
    pub hidden: usize,
    /// 접는 줄 글자 + 숨은 줄 수의 해시. 블록 캐시·접은 줄 높이 캐시 열쇠 (줄 번호는 넣지 않음).
    pub key: u64,
}

/// 접은 코드 블록에서 여는 펜스 아래로 보이는 내용 줄 수 (MD-14).
pub const FOLD_KEEP: usize = 5;
/// 코드 블록을 접는 기준 내용 줄 수의 기본값 (`[appearance] fold_code_lines`, 0이면 끔).
pub const FOLD_CODE_DEFAULT: usize = 30;

/// 접은 코드 블록 막대 문구 (MD-14).
pub fn fold_label(hidden: usize) -> String {
    format!("⋯ {hidden}줄 더 보기")
}

#[derive(Debug, Clone, Default)]
struct LineInfo {
    block: Option<LineBlock>,
    quote: u8,
    comment: bool,
    unit: Option<u32>,
    /// 강조할 코드 블록 안 내용 줄이면 (블록 번호, 줄 안 내용 시작 바이트) (SYN-1).
    code: Option<(u32, u32)>,
    marks: Vec<(u32, u32, Mark)>,
}

/// 문법 강조할 코드 블록 (MD-11, SYN-1): 펜스 언어를 아는 블록만.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlock {
    pub lang: Lang,
    /// 내용 줄 (펜스 줄 제외).
    pub lines: Range<usize>,
    /// 언어 + 내용 줄 글자의 해시. 토큰 캐시 열쇠 (줄 번호·줄 앞 접두는 넣지 않음: 토큰은 내용 시작 기준).
    pub key: u64,
}

/// 분석 중인 코드 블록: 줄마다 내용이 시작하는 줄 안 바이트 (인용 `> `·목록 들여쓰기 뒤).
struct CodeOpen {
    lang: Option<Lang>,
    fenced: bool,
    lines: Range<usize>,
    starts: Vec<u32>,
}

/// 문서 분석 결과.
#[derive(Debug, Clone)]
pub struct Analysis {
    pub lines: Vec<Line>,
    info: Vec<LineInfo>,
    pub units: Vec<Unit>,
    tables: Vec<Table>,
    images: Vec<ImageRef>,
    /// 문법 강조할 코드 블록 (SYN-1).
    pub code: Vec<CodeBlock>,
    /// 접은 코드 블록 (MD-14). [`Analysis::fold_code`]가 채운다 (분석만으로는 비어 있음).
    folds: Vec<CodeFold>,
}

enum FrameKind {
    Inline(Mark),
    Heading {
        level: u8,
    },
    Item {
        task: Option<(Range<usize>, bool)>,
        nested: Option<usize>,
    },
    Image,
    Table,
    Paragraph,
    Other,
}

struct Frame {
    kind: FrameKind,
    range: Range<usize>,
    children: Vec<Range<usize>>,
}

struct Builder<'a> {
    text: &'a str,
    lines: Vec<Line>,
    info: Vec<LineInfo>,
    units: Vec<Unit>,
    tables: Vec<Table>,
    images: Vec<ImageRef>,
    code: Vec<CodeBlock>,
    code_open: Option<CodeOpen>,
}

impl Builder<'_> {
    fn line_of(&self, off: usize) -> usize {
        // 줄 시작이 off 이하인 마지막 줄.
        self.lines
            .partition_point(|l| l.start <= off)
            .saturating_sub(1)
    }

    /// 줄 경계로 잘라 줄 안 표시로 넣는다 (줄 끝 문자는 제외).
    fn mark(&mut self, r: Range<usize>, m: Mark) {
        if r.start >= r.end {
            return;
        }
        let mut li = self.line_of(r.start);
        while li < self.lines.len() {
            let l = self.lines[li];
            if l.start >= r.end {
                break;
            }
            let s = r.start.max(l.start);
            let e = r.end.min(l.end);
            if s < e {
                self.info[li]
                    .marks
                    .push(((s - l.start) as u32, (e - l.start) as u32, m));
            }
            li += 1;
        }
    }

    /// 범위가 걸친 줄 (마지막 바이트가 있는 줄까지).
    fn lines_of(&self, r: &Range<usize>) -> Range<usize> {
        let a = self.line_of(r.start);
        let b = self.line_of(r.end.saturating_sub(1).max(r.start));
        a..b + 1
    }

    fn set_block(&mut self, lines: Range<usize>, b: LineBlock) {
        for li in lines {
            self.info[li].block = Some(b);
        }
    }

    fn add_unit(&mut self, lines: Range<usize>, kind: UnitKind) -> usize {
        let id = self.units.len() as u32;
        for li in lines.clone() {
            self.info[li].unit = Some(id);
        }
        self.units.push(Unit {
            lines,
            kind,
            block: None,
        });
        id as usize
    }

    /// `r`에서 자식 구간을 뺀 나머지를 기호로.
    fn syntax_gaps(&mut self, r: &Range<usize>, children: &[Range<usize>]) {
        let mut pos = r.start;
        let mut gaps = Vec::new();
        for c in children {
            if c.start > pos {
                gaps.push(pos..c.start.min(r.end));
            }
            pos = pos.max(c.end);
        }
        if pos < r.end {
            gaps.push(pos..r.end);
        }
        for g in gaps {
            self.mark(g, Mark::Syntax);
        }
    }

    /// 코드 블록 안 글자 조각: 줄마다 내용 시작(가장 앞 조각)을 기억한다 (SYN-1).
    fn code_text(&mut self, r: &Range<usize>) {
        let Some(c) = self.code_open.as_ref() else {
            return;
        };
        if r.start >= r.end {
            return;
        }
        let first = c.lines.start;
        let ls = self.lines_of(r);
        for li in ls {
            let l = self.lines[li];
            let st = (r.start.max(l.start) - l.start).min(l.end - l.start) as u32;
            if let Some(c) = self.code_open.as_mut()
                && let Some(slot) = c.starts.get_mut(li.wrapping_sub(first))
            {
                *slot = (*slot).min(st);
            }
        }
    }

    /// 코드 블록 끝: 언어를 알면 강조 블록으로 (내용 줄 = 펜스 줄을 뺀 줄).
    fn code_end(&mut self) {
        let Some(c) = self.code_open.take() else {
            return;
        };
        let Some(lang) = c.lang else { return };
        if !c.fenced {
            return;
        }
        let mut lines = c.lines.start + 1..c.lines.end;
        if lines.end > lines.start && self.info[lines.end - 1].block == Some(LineBlock::CodeFence) {
            lines.end -= 1;
        }
        if lines.is_empty() {
            return;
        }
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        lang.hash(&mut h);
        let id = self.code.len() as u32;
        for li in lines.clone() {
            let l = self.lines[li];
            let len = l.end - l.start;
            // 조각이 없는 줄(빈 줄, 접두만 있는 줄)은 내용 없음. 커밋 메시지 모드의 `#` 주석 줄도 코드가 아니다:
            // 토크나이저에는 빈 줄로 넘겨 강조 없이 주석 모양을 유지한다 (D43 ①).
            let mut st = if self.info[li].comment {
                len
            } else {
                (c.starts[li - c.lines.start] as usize).min(len)
            };
            // 내용 시작은 원문을 자르는 오프셋이다: 늘 글자 경계로 (주석이 아닌 줄은 원문과 `src`가 같다).
            while !self.text.is_char_boundary(l.start + st) {
                st += 1;
            }
            self.info[li].code = Some((id, st as u32));
            self.text[l.start + st..l.end].hash(&mut h);
        }
        self.code.push(CodeBlock {
            lang,
            lines,
            key: h.finish(),
        });
    }

    /// 이미지 하나만 있는 줄의 기호: [`Self::syntax_gaps`]와 같되 마지막 틈 `](경로)`의 경로를 따로 칠한다.
    fn image_syntax(&mut self, r: &Range<usize>, children: &[Range<usize>]) {
        let tail = children.last().map_or(r.start, |c| c.end.max(r.start));
        let path = self.text[tail..r.end]
            .find("](")
            .map(|i| tail + i + 2)
            .filter(|&s| s < r.end && self.text.as_bytes()[r.end - 1] == b')' && s < r.end - 1);
        let Some(ps) = path else {
            self.syntax_gaps(r, children);
            return;
        };
        let pe = r.end - 1;
        self.syntax_gaps(&(r.start..ps), children);
        self.mark(ps..pe, Mark::LinkPath);
        self.mark(pe..r.end, Mark::Syntax);
    }
}

/// 문서 전체를 분석한다. 100KB 문서에서 1ms 안팎 (docs/DEV.md 성능).
pub fn analyze(text: &str, mode: FileMode) -> Analysis {
    analyze_with_lines(text, mode, split_lines(text))
}

/// [`analyze`]와 같되 줄 경계를 받는다 (GTK 버퍼에서 얻은 것, [`lines_from_lengths`]).
pub fn analyze_with_lines(text: &str, mode: FileMode, lines: Vec<Line>) -> Analysis {
    let mut info = vec![LineInfo::default(); lines.len()];
    // INT-11: git 메시지의 `#` 줄은 주석. 같은 길이의 공백으로 바꾼 사본을 파싱해 위치를 유지한다.
    // 분석은 원문 대신 이 사본(`src`)을 자른다: 파서가 주는 오프셋은 사본의 글자 경계이고, 주석 줄 안에서는
    // 원문의 글자 가운데일 수 있다 (`"  ```rust\n#글"`, D43 ①). 주석이 아닌 줄은 두 글이 바이트까지 같다.
    let masked;
    let src: &str = if mode == FileMode::GitMessage {
        let mut bytes = text.as_bytes().to_vec();
        for (li, l) in lines.iter().enumerate() {
            if text[l.start..l.end].starts_with('#') {
                info[li].comment = true;
                bytes[l.start..l.end].fill(b' ');
            }
        }
        // 공백(ASCII)으로만 바꿨으므로 UTF-8 그대로다.
        masked = String::from_utf8(bytes).unwrap_or_default();
        &masked
    } else {
        text
    };
    let mut b = Builder {
        text: src,
        info,
        lines,
        units: Vec::new(),
        tables: Vec::new(),
        images: Vec::new(),
        code: Vec::new(),
        code_open: None,
    };

    let mut stack: Vec<Frame> = Vec::new();
    let mut quotes: Vec<Range<usize>> = Vec::new();
    let mut table: Option<TableBuilder> = None;
    // 이미지 (MD-12): 열린 이미지의 (url, 설명).
    let mut image_open: Vec<(String, String)> = Vec::new();
    // 이미지 설명·표 안에서는 인라인 표시를 하지 않는다 (MD-12·TBL은 다음 단계).
    let suppressed = |stack: &[Frame]| {
        stack
            .iter()
            .any(|f| matches!(f.kind, FrameKind::Image | FrameKind::Table))
    };

    for (ev, r) in Parser::new_ext(src, parser_options()).into_offset_iter() {
        if let Some(tb) = table.as_mut() {
            let lines = &b.lines;
            let line_of = |off: usize| {
                let i = lines.partition_point(|l| l.start <= off).saturating_sub(1);
                (i, lines[i].start, lines[i].end)
            };
            tb.feed(&ev, &r, src, &line_of);
        }
        if let (Event::Text(t) | Event::Code(t), Some((_, alt))) = (&ev, image_open.last_mut()) {
            alt.push_str(t);
        }
        if let Event::Text(_) = ev {
            b.code_text(&r);
        }
        match ev {
            Event::Start(tag) => {
                if let Some(p) = stack.last_mut() {
                    p.children.push(r.clone());
                }
                let kind = match tag {
                    Tag::Strong => FrameKind::Inline(Mark::Strong),
                    Tag::Emphasis => FrameKind::Inline(Mark::Emph),
                    Tag::Strikethrough => FrameKind::Inline(Mark::Strike),
                    Tag::Link { .. } => FrameKind::Inline(Mark::Link),
                    Tag::Image { ref dest_url, .. } => {
                        image_open.push((dest_url.to_string(), String::new()));
                        FrameKind::Image
                    }
                    Tag::Paragraph => FrameKind::Paragraph,
                    Tag::Table(ref aligns) => {
                        table = Some(TableBuilder::new(aligns));
                        FrameKind::Table
                    }
                    Tag::Heading { level, .. } => FrameKind::Heading { level: level as u8 },
                    Tag::Item => FrameKind::Item {
                        task: None,
                        nested: None,
                    },
                    Tag::List(_) => {
                        if let Some(Frame {
                            kind: FrameKind::Item { nested, .. },
                            ..
                        }) = stack.last_mut()
                            && nested.is_none()
                        {
                            *nested = Some(r.start);
                        }
                        FrameKind::Other
                    }
                    Tag::CodeBlock(ref k) => {
                        let lines = b.lines_of(&r);
                        let (lang, fenced) = match k {
                            CodeBlockKind::Fenced(info) => {
                                (crate::lang::from_fence_info(info), true)
                            }
                            CodeBlockKind::Indented => (None, false),
                        };
                        b.code_open = Some(CodeOpen {
                            lang,
                            fenced,
                            starts: vec![u32::MAX; lines.len()],
                            lines: lines.clone(),
                        });
                        if let CodeBlockKind::Fenced(_) = k {
                            b.set_block(lines.clone(), LineBlock::CodeBlock);
                            b.info[lines.start].block = Some(LineBlock::CodeFence);
                            let last = lines.end - 1;
                            if last > lines.start {
                                let (o, l) = (b.lines[lines.start], b.lines[last]);
                                // 여는 펜스와 같은 글자·그 길이 이상이어야 닫는 펜스다 (```` 블록 안의 ``` 줄은 내용).
                                if fence_open(&src[o.start..o.end])
                                    .is_some_and(|f| fence_closes(f, &src[l.start..l.end], false))
                                {
                                    b.info[last].block = Some(LineBlock::CodeFence);
                                }
                            }
                        } else {
                            b.set_block(lines.clone(), LineBlock::CodeBlock);
                        }
                        b.add_unit(lines, UnitKind::CodeBlock);
                        FrameKind::Other
                    }
                    _ => FrameKind::Other,
                };
                stack.push(Frame {
                    kind,
                    range: r,
                    children: Vec::new(),
                });
            }
            Event::End(end) => {
                if let TagEnd::CodeBlock = end {
                    b.code_end();
                }
                let Some(f) = stack.pop() else { continue };
                match (f.kind, end) {
                    (FrameKind::Inline(m), _) => {
                        if suppressed(&stack) || f.children.is_empty() {
                            continue;
                        }
                        let first = f.children[0].start;
                        let last = f.children.iter().map(|c| c.end).max().unwrap_or(first);
                        b.mark(first..last, m);
                        b.syntax_gaps(&f.range, &f.children);
                    }
                    (FrameKind::Heading { level }, TagEnd::Heading(_)) => {
                        let r = f.range;
                        let lines = b.lines_of(&r);
                        let atx = src[r.start..]
                            .trim_start_matches([' ', '\t'])
                            .starts_with('#');
                        if atx {
                            b.set_block(lines, LineBlock::Heading(level));
                            if let (Some(first), Some(last)) = (
                                f.children.first().map(|c| c.start),
                                f.children.iter().map(|c| c.end).max(),
                            ) {
                                b.mark(r.start..first, Mark::Syntax);
                                let le = b.lines[b.line_of(last)].end;
                                b.mark(last..le, Mark::Syntax);
                            }
                        } else if lines.len() >= 2 && !f.children.is_empty() {
                            let last = lines.end - 1;
                            b.set_block(lines.start..last, LineBlock::SetextHeading(level));
                            b.info[last].block = Some(LineBlock::SetextUnderline);
                            b.add_unit(lines, UnitKind::SetextHeading);
                        }
                    }
                    (FrameKind::Item { task, nested }, _) => {
                        let r = f.range;
                        let item_end = nested.unwrap_or(r.end);
                        let ls = b.lines[b.line_of(r.start)].start;
                        if ls < r.start && src[ls..r.start].bytes().all(|c| c == b' ' || c == b'\t')
                        {
                            b.mark(ls..r.start, Mark::Indent);
                        }
                        match task {
                            Some((m, checked)) => {
                                b.mark(r.start..m.start, Mark::TaskLead);
                                b.mark(m.clone(), Mark::TaskBox(checked));
                                if checked {
                                    b.mark(m.end..item_end, Mark::TaskDone);
                                }
                            }
                            None => {
                                let rest = &src.as_bytes()[r.start..r.end];
                                match rest.first() {
                                    Some(b'-' | b'*' | b'+') => {
                                        b.mark(r.start..r.start + 1, Mark::Bullet)
                                    }
                                    Some(c) if c.is_ascii_digit() => {
                                        let n =
                                            rest.iter().take_while(|c| c.is_ascii_digit()).count();
                                        if matches!(rest.get(n), Some(b'.' | b')')) {
                                            b.mark(r.start..r.start + n + 1, Mark::Number);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    (FrameKind::Table, _) => {
                        let lines = b.lines_of(&f.range);
                        b.set_block(lines.clone(), LineBlock::Table);
                        // 원문 상태에서 파이프와 구분 줄은 기호 색 (시안 TableEdit).
                        for li in lines.clone() {
                            let l = b.lines[li];
                            let lt = &src[l.start..l.end];
                            if li == lines.start + 1 {
                                b.mark(l.start..l.end, Mark::Syntax);
                                continue;
                            }
                            let segs = crate::table::row_segments(lt);
                            let mut pos = 0;
                            for s in segs.iter().chain(std::iter::once(&(lt.len()..lt.len()))) {
                                if s.start > pos {
                                    let gap = &lt[pos..s.start];
                                    if let Some(k) = gap.find('|') {
                                        b.mark(
                                            l.start + pos + k..l.start + pos + k + 1,
                                            Mark::Syntax,
                                        );
                                    }
                                }
                                pos = s.end;
                            }
                        }
                        // 줄 전체 (첫 줄 앞 들여쓰기·`> ` 포함): 열쇠가 줄 기준 위치를 가려야 한다.
                        let whole = b.lines[lines.start].start..b.lines[lines.end - 1].end;
                        let id = b.add_unit(lines, UnitKind::Table);
                        // 아주 큰 표(D32)는 격자를 만들지 않는다: 단위는 남기되 표시물(block)이 없어
                        // 커서 밖에서도 원문으로 보인다 (`resolve`), 원문 칸 맞춤도 없다.
                        if let Some(tb) = table.take().filter(|tb| !tb.too_big()) {
                            b.units[id].block = Some(b.tables.len() as u32);
                            b.tables.push(tb.finish(&src[whole]));
                        }
                    }
                    (FrameKind::Image, _) => {
                        // 문단 안에서 줄 하나에 이미지만 있으면(앞뒤 공백만 허용) 썸네일 단위 (MD-12).
                        // 인용 줄(`>`)·리스트 첫 줄(`- `)은 표지가 있어 빠진다 (원문 그대로 보임).
                        let (url, alt) = image_open.pop().unwrap_or_default();
                        if !matches!(
                            stack.last(),
                            Some(Frame {
                                kind: FrameKind::Paragraph,
                                ..
                            })
                        ) {
                            continue;
                        }
                        let lines = b.lines_of(&f.range);
                        if lines.len() != 1 {
                            continue;
                        }
                        let l = b.lines[lines.start];
                        if src[l.start..l.end].trim_matches([' ', '\t']) != &src[f.range.clone()] {
                            continue;
                        }
                        b.set_block(lines.clone(), LineBlock::Image);
                        // 원문 상태: `![`, `](`, `)`는 기호 색, 경로는 그보다 진한 색 (시안 ImagePaste).
                        b.image_syntax(&f.range, &f.children);
                        let id = b.add_unit(lines, UnitKind::Image);
                        let key = {
                            use std::hash::{Hash, Hasher};
                            let mut h = std::collections::hash_map::DefaultHasher::new();
                            url.hash(&mut h);
                            alt.hash(&mut h);
                            h.finish()
                        };
                        b.units[id].block = Some(b.images.len() as u32);
                        b.images.push(ImageRef { url, alt, key });
                    }
                    (_, TagEnd::BlockQuote(_)) => quotes.push(f.range),
                    _ => {}
                }
            }
            Event::TaskListMarker(checked) => {
                if let Some(p) = stack.last_mut() {
                    p.children.push(r.clone());
                }
                if let Some(Frame {
                    kind: FrameKind::Item { task, .. },
                    ..
                }) = stack
                    .iter_mut()
                    .rev()
                    .find(|f| matches!(f.kind, FrameKind::Item { .. }))
                {
                    *task = Some((r, checked));
                }
            }
            Event::Code(_) => {
                if let Some(p) = stack.last_mut() {
                    p.children.push(r.clone());
                }
                if suppressed(&stack) {
                    continue;
                }
                let s = &src.as_bytes()[r.clone()];
                let n = s.iter().take_while(|&&c| c == b'`').count();
                let m = s.iter().rev().take_while(|&&c| c == b'`').count();
                if n > 0 && n == m && 2 * n < s.len() {
                    b.mark(r.start..r.start + n, Mark::Syntax);
                    b.mark(r.start + n..r.end - n, Mark::Code);
                    b.mark(r.end - n..r.end, Mark::Syntax);
                }
            }
            Event::Rule => {
                let li = b.line_of(r.start);
                let le = b.lines[li].end;
                b.mark(r.start..le, Mark::Rule);
            }
            _ => {
                if let Some(p) = stack.last_mut() {
                    p.children.push(r);
                }
            }
        }
    }

    // 인용 (MD-7): 줄마다 깊이를 세고, 바깥부터 `>`(와 뒤 공백 하나)를 기호로.
    quotes.sort_by_key(|q| (q.start, std::cmp::Reverse(q.end)));
    let mut per_line: Vec<Vec<usize>> = vec![Vec::new(); b.lines.len()];
    for q in &quotes {
        for li in b.lines_of(q) {
            per_line[li].push(q.start);
        }
    }
    let bytes = src.as_bytes();
    for (li, starts) in per_line.into_iter().enumerate() {
        if starts.is_empty() {
            continue;
        }
        b.info[li].quote = starts.len().min(3) as u8;
        let l = b.lines[li];
        let mut pos = l.start;
        for qs in starts {
            pos = pos.max(qs);
            while pos < l.end && matches!(bytes[pos], b' ' | b'\t') {
                pos += 1;
            }
            if pos < l.end && bytes[pos] == b'>' {
                let e = if bytes.get(pos + 1) == Some(&b' ') {
                    pos + 2
                } else {
                    pos + 1
                };
                let e = e.min(l.end);
                b.mark(pos..e, Mark::Syntax);
                pos = e;
            } else {
                break;
            }
        }
    }

    for i in &mut b.info {
        i.marks.sort_by_key(|m| (m.0, m.1));
    }
    Analysis {
        lines: b.lines,
        info: b.info,
        units: b.units,
        tables: b.tables,
        images: b.images,
        code: b.code,
        folds: Vec::new(),
    }
}

impl Analysis {
    /// 줄의 바이트 길이 (줄 끝 문자 포함): 줄 전체를 덮는 [`Span`]의 끝.
    pub fn line_len(&self, line: usize) -> usize {
        self.lines.get(line).map_or(0, |l| l.next - l.start)
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// 줄 내용의 바이트 범위 (줄 끝 문자 제외, 분석한 원문 기준).
    pub fn line_bytes(&self, line: usize) -> Option<Range<usize>> {
        self.lines.get(line).map(|l| l.start..l.end)
    }

    /// 이 줄이 속한 여러 줄 단위 블록.
    pub fn unit_of(&self, line: usize) -> Option<&Unit> {
        self.info
            .get(line)
            .and_then(|i| i.unit)
            .map(|u| &self.units[u as usize])
    }

    /// 블록 대체 단위의 표 모델 (`Unit::block`).
    pub fn table(&self, unit: &Unit) -> Option<&Table> {
        if unit.kind != UnitKind::Table {
            return None;
        }
        self.tables.get(unit.block? as usize)
    }

    /// 이미지 줄 단위의 이미지 (`Unit::block`, MD-12).
    pub fn image(&self, unit: &Unit) -> Option<&ImageRef> {
        if unit.kind != UnitKind::Image {
            return None;
        }
        self.images.get(unit.block? as usize)
    }

    /// 접은 코드 블록 단위의 접기 (`Unit::block`, MD-14).
    pub fn fold(&self, unit: &Unit) -> Option<&CodeFold> {
        if unit.kind != UnitKind::CodeBlock {
            return None;
        }
        self.folds.get(unit.block? as usize)
    }

    pub fn unit(&self, id: u32) -> Option<&Unit> {
        self.units.get(id as usize)
    }

    /// 블록 대체 단위에서 커서 밖일 때 접고 표시물로 바꾸는 줄. 표·이미지는 단위 전체, 접은 코드 블록은 뒷부분
    /// ([`CodeFold::lines`]). 첫 줄이 받침 줄(표시물을 그리는 줄)이다.
    pub fn block_lines(&self, unit: &Unit) -> Range<usize> {
        match self.fold(unit) {
            Some(f) => f.lines.clone(),
            None => unit.lines.clone(),
        }
    }

    /// 이 줄이 커서 밖에서 다른 표시물로 바뀌는 단위(표 등)의 접는 줄([`Self::block_lines`])이면 그 단위 번호.
    /// 접은 코드 블록의 앞부분(여는 펜스와 앞 [`FOLD_KEEP`]줄)은 아니다.
    pub fn block_unit_of(&self, line: usize) -> Option<u32> {
        let id = self.info.get(line)?.unit?;
        let u = &self.units[id as usize];
        u.block?;
        self.block_lines(u).contains(&line).then_some(id)
    }

    /// 긴 코드 블록 접기 (MD-14, D59): 내용 줄(펜스 줄 빼고)이 `min`줄보다 많은 펜스 코드 블록(``` ` ``` `` · `~~~`,
    /// 닫는 펜스 없이 문서·바깥 블록 끝까지 가는 것 포함)의 뒷부분을 접을 단위로 정한다. `min`이 0이면 끈다.
    /// 들여쓴 코드 블록은 접지 않는다. `text`는 분석한 원문 (캐시 열쇠). 분석([`analyze`]) 뒤 한 번 부른다.
    pub fn fold_code(&mut self, text: &str, min: usize) {
        use std::hash::{Hash, Hasher};
        if min == 0 {
            return;
        }
        for u in &mut self.units {
            if u.kind != UnitKind::CodeBlock || u.block.is_some() {
                continue;
            }
            let first = u.lines.start;
            if self.info[first].block != Some(LineBlock::CodeFence) {
                continue; // 들여쓴 코드 블록
            }
            let last = u.lines.end - 1;
            // 닫는 펜스: 분석이 펜스 줄로 본 줄, 또는 인용·목록 안이라 접두(`> `)가 붙은 펜스 줄. 여는 펜스와 같은 글자로
            // 그 길이 이상이고 뒤에 공백만 있어야 한다 (백틱 4개로 연 블록 안의 백틱 3개 줄, ``` 블록 안의 ~~~ 줄은 내용).
            let line_text = |li: usize| {
                let l = self.lines[li];
                text.get(l.start..l.end).unwrap_or("")
            };
            let fence_like = || {
                fence_open(line_text(first))
                    .is_some_and(|open| fence_closes(open, line_text(last), true))
            };
            let closed = last > first
                && (self.info[last].block == Some(LineBlock::CodeFence) || fence_like());
            let content = first + 1..if closed { last } else { u.lines.end };
            if content.len() <= min.max(FOLD_KEEP) {
                continue;
            }
            let lines = content.start + FOLD_KEEP..u.lines.end;
            let hidden = content.end - lines.start;
            let mut h = std::collections::hash_map::DefaultHasher::new();
            hidden.hash(&mut h);
            let (a, b) = (
                self.lines[lines.start].start,
                self.lines[lines.end - 1].next,
            );
            text.get(a..b).unwrap_or("").hash(&mut h);
            u.block = Some(self.folds.len() as u32);
            self.folds.push(CodeFold {
                lines,
                hidden,
                key: h.finish(),
            });
        }
    }

    /// 커서 밖에서 보이지 않는(높이 0) 접은 코드 블록 가운데 줄이면 그 가운데 줄 범위 (받침 줄과 마지막 줄 사이).
    /// GTK 계층이 이 범위를 한꺼번에 칠한다 (큰 삽입 뒤 칠하는 줄 수 상한, D43 ②).
    pub fn fold_middle(&self, line: usize) -> Option<Range<usize>> {
        let (_, f) = self.fold_at(line)?;
        let mid = f.lines.start + 1..f.lines.end.saturating_sub(1);
        mid.contains(&line).then_some(mid)
    }

    /// 커서 밖이면 접히는 코드 블록 줄이면 (단위 번호, 접기).
    fn fold_at(&self, line: usize) -> Option<(u32, &CodeFold)> {
        let id = self.block_unit_of(line)?;
        Some((id, self.fold(&self.units[id as usize])?))
    }

    /// 강조할 코드 블록의 내용 줄이면 (블록, 블록 안 몇째 줄, 줄 안 내용 시작 바이트) (SYN-1).
    pub fn code_line(&self, line: usize) -> Option<(&CodeBlock, usize, u32)> {
        let (id, st) = self.info.get(line)?.code?;
        let cb = &self.code[id as usize];
        Some((cb, line - cb.lines.start, st))
    }

    /// 코드 블록 내용 줄의 글자 (줄 끝 문자·인용 접두 제외). `text`는 분석한 원문.
    pub fn code_texts<'a>(
        &'a self,
        cb: &CodeBlock,
        text: &'a str,
    ) -> impl Iterator<Item = &'a str> {
        cb.lines.clone().map(move |li| {
            let l = self.lines[li];
            let st = self.info[li].code.map_or(l.end - l.start, |c| c.1 as usize);
            text.get(l.start + st..l.end).unwrap_or("")
        })
    }

    /// 줄 하나의 토큰(내용 시작 기준)을 줄 기준 스타일 구간으로. 줄 내용 끝을 넘지 않는다.
    pub fn syntax_spans(&self, line: usize, tokens: &LineTokens) -> Vec<Span> {
        let Some((_, _, st)) = self.code_line(line) else {
            return Vec::new();
        };
        let l = self.lines[line];
        let len = (l.end - l.start) as u32;
        tokens
            .iter()
            .filter_map(|&(a, b, t)| {
                let (a, b) = ((st + a).min(len), (st + b).min(len));
                (a < b).then_some(Span {
                    start: a,
                    end: b,
                    style: Style::Syn(t),
                })
            })
            .collect()
    }

    /// 원문으로 보일 줄 범위 (MD-R2): 커서·선택이 걸친 줄 `first..=last`에,
    /// 걸친 여러 줄 블록(코드 블록·표·setext 제목)을 통째로 더한다.
    pub fn raw_lines(&self, first: usize, last: usize) -> Range<usize> {
        let n = self.lines.len();
        let mut a = first.min(n - 1);
        let mut b = last.min(n - 1).max(a);
        if let Some(u) = self.unit_of(a) {
            a = a.min(u.lines.start);
        }
        if let Some(u) = self.unit_of(b) {
            b = b.max(u.lines.end - 1);
        }
        a..b + 1
    }

    /// 줄 하나의 스타일 구간 (`raw`: 원문으로 보이는가).
    pub fn resolve(&self, line: usize, raw: bool) -> LineRender {
        let Some(info) = self.info.get(line) else {
            return LineRender::default();
        };
        // 격자가 없는 표(D32 아주 큰 표)는 커서 밖에서도 원문 모양이다.
        let raw =
            raw || (info.block == Some(LineBlock::Table) && self.block_unit_of(line).is_none());
        let l = self.lines[line];
        let all = (l.next - l.start) as u32;
        let len = (l.end - l.start) as u32;
        let mut out = LineRender {
            raw,
            spans: Vec::new(),
            decos: Vec::new(),
        };
        let span = |out: &mut LineRender, start: u32, end: u32, style: Style| {
            out.spans.push(Span { start, end, style });
        };

        if info.quote > 0 {
            span(&mut out, 0, all, Style::Quote(info.quote));
            out.decos.push(Deco::QuoteBar { depth: info.quote });
        }
        if info.comment {
            span(&mut out, 0, all, Style::Comment);
        }
        if !raw && let Some((uid, f)) = self.fold_at(line) {
            // 긴 코드 블록 접기 (MD-14): 블록 대체처럼 줄을 숨기고 접는다. 코드 블록 배경은 이어지게 두고(막대가 그 위에
            // 그려짐), 받침 줄(접는 첫 줄)에 막대를 그린다. 문법 강조 토큰은 GTK 계층이 접은 줄에는 붙이지 않는다.
            if line > f.lines.start && line + 1 < f.lines.end {
                // 가운데 줄은 높이 0 (`invisible`이면 GTK가 배치하지 않으니 다른 태그는 필요 없다). 인용·주석 구간도 빼서
                // 늘 `[Invisible]` 하나다: GTK 계층이 이 모양으로 "이미 칠함"을 보고 덩어리째 칠한다 (`paint_hidden`).
                out.spans.clear();
                out.decos.clear();
                span(&mut out, 0, all, Style::Invisible);
            } else {
                span(&mut out, 0, all, Style::Hidden);
                span(&mut out, 0, all, Style::Collapse);
            }
            out.decos.push(Deco::CodeBg);
            if f.lines.start == line {
                out.decos.push(Deco::Block {
                    unit: uid,
                    key: f.key,
                });
            }
            return out;
        }
        match info.block {
            Some(LineBlock::Heading(h)) => span(&mut out, 0, all, Style::Heading(h)),
            // setext 제목은 원문 상태에선 일반 글로 둔다: 문단 아래에 `-`를 치는 순간
            // 윗줄이 제목으로 커졌다 작아지는 흔들림을 막는다 (MD-R4).
            Some(LineBlock::SetextHeading(h)) if !raw => span(&mut out, 0, all, Style::Heading(h)),
            Some(LineBlock::SetextHeading(_)) => {}
            Some(LineBlock::SetextUnderline) => {
                if raw {
                    span(&mut out, 0, len, Style::Syntax);
                } else {
                    // 줄 끝 문자까지 숨겨 줄 자체가 화면에서 빠지게 한다.
                    span(&mut out, 0, all, Style::Hidden);
                }
            }
            Some(LineBlock::CodeBlock) => {
                span(&mut out, 0, all, Style::CodeBlock);
                out.decos.push(Deco::CodeBg);
            }
            Some(LineBlock::CodeFence) => {
                span(&mut out, 0, all, Style::CodeFence);
                out.decos.push(Deco::CodeBg);
            }
            Some(LineBlock::Table) if raw => span(&mut out, 0, all, Style::Table),
            Some(LineBlock::Table) => {
                // 블록 대체 (TBL-1): 줄을 숨기고 접는다. 받침 줄(첫 줄)에 격자를 그린다.
                span(&mut out, 0, all, Style::Hidden);
                span(&mut out, 0, all, Style::Collapse);
                if let Some(uid) = info.unit {
                    let u = &self.units[uid as usize];
                    if u.lines.start == line
                        && let Some(t) = self.table(u)
                    {
                        out.decos.push(Deco::Block {
                            unit: uid,
                            key: t.key,
                        });
                    }
                }
                return out;
            }
            Some(LineBlock::Image) if !raw => {
                // 블록 대체 (IMG-5): 줄을 숨기고 접은 뒤 썸네일을 그린다. 파일을 찾을 수 없으면
                // GTK 계층이 원문(raw) 결과로 바꿔 칠한다.
                span(&mut out, 0, all, Style::Hidden);
                span(&mut out, 0, all, Style::Collapse);
                if let Some(uid) = info.unit
                    && let Some(img) = self.image(&self.units[uid as usize])
                {
                    out.decos.push(Deco::Block {
                        unit: uid,
                        key: img.key,
                    });
                }
                return out;
            }
            Some(LineBlock::Image) => {}
            None => {}
        }

        for &(s, e, m) in &info.marks {
            match m {
                Mark::Strong => span(&mut out, s, e, Style::Strong),
                Mark::Emph => span(&mut out, s, e, Style::Emph),
                Mark::Strike => span(&mut out, s, e, Style::Strike),
                Mark::Code => span(&mut out, s, e, Style::Code),
                Mark::Link => span(&mut out, s, e, Style::Link),
                Mark::LinkPath if raw => span(&mut out, s, e, Style::LinkPath),
                Mark::LinkPath => span(&mut out, s, e, Style::Hidden),
                Mark::TaskDone => span(&mut out, s, e, Style::Muted),
                Mark::Syntax if raw => span(&mut out, s, e, Style::Syntax),
                Mark::Syntax => span(&mut out, s, e, Style::Hidden),
                Mark::Number if raw => span(&mut out, s, e, Style::Syntax),
                Mark::Number => {}
                Mark::Bullet if raw => span(&mut out, s, e, Style::Syntax),
                Mark::Indent if raw => {}
                Mark::Indent => span(&mut out, s, e, Style::Indent),
                Mark::Bullet => {
                    span(&mut out, s, e, Style::Conceal);
                    span(&mut out, s, e, Style::BulletSlot);
                    out.decos.push(Deco::Bullet { at: s });
                }
                Mark::TaskBox(_) if raw => {
                    span(&mut out, s, e, Style::Syntax);
                    span(&mut out, s, e, Style::RawMarker);
                }
                Mark::TaskLead if raw => {
                    span(&mut out, s, e, Style::Syntax);
                    span(&mut out, s, e, Style::RawMarker);
                }
                Mark::TaskLead => span(&mut out, s, e, Style::Hidden),
                Mark::TaskBox(checked) => {
                    span(&mut out, s, e, Style::Conceal);
                    span(&mut out, s, e, Style::TaskBox);
                    out.decos.push(Deco::Checkbox {
                        start: s,
                        end: e,
                        checked,
                    });
                }
                Mark::Rule if raw => span(&mut out, s, e, Style::Syntax),
                Mark::Rule => {
                    // 줄 높이를 유지하려고 숨기지 않고 투명하게 둔다 (그 위에 선을 그림).
                    span(&mut out, s, e, Style::Conceal);
                    out.decos.push(Deco::Rule);
                }
            }
        }
        out
    }
}

/// 테스트·벤치용: 원문과 원문으로 보일 줄 범위로 모든 줄의 스타일 구간을 만든다.
pub fn render(text: &str, raw: Range<usize>) -> Vec<LineRender> {
    let a = analyze(text, FileMode::Markdown);
    (0..a.line_count())
        .map(|i| a.resolve(i, raw.contains(&i)))
        .collect()
}

/// 성능 측정용 문서: `lines`줄, 줄마다 여러 문법이 섞인 약 50바이트 (2,000줄 ≈ 100KB).
pub fn bench_doc(lines: usize) -> String {
    let pat = [
        "# 제목 {} 로그인 버그 수정 작업 메모입니다 정리\n",
        "**세션 만료** 후 새로고침하면 `무한` 리다이렉트 {}\n",
        "- [ ] `auth/middleware.ts`의 토큰 만료 검사 {}\n",
        "- [x] 재현 절차 정리하고 *기울임* ~~취소~~ 확인 {}\n",
        "> 인용문 [링크](http://example.com/a) 내용입니다 {}\n",
        "일반 문단 글자가 이어지는 줄입니다 가나다라마바 {}\n",
        "1. 번호 목록 항목 **굵게** 그리고 보통 글자 {}\n",
        "```\n",
        "let x = 1; // 코드 블록 안의 # 과 ** 는 그대로 {}\n",
        "```\n",
    ];
    let mut s = String::with_capacity(lines * 60);
    for i in 0..lines {
        s.push_str(&pat[i % pat.len()].replace("{}", &i.to_string()));
    }
    s
}

/// 성능 측정용 문서: [`bench_doc`]의 줄 사이에 표 `tables`개를 고르게 넣는다 (표마다 머리글 + 4행 × 3열, 한글 포함).
pub fn bench_doc_tables(lines: usize, tables: usize) -> String {
    let body = bench_doc(lines);
    let every = (lines / tables.max(1)).max(1);
    let mut s = String::with_capacity(body.len() + tables * 200);
    let mut n = 0;
    for (i, l) in body.split_inclusive('\n').enumerate() {
        s.push_str(l);
        // 코드 블록 안에 넣지 않도록 펜스 닫는 줄(10줄마다 마지막 줄) 다음에만 넣는다.
        if n < tables && i + 1 >= every * (n + 1) && i % 10 == 9 {
            s.push_str(&format!(
                "\n| 환경 {n} | 결과 | 비고 |\n|:---|:-:|--:|\n| Chrome 131 | **재현됨** | 로그인 직후 |\n| Firefox 133 | 정상 | `auth` 확인 |\n| Safari 18 | ~~재현~~ 정상 | 한글이 섞인 셀 |\n| Edge | 재현됨 | [링크](http://x) |\n\n"
            ));
            n += 1;
        }
    }
    s
}

/// 여는 펜스 줄이면 (펜스 글자, 길이): 앞의 공백·인용 `>`·목록 표지(`- `, `* `, `+ `, `1. `, `1) `)를 떼고 본다.
fn fence_open(line: &str) -> Option<(char, usize)> {
    let mut t = line;
    loop {
        let s = t.trim_start_matches([' ', '\t']);
        if let Some(r) = s.strip_prefix('>') {
            t = r;
            continue;
        }
        if let Some(r) = s.strip_prefix(['-', '*', '+'])
            && r.starts_with([' ', '\t'])
        {
            t = r;
            continue;
        }
        let digits = s.bytes().take_while(u8::is_ascii_digit).count();
        if (1..=9).contains(&digits)
            && let Some(r) = s[digits..].strip_prefix(['.', ')'])
            && r.starts_with([' ', '\t'])
        {
            t = r;
            continue;
        }
        t = s;
        break;
    }
    let c = t.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = t.chars().take_while(|x| *x == c).count();
    (n >= 3).then_some((c, n))
}

/// 닫는 펜스 줄인가: 여는 펜스 `open`과 같은 글자로 그 길이 이상이고 뒤에 공백만. 앞 공백은 떼고, `quoted`면 인용 `>`도 뗀다.
fn fence_closes(open: (char, usize), line: &str, quoted: bool) -> bool {
    let t = if quoted {
        line.trim_start_matches([' ', '\t', '>'])
    } else {
        line.trim_start_matches([' ', '\t'])
    };
    let m = t.chars().take_while(|x| *x == open.0).count();
    m >= open.1 && m >= 3 && t[m * open.0.len_utf8()..].trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (스타일, 해당 원문 조각) 목록으로 바꿔 읽기 쉽게.
    fn pieces(text: &str, raw: bool) -> Vec<Vec<(Style, String)>> {
        let a = analyze(text, FileMode::Markdown);
        (0..a.line_count())
            .map(|i| {
                let l = a.lines[i];
                a.resolve(i, raw)
                    .spans
                    .iter()
                    .map(|s| {
                        let t = &text[l.start + s.start as usize..l.start + s.end as usize];
                        (s.style, t.to_string())
                    })
                    .collect()
            })
            .collect()
    }

    fn has(p: &[(Style, String)], style: Style, t: &str) -> bool {
        p.iter().any(|(s, x)| *s == style && x == t)
    }

    #[test]
    fn lines_from_buffer_lengths() {
        // 한 번에 넣은 글은 split_lines와 같다.
        for t in [
            "",
            "a",
            "a\n",
            "가\r\n나\r다\u{2029}라\n",
            "\r\n\r\n",
            "\r\r\n\n",
        ] {
            let lens: Vec<usize> = split_lines(t).iter().map(|l| l.next - l.start).collect();
            assert_eq!(lines_from_lengths(t, &lens), Some(split_lines(t)), "{t:?}");
        }
        // 결함: 단독 `\r` 뒤에 나중에 `\n`을 넣으면 문자열은 `\r\n`이지만 GTK에서는 두 줄이다
        // (GTK 4.14 실측: "가\r나다"의 둘째 줄 처음에 "\n" → 줄 바이트 4, 1, 6).
        let t = "가\r\n나다";
        assert_eq!(split_lines(t).len(), 2);
        let l = lines_from_lengths(t, &[4, 1, 6]).unwrap();
        let s: Vec<(&str, &str)> = l
            .iter()
            .map(|l| (&t[l.start..l.end], &t[l.end..l.next]))
            .collect();
        assert_eq!(s, [("가", "\r"), ("", "\n"), ("나다", "")]);
        // 붙여넣기 "x\r"을 `\n` 앞에: "가x\r\n나" → GTK 줄 3개 (5, 1, 3).
        let l = lines_from_lengths("가x\r\n나", &[5, 1, 3]).unwrap();
        assert_eq!(
            l.iter().map(|l| l.end - l.start).collect::<Vec<_>>(),
            [4, 0, 3]
        );
        // 맞지 않는 길이는 None.
        assert_eq!(lines_from_lengths("가나", &[1, 5]), None);
        assert_eq!(lines_from_lengths("가나", &[3]), None);
        assert_eq!(lines_from_lengths("가", &[]), None);
        // GTK 줄 안에 `\r`이 끼는 경우(`\r`과 `\n` 사이에 넣음)도 내용은 첫 `\r` 앞까지 (`ends_line`과 같게).
        let l = lines_from_lengths("ab\rX\nc", &[5, 1]).unwrap();
        assert_eq!((l[0].end, l[0].next), (2, 5));

        // 재현 시나리오 (리뷰): "가\r" + Enter로 생긴 빈 줄 뒤의 줄 번호가 버퍼와 같아야 한다.
        let t = "가\r\nXY가나다\na**b** c\n끝";
        let gtk = [4, 1, 12, 9, 3];
        let a = analyze_with_lines(t, FileMode::Markdown, lines_from_lengths(t, &gtk).unwrap());
        assert_eq!(a.line_count(), 5);
        let r = a.resolve(3, false);
        assert!(
            r.spans
                .iter()
                .any(|s| s.style == Style::Hidden && (s.start, s.end) == (1, 3)),
            "{r:?}"
        );
        for li in 0..a.line_count() {
            let l = a.lines[li];
            let full = &t[l.start..l.next];
            for raw in [false, true] {
                for sp in a.resolve(li, raw).spans {
                    for o in [sp.start as usize, sp.end as usize] {
                        assert!(o <= full.len() && full.is_char_boundary(o), "{li} {sp:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn fit_offset_boundaries() {
        let l = "a가\r\n";
        assert_eq!(fit_offset(l, 0, l.len()), (0, false));
        assert_eq!(fit_offset(l, 1, l.len()), (1, false));
        assert_eq!(fit_offset(l, 2, l.len()), (1, true));
        assert_eq!(fit_offset(l, 3, l.len()), (1, true));
        assert_eq!(fit_offset(l, 4, l.len()), (4, false));
        assert_eq!(fit_offset(l, 6, l.len()), (6, false));
        assert_eq!(fit_offset(l, 99, l.len()), (6, true));
        // 줄 끝 문자 앞까지만 (커서 자리).
        assert_eq!(fit_offset(l, 5, 4), (4, true));
        assert_eq!(fit_offset("", 3, 0), (0, true));
        assert_eq!(fit_offset("😀", 3, 4), (0, true));
    }

    #[test]
    fn lines_like_gtk() {
        let t = "a\nb\r\nc\rd\u{2029}e";
        let l = split_lines(t);
        let s: Vec<&str> = l.iter().map(|l| &t[l.start..l.end]).collect();
        assert_eq!(s, ["a", "b", "c", "d", "e"]);
        assert_eq!(split_lines("").len(), 1);
        assert_eq!(split_lines("x\n").len(), 2);
        assert_eq!(split_lines("\r\n\r\n").len(), 3);
    }

    #[test]
    fn heading_hides_marker() {
        let p = pieces("# 로그인 버그 수정\n## 확인할 것 ##\n", false);
        assert!(has(&p[0], Style::Heading(1), "# 로그인 버그 수정\n"));
        assert!(has(&p[0], Style::Hidden, "# "));
        assert!(has(&p[1], Style::Heading(2), "## 확인할 것 ##\n"));
        assert!(has(&p[1], Style::Hidden, "## "));
        assert!(has(&p[1], Style::Hidden, " ##"));
        let raw = pieces("# 제목", true);
        assert!(has(&raw[0], Style::Syntax, "# "));
        assert!(has(&raw[0], Style::Heading(1), "# 제목"));
        for lv in 1..=6u8 {
            let t = format!("{} h", "#".repeat(lv as usize));
            assert!(has(&pieces(&t, false)[0], Style::Heading(lv), &t));
        }
    }

    #[test]
    fn empty_heading_keeps_marker() {
        // MD-R4: `#`만 친 줄은 숨길 내용이 없으니 기호를 그대로 둔다.
        let p = pieces("#\n", false);
        assert!(p[0].iter().all(|(s, _)| *s != Style::Hidden));
    }

    #[test]
    fn strong_emph_strike() {
        let t = "**세션 만료** 후 *기울* ~~취소~~";
        let p = pieces(t, false);
        assert!(has(&p[0], Style::Strong, "세션 만료"));
        assert!(has(&p[0], Style::Emph, "기울"));
        assert!(has(&p[0], Style::Strike, "취소"));
        let hidden: Vec<_> = p[0].iter().filter(|(s, _)| *s == Style::Hidden).collect();
        assert_eq!(hidden.len(), 6);
        let raw = pieces(t, true);
        assert!(has(&raw[0], Style::Syntax, "**"));
        assert!(has(&raw[0], Style::Strong, "세션 만료"));
        assert!(raw[0].iter().all(|(s, _)| *s != Style::Hidden));
    }

    #[test]
    fn nested_emphasis() {
        let p = pieces("***강*** **굵게 *기울* 굵게**", false);
        assert!(has(&p[0], Style::Strong, "강"));
        assert!(has(&p[0], Style::Emph, "**강**"));
        assert!(has(&p[0], Style::Strong, "굵게 *기울* 굵게"));
        assert!(has(&p[0], Style::Emph, "기울"));
        // `***` 앞의 `*`(기울임)과 `**`(굵게)가 모두 숨겨진다.
        let hidden: String = p[0]
            .iter()
            .filter(|(s, _)| *s == Style::Hidden)
            .map(|(_, t)| t.as_str())
            .collect();
        assert_eq!(hidden, "*".repeat(12));
    }

    #[test]
    fn unfinished_syntax_stays_raw() {
        // MD-R4: 덜 끝난 문법은 글자 그대로 (스타일·숨김 없음).
        for t in ["**굵", "*기울", "`코드", "[링크](", "~~취", "**굵게 *"] {
            let p = pieces(t, false);
            assert!(
                p[0].iter().all(|(s, _)| *s != Style::Hidden),
                "{t}: {:?}",
                p[0]
            );
        }
        assert!(
            pieces("[](http://x)", false)[0]
                .iter()
                .all(|(s, _)| *s != Style::Hidden)
        );
    }

    #[test]
    fn korean_punctuation_flanking() {
        // CommonMark 규칙 그대로: 닫는 `**` 앞이 문장 부호, 뒤가 글자면 닫히지 않는다.
        let p = pieces("**결과(예시)**를 봐", false);
        assert!(p[0].iter().all(|(s, _)| *s != Style::Strong));
        // 띄어 쓰면 굵게가 된다.
        let p = pieces("**결과(예시)** 를 봐", false);
        assert!(has(&p[0], Style::Strong, "결과(예시)"));
        // 문장 부호가 없으면 붙여 써도 된다.
        let p = pieces("**결과**를 봐", false);
        assert!(has(&p[0], Style::Strong, "결과"));
    }

    #[test]
    fn inline_code() {
        let t = "- [ ] `auth/middleware.ts`의 토큰 ``a`b``";
        let p = pieces(t, false);
        assert!(has(&p[0], Style::Code, "auth/middleware.ts"));
        assert!(has(&p[0], Style::Code, "a`b"));
        assert!(has(&p[0], Style::Hidden, "``"));
        // 리스트 안 코드 안의 `*`는 강조가 아니다.
        let p = pieces("- `*a*` b", false);
        assert!(has(&p[0], Style::Code, "*a*"));
        assert!(p[0].iter().all(|(s, _)| *s != Style::Emph));
    }

    #[test]
    fn code_block() {
        let t = "앞\n```rust\n# 제목 아님\n**굵게 아님**\n```\n뒤";
        let a = analyze(t, FileMode::Markdown);
        let p = pieces(t, false);
        assert!(has(&p[1], Style::CodeFence, "```rust\n"));
        assert!(has(&p[2], Style::CodeBlock, "# 제목 아님\n"));
        assert!(
            p[2].iter()
                .all(|(s, _)| !matches!(s, Style::Heading(_) | Style::Hidden))
        );
        assert!(p[3].iter().all(|(s, _)| *s != Style::Strong));
        assert!(has(&p[4], Style::CodeFence, "```\n"));
        assert!(p[5].is_empty());
        // 커서가 코드 블록 한 줄에 있으면 블록 전체가 원문 (MD-R2).
        assert_eq!(a.raw_lines(2, 2), 1..5);
        assert_eq!(a.raw_lines(0, 0), 0..1);
        assert_eq!(a.raw_lines(5, 5), 5..6);
        assert!(a.resolve(2, false).decos.contains(&Deco::CodeBg));
        // 닫히지 않은 펜스는 문서 끝까지.
        let a = analyze("```\nx\ny", FileMode::Markdown);
        assert_eq!(a.raw_lines(2, 2), 0..3);
        // 들여쓰기 코드 블록.
        let p = pieces("    code\n", false);
        assert!(has(&p[0], Style::CodeBlock, "    code\n"));
    }

    /// 코드 블록 강조 (SYN-1): 줄마다 (토큰 글자, 종류). GTK 계층과 같은 경로(code_texts → highlight → syntax_spans).
    fn syn(text: &str, lines: Option<Vec<Line>>) -> Vec<Vec<(String, Tok)>> {
        syn_mode(text, lines, FileMode::Markdown)
    }

    fn syn_mode(text: &str, lines: Option<Vec<Line>>, mode: FileMode) -> Vec<Vec<(String, Tok)>> {
        let a = match lines {
            Some(l) => analyze_with_lines(text, mode, l),
            None => analyze(text, mode),
        };
        let mut per_block = std::collections::HashMap::new();
        for cb in &a.code {
            per_block.insert(
                cb.key,
                crate::syntax::highlight_lines(cb.lang, a.code_texts(cb, text)),
            );
        }
        (0..a.line_count())
            .map(|i| {
                let l = a.lines[i];
                let Some((cb, idx, _)) = a.code_line(i) else {
                    return Vec::new();
                };
                a.syntax_spans(i, &per_block[&cb.key][idx])
                    .iter()
                    .map(|s| {
                        assert!(s.end as usize <= l.end - l.start);
                        let Style::Syn(t) = s.style else {
                            unreachable!()
                        };
                        let line = &text[l.start..l.end];
                        assert!(line.is_char_boundary(s.start as usize));
                        assert!(line.is_char_boundary(s.end as usize));
                        (line[s.start as usize..s.end as usize].to_string(), t)
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn code_highlight_fence_lang() {
        let t = "앞 `fn`\n```rust\nfn main() { let s = \"한글\"; } // 주석\n```\n뒤 fn";
        let v = syn(t, None);
        assert!(
            v[0].is_empty() && v[1].is_empty(),
            "펜스 줄·바깥은 칠하지 않음"
        );
        assert!(v[2].contains(&("fn".into(), Tok::Keyword)));
        assert!(v[2].contains(&("main".into(), Tok::Func)));
        assert!(v[2].contains(&("\"한글\"".into(), Tok::Str)));
        assert!(v[2].contains(&("// 주석".into(), Tok::Comment)));
        assert!(v[3].is_empty() && v[4].is_empty());
        // 모르는 언어·언어 없음·들여쓴 코드는 강조하지 않는다 (SYN-1).
        for t in [
            "```\nfn x\n```",
            "```mermaid\nfn x\n```",
            "    fn x\n",
            "~~~\nfn x\n~~~",
        ] {
            assert!(syn(t, None).iter().all(|l| l.is_empty()), "{t:?}");
            assert!(analyze(t, FileMode::Markdown).code.is_empty());
        }
        // 물결 펜스·별칭.
        let v = syn("~~~py\ndef f(): pass\n~~~", None);
        assert!(v[1].contains(&("def".into(), Tok::Keyword)));
        // 닫히지 않은 펜스는 문서 끝까지.
        let v = syn("```sh\necho $HOME\nif x", None);
        assert!(v[1].contains(&("$HOME".into(), Tok::Type)));
        assert!(v[2].contains(&("if".into(), Tok::Keyword)));
    }

    #[test]
    fn code_highlight_in_quote_and_list() {
        // 인용·목록 안 코드 블록: 토큰은 `> `·들여쓰기 뒤 내용 기준.
        let t = "> ```js\n> const a = 1; // 주석\n>\n> let b\n> ```\n\n- 항목\n  ```go\n  func F() {}\n  ```";
        let v = syn(t, None);
        assert!(v[1].contains(&("const".into(), Tok::Keyword)), "{:?}", v[1]);
        assert!(v[1].contains(&("1".into(), Tok::Num)));
        assert!(v[1].contains(&("// 주석".into(), Tok::Comment)));
        assert!(v[1].iter().all(|(s, _)| !s.contains('>')));
        assert!(v[2].is_empty());
        assert!(v[3].contains(&("let".into(), Tok::Keyword)));
        assert!(v[8].contains(&("func".into(), Tok::Keyword)), "{:?}", v[8]);
        assert!(v[8].contains(&("F".into(), Tok::Func)));
    }

    #[test]
    fn code_highlight_multiline_and_key() {
        let t = "```python\nx = \"\"\"첫\n둘 def\n\"\"\" + 1\n```";
        let v = syn(t, None);
        assert_eq!(v[2], vec![("둘 def".into(), Tok::Str)]);
        assert!(v[3].contains(&("1".into(), Tok::Num)));
        // 열쇠: 언어나 내용이 바뀌면 바뀌고, 위쪽 줄이 늘어도(줄 번호) 그대로다.
        let k = |t: &str| analyze(t, FileMode::Markdown).code[0].key;
        assert_eq!(k("```rust\nfn a\n```"), k("위\n\n```rust\nfn a\n```"));
        assert_ne!(k("```rust\nfn a\n```"), k("```go\nfn a\n```"));
        assert_ne!(k("```rust\nfn a\n```"), k("```rust\nfn b\n```"));
    }

    #[test]
    fn code_highlight_crlf_and_lone_cr() {
        // CRLF: 토큰이 `\r`을 덮지 않는다.
        let t = "```rust\r\nlet s = \"가\"; // 끝\r\n```\r\n";
        let v = syn(t, None);
        assert!(v[1].contains(&("// 끝".into(), Tok::Comment)), "{:?}", v[1]);
        assert!(v[1].contains(&("\"가\"".into(), Tok::Str)));
        // 단독 `\r` 줄 끝 (GTK가 끊은 줄 경계를 받는다).
        // (pulldown-cmark는 단독 `\r`을 줄 끝으로 보지 않아 펜스 줄은 `\n`으로 끝나야 블록이 된다.)
        let t = "```c\nint x; /* 블록\r끝 */ int y;\n```";
        let v = syn(t, None);
        assert!(v[1].contains(&("int".into(), Tok::Type)), "{v:?}");
        assert!(v[1].contains(&("/* 블록".into(), Tok::Comment)));
        assert!(v[2].contains(&("끝 */".into(), Tok::Comment)));
        assert!(v[2].contains(&("int".into(), Tok::Type)));
        // GTK에서 `\r` 뒤에 나중에 `\n`이 들어와 문자열은 `\r\n`이지만 두 줄인 경우.
        let t = "```sh\necho 가\r\nfi\n```";
        let lens = [6, 9, 1, 3, 3];
        let lines = lines_from_lengths(t, &lens).unwrap();
        let v = syn(t, Some(lines));
        assert!(v[3].contains(&("fi".into(), Tok::Keyword)), "{v:?}");
    }

    #[test]
    fn lists_and_tasks() {
        let t = "- 하나\n  * 둘\n1. 번호\n- [x] 재현 절차 정리\n- [ ] `a`의 검사\n";
        let a = analyze(t, FileMode::Markdown);
        let r0 = a.resolve(0, false);
        assert!(r0.decos.contains(&Deco::Bullet { at: 0 }));
        assert!(r0.spans.contains(&Span {
            start: 0,
            end: 1,
            style: Style::Conceal
        }));
        assert!(a.resolve(1, false).decos.contains(&Deco::Bullet { at: 2 }));
        // 번호는 렌더링 상태에서 그대로 보인다.
        assert!(a.resolve(2, false).spans.is_empty());
        let p = pieces(t, false);
        assert!(has(&p[3], Style::Hidden, "- "));
        assert!(has(&p[3], Style::Conceal, "[x]"));
        assert!(has(&p[3], Style::Muted, " 재현 절차 정리"));
        assert!(a.resolve(3, false).decos.contains(&Deco::Checkbox {
            start: 2,
            end: 5,
            checked: true
        }));
        assert!(a.resolve(4, false).decos.contains(&Deco::Checkbox {
            start: 2,
            end: 5,
            checked: false
        }));
        assert!(p[4].iter().all(|(s, _)| *s != Style::Muted));
        let raw = pieces(t, true);
        assert!(has(&raw[3], Style::Syntax, "- "));
        assert!(has(&raw[3], Style::Syntax, "[x]"));
        assert!(has(&raw[0], Style::Syntax, "-"));
        assert!(has(&raw[2], Style::Syntax, "1."));
        assert!(a.resolve(3, true).decos.is_empty());
    }

    #[test]
    fn quote() {
        let t = "> 인용\n> > 안쪽\n바깥";
        let p = pieces(t, false);
        assert!(has(&p[0], Style::Quote(1), "> 인용\n"));
        assert!(has(&p[0], Style::Hidden, "> "));
        assert!(has(&p[1], Style::Quote(2), "> > 안쪽\n"));
        let hidden: Vec<_> = p[1].iter().filter(|(s, _)| *s == Style::Hidden).collect();
        assert_eq!(hidden.len(), 2);
        // `바깥`은 게으른 이어짐이라 인용 안이지만 기호가 없다.
        assert!(p[2].iter().all(|(s, _)| *s != Style::Hidden));
    }

    #[test]
    fn rule_and_setext() {
        let a = analyze("앞\n\n---\n제목\n===\n뒤", FileMode::Markdown);
        assert!(a.resolve(2, false).decos.contains(&Deco::Rule));
        assert!(
            a.resolve(2, false)
                .spans
                .iter()
                .any(|s| s.style == Style::Conceal)
        );
        assert!(a.resolve(2, true).decos.is_empty());
        assert!(
            a.resolve(3, false)
                .spans
                .iter()
                .any(|s| s.style == Style::Heading(1))
        );
        // 밑줄 줄은 줄 끝까지 숨겨 화면에서 빠진다.
        assert_eq!(
            a.resolve(4, false).spans,
            vec![Span {
                start: 0,
                end: 4,
                style: Style::Hidden
            }]
        );
        assert_eq!(a.raw_lines(4, 4), 3..5);
        // 원문 상태에서는 제목 크기를 쓰지 않는다 (문단 아래 `-`를 칠 때 흔들림 방지).
        assert!(a.resolve(3, true).spans.is_empty());
    }

    #[test]
    fn links() {
        let p = pieces("[링크](http://x) 와 <http://y>", false);
        assert!(has(&p[0], Style::Link, "링크"));
        assert!(has(&p[0], Style::Hidden, "["));
        assert!(has(&p[0], Style::Hidden, "](http://x)"));
        assert!(has(&p[0], Style::Link, "http://y"));
        assert!(has(&p[0], Style::Hidden, "<"));
        let p = pieces("[**굵은 링크**](u)", false);
        assert!(has(&p[0], Style::Link, "**굵은 링크**"));
        assert!(has(&p[0], Style::Strong, "굵은 링크"));
    }

    #[test]
    fn images_untouched() {
        // 글 가운데 이미지는 원문 그대로 (썸네일은 이미지만 있는 줄만, MD-12).
        let p = pieces("글 ![**설명**](a.png) 뒤", false);
        assert!(p[0].iter().all(|(s, _)| *s != Style::Hidden));
    }

    #[test]
    fn image_line_block() {
        // MD-12/IMG-5: 이미지만 있는 줄은 커서 밖에서 블록(썸네일), 커서 줄이면 원문 + 기호 색.
        let t = "앞\n![이미지 1](/c/a.png)\n  ![**굵은** 설명](</c/b c.png>)  \n글 ![x](/c/x.png)\n- ![y](/y.png)\n> ![z](/z.png)\n![a](/a.png) ![b](/b.png)\n```\n![k](/k.png)\n```";
        let a = analyze(t, FileMode::Markdown);
        let kinds: Vec<Option<UnitKind>> = (0..a.line_count())
            .map(|l| a.unit_of(l).map(|u| u.kind))
            .collect();
        assert_eq!(kinds[1], Some(UnitKind::Image));
        assert_eq!(kinds[2], Some(UnitKind::Image));
        for (l, k) in kinds.iter().enumerate().take(8).skip(3) {
            assert_ne!(*k, Some(UnitKind::Image), "줄 {l}");
        }
        let u1 = a.unit_of(1).unwrap();
        let img = a.image(u1).unwrap();
        assert_eq!(
            (img.url.as_str(), img.alt.as_str()),
            ("/c/a.png", "이미지 1")
        );
        let img2 = a.image(a.unit_of(2).unwrap()).unwrap();
        assert_eq!(
            (img2.url.as_str(), img2.alt.as_str()),
            ("/c/b c.png", "굵은 설명")
        );
        assert!(a.table(u1).is_none());
        assert!(a.block_unit_of(1).is_some());
        assert_eq!(a.block_unit_of(0), None);
        let r = a.resolve(1, false);
        assert!(r.spans.iter().any(|s| s.style == Style::Collapse));
        assert!(matches!(r.decos[..], [Deco::Block { key, .. }] if key == img.key));
        // 원문: `![`·`](`·`)`는 기호 색, 경로는 경로 색, 설명은 그대로, 숨김 없음 (시안 ImagePaste).
        let p = pieces(t, true);
        assert!(has(&p[1], Style::Syntax, "!["));
        assert!(has(&p[1], Style::Syntax, "]("));
        assert!(has(&p[1], Style::LinkPath, "/c/a.png"));
        assert!(has(&p[1], Style::Syntax, ")"));
        assert!(has(&p[2], Style::LinkPath, "</c/b c.png>"));
        assert!(
            p[1].iter()
                .chain(&p[2])
                .all(|(s, x)| *s != Style::Syntax || !x.contains(".png"))
        );
        let e = pieces("![](/e.png)", true);
        assert_eq!(
            e[0],
            vec![
                (Style::Syntax, "![](".to_string()),
                (Style::LinkPath, "/e.png".to_string()),
                (Style::Syntax, ")".to_string())
            ]
        );
        assert!(p[1].iter().all(|(s, _)| *s != Style::Hidden));
        assert!(a.resolve(1, true).decos.is_empty());
        assert_eq!(a.raw_lines(1, 1), 1..2);
        // 내용이 바뀌면 열쇠가 바뀐다.
        let k = |t: &str| match analyze(t, FileMode::Markdown).resolve(0, false).decos[0] {
            Deco::Block { key, .. } => key,
            _ => unreachable!(),
        };
        assert_ne!(k("![a](/x.png)"), k("![b](/x.png)"));
        assert_ne!(k("![a](/x.png)"), k("![a](/y.png)"));
        assert_eq!(k("![a](/x.png)"), k("![a](/x.png)\n"));
    }

    #[test]
    fn table_block_replacement() {
        // TBL-1: 커서 밖 표는 줄을 숨기고 접은 뒤 첫 줄에 격자(Deco::Block)를 그린다.
        let t = "앞\n| a | **b** |\n|---|:-:|\n| 1 | 2 |\n\n뒤";
        let a = analyze(t, FileMode::Markdown);
        assert_eq!(a.unit_of(1).map(|u| u.kind), Some(UnitKind::Table));
        assert_eq!(a.block_unit_of(2), a.block_unit_of(1));
        assert_eq!(a.block_unit_of(0), None);
        let u = a.unit_of(1).unwrap();
        assert_eq!(u.lines, 1..4);
        let tb = a.table(u).unwrap();
        assert_eq!(tb.rows.len(), 2);
        for line in 1..4 {
            let r = a.resolve(line, false);
            let l = a.lines[line];
            assert!(r.spans.contains(&Span {
                start: 0,
                end: (l.next - l.start) as u32,
                style: Style::Hidden
            }));
            assert!(r.spans.iter().any(|s| s.style == Style::Collapse));
            assert_eq!(
                r.decos.iter().any(|d| matches!(d, Deco::Block { .. })),
                line == 1,
                "줄 {line}"
            );
        }
        // TBL-2: 커서가 표 안이면 표 전체가 원문 (고정폭, 파이프·구분 줄은 기호 색).
        assert_eq!(a.raw_lines(3, 3), 1..4);
        let p = pieces(t, true);
        assert!(has(&p[1], Style::Table, "| a | **b** |\n"));
        assert!(has(&p[1], Style::Syntax, "|"));
        assert!(has(&p[2], Style::Syntax, "|---|:-:|"));
        assert!(
            p[1].iter()
                .all(|(s, _)| *s != Style::Hidden && *s != Style::Strong)
        );
        assert!(a.resolve(1, true).decos.is_empty());
        // 내용이 바뀌면 열쇠가 바뀐다 (다시 잰다).
        let k = |t: &str| {
            let a = analyze(t, FileMode::Markdown);
            match a.resolve(0, false).decos[0] {
                Deco::Block { key, .. } => key,
                _ => unreachable!(),
            }
        };
        assert_ne!(k("| a |\n|---|\n"), k("| b |\n|---|\n"));
        assert_eq!(k("| a |\n|---|\n"), k("| a |\n|---|\n"));
    }

    #[test]
    fn huge_table_stays_raw() {
        // D32: 200행 또는 셀 4,000개를 넘는 표는 격자 없이 원문 (커서 밖에서도), 칸 맞춤 대상(표 모델)도 없음.
        let table = |rows: usize, cols: usize| {
            let row = |i: usize| {
                format!(
                    "|{}\n",
                    (0..cols).map(|c| format!(" {i}-{c} |")).collect::<String>()
                )
            };
            let mut t = row(0);
            t.push_str(&format!("|{}\n", "---|".repeat(cols)));
            for i in 1..rows {
                t.push_str(&row(i));
            }
            t.push_str("\n끝");
            t
        };
        let grid = |t: &str| {
            let a = analyze(t, FileMode::Markdown);
            assert_eq!(a.unit_of(0).map(|u| u.kind), Some(UnitKind::Table));
            (a.block_unit_of(0).is_some(), a)
        };
        assert!(grid(&table(200, 2)).0, "200행은 격자");
        assert!(grid(&table(200, 20)).0, "셀 4,000개는 격자");
        for (rows, cols) in [(201, 2), (191, 21)] {
            let (g, a) = grid(&table(rows, cols));
            assert!(!g, "{rows}×{cols}");
            assert!(a.tables.is_empty());
            for line in [0, 1, 5] {
                let r = a.resolve(line, false);
                assert!(r.decos.is_empty(), "줄 {line}");
                assert!(
                    r.spans
                        .iter()
                        .all(|s| s.style != Style::Hidden && s.style != Style::Collapse)
                );
                assert!(r.spans.iter().any(|s| s.style == Style::Table));
                assert!(r.spans.iter().any(|s| s.style == Style::Syntax));
            }
        }
    }

    #[test]
    fn table_key_includes_line_prefix() {
        // 치명 결함: 열쇠가 줄 앞 접두(첫 줄 들여쓰기·`> `)를 가리지 못하면 GTK 계층 캐시가
        // 다른 표의 줄 기준 바이트 위치를 쓴다. 열쇠가 같으면 줄 기준 위치도 모두 같아야 한다.
        let tables = |t: &str| analyze(t, FileMode::Markdown).tables.clone();
        let plain = "| 가 | b |\n|---|---|\n| 가나다라 | c |\n";
        let indented = "  | 가 | b |\n|---|---|\n| 가나다라 | c |\n";
        let quoted = "> | 가 | b |\n> |---|---|\n> | 가나다라 | c |\n";
        let a = &tables(plain)[0];
        let b = &tables(indented)[0];
        let q = &tables(quoted)[0];
        assert_ne!(a.rows[0].cells[0].src, b.rows[0].cells[0].src);
        assert_ne!(a.key, b.key);
        assert_ne!(a.key, q.key);
        // 한 문서 안 접두만 다른 같은 표 두 개.
        let two = tables(&format!("{indented}\n{plain}"));
        assert_eq!(two.len(), 2);
        assert_ne!(two[0].key, two[1].key);
        // 위치(줄 번호)만 다르면 열쇠는 같다 (위쪽 줄이 늘어도 다시 재지 않음).
        let moved = &tables(&format!("앞 문단\n\n{plain}"))[0];
        assert_eq!(moved.key, a.key);
        assert_ne!(moved.rows[0].line, a.rows[0].line);
        // 열쇠가 같은 두 표는 줄 기준 위치가 같다.
        let rel = |t: &Table| {
            t.rows
                .iter()
                .map(|r| (r.len, r.cells.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(rel(a), rel(moved));
    }

    #[test]
    fn raw_task_marker_monospace() {
        // 결함 B4: 원문 줄의 `- [ ]`는 고정폭으로 (바이트는 그대로).
        let p = pieces("- [ ] 할 일", true);
        assert!(has(&p[0], Style::RawMarker, "- "));
        assert!(has(&p[0], Style::RawMarker, "[ ]"));
        let p = pieces("- [ ] 할 일", false);
        assert!(p[0].iter().all(|(s, _)| *s != Style::RawMarker));
    }

    #[test]
    fn crlf_offsets() {
        let t = "# 제목\r\n**굵게**\r\n";
        let p = pieces(t, false);
        assert!(has(&p[0], Style::Heading(1), "# 제목\r\n"));
        assert!(has(&p[1], Style::Strong, "굵게"));
        assert!(has(&p[1], Style::Hidden, "**"));
    }

    #[test]
    fn multiline_strong_per_line() {
        // 여러 줄에 걸친 강조: 줄마다 따로 원문/렌더링이 정해진다.
        let t = "**첫 줄\n둘째 줄**";
        let a = analyze(t, FileMode::Markdown);
        let l0 = a.resolve(0, true);
        let l1 = a.resolve(1, false);
        assert!(l0.spans.iter().any(|s| s.style == Style::Syntax));
        assert!(l1.spans.iter().any(|s| s.style == Style::Hidden));
        assert_eq!(a.raw_lines(0, 0), 0..1);
    }

    #[test]
    fn git_comments() {
        let t = "제목\n# 주석 **아님**\n";
        let a = analyze(t, FileMode::GitMessage);
        let r = a.resolve(1, false);
        assert_eq!(
            r.spans,
            vec![Span {
                start: 0,
                end: r.spans[0].end,
                style: Style::Comment
            }]
        );
        let a = analyze(t, FileMode::Markdown);
        assert!(
            a.resolve(1, false)
                .spans
                .iter()
                .any(|s| s.style == Style::Heading(1))
        );
    }

    /// 커밋 메시지 모드(INT-11)의 `#` 주석 줄이 코드 블록 안에 있을 때 (D43 ①): 패닉 없음, 강조 없음, 주석 모양.
    /// 파서는 주석 줄을 공백으로 바꾼 사본의 오프셋을 주므로, 원문을 그 오프셋으로 자르면 글자 가운데였다.
    #[test]
    fn git_comment_in_code_block() {
        // 최소 입력: 들여쓴 펜스(2칸) → 내용 줄의 2칸을 떼어 낸 자리 = 원문 `#글`의 `글` 가운데.
        let t = "  ```rust\n#글";
        let a = analyze(t, FileMode::GitMessage);
        let (_, _, st) = a.code_line(1).expect("내용 줄");
        assert_eq!(st as usize, "#글".len(), "주석 줄은 내용 없음");
        assert!(syn_mode(t, None, FileMode::GitMessage)[1].is_empty());
        assert!(
            a.resolve(1, false)
                .spans
                .iter()
                .any(|s| s.style == Style::Comment)
        );

        // 주석 줄은 토크나이저에 빈 줄로: 앞뒤 줄 상태(블록 주석)는 이어지고, 주석 줄 자체는 칠하지 않는다.
        let t = "```rust\n/* 열림\n# 주석 */ fn 가\n닫힘 */ fn x\n```\n";
        let v = syn_mode(t, None, FileMode::GitMessage);
        assert!(v[2].is_empty(), "주석 줄에 강조 없음: {:?}", v[2]);
        assert!(
            v[3].contains(&("닫힘 */".into(), Tok::Comment)),
            "{:?}",
            v[3]
        );
        assert!(v[3].contains(&("fn".into(), Tok::Keyword)));
        let r = analyze(t, FileMode::GitMessage).resolve(2, false);
        assert!(r.spans.iter().any(|s| s.style == Style::Comment));
        assert!(!r.spans.iter().any(|s| matches!(s.style, Style::Syn(_))));
        // 마크다운 모드에서는 `#` 줄도 코드다.
        assert!(!syn_mode(t, None, FileMode::Markdown)[2].is_empty());
    }

    /// 리뷰 재현: 한국어 git 템플릿에서 빈 줄에 들여쓴 펜스를 치면 아래 주석 줄 전체가 열린 코드 블록 안.
    #[test]
    fn git_korean_template_fence() {
        let tmpl = "설치 방법 정리\n\n1. 설치\n\n\
                    # 변경 사항에 대한 커밋 메시지를 입력하십시오. '#' 문자로 시작하는\n\
                    # 줄은 무시되고, 메시지를 입력하지 않으면 커밋이 중지됩니다.\n\
                    #\n# 현재 브랜치 main\n# 커밋할 변경 사항:\n#\t수정함:        README.md\n#\n";
        let typed = [
            "   ```sh", "   ```", "   ```s", "  ```sh", " ```sh", "```sh", "   ~~~sh", "1. ```sh",
        ];
        for typed in typed {
            let t = tmpl.replacen("1. 설치\n\n", &format!("1. 설치\n{typed}\n"), 1);
            let a = analyze(&t, FileMode::GitMessage);
            let v = syn_mode(&t, None, FileMode::GitMessage);
            for (i, l) in a.lines.iter().enumerate() {
                let _ = a.resolve(i, true);
                if t[l.start..l.end].starts_with('#') {
                    assert!(v[i].is_empty(), "{typed:?}: 주석 줄 {i} 강조 {:?}", v[i]);
                    assert!(
                        a.resolve(i, false)
                            .spans
                            .iter()
                            .any(|s| s.style == Style::Comment),
                        "{typed:?}: 주석 줄 {i}"
                    );
                }
            }
        }
        // 주석 아래에 코드가 이어지면 그 줄은 칠한다.
        let t = "```sh\n# 주석 한글\necho \"가\"\n```\n";
        let v = syn_mode(t, None, FileMode::GitMessage);
        assert!(v[1].is_empty());
        assert!(v[2].contains(&("\"가\"".into(), Tok::Str)), "{:?}", v[2]);
    }

    /// 무작위 문서 (고정 시드): 분석 + resolve + 강조 경로(code_texts → highlight → syntax_spans)가 두 모드에서
    /// 패닉 없이 글자 경계·줄 범위 안. 퍼저(오케스트레이터·리뷰어)의 조각을 합쳤다. 고치기 전 커밋 메시지 모드에서 실패.
    #[test]
    fn random_docs_both_modes() {
        struct Rng(u64);
        impl Rng {
            fn next(&mut self) -> u64 {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 7;
                self.0 ^= self.0 << 17;
                self.0
            }
            fn n(&mut self, m: u64) -> u64 {
                self.next() % m
            }
            fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
                &v[self.n(v.len() as u64) as usize]
            }
        }
        const FR: &[&str] = &[
            "#",
            "# ",
            "#한",
            "## ",
            "가",
            "한글",
            "😀",
            "e\u{301}",
            "👩\u{200D}💻",
            " ",
            "  ",
            "   ",
            "    ",
            "\t",
            "|",
            "| a |",
            "| 가 | 나 |",
            "|---|",
            "|:-:|",
            "-",
            "- ",
            "* ",
            "1. ",
            "2) ",
            "- [ ] ",
            "- [x] ",
            "> ",
            ">",
            "**",
            "*",
            "_",
            "~~",
            "`",
            "``",
            "```",
            "~~~",
            "````",
            "![",
            "](",
            ")",
            "[",
            "]",
            "![그림](/tmp/a.png)",
            "[링크](https://x)",
            "<https://x>",
            "<b>",
            "<!--",
            "-->",
            "\\",
            "---",
            "===",
            "&amp;",
            "&#44032;",
            "[^1]: ",
            "```rust",
            "```sh",
            "```py",
            "~~~js",
            "  ```rust",
            "   ```sh",
            "1. ```rust",
            "> ```py",
            "- ```sh",
            "\u{2029}",
            "\u{0}",
            "\r",
            "x",
            "fn",
            "{",
            "}",
            "\"",
            "'",
            "/*",
            "*/",
            "//",
            "<<EOF",
            "EOF",
            "$",
            "${",
            "r#\"",
            "'''",
            "\"\"\"",
            "0x",
            "1.5",
            "SELECT",
            "Foo",
            "@@",
            "+++",
            "ㄱ",
            "𝔸",
            "```diff",
            "```yaml",
            "```html",
            "```css",
            "```toml",
            "```c++",
        ];
        const EOL: &[&str] = &["\n", "\n", "\n", "\r\n", "\r"];
        let mut r = Rng(0x5151_aaaa_1234_9876);
        let mut code_lines = [0usize; 2];
        let mut folds = 0usize;
        for it in 0..20_000 {
            let mut d = String::new();
            for _ in 0..1 + r.n(14) {
                if r.n(3) == 0 {
                    d.push('#');
                    if r.n(2) == 0 {
                        d.push_str(r.pick(&["한글 주석", "변경 사항", " 브랜치", "가"]));
                    }
                }
                for _ in 0..r.n(10) {
                    d.push_str(r.pick(FR));
                }
                d.push_str(r.pick(EOL));
            }
            if r.n(4) == 0 {
                d.pop();
            }
            for (mi, mode) in [FileMode::GitMessage, FileMode::Markdown]
                .into_iter()
                .enumerate()
            {
                let ctx = format!("문서 {it} {mode:?} {d:?}");
                let mut a = analyze(&d, mode);
                // 긴 코드 블록 접기 (MD-14): 짧은 문서라 기준을 가장 낮게 (내용 5줄 넘음).
                a.fold_code(&d, 5);
                for u in &a.units {
                    if let Some(f) = a.fold(u) {
                        folds += 1;
                        assert!(f.hidden >= 1 && !f.lines.is_empty(), "{ctx}");
                        assert!(
                            u.lines.start < f.lines.start && f.lines.end == u.lines.end,
                            "{ctx}"
                        );
                        assert!(f.hidden <= f.lines.len(), "{ctx}");
                    }
                }
                let mut per = std::collections::HashMap::new();
                for cb in &a.code {
                    let v: Vec<&str> = a.code_texts(cb, &d).collect();
                    assert_eq!(v.len(), cb.lines.len(), "{ctx}");
                    per.insert(cb.key, crate::syntax::highlight_lines(cb.lang, v));
                }
                for i in 0..a.line_count() {
                    let l = a.lines[i];
                    let line = &d[l.start..l.end];
                    for raw in [false, true] {
                        for s in a.resolve(i, raw).spans {
                            assert!(s.start <= s.end, "{ctx}");
                            assert!(s.end as usize <= l.next - l.start, "{ctx}");
                        }
                    }
                    let Some((cb, idx, st)) = a.code_line(i) else {
                        continue;
                    };
                    code_lines[mi] += 1;
                    assert!(line.is_char_boundary(st as usize), "{ctx}: 내용 시작 {st}");
                    let spans = a.syntax_spans(i, &per[&cb.key][idx]);
                    if mode == FileMode::GitMessage && line.starts_with('#') {
                        assert!(spans.is_empty(), "{ctx}: 주석 줄 {i} 강조");
                    }
                    for s in spans {
                        assert!(s.start < s.end && s.end as usize <= line.len(), "{ctx}");
                        assert!(line.is_char_boundary(s.start as usize), "{ctx}");
                        assert!(line.is_char_boundary(s.end as usize), "{ctx}");
                    }
                }
            }
        }
        // 생성기가 코드 블록을 충분히 만드는지 (속 빈 테스트가 되지 않게).
        assert!(
            code_lines.iter().all(|&c| c > 5000),
            "코드 줄 {code_lines:?}"
        );
        assert!(folds > 100, "접은 블록 {folds}");
    }

    #[test]
    fn selection_raw_lines() {
        let a = analyze("a\nb\nc\nd", FileMode::Markdown);
        assert_eq!(a.raw_lines(1, 2), 1..3);
        assert_eq!(a.raw_lines(9, 9), 3..4);
    }

    #[test]
    fn spans_stay_inside_lines() {
        // 어떤 입력에서도 구간이 줄 범위를 넘지 않고 글자 경계에 있다 (GTK iter 계산이 안전하게).
        let samples = [
            "# 로그인 버그 수정\n**세션 만료** 후 새로고침하면 무한 리다이렉트가 생겨.\n## 확인할 것\n- [x] 재현 절차 정리\n- [ ] `auth/middleware.ts`의 토큰 만료 검사\n",
            "> - [ ] 인용 안 할 일\n>   ```\n>   코드\n>   ```\n",
            "1) 하나\n   - 둘 **굵\n게**\n\n***\n___\n",
            "<div>\n**html**\n</div>\n`` ` ``\n[a][b]\n\n[b]: http://x\n",
            "제목\r\n---\r\n- \r\n#\r\n",
            "\u{2029}# 가\u{2029}**나**",
        ];
        for t in samples {
            let a = analyze(t, FileMode::Markdown);
            for i in 0..a.line_count() {
                let l = a.lines[i];
                for raw in [false, true] {
                    for s in a.resolve(i, raw).spans {
                        assert!(s.start < s.end, "{t:?} {i} {s:?}");
                        let (s0, s1) = (l.start + s.start as usize, l.start + s.end as usize);
                        assert!(s1 <= l.next, "{t:?} {i} {s:?}");
                        assert!(t.is_char_boundary(s0) && t.is_char_boundary(s1));
                    }
                }
            }
        }
    }

    #[test]
    fn bench_doc_with_tables() {
        let d = bench_doc_tables(2000, 50);
        let a = analyze(&d, FileMode::Markdown);
        assert_eq!(
            a.units.iter().filter(|u| u.kind == UnitKind::Table).count(),
            50
        );
    }

    /// 코드 블록 문서: 여는 펜스 + 내용 `n`줄 + (닫는 펜스) + 끝 줄.
    fn code_doc(fence: &str, n: usize, closed: bool) -> String {
        let mut s = format!("앞\n{fence}rust\n");
        for i in 0..n {
            s.push_str(&format!("let v{i} = {i}; // 줄 {i}\n"));
        }
        if closed {
            s.push_str(fence);
            s.push_str("\n끝");
        }
        s
    }

    fn folded(t: &str, min: usize) -> Analysis {
        let mut a = analyze(t, FileMode::Markdown);
        a.fold_code(t, min);
        a
    }

    #[test]
    fn code_fold_range() {
        // MD-14: 내용 31줄 > 30 → 여는 펜스(줄 1)와 내용 앞 5줄(2~6)은 그대로, 줄 7부터 닫는 펜스(줄 33)까지 접는다.
        let t = code_doc("```", 31, true);
        let a = folded(&t, 30);
        let u = a.unit_of(1).unwrap().clone();
        assert_eq!(u.lines, 1..34);
        let f = a.fold(&u).unwrap();
        assert_eq!((f.lines.clone(), f.hidden), (7..34, 26));
        assert_eq!(a.block_lines(&u), 7..34);
        assert_eq!(fold_label(f.hidden), "⋯ 26줄 더 보기");
        for l in 0..a.line_count() {
            let want = (7..34).contains(&l);
            assert_eq!(a.block_unit_of(l).is_some(), want, "줄 {l}");
        }
        // 30줄 이하는 접지 않는다. 0은 끔.
        assert!(
            folded(&code_doc("```", 30, true), 30).units[0]
                .block
                .is_none()
        );
        assert!(folded(&t, 0).units[0].block.is_none());
        // 기준을 바꾸면 그대로 따른다.
        assert!(
            folded(&code_doc("```", 11, true), 10).units[0]
                .block
                .is_some()
        );
        // `~~~` 펜스도.
        let f = folded(&code_doc("~~~", 40, true), 30);
        assert_eq!(f.fold(&f.units[0]).map(|f| f.hidden), Some(35));
    }

    #[test]
    fn code_fold_unclosed_and_indented() {
        // 닫는 펜스가 없는 블록(문서 끝까지)도 같다. 숨은 줄은 내용 줄만 센다.
        let t = code_doc("```", 40, false);
        let a = folded(&t, 30);
        let f = a.fold(&a.units[0]).unwrap();
        assert_eq!((f.lines.clone(), f.hidden), (7..42, 35));
        assert_eq!(a.line_count(), 43); // 마지막 빈 줄은 블록 밖
        // 들여쓴 코드 블록은 접지 않는다.
        let mut t = String::from("앞\n\n");
        for i in 0..40 {
            t.push_str(&format!("    code {i}\n"));
        }
        t.push_str("\n끝");
        let a = folded(&t, 30);
        assert_eq!(a.units[0].kind, UnitKind::CodeBlock);
        assert!(a.units[0].block.is_none());
        // 인용 안 블록도 접는다 (내용 줄만 센다).
        let mut t = String::from("> ```\n");
        for i in 0..40 {
            t.push_str(&format!("> x{i}\n"));
        }
        t.push_str("> ```\n\n끝");
        let a = folded(&t, 30);
        assert_eq!(a.fold(&a.units[0]).map(|f| f.hidden), Some(35));
        // 인용 안 블록의 가운데 줄도 `[Invisible]` 하나 (인용 구간·세로줄 없이): GTK 계층의 "이미 칠함" 판정 (리뷰 1-1).
        for l in [8, 20, 40] {
            let r = a.resolve(l, false);
            let got: Vec<Style> = r.spans.iter().map(|s| s.style).collect();
            assert_eq!(got, vec![Style::Invisible], "줄 {l}");
            assert_eq!(r.decos, vec![Deco::CodeBg], "줄 {l}");
        }
        assert!(
            a.resolve(6, false)
                .spans
                .iter()
                .any(|s| matches!(s.style, Style::Quote(_)))
        );
        // 닫는 펜스 없는 블록의 마지막 내용 줄이 펜스 모양이어도 여는 펜스와 글자·길이가 맞지 않으면 내용이다.
        for (open, last) in [("````", "```"), ("```", "~~~"), ("~~~~", "~~~")] {
            let mut t = format!("> {open}\n");
            for i in 0..40 {
                t.push_str(&format!("> x{i}\n"));
            }
            t.push_str(&format!("> {last}\n"));
            let a = folded(&t, 30);
            assert_eq!(
                a.fold(&a.units[0]).map(|f| f.hidden),
                Some(36),
                "{open} … {last}"
            );
        }
        // 맞으면 닫는 펜스 (분석이 펜스 줄로 보지 않는 인용 안 블록에서도).
        let mut t = String::from("> ````\n");
        for i in 0..40 {
            t.push_str(&format!("> x{i}\n"));
        }
        t.push_str("> `````\n\n끝");
        let a = folded(&t, 30);
        assert_eq!(a.fold(&a.units[0]).map(|f| f.hidden), Some(35));
        // 인용 + 목록, 목록 + 인용 안의 블록: 여는 줄의 목록 표지도 떼고 펜스를 본다 (리뷰 2-2).
        for (open, body, close) in [
            ("> - ```rust", ">   ", ">   ```"),
            ("> 1. ````", ">    ", ">    ````"),
            ("- > ```", "  > ", "  > ```"),
        ] {
            for (n, want) in [(40, Some(35)), (30, None)] {
                let mut t = format!("{open}\n");
                for i in 0..n {
                    t.push_str(&format!("{body}let v{i} = {i};\n"));
                }
                t.push_str(&format!("{close}\n\n끝"));
                let a = folded(&t, 30);
                let u = a
                    .units
                    .iter()
                    .find(|u| u.kind == UnitKind::CodeBlock)
                    .unwrap();
                assert_eq!(a.fold(u).map(|f| f.hidden), want, "{open} {n}줄");
            }
        }
        // 인용 밖 닫지 않은 ```` 블록의 마지막 ``` 줄도 내용 (분석도 펜스 줄로 보지 않음, 리뷰 2-5).
        let mut t = String::from("````\n");
        for i in 0..40 {
            t.push_str(&format!("x{i}\n"));
        }
        t.push_str("```");
        let a = folded(&t, 30);
        assert_eq!(a.fold(&a.units[0]).map(|f| f.hidden), Some(36));
        assert_ne!(a.info[41].block, Some(LineBlock::CodeFence));
    }

    #[test]
    fn code_fold_resolve() {
        let t = code_doc("```", 40, true);
        let a = folded(&t, 30);
        // 커서 밖: 보이는 줄은 지금처럼, 접는 줄은 숨김 + 접기 + 배경, 받침 줄(7)에만 막대.
        for l in 1..7 {
            let r = a.resolve(l, false);
            assert!(r.spans.iter().all(|s| s.style != Style::Hidden), "줄 {l}");
            assert!(r.decos.contains(&Deco::CodeBg));
        }
        let key = a.fold(&a.units[0]).unwrap().key;
        for l in 7..43 {
            let r = a.resolve(l, false);
            let all = (a.lines[l].next - a.lines[l].start) as u32;
            // 받침 줄(7)과 마지막 줄(닫는 펜스 42)만 숨긴 글자로 높이가 남고, 가운데 줄은 `invisible`(높이 0).
            let edge = l == 7 || l == 42;
            let want = if edge {
                vec![Style::Hidden, Style::Collapse]
            } else {
                vec![Style::Invisible]
            };
            let got: Vec<Style> = r.spans.iter().map(|s| s.style).collect();
            assert_eq!(got, want, "줄 {l}");
            assert!(r.spans.iter().all(|s| (s.start, s.end) == (0, all)));
            assert_eq!(r.decos[0], Deco::CodeBg);
            let block = r
                .decos
                .iter()
                .any(|d| matches!(d, Deco::Block { key: k, .. } if *k == key));
            assert_eq!(block, l == 7, "줄 {l}");
            assert_eq!(a.fold_middle(l), (!edge).then_some(8..42), "줄 {l}");
        }
        assert_eq!(a.fold_middle(3), None);
        // 커서·선택이 블록 어느 줄에 있든 블록 전체가 원문(펼침): 표와 같은 규칙 (MD-R2).
        for l in [1, 3, 7, 30, 42] {
            assert_eq!(a.raw_lines(l, l), 1..43, "줄 {l}");
            let r = a.resolve(l, true);
            assert!(
                r.spans.iter().all(|s| !matches!(
                    s.style,
                    Style::Hidden | Style::Collapse | Style::Invisible
                ))
            );
            assert!(r.decos.iter().all(|d| !matches!(d, Deco::Block { .. })));
        }
        assert_eq!(a.raw_lines(0, 0), 0..1);
        assert_eq!(a.raw_lines(43, 43), 43..44);
    }

    #[test]
    fn code_fold_key() {
        // 열쇠는 접는 줄 글자로 정한다: 앞쪽(보이는 줄·블록 위)을 고쳐도 같고, 숨은 줄을 고치면 바뀐다.
        let k = |t: &str| {
            let a = folded(t, 30);
            a.fold(&a.units[0]).unwrap().key
        };
        let t = code_doc("```", 40, true);
        let k0 = k(&t);
        assert_eq!(k(&format!("위\n\n{t}")), k0);
        assert_eq!(k(&t.replacen("let v1 ", "let w1 ", 1)), k0);
        assert_ne!(k(&t.replacen("let v20 ", "let w20 ", 1)), k0);
        assert_ne!(k(&code_doc("```", 41, true)), k0);
    }

    #[test]
    fn code_fold_keeps_syntax_cache() {
        // 접기는 문법 강조 블록(열쇠·내용 줄·줄 안 내용 시작)을 바꾸지 않는다: 펼칠 때 토큰 캐시를 그대로 쓴다 (SYN-4).
        let t = code_doc("```", 40, true);
        let a = analyze(&t, FileMode::Markdown);
        let b = folded(&t, 30);
        assert_eq!(a.code, b.code);
        for l in 0..a.line_count() {
            assert_eq!(
                a.code_line(l).map(|(c, i, s)| (c.key, i, s)),
                b.code_line(l).map(|(c, i, s)| (c.key, i, s))
            );
        }
        let texts: Vec<&str> = b.code_texts(&b.code[0], &t).collect();
        assert_eq!(texts.len(), 40);
        let toks = crate::syntax::highlight_lines(b.code[0].lang, texts.iter().copied());
        assert_eq!(toks.len(), 40);
        // 원문 줄 결과는 접지 않은 분석과 같다.
        for l in 0..a.line_count() {
            assert_eq!(a.resolve(l, true), b.resolve(l, true), "줄 {l}");
        }
    }

    #[test]
    fn code_fold_two_blocks_and_table() {
        // 블록마다 따로 접고, 표·이미지 대체 단위는 그대로다.
        let mut t = code_doc("```", 35, true);
        t.push_str("\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n");
        t.push_str(&code_doc("~~~", 8, true));
        t.push_str("\n\n");
        t.push_str(&code_doc("```", 50, false));
        let a = folded(&t, 30);
        let codes: Vec<_> = a
            .units
            .iter()
            .filter(|u| u.kind == UnitKind::CodeBlock)
            .collect();
        assert_eq!(codes.len(), 3);
        assert_eq!(a.fold(codes[0]).map(|f| f.hidden), Some(30));
        assert!(a.fold(codes[1]).is_none());
        assert_eq!(a.fold(codes[2]).map(|f| f.hidden), Some(45));
        let tb = a.units.iter().find(|u| u.kind == UnitKind::Table).unwrap();
        assert!(a.table(tb).is_some());
        assert_eq!(a.block_lines(tb), tb.lines);
        assert!(a.fold(tb).is_none());
    }

    /// 성능 참고치: `cargo test --release -- --ignored --nocapture preview::tests::bench`
    #[test]
    #[ignore]
    fn bench_analyze_100kb() {
        let doc = crate::preview::bench_doc(2000);
        let t0 = std::time::Instant::now();
        let n = 50;
        let mut lines = 0;
        for _ in 0..n {
            let a = analyze(&doc, FileMode::Markdown);
            lines += (0..a.line_count())
                .map(|i| a.resolve(i, i == 7).spans.len())
                .sum::<usize>();
        }
        let per = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!(
            "analyze+resolve: {} bytes, {} lines, {per:.2}ms/회 ({lines})",
            doc.len(),
            split_lines(&doc).len()
        );
    }
}
