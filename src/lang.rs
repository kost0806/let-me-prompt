//! 코드 블록 언어 (SYN-2, FILE-2). GTK 없음.
//!
//! 파일 넣기(FILE-2)는 확장자로 언어를 정해 펜스 정보 문자열(` ```rust `)에 쓴다.
//! 이 파일은 파일 넣기에 필요한 최소한(확장자·펜스 이름 표)이다. 문법 강조(SYN-*)를 합칠 때
//! 같은 API(`Lang`, `from_fence_info`, `from_path`, `Lang::fence_name`)의 전체 버전으로 바뀐다.

use std::path::Path;

/// 처음 지원하는 언어 (SYN-2).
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
    /// 펜스에 쓸 이름 (` ```rust `).
    pub fn fence_name(self) -> &'static str {
        match self {
            Lang::Rust => "rust",
            Lang::Python => "python",
            Lang::JavaScript => "javascript",
            Lang::TypeScript => "typescript",
            Lang::Json => "json",
            Lang::Toml => "toml",
            Lang::Yaml => "yaml",
            Lang::Shell => "bash",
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

/// 펜스 정보 문자열의 첫 단어로 언어를 정한다 (별칭 포함, 대소문자 무시).
pub fn from_fence_info(info: &str) -> Option<Lang> {
    let word = info.split_whitespace().next()?;
    let word = word.split(['{', ',']).next()?.to_ascii_lowercase();
    Some(match word.as_str() {
        "rust" | "rs" => Lang::Rust,
        "python" | "py" | "python3" => Lang::Python,
        "javascript" | "js" | "jsx" | "mjs" | "cjs" | "node" => Lang::JavaScript,
        "typescript" | "ts" | "tsx" => Lang::TypeScript,
        "json" | "jsonc" | "json5" => Lang::Json,
        "toml" => Lang::Toml,
        "yaml" | "yml" => Lang::Yaml,
        "sh" | "bash" | "zsh" | "shell" | "console" => Lang::Shell,
        "go" | "golang" => Lang::Go,
        "c" | "h" => Lang::C,
        "cpp" | "c++" | "cc" | "cxx" | "hpp" => Lang::Cpp,
        "java" => Lang::Java,
        "sql" => Lang::Sql,
        "html" | "htm" | "xml" | "svg" => Lang::Html,
        "css" => Lang::Css,
        "diff" | "patch" => Lang::Diff,
        _ => return None,
    })
}

/// 파일 경로(확장자, 몇몇 이름)로 언어를 정한다.
pub fn from_path(path: &Path) -> Option<Lang> {
    let name = path.file_name()?.to_str()?;
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "cargo.lock" | "pipfile" | "pyproject.toml" => return Some(Lang::Toml),
        ".bashrc" | ".bash_profile" | ".zshrc" | ".profile" | "pkgbuild" => {
            return Some(Lang::Shell);
        }
        _ => {}
    }
    let (stem, ext) = lower.rsplit_once('.')?;
    if stem.is_empty() {
        return None; // `.gitignore` 같은 숨김 파일 이름은 확장자가 아니다
    }
    Some(match ext {
        "rs" => Lang::Rust,
        "py" | "pyi" | "pyw" => Lang::Python,
        "js" | "mjs" | "cjs" | "jsx" => Lang::JavaScript,
        "ts" | "mts" | "cts" | "tsx" => Lang::TypeScript,
        "json" | "jsonc" | "json5" => Lang::Json,
        "toml" => Lang::Toml,
        "yaml" | "yml" => Lang::Yaml,
        "sh" | "bash" | "zsh" => Lang::Shell,
        "go" => Lang::Go,
        "c" | "h" => Lang::C,
        "cpp" | "cc" | "cxx" | "c++" | "hpp" | "hh" | "hxx" => Lang::Cpp,
        "java" => Lang::Java,
        "sql" => Lang::Sql,
        "html" | "htm" | "xhtml" => Lang::Html,
        "css" => Lang::Css,
        "diff" | "patch" => Lang::Diff,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_and_fence() {
        let p = |s: &str| from_path(Path::new(s)).map(Lang::fence_name);
        assert_eq!(p("/a/main.rs"), Some("rust"));
        assert_eq!(p("/a/x.PY"), Some("python"));
        assert_eq!(p("/a/app.tsx"), Some("typescript"));
        assert_eq!(p("/a/conf.yml"), Some("yaml"));
        assert_eq!(p("/a/run.sh"), Some("bash"));
        assert_eq!(p("/a/x.hpp"), Some("cpp"));
        assert_eq!(p("/a/Cargo.lock"), Some("toml"));
        assert_eq!(p("/a/notes.txt"), None);
        assert_eq!(p("/a/.gitignore"), None);
        assert_eq!(p("/a/Makefile"), None);
        assert_eq!(from_fence_info("rs"), Some(Lang::Rust));
        assert_eq!(from_fence_info("py title=x"), Some(Lang::Python));
        assert_eq!(from_fence_info(""), None);
        // 펜스 이름을 다시 읽으면 같은 언어.
        for l in [Lang::Rust, Lang::Shell, Lang::Cpp, Lang::Diff, Lang::Html] {
            assert_eq!(from_fence_info(l.fence_name()), Some(l));
        }
    }
}
