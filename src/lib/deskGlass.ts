// The desktop cards' frosted glass: a soft copy of the wallpaper, laid under each card where the card stands. The board's
// window is transparent, so nothing real can be blurred through it; the 32 × 32 sample the backend already reads for
// « Your wallpaper » is enough, enlarged and softened once per picture.

import { useEffect, useState } from "react";
import { paletteFrom, veilFor } from "./ambient";
import { ipc } from "./ipc";

export interface DeskGlass {
  /** CSS background-image. */
  image: string;
  /** Changes with the picture. */
  stamp: string;
  /** How much dark goes over it so that white text reads (0 to 1). */
  veil: number;
  /** Lively on the dark glass. Null for a black-and-white picture: the user's own accent stays. */
  accent: string | null;
  /** The same, at full strength: for the sound bars. */
  vivid: string | null;
  /** Text without a card, right on the wallpaper. */
  ink: string;
}

const POLL_MS = 8_000;

function soften(side: number, rgba: ArrayLike<number>): string {
  const small = document.createElement("canvas");
  small.width = small.height = side;
  small.getContext("2d")?.putImageData(new ImageData(new Uint8ClampedArray(rgba), side, side), 0, 0);
  const large = document.createElement("canvas");
  [large.width, large.height] = [256, 144];
  const ctx = large.getContext("2d");
  if (!ctx) return "none";
  ctx.imageSmoothingQuality = "high";
  ctx.filter = "blur(7px) saturate(1.35)";
  // A little beyond the edges: the blur would let them fade out.
  ctx.drawImage(small, -14, -10, 284, 164);
  return `url(${large.toDataURL("image/jpeg", 0.9)})`;
}

/** Follows the wallpaper; null until read, or when it can't be (a plain colour): the cards are then plain dark glass. */
export function useDeskGlass(): DeskGlass | null {
  const [glass, setGlass] = useState<DeskGlass | null>(null);
  useEffect(() => {
    let stamp = "";
    let alive = true;
    const read = async () => {
      if (document.visibilityState !== "visible") return;
      const sample = await ipc.wallpaperSample().catch(() => null);
      if (!alive || (sample?.stamp ?? "") === stamp) return;
      stamp = sample?.stamp ?? "";
      if (!sample) return setGlass(null);
      const { accent, light, surface } = paletteFrom(sample.rgba);
      setGlass({
        stamp,
        image: soften(sample.side, sample.rgba),
        veil: veilFor(sample.rgba),
        accent: accent && `color-mix(in oklch, ${accent} 52%, white)`,
        vivid: accent && `oklch(from ${accent} 0.76 calc(c * 1.1) h)`,
        ink: light ? `color-mix(in oklch, ${surface} 22%, #0b0d14)` : "#fff",
      });
    };
    void read();
    const timer = window.setInterval(() => void read(), POLL_MS);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, []);
  return glass;
}
