//! The Windows desktop: default apps, clipboard, recent files, drives, shared folders and dragging.

use std::path::{Path, PathBuf};
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::AppHandle;
use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2File, ICoreWebView2WebMessageReceivedEventArgs2};
use webview2_com::WebMessageReceivedEventHandler;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Parent, CM_Request_Device_EjectW, CR_SUCCESS, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, PNP_VETO_TYPE, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HGLOBAL};
use windows::Win32::NetworkManagement::WNet::{CONNECT_INTERACTIVE, CONNECT_UPDATE_PROFILE, NETRESOURCEW, RESOURCETYPE_DISK, WNetAddConnection3W, WNetCancelConnection2W};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{GUID_DEVINTERFACE_CDROM, GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
use windows::Win32::UI::Shell::{
    ASSOC_FILTER_RECOMMENDED, ASSOCF_NONE, ASSOCSTR_EXECUTABLE, AssocIsDangerous, AssocQueryStringW, DROPFILES, DragQueryFileW, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Recent, FOLDERID_Videos, HDROP, IAssocHandler, KF_FLAG_DEFAULT, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO, SEE_MASK_NOASYNC, SHARD_PATHW, SHAddToRecentDocs, SHAssocEnumHandlers, SHDefExtractIconW,
    SHDoDragDrop, SHELLEXECUTEINFOW, SHFILEINFOW, SHGFI_TYPENAME, SHGetFileInfoW, SHGetKnownFolderPath, SHOP_FILEPATH, SHObjectProperties, SHOpenWithDialog, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON, SW_SHOWNORMAL};
use windows::core::{GUID, HRESULT, Interface, PCWSTR, w};
use zima_files_engine::error::{Error, Kind, Result};
use zima_files_engine::sys::{self, Errno};
use zima_files_engine::{kinds, mounts, paths};

use super::helper::{self, sta};
use super::shell::{self, fail, wide};

const SOON: Duration = Duration::from_secs(15);
/// Someone may be reading a question from Windows, or typing a password.
const LONG: Duration = Duration::from_secs(600);

pub fn init(app: &AppHandle) {
    helper::start(app);
}

// ------------------------------------------------------------------------------------------------- applications

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenApp {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub default: bool,
}

pub fn type_name(path: &Path) -> String {
    let (p, mut i) = (wide(path), SHFILEINFOW::default());
    unsafe { SHGetFileInfoW(PCWSTR(p.as_ptr()), Default::default(), Some(&mut i), size_of::<SHFILEINFOW>() as u32, SHGFI_TYPENAME) };
    let n = i.szTypeName.iter().position(|c| *c == 0).unwrap_or(0);
    String::from_utf16_lossy(&i.szTypeName[..n])
}

/// `.pdf`, as Windows files its programs under; None without an ending.
fn dotted(path: &Path) -> Option<Vec<u16>> {
    path.extension().map(|e| {
        let mut d = std::ffi::OsString::from(".");
        d.push(e);
        wide(d)
    })
}

fn default_program(ext: &[u16]) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut n = b.len() as u32;
    unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, PCWSTR(ext.as_ptr()), PCWSTR::null(), Some(windows::core::PWSTR(b.as_mut_ptr())), &mut n) }.ok().ok()?;
    Some(String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1)]).to_lowercase())
}

fn handlers(path: &Path) -> Vec<IAssocHandler> {
    let Some(ext) = dotted(path) else { return vec![] };
    let mut v = Vec::new();
    unsafe {
        let Ok(e) = SHAssocEnumHandlers(PCWSTR(ext.as_ptr()), ASSOC_FILTER_RECOMMENDED) else { return v };
        loop {
            let (mut one, mut n) = ([None], 0);
            if e.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                return v;
            }
            v.extend(one.into_iter().flatten());
        }
    }
}
fn name_of(h: &IAssocHandler) -> String {
    unsafe { h.GetName() }.map(shell::text).unwrap_or_default().to_string_lossy().into_owned()
}

fn icon(h: &IAssocHandler) -> Option<String> {
    let (mut at, mut index) = (windows::core::PWSTR::null(), 0);
    unsafe {
        h.GetIconLocation(&mut at, &mut index).ok()?;
        let file = shell::text(at);
        // Store apps name a resource instead of a file; they go without a picture.
        if file.to_string_lossy().starts_with('@') {
            return None;
        }
        let (w, mut i) = (wide(&file), HICON::default());
        SHDefExtractIconW(PCWSTR(w.as_ptr()), index, 0, Some(&mut i), None, 48).ok().ok()?;
        let png = shell::icon_png(i);
        let _ = DestroyIcon(i);
        Some(format!("data:image/png;base64,{}", base64(&png?)))
    }
}
fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

pub fn apps_for(_: &AppHandle, path: PathBuf) -> Result<Vec<OpenApp>> {
    sta(SOON, move || {
        let default = dotted(&path).and_then(|e| default_program(&e));
        let me = std::env::current_exe().unwrap_or_default().to_string_lossy().to_lowercase();
        let mut v: Vec<OpenApp> = Vec::new();
        for h in handlers(&path) {
            let id = name_of(&h);
            if id.is_empty() || id.to_lowercase() == me || v.iter().any(|x| x.id == id) {
                continue;
            }
            let name = unsafe { h.GetUIName() }.map(shell::text).unwrap_or_default().to_string_lossy().into_owned();
            v.push(OpenApp { default: Some(id.to_lowercase()) == default, icon: icon(&h), name, id });
        }
        v.sort_by_key(|a| !a.default);
        Ok(v)
    })
}

/// Things that are programs, or that make Windows run something.
fn runs(path: &Path) -> bool {
    kinds::family(paths::bytes(path.file_name().unwrap_or_default())) == kinds::Family::Program
        || dotted(path).is_some_and(|e| unsafe { AssocIsDangerous(PCWSTR(e.as_ptr())) }.as_bool())
        || path.extension().is_some_and(|e| ["ps1", "psm1", "msi", "msix", "appx", "msixbundle", "appxbundle", "appinstaller", "jar", "py", "pyw", "scf", "url", "website", "iso", "vhd", "vhdx"].contains(&&*e.to_string_lossy().to_lowercase()))
}
fn is_shortcut(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

/// Does opening this need a yes first? Double-clicking a program is a wish to run it, but one that deserves a look at
/// where it came from; Windows' own SmartScreen still has its say afterwards.
fn needs_a_yes(path: &Path) -> bool {
    if !is_shortcut(path) {
        return runs(path);
    }
    // A person's own shortcuts start at once. One that was downloaded, or lies on a stick or a server, asks.
    let foreign = sys::origin_mark(path).is_some() || mounts::holding(path).is_none_or(|m| m.network) || mounts::drives().iter().any(|d| d.removable && paths::encode(path).starts_with(&d.path));
    foreign && shell::shortcut(path).is_none_or(|t| runs(&t))
}

/// Opens each file as Windows would. The answer is a folder to show here instead, when the file was a shortcut to one.
pub fn open(_: &AppHandle, files: Vec<PathBuf>, confirmed: bool) -> Result<Option<PathBuf>> {
    sta(LONG, move || {
        if let [one] = &files[..]
            && is_shortcut(one)
            && let Some(t) = shell::shortcut(one)
            && sys::stat(&t).is_ok_and(|m| m.is_dir())
        {
            return Ok(Some(t));
        }
        if !confirmed && let Some(f) = files.iter().find(|f| needs_a_yes(f)) {
            let from = if sys::origin_mark(f).is_some() { "It came from the internet. " } else { "" };
            return Err(Error::new(Kind::NeedsConfirmation, format!("This is a program, or something that starts one. {from}Open it only if you trust where it came from")).at(f));
        }
        for f in &files {
            start(f)?;
        }
        Ok(None)
    })
}

fn start(f: &Path) -> Result<()> {
    let (p, dir) = (wide(f), wide(f.parent().unwrap_or(f)));
    let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC, hwnd: helper::window(), lpFile: PCWSTR(p.as_ptr()), lpDirectory: PCWSTR(dir.as_ptr()), nShow: SW_SHOWNORMAL.0, ..Default::default() };
    // Windows explains its own refusals in a box of its own; saying it twice would only confuse.
    unsafe { ShellExecuteExW(&mut i) }.map_err(|_| Error::cancelled())
}

pub fn open_with(_: &AppHandle, files: Vec<PathBuf>, id: String, always: bool) -> Result<()> {
    sta(LONG, move || {
        let Some(first) = files.first() else { return Ok(()) };
        // Only Windows' own window may set what opens a kind of file from now on.
        if id.is_empty() || always {
            let p = wide(first);
            return unsafe { SHOpenWithDialog(None, &OPENASINFO { pcszFile: PCWSTR(p.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION }) }.map_err(fail);
        }
        let h = handlers(first).into_iter().find(|h| name_of(h) == id).ok_or_else(|| Error::new(Kind::NotFound, "That app isn't installed any more"))?;
        unsafe { h.Invoke(&shell::data(&files)?) }.map_err(fail)?;
        remember(&files);
        Ok(())
    })
}

/// Windows' own Properties window, where security, sharing and versions are changed.
pub fn windows_properties(path: PathBuf) -> Result<()> {
    let ok = helper::post(move |w| {
        let p = wide(&path);
        let _ = unsafe { SHObjectProperties(Some(w), SHOP_FILEPATH, PCWSTR(p.as_ptr()), PCWSTR::null()) };
    });
    if ok { Ok(()) } else { Err(Error::new(Kind::Other, "Windows didn't answer")) }
}
pub fn windows_menu(files: Vec<PathBuf>) -> Result<()> {
    shell::menu(files)
}
pub fn thumbnail(path: &Path, size: u32) -> Option<Vec<u8>> {
    shell::thumbnail(path, size)
}

// -------------------------------------------------------------------------------------------- folders and recent

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok().map(|p| PathBuf::from(shell::text(p)))
}

/// The person's own folders, wherever Windows or OneDrive keeps them: (name, path, icon).
pub fn user_dirs() -> Vec<(&'static str, PathBuf, &'static str)> {
    let mut v: Vec<_> = [
        ("Desktop", FOLDERID_Desktop, "desktop"),
        ("Documents", FOLDERID_Documents, "documents"),
        ("Downloads", FOLDERID_Downloads, "downloads"),
        ("Pictures", FOLDERID_Pictures, "pictures"),
        ("Music", FOLDERID_Music, "music"),
        ("Videos", FOLDERID_Videos, "videos"),
    ]
    .iter()
    .filter_map(|(n, id, i)| Some((*n, known(id)?, *i)))
    .collect();
    if let Some(p) = std::env::var_os("OneDrive").map(PathBuf::from) {
        v.push(("OneDrive", p, "folder"));
    }
    v
}

fn remember(files: &[PathBuf]) {
    for f in files.iter().take(20) {
        let p = wide(f);
        unsafe { SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(p.as_ptr().cast())) };
    }
}

pub fn recent(_: &AppHandle) -> Result<Vec<PathBuf>> {
    sta(SOON, || {
        let Some(dir) = known(&FOLDERID_Recent) else { return Ok(vec![]) };
        let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)?.flatten().filter(|e| is_shortcut(&e.path())).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
        v.sort_by_key(|(t, _)| std::cmp::Reverse(*t));
        let mut out: Vec<PathBuf> = Vec::new();
        for (_, l) in v.into_iter().take(300) {
            // A server that is away would take half a minute to say so.
            if let Some(t) = shell::shortcut(&l).filter(|t| !t.as_os_str().to_string_lossy().starts_with(r"\\") && !out.contains(t)) {
                out.push(t);
            }
        }
        Ok(out)
    })
}

/// Folders kept in the sidebar: one address a line, in Zima Files' own settings.
fn bookmark_file() -> PathBuf {
    paths::config_home().join("bookmarks")
}
pub fn bookmarks() -> Vec<(PathBuf, Option<String>)> {
    std::fs::read_to_string(bookmark_file()).unwrap_or_default().lines().filter_map(|l| Some((paths::from_uri(l)?, None))).collect()
}
pub fn set_bookmark(path: &Path, on: bool) -> Result<()> {
    let f = bookmark_file();
    let text = std::fs::read_to_string(&f).unwrap_or_default();
    let mut lines: Vec<&str> = text.lines().filter(|l| paths::from_uri(l).as_deref() != Some(path)).collect();
    let new = paths::file_uri(path);
    if on {
        lines.push(&new);
    }
    let dir = f.parent().expect("has a folder");
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(sys::part_name());
    std::fs::write(&tmp, lines.iter().map(|l| format!("{l}\n")).collect::<String>())?;
    std::fs::rename(&tmp, &f)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------- clipboard

struct Board;
impl Board {
    fn open() -> Result<Board> {
        // Another program may be using it for a moment.
        for _ in 0..25 {
            if unsafe { OpenClipboard(Some(helper::window())) }.is_ok() {
                return Ok(Board);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(Error::new(Kind::Busy, "Another program is using the clipboard. Try again"))
    }
}
impl Drop for Board {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}
fn effect_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }
}

fn put(format: u32, bytes: &[u8]) -> windows::core::Result<()> {
    unsafe {
        let g = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let p = GlobalLock(g);
        if p.is_null() {
            return Err(windows::core::Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
        let _ = GlobalUnlock(g);
        // Windows owns it from here on.
        SetClipboardData(format, Some(HANDLE(g.0))).map(drop)
    }
}

pub fn clip_set(_: &AppHandle, files: Vec<PathBuf>, cut: bool) -> Result<()> {
    let head = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
    let mut b = unsafe { std::slice::from_raw_parts((&raw const head).cast::<u8>(), size_of::<DROPFILES>()) }.to_vec();
    b.extend(files.iter().flat_map(|f| wide(f)).chain([0]).flat_map(u16::to_le_bytes));
    let _open = Board::open()?;
    unsafe { EmptyClipboard() }.map_err(fail)?;
    put(CF_HDROP.0 as u32, &b).map_err(fail)?;
    put(effect_format(), &(if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 }).to_le_bytes()).map_err(fail)
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub paths: Vec<String>,
    pub cut: bool,
}

pub fn clip_get(_: &AppHandle) -> Result<Clip> {
    let _open = Board::open()?;
    let Ok(h) = (unsafe { GetClipboardData(CF_HDROP.0 as u32) }) else { return Ok(Clip::default()) };
    let drop = HDROP(h.0);
    let mut list = Vec::new();
    for i in 0..unsafe { DragQueryFileW(drop, u32::MAX, None) } {
        let mut b = vec![0u16; unsafe { DragQueryFileW(drop, i, None) } as usize + 1];
        let n = unsafe { DragQueryFileW(drop, i, Some(&mut b)) } as usize;
        let p: std::ffi::OsString = std::os::windows::ffi::OsStringExt::from_wide(&b[..n]);
        // The same checks as for any address: no devices, no hidden streams.
        if let Ok(p) = paths::decode(&paths::encode(Path::new(&p))) {
            list.push(paths::encode(&p));
        }
    }
    let effect = unsafe {
        GetClipboardData(effect_format()).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g).cast::<u32>();
            let v = (!p.is_null() && GlobalSize(g) >= 4).then(|| p.read_unaligned());
            let _ = GlobalUnlock(g);
            v
        })
    };
    Ok(Clip { paths: list, cut: effect.is_some_and(|e| e & DROPEFFECT_MOVE.0 != 0 && e & DROPEFFECT_COPY.0 == 0) })
}

// ------------------------------------------------------------------------------------------- drives and network

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    /// `E:`
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub can_eject: bool,
    pub can_unmount: bool,
    pub network: bool,
}

pub fn volumes(_: &AppHandle) -> Result<Vec<Volume>> {
    Ok(mounts::drives().into_iter().filter(|d| d.removable || d.network).map(|d| Volume { id: d.path.trim_end_matches('/').into(), name: d.name, path: Some(d.path), can_eject: d.removable, can_unmount: d.network, network: d.network }).collect())
}

/// Windows gives every drive a letter by itself.
pub fn mount(_: &AppHandle, _: String) -> Result<PathBuf> {
    Err(Error::new(Kind::Unsupported, "Windows opens this drive by itself"))
}

struct Open(HANDLE);
impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
/// The disk's number, asked without any right to read or write it.
fn device_number(path: PCWSTR) -> Option<(u32, u32)> {
    unsafe {
        let h = Open(CreateFileW(path, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?);
        let (mut n, mut got) = (STORAGE_DEVICE_NUMBER::default(), 0);
        DeviceIoControl(h.0, IOCTL_STORAGE_GET_DEVICE_NUMBER, None, 0, Some((&raw mut n).cast()), size_of_val(&n) as u32, Some(&mut got), None).ok()?;
        Some((n.DeviceType, n.DeviceNumber))
    }
}

/// Asks Windows to stop the whole device behind a letter, as the icon by the clock does. Never forced.
fn eject(letter: &str) -> Result<()> {
    let gone = || Error::new(Kind::NotFound, "That drive isn't connected any more");
    let w = wide(format!(r"\\.\{letter}"));
    let want = device_number(PCWSTR(w.as_ptr())).ok_or_else(gone)?;
    let device = [GUID_DEVINTERFACE_DISK, GUID_DEVINTERFACE_CDROM].iter().find_map(|class| unsafe {
        let set = SetupDiGetClassDevsW(Some(class), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE).ok()?;
        let mut found = None;
        for i in 0.. {
            let mut face = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(set, None, class, i, &mut face).is_err() {
                break;
            }
            let mut b = [0u64; 256];
            let detail = b.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let mut info = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiGetDeviceInterfaceDetailW(set, &face, Some(detail), size_of_val(&b) as u32, None, Some(&mut info)).is_ok() && device_number(PCWSTR((&raw const (*detail).DevicePath).cast())) == Some(want) {
                found = Some(info.DevInst);
                break;
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        found
    });
    let disk = device.ok_or_else(gone)?;
    unsafe {
        // The disk's parent is the stick or box one can pull out.
        let mut parent = 0;
        if CM_Get_Parent(&mut parent, disk, 0) != CR_SUCCESS {
            return Err(gone());
        }
        for _ in 0..3 {
            let (mut veto, mut who) = (PNP_VETO_TYPE::default(), [0u16; 260]);
            if CM_Request_Device_EjectW(parent, Some(&mut veto), Some(&mut who), 0) == CR_SUCCESS && who[0] == 0 {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    }
    Err(Error::new(Kind::Busy, "Something is still using this drive. Close it and try again; don't unplug it yet"))
}

pub fn unmount(_: &AppHandle, id: String) -> Result<()> {
    let ok = matches!(id.as_bytes(), [l, b':'] if l.is_ascii_alphabetic());
    let root = PathBuf::from(format!("{id}\\"));
    if !ok || !mounts::roots().contains(&root) {
        return Err(Error::new(Kind::NotFound, "That drive isn't connected any more"));
    }
    if mounts::drives().iter().any(|d| d.network && d.path == format!("{id}/")) {
        let w = wide(&id);
        let e = unsafe { WNetCancelConnection2W(PCWSTR(w.as_ptr()), CONNECT_UPDATE_PROFILE, false) };
        return match e.0 {
            0 => Ok(()),
            2401 | 2404 => Err(Error::new(Kind::Busy, "Something is still using this drive. Close it and try again")),
            c => Err(Errno::of(c).into()),
        };
    }
    eject(&id)
}

/// Opens a shared folder: `\\server\folder` or `smb://server/folder`. When a password is needed Windows asks for it in
/// its own window; Zima Files never sees it.
pub fn connect(_: &AppHandle, uri: String) -> Result<PathBuf> {
    let help = r"Type the address of a shared folder, such as \\server\folder";
    let t = uri.trim().replace('\\', "/");
    let rest = match t.split_once("://") {
        Some((s, r)) if s.eq_ignore_ascii_case("smb") => r,
        Some((s, _)) => return Err(Error::new(Kind::Unsupported, format!("On Windows, Zima Files opens shared folders. {s}:// needs a program made for it"))),
        None => t.trim_start_matches('/'),
    };
    if rest.split('/').next().is_some_and(|h| h.contains('@')) {
        return Err(Error::invalid("Leave the name and password out of the address; Windows asks for them"));
    }
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let (Some(server), Some(share)) = (parts.next(), parts.next()) else { return Err(Error::invalid(help)) };
    let path = paths::decode(&format!("//{rest}"))?;
    let root = format!(r"\\{server}\{share}");
    sta(LONG, move || {
        if sys::view_dir(&path).is_ok() {
            return Ok(path);
        }
        let mut r = wide(&root);
        let n = NETRESOURCEW { dwType: RESOURCETYPE_DISK, lpRemoteName: windows::core::PWSTR(r.as_mut_ptr()), ..Default::default() };
        let e = unsafe { WNetAddConnection3W(Some(helper::window()), &n, PCWSTR::null(), PCWSTR::null(), CONNECT_INTERACTIVE) };
        match e.0 {
            0 | 1219 => sys::view_dir(&path).map(|_| path),
            1223 => Err(Error::cancelled()),
            c => Err(Errno::of(c).into()),
        }
    })
}

#[derive(Debug, serde::Deserialize)]
pub struct Answer {}
/// Windows asks for passwords itself.
pub fn answer(_: &AppHandle, _: Answer) -> Result<()> {
    Ok(())
}

// ----------------------------------------------------------------------------------------------------- dragging

/// Files dropped on each window. The page passes on what fell on it; only here do the files get an address.
static DRAGS: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

pub fn note_drags(w: &tauri::WebviewWindow) {
    let label = w.label().to_string();
    let _ = w.with_webview(move |v| unsafe {
        let Ok(core) = v.controller().CoreWebView2() else { return };
        let mut token = 0;
        let _ = core.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args.and_then(|a| a.cast::<ICoreWebView2WebMessageReceivedEventArgs2>().ok()) else { return Ok(()) };
                let Ok(all) = args.AdditionalObjects() else { return Ok(()) };
                let mut n = 0;
                all.Count(&mut n)?;
                let mut list = Vec::new();
                for i in 0..n {
                    let Ok(f) = all.GetValueAtIndex(i).and_then(|o| o.cast::<ICoreWebView2File>()) else { continue };
                    let mut p = windows::core::PWSTR::null();
                    f.Path(&mut p)?;
                    let p = PathBuf::from(shell::text(p));
                    if let Ok(p) = paths::decode(&paths::encode(&p)) {
                        list.push(paths::encode(&p));
                    }
                }
                if n > 0 {
                    let mut d = DRAGS.lock();
                    d.retain(|(l, _)| *l != label);
                    d.push((label.clone(), list));
                }
                Ok(())
            })),
            &mut token,
        );
    });
}

pub fn take_drag(label: &str) -> Vec<String> {
    // The files take a different way here than the question about them, and may arrive a moment later.
    for _ in 0..60 {
        {
            let mut d = DRAGS.lock();
            if let Some(i) = d.iter().position(|(l, _)| l == label) {
                return d.remove(i).1;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    vec![]
}

/// Drags these files out, to any program. Returns once they are dropped or the drag is given up.
pub fn drag_out(w: &tauri::WebviewWindow, files: Vec<PathBuf>) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    let me = w.clone();
    w.run_on_main_thread(move || {
        let r = (|| {
            let hwnd = me.hwnd().map_err(|e| Error::new(Kind::Other, e.to_string()))?;
            let d = shell::data(&files)?;
            let mut done = DROPEFFECT(0);
            // Whoever receives a move does the moving; nothing is ever deleted here on another program's word.
            let r: HRESULT = match unsafe { SHDoDragDrop(Some(hwnd), &d, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK) } {
                Ok(e) => {
                    done = e;
                    HRESULT(0)
                }
                Err(e) => e.code(),
            };
            let _ = done;
            if r.is_ok() { Ok(()) } else { Err(fail(r.into())) }
        })();
        let _ = tx.send(r);
    })
    .map_err(|e| Error::new(Kind::Other, e.to_string()))?;
    rx.recv().unwrap_or(Ok(()))
}
