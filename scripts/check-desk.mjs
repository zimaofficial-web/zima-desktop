// Desktop-widgets board layout: cards stay on the board, saved layouts merge over the defaults,
// and unknown / malformed entries are ignored.
import assert from "node:assert/strict";
import { DESK_WIDGETS, clampCard, defaultLayout, hasHidden, nextSize, withDefaults } from "../src/lib/deskLayout.ts";

// Default layout: every known card; clock, music and weather are shown, the rest wait in the menu.
const def = defaultLayout();
assert.deepEqual(Object.keys(def).sort(), [...DESK_WIDGETS].sort(), "defaults cover exactly the known widgets");
const usual = ["clock", "media", "weather"];
assert.ok(DESK_WIDGETS.every((id) => def[id].shown === usual.includes(id)), "the usual three are shown by default");
assert.equal(hasHidden(def), true, "the others can be added");

// clampCard keeps a card fully on the board with a margin, and never past the far edge.
const board = { w: 1920, h: 1080 };
const card = { w: 300, h: 140 };
assert.deepEqual(clampCard(-500, -500, card.w, card.h, board.w, board.h), { x: 12, y: 12 }, "off the top-left snaps to the margin");
const far = clampCard(99999, 99999, card.w, card.h, board.w, board.h);
assert.equal(far.x, board.w - card.w - 12, "clamped to the right margin");
assert.equal(far.y, board.h - card.h - 12, "clamped to the bottom margin");
const inside = clampCard(500, 400, card.w, card.h, board.w, board.h);
assert.deepEqual(inside, { x: 500, y: 400 }, "a card already inside is left where it is");

// A card bigger than a tiny board still gets a valid (margin) position, never NaN.
const tiny = clampCard(10, 10, 300, 140, 120, 90);
assert.ok(Number.isFinite(tiny.x) && Number.isFinite(tiny.y) && tiny.x >= 0 && tiny.y >= 0, "oversized card clamps to a finite spot");

// withDefaults merges a saved layout and ignores unknown ids / bad values.
const merged = withDefaults({ clock: { x: 700, y: 50, shown: false }, bogus: { x: 1, y: 1, shown: true }, weather: { x: "NaN" } });
assert.deepEqual(merged.clock, { x: 700, y: 50, shown: false, size: "m" }, "saved clock position + hidden flag kept, and a size from before sizes existed");
assert.equal(withDefaults({ month: { size: "l" } }).month.size, "l", "a saved size is kept");
assert.equal(withDefaults({ month: { size: "huge" } }).month.size, "m", "an unknown size falls back");
assert.deepEqual([nextSize("s"), nextSize("m"), nextSize("l")], ["m", "l", "s"], "the size button goes round");
assert.equal(merged.weather.x, def.weather.x, "a non-number x falls back to the default");
assert.ok(!("bogus" in merged), "unknown ids dropped");
assert.equal(hasHidden(merged), true, "a hidden card is reported");

// Null / undefined saved layout returns the defaults untouched.
assert.deepEqual(withDefaults(null), def, "null layout → defaults");
assert.deepEqual(withDefaults(undefined), def, "undefined layout → defaults");

console.log("desk: ok");
