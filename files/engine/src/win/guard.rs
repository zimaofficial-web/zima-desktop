//! What Zima Files refuses to delete, move or rename, whoever is logged in. Windows' permissions already stop a normal
//! account; this also stops the owner from losing their whole profile, and an administrator from breaking Windows.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::error::{Error, Kind, Result};
use crate::{paths, sys};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Free,
    /// Allowed once the person confirmed it knowingly.
    Confirm,
    Never,
}

/// Where this Windows keeps itself. All lower case, because Windows compares names that way.
struct Places {
    home: PathBuf,
    /// The folder holding everyone's profile.
    users: Option<PathBuf>,
    windows: PathBuf,
    /// Installed programs and their shared data.
    programs: Vec<PathBuf>,
}

fn lower(p: &Path) -> PathBuf {
    PathBuf::from(p.to_string_lossy().to_lowercase())
}

static HERE: LazyLock<Places> = LazyLock::new(|| {
    let var = |n: &str| std::env::var_os(n).map(PathBuf::from).filter(|p| p.is_absolute()).map(|p| lower(&paths::real(&p).unwrap_or(p)));
    let home = lower(&paths::real(&paths::home()).unwrap_or_else(|_| paths::home()));
    Places {
        users: home.parent().filter(|p| p.parent().is_some()).map(Path::to_path_buf),
        home,
        windows: var("SystemRoot").unwrap_or_else(|| r"c:\windows".into()),
        programs: ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData"].iter().filter_map(|n| var(n)).collect(),
    }
});

/// Things at the top of a drive that Windows itself put there.
const TOP: &[&str] = &["$recycle.bin", "system volume information", "recovery", "boot", "efi", "bootmgr", "bootnxt", "pagefile.sys", "hiberfil.sys", "swapfile.sys", "$winreagent", "$sysreset", "documents and settings", "config.msi", "msocache", "perflogs"];

/// The verdict for removing, moving away or renaming `path`.
pub fn verdict(path: &Path) -> Verdict {
    judge(&lower(&sys::resolve_parent(path)), &HERE)
}

fn judge(real: &Path, at: &Places) -> Verdict {
    // The drive or shared folder itself.
    let Some(parent) = real.parent() else { return Verdict::Never };
    let name = real.file_name().unwrap_or_default().to_string_lossy();
    if parent.parent().is_none() && TOP.contains(&&*name) {
        return Verdict::Never;
    }
    if at.home.starts_with(real) || at.windows.starts_with(real) || at.programs.iter().any(|p| p.starts_with(real)) {
        return Verdict::Never;
    }
    if at.users.as_deref() == Some(parent) {
        return Verdict::Never;
    }
    if real.starts_with(&at.windows) {
        // `C:\Windows\System32`: losing a whole system folder can't be undone by any confirmation.
        return if parent == at.windows && real.is_dir() { Verdict::Never } else { Verdict::Confirm };
    }
    if at.programs.iter().any(|p| real.starts_with(p)) {
        return Verdict::Confirm;
    }
    if TOP.iter().any(|t| real.components().nth(2).is_some_and(|c| c.as_os_str() == *t)) && !real.starts_with(&at.home) {
        return Verdict::Confirm;
    }
    if let Ok(inside) = real.strip_prefix(&at.home) {
        let inside = inside.to_string_lossy();
        // The person's registry and the settings of every program.
        if inside.starts_with("ntuser.") || matches!(&*inside, "appdata" | r"appdata\local" | r"appdata\locallow" | r"appdata\roaming") {
            return Verdict::Never;
        }
        // Windows and most programs expect these to exist.
        if matches!(&*inside, "desktop" | "documents" | "downloads" | "pictures" | "music" | "videos" | "onedrive" | ".ssh" | r"appdata\local\microsoft" | r"appdata\roaming\microsoft") {
            return Verdict::Confirm;
        }
    }
    Verdict::Free
}

/// Refuses protected items; those in system folders pass only when `confirmed`.
pub fn check(path: &Path, confirmed: bool) -> Result<()> {
    match verdict(path) {
        Verdict::Free => Ok(()),
        Verdict::Confirm if confirmed => Ok(()),
        Verdict::Confirm => Err(Error::new(Kind::NeedsConfirmation, "This belongs to Windows, to a program or to your settings. Changing it can stop programs from working").at(path)),
        Verdict::Never => Err(Error::new(Kind::Protected, "Zima Files won't delete, move or rename this: Windows or your account depends on it").at(path)),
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
        let at = Places { home: r"c:\users\ada".into(), users: Some(r"c:\users".into()), windows: r"c:\windows".into(), programs: vec![r"c:\program files".into(), r"c:\programdata".into()] };
        let v = |p: &str| judge(&lower(Path::new(p)), &at);
        for p in [r"C:\", r"\\srv\data", r"C:\Windows", r"C:\Users", r"C:\Users\Ada", r"C:\Users\Bob", r"C:\Program Files", r"C:\ProgramData", r"D:\$Recycle.Bin", r"C:\pagefile.sys", r"C:\Users\Ada\AppData", r"C:\Users\Ada\AppData\Local", r"C:\Users\Ada\NTUSER.DAT", r"D:\System Volume Information"] {
            assert_eq!(v(p), Verdict::Never, "{p}");
        }
        for p in [r"C:\Windows\win.ini.zzz", r"C:\Windows\Temp\x\y", r"C:\Program Files\App", r"C:\ProgramData\App\x", r"C:\Users\Ada\Desktop", r"C:\Users\Ada\.ssh", r"C:\Recovery\x"] {
            assert_eq!(v(p), Verdict::Confirm, "{p}");
        }
        for p in [r"C:\Users\Ada\a", r"C:\Users\Ada\AppData\Roaming\app", r"C:\Games", r"D:\x\Windows", r"C:\Users\Ada\boot", r"\\srv\data\x", r"D:\Program Files (old)"] {
            assert_eq!(v(p), Verdict::Free, "{p}");
        }
    }

    /// Every other spelling of a system folder gets the same answer as its own.
    #[test]
    fn other_spellings_do_not_help() {
        let w = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let drive = w.parent().unwrap();
        assert_eq!(verdict(&w), Verdict::Never);
        assert_eq!(verdict(&PathBuf::from(w.to_string_lossy().to_uppercase())), Verdict::Never);
        assert_eq!(verdict(&w.join("System32")), Verdict::Never);
        // The short name, on drives that still make them.
        let short = drive.join("PROGRA~1");
        if sys::lstat(&short).is_ok() {
            assert_eq!(verdict(&short), Verdict::Never);
        }
        let t = tempfile::tempdir().unwrap();
        let (d, n) = sys::parent_of(&t.path().join("j")).unwrap();
        // A link to a system folder may go; what is behind it may not.
        if sys::make_link(&w, &d, &n).is_ok() {
            assert_eq!(verdict(&t.path().join("j")), Verdict::Free);
            assert_eq!(verdict(&t.path().join("j").join("System32")), Verdict::Never);
        }
    }
}
