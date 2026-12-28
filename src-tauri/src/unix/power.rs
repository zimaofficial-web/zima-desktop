//! `win32/power.rs` on Linux, through the desktop's own tools. macOS: not done yet.
#![allow(unused_variables, dead_code, unused_imports)]

use super::unsupported;

use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Sleep,
    Restart,
    Shutdown,
}
impl PowerAction {
    pub fn parse(raw: &str) -> Option<PowerAction> {
        match raw {
            "lock" => Some(PowerAction::Lock),
            "sleep" => Some(PowerAction::Sleep),
            "restart" => Some(PowerAction::Restart),
            "shutdown" => Some(PowerAction::Shutdown),
            _ => None,
        }
    }
}

/// The fixed command for an action on a Linux desktop (`XDG_CURRENT_DESKTOP`). Restart, shut down and sleep go through
/// systemd, which asks for a password only where the computer's owner set that up.
fn linux_command(action: PowerAction, desktop: &str) -> (&'static str, &'static [&'static str]) {
    let desktop = desktop.to_ascii_lowercase();
    match action {
        PowerAction::Sleep => ("systemctl", &["suspend"]),
        PowerAction::Restart => ("systemctl", &["reboot"]),
        PowerAction::Shutdown => ("systemctl", &["poweroff"]),
        PowerAction::Lock if desktop.contains("cinnamon") => ("cinnamon-screensaver-command", &["--lock"]),
        PowerAction::Lock if desktop.contains("mate") => ("mate-screensaver-command", &["--lock"]),
        PowerAction::Lock if desktop.contains("xfce") => ("xflock4", &[]),
        PowerAction::Lock => ("loginctl", &["lock-session"]),
    }
}

pub fn run(action: PowerAction) -> Result<(), String> {
    if !cfg!(target_os = "linux") {
        return Err(unsupported());
    }
    let (program, args) = linux_command(action, &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default());
    let out = Command::new(program).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { format!("{program} is not installed") } else { e.to_string() }
    })?;
    if out.status.success() {
        return Ok(());
    }
    let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(if msg.is_empty() { format!("{program} failed") } else { msg })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_desktop_locks_its_own_way() {
        assert_eq!(linux_command(PowerAction::Lock, "X-Cinnamon").0, "cinnamon-screensaver-command");
        assert_eq!(linux_command(PowerAction::Lock, "XFCE").0, "xflock4");
        assert_eq!(linux_command(PowerAction::Lock, "ubuntu:GNOME"), ("loginctl", &["lock-session"][..]));
        assert_eq!(linux_command(PowerAction::Shutdown, ""), ("systemctl", &["poweroff"][..]));
    }
}
