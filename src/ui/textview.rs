//! `GtkTextView` 하위 클래스: 글자 아래 층(`snapshot_layer`)에 라이브 프리뷰 장식
//! (원문 줄 배경, 코드 블록 배경, 글머리표, 체크박스, 인용 세로줄, 구분선, 조합 글자 배경)을 그린다.
//! 그리는 내용은 [`super::preview`]가 `set_painter`로 넘긴 함수가 정한다. 좌표는 버퍼 좌표다.

use std::cell::RefCell;

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

pub type Painter = Box<dyn Fn(&gtk::TextView, gtk::TextViewLayer, &gtk::Snapshot)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct LmpTextView {
        pub painter: RefCell<Option<Painter>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LmpTextView {
        const NAME: &'static str = "LmpTextView";
        type Type = super::LmpTextView;
        type ParentType = gtk::TextView;
    }

    impl ObjectImpl for LmpTextView {}
    impl WidgetImpl for LmpTextView {}

    impl TextViewImpl for LmpTextView {
        fn snapshot_layer(&self, layer: gtk::TextViewLayer, snapshot: gtk::Snapshot) {
            self.parent_snapshot_layer(layer, snapshot.clone());
            if let Some(p) = self.painter.borrow().as_ref() {
                let obj = self.obj();
                p(obj.upcast_ref(), layer, &snapshot);
            }
        }
    }
}

glib::wrapper! {
    pub struct LmpTextView(ObjectSubclass<imp::LmpTextView>)
        @extends gtk::TextView, gtk::Widget,
        @implements gtk::Accessible, gtk::AccessibleText, gtk::Buildable, gtk::ConstraintTarget, gtk::Scrollable;
}

impl LmpTextView {
    pub fn with_buffer(buffer: &gtk::TextBuffer) -> Self {
        glib::Object::builder().property("buffer", buffer).build()
    }

    pub fn set_painter(&self, p: Painter) {
        *self.imp().painter.borrow_mut() = Some(p);
    }
}
