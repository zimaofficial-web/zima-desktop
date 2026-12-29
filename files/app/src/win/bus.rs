//! One running copy per person: a second start hands its folders over and ends.

use tauri::AppHandle;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA};

use super::helper;
use crate::cmd::Start;

pub const OPEN: usize = 0x5A46_0001;

/// True when a running copy took over. One that runs as administrator (or the other way round) can't be reached;
/// then this copy simply opens its own window.
pub fn hand_over(starts: &[Start]) -> bool {
    let Ok(w) = (unsafe { FindWindowW(helper::CLASS, helper::SERVING) }) else { return false };
    let uris: Vec<String> = if starts.is_empty() { vec![String::new()] } else { starts.iter().map(Start::to_uri).collect() };
    let Ok(data) = serde_json::to_vec(&uris) else { return false };
    send(w, &data)
}

fn send(w: HWND, data: &[u8]) -> bool {
    let c = COPYDATASTRUCT { dwData: OPEN, cbData: data.len() as u32, lpData: data.as_ptr() as *mut _ };
    let mut answer = 0;
    unsafe {
        // The new window may come to the front, as if this copy had opened it.
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        SendMessageTimeoutW(w, WM_COPYDATA, WPARAM(0), LPARAM(&raw const c as isize), SMTO_ABORTIFHUNG, 5000, Some(&mut answer));
    }
    answer == 1
}

pub fn serve(_: &AppHandle) {
    helper::serve();
}
