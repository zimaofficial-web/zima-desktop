// Bar sets: each Look starts from its own short set, remembers the user's changes on its own, and never loses a widget.
import assert from "node:assert/strict";
import { barSet, currentLook, onBarNow, withOnBar } from "../src/lib/barSet.ts";
import { BUILTIN_LOOKS, applyLook } from "../src/lib/looks.ts";

const look = (id) => BUILTIN_LOOKS.find((l) => l.id === `builtin.${id}`);
const base = { look: "", barSets: {}, theme: "rose", position: "bottom", dockRadius: 1 };

// Before any Look was picked: Zima's set, or the set of the built-in the settings look like.
assert.equal(currentLook(base), "builtin.zima");
const old = { ...applyLook(base, look("midnight")), look: "" };
assert.equal(currentLook(old), "builtin.midnight", "settings from before `look` was kept are recognised");

// Every built-in Look keeps the apps and at most six widgets on the bar; Cupertino only the apps.
for (const l of BUILTIN_LOOKS) {
  const set = barSet(applyLook(base, l));
  assert.ok(set.includes("apps") && set.length <= 6, `${l.id} has a short set with the apps`);
}
assert.deepEqual(barSet(applyLook(base, look("cupertino"))), ["apps"]);

// A change belongs to the current Look, survives leaving it, and does not touch the others.
let s = applyLook(base, look("midnight"));
s = withOnBar(s, ["cpu"], true);
assert.ok(barSet(s).includes("cpu"));
s = applyLook(s, look("cupertino"));
assert.ok(!barSet(s).includes("cpu"), "other Looks keep their own set");
s = applyLook(s, look("midnight"));
assert.ok(barSet(s).includes("cpu"), "coming back finds the change again");
assert.ok(!barSet(withOnBar(s, ["cpu"], false)).includes("cpu"));
assert.equal(barSet(withOnBar(s, ["cpu"], true)).filter((x) => x === "cpu").length, 1, "never twice");
assert.ok(barSet({ ...base, look: "look-gone" }).includes("search"), "an unknown Look falls back to Zima's set");

// Music and the phone only take a place while there is something to show; the apps always do.
const zima = barSet(base);
assert.equal(onBarNow("media", zima, { music: false, phone: false }), false);
assert.equal(onBarNow("media", zima, { music: true, phone: false }), true);
assert.equal(onBarNow("phone", zima, { music: false, phone: true }), true);
assert.equal(onBarNow("media", barSet(s), { music: true, phone: true }), false, "not on a Look that leaves it out");
assert.equal(onBarNow("apps", [], { music: false, phone: false }), true);

console.log("bar-set: ok");
