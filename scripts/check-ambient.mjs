// Self-check for src/lib/ambient.ts (Node >= 23 strips the TypeScript types): node scripts/check-ambient.mjs
import assert from "node:assert/strict";
import { dominantColors, fromOklch, paletteFrom, parseHex, toHex, toOklch } from "../src/lib/ambient.ts";

const fill = (pixels) => new Uint8ClampedArray(pixels.flatMap(([r, g, b, n]) => Array.from({ length: n }, () => [r, g, b, 255]).flat()));

// Pure red / blue land at their known OKLab hues.
assert.ok(Math.abs(toOklch(255, 0, 0).h - 29.2) < 1);
assert.ok(Math.abs(toOklch(0, 0, 255).h - 264.1) < 1);

// Black, white and grey covers carry no ambiance.
assert.deepEqual(dominantColors(fill([[0, 0, 0, 50], [255, 255, 255, 50], [128, 128, 128, 50]])), []);

// A mostly orange cover with a blue accent: orange first, blue second, greys ignored.
const picked = dominantColors(fill([[240, 120, 30, 600], [30, 90, 230, 250], [20, 20, 20, 900]]));
assert.equal(picked.length, 2);
assert.ok(picked[0].h > 40 && picked[0].h < 70, `orange hue, got ${picked[0].h}`);
assert.ok(picked[1].h > 240 && picked[1].h < 275, `blue hue, got ${picked[1].h}`);
// Calibrated: fixed lightness, soft chroma.
assert.ok(picked.every((c) => c.l === 0.7 && c.c <= 0.16));

// Two near-identical hues collapse into one color.
assert.equal(dominantColors(fill([[220, 40, 40, 300], [230, 60, 50, 300]])).length, 1);

// OKLCH and back lands on the same sRGB colour; hex both ways.
for (const c of [[0, 0, 0], [255, 255, 255], [10, 132, 255], [190, 120, 50], [35, 60, 150]]) {
  assert.deepEqual(fromOklch(toOklch(...c)), c);
}
assert.equal(toHex([10, 132, 255]), "#0A84FF");
assert.deepEqual(parseHex("#abc"), [170, 187, 204]);
assert.equal(parseHex("oklch(70% 0.1 30)"), null);

// « Your wallpaper »: autumn leaves on a dark ground -> a deep amber bar with white ink and an amber accent.
const autumn = paletteFrom(fill([[190, 120, 50, 600], [90, 140, 60, 200], [30, 25, 20, 224]]));
const bar = toOklch(...parseHex(autumn.surface));
assert.ok(!autumn.light && bar.l < 0.4 && bar.h > 40 && bar.h < 80, `deep amber bar, got ${autumn.surface}`);
assert.ok(autumn.accent && Math.abs(toOklch(...parseHex(autumn.accent)).h - bar.h) < 5, "accent in the bar's hue");
assert.equal(autumn.tints.length, 2);
// A snowy picture -> a pale bar (dark ink); a black-and-white one keeps the user's accent.
const snow = paletteFrom(fill([[240, 243, 248, 900], [120, 160, 220, 124]]));
assert.ok(snow.light && toOklch(...parseHex(snow.surface)).l > 0.85);
assert.equal(paletteFrom(fill([[0, 0, 0, 500], [255, 255, 255, 524]])).accent, null);

console.log("ambient: ok");
