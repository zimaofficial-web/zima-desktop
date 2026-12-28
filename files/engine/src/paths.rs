//! Linux file names are bytes, not text. Paths cross to the interface as strings: valid UTF-8 as it is, anything else
//! as NUL + hex. A real path never contains NUL, so the two can't be confused and every file stays reachable.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};

use crate::error::{Error, Result};

/// A name as bytes, and back. On Linux these are the file system's own bytes.
pub fn bytes(s: &OsStr) -> &[u8] {
    s.as_bytes()
}
pub fn name_from(b: &[u8]) -> OsString {
    OsString::from_vec(b.to_vec())
}

pub fn encode_os(s: &OsStr) -> String {
    match s.to_str() {
        Some(t) => t.to_string(),
        None => {
            let mut out = String::with_capacity(1 + s.len() * 2);
            out.push('\0');
            for b in s.as_bytes() {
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
        Some(b) if !b.contains(&0) => Ok(OsString::from_vec(b)),
        _ => Err(Error::invalid("This name can't be used")),
    }
}

pub fn encode(p: &Path) -> String {
    encode_os(p.as_os_str())
}

/// A path from the interface: absolute, `.` removed, `..` refused (the interface has no reason to send one).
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

/// One file name, as typed: no separator, not `.` or `..`, at most 255 bytes.
pub fn valid_name(name: &OsStr) -> Result<()> {
    let b = name.as_bytes();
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
    let b = name.as_bytes();
    let dot = match b.iter().rposition(|&c| c == b'.') {
        Some(0) | None => return (name, OsStr::new("")),
        Some(i) => i,
    };
    let stem = &b[..dot];
    let cut = match stem.iter().rposition(|&c| c == b'.') {
        Some(i) if i > 0 && stem[i..].eq_ignore_ascii_case(b".tar") => i,
        _ => dot,
    };
    (OsStr::from_bytes(&b[..cut]), OsStr::from_bytes(&b[cut..]))
}

/// `photo.jpg` -> `photo (2).jpg`, trimmed so the result still fits in 255 bytes.
pub fn numbered(name: &OsStr, n: u32) -> OsString {
    let (stem, ext) = split_ext(name);
    let tag = format!(" ({n})");
    let mut out = stem.as_bytes().to_vec();
    let room = 255usize.saturating_sub(tag.len() + ext.len());
    if out.len() > room {
        out.truncate(room);
        // Never leave half a UTF-8 character behind.
        while !out.is_empty() && std::str::from_utf8(&out).is_err_and(|e| e.error_len().is_none()) {
            out.pop();
        }
    }
    out.extend_from_slice(tag.as_bytes());
    out.extend_from_slice(ext.as_bytes());
    OsString::from_vec(out)
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| PathBuf::from("/"))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}
pub fn data_home() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}
pub fn cache_home() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache")
}
pub fn config_home() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

/// Percent-encoding for `file://` addresses, the Trash and thumbnails (RFC 3986 unreserved characters and `/` stay).
pub fn percent_encode(p: &Path) -> String {
    let mut out = String::new();
    for &b in p.as_os_str().as_bytes() {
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
    PathBuf::from(OsString::from_vec(out))
}

pub fn file_uri(p: &Path) -> String {
    format!("file://{}", percent_encode(p))
}

/// `file:///home/a%20b` or `file://localhost/…` -> the path.
pub fn from_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.trim().strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let p = percent_decode(rest);
    (p.is_absolute() && !p.as_os_str().as_bytes().contains(&0)).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_are_not_text_survive_the_trip() {
        let odd = Path::new(OsStr::from_bytes(b"/tmp/caf\xe9 \xff.txt"));
        assert_eq!(decode(&encode(odd)).unwrap(), odd);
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

    #[test]
    fn uris() {
        let p = Path::new("/home/a b/100% é.txt");
        assert_eq!(file_uri(p), "file:///home/a%20b/100%25%20%C3%A9.txt");
        assert_eq!(from_uri(&file_uri(p)).unwrap(), p);
        assert_eq!(from_uri("file://localhost/x").unwrap(), Path::new("/x"));
        assert!(from_uri("https://x/y").is_none() && from_uri("file://other/x").is_none());
    }
}
