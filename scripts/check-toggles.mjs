// Self-check for the search bar's switches (src/lib/searchToggles.ts):
//   node --import ./scripts/ts-resolve.mjs scripts/check-toggles.mjs
import assert from "node:assert/strict";
import { toggleMatches } from "../src/lib/searchToggles.ts";

const cases = [
  ["hotspot", ["hotspot-on", "hotspot-off"]],
  ["hots", ["hotspot-on", "hotspot-off"]],
  ["turn on hotspot", ["hotspot-on"]],
  ["turn on mobile hotspot", ["hotspot-on"]],
  ["hotspot off", ["hotspot-off"]],
  ["disable the hotspot", ["hotspot-off"]],
  ["activer le point d'accès", ["hotspot-on"]],
  ["partage de connexion", ["hotspot-on", "hotspot-off"]],
  ["wifi", ["wifi-on", "wifi-off"]],
  ["wifi off", ["wifi-off"]],
  ["turn off wi-fi", ["wifi-off"]],
  ["désactiver le wifi", ["wifi-off"]],
  ["bluetooth on", ["bluetooth-on"]],
  ["blue", ["bluetooth-on", "bluetooth-off"]],
  ["mute", ["mute"]],
  ["unmute", ["unmute"]],
  ["couper le son", ["mute"]],
  ["sound off", ["mute"]],
  ["turn on sound", ["unmute"]],
  ["sound", []],
  ["on", []],
  ["hi", []],
  ["spotify", []],
  ["chrome", []],
  ["offline", []],
];
let failed = 0;
for (const [query, want] of cases) {
  try {
    assert.deepEqual(toggleMatches(query), want);
  } catch {
    failed++;
    console.error(`✗ « ${query} » gave ${JSON.stringify(toggleMatches(query))}, expected ${JSON.stringify(want)}`);
  }
}
if (failed) process.exit(1);
console.log(`toggles: ${cases.length} queries ok`);
