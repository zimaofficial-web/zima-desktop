/** Windows-only features (taskbar, Windows key, screen time…) are hidden elsewhere instead of doing nothing. */
export const IS_WINDOWS = typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);
/** The system's own web engine on macOS and Linux (Zima runs on Edge's, a Chromium, on Windows). */
export const IS_WEBKIT = typeof navigator !== "undefined" && /applewebkit/i.test(navigator.userAgent) && !/chrome\//i.test(navigator.userAgent);
export const IS_MAC = typeof navigator !== "undefined" && /macintosh|mac os x/i.test(navigator.userAgent);
export const IS_LINUX = typeof navigator !== "undefined" && /linux/i.test(navigator.userAgent) && !/android/i.test(navigator.userAgent);

/** Modules with nothing behind them yet on macOS and Linux (`src-tauri/src/unix`): left out rather than shown dead. */
const WINDOWS_ONLY = ["media", "screen-time", "clipboard", "mic", "gpu", "wifi", "hidden-tray", "usb", "brightness", "keyboard", "recent", "desktops", "shelf"];
/** The system meter reads Linux's own files (`unix/linux_proc.rs`): not on macOS yet. */
const NOT_ON_MAC = ["cpu", "ram", "top-cpu", "top-ram", "cpu-temp", "network", "battery", "storage", "gauges"];

export function moduleAvailable(id: string, system: "windows" | "linux" | "mac" = IS_LINUX ? "linux" : IS_MAC ? "mac" : "windows"): boolean {
  if (system === "windows") return true;
  return !WINDOWS_ONLY.includes(id) && !(system === "mac" && NOT_ON_MAC.includes(id));
}
