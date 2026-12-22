// Lock screen over the user's wallpaper: the veil leaves a dark picture nearly alone and keeps white text readable on a bright one.
import assert from "node:assert/strict";
import { veilFor } from "../src/lib/ambient.ts";
const flat = (v) => Array.from({ length: 64 }, () => [v, v, v, 255]).flat();
assert.equal(veilFor(flat(10)), 0.18, "dark picture: the lightest veil");
assert.ok(veilFor(flat(255)) > 0.6, "white picture: a strong veil");
for (const v of [0, 60, 120, 180, 220, 255]) assert.ok((v / 255) * (1 - veilFor(flat(v))) < 0.4, `white text reads over ${v}`);
assert.ok(veilFor([]) > 0, "no pixels: still a veil");
console.log("lock-picture: ok");
