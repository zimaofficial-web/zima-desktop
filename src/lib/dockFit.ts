// Dock fit: the bar never hides widgets off its end. When the widgets are wider than the screen allows (a 1366 or
// 1280 px laptop, a large dock size, many wide widgets), wide widgets are shown at 1x1, one at a time, until the bar
// fits. Display only: the saved layout keeps their real size, and they widen again when the screen, the layout,
// the dock size or the language changes and there is room.

import type { LayoutItem, Span } from "../types/zima";

/** Shrunk last: the search field is the one wide widget that is no use as an icon. */
const LAST = new Set(["search"]);

/**
 * The next widget to show at 1x1, or null when none is left. `sizesOf` gives a widget's allowed sizes.
 * From the end of the bar backwards (the start holds the apps), search last.
 */
export function nextToCompact(
  layout: LayoutItem[],
  compact: ReadonlySet<string>,
  sizesOf: (widgetId: string) => Span[] | undefined,
): string | null {
  const candidates = layout.filter((item) => {
    if (compact.has(item.instanceId) || item.span === "auto" || item.span === "1x1") return false;
    return sizesOf(item.widgetId)?.includes("1x1") ?? false;
  });
  const ordered = [...candidates.filter((i) => !LAST.has(i.widgetId)).reverse(), ...candidates.filter((i) => LAST.has(i.widgetId))];
  return ordered[0]?.instanceId ?? null;
}

/** The size a widget is shown at. */
export function shownSpan(item: LayoutItem, compact: ReadonlySet<string>): Span {
  return compact.has(item.instanceId) ? "1x1" : item.span;
}
