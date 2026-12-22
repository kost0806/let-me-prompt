//! 단위 시험 도우미 (시험에서만 컴파일).

use std::path::{Path, PathBuf};

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `src/` 아래 제품 코드 줄: (src 기준 경로, 줄 번호, 앞 공백을 뗀 줄). 파일 끝 `#[cfg(test)] mod tests` 뒤와 주석 줄은 뺀다.
/// 계층 경계 시험(`platform::tests::os_calls_stay_in_platform`, `ui::ime::tests::ime_calls_stay_in_ime`)이 쓴다.
pub fn product_lines() -> Vec<(PathBuf, usize, String)> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rs_files(&src, &mut files);
    assert!(files.len() > 30, "src 아래 파일을 찾지 못함");
    let mut out = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&src).unwrap().to_path_buf();
        let text = std::fs::read_to_string(&f).unwrap();
        let product = text
            .find("#[cfg(test)]\nmod tests")
            .map_or(text.as_str(), |i| &text[..i]);
        for (n, line) in product.lines().enumerate() {
            let code = line.trim_start();
            if !code.starts_with("//") {
                out.push((rel.clone(), n + 1, code.to_owned()));
            }
        }
    }
    out
}
