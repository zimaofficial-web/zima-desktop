// Pure layout maths for the desktop-widgets board — no DOM, no React — so it can be unit-tested.
// The board shows draggable cards; each card remembers where it was dropped, how big it is and whether it is shown.
// Positions are CSS px from the board's top-left corner.

import { moduleAvailable } from "./platform";

export type DeskWidgetId =
  | "clock" | "media" | "weather"
  | "bigclock" | "month" | "photo" | "photo2" | "photo3" | "battery" | "system" | "player";

/** The dock's own widgets, which some systems don't have; the other cards are made for the board and work anywhere. */
const FROM_DOCK: DeskWidgetId[] = ["clock", "media", "weather"];
const MADE_FOR_DESK: DeskWidgetId[] = ["bigclock", "month", "photo", "photo2", "photo3", "battery", "system", "player"];

/** The cards the board offers, in menu order. */
export const DESK_WIDGETS: DeskWidgetId[] = [...FROM_DOCK.filter((id) => moduleAvailable(id)), ...MADE_FOR_DESK];

export type DeskSize = "s" | "m" | "l";
export const DESK_SIZES: DeskSize[] = ["s", "m", "l"];
export const DESK_ZOOM: Record<DeskSize, number> = { s: 0.75, m: 1, l: 1.35 };
export const nextSize = (size: DeskSize): DeskSize => DESK_SIZES[(DESK_SIZES.indexOf(size) + 1) % DESK_SIZES.length];

export interface DeskCard {
  /** CSS px from the board's left edge. */
  x: number;
  /** CSS px from the board's top edge. */
  y: number;
  shown: boolean;
  size: DeskSize;
}

export type DeskLayout = Record<DeskWidgetId, DeskCard>;

/** What a bar covers of the board on each side, CSS px. */
export interface Insets {
  top: number;
  right: number;
  bottom: number;
  left: number;
}
const NO_INSETS: Insets = { top: 0, right: 0, bottom: 0, left: 0 };

/** The strip of the board under Zima's own bar. `always`: only when the bar never slides away (cards stay clear of it);
 * otherwise also when it comes and goes (the « + » button must not sit where it appears). Nothing when Windows already
 * keeps that space free: the board ends there. The closed island is small, cards may lie beside it. */
export function dockInsets(
  s: { position: string; autoHideDock: boolean; windowOverlap: string; islandTaskbar?: boolean; fullWidth: boolean; dockOffset: number } | null | undefined,
  barHeight: number,
  always: boolean,
): Insets {
  if (!s) return NO_INSETS;
  const side = s.position === "left" || s.position === "right";
  const island = !!s.islandTaskbar && !side;
  if (s.windowOverlap === "reserve" && !s.autoHideDock) return NO_INSETS;
  if (always && (island || s.autoHideDock)) return NO_INSETS;
  // A side bar is thicker (SIDE_SCALE in DockContainer), a full-width one sits flush with its edge.
  const depth = (side ? barHeight * 1.25 : barHeight) + (s.fullWidth && !side && !island ? 0 : s.dockOffset);
  const edge = s.position === "top" || side ? (s.position as "top" | "left" | "right") : "bottom";
  return { ...NO_INSETS, [edge]: Math.round(depth) };
}

/** Keep a dropped card fully on the board, never under the very edge (`margin`) nor under a bar (`bar`). */
export function clampCard(x: number, y: number, cardW: number, cardH: number, boardW: number, boardH: number, margin = 12, bar: Insets = NO_INSETS): { x: number; y: number } {
  const minX = margin + bar.left;
  const minY = margin + bar.top;
  const maxX = Math.max(minX, boardW - bar.right - cardW - margin);
  const maxY = Math.max(minY, boardH - bar.bottom - cardH - margin);
  return {
    x: Math.min(Math.max(x, minX), maxX),
    y: Math.min(Math.max(y, minY), maxY),
  };
}

/** How far a card moves along to keep clear of what stands at the sides of the screen (0: it is clear already). */
export function clearOf(x: number, cardW: number, boardW: number, aside: { left: number; right: number }, margin = 16): number {
  const minX = aside.left > 0 ? aside.left + margin : -Infinity;
  const maxX = aside.right > 0 ? boardW - aside.right - margin - cardW : Infinity;
  return Math.round(Math.max(Math.min(x, maxX), minX)) - Math.round(x);
}

/** The first-run arrangement: a tidy column down the top-RIGHT (desktop icons sit on the left) with the clock, music and
 * weather; the other cards wait in the « + » menu, each with its own place beside that column.
 * These assume a ~1080p screen; the board clamps them onto smaller displays when it mounts. */
export function defaultLayout(): DeskLayout {
  const at = (x: number, y: number, shown = false): DeskCard => ({ x, y, shown, size: "m" });
  return {
    clock: at(1520, 72, true),
    media: at(1430, 196, true),
    weather: at(1440, 340, true),
    bigclock: at(980, 72),
    month: at(1130, 280),
    photo: at(700, 72),
    photo2: at(700, 340),
    photo3: at(900, 340),
    battery: at(1130, 560),
    system: at(1430, 480),
    player: at(700, 620),
  };
}

/** Merge a saved (possibly partial or stale) layout over the defaults, dropping unknown ids. */
export function withDefaults(saved: Partial<Record<string, Partial<DeskCard>>> | null | undefined): DeskLayout {
  const base = defaultLayout();
  if (!saved) return base;
  for (const id of DESK_WIDGETS) {
    const s = saved[id];
    if (!s) continue;
    base[id] = {
      x: typeof s.x === "number" && Number.isFinite(s.x) ? s.x : base[id].x,
      y: typeof s.y === "number" && Number.isFinite(s.y) ? s.y : base[id].y,
      shown: typeof s.shown === "boolean" ? s.shown : base[id].shown,
      size: s.size && DESK_SIZES.includes(s.size) ? s.size : base[id].size,
    };
  }
  return base;
}

/** True when at least one card is hidden (so the board should offer an "add" button). */
export function hasHidden(layout: DeskLayout): boolean {
  return DESK_WIDGETS.some((id) => !layout[id].shown);
}
