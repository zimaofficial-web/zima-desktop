// Looks: named snapshots of Zima's appearance (theme, accent, font, glass, music visuals, wallpaper and
// lock screen) that the user can save and switch between in one click — e.g. a signature "Zima" glass look
// vs a cleaner "Windows" look. Pure data + helpers (no React), so it is unit-checkable; the Settings UI
// (SettingsModal) and localStorage own the user's saved looks, built-ins live here.

import type { Settings } from "../types/zima";

/** The appearance fields a Look captures and restores. Everything here is a key of Settings. */
export const LOOK_KEYS = [
  "theme",
  "size",
  "position",
  "accent",
  "glassFrostLevel",
  "clearMode",
  "glassBulge",
  "barOutline",
  "dockRadius",
  "glassRefraction",
  "glassTint",
  "iconStyle",
  "uiFont",
  "musicAmbiance",
  "musicRhythm",
  "showLyrics",
  "dynamicIsland",
  "islandTaskbar",
  "appsOnHover",
  "fullWidth",
  "desktopWidgets",
  "captureVisible",
  "zimaWallpaper",
  "liveWallpaper",
  "lockScreen",
  "lockScreenLogo",
  "lockScreenClean",
  "lockScreenGreeting",
] as const;

export type LookKey = (typeof LOOK_KEYS)[number];
export type LookSettings = Partial<Pick<Settings, LookKey>>;

export interface Look {
  id: string;
  name: string;
  /** Built-in looks ship with Zima and cannot be deleted or overwritten. */
  builtin?: boolean;
  settings: LookSettings;
}

const KEY_SET = new Set<string>(LOOK_KEYS);

/** Pull just the appearance fields out of the full settings — what "save current as a Look" stores. */
export function captureLook(s: Settings): LookSettings {
  const out: Record<string, unknown> = {};
  for (const k of LOOK_KEYS) if (s[k] !== undefined) out[k] = s[k];
  return out as LookSettings;
}

/** Keep only valid Look keys from an arbitrary object (defends against old/hand-edited localStorage). */
export function sanitizeLookSettings(raw: unknown): LookSettings {
  if (!raw || typeof raw !== "object") return {};
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
    if (KEY_SET.has(k) && v !== undefined) out[k] = v;
  }
  return out as LookSettings;
}

/** Apply a Look onto the current settings: only the captured appearance keys change, everything else stays. */
export function applyLook(current: Settings, look: Look): Settings {
  return { ...current, ...sanitizeLookSettings(look.settings), look: look.id };
}

/** True when `current` already matches every field the Look defines (so the card shows as active). */
export function looksMatch(current: Settings, look: Look): boolean {
  const ls = sanitizeLookSettings(look.settings);
  return (Object.keys(ls) as LookKey[]).every((k) => current[k] === ls[k]);
}

/** The signature Zima look: liquid glass, rounded type, music visuals and the static Zima wallpaper.
 *  Visual-only, like every built-in Look: it never turns on the desktop-widgets overlay or the live
 *  wallpaper and never writes the lock-screen picture, so switching to it is instant and can never block
 *  the desktop. Those heavier features stay one toggle away in Settings. */
const ZIMA: Look = {
  id: "builtin.zima",
  name: "Zima",
  builtin: true,
  settings: {
    theme: "liquid-glass",
    size: "medium",
    position: "bottom",
    glassFrostLevel: 0.5,
    clearMode: false,
    glassBulge: true,
    barOutline: true,
    dockRadius: 22,
    glassRefraction: 1,
    glassTint: "clear",
    iconStyle: "original",
    uiFont: "rounded",
    musicAmbiance: true,
    musicRhythm: "pulse",
    showLyrics: true,
    dynamicIsland: true,
    islandTaskbar: false,
    appsOnHover: false,
    fullWidth: false,
    desktopWidgets: false,
    zimaWallpaper: "picture:01-silk-sapphire",
    liveWallpaper: false,
  },
};

/** A calmer, more Windows-native look: solid light theme, system font, no glass bulge or music motion. */
const CLEAN: Look = {
  id: "builtin.clean",
  name: "Windows clean",
  builtin: true,
  settings: {
    theme: "white",
    size: "medium",
    position: "bottom",
    glassFrostLevel: 0.85,
    clearMode: false,
    glassBulge: false,
    barOutline: true,
    dockRadius: 12,
    glassRefraction: 0,
    glassTint: "clear",
    iconStyle: "original",
    uiFont: "system",
    musicAmbiance: false,
    musicRhythm: "off",
    showLyrics: false,
    dynamicIsland: false,
    islandTaskbar: false,
    appsOnHover: false,
    fullWidth: true,
    desktopWidgets: false,
    zimaWallpaper: "",
    liveWallpaper: false,
  },
};

/** Horizon — Zima at its most alive: dark ocean glass, glass bulge, music ambiance + beat motion and the
 *  Dynamic Island. Visual-only, like every built-in Look: it never turns on the live wallpaper or the
 *  desktop-widgets overlay, so switching to it stays instant and can't block the desktop. The vivid
 *  *static* Zima wallpaper is on; the moving one is left to the user. No built-in Look names the lock-screen
 *  fields at all: an empty value there would remove the picture the user chose. */
const HORIZON: Look = {
  id: "builtin.horizon",
  name: "Horizon",
  builtin: true,
  settings: {
    theme: "liquid-glass",
    position: "top",
    glassFrostLevel: 0.35,
    clearMode: false,
    glassBulge: true,
    barOutline: true,
    dockRadius: 26,
    glassRefraction: 1.2,
    glassTint: "ocean",
    iconStyle: "original",
    uiFont: "rounded",
    musicAmbiance: true,
    musicRhythm: "bounce",
    showLyrics: true,
    dynamicIsland: true,
    islandTaskbar: true,
    appsOnHover: false,
    fullWidth: false,
    desktopWidgets: false,
    zimaWallpaper: "picture:29-calm-tide",
    liveWallpaper: false,
  },
};

/** Notch — a slim dark bar with the Dynamic Island front and centre, tight corners, no desktop widgets.
 *  Minimal and focused. (Inspired by notch / island-first looks.) */
const NOTCH: Look = {
  id: "builtin.notch",
  name: "Notch",
  builtin: true,
  settings: {
    theme: "black",
    position: "top",
    glassFrostLevel: 0.7,
    clearMode: false,
    glassBulge: false,
    barOutline: true,
    dockRadius: 14,
    glassRefraction: 0,
    glassTint: "smoke",
    iconStyle: "original",
    uiFont: "system",
    musicAmbiance: false,
    musicRhythm: "bar",
    showLyrics: true,
    dynamicIsland: true,
    islandTaskbar: false,
    appsOnHover: true,
    fullWidth: false,
    desktopWidgets: false,
    zimaWallpaper: "",
    liveWallpaper: false,
  },
};

/** Cupertino — a clean macOS feel: soft light glass, rounded dock, system font, no island or beat motion,
 *  the desktop left to the user's own wallpaper. */
const CUPERTINO: Look = {
  id: "builtin.cupertino",
  name: "Cupertino",
  builtin: true,
  settings: {
    theme: "white",
    position: "bottom",
    glassFrostLevel: 0.8,
    clearMode: false,
    glassBulge: true,
    barOutline: true,
    dockRadius: 20,
    glassRefraction: 0.4,
    glassTint: "clear",
    iconStyle: "original",
    uiFont: "system",
    musicAmbiance: false,
    musicRhythm: "off",
    showLyrics: false,
    dynamicIsland: false,
    islandTaskbar: false,
    appsOnHover: false,
    fullWidth: false,
    desktopWidgets: false,
    zimaWallpaper: "",
    liveWallpaper: false,
  },
};

/** Midnight — pure-black, slim and calm: minimal glass, no island, music visuals off. Easy on the eyes
 *  and battery, made for OLED screens. */
const MIDNIGHT: Look = {
  id: "builtin.midnight",
  name: "Midnight",
  builtin: true,
  settings: {
    theme: "black",
    position: "bottom",
    glassFrostLevel: 0.6,
    clearMode: false,
    glassBulge: false,
    barOutline: false,
    dockRadius: 16,
    glassRefraction: 0,
    glassTint: "smoke",
    iconStyle: "original",
    uiFont: "system",
    musicAmbiance: false,
    musicRhythm: "off",
    showLyrics: false,
    dynamicIsland: false,
    islandTaskbar: false,
    appsOnHover: false,
    fullWidth: false,
    desktopWidgets: false,
    zimaWallpaper: "",
    liveWallpaper: false,
  },
};

export const BUILTIN_LOOKS: readonly Look[] = [ZIMA, HORIZON, NOTCH, CUPERTINO, MIDNIGHT, CLEAN];

/** The full list shown in Settings: built-ins first, then the user's saved looks (sanitized). */
export function allLooks(saved: Look[] | null | undefined): Look[] {
  const user = (saved ?? [])
    .filter((l) => l && typeof l.id === "string" && typeof l.name === "string" && !l.id.startsWith("builtin."))
    .map((l) => ({ id: l.id, name: l.name, settings: sanitizeLookSettings(l.settings) }));
  return [...BUILTIN_LOOKS, ...user];
}

/** A fresh id for a user-saved look. */
export function newLookId(): string {
  return `look-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}
