//! `@` 경로 자동 완성 순수 로직 (EDIT-10, D57). GTK 없음.
//!
//! - [`token_before`]: 커서 앞이 `@질의`인지, 그 `@`가 낱말 처음(줄 처음·공백·`(` 뒤)인지.
//! - [`in_code`]: 그 자리가 코드 블록(펜스)·인라인 코드 안인지.
//! - [`collect`]: 기준 폴더의 파일·폴더 목록 (`git ls-files`, 아니면 직접 훑기). 작업 스레드에서 부른다.
//! - [`filter`]: 질의로 맞추고 순위를 매긴다 (키 하나마다 부르므로 2만 개에서 몇 ms 안).
//! - [`Entry::insertion`]: `@` 뒤에 넣을 글.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// 모으는 항목(파일 + 폴더) 상한.
pub const MAX_ENTRIES: usize = 20_000;
/// 직접 훑을 때 들어가는 깊이 상한 (기준 폴더 바로 아래가 1).
pub const MAX_DEPTH: usize = 12;
/// 모으기 시간 상한 (git 실행과 직접 훑기 각각).
pub const TIME_LIMIT: Duration = Duration::from_secs(2);
/// 거른 결과 상한.
pub const MAX_RESULTS: usize = 50;
/// `git ls-files` 출력을 읽는 상한 (넘으면 거기서 끊고 앞부분만 쓴다).
const GIT_OUTPUT_LIMIT: u64 = 8 << 20;
/// 직접 훑을 때 들어가지 않는 폴더 (숨은 폴더 `.…`도 들어가지 않는다).
const SKIP_DIRS: [&str; 3] = [".git", "node_modules", "target"];

/// 커서 앞 `@` 낱말.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token<'a> {
    /// `before` 안에서 `@`의 바이트 자리.
    pub at: usize,
    /// `@` 뒤 글자 (공백 없음).
    pub query: &'a str,
}

/// `before`(줄 처음부터 커서까지)의 끝이 `@질의`이면 그 낱말. `@`는 줄 처음이거나 공백·`(` 바로 뒤여야 한다
/// (이메일 `a@b`는 아님). 질의에 `@`나 `` ` ``가 있으면 아니다 (`a@b@c`, 인라인 코드를 닫는 중).
pub fn token_before(before: &str) -> Option<Token<'_>> {
    let run_start = before
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    let run = &before[run_start..];
    let mut found = None;
    let mut prev: Option<char> = None;
    for (i, c) in run.char_indices() {
        if c == '@' && matches!(prev, None | Some('(')) {
            found = Some(i);
        }
        prev = Some(c);
    }
    let i = found?;
    let query = &run[i + 1..];
    if query.contains(['@', '`']) {
        return None;
    }
    Some(Token {
        at: run_start + i,
        query,
    })
}

/// 넣을 때 함께 바꿀 커서 뒤 글자 수: 커서 뒤(같은 줄, 공백 전까지) 앞부분 가운데 `path`의 끝과 같은 가장 긴 것 (대소문자 무시).
/// `@mai|n.rs을` + `src/main.rs` → `n.rs`(4)만, `@src|/main.rs` + `src/` → `/`(1)만. 맞는 앞부분이 없으면 0이라 커서 뒤의
/// 사용자 글(조사·문장 부호·다른 낱말)은 하나도 지우지 않는다 (리뷰 3: 데이터 손실).
pub fn rest_overlap(path: &str, after: &str) -> usize {
    let a: Vec<char> = after.chars().take_while(|c| !c.is_whitespace()).collect();
    let p: Vec<char> = path.chars().collect();
    let same = |x: char, y: char| x == y || x.to_lowercase().eq(y.to_lowercase());
    (1..=a.len().min(p.len()))
        .rev()
        .find(|&k| {
            a[..k]
                .iter()
                .zip(&p[p.len() - k..])
                .all(|(&x, &y)| same(x, y))
        })
        .unwrap_or(0)
}

/// `@` 뒤~커서는 모두, 커서 뒤는 `rest_overlap`만큼 지우고 넣을 것: (커서 뒤에서 지울 글자 수, 넣을 글, 넣은 글 처음부터 커서까지 글자 수).
/// 뒤 공백 규칙은 `Entry::insertion` (파일 뒤가 이미 공백이면 그 공백 뒤로 커서).
pub fn plan(e: &Entry, after: &str) -> (usize, String, usize) {
    let rest = rest_overlap(&e.path, after);
    let next = after.chars().nth(rest);
    let text = e.insertion(next);
    let mut cursor = text.chars().count();
    if !e.dir && next.is_some_and(char::is_whitespace) {
        cursor += 1;
    }
    (rest, text, cursor)
}

/// 줄 안 `before_at`(줄 처음부터 `@` 앞까지)의 끝이 인라인 코드 안인가: 닫히지 않은 백틱 묶음이 있다.
/// 같은 길이의 백틱 묶음이 닫는다 (CommonMark). 코드 밖의 `\``는 글자다.
pub fn in_inline_code(before_at: &str) -> bool {
    let b = before_at.as_bytes();
    let mut open: Option<usize> = None;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if open.is_none() => i += 2,
            b'`' => {
                let n = b[i..].iter().take_while(|&&c| c == b'`').count();
                open = match open {
                    None => Some(n),
                    Some(m) if m == n => None,
                    o => o,
                };
                i += n;
            }
            _ => i += 1,
        }
    }
    open.is_some()
}

/// `@` 자리가 코드 안인가. `doc_before_line`: 문서 처음부터 그 줄 처음까지, `line_before_at`: 줄 처음부터 `@` 앞까지.
pub fn in_code(doc_before_line: &str, line_before_at: &str) -> bool {
    crate::markdown::in_fenced_code(doc_before_line) || in_inline_code(line_before_at)
}

/// 기준 폴더로 쓸 만한가: `/`나 홈 폴더 그 자체는 너무 넓다.
pub fn base_ok(dir: &Path, home: Option<&Path>) -> bool {
    dir.is_absolute() && dir.parent().is_some() && home.is_none_or(|h| h != dir)
}

/// 파일이나 폴더 하나 (기준 폴더 기준 상대 경로).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 상대 경로. 폴더는 끝에 `/`.
    pub path: String,
    pub dir: bool,
    /// `path`를 글자마다 소문자로.
    lower: String,
    /// `lower`에서 이름(마지막 조각)이 시작하는 바이트.
    lower_name: usize,
    /// `path`에서 이름이 시작하는 바이트.
    name: usize,
    /// `path`의 글자 수 (짧은 경로 먼저).
    chars: u32,
}

fn lowercase(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

impl Entry {
    pub fn new(path: String, dir: bool) -> Self {
        let trimmed = path.strip_suffix('/').unwrap_or(&path);
        let name = trimmed.rfind('/').map_or(0, |i| i + 1);
        let lower = lowercase(&path);
        let lower_name = lowercase(&path[..name]).len();
        let chars = path.chars().count() as u32;
        Self {
            path,
            dir,
            lower,
            lower_name,
            name,
            chars,
        }
    }

    /// 화면에 나눠 보일 (폴더 부분, 이름 부분). 폴더의 이름 부분은 끝의 `/`까지.
    pub fn parts(&self) -> (&str, &str) {
        self.path.split_at(self.name)
    }

    /// `@` 뒤에 넣을 글: 파일은 경로 + 공백, 폴더는 `폴더/` (이어서 그 안을 고른다).
    /// `next`: 바꾼 낱말 바로 뒤 글자. 이미 공백이면 공백을 더 붙이지 않는다.
    pub fn insertion(&self, next: Option<char>) -> String {
        if self.dir || next.is_some_and(char::is_whitespace) {
            self.path.clone()
        } else {
            format!("{} ", self.path)
        }
    }

    fn lower_name(&self) -> &str {
        let n = &self.lower[self.lower_name..];
        n.strip_suffix('/').unwrap_or(n)
    }
}

/// 글자가 이 순서대로 흩어져 들어 있나 (퍼지).
fn scattered(hay: &str, needle: &str) -> bool {
    let mut it = hay.chars();
    needle.chars().all(|n| it.any(|h| h == n))
}

/// 질의에 맞는 항목 번호 (좋은 것 먼저, 최대 `max`개). 대소문자 무시.
/// 순위: 이름이 질의로 시작 > 이름에 들어 있음 > 경로에 들어 있음 > 글자 순서대로 흩어져 있음. 같으면 짧은 경로, 그다음 가나다.
/// 질의에 `/`가 있으면 경로 전체로 맞춘다 (경로가 시작 > 들어 있음 > 흩어져 있음). 질의와 똑같은 폴더(방금 넣은 `src/`)는 뺀다.
/// 질의와 똑같은 파일은 남긴다 (경로가 가장 짧아 맨 앞: `@src/main.rs`를 다 쳐도 그 파일).
pub fn filter(entries: &[Entry], query: &str, max: usize) -> Vec<usize> {
    let q = lowercase(query);
    let by_path = q.contains('/');
    let mut hits: Vec<(u8, u32, usize)> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let rank = if q.is_empty() {
            0
        } else if by_path {
            if e.dir && e.lower == q {
                continue;
            } else if e.lower.starts_with(&q) {
                0
            } else if e.lower.contains(&q) {
                2
            } else if scattered(&e.lower, &q) {
                3
            } else {
                continue;
            }
        } else {
            let name = e.lower_name();
            if name.starts_with(&q) {
                0
            } else if name.contains(&q) {
                1
            } else if e.lower.contains(&q) {
                2
            } else if scattered(&e.lower, &q) {
                3
            } else {
                continue;
            }
        };
        hits.push((rank, e.chars, i));
    }
    let cmp = |a: &(u8, u32, usize), b: &(u8, u32, usize)| {
        (a.0, a.1)
            .cmp(&(b.0, b.1))
            .then_with(|| entries[a.2].path.cmp(&entries[b.2].path))
    };
    if max == 0 {
        return Vec::new();
    }
    if hits.len() > max {
        hits.select_nth_unstable_by(max - 1, cmp);
        hits.truncate(max);
    }
    hits.sort_unstable_by(cmp);
    hits.into_iter().map(|h| h.2).collect()
}

/// 목록을 어디서 모았나.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Git,
    Walk,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Git => "git",
            Source::Walk => "walk",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Collected {
    pub entries: Vec<Entry>,
    pub source: Source,
    /// 상한(개수·깊이·시간)에 걸려 일부만 모았다.
    pub truncated: bool,
}

/// `git ls-files -z` 출력 → 파일 + 그 경로에서 뽑은 폴더 (최대 `limit`개). UTF-8이 아닌 경로는 뺀다
/// (넣은 경로가 실제와 달라지므로). 돌려주는 둘째 값: 상한에 걸렸다.
pub fn from_git_output(out: &[u8], limit: usize) -> (Vec<Entry>, bool) {
    let mut entries = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut dirs: HashSet<String> = HashSet::new();
    for raw in out.split(|&b| b == 0) {
        let Ok(p) = std::str::from_utf8(raw) else {
            continue;
        };
        if p.is_empty() || p.ends_with('/') || !seen.insert(p) {
            continue;
        }
        let mut new_dirs = Vec::new();
        for (i, _) in p.match_indices('/') {
            let d = &p[..=i];
            if !dirs.contains(d) {
                new_dirs.push(d.to_owned());
            }
        }
        if entries.len() + new_dirs.len() + 1 > limit {
            return (entries, true);
        }
        for d in new_dirs {
            dirs.insert(d.clone());
            entries.push(Entry::new(d, true));
        }
        entries.push(Entry::new(p.to_owned(), false));
    }
    (entries, false)
}

/// `base`에서 `git ls-files -co --exclude-standard -z` (추적 파일 + 무시되지 않은 새 파일, `base` 기준 상대 경로).
/// git이 없거나, git 작업 트리가 아니거나, `timeout` 안에 끝나지 않으면 `None` (넘으면 죽인다).
/// 출력이 [`GIT_OUTPUT_LIMIT`]를 넘으면 거기서 끊고 앞부분을 쓴다. stdin·stderr는 /dev/null (INT-8).
pub fn git_list(base: &Path, timeout: Duration) -> Option<(Vec<u8>, bool)> {
    let mut cmd = Command::new("git");
    cmd.args(["ls-files", "-co", "--exclude-standard", "-z"])
        .current_dir(base)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // INT-2: lmp가 먼저 끝나면 git도 함께 끝난다 (이 스레드가 git을 기다린다).
    crate::platform::process::die_with_parent(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::Builder::new()
        .name("lmp-path-git".into())
        .spawn(move || {
            let mut buf = Vec::new();
            let ok = (&mut out)
                .take(GIT_OUTPUT_LIMIT)
                .read_to_end(&mut buf)
                .is_ok();
            let _ = tx.send((ok, buf));
        });
    if reader.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    match rx.recv_timeout(timeout) {
        Ok((ok, mut buf)) => {
            let cut = buf.len() as u64 >= GIT_OUTPUT_LIMIT;
            if cut {
                // 끊었으면 git은 더 쓰지 못하고 끝난다. 마지막 덜 읽은 경로는 버린다.
                let _ = child.kill();
                let keep = buf.iter().rposition(|&b| b == 0).map_or(0, |i| i + 1);
                buf.truncate(keep);
            }
            let status = child.wait().ok()?;
            (ok && (cut || status.success())).then_some((buf, cut))
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

/// 직접 훑기: 얕은 것부터(너비 우선). 숨은 폴더·`.git`·`node_modules`·`target`에는 들어가지 않고(목록에도 넣지 않음),
/// 링크는 따라가지 않는다(링크 자체는 파일로 넣음). 숨은 파일(`.env.example` 등)은 넣는다 (git 목록과 같게). 상한(개수·깊이·시각)을 넘으면 거기서 멈춘다.
pub fn walk(base: &Path, limit: usize, max_depth: usize, deadline: Instant) -> (Vec<Entry>, bool) {
    let mut entries = Vec::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back((String::new(), base.to_path_buf(), 1usize));
    while let Some((rel, abs, depth)) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(&abs) else {
            continue;
        };
        for de in rd.flatten() {
            if Instant::now() >= deadline || entries.len() >= limit {
                return (entries, true);
            }
            let name = de.file_name();
            let Some(name) = name.to_str() else { continue };
            let Ok(ft) = de.file_type() else { continue };
            if ft.is_dir() {
                if name.starts_with('.') || SKIP_DIRS.contains(&name) {
                    continue;
                }
                let p = format!("{rel}{name}/");
                entries.push(Entry::new(p.clone(), true));
                if depth < max_depth {
                    queue.push_back((p, de.path(), depth + 1));
                }
            } else {
                entries.push(Entry::new(format!("{rel}{name}"), false));
            }
        }
    }
    (entries, false)
}

/// 기준 폴더의 목록. git 작업 트리이고 git이 있으면 `git ls-files`, 아니면(실패·시간 초과·빈 목록) 직접 훑는다.
pub fn collect(base: &Path) -> Collected {
    if let Some((out, cut)) = git_list(base, TIME_LIMIT) {
        let (entries, over) = from_git_output(&out, MAX_ENTRIES);
        if !entries.is_empty() {
            return Collected {
                entries,
                source: Source::Git,
                truncated: cut || over,
            };
        }
    }
    let (entries, truncated) = walk(base, MAX_ENTRIES, MAX_DEPTH, Instant::now() + TIME_LIMIT);
    Collected {
        entries,
        source: Source::Walk,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tok(s: &str) -> Option<(usize, &str)> {
        token_before(s).map(|t| (t.at, t.query))
    }

    #[test]
    fn token_rules() {
        assert_eq!(tok("@"), Some((0, "")));
        assert_eq!(tok("@ma"), Some((0, "ma")));
        assert_eq!(tok("see @src/ma"), Some((4, "src/ma")));
        assert_eq!(tok("보기 (@src"), Some((8, "src")));
        assert_eq!(tok("a\t@x"), Some((2, "x")));
        assert_eq!(tok("@한글"), Some((0, "한글")));
        // 이메일, 공백 뒤, 낱말 가운데.
        assert_eq!(tok("mail a@b"), None);
        assert_eq!(tok("@src "), None);
        assert_eq!(tok("x@"), None);
        assert_eq!(tok(""), None);
        assert_eq!(tok("plain"), None);
        // 질의 안의 `@`·백틱.
        assert_eq!(tok("@a@b"), None);
        assert_eq!(tok("`@src`"), None);
        assert_eq!(tok("(@a(@b"), Some((4, "b")));
    }

    #[test]
    fn inline_code() {
        assert!(!in_inline_code(""));
        assert!(in_inline_code("see `"));
        assert!(!in_inline_code("see `x` "));
        assert!(in_inline_code("a ``x ` "));
        assert!(!in_inline_code("a ``x ` `` "));
        assert!(!in_inline_code(r"escaped \` "));
        // 펜스 안·밖.
        assert!(in_code("```\n", "x "));
        assert!(!in_code("```\ncode\n```\n", "x "));
        assert!(in_code("", "`"));
        assert!(!in_code("# 제목\n", ""));
    }

    #[cfg(unix)]
    #[test]
    fn base_dir() {
        let home = Path::new("/home/u");
        assert!(!base_ok(Path::new("/"), Some(home)));
        assert!(!base_ok(home, Some(home)));
        assert!(base_ok(Path::new("/home/u/proj"), Some(home)));
        assert!(base_ok(Path::new("/srv/x"), None));
        assert!(!base_ok(Path::new("rel"), None));
    }

    fn entries(paths: &[&str]) -> Vec<Entry> {
        paths
            .iter()
            .map(|p| Entry::new((*p).to_owned(), p.ends_with('/')))
            .collect()
    }

    fn names(es: &[Entry], q: &str) -> Vec<String> {
        filter(es, q, MAX_RESULTS)
            .into_iter()
            .map(|i| es[i].path.clone())
            .collect()
    }

    #[test]
    fn ranking() {
        let es = entries(&[
            "src/",
            "src/main.rs",
            "docs/",
            "docs/manual.md",
            "README.md",
            "src/ui/",
            "src/ui/mod.rs",
            "examples/my_app.rs",
            "lib/format.rs",
            "tools/summary/x.rs",
            "Makefile",
        ]);
        // 이름이 시작 > 이름에 들어 있음 > 경로에 들어 있음 > 흩어져 있음. 같으면 짧은 경로.
        assert_eq!(
            names(&es, "ma"),
            vec![
                "Makefile",
                "src/main.rs",
                "docs/manual.md",
                "lib/format.rs",
                "tools/summary/x.rs",
                "examples/my_app.rs",
            ]
        );
        // 대소문자 무시, 경로에 들어 있음.
        assert_eq!(names(&es, "UI"), vec!["src/ui/", "src/ui/mod.rs"]);
        // `/`가 있으면 경로 전체, 질의와 같은 폴더는 뺀다.
        assert_eq!(
            names(&es, "src/"),
            vec!["src/ui/", "src/main.rs", "src/ui/mod.rs"]
        );
        assert_eq!(names(&es, "src/m"), vec!["src/main.rs", "src/ui/mod.rs"]);
        // 질의와 똑같은 파일은 남고 맨 앞 (리뷰 1: 더 긴 examples/src/main.rs로 바뀌지 않게).
        let mut es2 = es.clone();
        es2.push(Entry::new("examples/src/main.rs".into(), false));
        assert_eq!(
            names(&es2, "src/main.rs"),
            vec!["src/main.rs", "examples/src/main.rs"]
        );
        // 빈 질의 = 모두, 짧은 경로 먼저.
        let all = names(&es, "");
        assert_eq!(all.len(), es.len());
        assert_eq!(all[0], "src/");
        // 맞는 것 없음.
        assert!(names(&es, "zzz").is_empty());
        // 상한.
        assert_eq!(filter(&es, "", 3).len(), 3);
        assert!(filter(&es, "", 0).is_empty());
    }

    #[test]
    fn korean_and_parts() {
        let es = entries(&["문서/", "문서/회의록.md", "메모.txt", "ÄBC.md"]);
        assert_eq!(names(&es, "회의"), vec!["문서/회의록.md"]);
        assert_eq!(names(&es, "문서"), vec!["문서/", "문서/회의록.md"]);
        assert_eq!(names(&es, "äb"), vec!["ÄBC.md"]);
        assert_eq!(es[1].parts(), ("문서/", "회의록.md"));
        assert_eq!(es[0].parts(), ("", "문서/"));
        assert_eq!(es[1].insertion(None), "문서/회의록.md ");
        assert_eq!(es[1].insertion(Some('x')), "문서/회의록.md ");
        assert_eq!(es[1].insertion(Some(' ')), "문서/회의록.md");
        assert_eq!(es[0].insertion(None), "문서/");
    }

    /// `|`가 커서인 한 줄에 `path`를 넣은 결과 (`PathComplete::insert`와 같은 계산).
    fn apply(line: &str, path: &str) -> String {
        let (before, rest_of_doc) = line.split_once('|').unwrap();
        // `insert`처럼 커서 뒤는 줄 끝까지만 본다.
        let (after, below) =
            rest_of_doc.split_at(rest_of_doc.find('\n').unwrap_or(rest_of_doc.len()));
        let t = token_before(before).expect("@ 낱말");
        let e = Entry::new(path.into(), path.ends_with('/'));
        let (rest, text, cur) = plan(&e, after);
        let tail: String = after.chars().skip(rest).collect();
        let mut out = format!("{}@{text}{tail}{below}", &before[..t.at]);
        let at = before[..t.at].chars().count() + 1 + cur;
        let idx = out.char_indices().nth(at).map_or(out.len(), |(i, _)| i);
        out.insert(idx, '|');
        out
    }

    #[test]
    fn rest_overlap_keeps_user_text() {
        assert_eq!(rest_overlap("src/main.rs", "n.rs을"), 4);
        assert_eq!(rest_overlap("src/main.rs", "N.RS"), 4);
        assert_eq!(rest_overlap("src/", "/main.rs 봐"), 1);
        assert_eq!(rest_overlap("Makefile", ".)"), 0);
        assert_eq!(rest_overlap("Makefile", "를 봐"), 0);
        assert_eq!(rest_overlap("Makefile", ""), 0);
        assert_eq!(rest_overlap("a b.md", " b.md"), 0); // 공백을 넘지 않음
        assert_eq!(rest_overlap("src/main.rs", "\nn.rs"), 0);
        assert_eq!(rest_overlap("src/main.rs", "in.rs\nabc"), 5);
        // 리뷰 3 재현 입력: 붙은 사용자 글이 남는다.
        assert_eq!(apply("(see @ma|.)", "Makefile"), "(see @Makefile |.)");
        assert_eq!(apply("\"see @ma|.\"", "Makefile"), "\"see @Makefile |.\"");
        assert_eq!(apply("@ma|를 봐", "Makefile"), "@Makefile |를 봐");
        assert_eq!(
            apply("@src/ma|.rs을 고쳐", "src/main.rs"),
            "@src/main.rs |을 고쳐"
        );
        assert_eq!(apply("@src/mai|n.rs을", "src/main.rs"), "@src/main.rs |을");
        assert_eq!(
            apply("**see @ma|** 봐", "Makefile"),
            "**see @Makefile |** 봐"
        );
        assert_eq!(apply("@ma|😀 end", "Makefile"), "@Makefile |😀 end");
        assert_eq!(
            apply("x @|notes.md를 봐", "zz.md"),
            "x @zz.md |notes.md를 봐"
        );
        assert_eq!(apply("@src|/main.rs 봐", "src/"), "@src/|main.rs 봐");
        assert_eq!(apply("(@ma|.)", "Makefile"), "(@Makefile |.)");
        // 기존 규칙: 뒤가 공백이면 공백을 더하지 않고 그 뒤로, 줄을 넘지 않음, 정확한 경로.
        assert_eq!(apply("@ma|in.rs tail", "src/main.rs"), "@src/main.rs |tail");
        assert_eq!(apply("@ma| x", "Makefile"), "@Makefile |x");
        assert_eq!(apply("@ma|", "Makefile"), "@Makefile |");
        assert_eq!(apply("@ma|\nnext", "Makefile"), "@Makefile |\nnext");
        assert_eq!(apply("@sr|", "src/"), "@src/|");
        assert_eq!(apply("@src/main.rs|", "src/main.rs"), "@src/main.rs |");
        assert_eq!(apply("@한|글.md 봐", "한글.md"), "@한글.md |봐");
    }

    #[test]
    fn git_output() {
        let out = b"src/main.rs\0src/ui/mod.rs\0README.md\0src/main.rs\0\xff\xfe\0";
        let (es, over) = from_git_output(out, 100);
        assert!(!over);
        let ps: Vec<&str> = es.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(
            ps,
            vec![
                "src/",
                "src/main.rs",
                "src/ui/",
                "src/ui/mod.rs",
                "README.md"
            ]
        );
        assert!(es[0].dir && !es[1].dir);
        // 상한: 폴더와 파일을 함께 세고, 넘는 항목은 넣지 않는다.
        let (es, over) = from_git_output(out, 3);
        assert!(over);
        assert_eq!(es.len(), 2);
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lmp-mention-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn walk_skips_and_limits() {
        let d = tmp("walk");
        for p in [
            "src/main.rs",
            "src/deep/a/b/c.txt",
            ".hidden/x",
            "node_modules/pkg/i.js",
            "target/debug/lmp",
            ".env",
            "README.md",
        ] {
            let f = d.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, "x").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(d.join("src"), d.join("link")).unwrap();
        // 윈도우는 링크를 만들 권한이 없을 수 있다: 링크처럼 이름만 나오는 파일로 대신한다.
        #[cfg(windows)]
        std::fs::write(d.join("link"), "x").unwrap();
        let far = Instant::now() + Duration::from_secs(10);
        let (es, over) = walk(&d, 100, MAX_DEPTH, far);
        assert!(!over);
        let mut ps: Vec<&str> = es.iter().map(|e| e.path.as_str()).collect();
        ps.sort();
        assert_eq!(
            ps,
            vec![
                ".env",
                "README.md",
                "link",
                "src/",
                "src/deep/",
                "src/deep/a/",
                "src/deep/a/b/",
                "src/deep/a/b/c.txt",
                "src/main.rs"
            ]
        );
        // 깊이 2: src/deep/까지 넣고 그 안에는 들어가지 않는다.
        let (es, _) = walk(&d, 100, 2, far);
        assert!(es.iter().any(|e| e.path == "src/deep/"));
        assert!(!es.iter().any(|e| e.path == "src/deep/a/"));
        // 개수·시각 상한.
        let (es, over) = walk(&d, 2, MAX_DEPTH, far);
        assert!(over && es.len() == 2);
        let (es, over) = walk(&d, 100, MAX_DEPTH, Instant::now());
        assert!(over && es.is_empty());
        // git 작업 트리가 아니면 직접 훑는다.
        let c = collect(&d);
        assert_eq!(c.source, Source::Walk);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn collect_git() {
        if Command::new("git")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            return; // git 없음
        }
        let d = tmp("git");
        let run = |args: &[&str]| {
            Command::new("git")
                .args(args)
                .current_dir(&d)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap()
        };
        assert!(run(&["init", "-q"]).success());
        for (p, s) in [
            ("src/main.rs", "x"),
            ("new.txt", "x"),
            ("build/out.o", "x"),
            (".gitignore", "build/\n"),
            ("sub/inner.md", "x"),
        ] {
            let f = d.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, s).unwrap();
        }
        assert!(run(&["add", "src/main.rs"]).success());
        let c = collect(&d);
        assert_eq!(c.source, Source::Git);
        let mut ps: Vec<&str> = c.entries.iter().map(|e| e.path.as_str()).collect();
        ps.sort();
        // 추적 파일 + 무시되지 않은 새 파일, 무시한 build/는 없다.
        assert_eq!(
            ps,
            vec![
                ".gitignore",
                "new.txt",
                "src/",
                "src/main.rs",
                "sub/",
                "sub/inner.md"
            ]
        );
        // 하위 폴더에서는 그 폴더 기준 상대 경로.
        let c = collect(&d.join("sub"));
        assert_eq!(c.source, Source::Git);
        assert_eq!(c.entries.len(), 1);
        assert_eq!(c.entries[0].path, "inner.md");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn filter_speed() {
        // NFR-3: 2만 개 경로에서 한 번 거르기가 키 입력을 늦추지 않는다 (디버그 빌드에서도 넉넉히).
        let mut es = Vec::new();
        for i in 0..MAX_ENTRIES {
            es.push(Entry::new(
                format!("pkg{}/module{}/sub/file_{i}_한글.rs", i % 37, i % 101),
                false,
            ));
        }
        let mut worst = Duration::ZERO;
        for q in ["", "f", "file_1999", "zzzz", "p/m/s", "한글", "fl19"] {
            let t = Instant::now();
            let r = filter(&es, q, MAX_RESULTS);
            worst = worst.max(t.elapsed());
            assert!(r.len() <= MAX_RESULTS);
        }
        eprintln!("거르기 최악 {:.1}ms", worst.as_secs_f64() * 1000.0);
        let budget = if cfg!(debug_assertions) { 250 } else { 16 };
        assert!(
            worst < Duration::from_millis(budget),
            "거르기 {worst:?} (기준 {budget}ms)"
        );
    }
}
