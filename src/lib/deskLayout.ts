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

/** Every card is one square, two side by side, or four: whatever is put next to each other lines up. */
const UNIT = 164;
export const DESK_GAP = 16;
const TWO = UNIT * 2 + DESK_GAP;
export const DESK_BOX: Record<DeskWidgetId, [width: number, height: number]> = {
  clock: [UNIT, UNIT], media: [TWO, UNIT], weather: [TWO, UNIT],
  bigclock: [TWO, UNIT], month: [TWO, UNIT], photo: [TWO, TWO], photo2: [UNIT, UNIT], photo3: [UNIT, UNIT],
  battery: [UNIT, UNIT], system: [TWO, UNIT], player: [TWO, TWO],
};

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

interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}
export function boxOf(id: DeskWidgetId, card: DeskCard): Box {
  const zoom = DESK_ZOOM[card.size];
  return { x: card.x, y: card.y, w: DESK_BOX[id][0] * zoom, h: DESK_BOX[id][1] * zoom };
}
const shownBoxes = (layout: DeskLayout, but: DeskWidgetId): Box[] => DESK_WIDGETS.filter((id) => id !== but && layout[id].shown).map((id) => boxOf(id, layout[id]));
/** `gap`: closer than this counts as touching. */
const touch = (a: Box, b: Box, gap: number) => a.x < b.x + b.w + gap && b.x < a.x + a.w + gap && a.y < b.y + b.h + gap && b.y < a.y + a.h + gap;

export interface Board {
  w: number;
  h: number;
  bar?: Insets;
}
const EDGE = 24;

/** A free place for a card: down the column at the right edge first (desktop icons sit on the left), then the next one. */
function freePlace(id: DeskWidgetId, layout: DeskLayout, board: Board): { x: number; y: number } {
  const bar = board.bar ?? NO_INSETS;
  const { w, h } = boxOf(id, layout[id]);
  const others = shownBoxes(layout, id);
  const top = bar.top + EDGE;
  const rows = [top, ...others.map((o) => o.y + o.h + DESK_GAP)].filter((y) => y >= top && y + h <= board.h - bar.bottom - EDGE / 2).sort((a, b) => a - b);
  for (let left = board.w - bar.right - EDGE - TWO; left >= bar.left; left -= TWO + DESK_GAP) {
    for (const y of rows) {
      // Two small ones share a row.
      for (const x of w <= UNIT ? [left, left + UNIT + DESK_GAP] : [left + TWO - Math.max(w, TWO)]) {
        if (x >= bar.left && !others.some((o) => touch({ x, y, w, h }, o, DESK_GAP - 1))) return { x, y };
      }
    }
  }
  return clampCard(board.w, top, w, h, board.w, board.h, 12, bar);
}

/** All shown cards in tidy columns, in menu order. */
export function arrange(layout: DeskLayout, board: Board): DeskLayout {
  const order: DeskWidgetId[] = ["bigclock", "weather", "media", "month", "clock", "battery", "system", "player", "photo", "photo2", "photo3"];
  const shown = order.filter((id) => layout[id].shown);
  const next = { ...layout };
  for (const id of shown) next[id] = { ...next[id], shown: false };
  for (const id of shown) next[id] = { ...next[id], ...freePlace(id, next, board), shown: true };
  return next;
}

/** Puts a hidden card on the board: where it was, unless another card lies there now. */
export function show(id: DeskWidgetId, layout: DeskLayout, board: Board): DeskLayout {
  const was = boxOf(id, layout[id]);
  const free = was.x + was.w <= board.w && was.y + was.h <= board.h && !shownBoxes(layout, id).some((o) => touch(was, o, 0));
  return { ...layout, [id]: { ...layout[id], ...(free ? null : freePlace(id, layout, board)), shown: true } };
}

/** A card being dragged takes hold of its neighbours: the same edge, or one gap beside them. */
export function snap(id: DeskWidgetId, x: number, y: number, layout: DeskLayout, reach = 9): { x: number; y: number } {
  const { w, h } = boxOf(id, layout[id]);
  const near = (v: number, to: number[]) => to.map((t) => [Math.abs(t - v), t]).filter(([d]) => d <= reach).sort((a, b) => a[0] - b[0])[0]?.[1] ?? v;
  const others = shownBoxes(layout, id).filter((o) => touch({ x, y, w, h }, o, DESK_GAP * 3));
  return {
    x: near(x, others.flatMap((o) => [o.x, o.x + o.w - w, o.x + o.w + DESK_GAP, o.x - w - DESK_GAP])),
    y: near(y, others.flatMap((o) => [o.y, o.y + o.h - h, o.y + o.h + DESK_GAP, o.y - h - DESK_GAP])),
  };
}

/** The same for every shown card at once: a card that has to move pushes its neighbours along. Px to the right. */
export function clearAll(layout: DeskLayout, boardW: number, aside: { left: number; right: number }): Partial<Record<DeskWidgetId, number>> {
  const cards = DESK_WIDGETS.filter((id) => layout[id].shown).map((id) => ({ id, ...boxOf(id, layout[id]) })).sort((a, b) => b.x + b.w - (a.x + a.w));
  const placed: (Box & { to: number })[] = [];
  const moves: Partial<Record<DeskWidgetId, number>> = {};
  for (const c of cards) {
    let to = c.x + clearOf(c.x, c.w, boardW, aside);
    for (const p of placed) {
      if (p.x >= c.x + c.w && c.y < p.y + p.h && p.y < c.y + c.h) to = Math.min(to, p.to - Math.min(DESK_GAP, p.x - c.x - c.w) - c.w);
    }
    if (to < c.x) to = Math.max(to, Math.min(c.x, aside.left > 0 ? aside.left + DESK_GAP : DESK_GAP));
    placed.push({ ...c, to });
    moves[c.id] = Math.round(to - c.x);
  }
  return moves;
}

/** The first-run arrangement: time, weather, music and the month in one column. The others wait in the « + » menu. */
export function defaultLayout(board: Board = { w: 1920, h: 1080 }): DeskLayout {
  const usual: DeskWidgetId[] = ["bigclock", "weather", "media", "month"];
  const all = Object.keys(DESK_BOX) as DeskWidgetId[];
  const cards = Object.fromEntries(all.map((id) => [id, { x: board.w, y: board.h, shown: usual.includes(id) && DESK_WIDGETS.includes(id), size: "m" }])) as DeskLayout;
  return arrange(cards, board);
}

/** The cards had other sizes until 1.1.15: the same ones stay on the board, in tidy columns. */
export function fromOldLayout(old: Partial<Record<string, Partial<DeskCard>>>, board: Board): DeskLayout {
  return arrange(withDefaults(old), board);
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
