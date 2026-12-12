// « Tinted » app icons, recoloured on a 2D canvas instead of a live SVG filter.
//
// The old approach set `filter: url(#lb-tint)` on every dock icon. Over the Liquid Glass themes'
// WebGL "curved GPU lens" surface, an SVG reference filter on many <img> elements crashes the
// WebView2 renderer on some Windows GPU drivers: the dock goes blank and WebView2 shows its own
// "Refresh" page. Pre-rendering the tinted PNG once per icon + accent keeps the exact tonal look
// (dark shadows, the accent in the mid-tones, a pale highlight) with no GPU filter at all, and it
// can never take the dock down: any failure falls back to the icon's own colours.

import { useEffect, useState } from "react";
import { rampValue, tintTones } from "./iconTintRamp";

// Current tint parameters, pushed from the theme engine. Components subscribe for re-render.
let current: { tinted: boolean; accent: string } = { tinted: false, accent: "#0A84FF" };
let version = 0;
const subs = new Set<() => void>();

/** Called by the theme engine whenever the icon style or accent changes. */
export function setTintParams(iconStyle: "original" | "tinted", accent: string): void {
  const tinted = iconStyle === "tinted";
  if (current.tinted === tinted && current.accent === accent) return;
  current = { tinted, accent };
  version++;
  for (const f of subs) f();
}

const cache = new Map<string, string>(); // `${accent}|${rawUrl}` -> tinted data URL
const CACHE_LIMIT = 128;

/** Recolour one icon on a canvas; resolves to the raw URL unchanged if anything goes wrong. */
function tintImage(rawUrl: string, accent: string): Promise<string> {
  const key = `${accent}|${rawUrl}`;
  const hit = cache.get(key);
  if (hit) return Promise.resolve(hit);
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const w = img.naturalWidth;
        const h = img.naturalHeight;
        if (!w || !h) return resolve(rawUrl);
        const canvas = document.createElement("canvas");
        canvas.width = w;
        canvas.height = h;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) return resolve(rawUrl);
        ctx.drawImage(img, 0, 0);
        const data = ctx.getImageData(0, 0, w, h);
        const px = data.data;
        const tones = tintTones(accent);
        for (let i = 0; i < px.length; i += 4) {
          if (px[i + 3] === 0) continue; // keep fully-transparent pixels
          const y = 0.299 * px[i] + 0.587 * px[i + 1] + 0.114 * px[i + 2];
          px[i] = rampValue(tones, y, 0);
          px[i + 1] = rampValue(tones, y, 1);
          px[i + 2] = rampValue(tones, y, 2);
        }
        ctx.putImageData(data, 0, 0);
        const out = canvas.toDataURL("image/png");
        if (cache.size >= CACHE_LIMIT) cache.delete(cache.keys().next().value as string);
        cache.set(key, out);
        resolve(out);
      } catch {
        resolve(rawUrl); // a tainted canvas or any error must never blank the dock
      }
    };
    img.onerror = () => resolve(rawUrl);
    img.src = rawUrl;
  });
}

/**
 * The URL to show for an icon: the raw icon when « Tinted » is off, otherwise its accent-tinted
 * version (the raw icon shows until the tinted one is ready, so an icon never flickers to a blank).
 */
export function useTintedIcon(rawUrl: string | null): string | null {
  const [, force] = useState(0);
  const [out, setOut] = useState<string | null>(rawUrl);
  useEffect(() => {
    const f = () => force((n) => n + 1);
    subs.add(f);
    return () => {
      subs.delete(f);
    };
  }, []);
  useEffect(() => {
    let alive = true;
    if (!rawUrl || !current.tinted) {
      setOut(rawUrl);
      return;
    }
    setOut(rawUrl);
    void tintImage(rawUrl, current.accent).then((u) => {
      if (alive) setOut(u);
    });
    return () => {
      alive = false;
    };
    // `version` re-runs this when the accent or icon style changes.
  }, [rawUrl, version]);
  return out;
}
