// Safe mode: a reload loop is detected, the safe appearance is well-formed, and it forces exactly the
// fields that can wedge or hide the desktop (bottom dock, no island, no overlays) while leaving the rest.
import assert from "node:assert/strict";

// Minimal in-memory localStorage shim (Node has none). Seed three recent boots so the module's own
// import-time boot makes four within the window — i.e. a loop.
const store = new Map();
const now = Date.now();
store.set("zima:boot-times", JSON.stringify([now - 5000, now - 3000, now - 1000]));
globalThis.localStorage = {
  getItem: (k) => (store.has(k) ? store.get(k) : null),
  setItem: (k, v) => void store.set(k, String(v)),
  removeItem: (k) => void store.delete(k),
};

const { safeModeEngaged, clearBootCounter, isMainDock, SAFE_APPEARANCE, withSafeAppearance, STABLE_AFTER_MS } = await import(
  "../src/lib/safeMode.ts"
);

// Four loads inside the window → safe mode engages.
assert.equal(safeModeEngaged(), true, "four quick boots trip safe mode");

// Only the main dock counts: the other windows share its localStorage, and opening Settings is no crash.
assert.equal(isMainDock("?window=dock"), true);
assert.equal(isMainDock(""), true, "no name means the dock, as in App.tsx");
assert.equal(isMainDock("?window=dock&extra=1"), false, "a dock on another screen");
for (const other of ["toast", "settings", "picker", "desk", "cover", "volume"]) assert.equal(isMainDock(`?window=${other}`), false, other);

// The safe appearance forces exactly the desktop-blocking fields off.
assert.equal(SAFE_APPEARANCE.position, "bottom", "safe dock is at the bottom");
assert.equal(SAFE_APPEARANCE.dynamicIsland, false, "safe mode has no island");
assert.equal(SAFE_APPEARANCE.liveWallpaper, false, "safe mode has no live wallpaper");
assert.equal(SAFE_APPEARANCE.desktopWidgets, false, "safe mode has no desktop widgets");
assert.equal(SAFE_APPEARANCE.lockScreen, "", "safe mode writes no lock-screen picture");
assert.ok(STABLE_AFTER_MS > 0, "a stable-boot delay is defined");

// Merge keeps unrelated settings and overrides only the safe keys.
const merged = withSafeAppearance({ accent: "#0A84FF", uiFont: "space", position: "top", dynamicIsland: true, language: "en" });
assert.equal(merged.accent, "#0A84FF", "accent preserved");
assert.equal(merged.uiFont, "space", "font preserved");
assert.equal(merged.language, "en", "unrelated setting preserved");
assert.equal(merged.position, "bottom", "position forced to bottom");
assert.equal(merged.dynamicIsland, false, "island forced off");

// clearBootCounter empties the record (so a later load starts clean).
clearBootCounter();
assert.equal(store.has("zima:boot-times"), false, "clearBootCounter removes the record");

console.log("safemode: ok");
