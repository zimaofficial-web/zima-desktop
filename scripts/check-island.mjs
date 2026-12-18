// Dynamic Island spring easing: the open animation's CSS linear() easing must be well-formed,
// start at rest, overshoot once past 1, and land exactly on 1 so the pill settles at its target size.
import assert from "node:assert/strict";
import { springEasing } from "../src/lib/islandSpring.ts";

const { easing, ms } = springEasing();

assert.ok(easing.startsWith("linear(") && easing.endsWith(")"), "easing is a CSS linear() function");
const nums = easing
  .slice("linear(".length, -1)
  .split(",")
  .map((s) => Number(s.trim()));
assert.ok(nums.length >= 8, "enough sample points for a smooth curve");
assert.ok(nums.every((n) => Number.isFinite(n)), "all sample points are finite numbers");

// Starts at (near) 0 and ends exactly at 1.
assert.ok(Math.abs(nums[0]) < 0.01, "starts at rest (~0)");
assert.equal(nums[nums.length - 1], 1, "ends exactly at the target (1)");

// Underdamped: it overshoots past 1 at least once before settling.
assert.ok(Math.max(...nums) > 1, "overshoots past the target once");
// ...but not wildly (a tasteful spring, not a catapult).
assert.ok(Math.max(...nums) < 1.25, "overshoot stays under 25%");

// Settle time is a sane, positive duration.
assert.ok(ms > 150 && ms < 2000, `settle time is reasonable (got ${ms}ms)`);

// More damping means less overshoot: a near-critical spring (zeta = 0.95) overshoots far less than the default.
const peak = (zeta) =>
  Math.max(
    ...springEasing(18, zeta)
      .easing.slice("linear(".length, -1)
      .split(",")
      .map((s) => Number(s.trim())),
  );
assert.ok(peak(0.95) < peak(0.62), "more damping overshoots less");
assert.ok(peak(0.95) < 1.05, "near-critical spring barely overshoots");

console.log("island: ok");
