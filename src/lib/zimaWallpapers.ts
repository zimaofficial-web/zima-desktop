// Zima wallpapers: three designs drawn on a canvas in the theme's colours. Settings › Appearance sets one as the
// system wallpaper (redrawn when the theme or accent changes) and, on Windows, can play it slowly moving behind the
// desktop icons (the « wallpaper » window). `t` is time in seconds: 0 gives the still picture.

import { useEffect, useRef, useState } from "react";
import { THEMES, fontStackFor } from "../engine/ThemeEngine";
import type { Settings } from "../types/zima";
import { fromOklch, parseHex, toHex, toOklch } from "./ambient";
import { errorMessage, ipc } from "./ipc";

export type ZimaDesign = "flow" | "line" | "waves";
export const ZIMA_DESIGNS: ZimaDesign[] = ["flow", "line", "waves"];

export interface WallColors {
  base: string;
  /** A step lighter (dark base) or darker (light base) than `base`. */
  raised: string;
  ink: string;
  accent: string;
  second: string;
  third: string;
  dark: boolean;
}

const oklch = (l: number, c: number, h: number) => toHex(fromOklch({ l, c, h }));

/**
 * The colours of a Zima wallpaper from the theme's surface (a colour, or a see-through glass one: then a deep shade of
 * the accent) and the accent. The two extra colours sit either side of the accent's hue.
 */
export function wallColors(surface: string, dark: boolean, accent: string): WallColors {
  const a = toOklch(...(parseHex(accent) ?? [10, 132, 255]));
  const solid = parseHex(surface);
  const b = solid ? toOklch(...solid) : { l: dark ? 0.2 : 0.93, c: dark ? Math.min(a.c, 0.05) : 0.02, h: a.h };
  const isDark = b.l < 0.6;
  return {
    base: oklch(b.l, b.c, b.h),
    raised: oklch(isDark ? Math.min(b.l + 0.1, 0.5) : b.l - 0.06, Math.max(b.c, 0.03), b.h),
    ink: isDark ? "#F4F3F1" : "#17150F",
    accent: oklch(isDark ? 0.66 : 0.6, Math.max(a.c, 0.1), a.h),
    second: oklch(isDark ? 0.55 : 0.72, Math.max(a.c * 0.85, 0.09), a.h + 38),
    third: oklch(isDark ? 0.46 : 0.8, Math.max(a.c * 0.75, 0.08), a.h - 55),
    dark: isDark,
  };
}

function rgba(hex: string, alpha: number): string {
  const [r, g, b] = parseHex(hex) ?? [0, 0, 0];
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

/** Soft colour fields drifting like liquid. */
function flow(g: CanvasRenderingContext2D, w: number, h: number, c: WallColors, t: number): void {
  g.fillStyle = c.base;
  g.fillRect(0, 0, w, h);
  const big = Math.max(w, h);
  const blobs: [string, number, number, number, number, number][] = [
    // colour, x, y (0..1), radius (× size), drift speed, phase
    [c.accent, 0.22, 0.3, 0.62, 0.021, 0],
    [c.second, 0.78, 0.22, 0.55, 0.017, 1.7],
    [c.third, 0.62, 0.82, 0.6, 0.019, 3.1],
    [c.raised, 0.12, 0.88, 0.5, 0.013, 4.4],
    [c.accent, 0.92, 0.7, 0.34, 0.025, 5.2],
  ];
  for (const [color, x, y, r, speed, phase] of blobs) {
    const cx = (x + 0.07 * Math.sin(t * speed * 6.28 + phase)) * w;
    const cy = (y + 0.06 * Math.cos(t * speed * 5.1 + phase * 1.3)) * h;
    const radius = r * big * (1 + 0.05 * Math.sin(t * speed * 4 + phase));
    const grad = g.createRadialGradient(cx, cy, 0, cx, cy, radius);
    grad.addColorStop(0, rgba(color, c.dark ? 0.78 : 0.62));
    grad.addColorStop(0.55, rgba(color, c.dark ? 0.26 : 0.2));
    grad.addColorStop(1, rgba(color, 0));
    g.fillStyle = grad;
    g.fillRect(0, 0, w, h);
  }
  vignette(g, w, h, c);
}

/** The Zima mark: a long link line across the screen and the device dot travelling on it. */
function line(g: CanvasRenderingContext2D, w: number, h: number, c: WallColors, t: number): void {
  const bg = g.createLinearGradient(0, 0, w * 0.4, h);
  bg.addColorStop(0, c.raised);
  bg.addColorStop(1, c.base);
  g.fillStyle = bg;
  g.fillRect(0, 0, w, h);
  const glow = g.createRadialGradient(w * 0.7, h * 0.62, 0, w * 0.7, h * 0.62, Math.max(w, h) * 0.5);
  glow.addColorStop(0, rgba(c.accent, c.dark ? 0.22 : 0.16));
  glow.addColorStop(1, rgba(c.accent, 0));
  g.fillStyle = glow;
  g.fillRect(0, 0, w, h);
  const sway = Math.sin(t * 0.12) * h * 0.02;
  const p0 = { x: -w * 0.05, y: h * 0.74 };
  const p1 = { x: w * 0.3, y: h * 0.52 + sway };
  const p2 = { x: w * 0.62, y: h * 0.8 - sway };
  const p3 = { x: w * 1.05, y: h * 0.58 };
  const at = (u: number) => {
    const v = 1 - u;
    return {
      x: v ** 3 * p0.x + 3 * v * v * u * p1.x + 3 * v * u * u * p2.x + u ** 3 * p3.x,
      y: v ** 3 * p0.y + 3 * v * v * u * p1.y + 3 * v * u * u * p2.y + u ** 3 * p3.y,
    };
  };
  const stroke = (width: number, color: string, offset: number) => {
    g.beginPath();
    g.moveTo(p0.x, p0.y + offset);
    g.bezierCurveTo(p1.x, p1.y + offset, p2.x, p2.y + offset, p3.x, p3.y + offset);
    g.lineWidth = width;
    g.strokeStyle = color;
    g.lineCap = "round";
    g.stroke();
  };
  const unit = Math.min(w, h);
  stroke(unit * 0.003, rgba(c.ink, 0.16), unit * 0.035);
  stroke(unit * 0.005, rgba(c.ink, 0.7), 0);
  const dot = at(0.66 + 0.2 * Math.sin(t * 0.09));
  const halo = g.createRadialGradient(dot.x, dot.y, 0, dot.x, dot.y, unit * 0.07);
  halo.addColorStop(0, rgba(c.accent, 0.55));
  halo.addColorStop(1, rgba(c.accent, 0));
  g.fillStyle = halo;
  g.fillRect(dot.x - unit * 0.07, dot.y - unit * 0.07, unit * 0.14, unit * 0.14);
  g.beginPath();
  g.arc(dot.x, dot.y, unit * 0.014, 0, Math.PI * 2);
  g.fillStyle = c.accent;
  g.fill();
  vignette(g, w, h, c);
}

/** Layers of liquid rolling in at the bottom of the screen. */
function waves(g: CanvasRenderingContext2D, w: number, h: number, c: WallColors, t: number): void {
  const bg = g.createLinearGradient(0, 0, 0, h);
  bg.addColorStop(0, c.base);
  bg.addColorStop(1, c.raised);
  g.fillStyle = bg;
  g.fillRect(0, 0, w, h);
  const layers: [string, number, number, number, number][] = [
    // colour, alpha, height (0..1 from the top), amplitude (× h), speed
    [c.third, 0.55, 0.56, 0.05, 0.05],
    [c.second, 0.55, 0.64, 0.045, -0.07],
    [c.accent, 0.62, 0.72, 0.04, 0.09],
    [c.raised, 0.9, 0.84, 0.03, -0.06],
  ];
  layers.forEach(([color, alpha, top, amp, speed], i) => {
    g.beginPath();
    g.moveTo(0, h);
    const steps = 48;
    for (let s = 0; s <= steps; s++) {
      const x = (s / steps) * w;
      const u = s / steps;
      const y = top * h + amp * h * (Math.sin(u * Math.PI * (1.6 + i * 0.35) + t * speed * 6.28 + i) * 0.7 + Math.sin(u * Math.PI * 4.3 - t * speed * 4 + i * 2) * 0.3);
      g.lineTo(x, y);
    }
    g.lineTo(w, h);
    g.closePath();
    const fill = g.createLinearGradient(0, top * h - amp * h, 0, h);
    fill.addColorStop(0, rgba(color, alpha));
    fill.addColorStop(1, rgba(color, alpha * 0.55));
    g.fillStyle = fill;
    g.fill();
  });
  vignette(g, w, h, c);
}

function vignette(g: CanvasRenderingContext2D, w: number, h: number, c: WallColors): void {
  const v = g.createRadialGradient(w / 2, h / 2, Math.min(w, h) * 0.35, w / 2, h / 2, Math.hypot(w, h) * 0.62);
  v.addColorStop(0, "rgba(0, 0, 0, 0)");
  v.addColorStop(1, c.dark ? "rgba(0, 0, 0, 0.32)" : "rgba(0, 0, 0, 0.08)");
  g.fillStyle = v;
  g.fillRect(0, 0, w, h);
}

export function drawWallpaper(g: CanvasRenderingContext2D, w: number, h: number, design: ZimaDesign, colors: WallColors, t = 0): void {
  (design === "line" ? line : design === "waves" ? waves : flow)(g, w, h, colors, t);
}

/**
 * The Zima mark (design/logo/new): the slanted Z and the link line in `ink`, the device dot in Zima blue, `size`
 * pixels high with its top-left corner at `x, y`.
 */
export function drawZimaMark(g: CanvasRenderingContext2D, x: number, y: number, size: number, ink: string): void {
  // The mark's own box in its 512-unit drawing (see BrandGlyph): x 28..464, y 92..438.
  const k = size / 346;
  g.save();
  g.translate(x - 28 * k, y - 92 * k);
  g.scale(k, k);
  g.save();
  g.translate(70, 0);
  g.transform(1, 0, Math.tan((-16 * Math.PI) / 180), 1, 0, 0);
  g.strokeStyle = ink;
  g.lineWidth = 46;
  g.lineJoin = "miter";
  g.miterLimit = 10;
  g.lineCap = "square";
  g.stroke(new Path2D("M150 122 H340 L160 290 H352"));
  g.fillStyle = ink;
  g.fill(new Path2D("M151 267 L58 313 L200 313 Z"));
  g.restore();
  g.fillStyle = ink;
  g.fill(new Path2D("M60 408 Q258 362 452 318 Q258 376 60 412 Z"));
  g.fillStyle = "#3D9BFF";
  g.beginPath();
  g.arc(256, 398, 32, 0, Math.PI * 2);
  g.fill();
  g.restore();
}

/**
 * A still picture of `design` at `w` × `h` pixels, as JPEG bytes (what the system wallpaper is set to). `logo` adds the
 * Zima mark in the top-left corner (the lock screen picture: Windows puts its clock in the middle and its own
 * controls along the bottom, so that corner stays free).
 */
export async function renderWallpaper(
  design: ZimaDesign,
  colors: WallColors,
  w: number,
  h: number,
  logo = false,
  greeting = "",
  clock?: { mode: "digital" | "analog"; at: Date; fontFamily?: string },
): Promise<Uint8Array> {
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const g = canvas.getContext("2d");
  if (!g) throw new Error("no canvas");
  drawWallpaper(g, w, h, design, colors, 0);
  // A baked clock, low-centre so it clears Windows' own clock (top centre) and sign-in (bottom). Note: the
  // lock picture is a still image Windows does not refresh, so this shows the time it was last set — the host
  // refreshes it each minute while unlocked; Windows' own live clock stays on top.
  if (clock) drawLockClock(g, w, h, clock.mode, clock.at, colors.ink, clock.fontFamily);
  if (logo) {
    const size = Math.round(h * 0.065);
    g.globalAlpha = 0.9;
    drawZimaMark(g, Math.round(h * 0.05), Math.round(h * 0.05), size, colors.ink);
    g.globalAlpha = 1;
  }
  // A personal greeting, baked low-centre so it clears Windows' own clock (top) and spotlight tips (corner).
  const line = greeting.trim().slice(0, 48);
  if (line) {
    const fontPx = Math.round(h * 0.03);
    g.font = `600 ${fontPx}px "Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif`;
    g.textAlign = "center";
    g.textBaseline = "alphabetic";
    const x = Math.round(w / 2);
    const y = Math.round(h * 0.84);
    g.save();
    g.shadowColor = "rgba(0,0,0,0.45)";
    g.shadowBlur = Math.round(fontPx * 0.5);
    g.shadowOffsetY = Math.round(fontPx * 0.08);
    g.globalAlpha = 0.95;
    g.fillStyle = colors.ink;
    g.fillText(line, x, y);
    g.restore();
  }
  // A little grain so the gradients never band on 8-bit screens.
  const grain = g.getImageData(0, 0, w, h);
  const d = grain.data;
  for (let i = 0; i < d.length; i += 4) {
    const n = (Math.random() - 0.5) * 5;
    d[i] += n;
    d[i + 1] += n;
    d[i + 2] += n;
  }
  g.putImageData(grain, 0, 0);
  const blob = await new Promise<Blob | null>((r) => canvas.toBlob(r, "image/jpeg", 0.93));
  if (!blob) throw new Error("could not encode the wallpaper");
  return new Uint8Array(await blob.arrayBuffer());
}

/** Draw a clock (digital or analog) baked into the lock picture, centred at ~60% height so it clears Windows' own UI. */
function drawLockClock(g: CanvasRenderingContext2D, w: number, h: number, mode: "digital" | "analog", at: Date, ink: string, fontFamily?: string): void {
  const cx = Math.round(w / 2);
  const cy = Math.round(h * 0.6);
  g.save();
  g.shadowColor = "rgba(0,0,0,0.45)";
  if (mode === "digital") {
    const fontPx = Math.round(h * 0.13);
    let hr = at.getHours();
    const use12 = (new Intl.DateTimeFormat(undefined, { hour: "numeric" }).resolvedOptions().hour12 ?? true);
    const suffix = use12 ? (hr < 12 ? " AM" : " PM") : "";
    if (use12) hr = hr % 12 === 0 ? 12 : hr % 12;
    const time = `${use12 ? hr : String(hr).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`;
    g.font = `650 ${fontPx}px ${fontFamily ?? '"Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif'}`;
    g.textAlign = "center";
    g.textBaseline = "middle";
    g.shadowBlur = Math.round(fontPx * 0.4);
    g.fillStyle = ink;
    g.fillText(time + suffix, cx, cy);
  } else {
    const r = Math.round(h * 0.12);
    g.lineCap = "round";
    g.shadowBlur = Math.round(r * 0.12);
    // dial
    g.strokeStyle = ink;
    g.globalAlpha = 0.25;
    g.lineWidth = Math.max(2, r * 0.02);
    g.beginPath();
    g.arc(cx, cy, r, 0, Math.PI * 2);
    g.stroke();
    g.globalAlpha = 1;
    for (let i = 0; i < 12; i++) {
      const a = (i * 30 - 90) * (Math.PI / 180);
      const outer = r - r * 0.06;
      const inner = r - r * (i % 3 === 0 ? 0.2 : 0.14);
      g.globalAlpha = i % 3 === 0 ? 0.9 : 0.4;
      g.lineWidth = i % 3 === 0 ? r * 0.025 : r * 0.016;
      g.beginPath();
      g.moveTo(cx + Math.cos(a) * inner, cy + Math.sin(a) * inner);
      g.lineTo(cx + Math.cos(a) * outer, cy + Math.sin(a) * outer);
      g.stroke();
    }
    g.globalAlpha = 1;
    const hand = (angle: number, len: number, width: number) => {
      const a = (angle - 90) * (Math.PI / 180);
      g.lineWidth = width;
      g.beginPath();
      g.moveTo(cx, cy);
      g.lineTo(cx + Math.cos(a) * len, cy + Math.sin(a) * len);
      g.stroke();
    };
    const hh = at.getHours() % 12;
    const mm = at.getMinutes();
    hand(hh * 30 + mm * 0.5, r * 0.5, r * 0.045);
    hand(mm * 6, r * 0.72, r * 0.032);
    g.beginPath();
    g.arc(cx, cy, r * 0.04, 0, Math.PI * 2);
    g.fillStyle = ink;
    g.fill();
  }
  g.restore();
}

/**
 * The colours for the user's theme and accent. The « Your wallpaper » theme reads its colours from the wallpaper, so
 * there the picture follows the accent alone (otherwise each would keep repainting the other).
 */
export function settingsWallColors(s: Pick<Settings, "theme" | "accent">): WallColors {
  const theme = THEMES[s.theme] ?? THEMES["liquid-glass"];
  return wallColors(s.theme === "wallpaper" ? "transparent" : theme.surface, theme.scheme === "dark", s.accent);
}

const LAST_KEY = "zima.wallpaper.applied";

/**
 * Main dock only: keeps the system wallpaper on the chosen Zima design, redrawn when the theme, accent or screen
 * changes (once per change: what was applied is remembered across restarts). `onError` gets a readable message.
 */
/** The moving (live) wallpaper is temporarily disabled: its desktop overlay can make clicks stop
 *  working on some Windows builds. Zima never activates it while this is false, and turns off any one an
 *  earlier build left running. Flip to true (and un-hide the Settings toggle) to bring it back. */
export const LIVE_WALLPAPER_ENABLED = false;

export function useZimaWallpaperSync(s: Settings | null, enabled: boolean, onError: (msg: string) => void): void {
  const design = s?.zimaWallpaper ?? "";
  const theme = s?.theme;
  const accent = s?.accent;
  const live = s?.liveWallpaper ?? false;
  const report = useRef(onError);
  report.current = onError;
  useEffect(() => {
    if (!enabled || !theme || !accent) return;
    if (!design) {
      localStorage.removeItem(LAST_KEY);
      return;
    }
    const dpr = window.devicePixelRatio || 1;
    const w = Math.min(3840, Math.round(window.screen.width * dpr));
    const h = Math.min(2400, Math.round(window.screen.height * dpr));
    const colors = settingsWallColors({ theme, accent });
    const key = JSON.stringify([design, colors, w, h]);
    if (localStorage.getItem(LAST_KEY) === key) return;
    // A moment's wait: dragging the accent picker sends many colours.
    const timer = window.setTimeout(() => {
      renderWallpaper(design, colors, w, h)
        .then((jpeg) => ipc.setWallpaper(jpeg))
        .then(() => localStorage.setItem(LAST_KEY, key))
        .catch((e) => report.current(errorMessage(e)));
    }, 700);
    return () => window.clearTimeout(timer);
  }, [enabled, design, theme, accent]);
  // The moving one, behind the icons (Windows), while a design is chosen and « Moving » is on.
  // Disabled for now (see LIVE_WALLPAPER_ENABLED): we always ask for it off, which also destroys any
  // overlay an earlier build left running and frees the desktop.
  useEffect(() => {
    if (!enabled) return;
    void ipc.liveWallpaper(LIVE_WALLPAPER_ENABLED && !!design && live).catch(() => undefined);
  }, [enabled, design, live]);
}

const LOCK_KEY = "zima.lockscreen.applied";

/**
 * Main dock only, Windows: keeps the lock screen picture on the chosen Zima design (with the mark when asked), redrawn
 * when the theme or accent changes, and Windows' tips off or back. Windows keeps the lock screen and the sign-in.
 */
export function useLockScreenSync(s: Settings | null, enabled: boolean, onError: (msg: string) => void): void {
  const design = s?.lockScreen ?? "";
  const logo = s?.lockScreenLogo ?? true;
  const clean = s?.lockScreenClean ?? false;
  const greeting = s?.lockScreenGreeting ?? "";
  const clock = s?.lockScreenClock ?? "off";
  const uiFont = s?.uiFont;
  const theme = s?.theme;
  const accent = s?.accent;
  const report = useRef(onError);
  report.current = onError;
  // With a baked clock, re-render every minute so the still picture is current when the user locks.
  const [minute, setMinute] = useState(() => Math.floor(Date.now() / 60000));
  useEffect(() => {
    if (!enabled || clock === "off" || !design) return;
    const id = window.setInterval(() => setMinute(Math.floor(Date.now() / 60000)), 60000);
    return () => window.clearInterval(id);
  }, [enabled, clock, design]);
  useEffect(() => {
    if (!enabled || !theme || !accent) return;
    if (!design) {
      if (localStorage.getItem(LOCK_KEY)) {
        localStorage.removeItem(LOCK_KEY);
        void ipc.restoreLockScreen().catch(() => undefined);
      }
      return;
    }
    const dpr = window.devicePixelRatio || 1;
    const w = Math.min(3840, Math.round(window.screen.width * dpr));
    const h = Math.min(2400, Math.round(window.screen.height * dpr));
    const colors = settingsWallColors({ theme, accent });
    const clockArg = clock === "off" ? undefined : ({ mode: clock, at: new Date(), fontFamily: fontStackFor(uiFont) } as const);
    // The minute is part of the key only when a clock is baked, so a plain lock picture isn't redrawn each minute.
    const key = JSON.stringify([design, logo, greeting, clock, clock === "off" ? 0 : minute, colors, w, h]);
    if (localStorage.getItem(LOCK_KEY) === key) return;
    const timer = window.setTimeout(() => {
      renderWallpaper(design, colors, w, h, logo, greeting, clockArg)
        .then((jpeg) => ipc.setLockScreen(jpeg))
        .then(() => localStorage.setItem(LOCK_KEY, key))
        .catch((e) => report.current(errorMessage(e)));
    }, 900);
    return () => window.clearTimeout(timer);
  }, [enabled, design, logo, greeting, clock, uiFont, minute, theme, accent]);
  const cleanApplied = useRef<boolean | null>(null);
  useEffect(() => {
    if (!enabled || cleanApplied.current === clean) return;
    // Not on the first start with it off: there is nothing of Zima's to undo then.
    if (cleanApplied.current === null && !clean) {
      cleanApplied.current = clean;
      return;
    }
    cleanApplied.current = clean;
    void ipc.setLockScreenClean(clean).catch((e) => report.current(errorMessage(e)));
  }, [enabled, clean]);
}

/**
 * The design drawn moving on a canvas. `speed` 1 is the wallpaper's own pace (slow); previews run faster so the motion
 * shows. `scale` < 1 draws fewer pixels (the soft designs don't need them) and stretches them back.
 */
export function useMovingWallpaper(canvas: React.RefObject<HTMLCanvasElement | null>, design: ZimaDesign, colors: WallColors, opts: { fps: number; speed: number; scale: number }): void {
  const key = JSON.stringify(colors);
  useEffect(() => {
    const el = canvas.current;
    const g = el?.getContext("2d");
    if (!el || !g) return;
    const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    let frame = 0;
    let last = 0;
    const start = performance.now() - 40_000; // mid-motion from the first frame
    const draw = (now: number) => {
      frame = requestAnimationFrame(draw);
      if (now - last < 1000 / opts.fps || document.visibilityState !== "visible") return;
      last = now;
      const w = Math.max(1, Math.round(el.clientWidth * (window.devicePixelRatio || 1) * opts.scale));
      const h = Math.max(1, Math.round(el.clientHeight * (window.devicePixelRatio || 1) * opts.scale));
      if (el.width !== w || el.height !== h) {
        el.width = w;
        el.height = h;
      }
      drawWallpaper(g, w, h, design, colors, still ? 40 : ((now - start) / 1000) * opts.speed);
      if (still) cancelAnimationFrame(frame);
    };
    frame = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(frame);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- colours compared by value
  }, [canvas, design, key, opts.fps, opts.speed, opts.scale]);
}
