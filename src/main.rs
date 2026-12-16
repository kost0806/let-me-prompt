//! `lmp` 실행 파일 진입점. 실제 동작은 라이브러리(`lmp::run`)에 있다.

fn main() {
    let code = lmp::run();
    std::process::exit(code);
}
