// Pure colour maths for « Tinted » app icons (no DOM, no React), so it can be unit-tested on its own.
// An icon is turned to grayscale, then each tone is mapped onto a dark → mid → pale accent ramp.

import { fromOklch, parseHex, toOklch } from "./ambient";

export type Tone = [number, number, number];

/** The three accent tones (shadow, mid, highlight), 0–255 — the ramp the former SVG #lb-tint filter used. */
export function tintTones(accent: string): { dark: Tone; mid: Tone; pale: Tone } {
  const rgb = (parseHex(accent) ?? [10, 132, 255]) as Tone;
  const base = toOklch(...rgb);
  const tone = (l: number): Tone => fromOklch({ l, c: Math.min(base.c, l > 0.85 ? 0.05 : 0.2), h: base.h });
  return { dark: tone(0.24), mid: rgb, pale: tone(0.95) };
}

/**
 * Map one grayscale value (0–255) for one channel onto the accent ramp, piecewise-linear
 * dark → mid → pale. Mirrors the 3-stop feComponentTransfer table of the old filter.
 */
export function rampValue(tones: { dark: Tone; mid: Tone; pale: Tone }, y: number, ch: 0 | 1 | 2): number {
  const t = Math.min(1, Math.max(0, y / 255));
  const v = t <= 0.5 ? tones.dark[ch] + (tones.mid[ch] - tones.dark[ch]) * (t / 0.5) : tones.mid[ch] + (tones.pale[ch] - tones.mid[ch]) * ((t - 0.5) / 0.5);
  return Math.round(Math.min(255, Math.max(0, v)));
}
