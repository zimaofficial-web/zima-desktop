// Focus timer: « focus 25 » turns Do not disturb on for that long and the clock tile counts down.
// Shared between every Zima window through localStorage (one session for the whole PC).
import { useEffect, useState } from "react";
import { patchSettings, useNow } from "./hooks";
export { formatLeft } from "./focusTime";

const KEY = "zima.focus";
const CHANGED = "zima-focus-changed";

export interface FocusSession {
  endsAt: number;
  minutes: number;
  /** Do not disturb was off before: turn it off again at the end. */
  restoreDnd: boolean;
}

export function readFocus(): FocusSession | null {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "null") as FocusSession | null;
    return v && typeof v.endsAt === "number" ? v : null;
  } catch {
    return null;
  }
}

function write(v: FocusSession | null) {
  if (v) localStorage.setItem(KEY, JSON.stringify(v));
  else localStorage.removeItem(KEY);
  window.dispatchEvent(new Event(CHANGED));
}

export async function startFocus(minutes: number): Promise<void> {
  const current = readFocus();
  let wasOff = current?.restoreDnd ?? false;
  await patchSettings((s) => {
    if (!current) wasOff = !s.doNotDisturb;
    return { ...s, doNotDisturb: true };
  });
  write({ endsAt: Date.now() + minutes * 60_000, minutes, restoreDnd: wasOff });
}

export async function stopFocus(): Promise<void> {
  const current = readFocus();
  write(null);
  if (current?.restoreDnd) await patchSettings((s) => ({ ...s, doNotDisturb: false }));
}

/** The running session, or null; follows changes made in any Zima window. */
export function useFocus(): FocusSession | null {
  const [session, setSession] = useState(readFocus);
  useEffect(() => {
    const update = () => setSession(readFocus());
    const onStorage = (e: StorageEvent) => e.key === KEY && update();
    window.addEventListener(CHANGED, update);
    window.addEventListener("storage", onStorage);
    return () => {
      window.removeEventListener(CHANGED, update);
      window.removeEventListener("storage", onStorage);
    };
  }, []);
  return session;
}

/** Main dock only: ends the session on time (Do not disturb back as it was) and calls `onDone`. */
export function useFocusWatcher(enabled: boolean, onDone: (minutes: number) => void): void {
  const session = useFocus();
  const now = useNow(session ? 1000 : 0, true);
  useEffect(() => {
    if (!enabled || !session || now < session.endsAt) return;
    void stopFocus().then(() => onDone(session.minutes));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `onDone` is a fresh closure each render
  }, [enabled, session, now]);
}
