// Mouse and keyboard, turned into what a finger does on the phone. No DOM, so it can be checked on its own
// (scripts/check-phone-control.mjs).
import type { PhoneInput } from "./ipc";

export type Spot = [number, number];
export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** Where on the phone's picture (0..1), or null outside it. */
export function spotIn(box: Box, x: number, y: number): Spot | null {
  if (box.width <= 0 || box.height <= 0) return null;
  const at: Spot = [(x - box.left) / box.width, (y - box.top) / box.height];
  return at[0] < 0 || at[0] > 1 || at[1] < 0 || at[1] > 1 ? null : at;
}

const clamp = (v: number) => Math.min(1, Math.max(0, v));
const round = (v: number) => Math.round(v * 10000) / 10000;

/** One press of the mouse, from down to up: a tap, a long press or a swipe, as long as it took. */
export class Press {
  private path: Spot[];
  private started: number;
  constructor(at: Spot, started: number) {
    this.path = [at];
    this.started = started;
  }
  /** `box`: a swipe may end outside the picture; it stops at its edge. */
  move(box: Box, x: number, y: number) {
    const at: Spot = [clamp((x - box.left) / box.width), clamp((y - box.top) / box.height)];
    const last = this.path[this.path.length - 1];
    if (Math.hypot((at[0] - last[0]) * box.width, (at[1] - last[1]) * box.height) >= 3) this.path.push(at);
  }
  end(now: number): PhoneInput {
    let path = this.path;
    // Long and winding: every other point says as much.
    while (path.length > 120) path = path.filter((_, i) => i % 2 === 0 || i === path.length - 1);
    const ms = Math.round(Math.min(3000, Math.max(path.length > 1 ? 60 : 40, now - this.started)));
    return { do: "stroke", path: path.map(([x, y]): Spot => [round(x), round(y)]), ms };
  }
}

/** The wheel: a short swipe the other way, from under the pointer, never past the edges. */
export function scroll(at: Spot, dx: number, dy: number, box: Box): PhoneInput | null {
  const by = (d: number, size: number) => Math.max(-0.35, Math.min(0.35, -d / size));
  const [mx, my] = Math.abs(dy) >= Math.abs(dx) ? [0, by(dy, box.height)] : [by(dx, box.width), 0];
  if (Math.abs(mx) + Math.abs(my) < 0.01) return null;
  // Away from the very edges, where a swipe means « back » or « home ».
  const start = (v: number, move: number) => Math.min(0.92 - Math.max(0, move), Math.max(0.08 - Math.min(0, move), v));
  const from: Spot = [start(at[0], mx), start(at[1], my)];
  return { do: "stroke", path: [from, [from[0] + mx, from[1] + my]].map(([x, y]): Spot => [round(x), round(y)]), ms: 220 };
}

/** A key on the computer: text for the phone, one of its keys, or nothing (shortcuts stay with the computer). */
export function keyInput(e: { key: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean; altGraph?: boolean }): PhoneInput | null {
  if (!e.altGraph && (e.ctrlKey || e.metaKey || e.altKey)) return null;
  if (e.key === "Enter") return { do: "key", key: "enter" };
  if (e.key === "Backspace") return { do: "key", key: "erase" };
  if (e.key === "Escape") return { do: "key", key: "back" };
  return [...e.key].length === 1 ? { do: "text", text: e.key } : null;
}
