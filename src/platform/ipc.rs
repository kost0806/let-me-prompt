//! 같은 사용자 프로세스끼리의 로컬 소켓 (설정 창 하나만 띄우기, SET-1). 유닉스 도메인 소켓, 유닉스 공통.

pub use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};
