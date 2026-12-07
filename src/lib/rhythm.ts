// « Music rhythm »: the dock moves with the song playing. The backend streams the speakers' loudness (`audio:level`,
// 0..1, src-tauri/src/rhythm.rs); this follows it with a fast-rising, slow-falling envelope, spots the beats (a jump
// well above the recent average) and writes two CSS variables on the dock's bar, every frame, without re-rendering
// React:
//   --lb-level  0..1  how loud it is now (smoothed)
//   --lb-beat   0..1  1 on a beat, fading out in ~300 ms
// index.css turns them into the chosen look (data-rhythm on the bar): pulse, bounce or bar.

import { useEffect, type RefObject } from "react";
import { listen } from "@tauri-apps/api/event";
import { ipc } from "./ipc";

export type RhythmMode = "off" | "pulse" | "bounce" | "bar";

/** Pure follower, exported for checks: feed levels, read `level` and `beat`. */
export class BeatFollower {
  level = 0;
  beat = 0;
  private average = 0;
  private sinceBeat = 1000;

  /** `dt` in ms since the last sample. */
  push(raw: number, dt: number): void {
    const x = Math.min(1, Math.max(0, raw));
    // Rises at once, falls over ~200 ms.
    this.level = Math.max(x, this.level * Math.exp(-dt / 200));
    // The song's recent loudness (~1.5 s).
    this.average += (x - this.average) * (1 - Math.exp(-dt / 1500));
    this.sinceBeat += dt;
    this.beat *= Math.exp(-dt / 180);
    if (x > 0.06 && x > this.average * 1.3 + 0.02 && this.sinceBeat > 260) {
      this.beat = 1;
      this.sinceBeat = 0;
    }
  }

  /** Time passes without a sample (silence): everything settles. */
  idle(dt: number): void {
    this.level *= Math.exp(-dt / 200);
    this.beat *= Math.exp(-dt / 180);
  }
}

/**
 * Drives `pill`'s rhythm variables while `mode` is on and music plays. `main`: this dock starts and stops the backend
 * stream (extra docks only listen).
 */
export function useMusicRhythm(pill: RefObject<HTMLElement | null>, mode: RhythmMode, playing: boolean, main: boolean, eco: boolean): void {
  const active = mode !== "off" && playing;
  useEffect(() => {
    if (!main) return;
    void ipc.musicRhythm(active, eco ? 15 : 30).catch(() => undefined);
    return () => void (active && ipc.musicRhythm(false).catch(() => undefined));
  }, [active, main, eco]);

  useEffect(() => {
    const el = pill.current;
    if (!el || !active || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const follower = new BeatFollower();
    let last = performance.now();
    let latest = 0;
    let fresh = false;
    const off = listen<number>("audio:level", (e) => {
      latest = e.payload;
      fresh = true;
    });
    let frame = 0;
    const tick = (now: number) => {
      frame = requestAnimationFrame(tick);
      const dt = Math.min(100, now - last);
      last = now;
      if (fresh) follower.push(latest, dt);
      else follower.idle(dt);
      // Silence is sent once: keep following the last value only until it falls.
      fresh = latest > 0.001;
      el.style.setProperty("--lb-level", follower.level.toFixed(3));
      el.style.setProperty("--lb-beat", follower.beat.toFixed(3));
    };
    frame = requestAnimationFrame(tick);
    return () => {
      cancelAnimationFrame(frame);
      void off.then((f) => f());
      el.style.removeProperty("--lb-level");
      el.style.removeProperty("--lb-beat");
    };
  }, [pill, active]);
}
