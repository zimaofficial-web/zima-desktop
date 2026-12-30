// Desktop-widgets board layout: cards stay on the board, saved layouts merge over the defaults,
// and unknown / malformed entries are ignored.
import assert from "node:assert/strict";
import { DESK_GAP, DESK_WIDGETS, arrange, boxOf, clampCard, clearAll, clearOf, defaultLayout, dockInsets, fromOldLayout, hasHidden, nextSize, show, snap, withDefaults } from "../src/lib/deskLayout.ts";

// Default layout: every known card; clock, music and weather are shown, the rest wait in the menu.
const def = defaultLayout();
assert.deepEqual(Object.keys(def).sort(), [...DESK_WIDGETS].sort(), "defaults cover exactly the known widgets");
const usual = ["bigclock", "weather", "media", "month"];
assert.ok(DESK_WIDGETS.every((id) => def[id].shown === usual.includes(id)), "the usual four are shown by default");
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

// A bar that stays on screen keeps its strip: cards stop beside it, whichever edge it is on.
const dock = { position: "bottom", autoHideDock: false, windowOverlap: "float", islandTaskbar: false, fullWidth: false, dockOffset: 8 };
const none = { top: 0, right: 0, bottom: 0, left: 0 };
assert.deepEqual(dockInsets(dock, 48, true), { ...none, bottom: 56 });
assert.deepEqual(dockInsets({ ...dock, position: "left" }, 48, true), { ...none, left: 68 }, "a side bar is thicker");
assert.deepEqual(dockInsets({ ...dock, position: "top", fullWidth: true }, 48, true), { ...none, top: 48 }, "a full-width bar touches its edge");
assert.deepEqual(dockInsets({ ...dock, autoHideDock: true }, 48, true), none, "a bar that slides away leaves the board alone");
assert.deepEqual(dockInsets({ ...dock, autoHideDock: true }, 48, false), { ...none, bottom: 56 }, "but the « + » button stays above it");
assert.deepEqual(dockInsets({ ...dock, windowOverlap: "reserve" }, 48, false), none, "Windows already ends the board above it");
assert.deepEqual(dockInsets({ ...dock, position: "top", islandTaskbar: true }, 48, true), none, "the closed island leaves room on both sides");
assert.deepEqual(dockInsets(null, 48, false), none, "settings not read yet");
assert.deepEqual(clampCard(99999, 99999, 300, 140, 1920, 1080, 12, { ...none, bottom: 56 }), { x: 1608, y: 1080 - 56 - 140 - 12 });
assert.deepEqual(clampCard(0, 0, 300, 140, 1920, 1080, 12, { ...none, left: 68, top: 48 }), { x: 80, y: 60 });

// What stands at the sides after a click on the wallpaper: a card only moves when it would be covered.
assert.equal(clearOf(40, 300, 1920, { left: 100, right: 220 }), 76, "clear of the icons on the left");
assert.equal(clearOf(1600, 300, 1920, { left: 100, right: 220 }), -216, "clear of the windows on the right");
assert.equal(clearOf(800, 300, 1920, { left: 100, right: 220 }), 0, "a card in the middle stays");
assert.equal(clearOf(10, 300, 1920, { left: 0, right: 0 }), 0, "nothing at the sides: nothing moves");

// A second column gives way to the first.
{
  const two = withDefaults({ bigclock: { x: 912, y: 24, shown: true }, month: { x: 552, y: 24, shown: true }, weather: { x: 912, y: 204, shown: true }, media: { shown: false } });
  assert.deepEqual(clearAll(two, 1280, { left: 100, right: 220 }), { weather: -212, bigclock: -212, month: -212 });
  assert.deepEqual(Object.values(clearAll(two, 1280, { left: 0, right: 0 })), [0, 0, 0]);
}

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

// Whatever is shown, on any screen it fits: whole on the board, one gap apart, never on top of each other.
const apart = (layout, w, h) => {
  const boxes = DESK_WIDGETS.filter((id) => layout[id].shown).map((id) => boxOf(id, layout[id]));
  for (const [i, a] of boxes.entries()) {
    assert.ok(a.x >= 0 && a.y >= 0 && a.x + a.w <= w && a.y + a.h <= h, `on the board: ${JSON.stringify(a)}`);
    for (const b of boxes.slice(i + 1)) assert.ok(a.x >= b.x + b.w + DESK_GAP - 1 || b.x >= a.x + a.w + DESK_GAP - 1 || a.y >= b.y + b.h + DESK_GAP - 1 || b.y >= a.y + a.h + DESK_GAP - 1, `${JSON.stringify(a)} on ${JSON.stringify(b)}`);
  }
};
const everything = Object.fromEntries(DESK_WIDGETS.map((id) => [id, { ...def[id], shown: true }]));
for (const [w, h] of [[1920, 1040], [1536, 824], [2560, 1400]]) {
  apart(arrange(everything, { w, h }), w, h);
  apart(arrange({ ...everything, month: { ...everything.month, size: "l" }, clock: { ...everything.clock, size: "s" } }, { w: w + 700, h }), w + 700, h);
}
apart(defaultLayout({ w: 1366, h: 768, bar: { ...none, bottom: 56 } }), 1366, 712);
const old = fromOldLayout({ clock: { x: 1520, y: 72, shown: true }, media: { shown: false }, weather: { x: 1440, y: 100, shown: true, size: "l" } }, { w: 1920, h: 1080 });
apart(old, 1920, 1080);
assert.deepEqual([old.clock.shown, old.media.shown, old.weather.size, old.bigclock.shown], [true, false, "l", true], "an older board keeps what it showed");
// Shown again: where it was, or somewhere free.
assert.deepEqual(show("clock", withDefaults({ clock: { x: 100, y: 100, shown: false } }), { w: 1920, h: 1080 }).clock, { x: 100, y: 100, shown: true, size: "m" });
apart(show("clock", { ...def, clock: { ...def.weather, shown: false } }, { w: 1920, h: 1080 }), 1920, 1080);
// Dragged near another card: one gap beside it, edges in line. Far from any: left alone.
const c = def.weather;
assert.deepEqual(snap("clock", c.x - 164 - DESK_GAP + 6, c.y - 5, def), { x: c.x - 164 - DESK_GAP, y: c.y });
assert.deepEqual(snap("clock", 300, 700, def), { x: 300, y: 700 });

console.log("desk: ok");
