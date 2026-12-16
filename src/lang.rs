//! 코드 언어 목록과 이름 매핑 (SYN-2, FILE-2). GTK 없음.
//!
//! - 코드 블록 펜스 정보 문자열(` ```rust `)에서 언어를 정한다: [`from_fence_info`] (SYN-1).
//! - 파일 경로(확장자·잘 알려진 파일 이름)에서 언어를 정한다: [`from_path`] (FILE-2: 파일 넣기가 펜스 이름을 고를 때).
//! - 펜스에 쓸 이름: [`Lang::fence_name`]. `from_fence_info(l.fence_name()) == Some(l)`이 늘 성립한다.

use std::path::Path;

/// 강조할 수 있는 언어 (SYN-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Json,
    Toml,
    Yaml,
    Shell,
    Go,
    C,
    Cpp,
    Java,
    Sql,
    Html,
    Css,
    Diff,
}

impl Lang {
    pub const ALL: [Lang; 16] = [
        Lang::Rust,
        Lang::Python,
        Lang::JavaScript,
        Lang::TypeScript,
        Lang::Json,
        Lang::Toml,
        Lang::Yaml,
        Lang::Shell,
        Lang::Go,
        Lang::C,
        Lang::Cpp,
        Lang::Java,
        Lang::Sql,
        Lang::Html,
        Lang::Css,
        Lang::Diff,
    ];

    /// 코드 블록 펜스에 쓸 이름 (` ```rust `). GitHub(linguist)에서 통하는 이름을 고른다.
    pub fn fence_name(self) -> &'static str {
        match self {
            Lang::Rust => "rust",
            Lang::Python => "python",
            Lang::JavaScript => "javascript",
            Lang::TypeScript => "typescript",
            Lang::Json => "json",
            Lang::Toml => "toml",
            Lang::Yaml => "yaml",
            Lang::Shell => "sh",
            Lang::Go => "go",
            Lang::C => "c",
            Lang::Cpp => "cpp",
            Lang::Java => "java",
            Lang::Sql => "sql",
            Lang::Html => "html",
            Lang::Css => "css",
            Lang::Diff => "diff",
        }
    }
}

/// 펜스 이름·별칭 → 언어 (소문자로 비교).
fn from_name(name: &str) -> Option<Lang> {
    Some(match name {
        "rust" | "rs" => Lang::Rust,
        "python" | "py" | "python3" | "py3" | "pyw" | "pyi" => Lang::Python,
        "javascript" | "js" | "jsx" | "mjs" | "cjs" | "node" => Lang::JavaScript,
        "typescript" | "ts" | "tsx" | "mts" | "cts" => Lang::TypeScript,
        "json" | "jsonc" | "json5" | "jsonl" | "ndjson" => Lang::Json,
        "toml" => Lang::Toml,
        "yaml" | "yml" => Lang::Yaml,
        "sh" | "shell" | "bash" | "zsh" | "ksh" | "dash" | "console" | "shellsession"
        | "bashrc" | "zshrc" => Lang::Shell,
        "go" | "golang" => Lang::Go,
        "c" | "h" => Lang::C,
        "cpp" | "c++" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "h++" | "ipp" => Lang::Cpp,
        "java" => Lang::Java,
        "sql" | "mysql" | "postgresql" | "postgres" | "psql" | "sqlite" | "plsql" => Lang::Sql,
        "html" | "htm" | "xhtml" | "xml" | "svg" | "vue" => Lang::Html,
        "css" | "scss" | "less" => Lang::Css,
        "diff" | "patch" | "udiff" => Lang::Diff,
        _ => return None,
    })
}

/// 펜스 정보 문자열에서 언어 (SYN-1): 첫 단어, 대소문자 무시.
/// `{.rust}`·`{rust}`(pandoc 꼴)와 `rust,ignore`(rustdoc 꼴)도 받는다. 모르면 `None`.
pub fn from_fence_info(info: &str) -> Option<Lang> {
    let word = info.split_whitespace().next()?;
    let word = word.trim_start_matches('{').trim_start_matches('.');
    let word = word
        .split([',', '{', '}', '='])
        .next()
        .unwrap_or_default()
        .trim_end_matches(':');
    if word.is_empty() || word.len() > 32 {
        return None;
    }
    from_name(&word.to_ascii_lowercase())
}

/// 파일 경로에서 언어 (FILE-2): 확장자, 그리고 확장자가 없는 잘 알려진 셸 설정 파일 이름.
pub fn from_path(path: &Path) -> Option<Lang> {
    let name = path.file_name()?.to_str()?;
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        ".bashrc" | ".bash_profile" | ".bash_login" | ".bash_logout" | ".bash_aliases"
        | ".profile" | ".zshrc" | ".zshenv" | ".zprofile" | ".zlogin" | ".zlogout" | ".kshrc"
        | ".envrc" | "pkgbuild" => return Some(Lang::Shell),
        "cargo.lock" | "pipfile" => return Some(Lang::Toml),
        ".clang-format" => return Some(Lang::Yaml),
        _ => {}
    }
    let (stem, ext) = lower.rsplit_once('.')?;
    if stem.is_empty() {
        return None; // `.gitignore` 같은 이름은 확장자가 아니다.
    }
    Some(match ext {
        "rs" => Lang::Rust,
        "py" | "pyw" | "pyi" => Lang::Python,
        "js" | "jsx" | "mjs" | "cjs" => Lang::JavaScript,
        "ts" | "tsx" | "mts" | "cts" => Lang::TypeScript,
        "json" | "jsonc" | "json5" | "jsonl" | "ndjson" | "geojson" => Lang::Json,
        "toml" => Lang::Toml,
        "yaml" | "yml" => Lang::Yaml,
        "sh" | "bash" | "zsh" | "ksh" | "dash" => Lang::Shell,
        "go" => Lang::Go,
        "c" | "h" => Lang::C,
        "cpp" | "cc" | "cxx" | "c++" | "hpp" | "hh" | "hxx" | "h++" | "ipp" | "inl" => Lang::Cpp,
        "java" => Lang::Java,
        "sql" => Lang::Sql,
        "html" | "htm" | "xhtml" | "xml" | "svg" | "vue" => Lang::Html,
        "css" | "scss" | "less" => Lang::Css,
        "diff" | "patch" => Lang::Diff,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fence_first_word_case_insensitive() {
        assert_eq!(from_fence_info("rust"), Some(Lang::Rust));
        assert_eq!(from_fence_info("Rust"), Some(Lang::Rust));
        assert_eq!(from_fence_info("  PY  title=\"a.py\""), Some(Lang::Python));
        assert_eq!(from_fence_info("rust,ignore"), Some(Lang::Rust));
        assert_eq!(from_fence_info("{.python}"), Some(Lang::Python));
        assert_eq!(from_fence_info("{rust}"), Some(Lang::Rust));
        assert_eq!(from_fence_info(""), None);
        assert_eq!(from_fence_info("   "), None);
        assert_eq!(from_fence_info("mermaid"), None);
        assert_eq!(from_fence_info("러스트"), None);
        assert_eq!(from_fence_info("text rust"), None);
    }

    #[test]
    fn fence_aliases() {
        for (a, l) in [
            ("rs", Lang::Rust),
            ("py", Lang::Python),
            ("js", Lang::JavaScript),
            ("jsx", Lang::JavaScript),
            ("ts", Lang::TypeScript),
            ("tsx", Lang::TypeScript),
            ("sh", Lang::Shell),
            ("bash", Lang::Shell),
            ("zsh", Lang::Shell),
            ("yml", Lang::Yaml),
            ("c++", Lang::Cpp),
            ("C++", Lang::Cpp),
            ("h", Lang::C),
            ("hpp", Lang::Cpp),
            ("golang", Lang::Go),
            ("patch", Lang::Diff),
            ("jsonc", Lang::Json),
            ("postgresql", Lang::Sql),
            ("xml", Lang::Html),
            ("scss", Lang::Css),
        ] {
            assert_eq!(from_fence_info(a), Some(l), "{a}");
        }
    }

    #[test]
    fn fence_name_round_trips() {
        for l in Lang::ALL {
            assert_eq!(from_fence_info(l.fence_name()), Some(l), "{l:?}");
            assert!(!l.fence_name().contains(char::is_whitespace));
        }
    }

    #[test]
    fn path_extensions() {
        let p = |s: &str| from_path(Path::new(s));
        assert_eq!(p("/a/b/main.rs"), Some(Lang::Rust));
        assert_eq!(p("x.PY"), Some(Lang::Python));
        assert_eq!(p("app.tsx"), Some(Lang::TypeScript));
        assert_eq!(p("index.mjs"), Some(Lang::JavaScript));
        assert_eq!(p("Cargo.toml"), Some(Lang::Toml));
        assert_eq!(p("Cargo.lock"), Some(Lang::Toml));
        assert_eq!(p("ci.yml"), Some(Lang::Yaml));
        assert_eq!(p("run.sh"), Some(Lang::Shell));
        assert_eq!(p("/home/u/.bashrc"), Some(Lang::Shell));
        assert_eq!(p(".zshrc"), Some(Lang::Shell));
        assert_eq!(p("x.h"), Some(Lang::C));
        assert_eq!(p("x.hpp"), Some(Lang::Cpp));
        assert_eq!(p("x.c++"), Some(Lang::Cpp));
        assert_eq!(p("Main.java"), Some(Lang::Java));
        assert_eq!(p("q.sql"), Some(Lang::Sql));
        assert_eq!(p("i.html"), Some(Lang::Html));
        assert_eq!(p("s.css"), Some(Lang::Css));
        assert_eq!(p("fix.patch"), Some(Lang::Diff));
        assert_eq!(p("메모.json"), Some(Lang::Json));
        assert_eq!(p("README.md"), None);
        assert_eq!(p("Makefile"), None);
        assert_eq!(p(".gitignore"), None);
        assert_eq!(p("noext"), None);
        assert_eq!(p("/"), None);
    }

    #[test]
    fn path_lang_has_fence() {
        // 파일 넣기(FILE-2): 확장자로 고른 언어의 펜스 이름이 다시 같은 언어로 읽힌다.
        for f in ["a.rs", "a.py", "a.ts", "a.yml", "a.cc", ".bashrc"] {
            let l = from_path(Path::new(f)).unwrap();
            assert_eq!(from_fence_info(l.fence_name()), Some(l));
        }
    }
}
