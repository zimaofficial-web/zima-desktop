//! One error type, with a kind the interface can act on and a sentence a person can read.

use std::path::Path;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    NotFound,
    PermissionDenied,
    Exists,
    NotEmpty,
    NoSpace,
    ReadOnly,
    /// Refused by Zima Files itself: deleting or moving this would break the system.
    Protected,
    /// Inside a system folder: allowed only after the person confirms.
    NeedsConfirmation,
    Cancelled,
    Invalid,
    Busy,
    Unsupported,
    Other,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Error {
    pub kind: Kind,
    pub message: String,
    pub path: Option<String>,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Error { kind, message: message.into(), path: None }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Error::new(Kind::Invalid, message)
    }
    pub fn cancelled() -> Self {
        Error::new(Kind::Cancelled, "Stopped")
    }
    pub fn at(mut self, path: &Path) -> Self {
        self.path.get_or_insert_with(|| crate::paths::display(path));
        self
    }
    pub fn is_cancelled(&self) -> bool {
        self.kind == Kind::Cancelled
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.path {
            Some(p) => write!(f, "{}: {}", p, self.message),
            None => f.write_str(&self.message),
        }
    }
}
impl std::error::Error for Error {}

#[cfg(target_os = "linux")]
impl From<rustix::io::Errno> for Error {
    fn from(e: rustix::io::Errno) -> Self {
        use rustix::io::Errno as E;
        let (kind, text) = match e {
            E::NOENT => (Kind::NotFound, "It isn't there any more"),
            E::ACCESS | E::PERM => (Kind::PermissionDenied, "Your account doesn't have permission to do this"),
            E::EXIST => (Kind::Exists, "Something with this name is already there"),
            E::NOTEMPTY => (Kind::NotEmpty, "The folder isn't empty"),
            E::NOSPC => (Kind::NoSpace, "The drive is full"),
            E::DQUOT => (Kind::NoSpace, "Your storage quota is used up"),
            E::ROFS => (Kind::ReadOnly, "This drive is read-only"),
            E::BUSY | E::TXTBSY => (Kind::Busy, "It's in use right now"),
            E::NAMETOOLONG => (Kind::Invalid, "The name is too long"),
            E::LOOP => (Kind::Invalid, "It's a link, or the links go round in a circle"),
            E::NOTDIR => (Kind::Invalid, "It isn't a folder"),
            E::ISDIR => (Kind::Invalid, "It's a folder"),
            E::FBIG => (Kind::NoSpace, "The file is too big for this drive's format"),
            E::NOTSUP | E::NOSYS => (Kind::Unsupported, "This drive doesn't support that"),
            E::STALE | E::NOTCONN | E::HOSTDOWN | E::HOSTUNREACH | E::TIMEDOUT => (Kind::Other, "The network location stopped answering"),
            E::IO => (Kind::Other, "The drive reported a read or write error"),
            E::MFILE | E::NFILE => (Kind::Busy, "Too many files are open"),
            _ => return Error::new(Kind::Other, std::io::Error::from(e).to_string()),
        };
        Error::new(kind, text)
    }
}

#[cfg(windows)]
impl From<crate::sys::Errno> for Error {
    fn from(e: crate::sys::Errno) -> Self {
        use windows_sys::Win32::Foundation::*;
        let (kind, text) = match e.0 {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_INVALID_DRIVE | ERROR_DELETE_PENDING => (Kind::NotFound, "It isn't there any more"),
            ERROR_ACCESS_DENIED => (Kind::PermissionDenied, "Windows doesn't let your account do this, or a program is using it"),
            ERROR_ALREADY_EXISTS | ERROR_FILE_EXISTS => (Kind::Exists, "Something with this name is already there"),
            ERROR_DIR_NOT_EMPTY => (Kind::NotEmpty, "The folder isn't empty"),
            ERROR_DISK_FULL | ERROR_HANDLE_DISK_FULL => (Kind::NoSpace, "The drive is full"),
            ERROR_DISK_QUOTA_EXCEEDED | ERROR_NOT_ENOUGH_QUOTA => (Kind::NoSpace, "Your storage quota is used up"),
            ERROR_WRITE_PROTECT => (Kind::ReadOnly, "This drive is read-only"),
            ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_USER_MAPPED_FILE | ERROR_BUSY => (Kind::Busy, "Another program is using it. Close that program and try again"),
            ERROR_FILENAME_EXCED_RANGE => (Kind::Invalid, "The name is too long"),
            ERROR_INVALID_NAME | ERROR_BAD_PATHNAME => (Kind::Invalid, "This name can't be used"),
            ERROR_STOPPED_ON_SYMLINK | ERROR_CANT_RESOLVE_FILENAME => (Kind::Invalid, "It's a link, or the links go round in a circle"),
            ERROR_DIRECTORY => (Kind::Invalid, "It isn't a folder"),
            ERROR_DIRECTORY_NOT_SUPPORTED => (Kind::Invalid, "It's a folder"),
            ERROR_FILE_TOO_LARGE => (Kind::NoSpace, "The file is too big for this drive's format"),
            ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION => (Kind::Unsupported, "This drive doesn't support that"),
            ERROR_PRIVILEGE_NOT_HELD => (Kind::Unsupported, "Windows only allows this kind of link when Developer Mode is on (Settings, System, For developers)"),
            ERROR_ENCRYPTION_FAILED | ERROR_FILE_ENCRYPTED => (Kind::Unsupported, "It's encrypted, and it can't stay encrypted there"),
            ERROR_VIRUS_INFECTED | ERROR_VIRUS_DELETED => (Kind::PermissionDenied, "Windows Security blocked it: it may contain a virus"),
            ERROR_NOT_READY | ERROR_NO_MEDIA_IN_DRIVE => (Kind::NotFound, "There's nothing in this drive"),
            ERROR_BAD_NETPATH | ERROR_BAD_NET_NAME | ERROR_NETNAME_DELETED | ERROR_NETWORK_UNREACHABLE | ERROR_HOST_UNREACHABLE | ERROR_SEM_TIMEOUT | ERROR_UNEXP_NET_ERR | ERROR_REM_NOT_LIST | ERROR_NETWORK_ACCESS_DENIED | ERROR_CONNECTION_UNAVAIL => {
                (Kind::Other, "The network location didn't answer")
            }
            ERROR_LOGON_FAILURE => (Kind::PermissionDenied, "The network location didn't accept the user name or password"),
            ERROR_CLOUD_FILE_PROVIDER_NOT_RUNNING | ERROR_CLOUD_FILE_NETWORK_UNAVAILABLE | ERROR_CLOUD_FILE_UNSUCCESSFUL => (Kind::Other, "This file is kept online, and it can't be fetched right now"),
            ERROR_CRC | ERROR_IO_DEVICE | ERROR_FILE_CORRUPT | ERROR_DISK_CORRUPT => (Kind::Other, "The drive reported a read or write error"),
            ERROR_REQUEST_ABORTED | ERROR_CANCELLED => (Kind::Cancelled, "Stopped"),
            ERROR_TOO_MANY_OPEN_FILES => (Kind::Busy, "Too many files are open"),
            c => return Error::new(Kind::Other, std::io::Error::from_raw_os_error(c as i32).to_string()),
        };
        Error::new(kind, text)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        // An engine error that travelled through a `Read` / `Write` (a cancelled job, a refused path).
        if let Some(inner) = e.get_ref().and_then(|i| i.downcast_ref::<Error>()) {
            return inner.clone();
        }
        #[cfg(target_os = "linux")]
        let no = rustix::io::Errno::from_io_error(&e);
        #[cfg(windows)]
        let no = e.raw_os_error().map(|c| crate::sys::Errno::of(c as u32));
        match no {
            Some(no) => no.into(),
            None => Error::new(if e.kind() == std::io::ErrorKind::NotFound { Kind::NotFound } else { Kind::Other }, e.to_string()),
        }
    }
}

impl From<Error> for std::io::Error {
    fn from(e: Error) -> Self {
        std::io::Error::other(e)
    }
}
