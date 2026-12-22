// Zima cover screen (?window=cover): a full-screen screen Zima fully controls — a big clock (digital or
// analog), the date and an optional greeting, over the theme's glass or a moving Zima wallpaper. The user
// summons it (search "lock", the Zima menu); it is a cover / standby screen, NOT the Windows secure lock
// (Win+L / the PIN still work underneath). Dismiss on click, any key or Esc → closes the window.

import { Music } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { ClockFace } from "./ClockFace";
import { fontStackFor } from "../engine/ThemeEngine";
import { useI18n } from "../i18n";
import { useMedia, useNow, useProvider, useSettings } from "../lib/hooks";
import { settingsWallColors, useMovingWallpaper } from "../lib/zimaWallpapers";
import { ipc } from "../lib/ipc";
import type { WeatherData } from "../types/zima";
import { conditionKey, deg, WeatherGlyph } from "../widgets/WeatherWidget";

const CLOCK_PX: Record<string, number> = { s: 120, m: 170, l: 230, xl: 320 };
const JUSTIFY = { top: "flex-start", center: "center", bottom: "flex-end" } as const;

const LINE: CSSProperties = { display: "flex", alignItems: "center", gap: 8, maxWidth: "min(80vw, 720px)", fontSize: 18, fontWeight: 500, textShadow: "0 2px 8px rgb(0 0 0 / 0.4)" };

/** Title and artist of the playing track; nothing while paused or stopped. */
function NowPlayingLine({ fontFamily }: { fontFamily: string }) {
  const media = useMedia();
  if (!media.available || !media.title || media.status !== "Playing") return null;
  return (
    <div style={{ ...LINE, fontFamily }}>
      <Music size={18} strokeWidth={2.2} className="shrink-0" />
      <span className="min-w-0 truncate">
        {media.title}
        {media.artist && <span style={{ opacity: 0.7 }}> · {media.artist}</span>}
      </span>
    </div>
  );
}

/** Temperature and condition from the weather provider; nothing until it has a reading. */
function WeatherLine({ fontFamily }: { fontFamily: string }) {
  const { t } = useI18n();
  const { data } = useProvider<WeatherData>("weather");
  if (!data || data.current === null) return null;
  return (
    <div style={{ ...LINE, fontFamily }}>
      <WeatherGlyph code={data.code} isDay={data.isDay} size={20} />
      <span className="tabular-nums">{deg(data.current)}</span>
      <span style={{ opacity: 0.85 }}>{t(conditionKey(data.code))}</span>
    </div>
  );
}

export function CoverScreen() {
  const settings = useSettings();
  const nowMs = useNow(1000, true);
  const now = new Date(nowMs);
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const [closing, setClosing] = useState(false);

  const mode = settings?.coverClock ?? "digital";
  const size = CLOCK_PX[settings?.coverClockSize ?? "l"] ?? CLOCK_PX.l;
  const seconds = settings?.coverSeconds ?? false;
  const glass = settings?.coverGlass ?? true;
  const bg = settings?.coverBackground ?? "theme";
  const greeting = (settings?.coverGreeting ?? "").trim();
  const position = settings?.coverPosition ?? "center";
  const font = fontStackFor(settings?.coverFont ?? settings?.uiFont ?? "system");
  const colors = settingsWallColors({ theme: settings?.theme ?? "liquid-glass", accent: settings?.accent ?? "#0A84FF" });

  // A moving Zima wallpaper behind the clock when the background isn't the plain theme gradient.
  useMovingWallpaper(canvas, bg === "theme" ? "flow" : bg, colors, { fps: bg === "theme" ? 0 : settings?.ecoMode ? 12 : 24, speed: 1, scale: 0.66 });

  // The biggest size at or under the chosen one that fits: XL with seconds is wider than a laptop screen.
  const card = useRef<HTMLDivElement | null>(null);
  const [fitted, setFitted] = useState(size);
  const digits = String(now.getHours() % 12 || 12).length;
  useLayoutEffect(() => {
    const fit = () => {
      const face = card.current?.firstElementChild as HTMLElement | null;
      if (!card.current || !face) return;
      const shown = Number(card.current.dataset.size);
      const box = face.getBoundingClientRect();
      if (!shown || !box.width || !box.height) return;
      const room = { w: window.innerWidth * 0.92 - (glass ? 100 : 0), h: window.innerHeight * 0.5 };
      setFitted(Math.floor(Math.min(size, (room.w * shown) / box.width, (room.h * shown) / box.height)));
    };
    fit();
    void document.fonts?.ready.then(fit);
    window.addEventListener("resize", fit);
    return () => window.removeEventListener("resize", fit);
  }, [size, mode, seconds, font, glass, digits]);

  const dismiss = () => {
    if (closing) return;
    setClosing(true);
    window.setTimeout(() => void ipc.coverScreen(false).catch(() => undefined), 180);
  };

  useEffect(() => {
    const onKey = () => dismiss();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const dateText = now.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" });

  return (
    <div
      role="button"
      tabIndex={0}
      onClick={dismiss}
      style={{
        position: "fixed",
        inset: 0,
        overflow: "hidden",
        background: `radial-gradient(130% 130% at 50% 0%, ${colors.raised}, ${colors.base})`,
        color: "#fff",
        cursor: "default",
        opacity: closing ? 0 : 1,
        transition: "opacity 180ms ease",
        userSelect: "none",
      }}
    >
      {bg !== "theme" && <canvas ref={canvas} style={{ position: "absolute", inset: 0, width: "100vw", height: "100vh", opacity: 0.9 }} />}
      {/* a soft dark veil so the clock stays legible over any background */}
      <div style={{ position: "absolute", inset: 0, background: "linear-gradient(180deg, rgb(0 0 0 / 0.15), rgb(0 0 0 / 0.35))" }} />
      <div
        style={{
          position: "relative",
          height: "100%",
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: JUSTIFY[position] ?? JUSTIFY.center,
          // Bottom keeps clear of the dismiss hint.
          padding: position === "center" ? 0 : "8vh 0 max(8vh, 76px)",
          gap: 18,
        }}
      >
        <div
          ref={card}
          data-size={fitted}
          style={
            glass
              ? {
                  padding: mode === "analog" ? "32px" : "26px 48px",
                  borderRadius: 32,
                  background: "rgb(255 255 255 / 0.08)",
                  boxShadow: "inset 0 1px 0 rgb(255 255 255 / 0.25), 0 24px 60px rgb(0 0 0 / 0.35)",
                  backdropFilter: "blur(24px) saturate(1.3)",
                  WebkitBackdropFilter: "blur(24px) saturate(1.3)",
                  border: "1px solid rgb(255 255 255 / 0.14)",
                  display: "flex",
                }
              : { display: "flex" }
          }
        >
          <ClockFace now={now} mode={mode} size={fitted} seconds={seconds} fontFamily={font} color="#fff" />
        </div>
        <div style={{ fontFamily: font, fontSize: 22, fontWeight: 500, opacity: 0.85, textShadow: "0 2px 8px rgb(0 0 0 / 0.4)" }}>{dateText}</div>
        {settings?.coverWeather && <WeatherLine fontFamily={font} />}
        {settings?.coverNowPlaying && <NowPlayingLine fontFamily={font} />}
        {greeting && <div style={{ fontFamily: font, fontSize: 28, fontWeight: 600, textShadow: "0 2px 10px rgb(0 0 0 / 0.5)" }}>{greeting}</div>}
      </div>
      <div style={{ position: "absolute", bottom: 28, left: 0, right: 0, textAlign: "center", fontFamily: font, fontSize: 13, opacity: 0.6 }}>
        Press any key or click to dismiss
      </div>
    </div>
  );
}
