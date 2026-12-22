//! `lmp` 실행 파일 진입점. 실제 동작은 라이브러리(`lmp::run`)에 있다.

fn main() {
    lmp::platform::stdio::ensure_std_fds(); // D32: 닫힌 fd 0·1·2는 /dev/null로 (뒤에 여는 파일이 그 번호를 받지 않게)
    lmp::fallback::exec_if_headless(); // INS-6: 화면이 없으면 GTK를 건드리기 전에 대체 에디터로 exec
    if let Some(code) = lmp::cli::run_terminal_mode() {
        std::process::exit(code); // --help·--version·--install·--uninstall (터미널 출력 허용)
    }
    lmp::platform::stdio::drop_own_console(); // 윈도우: 시작 메뉴에서 띄웠을 때 함께 열린 빈 콘솔 창
    let code = lmp::run();
    std::process::exit(code);
}
