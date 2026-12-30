// The musical desktop, behind the cards: what plays takes over the wallpaper. Bars rise from the lower edge (bass in the
// corners, treble towards the middle) in the wallpaper's own colour, the cover stands in a ring that moves with the
// music, and the words being sung lie across the picture. The desktop icons are not touched: the wallpaper is laid over
// them once more, almost opaque, so they shine through faintly and still take clicks (the board lets those through).
// The sound comes as 64 bands from src-tauri/src/spectrum.rs. « Sound bars » is the same without taking over.

import { currentMonitor, getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { useHub } from "../engine/DataHub";
import { boxOf, DESK_WIDGETS, type DeskLayout } from "../lib/deskLayout";
import { useMedia, useSettings } from "../lib/hooks";
import { ipc, subscribe } from "../lib/ipc";
import { IS_WINDOWS } from "../lib/platform";
import { useLyrics } from "../lib/useLyrics";

export type MusicMode = "off" | "bars" | "full";

const BANDS = 64;
const FRAME_MS = 33;
/** Music has started once there was sound this long, and has ended after this much silence. */
const START_MS = 700;
const END_MS = 3500;
/** Room for the ring: the cover and the bars around it. */
const RING = 460;
const COVER = 210;

/** Where the whole wallpaper lies seen from the board, which may end above a taskbar. CSS px. */
function useScreenBox(on: boolean) {
  const [box, setBox] = useState({ left: 0, top: 0, width: window.innerWidth, height: window.innerHeight });
  useEffect(() => {
    if (!on) return;
    const read = () =>
      void Promise.all([getCurrentWindow().outerPosition(), currentMonitor()])
        .then(([at, screen]) => {
          if (!screen) return;
          const k = window.devicePixelRatio;
          setBox({ left: (screen.position.x - at.x) / k, top: (screen.position.y - at.y) / k, width: screen.size.width / k, height: screen.size.height / k });
        })
        .catch(() => undefined);
    read();
    window.addEventListener("resize", read);
    return () => window.removeEventListener("resize", read);
  }, [on]);
  return box;
}

/** The wallpaper as a picture this page can show; null until read. */
function useWallpaper(on: boolean, version: string | undefined): string | null {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (!on) return;
    let made: string | null = null;
    let alive = true;
    void ipc.wallpaperPicture().then((bytes) => {
      if (!alive || !bytes.byteLength) return;
      made = URL.createObjectURL(new Blob([bytes], { type: "image/jpeg" }));
      setUrl(made);
    }).catch(() => undefined);
    return () => {
      alive = false;
      setUrl(null);
      if (made) URL.revokeObjectURL(made);
    };
  }, [on, version]);
  return url;
}

/** A place for the ring that no card covers: the middle, else further to a side. Null: the cards are everywhere. */
function ringPlace(layout: DeskLayout, w: number, h: number): { x: number; y: number } | null {
  const cards = DESK_WIDGETS.filter((id) => layout[id].shown).map((id) => boxOf(id, layout[id]));
  const [half, y] = [RING / 2, h * 0.41];
  const x = [0.5, 0.42, 0.34, 0.27, 0.6, 0.7].map((k) => k * w).find((x) => x > half && x < w - half && !cards.some((c) => c.x < x + half && c.x + c.w > x - half && c.y < y + half + 40 && c.y + c.h > y - half));
  return x === undefined || h < RING + 200 ? null : { x, y };
}

interface Spark {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  size: number;
}

export function MusicDesk({ mode, layout, picture, lift, onUnavailable }: { mode: Exclude<MusicMode, "off">; layout: DeskLayout; picture: string | undefined; lift: number; onUnavailable: () => void }) {
  const full = mode === "full";
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const cover = useRef<HTMLDivElement | null>(null);
  const media = useMedia();
  const settings = useSettings();
  const lyrics = useLyrics(media, full && (settings?.showLyrics ?? false));
  const hidden = useHub((s) => s.fullscreen);
  // Windows says what plays; elsewhere the sound itself is the only sign.
  const allowed = !hidden && (!IS_WINDOWS || media.status === "Playing");
  const [playing, setPlaying] = useState(false);
  const known = media.available && !!media.title;
  const place = full && known ? ringPlace(layout, window.innerWidth, window.innerHeight) : null;
  const wallpaper = useWallpaper(full, picture);
  const screen = useScreenBox(full);
  const ring = useRef(place);
  ring.current = place;

  useEffect(() => {
    const el = canvas.current;
    const ctx = el?.getContext("2d");
    if (!allowed || !el || !ctx) return setPlaying(false);
    let bands: number[] = new Array(BANDS).fill(0);
    const off = subscribe("audio:bands", (b) => {
      bands = b;
    });
    void ipc.musicSpectrum(true).then((ok) => !ok && onUnavailable()).catch(() => undefined);

    const level = new Float32Array(BANDS);
    const cap = new Float32Array(BANDS);
    const sparks: Spark[] = [];
    let rest = 0;
    let [last, began, heard, frame, bassWas, flash, on, blank] = [0, 0, 0, 0, 0, 0, false, true];
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

    const draw = (now: number) => {
      const sum = bands.reduce((a, b) => a + b, 0);
      // Nothing plays and nothing is drawn: only look now and then.
      if (blank && !on && !began && sum <= 60) {
        rest = window.setTimeout(() => (frame = requestAnimationFrame(draw)), 200);
        return;
      }
      frame = requestAnimationFrame(draw);
      if (now - last < FRAME_MS - 4) return;
      last = now;
      if (sum > 60) {
        if (!began) began = now;
        heard = now;
      } else if (now - heard > 400 && !on) began = 0;
      const live = !!began && now - began > START_MS && now - heard < END_MS;
      if (live !== on) {
        on = live;
        if (!live) began = 0;
        setPlaying(live);
      }

      let peak = 0;
      for (let i = 0; i < BANDS; i++) {
        const to = on ? bands[i] / 255 : 0;
        level[i] += (to - level[i]) * (to > level[i] ? 0.62 : 0.2);
        cap[i] = Math.max(level[i], cap[i] - 0.011);
        peak = Math.max(peak, cap[i]);
      }
      if (peak < 0.004 && !sparks.length) {
        if (!blank) ctx.clearRect(0, 0, el.width, el.height);
        blank = true;
        return;
      }
      blank = false;

      const [w, h] = [window.innerWidth, window.innerHeight];
      const k = window.devicePixelRatio;
      if (el.width !== Math.round(w * k) || el.height !== Math.round(h * k)) [el.width, el.height] = [Math.round(w * k), Math.round(h * k)];
      ctx.setTransform(k, 0, 0, k, 0, 0);
      ctx.clearRect(0, 0, w, h);
      const color = getComputedStyle(el).color;
      ctx.fillStyle = ctx.strokeStyle = color;
      const bass = (level[1] + level[2] + level[3] + level[4] + level[5]) / 5;
      if (bass - bassWas > 0.09) flash = Math.min(1, flash + 0.6);
      bassWas += (bass - bassWas) * 0.5;
      flash *= 0.86;

      const tall = h * (full ? 0.4 : 0.17);
      const pitch = (w / 2 / BANDS) * (full ? 1 : 0.62);
      const thick = Math.max(2, pitch * 0.62);
      const height = (i: number, v: number) => v * tall * (1 - (i / BANDS) * 0.6);

      if (full) {
        // A soft wave behind the bars, twice as calm.
        ctx.globalAlpha = 0.12 + flash * 0.08;
        ctx.beginPath();
        ctx.moveTo(0, h);
        const wave = (i: number) => {
          let v = 0;
          for (let d = -12; d <= 12; d++) v += (cap[Math.min(BANDS - 1, Math.abs(i + d))] * (13 - Math.abs(d))) / 169;
          return h - height(i, v) * 1.3 - 14;
        };
        for (let i = 0; i < BANDS; i++) ctx.lineTo(i * pitch, wave(i));
        for (let i = BANDS - 1; i >= 0; i--) ctx.lineTo(w - i * pitch, wave(i));
        ctx.lineTo(w, h);
        ctx.fill();
      }

      // The bars, brighter towards the tip, each with a cap that falls slowly.
      const fade = ctx.createLinearGradient(0, h, 0, h - tall);
      fade.addColorStop(0, "rgb(255 255 255 / 0)");
      fade.addColorStop(1, "rgb(255 255 255 / 0.5)");
      for (const pass of [color, fade]) {
        ctx.fillStyle = pass;
        ctx.globalAlpha = 0.86;
        ctx.beginPath();
        for (let i = 0; i < BANDS; i++) {
          const y = height(i, level[i]);
          if (y < 1) continue;
          for (const x of [i * pitch + (pitch - thick) / 2, w - (i + 1) * pitch + (pitch - thick) / 2]) ctx.roundRect(x, h - y, thick, y + 6, thick / 2);
        }
        ctx.fill();
      }
      ctx.fillStyle = "#fff";
      ctx.globalAlpha = 0.7;
      for (let i = 0; i < BANDS; i++) {
        const y = height(i, cap[i]) + 7;
        if (cap[i] < 0.02) continue;
        ctx.fillRect(i * pitch + (pitch - thick) / 2, h - y, thick, 2);
        ctx.fillRect(w - (i + 1) * pitch + (pitch - thick) / 2, h - y, thick, 2);
      }

      const at = ring.current;
      if (at) {
        // Both halves of the ring go from the bass at the bottom to the treble at the top.
        const r = COVER / 2 + 16 + bass * 10;
        ctx.strokeStyle = color;
        ctx.lineCap = "round";
        ctx.lineWidth = 3.4;
        ctx.globalAlpha = 0.95;
        ctx.beginPath();
        for (let i = 0; i < BANDS; i++) {
          const a = Math.PI / 2 + ((i + 0.5) / BANDS) * Math.PI;
          const out = r + 3 + level[i] * 62;
          for (const side of [1, -1]) {
            ctx.moveTo(at.x + Math.cos(a) * r * side, at.y + Math.sin(a) * r);
            ctx.lineTo(at.x + Math.cos(a) * out * side, at.y + Math.sin(a) * out);
          }
        }
        ctx.stroke();
        if (cover.current) cover.current.style.scale = `${(1 + bass * 0.09).toFixed(3)}`;
      }

      if (full && !calm) {
        // Sparks fly up on each beat.
        if (flash > 0.45) for (let n = 0; n < 5 && sparks.length < 90; n++) sparks.push({ x: Math.random() * w, y: h - Math.random() * tall * 0.4, vx: (Math.random() - 0.5) * 0.7, vy: -0.9 - Math.random() * 2.6, life: 1, size: 1 + Math.random() * 2.4 });
        ctx.fillStyle = "#fff";
        for (let i = sparks.length - 1; i >= 0; i--) {
          const s = sparks[i];
          s.x += s.vx;
          s.y += s.vy;
          s.life -= 0.0085;
          if (s.life <= 0) {
            sparks.splice(i, 1);
            continue;
          }
          ctx.globalAlpha = s.life * 0.7;
          ctx.beginPath();
          ctx.arc(s.x, s.y, s.size, 0, 7);
          ctx.fill();
        }
      }
      ctx.globalAlpha = 1;
    };
    frame = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(frame);
      window.clearTimeout(rest);
      off();
      void ipc.musicSpectrum(false).catch(() => undefined);
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, el.width, el.height);
      setPlaying(false);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [allowed, full]);

  return (
    <div aria-hidden className="lb-music absolute inset-0" data-playing={playing} style={{ color: "var(--desk-vivid)" }}>
      {full && (
        <div className="lb-music-scene absolute inset-0">
          {wallpaper && <img src={wallpaper} alt="" draggable={false} className="absolute max-w-none object-cover" style={{ ...screen, opacity: 0.8 }} />}
          <div className="absolute inset-0" style={{ background: "radial-gradient(120% 90% at 50% 38%, transparent 40%, rgb(5 7 14 / 0.5)), linear-gradient(180deg, transparent 46%, rgb(5 7 14 / 0.62))" }} />
        </div>
      )}
      <canvas ref={canvas} className="absolute inset-0 h-full w-full" />
      {place && (
        <div className="lb-music-scene absolute flex flex-col items-center text-white" style={{ left: place.x - 210, top: place.y - COVER / 2, width: 420 }}>
          <div ref={cover} className="overflow-hidden rounded-full" style={{ width: COVER, height: COVER, background: "linear-gradient(140deg, var(--desk-accent), #14161f)", boxShadow: "0 14px 50px rgb(0 0 0 / 0.5)" }}>
            {media.thumbnail && <img src={media.thumbnail} alt="" draggable={false} className="h-full w-full object-cover" />}
          </div>
          <span className="max-w-full truncate" style={{ marginTop: 84, fontSize: 26, fontWeight: 800, letterSpacing: "-0.02em", textShadow: "0 2px 12px rgb(0 0 0 / 0.6)" }}>{media.title}</span>
          <span className="max-w-full truncate font-semibold" style={{ fontSize: 15, opacity: 0.8, textShadow: "0 1px 8px rgb(0 0 0 / 0.6)" }}>{media.artist}</span>
        </div>
      )}
      {full && lyrics.line && (
        <div className="lb-music-scene absolute inset-x-0 flex flex-col items-center px-16 text-center text-white" style={{ bottom: lift + 34, textShadow: "0 2px 16px rgb(0 0 0 / 0.75)" }}>
          <span key={lyrics.index} className="lb-lyric-line leading-tight" style={{ fontSize: "clamp(28px, 2.7vw, 54px)", fontWeight: 800, letterSpacing: "-0.025em" }}>{lyrics.line}</span>
          <span className="font-semibold" style={{ fontSize: "clamp(15px, 1.2vw, 23px)", opacity: 0.6, marginTop: 6 }}>{lyrics.next ?? "\u00a0"}</span>
        </div>
      )}
    </div>
  );
}
