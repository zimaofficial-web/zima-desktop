//! What Zima Files refuses to delete, move or rename, whoever is logged in. Linux permissions already stop a normal
//! account; this also stops the owner from losing their whole home folder, and an administrator from breaking the system.

use std::path::{Path, PathBuf};

use crate::error::{Error, Kind, Result};
use crate::{mounts, paths, sys};

/// Top-level folders the system lives in. Their own contents ask for confirmation first.
const SYSTEM: &[&str] = &["/bin", "/boot", "/dev", "/efi", "/etc", "/lib", "/lib32", "/lib64", "/libx32", "/nix", "/opt", "/proc", "/root", "/run", "/sbin", "/srv", "/sys", "/usr", "/var"];

/// Folders directly in the home folder that hold everything else a person has set up.
const HOME_KEEP: &[&str] = &[".config", ".local", ".local/share", ".ssh", ".gnupg"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Free,
    /// Allowed once the person confirmed it knowingly.
    Confirm,
    Never,
}

/// The verdict for removing, moving away or renaming `path`.
pub fn verdict(path: &Path) -> Verdict {
    let mounts = mounts::points();
    judge(&sys::resolve_parent(path), &paths::home(), &mounts)
}

fn judge(real: &Path, home: &Path, mounted: &[PathBuf]) -> Verdict {
    let depth = real.components().count() - 1;
    // `/`, `/usr`, `/home`… and everyone's home folder itself.
    if depth <= 1 && !(real.starts_with("/tmp") && depth > 1) {
        return if depth == 1 && !is_known_top(real) && !mounted.iter().any(|m| m == real) { Verdict::Confirm } else { Verdict::Never };
    }
    if real == home || home.starts_with(real) {
        return Verdict::Never;
    }
    if real.parent() == Some(Path::new("/home")) {
        return Verdict::Never;
    }
    if mounted.iter().any(|m| m.starts_with(real) && m != Path::new("/")) {
        // The item is a mounted drive, or holds one.
        return Verdict::Never;
    }
    if HOME_KEEP.iter().any(|k| real == home.join(k)) {
        return Verdict::Confirm;
    }
    if real.starts_with(home) || real.starts_with("/home") {
        return Verdict::Free;
    }
    // /run/media and /run/user hold people's drives and network folders, not the system.
    if real.starts_with("/run/media") || real.starts_with("/run/user") || real.starts_with("/var/tmp") || real.starts_with("/dev/shm") {
        return Verdict::Free;
    }
    if SYSTEM.iter().any(|s| real.starts_with(s)) {
        // `/usr/bin`, `/etc/systemd`… : losing a whole second-level system folder can't be undone by any confirmation.
        return if depth == 2 && real.is_dir() && !real.starts_with("/opt") && !real.starts_with("/srv") { Verdict::Never } else { Verdict::Confirm };
    }
    Verdict::Free
}

fn is_known_top(p: &Path) -> bool {
    SYSTEM.iter().any(|s| p == Path::new(s)) || ["/", "/home", "/tmp", "/mnt", "/media", "/lost+found", "/snap"].iter().any(|s| p == Path::new(s))
}

/// Refuses protected items; those in system folders pass only when `confirmed`.
pub fn check(path: &Path, confirmed: bool) -> Result<()> {
    match verdict(path) {
        Verdict::Free => Ok(()),
        Verdict::Confirm if confirmed => Ok(()),
        Verdict::Confirm => Err(Error::new(Kind::NeedsConfirmation, "This belongs to the system or to your settings. Changing it can stop programs from working").at(path)),
        Verdict::Never => Err(Error::new(Kind::Protected, "Zima Files won't delete, move or rename this: your system or your account depends on it").at(path)),
    }
}

pub fn check_all(list: &[PathBuf], confirmed: bool) -> Result<()> {
    list.iter().try_for_each(|p| check(p, confirmed))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verdicts() {
        let home = Path::new("/home/ada");
        let m = vec![PathBuf::from("/"), PathBuf::from("/media/ada/USB"), PathBuf::from("/data")];
        let v = |p: &str| judge(Path::new(p), home, &m);
        for p in ["/", "/usr", "/etc", "/home", "/tmp", "/home/ada", "/home/bob", "/media/ada/USB", "/media/ada", "/media", "/data", "/usr/bin", "/boot"] {
            assert_eq!(v(p), Verdict::Never, "{p}");
        }
        for p in ["/etc/fstab", "/usr/share/doc/x", "/home/ada/.config", "/home/ada/.ssh", "/opt/app", "/swapfile"] {
            assert_eq!(v(p), Verdict::Confirm, "{p}");
        }
        for p in ["/home/ada/a", "/home/ada/.config/app", "/media/ada/USB/x", "/tmp/x", "/data/x", "/run/media/ada/k/f", "/mnt/x/y"] {
            assert_eq!(v(p), Verdict::Free, "{p}");
        }
    }
    #[test]
    fn a_link_does_not_hide_the_target_folder() {
        let t = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/etc", t.path().join("link")).unwrap();
        // The link itself may go; what is behind it may not.
        assert_eq!(verdict(&t.path().join("link")), Verdict::Free);
        assert_eq!(verdict(&t.path().join("link/passwd")), Verdict::Confirm);
    }
}
