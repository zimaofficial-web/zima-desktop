// « Tinted » app icons: the accent ramp that recolours each icon on a canvas (replacing the old
// SVG #lb-tint filter, which crashed the WebView2 renderer over the Liquid Glass surface).
import assert from "node:assert/strict";
import { rampValue, tintTones } from "../src/lib/iconTintRamp.ts";

const BLUE = "#0A84FF";
const tones = tintTones(BLUE);

// Mid grayscale (t≈0.5) is the accent itself (within a rounding step, since 128/255 is just over 0.5).
for (const ch of [0, 1, 2]) {
  assert.ok(Math.abs(rampValue(tones, 128, ch) - tones.mid[ch]) <= 2, `mid grayscale maps to the accent colour (ch ${ch})`);
}

// Black maps to the dark shadow tone, white to the pale highlight tone.
assert.deepEqual([rampValue(tones, 0, 0), rampValue(tones, 0, 1), rampValue(tones, 0, 2)], tones.dark, "black → dark tone");
assert.deepEqual([rampValue(tones, 255, 0), rampValue(tones, 255, 1), rampValue(tones, 255, 2)], tones.pale, "white → pale tone");

// Shadows are darker than highlights (ramp is monotonic in lightness).
const lum = (t) => 0.299 * t[0] + 0.587 * t[1] + 0.114 * t[2];
assert.ok(lum(tones.dark) < lum(tones.mid) && lum(tones.mid) < lum(tones.pale), "dark < mid < pale in lightness");

// Every output stays a valid 0–255 byte for any input and any accent (incl. a bad accent → safe fallback).
for (const accent of [BLUE, "#FFFFFF", "#000000", "#3D9BFF", "not-a-colour", ""]) {
  const tn = tintTones(accent);
  for (let y = 0; y <= 255; y += 17) {
    for (const ch of [0, 1, 2]) {
      const v = rampValue(tn, y, ch);
      assert.ok(Number.isInteger(v) && v >= 0 && v <= 255, `ramp(${accent}, ${y}, ${ch}) = ${v} out of range`);
    }
  }
}

console.log("icon-tint: ok");
