//! Drives, as Windows lists them, and the shared folder a network path lies in.

use std::os::windows::io::AsRawHandle;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use serde::Serialize;
use windows_sys::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::*;
use windows_sys::Win32::System::SystemServices::FILE_READ_ONLY_VOLUME;
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_CDROM, DRIVE_NO_ROOT_DIR, DRIVE_REMOTE, DRIVE_REMOVABLE, DRIVE_UNKNOWN};

use crate::{paths, sys};

#[derive(Debug, Clone)]
pub struct Mount {
    /// `C:\` or `\\server\share\`.
    pub point: PathBuf,
    pub fs: String,
    pub source: String,
    pub read_only: bool,
    pub network: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub path: String,
    pub name: String,
    pub fs: String,
    pub source: String,
    pub read_only: bool,
    pub network: bool,
    pub removable: bool,
    /// None: the drive didn't answer in time (a network location that is away).
    pub total: Option<u64>,
    pub free: Option<u64>,
}

fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn text(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}

/// No “there is no disk in the drive” boxes from Windows on this thread.
fn quiet() {
    unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, std::ptr::null_mut()) };
}

/// The top of the drive or shared folder `path` is on.
fn top(path: &Path) -> Option<PathBuf> {
    let mut c = path.components();
    match c.next()? {
        Component::Prefix(p) => Some(Path::new(p.as_os_str()).join(r"\")),
        _ => None,
    }
}

/// (name given to the drive, file system, read-only)
fn about(root: &Path) -> Option<(String, String, bool)> {
    let (mut name, mut fs, mut flags) = ([0u16; 261], [0u16; 261], 0);
    let ok = unsafe { GetVolumeInformationW(wide(root).as_ptr(), name.as_mut_ptr(), 261, std::ptr::null_mut(), std::ptr::null_mut(), &mut flags, fs.as_mut_ptr(), 261) };
    (ok != 0).then(|| (text(&name), text(&fs), flags & FILE_READ_ONLY_VOLUME != 0))
}

pub fn drive_type(root: &Path) -> u32 {
    unsafe { GetDriveTypeW(wide(root).as_ptr()) }
}

/// The drive or shared folder `path` lives on.
pub fn holding(path: &Path) -> Option<Mount> {
    let real = paths::real(path).unwrap_or_else(|_| path.to_path_buf());
    let point = top(&real)?;
    let network = real.as_os_str().to_string_lossy().starts_with(r"\\") || drive_type(&point) == DRIVE_REMOTE;
    // A network place that is away would take half a minute to say so.
    let (_, fs, read_only) = if network { Default::default() } else { about(&point).unwrap_or_default() };
    Some(Mount { source: point.to_string_lossy().trim_end_matches('\\').to_string(), point, fs, read_only, network })
}

pub fn roots() -> Vec<PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| mask >> i & 1 == 1).map(|i| PathBuf::from(format!("{}:\\", (b'A' + i) as char))).collect()
}

pub fn points() -> Vec<PathBuf> {
    roots()
}

/// Total and free bytes, or None when the drive doesn't answer within `wait`.
pub fn space(path: &Path, wait: Duration) -> Option<(u64, u64)> {
    let p = path.to_path_buf();
    within(wait, move || {
        let (mut free, mut total) = (0, 0);
        let ok = unsafe { GetDiskFreeSpaceExW(wide(&p).as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
        (ok != 0 && total > 0).then_some((total, free))
    })
    .flatten()
}

fn within<T: Send + 'static>(wait: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        quiet();
        let _ = tx.send(f());
    });
    rx.recv_timeout(wait).ok()
}

/// USB disks call themselves "fixed" like the one inside the computer; how they are connected tells.
fn plugged_in(root: &Path) -> bool {
    let device = PathBuf::from(format!(r"\\.\{}", root.to_string_lossy().trim_end_matches('\\')));
    let Ok(h) = sys::open(&device, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, OPEN_EXISTING, 0) else { return false };
    let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, AdditionalParameters: [0] };
    let mut out = [0u64; 128];
    let mut n = 0;
    let ok = unsafe { DeviceIoControl(h.as_raw_handle(), IOCTL_STORAGE_QUERY_PROPERTY, (&raw const q).cast(), size_of_val(&q) as u32, out.as_mut_ptr().cast(), 1024, &mut n, std::ptr::null_mut()) };
    if ok == 0 || (n as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return false;
    }
    use windows_sys::Win32::Storage::FileSystem::{BusType1394, BusTypeMmc, BusTypeSd, BusTypeUsb};
    let bus = unsafe { (*out.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>()).BusType };
    [BusTypeUsb, BusTypeSd, BusTypeMmc, BusType1394].contains(&bus)
}

/// `Z:` -> `\\server\share`
fn share_of(root: &Path) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut n = b.len() as u32;
    let name = wide(Path::new(root.to_string_lossy().trim_end_matches('\\')));
    (unsafe { WNetGetConnectionW(name.as_ptr(), b.as_mut_ptr(), &mut n) } == 0).then(|| text(&b))
}

fn describe(root: PathBuf) -> Option<Drive> {
    let letter = root.to_string_lossy().trim_end_matches('\\').to_string();
    let kind = drive_type(&root);
    if kind == DRIVE_UNKNOWN || kind == DRIVE_NO_ROOT_DIR {
        return None;
    }
    let network = kind == DRIVE_REMOTE;
    let removable = matches!(kind, DRIVE_REMOVABLE | DRIVE_CDROM) || (!network && plugged_in(&root));
    let r = root.clone();
    let told = within(Duration::from_millis(if network { 800 } else { 4000 }), move || about(&r));
    // An empty card reader or disc drive isn't worth a row; a network drive that is away is.
    if !network && matches!(told, Some(None)) {
        return None;
    }
    let (label, fs, read_only) = told.flatten().unwrap_or_default();
    let share = network.then(|| share_of(&root)).flatten();
    let plain = match kind {
        DRIVE_REMOTE => share.as_deref().and_then(|s| s.rsplit('\\').next()).unwrap_or("Network drive").to_string(),
        DRIVE_CDROM => "Disc".into(),
        _ if removable => "USB drive".into(),
        _ => "Local Disk".into(),
    };
    let space = space(&root, Duration::from_millis(800));
    Some(Drive { path: paths::encode(&root), name: format!("{} ({letter})", if label.is_empty() { plain } else { label }), fs, source: share.unwrap_or(letter), read_only, network, removable, total: space.map(|s| s.0), free: space.map(|s| s.1) })
}

pub fn drives() -> Vec<Drive> {
    std::thread::scope(|s| {
        let jobs: Vec<_> = roots()
            .into_iter()
            .map(|r| {
                s.spawn(move || {
                    quiet();
                    describe(r)
                })
            })
            .collect();
        jobs.into_iter().filter_map(|j| j.join().ok().flatten()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn this_computers_drives() {
        let d = drives();
        let c = d.iter().find(|d| d.path == "C:/").expect("the system drive");
        assert!(c.name.ends_with("(C:)") && !c.network && c.total.is_some_and(|t| t > 0), "{c:?}");
        let m = holding(&paths::home()).unwrap();
        assert!(m.point.parent().is_none() && !m.fs.is_empty() && !m.network, "{m:?}");
        assert_eq!(top(Path::new(r"\\srv\data\x\y")).unwrap(), Path::new(r"\\srv\data\"));
    }
}
