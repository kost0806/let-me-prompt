//! 같은 사용자 프로세스끼리의 로컬 소켓 (설정 창 하나만 띄우기, SET-1, 윈도우).
//!
//! 표준 라이브러리에 윈도우 유닉스 소켓이 없어 이 컴퓨터 안에서만 열리는 TCP(127.0.0.1)를 쓰고, 소켓 파일 자리에 포트 번호를
//! 적는다. 그 파일은 사용자 폴더에 있다. 오가는 말은 "창을 앞으로" 하나뿐이다.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;

pub type Stream = TcpStream;

pub struct Listener(TcpListener);

impl Listener {
    /// 포트를 열고 번호를 `path`에 적는다. 파일이 이미 있으면 `AlreadyExists` (유닉스 소켓과 같게).
    pub fn bind(path: impl AsRef<Path>) -> io::Result<Listener> {
        use std::io::Write as _;
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        writeln!(f, "{}", l.local_addr()?.port())?;
        Ok(Listener(l))
    }

    pub fn accept(&self) -> io::Result<(Stream, SocketAddr)> {
        self.0.accept()
    }

    pub fn set_nonblocking(&self, on: bool) -> io::Result<()> {
        self.0.set_nonblocking(on)
    }
}

/// `path`에 적힌 포트로 연결한다.
pub fn connect(path: impl AsRef<Path>) -> io::Result<Stream> {
    let port: u16 = std::fs::read_to_string(path)?
        .trim()
        .parse()
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    TcpStream::connect((Ipv4Addr::LOCALHOST, port))
}
