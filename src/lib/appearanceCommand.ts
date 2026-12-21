// Prompt-to-configure: turn a short phrase typed in the search bar ("make it pink", "dock size 70",
// "corner radius 100", "dock to the top", "mono font", "dark theme", "island as taskbar") into a patch of
// Zima's existing appearance settings. Pure and deterministic — NO AI and NO code execution, only a fixed
// map to known settings — so it is safe and unit-testable. Returns null when nothing clearly matches.

import type { DockPosition, Settings, SizePreset, ThemeId, UiFont } from "../types/zima";
import { fold } from "./smartSearch";

const clamp = (n: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, n));

export interface AppearanceCommand {
  /** Human-readable summary for the result row, e.g. "Accent → pink". */
  label: string;
  /** The settings to merge (absolute values). */
  patch: Partial<Settings>;
  /** Set when the dock must move: applied via set_dock_position, not only a settings write. */
  position?: DockPosition;
}

export const DOCK_RADIUS_MIN = 8;
export const DOCK_RADIUS_MAX = 34;

const COLORS: Record<string, string> = {
  pink: "#ff2d9b", red: "#ff453a", orange: "#ff9f0a", amber: "#ffb340", gold: "#ffcf3f",
  yellow: "#ffd60a", lime: "#9be020", green: "#30d158", mint: "#63e6e2", teal: "#40c8e0",
  cyan: "#32ade6", sky: "#4aa8ff", blue: "#0a84ff", indigo: "#5e5ce6", purple: "#bf5af2",
  violet: "#8f5bff", magenta: "#ff375f", crimson: "#ff2d55", white: "#f5f5f7", silver: "#c7c7cc",
  gray: "#8e8e93", grey: "#8e8e93", black: "#1c1c1e",
};

const THEMES: Record<string, ThemeId> = {
  glass: "liquid-glass", matte: "matte-glass", white: "white", light: "white", beige: "beige",
  black: "black", dark: "black", obsidian: "obsidian", cobalt: "cobalt", purple: "purple",
  teal: "teal", frost: "frost", rose: "rose", orange: "orange", cerulean: "cerulean",
  transparent: "transparent", clear: "transparent",
};

const FONTS: Record<string, UiFont> = {
  system: "system", modern: "modern", inter: "modern", rounded: "rounded", round: "rounded",
  space: "space", grotesk: "space", mono: "mono", monospace: "mono", code: "mono",
  classic: "classic", serif: "serif",
};

function firstNumber(q: string): number | null {
  const m = q.match(/-?\d+(?:\.\d+)?/);
  return m ? Number(m[0]) : null;
}

function wordIn(q: string, word: string): boolean {
  return new RegExp(`\\b${word}\\b`).test(q);
}

/** 0..100 → a dock SizePreset. */
export function sizeFromPercent(n: number): SizePreset {
  const v = clamp(n, 0, 100);
  if (v < 30) return "xs";
  if (v < 55) return "compact";
  if (v < 85) return "medium";
  return "large";
}

/** 0..100 → a dock corner radius in px. */
export function radiusFromPercent(n: number): number {
  return Math.round(DOCK_RADIUS_MIN + (clamp(n, 0, 100) / 100) * (DOCK_RADIUS_MAX - DOCK_RADIUS_MIN));
}

function matchPosition(q: string): DockPosition | null {
  if (!/\b(dock|bar|taskbar)\b/.test(q) && !/\bmove\b/.test(q)) return null;
  if (wordIn(q, "top") || wordIn(q, "up")) return "top";
  if (wordIn(q, "bottom") || wordIn(q, "down")) return "bottom";
  if (wordIn(q, "left")) return "left";
  if (wordIn(q, "right")) return "right";
  return null;
}

function parseColor(q: string): { name: string; hex: string } | null {
  for (const [name, hex] of Object.entries(COLORS)) if (wordIn(q, name)) return { name, hex };
  return null;
}

function normalizeHex(h: string): string {
  const s = h.replace("#", "");
  const full = s.length === 3 ? s.split("").map((c) => c + c).join("") : s;
  return `#${full.toLowerCase()}`;
}

/** Parse a configuration phrase. Returns null unless an appearance intent is clearly present. */
export function parseAppearanceCommand(query: string): AppearanceCommand | null {
  const raw = query.trim();
  if (raw.length < 3) return null;
  const q = fold(raw);

  // Hex accent: "#f0f", "accent #0a84ff", "make it #ff2d9b".
  const hex = raw.match(/#(?:[0-9a-f]{3}|[0-9a-f]{6})\b/i);
  if (hex && /\b(colou?r|accent|make it|highlight|tint)\b/.test(q)) {
    const h = normalizeHex(hex[0]);
    return { label: `Accent → ${h}`, patch: { accent: h } };
  }

  // Dock position: "dock to the top", "move the dock left", "top dock".
  const pos = matchPosition(q);
  if (pos) return { label: `Dock → ${pos}`, patch: { position: pos }, position: pos };

  // Dock size: "dock size 70", "make the dock bigger", "smaller dock".
  if (/\b(dock|bar)\b/.test(q) && /\b(size|bigger|smaller|larger|big|small|huge|tiny|wide)\b/.test(q)) {
    const n = firstNumber(q);
    let size: SizePreset | null = null;
    if (n !== null) size = sizeFromPercent(n);
    else if (/\b(big|bigger|large|larger|huge|wide)\b/.test(q)) size = "large";
    else if (/\b(small|smaller|tiny|mini)\b/.test(q)) size = "xs";
    if (size) return { label: `Dock size → ${size}`, patch: { size } };
  }

  // Font: "mono font", "use the rounded font", "font space". Checked before corner radius because a
  // phrase like "rounded font" shares the word "rounded" with the radius rule.
  if (/\b(font|typeface)\b/.test(q)) {
    for (const [word, font] of Object.entries(FONTS)) if (wordIn(q, word)) return { label: `Font → ${font}`, patch: { uiFont: font } };
  }

  // Corner radius: "corner radius 100", "rounder corners", "square corners".
  if (/\b(corner|corners|radius|rounded|rounder|square|sharp)\b/.test(q)) {
    const n = firstNumber(q);
    let radius: number | null = null;
    if (n !== null) radius = radiusFromPercent(n);
    else if (/\b(round|rounder|rounded|circular|pill)\b/.test(q)) radius = DOCK_RADIUS_MAX;
    else if (/\b(square|sharp|sharper|boxy)\b/.test(q)) radius = DOCK_RADIUS_MIN;
    if (radius !== null) return { label: `Corner radius → ${radius}`, patch: { dockRadius: radius } };
  }

  // Island as taskbar / Dynamic Island.
  if (/\bisland\b/.test(q) && /\b(taskbar|task bar|launcher)\b/.test(q)) {
    const on = !/\b(off|disable|disabled|hide|no|remove)\b/.test(q);
    return { label: `Island as taskbar → ${on ? "on" : "off"}`, patch: on ? { islandTaskbar: true, dynamicIsland: true } : { islandTaskbar: false } };
  }
  if (/\b(dynamic island|the island|island)\b/.test(q) && /\b(on|off|enable|disable|show|hide|turn)\b/.test(q)) {
    const on = !/\b(off|disable|disabled|hide|no)\b/.test(q);
    return { label: `Dynamic Island → ${on ? "on" : "off"}`, patch: { dynamicIsland: on } };
  }

  // Named theme: "dark theme", "glass theme", "theme obsidian".
  if (/\btheme\b/.test(q)) {
    for (const [word, theme] of Object.entries(THEMES)) if (wordIn(q, word)) return { label: `Theme → ${theme}`, patch: { theme } };
  }

  // Accent colour by name: "make it pink", "accent blue", or the bare colour word.
  if (/\b(colou?r|accent|make it|highlight|tint)\b/.test(q) || COLORS[q] !== undefined) {
    const c = parseColor(q);
    if (c) return { label: `Accent → ${c.name}`, patch: { accent: c.hex } };
  }

  return null;
}
