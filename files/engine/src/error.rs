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

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        // An engine error that travelled through a `Read` / `Write` (a cancelled job, a refused path).
        if let Some(inner) = e.get_ref().and_then(|i| i.downcast_ref::<Error>()) {
            return inner.clone();
        }
        match rustix::io::Errno::from_io_error(&e) {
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
