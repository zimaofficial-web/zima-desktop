// « Your wallpaper »: Zima's colours read from the desktop picture. The backend hands over a 32 × 32 thumbnail
// (src-tauri/src/wallpaper.rs) and a stamp that changes with the picture; this turns it into a bar colour, an accent
// and a glass tint, and tells every part of this window when they change.

import { useEffect, useSyncExternalStore } from "react";
import { setWallpaperPalette } from "../engine/ThemeEngine";
import { paletteFrom, type WallpaperPalette } from "./ambient";

export type { WallpaperPalette };
import { ipc } from "./ipc";

/** How often the picture is checked while a wallpaper colour is in use. Cheap: the backend decodes only on change. */
const POLL_MS = 8_000;

let palette: WallpaperPalette | null = null;
let stamp = "";
const listeners = new Set<() => void>();

function publish(next: WallpaperPalette | null): void {
  palette = next;
  setWallpaperPalette(next);
  listeners.forEach((l) => l());
}

async function refresh(): Promise<void> {
  const sample = await ipc.wallpaperSample().catch(() => null);
  const next = sample?.stamp ?? "";
  if (next === stamp) return;
  stamp = next;
  publish(sample ? paletteFrom(sample.rgba) : null);
}

/** Keeps this window's wallpaper colours current while `enabled` (the wallpaper theme or tint is chosen). */
export function useWallpaperSync(enabled: boolean): void {
  useEffect(() => {
    if (!enabled) return;
    void refresh();
    const timer = window.setInterval(() => document.visibilityState === "visible" && void refresh(), POLL_MS);
    return () => window.clearInterval(timer);
  }, [enabled]);
}

/** The current wallpaper colours (null until read, or when the picture can't be read); re-renders on change. */
export function useWallpaperPalette(): WallpaperPalette | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => palette,
  );
}

/** The wallpaper colours are in use: the « Your wallpaper » theme or glass tint. */
export const usesWallpaper = (s: { theme?: string; glassTint?: string } | null | undefined): boolean =>
  s?.theme === "wallpaper" || s?.glassTint === "wallpaper";
