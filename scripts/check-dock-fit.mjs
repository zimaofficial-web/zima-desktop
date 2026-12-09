// Self-check for src/lib/dockFit.ts: node --import ./scripts/ts-resolve.mjs scripts/check-dock-fit.mjs
import assert from "node:assert/strict";
import { nextToCompact, shownSpan } from "../src/lib/dockFit.ts";

const sizes = { apps: ["auto"], search: ["1x1", "2x1", "3x1"], calendar: ["1x1", "2x1"], claude: ["1x1", "2x1"], clock: ["1x1"], weather: ["1x1", "2x1"] };
const sizesOf = (id) => sizes[id];
const item = (instanceId, widgetId, span) => ({ instanceId, widgetId, span });
const layout = [item("a", "apps", "auto"), item("s", "search", "3x1"), item("c", "claude", "2x1"), item("k", "clock", "1x1"), item("cal", "calendar", "2x1"), item("w", "weather", "2x1")];

// From the end backwards, search last, then nothing left.
const order = [];
const compact = new Set();
for (let id; (id = nextToCompact(layout, compact, sizesOf)); ) {
  order.push(id);
  compact.add(id);
}
assert.deepEqual(order, ["w", "cal", "c", "s"]);
assert.equal(nextToCompact(layout, compact, sizesOf), null);

// Display only: the layout keeps its sizes; the shown size is 1x1 for the compacted ones.
assert.equal(layout[1].span, "3x1");
assert.equal(shownSpan(layout[1], compact), "1x1");
assert.equal(shownSpan(layout[0], compact), "auto");
assert.equal(shownSpan(layout[1], new Set()), "3x1");

// A widget without a 1x1 size or an unknown widget is never picked.
assert.equal(nextToCompact([item("x", "unknown", "2x1"), item("a", "apps", "auto")], new Set(), sizesOf), null);
console.log("dock fit: ok");
