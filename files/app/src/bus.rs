//! D-Bus: one running copy per person, and the desktop's standard "show this file in its folder"
//! (`org.freedesktop.FileManager1`), which browsers and download tools call.

use gio::prelude::*;
use tauri::AppHandle;

use crate::cmd::Start;

const NAME: &str = "org.zima.Files";
const PATH: &str = "/org/zima/Files";
const FM: &str = "org.freedesktop.FileManager1";
const XML: &str = r#"<node>
<interface name="org.zima.Files"><method name="Open"><arg name="uris" type="as" direction="in"/></method></interface>
<interface name="org.freedesktop.FileManager1">
<method name="ShowFolders"><arg name="uris" type="as" direction="in"/><arg name="id" type="s" direction="in"/></method>
<method name="ShowItems"><arg name="uris" type="as" direction="in"/><arg name="id" type="s" direction="in"/></method>
<method name="ShowItemProperties"><arg name="uris" type="as" direction="in"/><arg name="id" type="s" direction="in"/></method>
</interface></node>"#;

fn session() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()
}

/// True when a running copy took over.
pub fn hand_over(starts: &[Start]) -> bool {
    let Some(c) = session() else { return false };
    let uris: Vec<String> = if starts.is_empty() { vec![String::new()] } else { starts.iter().map(Start::to_uri).collect() };
    c.call_sync(Some(NAME), PATH, NAME, "Open", Some(&(uris,).to_variant()), None, gio::DBusCallFlags::NO_AUTO_START, 5000, gio::Cancellable::NONE).is_ok()
}

pub fn serve(app: &AppHandle) {
    let Some(c) = session() else { return };
    let Ok(node) = gio::DBusNodeInfo::for_xml(XML) else { return };
    for (iface, path) in [(NAME, PATH), (FM, "/org/freedesktop/FileManager1")] {
        let Some(info) = node.lookup_interface(iface) else { continue };
        let app = app.clone();
        let r = c.register_object(
            path,
            &info,
            move |_, _, _, _, method, args, call| {
                let uris: Vec<String> = args.child_value(0).get().unwrap_or_default();
                // Any program may call this: open a few windows, not a thousand.
                for u in uris.into_iter().take(10) {
                    let mut s = Start::from_uri(&u, method != "ShowFolders" && method != "Open").unwrap_or_default();
                    s.properties = method == "ShowItemProperties";
                    crate::open_window(&app, s);
                }
                call.return_value(None);
            },
            |_, _, _, _, _| ().to_variant(),
            |_, _, _, _, _, _| false,
        );
        if let Err(e) = r {
            eprintln!("zima-files: {iface}: {e}");
        }
        // The desktop's own file manager keeps the standard name if it has it.
        // Asked for directly: GIO's own helper panics here when the bus goes away before the app does.
        const DO_NOT_QUEUE: u32 = 4;
        c.call(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            Some(&(iface, DO_NOT_QUEUE).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            5000,
            gio::Cancellable::NONE,
            |_| {},
        );
    }
}
