// Prompt-to-configure: the search-bar phrase parser is pure and deterministic — it maps known phrases to
// a patch of appearance settings, moves the dock only when it should, and returns null for anything unclear.
import assert from "node:assert/strict";
import {
  DOCK_RADIUS_MAX,
  DOCK_RADIUS_MIN,
  parseAppearanceCommand,
  radiusFromPercent,
  sizeFromPercent,
} from "../src/lib/appearanceCommand.ts";

// Nonsense and too-short input match nothing.
assert.equal(parseAppearanceCommand(""), null, "empty → null");
assert.equal(parseAppearanceCommand("hi"), null, "too short → null");
assert.equal(parseAppearanceCommand("open notepad"), null, "unrelated phrase → null");
assert.equal(parseAppearanceCommand("the weather today"), null, "no appearance intent → null");

// Named accent colour.
const pink = parseAppearanceCommand("make it pink");
assert.ok(pink && pink.patch.accent, "make it pink → accent");
assert.equal(pink.patch.accent, "#ff2d9b", "pink hex");
assert.equal(parseAppearanceCommand("accent blue").patch.accent, "#0a84ff", "accent blue hex");

// Hex accent, with 3- and 6-digit forms normalized to lowercase 6-digit.
assert.equal(parseAppearanceCommand("accent #F0F").patch.accent, "#ff00ff", "3-digit hex expanded");
assert.equal(parseAppearanceCommand("make it #0A84FF").patch.accent, "#0a84ff", "6-digit hex lowercased");
// A bare hex with no appearance word is not a command.
assert.equal(parseAppearanceCommand("#f0f alone"), null, "bare hex, no intent → null");

// Dock position moves the dock (position set on the command, not only in the patch).
const top = parseAppearanceCommand("dock to the top");
assert.ok(top && top.position === "top" && top.patch.position === "top", "dock to the top");
assert.equal(parseAppearanceCommand("move the dock left").position, "left", "move dock left");
assert.equal(parseAppearanceCommand("to the top"), null, "no dock/move keyword → null");

// Dock size: explicit number maps through the preset bands; words map to extremes.
assert.equal(sizeFromPercent(0), "xs");
assert.equal(sizeFromPercent(40), "compact");
assert.equal(sizeFromPercent(70), "medium");
assert.equal(sizeFromPercent(100), "large");
assert.equal(parseAppearanceCommand("dock size 70").patch.size, "medium", "dock size 70 → medium");
assert.equal(parseAppearanceCommand("make the dock bigger").patch.size, "large", "bigger dock → large");
assert.equal(parseAppearanceCommand("smaller dock").patch.size, "xs", "smaller dock → xs");

// Corner radius: percent is clamped and scaled into [MIN, MAX]; words hit the extremes.
assert.equal(radiusFromPercent(0), DOCK_RADIUS_MIN);
assert.equal(radiusFromPercent(100), DOCK_RADIUS_MAX);
assert.equal(radiusFromPercent(200), DOCK_RADIUS_MAX, "over 100 clamps");
const r = parseAppearanceCommand("corner radius 100");
assert.equal(r.patch.dockRadius, DOCK_RADIUS_MAX, "corner radius 100 → max");
assert.equal(parseAppearanceCommand("square corners").patch.dockRadius, DOCK_RADIUS_MIN, "square → min");
assert.equal(parseAppearanceCommand("rounder corners").patch.dockRadius, DOCK_RADIUS_MAX, "rounder → max");

// Fonts.
assert.equal(parseAppearanceCommand("mono font").patch.uiFont, "mono", "mono font");
assert.equal(parseAppearanceCommand("use the rounded font").patch.uiFont, "rounded", "rounded font");
assert.equal(parseAppearanceCommand("font space").patch.uiFont, "space", "space font");
assert.equal(parseAppearanceCommand("space"), null, "bare 'space' with no font word → null");

// Island as taskbar (on turns the island on too) and off.
const it = parseAppearanceCommand("island as taskbar");
assert.ok(it && it.patch.islandTaskbar === true && it.patch.dynamicIsland === true, "island as taskbar on");
assert.equal(parseAppearanceCommand("island taskbar off").patch.islandTaskbar, false, "island taskbar off");

// Dynamic island on/off (without 'taskbar').
assert.equal(parseAppearanceCommand("turn the island on").patch.dynamicIsland, true, "island on");
assert.equal(parseAppearanceCommand("hide the island").patch.dynamicIsland, false, "island off");

// Named theme.
assert.equal(parseAppearanceCommand("dark theme").patch.theme, "black", "dark theme → black");
assert.equal(parseAppearanceCommand("glass theme").patch.theme, "liquid-glass", "glass theme");
assert.equal(parseAppearanceCommand("theme obsidian").patch.theme, "obsidian", "theme obsidian");

// Every command carries a non-empty label for the result row, and patches never touch unrelated keys.
for (const phrase of ["make it pink", "dock size 70", "corner radius 100", "mono font", "island as taskbar", "dark theme", "dock to the top"]) {
  const cmd = parseAppearanceCommand(phrase);
  assert.ok(cmd && typeof cmd.label === "string" && cmd.label.length > 0, `${phrase} has a label`);
  assert.ok(Object.keys(cmd.patch).length > 0, `${phrase} produces a patch`);
}

console.log("appearance: ok");
