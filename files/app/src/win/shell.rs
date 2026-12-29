//! Small tools around Windows' shell: items, pictures, icons and Windows' own menu.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, HGDIOBJ, ReleaseDC};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IDataObject, IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, BHID_SFUIObject, CMF_EXPLORE, CMF_NORMAL, CMIC_MASK_PTINVOKE, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, IContextMenu, IContextMenu2, IShellItemArray, IShellItemImageFactory,
    IShellLinkW, SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists, SHParseDisplayName, SIIGBF_BIGGERSIZEOK, SIIGBF_THUMBNAILONLY, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, GetCursorPos, GetIconInfo, HICON, ICONINFO, SW_SHOWNORMAL, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx};
use windows::core::{Interface, PCSTR, PCWSTR, PWSTR};
use zima_files_engine::error::{Error, Kind, Result};
use zima_files_engine::preview;

use super::helper;

/// The texts in a menu command are UTF-16 (`shellapi.h`: SEE_MASK_UNICODE).
const CMIC_MASK_UNICODE: u32 = 0x4000;

pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
/// Takes over a text the shell allocated.
pub fn text(p: PWSTR) -> OsString {
    if p.is_null() {
        return OsString::new();
    }
    unsafe {
        let s = OsString::from_wide(p.as_wide());
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}
pub fn fail(e: windows::core::Error) -> Error {
    let c = e.code().0 as u32;
    match c {
        0x8007_04C7 | 0x8000_4004 => Error::cancelled(),
        c if c >> 16 == 0x8007 => zima_files_engine::sys::Errno::of(c & 0xFFFF).into(),
        _ => Error::new(Kind::Other, format!("Windows reported a problem ({c:#010x})")),
    }
}

/// These files as one thing the shell can act on.
pub fn items(files: &[PathBuf]) -> Result<IShellItemArray> {
    let mut ids: Vec<*const ITEMIDLIST> = Vec::new();
    let r = (|| unsafe {
        for f in files {
            let mut id = std::ptr::null_mut();
            let w = wide(f);
            SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut id, 0, None).map_err(|e| fail(e).at(f))?;
            ids.push(id);
        }
        SHCreateShellItemArrayFromIDLists(&ids).map_err(fail)
    })();
    for i in ids {
        unsafe { CoTaskMemFree(Some(i.cast())) };
    }
    r
}
pub fn data(files: &[PathBuf]) -> Result<IDataObject> {
    unsafe { items(files)?.BindToHandler(None, &BHID_DataObject) }.map_err(fail)
}

/// Where a shortcut leads: (target, what it adds to the command).
pub fn shortcut(path: &Path) -> Option<PathBuf> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL).ok()?;
        let w = wide(path);
        l.cast::<IPersistFile>().ok()?.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
        let mut b = [0u16; 2048];
        // Only what is written in it: looking for a lost target could take minutes.
        l.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
        let n = b.iter().position(|c| *c == 0)?;
        (n > 0).then(|| PathBuf::from(OsString::from_wide(&b[..n])))
    }
}

fn pixels(b: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut i = BITMAP::default();
        if GetObjectW(HGDIOBJ(b.0), size_of::<BITMAP>() as i32, Some((&raw mut i).cast())) == 0 {
            return None;
        }
        let (w, h) = (i.bmWidth, i.bmHeight.abs());
        if w <= 0 || h <= 0 || w > 4096 || h > 4096 {
            return None;
        }
        // Negative height: rows from the top.
        let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let mut v = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(v.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if n == 0 {
            return None;
        }
        let solid = v.chunks_exact(4).all(|p| p[3] == 0);
        for p in v.chunks_exact_mut(4) {
            p.swap(0, 2);
            if solid {
                p[3] = 255;
            } else if p[3] > 0 && p[3] < 255 {
                // The shell hands out colours already multiplied by how solid they are.
                for c in 0..3 {
                    p[c] = (p[c] as u32 * 255 / p[3] as u32).min(255) as u8;
                }
            }
        }
        Some((w as u32, h as u32, v))
    }
}

pub fn icon_png(i: HICON) -> Option<Vec<u8>> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(i, &mut info).ok()?;
        let r = pixels(info.hbmColor);
        let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
        let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        let (w, h, v) = r?;
        preview::png(w, h, &v).ok()
    }
}

/// The picture Windows itself shows for a file (videos, PDFs, documents), or None when it has none of its own.
pub fn thumbnail(path: &Path, size: u32) -> Option<Vec<u8>> {
    let p = path.to_path_buf();
    helper::sta(std::time::Duration::from_secs(20), move || {
        let r = (|| unsafe {
            let w = wide(&p);
            let f: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
            let b = f.GetImage(SIZE { cx: size as i32, cy: size as i32 }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok()?;
            let r = pixels(b);
            let _ = DeleteObject(HGDIOBJ(b.0));
            let (w, h, v) = r?;
            preview::png(w, h, &v).ok()
        })();
        Ok(r)
    })
    .ok()
    .flatten()
}

/// Windows' own menu for these files, with what other programs add to it. The choice runs as if made in Explorer.
pub fn menu(files: Vec<PathBuf>) -> Result<()> {
    let ok = helper::post(move |w: HWND| unsafe {
        let r = (|| -> Result<()> {
            let m: IContextMenu = items(&files)?.BindToHandler(None, &BHID_SFUIObject).map_err(fail)?;
            let popup = CreatePopupMenu().map_err(fail)?;
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            let r = m.QueryContextMenu(popup, 0, 1, 0x7FFF, CMF_NORMAL | CMF_EXPLORE).ok().map_err(fail);
            if r.is_ok() {
                helper::MENU.with(|c| *c.borrow_mut() = m.cast::<IContextMenu2>().ok());
                // Without this the menu would stay open after a click elsewhere.
                let _ = SetForegroundWindow(w);
                let pick = TrackPopupMenuEx(popup, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, w, None).0;
                helper::MENU.with(|c| *c.borrow_mut() = None);
                if pick > 0 {
                    let id = (pick - 1) as usize;
                    let c = CMINVOKECOMMANDINFOEX { cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32, fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE, hwnd: w, lpVerb: PCSTR(id as *const u8), lpVerbW: PCWSTR(id as *const u16), nShow: SW_SHOWNORMAL.0, ptInvoke: at, ..Default::default() };
                    let _ = m.InvokeCommand((&raw const c).cast::<CMINVOKECOMMANDINFO>());
                }
            }
            let _ = DestroyMenu(popup);
            r
        })();
        if let Err(e) = r {
            eprintln!("zima-files: Windows' menu: {}", e.message);
        }
    });
    if ok { Ok(()) } else { Err(Error::new(Kind::Other, "Windows' menu couldn't be opened")) }
}
