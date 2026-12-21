// Alarms & timers set from the search bar. Stored in localStorage so every Zima window sees the same list
// (one set for the whole PC); the main dock runs the watcher that fires each alarm's notification on time.
import { useEffect, useState } from "react";
import { useNow } from "./hooks";
export { parseAlarmCommand } from "./alarmParse";
export type { AlarmSpec, AlarmCommand } from "./alarmParse";

const KEY = "zima.alarms";
const CHANGED = "zima-alarms-changed";

export interface Alarm {
  id: string;
  at: number;
  label: string;
  kind: "timer" | "alarm";
}

export function readAlarms(): Alarm[] {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "[]") as Alarm[];
    return Array.isArray(v) ? v.filter((a) => a && typeof a.at === "number" && typeof a.id === "string") : [];
  } catch {
    return [];
  }
}

function write(list: Alarm[]) {
  if (list.length) localStorage.setItem(KEY, JSON.stringify(list));
  else localStorage.removeItem(KEY);
  window.dispatchEvent(new Event(CHANGED));
}

export function addAlarm(at: number, label: string, kind: "timer" | "alarm"): Alarm {
  const alarm: Alarm = { id: `${at}-${Math.random().toString(36).slice(2, 8)}`, at, label, kind };
  write([...readAlarms(), alarm].sort((a, b) => a.at - b.at));
  return alarm;
}

export function removeAlarm(id: string): void {
  write(readAlarms().filter((a) => a.id !== id));
}

export function clearAlarms(): void {
  write([]);
}

/** The pending alarms, soonest first; follows changes made in any Zima window. */
export function useAlarms(): Alarm[] {
  const [list, setList] = useState(readAlarms);
  useEffect(() => {
    const update = () => setList(readAlarms());
    const onStorage = (e: StorageEvent) => e.key === KEY && update();
    window.addEventListener(CHANGED, update);
    window.addEventListener("storage", onStorage);
    return () => {
      window.removeEventListener(CHANGED, update);
      window.removeEventListener("storage", onStorage);
    };
  }, []);
  return list;
}

/** Main dock only: fire each alarm whose time has arrived (once), remove it, and call `onFire`. */
export function useAlarmWatcher(enabled: boolean, onFire: (alarm: Alarm) => void): void {
  const list = useAlarms();
  const now = useNow(enabled && list.length ? 1000 : 0, true);
  useEffect(() => {
    if (!enabled || !list.length) return;
    const due = list.filter((a) => now >= a.at);
    if (!due.length) return;
    write(list.filter((a) => now < a.at));
    due.forEach(onFire);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `onFire` is a fresh closure each render
  }, [enabled, list, now]);
}
