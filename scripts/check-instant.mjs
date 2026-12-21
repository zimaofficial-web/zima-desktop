// Instant open: the exact-name match is pure, opt-in, fails closed on ambiguity, and respects the
// allow-list in "allowed" scope. The allow-list toggle adds/removes a path.
import assert from "node:assert/strict";
import { instantOpenMatch, toggleAllowedApp } from "../src/lib/instantOpen.ts";

const apps = [
  { name: "Notepad", path: "C:/n.exe" },
  { name: "Word", path: "C:/word.exe" },
  { name: "WordPad", path: "C:/wordpad.exe" },
  { name: "Steam", path: "C:/steam.exe" },
  { name: "Steam", path: "D:/steam2.exe" }, // duplicate name → ambiguous
];
const on = { instantOpen: true, instantOpenScope: "exact", instantOpenApps: [] };

// Off by default: nothing fires even on an exact name.
assert.equal(instantOpenMatch("Notepad", apps, { ...on, instantOpen: false }), null, "off → never fires");
assert.equal(instantOpenMatch("Notepad", apps, null), null, "no settings → null");

// Exact single match fires (case/accents ignored).
assert.equal(instantOpenMatch("Notepad", apps, on)?.path, "C:/n.exe", "exact name opens");
assert.equal(instantOpenMatch("  notepad  ", apps, on)?.path, "C:/n.exe", "trim + case-insensitive");

// Prefixes never fire: "word" must not open Word while you head to WordPad...
assert.equal(instantOpenMatch("wor", apps, on), null, "partial prefix → null");
// ...but the exact name "Word" does (distinct from WordPad).
assert.equal(instantOpenMatch("word", apps, on)?.path, "C:/word.exe", "exact 'word' opens Word, not WordPad");

// Ambiguous (two apps named Steam) never guesses.
assert.equal(instantOpenMatch("steam", apps, on), null, "duplicate names → null");

// Too short, or no match.
assert.equal(instantOpenMatch("n", apps, on), null, "1 char → null");
assert.equal(instantOpenMatch("firefox", apps, on), null, "no match → null");

// Allowed scope: only apps on the list fire.
const allowed = { instantOpen: true, instantOpenScope: "allowed", instantOpenApps: ["C:/word.exe"] };
assert.equal(instantOpenMatch("notepad", apps, allowed), null, "allowed scope: not listed → null");
assert.equal(instantOpenMatch("word", apps, allowed)?.path, "C:/word.exe", "allowed scope: listed → opens");

// toggleAllowedApp adds then removes.
assert.deepEqual(toggleAllowedApp([], "a"), ["a"], "add to empty");
assert.deepEqual(toggleAllowedApp(["a"], "b"), ["a", "b"], "append");
assert.deepEqual(toggleAllowedApp(["a", "b"], "a"), ["b"], "remove existing");
assert.deepEqual(toggleAllowedApp(null, "a"), ["a"], "null tolerated");

console.log("instant: ok");
