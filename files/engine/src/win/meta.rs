//! Everything about one item: the Properties window.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use serde::Serialize;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::SystemServices::{ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE};

use crate::error::{Error, Result};
use crate::job::{Ctl, Outcome, with_retry};
use crate::sys::{self, FileKind};
use crate::{guard, kinds, mounts, paths};

/// Rows don't show an owner on Windows: finding it takes several calls per file.
pub fn user_name(_: u32) -> String {
    String::new()
}

pub fn may_run(name: &[u8], _: u32) -> bool {
    kinds::family(name) == kinds::Family::Program
}

/// `Read-only, hidden`
pub fn mode_text(_: FileKind, a: u32) -> String {
    let mut v: Vec<&str> = [(FILE_ATTRIBUTE_READONLY, "read-only"), (FILE_ATTRIBUTE_HIDDEN, "hidden"), (FILE_ATTRIBUTE_SYSTEM, "system"), (FILE_ATTRIBUTE_COMPRESSED, "compressed"), (FILE_ATTRIBUTE_ENCRYPTED, "encrypted")].iter().filter(|(b, _)| a & b != 0).map(|(_, t)| *t).collect();
    if a & FILE_ATTRIBUTE_OFFLINE != 0 {
        v.push("online only");
    }
    let mut s = v.join(", ");
    if let Some(c) = s.get_mut(..1) {
        c.make_ascii_uppercase();
    }
    s
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    pub who: String,
    pub what: String,
    pub allow: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Properties {
    pub path: String,
    pub name: String,
    pub folder_path: String,
    pub kind: FileKind,
    pub family: kinds::Family,
    pub ext: String,
    pub size: u64,
    pub disk: u64,
    pub modified: i64,
    pub accessed: i64,
    pub created: Option<i64>,
    pub mode: u32,
    pub mode_text: String,
    pub owner: String,
    pub group: String,
    pub inode: u64,
    pub links: u64,
    pub target: Option<String>,
    pub broken: bool,
    pub file_system: String,
    pub drive: String,
    pub can_chmod: bool,
    pub groups: Vec<(u32, String)>,
    pub group_id: u32,
    pub access_list: bool,
    pub protected: bool,
    /// Who may do what, in Windows' order.
    pub access: Vec<Access>,
    /// It came from the internet, and Windows remembers.
    pub downloaded: bool,
}

fn name_of(sid: PSID) -> String {
    let (mut name, mut domain) = ([0u16; 257], [0u16; 257]);
    let (mut n, mut d, mut kind) = (257, 257, 0);
    if unsafe { LookupAccountSidW(null(), sid, name.as_mut_ptr(), &mut n, domain.as_mut_ptr(), &mut d, &mut kind) } != 0 {
        return String::from_utf16_lossy(&name[..n as usize]);
    }
    let mut p = null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut p) } == 0 {
        return "Unknown account".into();
    }
    unsafe {
        let len = (0..).take_while(|i| *p.add(*i) != 0).count();
        let s = OsString::from_wide(std::slice::from_raw_parts(p, len)).to_string_lossy().into_owned();
        LocalFree(p.cast());
        s
    }
}

fn what(mask: u32) -> &'static str {
    const MODIFY: u32 = 0x0001_0116;
    match mask {
        m if m & FILE_ALL_ACCESS == FILE_ALL_ACCESS || m & 0x1000_0000 != 0 => "Everything",
        m if m & MODIFY == MODIFY => "Read, change and delete",
        m if m & FILE_WRITE_DATA != 0 || m & 0x4000_0000 != 0 => "Read and write",
        m if m & FILE_READ_DATA != 0 || m & 0x8000_0000 != 0 => "Read",
        _ => "Special",
    }
}

/// (owner, who may do what). Empty where Windows doesn't tell this account.
fn security(path: &Path) -> (String, Vec<Access>) {
    let Ok(w) = sys::wide(path) else { return Default::default() };
    let (mut owner, mut acl, mut all): (PSID, *mut ACL, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut(), null_mut());
    if unsafe { GetNamedSecurityInfoW(w.as_ptr(), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION, &mut owner, null_mut(), &mut acl, null_mut(), &mut all) } != 0 {
        return Default::default();
    }
    let mut list: Vec<Access> = Vec::new();
    let who = if owner.is_null() { String::new() } else { name_of(owner) };
    if acl.is_null() {
        // No list at all means no limits.
        list.push(Access { who: "Everyone".into(), what: "Everything".into(), allow: true });
    } else {
        for i in 0..unsafe { (*acl).AceCount } as u32 {
            let mut ace = null_mut();
            if unsafe { GetAce(acl, i, &mut ace) } == 0 {
                break;
            }
            let h = unsafe { &*ace.cast::<ACE_HEADER>() };
            let allow = h.AceType as u32 == ACCESS_ALLOWED_ACE_TYPE;
            // Entries only for things inside the folder say nothing about the folder itself.
            if !allow && h.AceType as u32 != ACCESS_DENIED_ACE_TYPE || h.AceFlags as u32 & INHERIT_ONLY_ACE != 0 {
                continue;
            }
            let a = unsafe { &*ace.cast::<ACCESS_ALLOWED_ACE>() };
            let e = Access { who: name_of((&raw const a.SidStart).cast_mut().cast()), what: what(a.Mask).into(), allow };
            if !list.iter().any(|x| x.who == e.who && x.what == e.what && x.allow == e.allow) {
                list.push(e);
            }
        }
    }
    unsafe { LocalFree(all) };
    (who, list)
}

pub fn properties(path: &Path) -> Result<Properties> {
    let m = sys::lstat(path)?;
    let name = path.file_name().map(paths::bytes).unwrap_or_default();
    let link = m.kind == FileKind::Link;
    let mount = mounts::holding(path.parent().unwrap_or(path));
    let (owner, access) = security(path);
    Ok(Properties {
        name: path.file_name().map(paths::display_os).unwrap_or_else(|| path.to_string_lossy().trim_end_matches('\\').to_string()),
        folder_path: path.parent().map(paths::display).unwrap_or_default(),
        path: paths::encode(path),
        kind: m.kind,
        family: kinds::family(name),
        ext: kinds::extension(name),
        size: m.size,
        disk: m.disk,
        modified: m.mtime,
        accessed: m.atime,
        created: sys::created(path),
        mode: m.mode,
        mode_text: mode_text(m.kind, m.mode),
        owner,
        group: String::new(),
        inode: m.ino,
        links: m.links.max(1),
        target: link.then(|| sys::readlink(path).ok()).flatten().map(|t| paths::display_os(&t)),
        broken: link && sys::stat(path).is_err(),
        file_system: mount.as_ref().map(|m| m.fs.clone()).unwrap_or_default(),
        drive: mount.map(|m| m.source).unwrap_or_default(),
        can_chmod: !link,
        groups: Vec::new(),
        group_id: 0,
        access_list: true,
        protected: guard::verdict(path) != guard::Verdict::Free,
        access,
        downloaded: !link && !m.is_dir() && sys::origin_mark(path).is_some(),
    })
}

/// The marks a person may set here. Who may open a file is changed in Windows' own Security page.
const SETTABLE: u32 = FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN;

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModeChange {
    /// Attributes to switch on and off: 1 read-only, 2 hidden.
    pub set: u32,
    pub clear: u32,
    /// Also everything inside. "Read-only" then only touches files: on a folder it means something else.
    pub recursive: bool,
    pub group: Option<u32>,
}

pub fn change_mode(ctl: &Ctl, list: &[PathBuf], c: ModeChange, confirmed: bool) -> Result<Outcome> {
    if (c.set | c.clear) & !SETTABLE != 0 || c.group.is_some() {
        return Err(Error::invalid("Only “read-only” and “hidden” can be changed here"));
    }
    let mut out = Outcome::default();
    for p in list {
        guard::check(p, confirmed)?;
        change_one(ctl, p, c, &mut out)?;
        out.touched.push(paths::encode(p.parent().unwrap_or(p)));
    }
    Ok(out)
}

fn change_one(ctl: &Ctl, path: &Path, c: ModeChange, out: &mut Outcome) -> Result<()> {
    ctl.check()?;
    ctl.now(path);
    let r = with_retry(ctl, path, out, |_| {
        // Held while its content is changed, so it can't become a link to somewhere else.
        let m = sys::lstat(path)?;
        if m.kind == FileKind::Link {
            return Ok(None);
        }
        let folder = m.is_dir().then(|| sys::parent_of(path).and_then(|(d, n)| sys::open_dir_at(&d, &n).map_err(|e| Error::from(e).at(path)))).transpose()?;
        let only_files = if m.is_dir() { FILE_ATTRIBUTE_READONLY } else { 0 };
        let keep = m.mode & (FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_ARCHIVE | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED | FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_TEMPORARY);
        let new = (keep | c.set & !only_files) & !(c.clear & !only_files);
        if new != keep {
            sys::set_attributes(path, new).map_err(|e| Error::from(e).at(path))?;
        }
        ctl.add_item();
        Ok(folder)
    })?;
    if let (true, Some(Some(d))) = (c.recursive, r) {
        for (n, _) in sys::names(&d).map_err(|e| Error::from(e).at(path))? {
            change_one(ctl, &path.join(&n), c, out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marks_owner_and_access() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("d");
        std::fs::create_dir(&d).unwrap();
        std::fs::write(d.join("a.txt"), "x").unwrap();
        let p = properties(&d.join("a.txt")).unwrap();
        assert!(!p.owner.is_empty() && !p.access.is_empty() && p.size == 1 && p.created.is_some() && !p.downloaded, "{p:?}");
        change_mode(&Ctl::default(), &[d.clone()], ModeChange { set: 3, clear: 0, recursive: true, group: None }, false).unwrap();
        assert_eq!(properties(&d.join("a.txt")).unwrap().mode_text, "Read-only, hidden");
        assert_eq!(properties(&d).unwrap().mode_text, "Hidden");
        change_mode(&Ctl::default(), &[d.clone()], ModeChange { set: 0, clear: 3, recursive: true, group: None }, false).unwrap();
        assert_eq!(properties(&d.join("a.txt")).unwrap().mode_text, "");
        assert!(change_mode(&Ctl::default(), &[d], ModeChange { set: 4, clear: 0, recursive: false, group: None }, false).is_err());
    }
}
