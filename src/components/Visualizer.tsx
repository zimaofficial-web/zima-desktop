// Fullscreen, audio-reactive music visualizer (`?window=visualizer`, created by the backend like the
// other modal windows and destroyed on close). It follows the speakers' loudness through the shared
// `audio:level` stream (src-tauri/src/rhythm.rs) with the dock's BeatFollower, and draws one of a few
// scenes on a canvas. The stream is kept alive under the source name "visualizer", so opening or closing
// this window never stops the dock's own rhythm (and vice-versa). Every scene also has a gentle,
// time-based motion, so on macOS and Linux — where no loudness stream runs yet — it still breathes.

import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { X } from "lucide-react";
import { useI18n } from "../i18n";
import { ipc } from "../lib/ipc";
import { useLocalState } from "../lib/hooks";
import { useMedia } from "../lib/hooks";
import { BeatFollower } from "../lib/rhythm";

type Scene = "orb" | "rings" | "wave" | "bars";
const SCENES: Scene[] = ["orb", "rings", "wave", "bars"];
const SCENE_LABEL: Record<Scene, string> = { orb: "Orb", rings: "Rings", wave: "Wave", bars: "Bars" };

function cssVar(name: string, fallback: string): string {
  const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return v || fallback;
}

export function Visualizer() {
  const { td } = useI18n();
  const media = useMedia();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [scene, setScene] = useLocalState<Scene>("visualizer-scene", "orb");
  const sceneRef = useRef<Scene>(scene);
  sceneRef.current = scene;
  const [hint, setHint] = useState(true);

  const close = () => void ipc.closeWindow("visualizer").catch(() => undefined);

  // Keep the loudness stream alive while this window is open (named source: never stops the dock's).
  useEffect(() => {
    void ipc.musicRhythm(true, 30, "visualizer").catch(() => undefined);
    return () => void ipc.musicRhythm(false, undefined, "visualizer").catch(() => undefined);
  }, []);

  // Keyboard: Esc closes, arrows / digits switch scenes.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") return close();
      if (e.key === "ArrowRight" || e.key === "ArrowDown") setScene((s) => SCENES[(SCENES.indexOf(s) + 1) % SCENES.length]);
      else if (e.key === "ArrowLeft" || e.key === "ArrowUp") setScene((s) => SCENES[(SCENES.indexOf(s) + SCENES.length - 1) % SCENES.length]);
      else if (/^[1-4]$/.test(e.key)) setScene(SCENES[Number(e.key) - 1]);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setScene]);

  // The controls hint fades after a few seconds of no interaction.
  useEffect(() => {
    if (!hint) return;
    const t = window.setTimeout(() => setHint(false), 4500);
    return () => window.clearTimeout(t);
  }, [hint]);

  // The draw loop: one canvas, resized to the device, redrawn every frame.
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

    let dpr = Math.min(2, window.devicePixelRatio || 1);
    let W = 0;
    let H = 0;
    const resize = () => {
      dpr = Math.min(2, window.devicePixelRatio || 1);
      W = window.innerWidth;
      H = window.innerHeight;
      canvas.width = Math.round(W * dpr);
      canvas.height = Math.round(H * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    };
    resize();
    window.addEventListener("resize", resize);

    const accent = cssVar("--lb-accent", "#0A84FF");
    const follower = new BeatFollower();
    const history: number[] = new Array(160).fill(0);
    let latest = 0;
    let fresh = false;
    const off = listen<number>("audio:level", (e) => {
      latest = e.payload;
      fresh = true;
    });

    let last = performance.now();
    let frame = 0;
    const draw = (now: number) => {
      frame = requestAnimationFrame(draw);
      const dt = Math.min(100, now - last);
      last = now;
      if (fresh) follower.push(latest, dt);
      else follower.idle(dt);
      fresh = latest > 0.001;
      const level = follower.level;
      const beat = follower.beat;
      history.push(level);
      if (history.length > 160) history.shift();

      // A calm baseline breath so the scene is alive even with no audio (macOS / Linux, or silence).
      const t = now / 1000;
      const breath = reduce ? 0.12 : 0.18 + 0.06 * Math.sin(t * 0.8);
      const energy = Math.max(breath, level);
      const cx = W / 2;
      const cy = H / 2;

      // Trailing fade instead of a hard clear: motion leaves a soft glow.
      ctx.globalCompositeOperation = "source-over";
      ctx.fillStyle = `rgba(0,0,0,${reduce ? 1 : 0.22})`;
      ctx.fillRect(0, 0, W, H);
      ctx.globalCompositeOperation = "lighter";
      ctx.strokeStyle = accent;
      ctx.fillStyle = accent;

      const S = sceneRef.current;
      if (S === "orb") {
        const base = Math.min(W, H) * 0.16;
        const r = base * (1 + energy * 1.6 + beat * 0.5);
        const grd = ctx.createRadialGradient(cx, cy, r * 0.1, cx, cy, r);
        grd.addColorStop(0, accent);
        grd.addColorStop(1, "rgba(0,0,0,0)");
        ctx.globalAlpha = 0.55 + beat * 0.4;
        ctx.fillStyle = grd;
        ctx.beginPath();
        ctx.arc(cx, cy, r, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = 0.9;
        ctx.lineWidth = 2 + beat * 4;
        ctx.strokeStyle = "#ffffff";
        ctx.beginPath();
        ctx.arc(cx, cy, base * (1 + energy), 0, Math.PI * 2);
        ctx.stroke();
      } else if (S === "rings") {
        const n = 5;
        for (let i = 0; i < n; i++) {
          const phase = (t * (reduce ? 0.2 : 0.6) + i / n) % 1;
          const r = phase * Math.min(W, H) * 0.55 * (1 + energy * 0.6);
          ctx.globalAlpha = (1 - phase) * (0.5 + beat * 0.5);
          ctx.lineWidth = 2 + energy * 8;
          ctx.beginPath();
          ctx.arc(cx, cy, r, 0, Math.PI * 2);
          ctx.stroke();
        }
      } else if (S === "wave") {
        // A mirrored waveform from the loudness history scrolls across the screen.
        ctx.globalAlpha = 0.9;
        ctx.lineWidth = 2 + beat * 3;
        for (const dir of [1, -1]) {
          ctx.beginPath();
          for (let i = 0; i < history.length; i++) {
            const x = (i / (history.length - 1)) * W;
            const v = history[i];
            const y = cy + dir * (v * H * 0.4 + Math.sin(i * 0.3 + t * 2) * 6 * energy);
            if (i === 0) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
          }
          ctx.stroke();
        }
      } else {
        // bars: a symmetric spectrum-style bank driven by the recent history buffer.
        const count = 48;
        const bw = W / count;
        ctx.globalAlpha = 0.85;
        for (let i = 0; i < count; i++) {
          const idx = history.length - 1 - Math.floor((Math.abs(i - count / 2) / (count / 2)) * (history.length - 1));
          const v = history[Math.max(0, idx)] ?? 0;
          const h = (v * 0.8 + breath * 0.3 + beat * 0.2) * H * 0.7;
          const x = i * bw;
          const grd = ctx.createLinearGradient(0, cy + h / 2, 0, cy - h / 2);
          grd.addColorStop(0, "rgba(0,0,0,0)");
          grd.addColorStop(1, accent);
          ctx.fillStyle = grd;
          ctx.fillRect(x + bw * 0.15, cy - h / 2, bw * 0.7, h);
        }
      }
      ctx.globalAlpha = 1;
    };
    frame = requestAnimationFrame(draw);

    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("resize", resize);
      void off.then((f) => f());
    };
  }, []);

  const nowPlaying = media.available && media.title ? `${media.title}${media.artist ? " — " + media.artist : ""}` : "";

  return (
    <div
      className="fixed inset-0 overflow-hidden bg-black text-white"
      onMouseMove={() => setHint(true)}
      style={{ userSelect: "none" }}
    >
      <canvas ref={canvasRef} className="absolute inset-0 h-full w-full" />

      {nowPlaying && (
        <div className="pointer-events-none absolute inset-x-0 bottom-10 flex justify-center">
          <div className="max-w-[80vw] truncate rounded-full bg-white/10 px-4 py-1.5 text-[15px] font-medium backdrop-blur">
            {nowPlaying}
          </div>
        </div>
      )}

      {/* Scene dots + close. Hidden chrome fades out; moving the mouse brings it back. */}
      <div className={`absolute inset-x-0 top-0 flex items-center justify-between p-4 transition-opacity duration-500 ${hint ? "opacity-100" : "opacity-0"}`}>
        <div className="flex items-center gap-2">
          {SCENES.map((s) => (
            <button
              key={s}
              type="button"
              onClick={() => setScene(s)}
              className={`rounded-full px-3 py-1 text-[12px] font-semibold transition ${s === scene ? "bg-white text-black" : "bg-white/10 text-white/80 hover:bg-white/20"}`}
            >
              {SCENE_LABEL[s]}
            </button>
          ))}
        </div>
        <button
          type="button"
          onClick={close}
          aria-label={td("visualizer.close", "Close")}
          className="rounded-full bg-white/10 p-2 text-white/80 transition hover:bg-white/20"
        >
          <X size={18} />
        </button>
      </div>

      <div className={`pointer-events-none absolute inset-x-0 top-16 flex justify-center text-[12.5px] text-white/50 transition-opacity duration-500 ${hint ? "opacity-100" : "opacity-0"}`}>
        {td("visualizer.hint", "Esc to close · ← → or 1–4 to switch scenes")}
      </div>
    </div>
  );
}
