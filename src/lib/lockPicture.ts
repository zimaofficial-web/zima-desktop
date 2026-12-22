// The user's wallpaper behind Zima's lock screen: the picture, how dark a veil it needs for white text, and its
// accent. Also the same background as a still picture, for Windows' own lock screen (what Win+L shows).

import { useEffect, useState } from "react";
import { paletteFrom, veilFor } from "./ambient";
import { ipc } from "./ipc";
import type { Settings } from "../types/zima";
import { LIGHT_INK, drawGreeting, drawWallpaper, jpegOf, type WallColors } from "./zimaWallpapers";

export type LockBackground = NonNullable<Settings["coverBackground"]>;

export interface LockWallpaper {
  url: string;
  veil: number;
  accent: string | null;
}

async function pictureUrl(): Promise<string | null> {
  const bytes = await ipc.wallpaperPicture();
  return bytes.byteLength ? URL.createObjectURL(new Blob([bytes], { type: "image/jpeg" })) : null;
}

/** The wallpaper as it is now, followed while shown. Null until read, and for one that can't be (a plain colour). */
export function useLockWallpaper(enabled: boolean): LockWallpaper | null {
  const [shown, setShown] = useState<LockWallpaper | null>(null);
  useEffect(() => {
    if (!enabled) return setShown(null);
    let alive = true;
    let stamp = "";
    let url = "";
    const read = async () => {
      const sample = await ipc.wallpaperSample();
      if (!alive || !sample || sample.stamp === stamp) return;
      const next = await pictureUrl();
      if (!next) return;
      if (!alive) return URL.revokeObjectURL(next);
      const old = url;
      stamp = sample.stamp;
      url = next;
      setShown({ url, veil: veilFor(sample.rgba), accent: paletteFrom(sample.rgba).accent });
      if (old) window.setTimeout(() => URL.revokeObjectURL(old), 2000);
    };
    // Every second until the first picture is there (10 tries: a plain colour has none), then only to follow changes.
    let tries = 0;
    let timer = 0;
    const run = async () => {
      await read().catch(() => undefined);
      if (alive) timer = window.setTimeout(() => void run(), !stamp && ++tries < 10 ? 1000 : 15_000);
    };
    void run();
    return () => {
      alive = false;
      window.clearTimeout(timer);
      if (url) URL.revokeObjectURL(url);
    };
  }, [enabled]);
  return shown;
}

/** The lock screen's background and greeting, without a clock: Windows draws its own, live, over the picture. */
export async function renderLockPicture(bg: LockBackground, colors: WallColors, w: number, h: number, greeting: string): Promise<Uint8Array> {
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const g = canvas.getContext("2d");
  if (!g) throw new Error("no canvas");
  const gradient = () => {
    const fill = g.createRadialGradient(w / 2, 0, 0, w / 2, 0, Math.hypot(w, h) * 1.1);
    fill.addColorStop(0, colors.raised);
    fill.addColorStop(1, colors.base);
    g.fillStyle = fill;
    g.fillRect(0, 0, w, h);
  };
  let veil = colors.dark ? 0.25 : 0.5;
  if (bg === "wallpaper") {
    gradient();
    const sample = await ipc.wallpaperSample();
    const url = sample && (await pictureUrl());
    // The wallpaper is there but wasn't handed over: try again later rather than leave a plain background for good.
    if (sample && !url) throw new Error("the wallpaper could not be read");
    if (sample && url) {
      try {
        const img = new Image();
        img.src = url;
        await img.decode();
        const k = Math.max(w / img.width, h / img.height);
        g.drawImage(img, (w - img.width * k) / 2, (h - img.height * k) / 2, img.width * k, img.height * k);
        veil = veilFor(sample.rgba);
      } finally {
        URL.revokeObjectURL(url);
      }
    }
  } else if (bg === "theme") gradient();
  else drawWallpaper(g, w, h, bg, colors, 0);
  g.fillStyle = `rgba(0, 0, 0, ${veil})`;
  g.fillRect(0, 0, w, h);
  drawGreeting(g, w, h, greeting, LIGHT_INK);
  return jpegOf(g);
}
