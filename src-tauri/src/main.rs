// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == zima_lib::GUARDIAN_FLAG) {
        if let Some(pid) = args.get(pos + 1).and_then(|p| p.parse::<u32>().ok()) {
            zima_lib::run_guardian(pid);
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == zima_lib::WINKEY_FLAG) {
        zima_lib::run_win_key_helper(&args[pos + 1..]);
        return;
    }
    if args.iter().any(|a| a == zima_lib::RESTORE_TASKBAR_FLAG) {
        zima_lib::restore_taskbar();
        return;
    }
    if args.iter().any(|a| a == zima_lib::LEAVE_FLAG) {
        zima_lib::leave();
        return;
    }
    #[cfg(debug_assertions)]
    if let Some(pos) = args.iter().position(|a| a == "--probe-changes") {
        zima_lib::probe_changes(&args[pos + 1]);
        return;
    }
    #[cfg(debug_assertions)]
    if let Some(pos) = args.iter().position(|a| a == "--probe-icons") {
        zima_lib::probe_icons(&args[pos + 1..]);
        return;
    }
    #[cfg(debug_assertions)]
    if args.iter().any(|a| a == "--probe-sign-in") {
        std::process::exit(if zima_lib::probe_sign_in() { 0 } else { 1 });
    }
    zima_lib::run()
}
