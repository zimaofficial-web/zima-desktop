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
import { useLocalState, useMedia, useNow, useSettings } from "../lib/hooks";
import { BeatFollower } from "../lib/rhythm";
import { useAmbientColors } from "../lib/useAmbient";
import { useLyrics } from "../lib/useLyrics";
import { formatTime } from "../lib/format";
import { Music, Pause, Play, SkipBack, SkipForward } from "lucide-react";

type Scene = "player" | "orb" | "rings" | "wave" | "bars" | "stars" | "threads" | "planet";
const SCENES: Scene[] = ["player", "orb", "rings", "wave", "bars", "stars", "threads", "planet"];
const SCENE_LABEL: Record<Scene, string> = { player: "Player", orb: "Orb", rings: "Rings", wave: "Wave", bars: "Bars", stars: "Stars", threads: "Threads", planet: "Planet" };

/** Fixed random numbers, so a scene looks the same each time. */
function seeded(seed: number): () => number {
  return () => {
    seed = (seed * 16807) % 2147483647;
    return seed / 2147483647;
  };
}

/** The song itself: cover, the words being sung, and the time, on the cover's own colours. */
function PlayerScene() {
  const { t } = useI18n();
  const media = useMedia();
  const settings = useSettings();
  const lyrics = useLyrics(media, settings?.showLyrics ?? false);
  const [a, b, c] = useAmbientColors(true);
  const now = useNow(1000);
  const playing = media.status === "Playing";
  const at = Math.min(media.durationMs, media.positionMs + (playing && media.positionAt > 0 ? Math.max(0, now - media.positionAt) : 0));
  const clock = (ms: number) => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;
  const [one, two, three] = [a ?? "var(--lb-accent)", b ?? a ?? "#101828", c ?? "#05070d"];
  const button = (action: "previous" | "toggle" | "next", Icon: typeof Play, label: string, on = true) => (
    <button type="button" disabled={!on} aria-label={label} title={label} onClick={() => void ipc.mediaCommand(action).catch(() => undefined)} className={`flex items-center justify-center rounded-full transition hover:bg-white/20 disabled:opacity-30 ${action === "toggle" ? "h-14 w-14 bg-white/15" : "h-11 w-11"}`}>
      <Icon size={action === "toggle" ? 24 : 20} fill="currentColor" strokeWidth={1.8} />
    </button>
  );
  const near = lyrics.hasSynced ? [-1, 0, 1, 2].map((d) => ({ d, line: lyrics.lines[lyrics.index + d]?.text ?? "" })) : [];
  return (
    <div className="absolute inset-0 overflow-hidden" style={{ background: `radial-gradient(90% 90% at 15% 10%, color-mix(in oklch, ${one} 70%, black), transparent 70%), radial-gradient(80% 80% at 95% 90%, color-mix(in oklch, ${two} 60%, black), transparent 70%), color-mix(in oklch, ${three} 35%, black)` }}>
      {media.thumbnail && <img src={media.thumbnail} alt="" className="absolute inset-0 h-full w-full scale-125 object-cover opacity-30" style={{ filter: "blur(70px) saturate(1.4)" }} />}
      <div className="absolute inset-x-0 top-[7vh] text-center text-[4.4vh] font-semibold tabular-nums text-white/70">{formatTime(new Date(now))}</div>
      <div className="absolute inset-0 flex items-center justify-center gap-[5vw] px-[7vw]">
        <div className="flex shrink-0 flex-col" style={{ width: "min(34vw, 48vh)" }}>
          <span className="flex aspect-square w-full items-center justify-center overflow-hidden rounded-[28px] bg-white/10" style={{ boxShadow: "0 30px 80px rgb(0 0 0 / 0.5)" }}>
            {media.thumbnail ? <img src={media.thumbnail} alt="" className="h-full w-full object-cover" /> : <Music size={72} strokeWidth={1.4} className="opacity-60" />}
          </span>
          <span className="mt-6 truncate text-[26px] font-bold leading-tight">{media.available && media.title ? media.title : t("desk.player.none")}</span>
          <span className="truncate text-[17px] text-white/70">{media.available ? media.artist : ""}</span>
          {media.available && media.durationMs > 0 && (
            <span className="mt-4 flex items-center gap-3 text-[12px] tabular-nums text-white/70">
              {clock(at)}
              <span className="h-1 flex-1 overflow-hidden rounded-full bg-white/20">
                <span className="block h-full rounded-full bg-white" style={{ width: `${(at / media.durationMs) * 100}%` }} />
              </span>
              {clock(media.durationMs)}
            </span>
          )}
          {media.available && (
            <span className="mt-4 flex items-center justify-center gap-4">
              {button("previous", SkipBack, t("common.previous"), media.canPrevious)}
              {button("toggle", playing ? Pause : Play, t(playing ? "common.pause" : "common.play"))}
              {button("next", SkipForward, t("common.next"), media.canNext)}
            </span>
          )}
        </div>
        {near.some((n) => n.line) && (
          <div className="flex min-w-0 max-w-[46vw] flex-1 flex-col gap-[2.2vh]" aria-live="polite">
            {near.map(({ d, line }) => (
              <span key={lyrics.index + d} className="font-bold leading-[1.12] transition-all duration-500" style={{ fontSize: d === 0 ? "clamp(30px, 6.4vh, 76px)" : "clamp(20px, 3.6vh, 42px)", opacity: d === 0 ? 1 : 0.38, textWrap: "balance" }}>
                {line}
              </span>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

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
      else if (/^[1-8]$/.test(e.key)) setScene(SCENES[Number(e.key) - 1]);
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

    const random = seeded(7);
    const stars = Array.from({ length: 420 }, () => ({ angle: random() * Math.PI * 2, depth: random(), size: 0.6 + random() * 1.8 }));
    const spots = Array.from({ length: 9 }, () => ({ at: random() * Math.PI * 2, lat: random() * 1.5 - 0.75, size: 0.08 + random() * 0.2 }));
    let turn = 0;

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
      turn += dt * (reduce ? 0.00004 : 0.0002) * (1 + energy * 2);
      if (S === "player") {
        // Drawn by PlayerScene, over this canvas.
      } else if (S === "stars") {
        // Flying through stars: faster and longer trails on the beat.
        const far = Math.hypot(W, H) / 2;
        const speed = (reduce ? 0.00003 : 0.00012) * dt * (1 + energy * 4 + beat * 3);
        const glow = ctx.createRadialGradient(cx, cy, 0, cx, cy, far * (0.3 + energy * 0.4));
        glow.addColorStop(0, accent);
        glow.addColorStop(1, "rgba(0,0,0,0)");
        ctx.globalAlpha = 0.05 + beat * 0.08;
        ctx.fillStyle = glow;
        ctx.fillRect(0, 0, W, H);
        ctx.lineCap = "round";
        for (const [i, s] of stars.entries()) {
          s.depth += speed * (0.4 + s.depth * 2);
          if (s.depth > 1) s.depth -= 1;
          const near = s.depth * s.depth;
          const tail = Math.max(0, near - (0.008 + energy * 0.03 + beat * 0.05) * s.depth);
          ctx.globalAlpha = Math.min(1, near * 2.4);
          ctx.strokeStyle = i % 4 === 0 ? accent : "#ffffff";
          ctx.lineWidth = s.size * (0.5 + near * 1.6);
          ctx.beginPath();
          ctx.moveTo(cx + Math.cos(s.angle) * tail * far * 1.1, cy + Math.sin(s.angle) * tail * far * 1.1);
          ctx.lineTo(cx + Math.cos(s.angle) * near * far * 1.1, cy + Math.sin(s.angle) * near * far * 1.1);
          ctx.stroke();
        }
      } else if (S === "threads") {
        // Threads of light winding around each other; loud music pulls them apart.
        const size = Math.min(W, H) * (0.24 + energy * 0.16);
        for (let k = 0; k < 5; k++) {
          ctx.globalAlpha = 0.32 + beat * 0.4;
          ctx.strokeStyle = k % 2 ? "#ffffff" : accent;
          ctx.lineWidth = 1 + beat * 1.6;
          ctx.beginPath();
          for (let i = 0; i <= 260; i++) {
            const q = (i / 260) * Math.PI * 2;
            const bend = 1 + 0.32 * Math.sin(q * (3 + k) + turn * 9 + k) + 0.22 * energy * Math.sin(q * (7 + k * 2) - turn * 14);
            const x = cx + Math.cos(q * 2 + turn * 3 + k * 1.3) * size * bend;
            const y = cy + Math.sin(q * 3 + turn * 2 + k * 0.7) * size * bend;
            if (i === 0) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
          }
          ctx.stroke();
        }
      } else if (S === "planet") {
        // A turning planet with a ring; the beat lights its edge.
        ctx.globalCompositeOperation = "source-over";
        const r = Math.min(W, H) * (0.24 + energy * 0.02);
        const ring = (from: number, to: number) => {
          ctx.save();
          ctx.translate(cx, cy);
          ctx.rotate(-0.36);
          for (let k = 0; k < 16; k++) {
            ctx.globalAlpha = (k % 5 === 3 ? 0.1 : 0.42) * (0.7 + beat * 0.3);
            ctx.strokeStyle = k % 3 ? "#e9edf7" : accent;
            ctx.lineWidth = r * 0.042;
            ctx.beginPath();
            ctx.ellipse(0, 0, r * (1.42 + k * 0.045), r * (0.36 + k * 0.0115), 0, from, to);
            ctx.stroke();
          }
          ctx.restore();
        };
        ctx.globalAlpha = 1;
        ctx.fillStyle = "#04060c";
        ctx.fillRect(0, 0, W, H);
        for (const s of stars.slice(0, 160)) {
          ctx.globalAlpha = 0.25 + 0.5 * Math.abs(Math.sin(s.angle * 9 + t * s.size));
          ctx.fillStyle = "#ffffff";
          ctx.fillRect(((s.angle / (Math.PI * 2)) * W + s.size * 90) % W, (s.size * 7919) % H, s.size * 0.8, s.size * 0.8);
        }
        ring(Math.PI, Math.PI * 2);
        ctx.save();
        ctx.beginPath();
        ctx.arc(cx, cy, r, 0, Math.PI * 2);
        ctx.clip();
        ctx.globalAlpha = 1;
        ctx.fillStyle = accent;
        ctx.fillRect(cx - r, cy - r, r * 2, r * 2);
        for (let k = 0; k < 9; k++) {
          ctx.globalAlpha = 0.14 + 0.1 * (k % 3);
          ctx.fillStyle = k % 2 ? "#ffffff" : "#000000";
          ctx.beginPath();
          const y = cy - r + (k + 0.5) * ((r * 2) / 9);
          ctx.moveTo(cx - r, y);
          for (let i = 0; i <= 40; i++) ctx.lineTo(cx - r + (i / 40) * r * 2, y + Math.sin(i * 0.35 + k * 2 + turn * 12) * r * (0.025 + energy * 0.05));
          ctx.lineTo(cx + r, y + r * 0.13);
          ctx.lineTo(cx - r, y + r * 0.13);
          ctx.fill();
        }
        for (const s of spots) {
          const a = s.at + turn * 5;
          if (Math.cos(a) < 0) continue;
          ctx.globalAlpha = 0.16 * Math.cos(a);
          ctx.fillStyle = "#ffffff";
          ctx.beginPath();
          ctx.ellipse(cx + Math.sin(a) * r * Math.cos(s.lat), cy + Math.sin(s.lat) * r, s.size * r * Math.max(0.1, Math.cos(a)), s.size * r * 0.45, 0, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.globalAlpha = 1;
        const shade = ctx.createRadialGradient(cx - r * 0.55, cy - r * 0.5, r * 0.1, cx - r * 0.2, cy - r * 0.15, r * 1.35);
        shade.addColorStop(0, "rgba(255,255,255,0.28)");
        shade.addColorStop(0.35, "rgba(0,0,0,0)");
        shade.addColorStop(1, "rgba(0,0,0,0.94)");
        ctx.fillStyle = shade;
        ctx.fillRect(cx - r, cy - r, r * 2, r * 2);
        ctx.restore();
        ctx.globalAlpha = 0.25 + beat * 0.6;
        ctx.strokeStyle = accent;
        ctx.lineWidth = 2 + beat * 5;
        ctx.beginPath();
        ctx.arc(cx, cy, r, Math.PI * 0.75, Math.PI * 1.7);
        ctx.stroke();
        ring(0, Math.PI);
      } else if (S === "orb") {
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
      {scene === "player" && <PlayerScene />}

      {nowPlaying && scene !== "player" && (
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
        {td("visualizer.hint", "Esc to close · ← → or 1–8 to switch scenes")}
      </div>
    </div>
  );
}
