//! Desktop icon positions kept across a taskbar auto-hide change. Hiding or restoring the taskbar resizes the work
//! area, and Explorer then re-flows the desktop icons into the new space (reported: shortcuts shuffled on every
//! Zima start). The positions are read just before the change and written back once Explorer has re-flowed.
//! Through the shell's own desktop view (`IShellWindows` -> `IFolderView`), never Explorer's memory. With « Auto
//! arrange icons » on, Explorer places them itself and nothing is written.

use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};
use windows::Win32::UI::Shell::{
    FWF_AUTOARRANGE, IEnumIDList, IFolderView, IFolderView2, IShellBrowser, IShellFolder, IShellWindows, ILGetSize, SHGDN_FORPARSING, SID_STopLevelBrowser, StrRetToStrW, SVGIO_ALLVIEW, SVSI_POSITIONITEM, SWC_DESKTOP,
    SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::core::{Interface, PWSTR};

/// Each desktop item (its ID list, copied) and where it sat.
pub struct Layout {
    items: Vec<(Vec<u8>, POINT)>,
    _pending: Pending,
}

/// Layouts read and still to be written back, and how many were read since the start.
static PENDING: AtomicUsize = AtomicUsize::new(0);
static READ: AtomicUsize = AtomicUsize::new(0);

struct Pending;

impl Pending {
    fn new() -> Self {
        PENDING.fetch_add(1, Ordering::SeqCst);
        READ.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        PENDING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Waits until no layout is about to be written back: that takes three seconds after the taskbar goes or comes, and any
/// icon moved meanwhile was pulled back to its old place. Tells how many layouts were read so far: another number later
/// means that one was read in between.
pub fn settled() -> usize {
    let start = std::time::Instant::now();
    while PENDING.load(Ordering::SeqCst) > 0 && start.elapsed() < std::time::Duration::from_secs(10) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    READ.load(Ordering::SeqCst)
}

/// Runs `f` on a fresh STA thread with the desktop's folder view (COM objects never cross threads).
fn on_desktop<T: Send + 'static>(f: impl FnOnce(&IFolderView) -> Option<T> + Send + 'static) -> Option<T> {
    std::thread::Builder::new()
        .name("zima-desktop-icons".into())
        .spawn(move || unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return None;
            }
            let view = (|| {
                let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()?;
                let (loc, root) = (VARIANT::from(0i32), VARIANT::default()); // CSIDL_DESKTOP
                let mut hwnd = 0i32;
                let provider: IServiceProvider = windows.FindWindowSW(&loc, &root, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH).ok()?.cast().ok()?;
                let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser).ok()?;
                browser.QueryActiveShellView().ok()?.cast::<IFolderView>().ok()
            })();
            let out = view.and_then(|v| f(&v));
            CoUninitialize();
            out
        })
        .ok()?
        .join()
        .ok()
        .flatten()
}

/// S_OK = auto-arrange on. Raw HRESULT: the wrapper also counts S_FALSE (off) as success.
unsafe fn auto_arranged(view: &IFolderView) -> bool {
    unsafe { (Interface::vtable(view).GetAutoArrange)(view.as_raw()) == windows::Win32::Foundation::S_OK }
}

/// Reads every desktop icon's position; `None` when auto-arrange is on or the desktop view is unreachable.
pub fn snapshot() -> Option<Layout> {
    let pending = Pending::new();
    let items = on_desktop(|view| unsafe {
        if auto_arranged(view) {
            return None; // Explorer owns the positions
        }
        let list: IEnumIDList = view.Items(SVGIO_ALLVIEW).ok()?;
        let mut items = Vec::new();
        loop {
            let mut one = [std::ptr::null_mut::<ITEMIDLIST>()];
            let mut fetched = 0u32;
            if list.Next(&mut one, Some(&mut fetched)).is_err() || fetched == 0 || items.len() >= 10_000 {
                break;
            }
            let pidl = one[0];
            let size = ILGetSize(Some(pidl)) as usize;
            if let (Ok(point), true) = (view.GetItemPosition(pidl), size >= 2) {
                items.push((std::slice::from_raw_parts(pidl as *const u8, size).to_vec(), point));
            }
            CoTaskMemFree(Some(pidl as _));
        }
        (!items.is_empty()).then_some(items)
    })?;
    Some(Layout { items, _pending: pending })
}

/// Every desktop icon's name (its full path, or the shell's id for This PC and the like) and position. By name, not ID
/// list: an ID list also holds the item's size and date, so it no longer matches once the file has changed.
pub fn named_positions() -> Option<Vec<(String, i32, i32)>> {
    on_desktop(|view| unsafe {
        if auto_arranged(view) {
            return None;
        }
        let mut out = Vec::new();
        each_named(view, |name, pidl| {
            if let Ok(p) = view.GetItemPosition(pidl) {
                out.push((name, p.x, p.y));
            }
        });
        Some(out)
    })
}

/// Moves the named icons there; names no longer on the desktop are skipped.
pub fn place(positions: Vec<(String, i32, i32)>) {
    on_desktop(move |view| unsafe {
        if auto_arranged(view) {
            return None;
        }
        each_named(view, |name, pidl| {
            if let Some((_, x, y)) = positions.iter().find(|(n, _, _)| *n == name) {
                let _ = view.SelectAndPositionItems(1, &pidl, Some(&POINT { x: *x, y: *y }), SVSI_POSITIONITEM.0 as u32);
            }
        });
        Some(())
    });
}

/// One pass over the desktop icons: `plan` gets their names and places, the size of one place, and whether Windows
/// arranges them itself. It answers with the moves, whether Windows should from now on, and what to hand back, which
/// `landed` completes with the places the icons really got: Windows puts them on its own grid.
pub fn rearrange<T: Send + 'static>(
    plan: impl FnOnce(&[(String, i32, i32)], (i32, i32), bool) -> Option<(Vec<(String, i32, i32)>, bool, T)> + Send + 'static,
    landed: impl FnOnce(&mut T, &[(String, i32, i32)]) + Send + 'static,
) -> Option<T> {
    on_desktop(move |view| unsafe {
        let auto = auto_arranged(view);
        let mut cell = POINT::default();
        view.GetSpacing(&mut cell).ok()?;
        let places = || {
            let mut now = Vec::new();
            each_named(view, |name, pidl| {
                if let Ok(p) = view.GetItemPosition(pidl) {
                    now.push((name, p.x, p.y));
                }
            });
            now
        };
        let (moves, auto_after, mut out) = plan(&places(), (cell.x, cell.y), auto)?;
        let set_auto = |on: bool| view.cast::<IFolderView2>().ok()?.SetCurrentFolderFlags(FWF_AUTOARRANGE.0 as u32, if on { FWF_AUTOARRANGE.0 as u32 } else { 0 }).ok();
        if auto && !auto_after {
            set_auto(false)?;
        }
        // Twice: a place another icon of the list still held the first time is free by then.
        for _ in 0..if moves.is_empty() { 0 } else { 2 } {
            each_named(view, |name, pidl| {
                if let Some((_, x, y)) = moves.iter().find(|(n, _, _)| *n == name) {
                    let _ = view.SelectAndPositionItems(1, &pidl, Some(&POINT { x: *x, y: *y }), SVSI_POSITIONITEM.0 as u32);
                }
            });
        }
        if !moves.is_empty() {
            landed(&mut out, &places());
        }
        if auto_after && !auto {
            set_auto(true);
        }
        Some(out)
    })
}

/// `zima --probe-icons`: see `probe_icons` in lib.rs.
#[cfg(debug_assertions)]
pub fn probe(args: &[String]) {
    if let [name, x, y, ..] = args {
        let put = (name.clone(), x.parse().expect("x"), y.parse().expect("y"));
        rearrange(move |_, _, _| Some((vec![put], false, ())), |_, _| ());
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    rearrange(|now, cell, auto| {
        println!("one place is {}x{}, auto-arrange {auto}", cell.0, cell.1);
        now.iter().for_each(|(name, x, y)| println!("ICON {x} {y} {name}"));
        Some((Vec::new(), auto, ()))
    }, |_, _| ());
}

unsafe fn each_named(view: &IFolderView, mut f: impl FnMut(String, *const ITEMIDLIST)) {
    unsafe {
        let (Ok(folder), Ok(list)) = (view.GetFolder::<IShellFolder>(), view.Items::<IEnumIDList>(SVGIO_ALLVIEW)) else { return };
        for _ in 0..10_000 {
            let mut one = [std::ptr::null_mut::<ITEMIDLIST>()];
            let mut fetched = 0u32;
            if list.Next(&mut one, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let pidl = one[0] as *const ITEMIDLIST;
            let mut raw = STRRET::default();
            let mut text = PWSTR::null();
            if folder.GetDisplayNameOf(pidl, SHGDN_FORPARSING, &mut raw).is_ok() && StrRetToStrW(&mut raw, Some(pidl), &mut text).is_ok() {
                let name = text.to_string().unwrap_or_default();
                CoTaskMemFree(Some(text.0 as _));
                f(name, pidl);
            }
            CoTaskMemFree(Some(pidl as _));
        }
    }
}

impl Layout {
    #[cfg(test)]
    pub fn positions(&self) -> Vec<(i32, i32)> {
        self.items.iter().map(|(_, p)| (p.x, p.y)).collect()
    }

    /// Puts every icon back where it was (items removed meanwhile are skipped by the shell), unless auto-arrange came on.
    pub fn reapply(&self) {
        let items: Vec<(Vec<u8>, POINT)> = self.items.clone();
        on_desktop(move |view| unsafe {
            if auto_arranged(view) {
                return Some(());
            }
            for (pidl, point) in &items {
                let p = pidl.as_ptr() as *const ITEMIDLIST;
                let _ = view.SelectAndPositionItems(1, &p, Some(point), SVSI_POSITIONITEM.0 as u32);
            }
            Some(())
        });
    }

    /// Explorer re-flows a moment after the work area changes, sometimes twice: write back after each `delays_ms`.
    pub fn settle(&self, delays_ms: &[u64]) {
        for &ms in delays_ms {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            self.reapply();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live round trip on this PC's desktop: positions read, written back unchanged, read again (moves nothing).
    #[test]
    #[ignore]
    fn the_desktop_layout_round_trips() {
        let before = snapshot().expect("desktop icons readable (auto-arrange off)");
        before.reapply();
        let after = snapshot().expect("readable again");
        let pts = |l: &Layout| l.items.iter().map(|(_, p)| (p.x, p.y)).collect::<Vec<_>>();
        assert_eq!(pts(&before), pts(&after));
        println!("{} icons kept", before.items.len());
    }
}
