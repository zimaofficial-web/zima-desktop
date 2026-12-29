//! File names aren't always text: on Linux they are bytes, on Windows 16-bit units that may not form characters. Paths
//! cross to the interface as strings: real text as it is, anything else as NUL + hex. A real path never contains NUL,
//! so the two can't be confused and every file stays reachable.
//!
//! The interface always sees `/` between names. A Windows path is `C:/Users/ada` or `//server/share/x` there.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

use crate::error::{Error, Result};

/// A name as bytes, and back. On Linux these are the file system's own bytes; on Windows UTF-8, where a half of a
/// 16-bit pair standing alone is written as if it were a character of its own (WTF-8).
pub fn bytes(s: &OsStr) -> &[u8] {
    s.as_encoded_bytes()
}
#[cfg(target_os = "linux")]
pub fn name_from(b: &[u8]) -> OsString {
    std::os::unix::ffi::OsStringExt::from_vec(b.to_vec())
}
#[cfg(windows)]
pub fn name_from(b: &[u8]) -> OsString {
    if let Ok(t) = std::str::from_utf8(b) {
        return t.into();
    }
    let mut w: Vec<u16> = Vec::with_capacity(b.len());
    let mut rest = b;
    while !rest.is_empty() {
        let good = match std::str::from_utf8(rest) {
            Ok(_) => rest.len(),
            Err(e) => e.valid_up_to(),
        };
        w.extend(std::str::from_utf8(&rest[..good]).unwrap_or_default().encode_utf16());
        rest = &rest[good..];
        rest = match rest {
            [] => break,
            [0xED, x @ 0xA0..=0xBF, y @ 0x80..=0xBF, more @ ..] => {
                w.push(0xD000 | (*x as u16 & 0x3F) << 6 | (*y as u16 & 0x3F));
                more
            }
            [_, more @ ..] => {
                w.push(0xFFFD);
                more
            }
        };
    }
    std::os::windows::ffi::OsStringExt::from_wide(&w)
}

pub fn encode_os(s: &OsStr) -> String {
    match s.to_str() {
        Some(t) => t.to_string(),
        None => {
            let mut out = String::with_capacity(1 + s.len() * 2);
            out.push('\0');
            for b in bytes(s) {
                out.push_str(&format!("{b:02x}"));
            }
            out
        }
    }
}

pub fn decode_os(s: &str) -> Result<OsString> {
    let Some(hex) = s.strip_prefix('\0') else {
        if s.contains('\0') {
            return Err(Error::invalid("This name can't be used"));
        }
        return Ok(OsString::from(s));
    };
    if hex.is_empty() || hex.len() % 2 != 0 || !hex.is_ascii() {
        return Err(Error::invalid("This name can't be used"));
    }
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect();
    match bytes {
        Some(b) if !b.contains(&0) => Ok(name_from(&b)),
        _ => Err(Error::invalid("This name can't be used")),
    }
}

#[cfg(target_os = "linux")]
pub fn encode(p: &Path) -> String {
    encode_os(p.as_os_str())
}
#[cfg(windows)]
pub fn encode(p: &Path) -> String {
    let b: Vec<u8> = bytes(p.as_os_str()).iter().map(|&c| if c == b'\\' { b'/' } else { c }).collect();
    encode_os(&name_from(&b))
}

/// A path from the interface or typed: a full path on a drive or a shared folder. `..` is refused, and so is
/// everything that isn't a plain file path: devices, pipes, and the hidden streams behind a `:`.
#[cfg(windows)]
pub fn decode(s: &str) -> Result<PathBuf> {
    use std::path::Prefix;
    let raw = PathBuf::from(decode_os(s)?);
    let mut parts = raw.components();
    let mut out = match parts.next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(d) if raw.has_root() => PathBuf::from(format!("{}:\\", d.to_ascii_uppercase() as char)),
            Prefix::UNC(server, share) if server != "." && server != "?" && !share.is_empty() && !share.eq_ignore_ascii_case("pipe") && !share.eq_ignore_ascii_case("mailslot") => {
                let mut o = OsString::from(r"\\");
                o.push(server);
                o.push(r"\");
                o.push(share);
                o.push(r"\");
                PathBuf::from(o)
            }
            _ => return Err(Error::invalid("This kind of address can't be opened here")),
        },
        _ => return Err(Error::invalid("The full path is needed")),
    };
    for c in parts {
        match c {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(n) => {
                safe_name(n)?;
                out.push(n);
            }
            _ => return Err(Error::invalid("Paths with “..” aren't accepted here")),
        }
    }
    Ok(out)
}

/// A path from the interface: absolute, `.` removed, `..` refused (the interface has no reason to send one).
#[cfg(target_os = "linux")]
pub fn decode(s: &str) -> Result<PathBuf> {
    let raw = PathBuf::from(decode_os(s)?);
    if !raw.is_absolute() {
        return Err(Error::invalid("The full path is needed"));
    }
    let mut out = PathBuf::from("/");
    for c in raw.components() {
        match c {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(n) => out.push(n),
            _ => return Err(Error::invalid("Paths with “..” aren't accepted here")),
        }
    }
    Ok(out)
}

pub fn decode_all(list: &[String]) -> Result<Vec<PathBuf>> {
    list.iter().map(|s| decode(s)).collect()
}

/// For people to read. Control characters and text-direction overrides become visible marks: a file must not be able
/// to disguise its name (“photo.exe” shown as “photoexe.jpg”).
pub fn display_os(s: &OsStr) -> String {
    let text = s.to_string_lossy();
    if text.chars().all(|c| !hidden(c)) {
        return text.into_owned();
    }
    text.chars().map(|c| if hidden(c) { '\u{FFFD}' } else { c }).collect()
}

fn hidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}')
}

pub fn display(p: &Path) -> String {
    display_os(p.as_os_str())
}

/// One name of something that may exist already: it must stay inside its folder, nothing more.
#[cfg(windows)]
pub fn safe_name(name: &OsStr) -> Result<()> {
    let b = bytes(name);
    if b.is_empty() || b == b"." || b == b".." || b.iter().any(|c| b"/\\:*?\0".contains(c)) {
        return Err(Error::invalid("This name can't be used"));
    }
    Ok(())
}
#[cfg(target_os = "linux")]
pub fn safe_name(name: &OsStr) -> Result<()> {
    valid_name(name)
}

/// A new name, as typed. Windows' own rules, so every other program can use the file too.
#[cfg(windows)]
pub fn valid_name(name: &OsStr) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let b = bytes(name);
    if b.is_empty() {
        return Err(Error::invalid("Type a name"));
    }
    if let Some(c) = b.iter().find(|c| br#"\/:*?"<>|"#.contains(c)) {
        return Err(Error::invalid(format!("A name can't contain “{}”", *c as char)));
    }
    if b.iter().any(|c| *c < 32) {
        return Err(Error::invalid("This name can't be used"));
    }
    if b.ends_with(b".") || b.ends_with(b" ") {
        return Err(Error::invalid("A name can't end with a dot or a space"));
    }
    let stem = name.to_string_lossy().split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let numbered = |p: &str| stem.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| matches!(c, '1'..='9' | '¹' | '²' | '³')));
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT") {
        return Err(Error::invalid(format!("Windows keeps the name “{stem}” for itself")));
    }
    if name.encode_wide().count() > 255 {
        return Err(Error::invalid("The name is too long"));
    }
    Ok(())
}

/// One file name, as typed: no separator, not `.` or `..`, at most 255 bytes.
#[cfg(target_os = "linux")]
pub fn valid_name(name: &OsStr) -> Result<()> {
    let b = bytes(name);
    if b.is_empty() {
        return Err(Error::invalid("Type a name"));
    }
    if b == b"." || b == b".." {
        return Err(Error::invalid("This name is reserved by the system"));
    }
    if b.contains(&b'/') {
        return Err(Error::invalid("A name can't contain “/”"));
    }
    if b.contains(&0) {
        return Err(Error::invalid("This name can't be used"));
    }
    if b.len() > 255 {
        return Err(Error::invalid("The name is too long"));
    }
    Ok(())
}

/// ("holiday.tar", "gz") style splits read wrong: `archive.tar.gz` keeps both parts of its extension.
pub fn split_ext(name: &OsStr) -> (&OsStr, &OsStr) {
    let b = bytes(name);
    let dot = match b.iter().rposition(|&c| c == b'.') {
        Some(0) | None => return (name, OsStr::new("")),
        Some(i) => i,
    };
    let stem = &b[..dot];
    let cut = match stem.iter().rposition(|&c| c == b'.') {
        Some(i) if i > 0 && stem[i..].eq_ignore_ascii_case(b".tar") => i,
        _ => dot,
    };
    // Cut just before a dot, which is a character of its own in either form.
    unsafe { (OsStr::from_encoded_bytes_unchecked(&b[..cut]), OsStr::from_encoded_bytes_unchecked(&b[cut..])) }
}

/// `photo.jpg` -> `photo (2).jpg`, trimmed so the result still fits in 255 bytes.
pub fn numbered(name: &OsStr, n: u32) -> OsString {
    let (stem, ext) = split_ext(name);
    let tag = format!(" ({n})");
    let mut out = bytes(stem).to_vec();
    let room = 255usize.saturating_sub(tag.len() + ext.len());
    if out.len() > room {
        out.truncate(room);
        // Never leave half a UTF-8 character behind.
        while !out.is_empty() && std::str::from_utf8(&out).is_err_and(|e| e.error_len().is_none()) {
            out.pop();
        }
    }
    out.extend_from_slice(tag.as_bytes());
    out.extend_from_slice(bytes(ext));
    name_from(&out)
}

/// The real place of `p`, with every link resolved.
pub fn real(p: &Path) -> std::io::Result<PathBuf> {
    let r = p.canonicalize()?;
    #[cfg(windows)]
    let r = crate::sys::plain(&r);
    Ok(r)
}

#[cfg(windows)]
mod places {
    use super::*;
    fn var(name: &str) -> Option<PathBuf> {
        std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
    }
    pub fn home() -> PathBuf {
        var("USERPROFILE").unwrap_or_else(|| PathBuf::from(r"C:\"))
    }
    /// Everything Zima Files keeps for itself lies in one folder, which the uninstaller offers to delete.
    fn own() -> PathBuf {
        var("LOCALAPPDATA").unwrap_or_else(|| home().join(r"AppData\Local")).join("org.zima.Files")
    }
    pub fn data_home() -> PathBuf {
        own().join("data")
    }
    pub fn cache_home() -> PathBuf {
        own().join("cache")
    }
    pub fn config_home() -> PathBuf {
        own().join("config")
    }
}
#[cfg(windows)]
pub use places::*;

#[cfg(target_os = "linux")]
pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| PathBuf::from("/"))
}

#[cfg(target_os = "linux")]
fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}
#[cfg(target_os = "linux")]
pub fn data_home() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}
#[cfg(target_os = "linux")]
pub fn cache_home() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache")
}
#[cfg(target_os = "linux")]
pub fn config_home() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

/// Percent-encoding for `file://` addresses, the Trash and thumbnails (RFC 3986 unreserved characters and `/` stay).
pub fn percent_encode(p: &Path) -> String {
    let mut out = String::new();
    for &b in bytes(p.as_os_str()) {
        if b.is_ascii_alphanumeric() || b"-._~/!$&'()*+,;=:@".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn percent_decode(s: &str) -> PathBuf {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    PathBuf::from(name_from(&out))
}

#[cfg(target_os = "linux")]
pub fn file_uri(p: &Path) -> String {
    format!("file://{}", percent_encode(p))
}
#[cfg(windows)]
pub fn file_uri(p: &Path) -> String {
    let t = percent_encode(Path::new(&name_from(&bytes(p.as_os_str()).iter().map(|&c| if c == b'\\' { b'/' } else { c }).collect::<Vec<_>>())));
    // `//server/share` already starts with the two slashes; a drive has an empty host.
    if t.starts_with("//") { format!("file:{t}") } else { format!("file:///{t}") }
}

/// `file:///C:/a%20b` or `file://server/share/x` -> the path.
#[cfg(windows)]
pub fn from_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.trim().strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let p = match rest.strip_prefix('/') {
        Some(local) => percent_decode(local),
        None => percent_decode(&format!("//{rest}")),
    };
    decode(&encode(&p)).ok()
}

/// `file:///home/a%20b` or `file://localhost/…` -> the path.
#[cfg(target_os = "linux")]
pub fn from_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.trim().strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let p = percent_decode(rest);
    (p.is_absolute() && !bytes(p.as_os_str()).contains(&0)).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_paths() {
        use std::os::windows::ffi::OsStringExt;
        let odd = Path::new(r"C:\tmp").join(OsString::from_wide(&[0x61, 0xD800, 0x62, 0xE9, 0xD83D, 0xDE00]));
        assert_eq!(decode(&encode(&odd)).unwrap(), odd);
        assert_eq!(name_from(bytes(odd.file_name().unwrap())), odd.file_name().unwrap());
        assert_eq!(decode("c:/a/./b//c/").unwrap(), Path::new(r"C:\a\b\c"));
        assert_eq!(encode(Path::new(r"C:\")), "C:/");
        assert_eq!(decode("C:/").unwrap(), Path::new(r"C:\"));
        assert_eq!(decode("//srv/data/x y").unwrap(), Path::new(r"\\srv\data\x y"));
        assert_eq!(decode(r"\\srv\data").unwrap().parent(), None);
        for bad in ["relative", "/a", "C:", "C:x", "C:/a/../b", "C:/a:hidden", "C:/a\0b", r"\\.\C:", r"\\.\pipe\x", r"\\?\C:\x", "//srv/pipe/x", "//srv", "C:/a*", ""] {
            assert!(decode(bad).is_err(), "{bad:?}");
        }
        for bad in ["", ".", "..", "a/b", r"a\b", "a:b", "con", "Aux.txt", "nul .txt", "LPT1", "com¹", "a.", "a ", "a\tb", "a?", &"x".repeat(256)] {
            assert!(valid_name(OsStr::new(bad)).is_err(), "{bad:?}");
        }
        for good in ["console", "com", "COM10", ".gitignore", "a.b.c", "été 日本", &"é".repeat(255)] {
            assert!(valid_name(OsStr::new(good)).is_ok(), "{good:?}");
        }
        let p = Path::new(r"C:\a b\100% é.txt");
        assert_eq!(file_uri(p), "file:///C:/a%20b/100%25%20%C3%A9.txt");
        assert_eq!(from_uri(&file_uri(p)).unwrap(), p);
        let p = Path::new(r"\\srv\data\x");
        assert_eq!((file_uri(p).as_str(), from_uri("file://srv/data/x").unwrap().as_path()), ("file://srv/data/x", p));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn names_that_are_not_text_survive_the_trip() {
        let odd = &PathBuf::from(name_from(b"/tmp/caf\xe9 \xff.txt"));
        assert_eq!(decode(&encode(odd)).unwrap(), *odd);
        assert_eq!(decode("/a/./b//c/").unwrap(), Path::new("/a/b/c"));
        for bad in ["relative", "/a/../b", "/a\0b", "\0zz", "\x002f61\0", "\x002f00", ""] {
            assert!(decode(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_name_cannot_hide_its_extension() {
        assert_eq!(display_os(OsStr::new("photo\u{202E}gpj.exe")), "photo\u{FFFD}gpj.exe");
        assert_eq!(display_os(OsStr::new("line\nbreak")), "line\u{FFFD}break");
        assert_eq!(display_os(OsStr::new("été 日本")), "été 日本");
    }

    #[test]
    fn numbering_keeps_the_extension_and_the_limit() {
        assert_eq!(numbered(OsStr::new("a.jpg"), 2), "a (2).jpg");
        assert_eq!(numbered(OsStr::new("a.tar.gz"), 3), "a (3).tar.gz");
        assert_eq!(numbered(OsStr::new(".bashrc"), 2), ".bashrc (2)");
        let long = "é".repeat(126) + ".md";
        let n = numbered(OsStr::new(&long), 2);
        assert!(n.len() <= 255 && n.to_str().is_some_and(|s| s.ends_with(" (2).md")));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn uris() {
        let p = Path::new("/home/a b/100% é.txt");
        assert_eq!(file_uri(p), "file:///home/a%20b/100%25%20%C3%A9.txt");
        assert_eq!(from_uri(&file_uri(p)).unwrap(), p);
        assert_eq!(from_uri("file://localhost/x").unwrap(), Path::new("/x"));
        assert!(from_uri("https://x/y").is_none() && from_uri("file://other/x").is_none());
    }
}
