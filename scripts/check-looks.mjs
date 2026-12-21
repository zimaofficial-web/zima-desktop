// Looks: appearance profiles capture only appearance keys, apply over current settings without touching
// anything else, built-ins are well-formed, and malformed saved looks are sanitized away.
import assert from "node:assert/strict";
import { BUILTIN_LOOKS, LOOK_KEYS, allLooks, applyLook, captureLook, looksMatch, newLookId, sanitizeLookSettings } from "../src/lib/looks.ts";

// A stand-in full settings object: appearance keys plus unrelated ones that must survive a Look switch.
const base = {
  theme: "beige",
  size: "medium",
  accent: "#0A84FF",
  uiFont: "system",
  dynamicIsland: false,
  lockScreenGreeting: "",
  // unrelated, must never be changed by a Look:
  language: "en",
  appOrder: ["a", "b"],
  pollMinutes: 5,
};

// captureLook pulls only appearance keys.
const snap = captureLook(base);
assert.ok(!("language" in snap) && !("appOrder" in snap) && !("pollMinutes" in snap), "capture drops non-appearance keys");
assert.equal(snap.theme, "beige", "capture keeps an appearance key");
assert.ok(Object.keys(snap).every((k) => LOOK_KEYS.includes(k)), "every captured key is a Look key");

// applyLook changes only the look's keys and leaves the rest of settings intact.
const zima = BUILTIN_LOOKS.find((l) => l.id === "builtin.zima");
const after = applyLook(base, zima);
assert.equal(after.language, "en", "unrelated setting preserved");
assert.deepEqual(after.appOrder, ["a", "b"], "unrelated array preserved");
assert.equal(after.uiFont, "rounded", "Zima look sets the rounded font");
assert.equal(after.dynamicIsland, true, "Zima look turns the island on");

// looksMatch: true right after applying, false once a captured field diverges.
assert.equal(looksMatch(after, zima), true, "a freshly applied look matches");
assert.equal(looksMatch({ ...after, uiFont: "serif" }, zima), false, "a changed field breaks the match");

// Built-ins are complete and valid.
for (const l of BUILTIN_LOOKS) {
  assert.ok(l.id.startsWith("builtin.") && l.builtin === true, "built-in flagged");
  assert.ok(l.name && typeof l.name === "string", "built-in has a name");
  assert.ok(Object.keys(l.settings).length > 0, "built-in defines settings");
  assert.ok(Object.keys(l.settings).every((k) => LOOK_KEYS.includes(k)), "built-in uses only Look keys");
}

// Each built-in Look sets a dock position (its form), and the island looks live at the top.
for (const l of BUILTIN_LOOKS) {
  assert.ok(["bottom", "top", "left", "right"].includes(l.settings.position), `${l.id} sets a dock position`);
}
const topForms = { "builtin.horizon": true, "builtin.notch": true };
for (const l of BUILTIN_LOOKS) {
  const expectTop = topForms[l.id] === true;
  assert.equal(l.settings.position, expectTop ? "top" : "bottom", `${l.id} form is ${expectTop ? "top" : "bottom"}`);
  if (expectTop) assert.equal(l.settings.dynamicIsland, true, `${l.id} (top form) keeps the island on`);
}

// Only Horizon turns the island into the taskbar; every other built-in explicitly leaves it off.
for (const l of BUILTIN_LOOKS) {
  assert.equal(l.settings.islandTaskbar, l.id === "builtin.horizon", `${l.id} island-taskbar flag`);
}

// sanitize drops unknown keys and undefined values.
const clean = sanitizeLookSettings({ theme: "black", bogus: 1, uiFont: undefined });
assert.deepEqual(clean, { theme: "black" }, "sanitize keeps valid keys only");
assert.deepEqual(sanitizeLookSettings(null), {}, "null sanitizes to empty");

// allLooks: built-ins first, user looks sanitized, fake "builtin." ids from storage rejected.
const list = allLooks([
  { id: "look-1", name: "Mine", settings: { theme: "rose", junk: true } },
  { id: "builtin.evil", name: "Spoof", settings: { theme: "black" } },
  { id: "look-2" }, // malformed: no name
]);
assert.deepEqual(list.slice(0, BUILTIN_LOOKS.length).map((l) => l.id), BUILTIN_LOOKS.map((l) => l.id), "built-ins come first");
const mine = list.find((l) => l.id === "look-1");
assert.deepEqual(mine.settings, { theme: "rose" }, "user look sanitized");
assert.ok(!list.some((l) => l.id === "builtin.evil"), "spoofed builtin id rejected");
assert.ok(!list.some((l) => l.id === "look-2"), "nameless look dropped");

// allLooks tolerates null/undefined saved state.
assert.equal(allLooks(null).length, BUILTIN_LOOKS.length, "null saved → just built-ins");
assert.equal(allLooks(undefined).length, BUILTIN_LOOKS.length, "undefined saved → just built-ins");

// newLookId is unique-ish and non-empty.
assert.notEqual(newLookId(), newLookId(), "ids differ");

console.log("looks: ok");
