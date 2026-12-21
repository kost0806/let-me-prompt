//! 테스트용: 클립보드에 여러 형식을 한꺼번에 올려 두고 끝날 때까지 기다린다 (제품 코드 아님).
//! `xclip`은 한 번에 한 형식만 올릴 수 있어서, 오피스 프로그램처럼 "글자 + 그림"을 같이 넣는 경우
//! (IMG-1 텍스트 우선 규칙)를 흉내 내려고 쓴다.
//!
//!   clip_offer --text "글자" --png 그림.png [--uris file:///a.png ...]
//!
//! 올린 뒤 표준 출력에 `ready`를 쓴다. SIGTERM으로 끝낸다.

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

fn main() {
    let mut text: Option<String> = None;
    let mut png: Option<Vec<u8>> = None;
    let mut uris: Vec<String> = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--text" => text = it.next(),
            "--png" => png = it.next().map(|p| std::fs::read(p).expect("png 읽기")),
            "--uris" => uris.extend(it.by_ref()),
            _ => panic!("모르는 인자 {a}"),
        }
    }
    gtk::init().expect("gtk init");
    let display = gdk::Display::default().expect("디스플레이");
    let mut providers = Vec::new();
    if let Some(t) = text {
        providers.push(gdk::ContentProvider::for_value(&t.to_value()));
    }
    if let Some(b) = png {
        providers.push(gdk::ContentProvider::for_bytes(
            "image/png",
            &glib::Bytes::from_owned(b),
        ));
    }
    if !uris.is_empty() {
        let files: Vec<gio::File> = uris.iter().map(|u| gio::File::for_uri(u)).collect();
        let list = gdk::FileList::from_array(&files);
        providers.push(gdk::ContentProvider::for_value(&list.to_value()));
    }
    let union = gdk::ContentProvider::new_union(&providers);
    display
        .clipboard()
        .set_content(Some(&union))
        .expect("클립보드");
    println!("ready");
    let ml = glib::MainLoop::new(None, false);
    #[cfg(unix)]
    let m = ml.clone();
    #[cfg(unix)]
    glib_unix::unix_signal_add_local(libc::SIGTERM, move || {
        m.quit();
        glib::ControlFlow::Break
    });
    ml.run();
}
