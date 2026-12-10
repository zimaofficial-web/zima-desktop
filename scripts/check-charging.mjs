// Charger popup: which change raises a toast, and which readings stay silent.
import assert from "node:assert/strict";
import { chargeChange } from "../src/lib/chargeState.ts";

const p = (charging, batteryPercent = 50) => ({ charging, batteryPercent });

assert.equal(chargeChange(null, p(false)), null, "first reading is silent");
assert.equal(chargeChange(p(false), p(false)), null, "no change is silent");
assert.equal(chargeChange(p(true), p(true)), null, "still charging is silent");
assert.equal(chargeChange(p(false), p(true)), "plugged", "charger in → plugged");
assert.equal(chargeChange(p(true), p(false)), "unplugged", "charger out → unplugged");
// A desktop with no battery never pops up, and never leaves a baseline that would.
assert.equal(chargeChange(p(false), { charging: true, batteryPercent: null }), null, "no battery → silent");
assert.equal(chargeChange({ charging: false, batteryPercent: null }, p(true)), null, "first real reading after a null is silent");
console.log("charging: ok");
