//! 테스트용: 파일을 끌어 올 수 있는 작은 창 (제품 코드 아님). 파일 관리자에서 끌어다 놓기(IMG-3)를 흉내 낸다.
//!
//!   drag_source /경로/a.png [/경로/b.txt ...]
//!
//! 창(200×120)을 누르고 끌면 `GdkFileList`(text/uri-list)를 내보낸다. 창이 뜨면 표준 출력에 `ready`.

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

fn main() {
    let files: Vec<gio::File> = std::env::args().skip(1).map(gio::File::for_path).collect();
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
        src.connect_prepare(move |_, _, _| {
            let list = gdk::FileList::from_array(&files);
            Some(gdk::ContentProvider::for_value(&list.to_value()))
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
