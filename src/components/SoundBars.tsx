// Sound bars in the two lower corners of the desktop board: they follow the speakers' loudness (`audio:level`,
// src-tauri/src/rhythm.rs) through the shared follower. It is one loudness, not a spectrum: the newest moment is at the
// screen's edge and older ones move towards the middle. Nothing is drawn while it is quiet.
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef } from "react";
import { useHub } from "../engine/DataHub";
import { ipc } from "../lib/ipc";
import { BeatFollower } from "../lib/rhythm";

const BARS = 34;
const WIDTH = 9;
const HEIGHT = 170;

export function SoundBars() {
  const ref = useRef<HTMLCanvasElement | null>(null);
  const on = useHub((s) => s.media.status === "Playing" && !s.fullscreen);
  useEffect(() => {
    const canvas = ref.current;
    const ctx = canvas?.getContext("2d");
    if (!on || !canvas || !ctx) return;
    void ipc.musicRhythm(true, 30, "desk").catch(() => undefined);
    const follower = new BeatFollower();
    const past = new Array<number>(BARS).fill(0);
    let latest = 0;
    const off = listen<number>("audio:level", (e) => {
      latest = e.payload;
    });
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    let [last, moved, frame] = [performance.now(), 0, 0];
    const draw = (now: number) => {
      frame = requestAnimationFrame(draw);
      const dt = Math.min(100, now - last);
      last = now;
      if (latest > 0.001) follower.push(latest, dt);
      else follower.idle(dt);
      if (now - moved < (calm ? 120 : 45)) return;
      moved = now;
      past.unshift(follower.level);
      past.pop();
      const [w, h] = [Math.round(window.innerWidth * devicePixelRatio), Math.round(HEIGHT * devicePixelRatio)];
      if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
      ctx.setTransform(devicePixelRatio, 0, 0, devicePixelRatio, 0, 0);
      ctx.clearRect(0, 0, window.innerWidth, HEIGHT);
      ctx.fillStyle = getComputedStyle(canvas).color;
      past.forEach((level, i) => {
        const height = level * HEIGHT * (0.72 + 0.28 * Math.sin(i * 1.9));
        if (height < 1.5) return;
        ctx.globalAlpha = 0.8 * (1 - i / BARS);
        for (const x of [6 + i * WIDTH, window.innerWidth - 6 - (i + 1) * WIDTH]) {
          ctx.beginPath();
          ctx.roundRect(x + 1.5, HEIGHT - height, WIDTH - 3, height + 4, 3);
          ctx.fill();
        }
      });
    };
    frame = requestAnimationFrame(draw);
    return () => {
      cancelAnimationFrame(frame);
      void off.then((f) => f());
      void ipc.musicRhythm(false, undefined, "desk").catch(() => undefined);
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, canvas.width, canvas.height);
    };
  }, [on]);
  return <canvas ref={ref} aria-hidden className="absolute bottom-0 left-0" style={{ width: "100%", height: HEIGHT, color: "var(--lb-accent)" }} />;
}
