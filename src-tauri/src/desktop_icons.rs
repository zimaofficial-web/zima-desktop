//! Desktop cleanup (Windows): tidy the icons on the wallpaper, and hide / show them for a clean look.
//! Both use the shell's own desktop window — the `SysListView32` that Explorer draws the icons in, under
//! `SHELLDLL_DefView` (itself under Progman, or under a WorkerW on some setups). Nothing here moves or
//! deletes a file; it only arranges the view and toggles its visibility, exactly like the desktop's own
//! right-click menu. Not offered on macOS and Linux.
//! What Zima changed is noted in its data folder, so uninstalling puts it back (`restore_after_zima`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use tauri::AppHandle;

/// Snap every desktop icon to the grid, so a scattered, overlapping desktop lines up neatly.
#[tauri::command]
pub async fn tidy_desktop(_app: AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(|| {
            crate::win32::aside::finish(); // turned to the side, they can't be arranged
            tidy()
        })
        .await.map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        Err("only on Windows".into())
    }
}

/// Whether the desktop icons are currently shown.
#[tauri::command]
pub fn desktop_icons_visible(_app: AppHandle) -> bool {
    #[cfg(windows)]
    {
        win::desktop_listview().map(win::is_visible).unwrap_or(true)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Show or hide all desktop icons. Returns whether they are shown afterwards.
#[tauri::command]
pub fn set_desktop_icons(_app: AppHandle, show: bool) -> Result<bool, String> {
    #[cfg(windows)]
    {
        crate::win32::aside::finish();
        set_icons(show)
    }
    #[cfg(not(windows))]
    {
        let _ = show;
        Err("only on Windows".into())
    }
}

type Spot = (i32, i32);
/// Each icon Zima moved: where the user had it, and where the tidy-up put it.
type Moved = BTreeMap<String, (Spot, Spot)>;

fn moved_file() -> PathBuf {
    crate::storage::db::data_dir().join("desktop_moved.json")
}

/// Present while the icons are hidden by Zima (not by the user, through Windows' own menu).
fn hidden_file() -> PathBuf {
    crate::storage::db::data_dir().join("desktop_hidden")
}

/// The same place, give or take: Windows spreads the rows again when the taskbar comes back.
fn near(a: Spot, b: Spot) -> bool {
    (a.0 - b.0).abs() <= 36 && (a.1 - b.1).abs() <= 48
}

/// Adds one tidy-up to what is already noted. An icon still where an earlier tidy-up left it keeps its first spot.
#[cfg_attr(not(windows), allow(dead_code))]
fn note(mut moved: Moved, before: &[(String, i32, i32)], after: &[(String, i32, i32)]) -> Moved {
    for (name, x, y) in after {
        let Some(old) = before.iter().find(|b| b.0 == *name).map(|b| (b.1, b.2)) else { continue };
        let first = moved.get(name).filter(|(_, put)| near(*put, old)).map_or(old, |(first, _)| *first);
        if first == (*x, *y) {
            moved.remove(name);
        } else {
            moved.insert(name.clone(), (first, (*x, *y)));
        }
    }
    moved
}

/// The icons to move back: only those still where Zima put them. One the user has moved since stays.
#[cfg_attr(not(windows), allow(dead_code))]
fn undo(moved: &Moved, now: &[(String, i32, i32)]) -> Vec<(String, i32, i32)> {
    now.iter().filter_map(|(name, x, y)| moved.get(name).filter(|(_, put)| near(*put, (*x, *y))).map(|(first, _)| (name.clone(), first.0, first.1))).collect()
}

#[cfg(windows)]
fn read_moved() -> Moved {
    std::fs::read_to_string(moved_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

#[cfg(windows)]
pub(crate) use win::{desktop_listview, desktop_window, whole_desktop};

#[cfg(windows)]
pub(crate) fn tidy() -> Result<(), String> {
    use crate::win32::desktop_icons::named_positions;
    let list = win::desktop_listview().ok_or("the Windows desktop could not be found")?;
    crate::win32::desktop_icons::settled();
    let before = named_positions();
    win::arrange_to_grid(list);
    std::thread::sleep(std::time::Duration::from_millis(400));
    if let (Some(before), Some(after)) = (before, named_positions()) {
        if let Ok(json) = serde_json::to_string(&note(read_moved(), &before, &after)) {
            let _ = std::fs::write(moved_file(), json);
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn set_icons(show: bool) -> Result<bool, String> {
    let was = win::desktop_listview().map(win::is_visible);
    let shown = win::set_icons(show).ok_or("the Windows desktop could not be found")?;
    if show {
        let _ = std::fs::remove_file(hidden_file());
    } else if was == Some(true) {
        let _ = std::fs::write(hidden_file(), "");
    }
    Ok(shown)
}

/// Uninstall: icons Zima hid are shown again, and those its tidy-up moved go back to where they were.
pub fn restore_after_zima() {
    #[cfg(windows)]
    {
        crate::win32::aside::repair_icons();
        if hidden_file().exists() {
            let _ = set_icons(true);
        }
        let moved = read_moved();
        let aside = crate::storage::db::data_dir().join("desktop_aside.json").exists();
        if aside || !moved.is_empty() {
            // The taskbar is just back: Explorer re-flows the icons for a moment.
            std::thread::sleep(std::time::Duration::from_millis(1200));
            crate::win32::desktop_icons::settled();
        }
        if aside {
            crate::desktop_room::all_back();
        }
        if !moved.is_empty() {
            if let Some(now) = crate::win32::desktop_icons::named_positions() {
                crate::win32::desktop_icons::place(undo(&moved, &now));
            }
        }
    }
    let _ = std::fs::remove_file(moved_file());
    let _ = std::fs::remove_file(hidden_file());
}

#[cfg(test)]
mod tests {
    use super::{Moved, note, undo};

    fn at(name: &str, x: i32, y: i32) -> (String, i32, i32) {
        (name.into(), x, y)
    }

    #[test]
    fn a_tidy_up_is_undone_except_for_what_the_user_moved_since() {
        let first = note(Moved::new(), &[at("a", 13, 7), at("b", 90, 40), at("c", 0, 0)], &[at("a", 0, 0), at("b", 80, 0), at("c", 0, 0)]);
        assert_eq!(first.len(), 2, "an icon that didn't move is not noted");
        // A second tidy-up: « a » is where the first left it, « b » had been moved by the user.
        let second = note(first, &[at("a", 0, 0), at("b", 300, 310)], &[at("a", 0, 100), at("b", 300, 300)]);
        assert_eq!(undo(&second, &[at("a", 0, 100), at("b", 300, 300)]), [at("a", 13, 7), at("b", 300, 310)]);
        assert_eq!(undo(&second, &[at("a", 500, 500), at("new", 0, 100)]), []);
        assert_eq!(undo(&second, &[at("a", 0, 128)]), [at("a", 13, 7)], "the rows were spread again: still the same place");
    }
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, FindWindowExW, FindWindowW, GA_ROOT, GetAncestor, IsWindowVisible, SendMessageW, WM_COMMAND};
    use windows::core::{BOOL, w};

    // Desktop ListView "Arrange" message and flag, and the shell verb that toggles icon visibility.
    const LVM_FIRST: u32 = 0x1000;
    const LVM_ARRANGE: u32 = LVM_FIRST + 22;
    const LVA_SNAPTOGRID: usize = 0x0005;
    /// `SHELLDLL_DefView`'s "Show desktop icons" command (right-click › View › Show desktop icons).
    const IDM_TOGGLE_DESKTOP_ICONS: usize = 0x7402;

    /// `SHELLDLL_DefView` (the shell view that hosts the desktop icons), wherever Explorer put it.
    fn desktop_defview() -> Option<HWND> {
        unsafe {
            if let Ok(progman) = FindWindowW(w!("Progman"), None) {
                if let Ok(view) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None) {
                    return Some(view);
                }
            }
            // Pre-24H2 and some shells: SHELLDLL_DefView hangs off a top-level WorkerW.
            unsafe extern "system" fn find(top: HWND, lparam: LPARAM) -> BOOL {
                unsafe {
                    if let Ok(view) = FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None) {
                        *(lparam.0 as *mut Option<HWND>) = Some(view);
                        return BOOL(0);
                    }
                }
                BOOL(1)
            }
            let mut view: Option<HWND> = None;
            let _ = EnumWindows(Some(find), LPARAM(&mut view as *mut Option<HWND> as isize));
            view
        }
    }

    /// The top-level window that draws the desktop and its icons.
    pub fn desktop_window() -> Option<HWND> {
        let root = unsafe { GetAncestor(desktop_defview()?, GA_ROOT) };
        (!root.is_invalid()).then_some(root)
    }

    /// The `SysListView32` inside `SHELLDLL_DefView` that actually holds the icons.
    pub fn desktop_listview() -> Option<HWND> {
        let view = desktop_defview()?;
        unsafe { FindWindowExW(Some(view), None, w!("SysListView32"), None).ok() }
    }

    /// Every screen together, in screen px.
    pub fn whole_desktop() -> (i32, i32, i32, i32) {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};
        let (x, y, w, h) = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
        (x, y, x + w, y + h)
    }

    pub fn is_visible(hwnd: HWND) -> bool {
        unsafe { IsWindowVisible(hwnd).as_bool() }
    }

    pub fn arrange_to_grid(listview: HWND) {
        unsafe {
            SendMessageW(listview, LVM_ARRANGE, Some(WPARAM(LVA_SNAPTOGRID)), Some(LPARAM(0)));
        }
    }

    /// Toggle the icons to match `show`; returns whether they end up shown.
    pub fn set_icons(show: bool) -> Option<bool> {
        let listview = desktop_listview()?;
        let defview = desktop_defview()?;
        if is_visible(listview) != show {
            unsafe {
                SendMessageW(defview, WM_COMMAND, Some(WPARAM(IDM_TOGGLE_DESKTOP_ICONS)), Some(LPARAM(0)));
            }
        }
        Some(show)
    }
}
