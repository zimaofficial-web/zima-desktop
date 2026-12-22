// The wallpaper collection: every listed picture is published with the checksum the app expects, and has its preview.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { BUILTIN_LOOKS } from "../src/lib/looks.ts";
import { GALLERY, GALLERY_SERIES, galleryId, gallerySetting } from "../src/lib/wallpaperGallery.ts";

const at = (p) => new URL(`../${p}`, import.meta.url);
assert.equal(GALLERY.length, 30, "30 pictures");
assert.equal(new Set(GALLERY.map((p) => p.id)).size, GALLERY.length, "ids are unique");
assert.deepEqual(GALLERY_SERIES, ["Silk", "Horizon", "Glass", "Orbit", "Calm"]);
for (const p of GALLERY) {
  assert.match(p.id, /^[a-z0-9-]+$/, `${p.id}: safe in a path and an address`);
  const file = at(`design/wallpapers/desktop/${p.id}.jpg`);
  assert.equal(createHash("sha256").update(readFileSync(file)).digest("hex"), p.sha256, `${p.id}: checksum`);
  assert.ok(existsSync(at(`public/wallpapers/${p.id}.webp`)), `${p.id}: preview`);
  assert.equal(galleryId(gallerySetting(p.id)), p.id);
}
assert.equal(readdirSync(at("public/wallpapers")).length, GALLERY.length, "no leftover previews");
for (const other of ["", "flow", "line", "waves", undefined]) assert.equal(galleryId(other), null, `${other} is not a picture`);
for (const look of BUILTIN_LOOKS) {
  const setting = look.settings.zimaWallpaper;
  assert.ok(setting === "" || GALLERY.some((p) => gallerySetting(p.id) === setting), `${look.id}: a picture of the collection`);
}
console.log("gallery ok");
