//! 테스트용 가짜 xdg-desktop-portal: `org.freedesktop.appearance color-scheme`만 답한다.
//! (tests/theme_portal.sh가 dbus-run-session 안에서 띄운다. 제품 코드가 아니다.)
//!
//!   fake_portal <처음 값> [<몇 ms 뒤> <바꿀 값>]
//!   값: 0 = 선호 없음, 1 = 다크, 2 = 라이트

use std::time::Duration;

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

const XML: &str = r#"
<node>
  <interface name="org.freedesktop.portal.Settings">
    <method name="ReadOne">
      <arg type="s" name="namespace" direction="in"/>
      <arg type="s" name="key" direction="in"/>
      <arg type="v" name="value" direction="out"/>
    </method>
    <signal name="SettingChanged">
      <arg type="s" name="namespace"/>
      <arg type="s" name="key"/>
      <arg type="v" name="value"/>
    </signal>
  </interface>
</node>"#;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let initial: u32 = args.first().and_then(|s| s.parse().ok()).unwrap_or(0);
    let change: Option<(u64, u32)> = match (args.get(1), args.get(2)) {
        (Some(ms), Some(v)) => Some((ms.parse().unwrap(), v.parse().unwrap())),
        _ => None,
    };
    let value = std::rc::Rc::new(std::cell::Cell::new(initial));
    let main = glib::MainLoop::new(None, false);
    let v2 = value.clone();
    let _owner = gio::bus_own_name(
        gio::BusType::Session,
        "org.freedesktop.portal.Desktop",
        gio::BusNameOwnerFlags::NONE,
        move |conn, _| {
            let node = gio::DBusNodeInfo::for_xml(XML).unwrap();
            let iface = node
                .lookup_interface("org.freedesktop.portal.Settings")
                .unwrap();
            let v3 = v2.clone();
            conn.register_object("/org/freedesktop/portal/desktop", &iface)
                .method_call(move |_, _, _, _, method, params, inv| {
                    let (ns, key) = params.get::<(String, String)>().unwrap();
                    if method == "ReadOne"
                        && ns == "org.freedesktop.appearance"
                        && key == "color-scheme"
                    {
                        let v = glib::Variant::from_variant(&v3.get().to_variant());
                        inv.return_value(Some(&glib::Variant::tuple_from_iter([v])));
                    } else {
                        inv.return_dbus_error("org.freedesktop.portal.Error.NotFound", "없음");
                    }
                })
                .build()
                .unwrap();
            println!("ready");
            if let Some((ms, new)) = change {
                let v4 = v2.clone();
                glib::timeout_add_local_once(Duration::from_millis(ms), move || {
                    v4.set(new);
                    let body = (
                        "org.freedesktop.appearance",
                        "color-scheme",
                        glib::Variant::from_variant(&new.to_variant()),
                    )
                        .to_variant();
                    conn.emit_signal(
                        None,
                        "/org/freedesktop/portal/desktop",
                        "org.freedesktop.portal.Settings",
                        "SettingChanged",
                        Some(&body),
                    )
                    .unwrap();
                    println!("changed {new}");
                });
            }
        },
        |_, _| {},
        |_, _| std::process::exit(3),
    );
    main.run();
}
