// « Ambiance Musique »: 2–3 dominant, harmonious colors from a cover-art thumbnail, calibrated in
// OKLCH so the glow behind the bar stays soft and never fights the text. Pure (no DOM): the dock
// samples the cover on an offscreen canvas and passes the RGBA pixels here.

export interface Oklch {
  l: number;
  c: number;
  h: number;
}

function linear(v: number): number {
  const c = v / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

/** sRGB (0–255) -> OKLCH (Björn Ottosson's OKLab matrices). */
export function toOklch(r: number, g: number, b: number): Oklch {
  const lr = linear(r);
  const lg = linear(g);
  const lb = linear(b);
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
  const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
  const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const B = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  const h = (Math.atan2(B, A) * 180) / Math.PI;
  return { l: L, c: Math.hypot(A, B), h: h < 0 ? h + 360 : h };
}

const BINS = 18;
/** Too dark, too light or too dull to carry an ambiance (blacks, whites, greys). */
const MIN_L = 0.28;
const MAX_L = 0.94;
const MIN_C = 0.05;
/** Picked hues are at least this far apart, so the glow is not three shades of one color. */
const MIN_HUE_GAP = 35;
/** Output calibration: balanced lightness, chroma capped so the glow stays soft. */
const OUT_L = 0.7;
const MAX_OUT_C = 0.16;

function hueGap(a: number, b: number): number {
  const d = Math.abs(a - b) % 360;
  return d > 180 ? 360 - d : d;
}

/**
 * Up to `max` dominant colors of an RGBA buffer, most prominent first. Vivid pixels weigh more than
 * dull ones; an empty array means the cover has no usable color (fall back to the neutral look).
 */
export function dominantColors(rgba: ArrayLike<number>, max = 3, raw = false): Oklch[] {
  const bins = Array.from({ length: BINS }, () => ({ w: 0, l: 0, c: 0, x: 0, y: 0 }));
  let total = 0;
  for (let i = 0; i + 3 < rgba.length; i += 4) {
    if (rgba[i + 3] < 200) continue;
    const p = toOklch(rgba[i], rgba[i + 1], rgba[i + 2]);
    if (p.l < MIN_L || p.l > MAX_L || p.c < MIN_C) continue;
    const bin = bins[Math.floor(p.h / (360 / BINS)) % BINS];
    const w = p.c;
    const rad = (p.h * Math.PI) / 180;
    bin.w += w;
    bin.l += p.l * w;
    bin.c += p.c * w;
    bin.x += Math.cos(rad) * w;
    bin.y += Math.sin(rad) * w;
    total += w;
  }
  if (total === 0) return [];
  const ranked = bins
    .filter((b) => b.w >= total * 0.06)
    .sort((a, b) => b.w - a.w)
    .map((b) => {
      const h = (Math.atan2(b.y, b.x) * 180) / Math.PI;
      return { l: b.l / b.w, c: b.c / b.w, h: h < 0 ? h + 360 : h };
    });
  const picked: Oklch[] = [];
  for (const color of ranked) {
    if (picked.length >= max) break;
    if (picked.every((p) => hueGap(p.h, color.h) >= MIN_HUE_GAP)) picked.push(color);
  }
  // `raw`: the colours as they are in the picture (the wallpaper theme calibrates them itself).
  return raw ? picked : picked.map((p) => ({ l: OUT_L, c: Math.min(p.c * 1.1, MAX_OUT_C), h: p.h }));
}

export function oklchCss(color: Oklch): string {
  return `oklch(${(color.l * 100).toFixed(1)}% ${color.c.toFixed(3)} ${color.h.toFixed(1)})`;
}

function gamma(v: number): number {
  const c = Math.min(1, Math.max(0, v));
  return c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055;
}

function linearRgb(l: number, c: number, h: number): [number, number, number] {
  const rad = (h * Math.PI) / 180;
  const a = c * Math.cos(rad);
  const b = c * Math.sin(rad);
  const l_ = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m_ = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s_ = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
    -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
    -0.0041960863 * l_ - 0.7034186147 * m_ + 1.707614701 * s_,
  ];
}

/**
 * OKLCH -> sRGB (0–255). A colour the screen can't show keeps its lightness and hue and loses chroma until it fits
 * (clipping each channel instead would shift the hue: a deep amber turned brick red).
 */
export function fromOklch({ l, c, h }: Oklch): [number, number, number] {
  const fits = (rgb: number[]) => rgb.every((v) => v >= -0.0001 && v <= 1.0001);
  let rgb = linearRgb(l, c, h);
  if (!fits(rgb)) {
    let lo = 0;
    let hi = c;
    for (let i = 0; i < 20; i++) {
      const mid = (lo + hi) / 2;
      if (fits(linearRgb(l, mid, h))) lo = mid;
      else hi = mid;
    }
    rgb = linearRgb(l, lo, h);
  }
  return rgb.map((v) => Math.round(gamma(v) * 255)) as [number, number, number];
}

export function toHex([r, g, b]: [number, number, number]): string {
  return `#${[r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("")}`.toUpperCase();
}

/** `#RRGGBB` (or `#RGB`) -> sRGB 0–255; null for anything else. */
export function parseHex(hex: string): [number, number, number] | null {
  const m = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return null;
  const v = m[1].length === 3 ? m[1].replace(/./g, (x) => x + x) : m[1];
  return [0, 2, 4].map((i) => parseInt(v.slice(i, i + 2), 16)) as [number, number, number];
}

// ---------------------------------------------------------------- « Your wallpaper »

export interface WallpaperPalette {
  /** The bar colour: the picture's main colour, deep (or pale on a bright picture) so text reads on it. */
  surface: string;
  /** The surface is light: dark ink on it. */
  light: boolean;
  /** Accent from the main colour; null for a black-and-white picture (the user's own accent stays). */
  accent: string | null;
  /** Glass tint (the shader's ambient palette), the same calibration as Ambiance Musique. */
  tints: string[];
}

/** The wallpaper colours from its RGBA thumbnail (src/lib/wallpaper.ts reads it from the backend). */
export function paletteFrom(rgba: ArrayLike<number>): WallpaperPalette {
  let sum = 0;
  let n = 0;
  for (let i = 0; i + 3 < rgba.length; i += 4) {
    sum += toOklch(rgba[i], rgba[i + 1], rgba[i + 2]).l;
    n++;
  }
  const average = n ? sum / n : 0.3;
  const light = average > 0.72;
  const [main] = dominantColors(rgba, 1, true);
  const surface = main
    ? { l: light ? 0.9 : 0.34, c: Math.min(main.c, light ? 0.045 : 0.11), h: main.h }
    : { l: light ? 0.92 : 0.3, c: 0, h: 0 };
  return {
    surface: toHex(fromOklch(surface)),
    light,
    accent: main ? toHex(fromOklch({ l: 0.66, c: Math.min(0.18, Math.max(0.09, main.c * 1.2)), h: main.h })) : null,
    tints: dominantColors(rgba, 3).map(oklchCss),
  };
}

/** How much black goes over the picture so that white text reads on it: little on a dark one, more on a bright one. */
export function veilFor(rgba: ArrayLike<number>): number {
  let sum = 0;
  let n = 0;
  for (let i = 0; i + 3 < rgba.length; i += 4) {
    sum += (0.2126 * rgba[i] + 0.7152 * rgba[i + 1] + 0.0722 * rgba[i + 2]) / 255;
    n++;
  }
  const brightness = n ? sum / n : 0.3;
  return Math.min(0.62, Math.max(0.18, 1 - 0.38 / Math.max(brightness, 0.01)));
}
