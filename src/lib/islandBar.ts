// « Island as taskbar »: the bar itself is the Dynamic Island. Closed it is a small pill (IslandFace); it grows into a
// card (IslandCard: music, apps, controls) under the pointer, on a click, or when search / the Zima menu is summoned from the keyboard,
// and closes once the pointer has left and nothing is held open. The strip stays mounted (CSS hides it).

import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { prefersReducedMotion } from "../components/ui";
import { getHub } from "../engine/DataHub";
import { isHeld } from "./hitRegions";
import { subscribe } from "./ipc";
import { springEasing } from "./islandSpring";

/** Resting on the pill this long opens it: a cursor only crossing the screen edge does not. */
const OPEN_DELAY = 110;
const TICK = 150;

export type IslandPage = "music" | "apps" | "controls";
/** Radius of the open card. */
export const ISLAND_RADIUS = 30;
/** Away and idle for this many ticks: close. */
const AWAY_TICKS = 3;
/** Opened by a shortcut: time for the search field to take the keyboard before the pointer counts. */
const SUMMON_GRACE = 1500;

export function useIslandBar(pill: RefObject<HTMLDivElement | null>, enabled: boolean, busy: boolean): { open: boolean; openNow: () => void; page: IslandPage; setPage: (page: IslandPage) => void } {
  const [open, setOpen] = useState(false);
  const [page, setPage] = useState<IslandPage>("apps");
  const graceUntil = useRef(0);
  const busyRef = useRef(busy);
  busyRef.current = busy;

  // A click or the pointer opens on the music while some plays, on the apps otherwise.
  const openHere = useCallback(() => {
    setOpen((was) => {
      if (!was) setPage(getHub().media.status === "Playing" ? "music" : "apps");
      return true;
    });
  }, []);
  const openNow = openHere;
  /** Search or the Zima menu, from the keyboard: the page that holds them. */
  const summon = useCallback(() => {
    setPage("apps");
    graceUntil.current = Date.now() + SUMMON_GRACE;
    setOpen(true);
  }, []);

  useEffect(() => {
    const el = pill.current;
    if (!enabled || !el) return setOpen(false);
    let wait = 0;
    const enter = () => {
      window.clearTimeout(wait);
      wait = window.setTimeout(openHere, OPEN_DELAY);
    };
    const leave = () => window.clearTimeout(wait);
    el.addEventListener("pointerenter", enter);
    el.addEventListener("pointerleave", leave);
    const offs = [subscribe("search:summon", summon), subscribe("winkey:press", summon)];
    return () => {
      window.clearTimeout(wait);
      el.removeEventListener("pointerenter", enter);
      el.removeEventListener("pointerleave", leave);
      offs.forEach((off) => off());
    };
  }, [pill, enabled, openHere, summon]);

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

  return { open: enabled && open, openNow, page, setPage };
}

/**
 * Springs the island between its sizes: the pill, and one per page. Growing only unveils it (clip-path), so the page is
 * laid out once at its real size; shrinking animates the box, whose content is already the smaller one.
 */
export function useIslandMorph(pill: RefObject<HTMLDivElement | null>, enabled: boolean, view: string, edge: "top" | "bottom", radius: number): void {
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
    if (to.w >= from.w && to.h >= from.h) {
      const x = Math.max(0, (to.w - from.w) / 2);
      const y = Math.max(0, to.h - from.h);
      const inset = edge === "top" ? `0px ${x}px ${y}px` : `${y}px ${x}px 0px`;
      running.current = el.animate([{ clipPath: `inset(${inset} round ${Math.min(from.h / 2, radius)}px)` }, { clipPath: `inset(0px 0px 0px round ${Math.min(to.h / 2, radius)}px)` }], { duration: ms, easing });
      // The magnifier measured the icons while they were hidden: let it measure them again.
      running.current.onfinish = () => el.dispatchEvent(new Event("scroll"));
    } else {
      running.current = el.animate(
        [
          { width: `${from.w}px`, height: `${from.h}px`, overflow: "hidden" },
          { width: `${to.w}px`, height: `${to.h}px`, overflow: "hidden" },
        ],
        { duration: 300, easing: "cubic-bezier(0.3, 0, 0.1, 1)" },
      );
    }
  }, [pill, enabled, view, edge, radius]);
}
