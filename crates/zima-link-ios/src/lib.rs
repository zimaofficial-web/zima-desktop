//! `libzima_link_ios.a`: Zima Link for the iOS app. Every function takes UTF-8 C strings and returns a string
//! the caller frees with `zl_free` (JSON with an `ok` field for actions). Panics never cross into Swift.

use std::ffi::{CStr, CString, c_char};

use zima_link::mobile as api;

fn arg(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

fn out(s: Option<String>) -> *mut c_char {
    s.and_then(|s| CString::new(s.replace('\0', "")).ok()).map_or(std::ptr::null_mut(), CString::into_raw)
}

fn guarded(f: impl FnOnce() -> Option<String>) -> *mut c_char {
    out(std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Some(r#"{"ok":false,"error":"internal error"}"#.into())))
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_start(data_dir: *const c_char, name: *const c_char, inbox: *const c_char) -> *mut c_char {
    let (d, n, i) = (arg(data_dir), arg(name), arg(inbox));
    guarded(|| Some(api::start(&d, &n, "ios", &i)))
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_overview() -> *mut c_char {
    guarded(|| Some(api::overview()))
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_show_code() -> *mut c_char {
    guarded(|| Some(api::show_code()))
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_hide_code() -> *mut c_char {
    guarded(|| Some(api::hide_code()))
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_pair(target: *const c_char, code: *const c_char) -> *mut c_char {
    let (t, c) = (arg(target), arg(code));
    guarded(|| Some(api::pair(&t, &c)))
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_remove(id: *const c_char) -> *mut c_char {
    let id = arg(id);
    guarded(|| Some(api::remove(&id)))
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_send_text(id: *const c_char, text: *const c_char) -> *mut c_char {
    let (id, text) = (arg(id), arg(text));
    guarded(|| Some(api::send_text(&id, &text)))
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_send_files(id: *const c_char, paths_json: *const c_char) -> *mut c_char {
    let (id, paths) = (arg(id), arg(paths_json));
    guarded(|| Some(api::send_files(&id, &paths)))
}

/// What this phone reports when a paired computer asks (`{"battery":81,"charging":true}`).
#[unsafe(no_mangle)]
pub extern "C" fn zl_set_status(status_json: *const c_char) -> *mut c_char {
    let status = arg(status_json);
    guarded(|| Some(api::set_status(&status)))
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_nearby_found(id: *const c_char, name: *const c_char, kind: *const c_char, addresses_json: *const c_char) {
    let (id, name, kind, addrs) = (arg(id), arg(name), arg(kind), arg(addresses_json));
    let addresses: Vec<String> = serde_json::from_str(&addrs).unwrap_or_default();
    let _ = std::panic::catch_unwind(|| api::nearby_found(&id, &name, &kind, &addresses));
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_nearby_lost(id: *const c_char) {
    let id = arg(id);
    let _ = std::panic::catch_unwind(|| api::nearby_lost(&id));
}

/// Waits up to `timeout_ms` for the next event (JSON); null when there is none.
#[unsafe(no_mangle)]
pub extern "C" fn zl_next_event(timeout_ms: u32) -> *mut c_char {
    guarded(|| api::next_event(timeout_ms as u64))
}

#[unsafe(no_mangle)]
pub extern "C" fn zl_free(s: *mut c_char) {
    if !s.is_null() {
        drop(unsafe { CString::from_raw(s) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_cross_the_c_boundary() {
        let s = zl_overview();
        let text = unsafe { CStr::from_ptr(s) }.to_str().unwrap().to_string();
        zl_free(s);
        assert!(text.contains("\"ready\""));
        assert!(zl_next_event(1).is_null());
    }
}
