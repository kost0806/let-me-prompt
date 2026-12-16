//! 성능 측정용 문서를 표준 출력으로 낸다 (`tests/perf.sh`가 쓴다). 제품 코드 아님.
//!
//!   cargo run --release --example bench_doc -- 2000 > /tmp/doc.md
//!   cargo run --release --example bench_doc -- 2000 50 > /tmp/doc.md   # 표 50개를 섞어서
//!   cargo run --release --example bench_doc -- 2000 0 30 /tmp/img > /tmp/doc.md
//!       # 이미지 줄 30개 (`/tmp/img/img-0.png` …, 그림은 perf.sh가 만든다)

fn main() {
    let arg = |i: usize| std::env::args().nth(i);
    let lines = arg(1).and_then(|s| s.parse().ok()).unwrap_or(2000);
    let tables: usize = arg(2).and_then(|s| s.parse().ok()).unwrap_or(0);
    let images: usize = arg(3).and_then(|s| s.parse().ok()).unwrap_or(0);
    let dir = arg(4).unwrap_or_else(|| "/tmp".into());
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
