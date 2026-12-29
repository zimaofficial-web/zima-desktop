// Mouse and keyboard to phone gestures (src/lib/phoneControl.ts).
import assert from "node:assert/strict";
import { Press, keyInput, scroll, spotIn } from "../src/lib/phoneControl.ts";
const box = { left: 100, top: 50, width: 400, height: 800 };
assert.deepEqual(spotIn(box, 300, 450), [0.5, 0.5]);
assert.equal(spotIn(box, 90, 450), null);
const tap = new Press([0.5, 0.5], 1000);
tap.move(box, 301, 451); // a shaky hand is still a tap
assert.deepEqual(tap.end(1070), { do: "stroke", path: [[0.5, 0.5]], ms: 70 });
assert.equal(new Press([0.5, 0.5], 0).end(700).ms, 700, "a long press stays long");
const swipe = new Press([0.5, 0.9], 0);
swipe.move(box, 300, 400);
swipe.move(box, 300, -900);
assert.deepEqual(swipe.end(200), { do: "stroke", path: [[0.5, 0.9], [0.5, 0.4375], [0.5, 0]], ms: 200 });
const long = new Press([0, 0], 0);
for (let i = 1; i < 1000; i++) long.move(box, 100 + (i % 2) * 400, 50 + i * 0.8);
const drawn = long.end(9000);
assert.ok(drawn.path.length <= 121 && drawn.ms === 3000);
const down = scroll([0.5, 0.5], 0, 120, box);
assert.ok(down.path[1][1] < down.path[0][1], "wheel down moves the page up");
for (const at of [[0, 0], [1, 1], [0.5, 0.99]]) for (const d of [-5000, 5000]) for (const p of scroll(at, 0, d, box).path) assert.ok(p[1] >= 0.079 && p[1] <= 0.921, `${p}`);
assert.equal(scroll([0.5, 0.5], 0, 1, box), null);
const k = (key, o = {}) => keyInput({ key, ctrlKey: false, metaKey: false, altKey: false, ...o });
assert.deepEqual(k("é"), { do: "text", text: "é" });
assert.deepEqual(k("Enter"), { do: "key", key: "enter" });
assert.equal(k("Shift"), null);
assert.equal(k("v", { ctrlKey: true }), null);
assert.deepEqual(k("@", { ctrlKey: true, altKey: true, altGraph: true }), { do: "text", text: "@" });
console.log("phone control: ok");
