// Pure layout maths for the desktop-widgets board — no DOM, no React — so it can be unit-tested.
// The board shows draggable cards (clock / now playing / weather); each card remembers where it was
// dropped and whether it is shown. Positions are CSS px from the board's top-left corner.

import { moduleAvailable } from "./platform";

export type DeskWidgetId = "clock" | "media" | "weather";

/** The cards the board offers, in menu order. */
export const DESK_WIDGETS: DeskWidgetId[] = (["clock", "media", "weather"] as const).filter((id) => moduleAvailable(id));

export interface DeskCard {
  /** CSS px from the board's left edge. */
  x: number;
  /** CSS px from the board's top edge. */
  y: number;
  shown: boolean;
}

export type DeskLayout = Record<DeskWidgetId, DeskCard>;

/** Keep a dropped card fully on the board, never under the very edge (`margin`). */
export function clampCard(x: number, y: number, cardW: number, cardH: number, boardW: number, boardH: number, margin = 12): { x: number; y: number } {
  const maxX = Math.max(margin, boardW - cardW - margin);
  const maxY = Math.max(margin, boardH - cardH - margin);
  return {
    x: Math.min(Math.max(x, margin), maxX),
    y: Math.min(Math.max(y, margin), maxY),
  };
}

/** The first-run arrangement: a tidy column down the top-RIGHT (desktop icons sit on the left), all shown.
 * These assume a ~1080p screen; the board clamps them onto smaller displays when it mounts. */
export function defaultLayout(): DeskLayout {
  return {
    clock: { x: 1520, y: 72, shown: true },
    media: { x: 1430, y: 196, shown: true },
    weather: { x: 1440, y: 340, shown: true },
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
    };
  }
  return base;
}

/** True when at least one card is hidden (so the board should offer an "add" button). */
export function hasHidden(layout: DeskLayout): boolean {
  return DESK_WIDGETS.some((id) => !layout[id].shown);
}
