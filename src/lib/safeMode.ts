// Safe mode: a last-resort net for the dock page. If the page reloads several times in a short window
// — a wedge / crash loop, e.g. the page watchdog repeatedly reloading into a bad appearance setting —
// we reset appearance to known-safe values and persist them, so the next load reads something that can
// never block the desktop. Pure and self-contained: it lives entirely in the WebView (localStorage), so
// it is unit-testable and needs no backend support beyond the normal settings write.

import type { Settings } from "../types/zima";

const BOOT_KEY = "zima:boot-times";
const WINDOW_MS = 90_000;
const MAX_BOOTS = 4; // 4 page loads within 90 s is a reload loop, not normal use.
/** Once the page has stayed up this long, the boot was stable: forget the earlier loads. */
export const STABLE_AFTER_MS = 45_000;

function readTimes(): number[] {
  try {
    const raw = localStorage.getItem(BOOT_KEY);
    const arr: unknown = raw ? JSON.parse(raw) : [];
    return Array.isArray(arr) ? arr.filter((n): n is number => typeof n === "number" && Number.isFinite(n)) : [];
  } catch {
    return [];
  }
}

/** Every Zima window loads this module and they all share one localStorage: only the main dock's loads count. Settings,
 *  the picker and the toasts opened just after a start (an update, say) used to add up to « a reload loop ». */
export function isMainDock(search: string): boolean {
  const query = new URLSearchParams(search);
  return (query.get("window") ?? "dock") === "dock" && !query.has("extra");
}

/** Record this page load and report whether the recent loads add up to a reload loop. Evaluated once at
 *  import time (below) so it counts real page loads, not React re-mounts — and catches a crash that
 *  happens before any component has mounted. */
function recordBoot(): boolean {
  const now = Date.now();
  const recent = readTimes().filter((t) => now - t < WINDOW_MS);
  recent.push(now);
  try {
    localStorage.setItem(BOOT_KEY, JSON.stringify(recent.slice(-MAX_BOOTS * 2)));
  } catch {
    /* storage full / blocked: nothing to do */
  }
  return recent.length >= MAX_BOOTS;
}

const LOOP_DETECTED = (typeof window === "undefined" || isMainDock(window.location.search)) && recordBoot();

/** True when this load should come up in safe mode (a reload loop was just detected). */
export function safeModeEngaged(): boolean {
  return LOOP_DETECTED;
}

/** Forget the reload counter — called once a boot has proven stable, or after a safe-mode recovery. */
export function clearBootCounter(): void {
  try {
    localStorage.removeItem(BOOT_KEY);
  } catch {
    /* ignore */
  }
}

/** Known-safe appearance: bottom dock, no island, no overlays, calm glass. Only the fields that can wedge
 *  or hide the desktop are forced; the user's colours, font, size and everything else are left untouched. */
export const SAFE_APPEARANCE: Partial<Settings> = {
  position: "bottom",
  dynamicIsland: false,
  islandTaskbar: false,
  appsOnHover: false,
  desktopWidgets: false,
  liveWallpaper: false,
  lockScreen: "",
  coverLock: false,
  glassBulge: false,
  clearMode: false,
};

/** Merge safe appearance onto the current settings (what safe-mode recovery persists). */
export function withSafeAppearance(s: Settings): Settings {
  return { ...s, ...SAFE_APPEARANCE };
}
