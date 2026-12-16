//! 성능 측정용 문서를 표준 출력으로 낸다 (`tests/perf.sh`가 쓴다). 제품 코드 아님.
//!
//!   cargo run --release --example bench_doc -- 2000 > /tmp/doc.md
//!   cargo run --release --example bench_doc -- 2000 50 > /tmp/doc.md   # 표 50개를 섞어서
//!   cargo run --release --example bench_doc -- 2000 0 30 /tmp/img > /tmp/doc.md
//!       # 이미지 줄 30개 (`/tmp/img/img-0.png` …, 그림은 perf.sh가 만든다)
//!   cargo run --release --example bench_doc -- 2000 0 0 /tmp 1 > /tmp/doc.md
//!       # 코드 블록 문서 (SYN-4): 2,000줄을 언어가 있는 코드 블록 1개(또는 N개)로

fn main() {
    let arg = |i: usize| std::env::args().nth(i);
    let lines = arg(1).and_then(|s| s.parse().ok()).unwrap_or(2000);
    let tables: usize = arg(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let images: usize = arg(3).and_then(|s| s.parse().ok()).unwrap_or(0);
    let dir = arg(4).unwrap_or_else(|| "/tmp".into());
    let code: usize = arg(5).and_then(|s| s.parse().ok()).unwrap_or(0);
    if code > 0 {
        print!("{}", code_doc(lines, code));
        return;
    }
    let doc = if tables > 0 {
        lmp::preview::bench_doc_tables(lines, tables)
    } else {
        lmp::preview::bench_doc(lines)
    };
    if images == 0 {
        print!("{doc}");
        return;
    }
    // 이미지 줄을 고르게 넣는다. 코드 블록 안에 들어가지 않게 펜스 닫는 줄(10줄마다 마지막) 다음에만.
    let n_lines = doc.lines().count().max(1);
    let every = (n_lines / images).max(1);
    let mut out = String::with_capacity(doc.len() + images * 80);
    let mut k = 0;
    for (i, l) in doc.split_inclusive('\n').enumerate() {
        out.push_str(l);
        if k < images && i + 1 >= every * (k + 1) && i % 10 == 9 {
            out.push_str(&format!("![이미지 {}]({dir}/img-{k}.png)\n", k + 1));
            k += 1;
        }
    }
    print!("{out}");
}

/// 코드 블록 문서: 머리 문단 뒤 `lines`줄을 `blocks`개의 코드 블록(rust·python·ts·sh 차례)으로 나눈다.
/// 블록 안은 키워드·문자열(한글)·주석·숫자·블록 주석이 섞인 줄 (약 46바이트/줄, 2,000줄 ≈ 92KB).
fn code_doc(lines: usize, blocks: usize) -> String {
    let rust = [
        "/// 문서 주석: 토큰 만료 검사 {}",
        "pub fn check_{}(tok: &str, n: u32) -> Result<Option<String>, Error> {",
        "    let x = \"문자열 값 {} \\\"따옴표\\\"\";  // 한글 주석",
        "    if n > 0x{} && tok.len() < 42 { return Ok(Some(format!(\"{{}}\", x))); }",
        "    /* 블록 주석 */ let v: Vec<u8> = vec![1, 2, 3];",
        "    match v.first() { Some(&b) => b as i64, None => -1 };",
        "}",
        "",
    ];
    let py = [
        "@decorator",
        "def load_{}(path: str, n: int = 3) -> dict:",
        "    \"\"\"설정 파일을 읽는다 {}\"\"\"",
        "    if n > 0 and path:  # 한글 주석",
        "        return {\"이름\": None, \"n\": 3.14}",
        "    raise ValueError(f\"잘못된 값 {path}\")",
        "",
    ];
    let ts = [
        "export interface Props{} { name: string; n?: number }",
        "const f{} = async (p: Props): Promise<void> => {",
        "  const s = `템플릿 ${p.name}`; // 주석",
        "  if (p.n === null) { return; }",
        "};",
    ];
    let sh = [
        "if [ -n \"$HOME\" ]; then echo \"${USER}\" # 주석 {}",
        "  for f in *.md; do cat \"$f\" | wc -l; done",
        "fi",
    ];
    let langs: [(&str, &[&str]); 4] = [("rust", &rust), ("python", &py), ("ts", &ts), ("sh", &sh)];
    let blocks = blocks.max(1);
    let body = lines.saturating_sub(2 + 3 * blocks);
    let per = (body / blocks).max(1);
    let mut s = String::from("# 코드 블록 문서\n\n");
    let mut k = 0;
    for b in 0..blocks {
        let (name, pat) = langs[b % langs.len()];
        s.push_str(&format!("```{name}\n"));
        for _ in 0..per {
            s.push_str(&pat[k % pat.len()].replace("{}", &k.to_string()));
            s.push('\n');
            k += 1;
        }
        s.push_str("```\n\n");
    }
    s
}
