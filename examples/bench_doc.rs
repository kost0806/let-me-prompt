//! 성능 측정용 문서를 표준 출력으로 낸다 (`tests/perf.sh`가 쓴다). 제품 코드 아님.
//!
//!   cargo run --release --example bench_doc -- 2000 > /tmp/doc.md
//!   cargo run --release --example bench_doc -- 2000 50 > /tmp/doc.md   # 표 50개를 섞어서

fn main() {
    let lines = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(2000);
    let tables: usize = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if tables > 0 {
        print!("{}", lmp::preview::bench_doc_tables(lines, tables));
    } else {
        print!("{}", lmp::preview::bench_doc(lines));
    }
}
