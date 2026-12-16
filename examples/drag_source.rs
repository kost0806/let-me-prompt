//! 테스트용: 파일을 끌어 올 수 있는 작은 창 (제품 코드 아님). 파일 관리자에서 끌어다 놓기(IMG-3)를 흉내 낸다.
//!
//!   drag_source /경로/a.png [/경로/b.txt ...]
//!   drag_source http://example.com/page      # 파일이 아닌 URI (브라우저 링크 끌기 흉내)
//!
//! 창(200×120)을 누르고 끌면 `GdkFileList`(text/uri-list)를 내보낸다. 창이 뜨면 표준 출력에 `ready`.
//! `://`가 들어간 인자는 URI로 받고, 그런 인자가 있으면 브라우저처럼 그 URI들을 글자(text/plain)로도 함께 내보낸다.

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let files: Vec<gio::File> = args
        .iter()
        .map(|a| {
            if a.contains("://") {
                gio::File::for_uri(a)
            } else {
                gio::File::for_path(a)
            }
        })
        .collect();
    let text: Option<String> = args
        .iter()
        .any(|a| a.contains("://"))
        .then(|| args.join("\n"));
    let app = gtk::Application::builder()
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let w = gtk::ApplicationWindow::builder()
            .application(app)
            .title("drag-source")
            .default_width(200)
            .default_height(120)
            .decorated(false)
            .build();
        let label = gtk::Label::new(Some("끌기"));
        label.set_vexpand(true);
        label.set_hexpand(true);
        let src = gtk::DragSource::new();
        src.set_actions(gdk::DragAction::COPY);
        let files = files.clone();
        let text = text.clone();
        src.connect_prepare(move |_, _, _| {
            let list = gdk::FileList::from_array(&files);
            let fl = gdk::ContentProvider::for_value(&list.to_value());
            Some(match &text {
                Some(t) => gdk::ContentProvider::new_union(&[
                    fl,
                    gdk::ContentProvider::for_value(&t.to_value()),
                ]),
                None => fl,
            })
        });
        src.connect_drag_end(|_, _, ok| println!("drag-end {ok}"));
        label.add_controller(src);
        w.set_child(Some(&label));
        w.present();
        glib::timeout_add_local_once(std::time::Duration::from_millis(300), || {
            println!("ready");
        });
    });
    app.run_with_args(&["drag_source"]);
}
