//! Desktop cleanup (Windows): tidy the icons on the wallpaper, and hide / show them for a clean look.
//! Both use the shell's own desktop window — the `SysListView32` that Explorer draws the icons in, under
//! `SHELLDLL_DefView` (itself under Progman, or under a WorkerW on some setups). Nothing here moves or
//! deletes a file; it only arranges the view and toggles its visibility, exactly like the desktop's own
//! right-click menu. Not offered on macOS and Linux.

use tauri::AppHandle;

/// Snap every desktop icon to the grid, so a scattered, overlapping desktop lines up neatly.
#[tauri::command]
pub fn tidy_desktop(_app: AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    {
        let view = win::desktop_listview().ok_or("the Windows desktop could not be found")?;
        win::arrange_to_grid(view);
        Ok(())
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
        win::set_icons(show).ok_or_else(|| "the Windows desktop could not be found".to_string())
    }
    #[cfg(not(windows))]
    {
        let _ = show;
        Err("only on Windows".into())
    }
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, FindWindowExW, FindWindowW, IsWindowVisible, SendMessageW, WM_COMMAND};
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

    /// The `SysListView32` inside `SHELLDLL_DefView` that actually holds the icons.
    pub fn desktop_listview() -> Option<HWND> {
        let view = desktop_defview()?;
        unsafe { FindWindowExW(Some(view), None, w!("SysListView32"), None).ok() }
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
