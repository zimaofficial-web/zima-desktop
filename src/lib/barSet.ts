// What stays on the bar, per Look. Every widget of the layout is either on the bar or in the Controls card (one button
// at the end of the bar): nothing is removed. Each Look starts from its own short set and remembers the user's changes
// (`settings.barSets`, keyed by Look id). Pure, so it is unit-checkable (scripts/check-bar-set.mjs).

import type { Settings } from "../types/zima";
import { BUILTIN_LOOKS } from "./looks";

type BarSettings = Pick<Settings, "look" | "barSets" | "theme" | "position" | "dockRadius">;

const SETS: Record<string, readonly string[]> = {
  "builtin.zima": ["apps", "search", "media", "weather", "phone", "clock"],
  "builtin.notch": ["apps", "clock"],
  "builtin.cupertino": ["apps"],
  "builtin.midnight": ["apps", "clock"],
  "builtin.clean": ["apps", "wifi", "volume", "clock"],
};
const DEFAULT_LOOK = "builtin.zima";

/** The Look last picked; for settings from before it was kept, the built-in one they look like. */
export function currentLook(s: BarSettings): string {
  if (s.look) return s.look;
  const like = BUILTIN_LOOKS.find(({ settings: l }) => l.theme === s.theme && l.position === s.position && l.dockRadius === s.dockRadius);
  return like?.id ?? DEFAULT_LOOK;
}

export function barSet(s: BarSettings): readonly string[] {
  const look = currentLook(s);
  return s.barSets?.[look] ?? SETS[look] ?? SETS[DEFAULT_LOOK];
}

/** Put a widget on the bar, or in Controls, for the current Look only. */
export function withOnBar<T extends BarSettings>(s: T, widgetIds: string[], on: boolean): T {
  const rest = barSet(s).filter((id) => !widgetIds.includes(id));
  return { ...s, barSets: { ...s.barSets, [currentLook(s)]: on ? [...rest, ...widgetIds] : rest } };
}

/**
 * On the bar right now? The apps always are (a taskbar without them is none). Music and the phone take their place
 * only while there is something to show, and wait in Controls otherwise.
 */
export function onBarNow(widgetId: string, set: readonly string[], now: { music: boolean; phone: boolean }): boolean {
  if (widgetId === "apps") return true;
  if (!set.includes(widgetId)) return false;
  if (widgetId === "media") return now.music;
  if (widgetId === "phone") return now.phone;
  return true;
}
