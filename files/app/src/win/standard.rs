//! Letting Zima Files open folders in place of Explorer, for this person only: folders and drives opened from other
//! programs, and Windows + E. Off until someone asks for it; switching it off, or uninstalling, gives them back.

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::core::PCWSTR;
use zima_files_engine::error::{Error, Kind, Result};

use super::shell::wide;

const CLASSES: &str = r"Software\Classes";
const VERB: &str = "ZimaFiles";
/// What Windows starts for Windows + E.
const NEW_WINDOW: &str = r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";

fn read(key: &str, name: &str) -> Option<String> {
    let (k, n, mut b) = (wide(key), wide(name), [0u16; 1024]);
    let mut size = size_of_val(&b) as u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut size)) }.ok().ok()?;
    Some(String::from_utf16_lossy(&b[..(size as usize / 2).saturating_sub(1)]))
}
fn write(key: &str, name: &str, value: &str) -> Result<()> {
    let (k, n, v) = (wide(key), wide(name), wide(value));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), REG_SZ.0, Some(v.as_ptr().cast()), v.len() as u32 * 2) }.ok().map_err(|_| Error::new(Kind::PermissionDenied, "Windows doesn't let your account change this"))
}
fn clear(key: &str, name: &str) {
    let (k, n) = (wide(key), wide(name));
    let e = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr())) };
    debug_assert!(e.is_ok() || e == ERROR_FILE_NOT_FOUND);
}

fn me() -> Result<String> {
    Ok(format!("\"{}\"", std::env::current_exe()?.display()))
}

pub fn get() -> bool {
    ["Directory", "Drive"].iter().all(|k| read(&format!(r"{CLASSES}\{k}\shell"), "").as_deref() == Some(VERB))
}

pub fn set(on: bool) -> Result<()> {
    let exe = me()?;
    for k in ["Directory", "Drive"] {
        let shell = format!(r"{CLASSES}\{k}\shell");
        if on {
            write(&format!(r"{shell}\{VERB}"), "", "Open in Zima Files")?;
            write(&format!(r"{shell}\{VERB}"), "Icon", &exe)?;
            write(&format!(r"{shell}\{VERB}\command"), "", &format!("{exe} \"%1\""))?;
            write(&shell, "", VERB)?;
        } else if read(&shell, "").as_deref() == Some(VERB) {
            clear(&shell, "");
        }
    }
    let command = format!(r"{NEW_WINDOW}\shell\opennewwindow\command");
    if on {
        write(&command, "", &exe)?;
        // Empty on purpose: it switches off Explorer's own handler for this key.
        write(&command, "DelegateExecute", "")?;
    } else if read(&command, "").as_deref() == Some(&exe) {
        let k = wide(NEW_WINDOW);
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr())) };
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}
