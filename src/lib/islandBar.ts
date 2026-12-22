// « Island as taskbar »: the bar itself is the Dynamic Island. Closed it is a small pill (IslandFace); it opens into
// the whole taskbar under the pointer, on a click, or when search / the Zima menu is summoned from the keyboard,
// and closes once the pointer has left and nothing is held open. The strip stays mounted (CSS hides it).

import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { prefersReducedMotion } from "../components/ui";
import { isHeld } from "./hitRegions";
import { subscribe } from "./ipc";
import { springEasing } from "./islandSpring";

/** Resting on the pill this long opens it: a cursor only crossing the screen edge does not. */
const OPEN_DELAY = 110;
const TICK = 150;
/** Away and idle for this many ticks: close. */
const AWAY_TICKS = 3;
/** Opened by a shortcut: time for the search field to take the keyboard before the pointer counts. */
const SUMMON_GRACE = 1500;

export function useIslandBar(pill: RefObject<HTMLDivElement | null>, enabled: boolean, busy: boolean): { open: boolean; openNow: () => void } {
  const [open, setOpen] = useState(false);
  const graceUntil = useRef(0);
  const busyRef = useRef(busy);
  busyRef.current = busy;

  const openNow = useCallback(() => {
    graceUntil.current = Date.now() + SUMMON_GRACE;
    setOpen(true);
  }, []);

  useEffect(() => {
    const el = pill.current;
    if (!enabled || !el) return setOpen(false);
    let wait = 0;
    const enter = () => {
      window.clearTimeout(wait);
      wait = window.setTimeout(() => setOpen(true), OPEN_DELAY);
    };
    const leave = () => window.clearTimeout(wait);
    el.addEventListener("pointerenter", enter);
    el.addEventListener("pointerleave", leave);
    const offs = [subscribe("search:summon", openNow), subscribe("winkey:press", openNow)];
    return () => {
      window.clearTimeout(wait);
      el.removeEventListener("pointerenter", enter);
      el.removeEventListener("pointerleave", leave);
      offs.forEach((off) => off());
    };
  }, [pill, enabled, openNow]);

  useEffect(() => {
    if (!enabled || !open) return;
    let away = 0;
    const id = window.setInterval(() => {
      const keep = busyRef.current || isHeld() || Date.now() < graceUntil.current || pill.current?.matches(":hover");
      away = keep ? 0 : away + 1;
      if (away >= AWAY_TICKS) setOpen(false);
    }, TICK);
    return () => window.clearInterval(id);
  }, [pill, enabled, open]);

  return { open: enabled && open, openNow };
}

/**
 * Springs the pill between its closed and open sizes. Opening only unveils it (clip-path): the bar has its real width
 * at once, so the « fit the screen » pass never sees a half-open strip and shrinks widgets for nothing.
 */
export function useIslandMorph(pill: RefObject<HTMLDivElement | null>, enabled: boolean, open: boolean, edge: "top" | "bottom"): void {
  const size = useRef<{ w: number; h: number } | null>(null);
  const running = useRef<Animation | null>(null);

  useEffect(() => {
    const el = pill.current;
    if (!enabled || !el) {
      size.current = null;
      return;
    }
    const ro = new ResizeObserver(() => {
      if (running.current?.playState !== "running") size.current = { w: el.offsetWidth, h: el.offsetHeight };
    });
    ro.observe(el, { box: "border-box" });
    return () => ro.disconnect();
  }, [pill, enabled]);

  useLayoutEffect(() => {
    const el = pill.current;
    const from = size.current;
    if (!enabled || !el || !from) return;
    running.current?.cancel();
    const to = { w: el.offsetWidth, h: el.offsetHeight };
    size.current = to;
    if (prefersReducedMotion()) return;
    const { easing, ms } = springEasing(18, 0.8);
    if (open) {
      const x = Math.max(0, (to.w - from.w) / 2);
      const y = Math.max(0, to.h - from.h);
      const inset = edge === "top" ? `0px ${x}px ${y}px` : `${y}px ${x}px 0px`;
      running.current = el.animate([{ clipPath: `inset(${inset} round ${from.h / 2}px)` }, { clipPath: `inset(0px 0px 0px round ${to.h / 2}px)` }], { duration: ms, easing });
      // The magnifier measured the icons while they were hidden: let it measure them again.
      running.current.onfinish = () => el.dispatchEvent(new Event("scroll"));
    } else {
      running.current = el.animate(
        [
          { width: `${from.w}px`, height: `${from.h}px` },
          { width: `${to.w}px`, height: `${to.h}px` },
        ],
        { duration: 300, easing: "cubic-bezier(0.3, 0, 0.1, 1)" },
      );
    }
  }, [pill, enabled, open, edge]);
}
