// The desktop cards' own faces for widgets the dock has too (clock, weather, music), and what moves on them.
// The board's window covers the screen: everything that moves there costs a redraw. So movement goes in steps (a few
// pictures a second, never the display's rate), and holds still on battery and on Linux until the pointer is on the card.

import { Pause, Play, SkipBack, SkipForward } from "lucide-react";
import { useEffect, useState } from "react";
import { useHub } from "../engine/DataHub";
import { useI18n } from "../i18n";
import { formatHour } from "../lib/format";
import { useNow } from "../lib/hooks";
import { ipc } from "../lib/ipc";
import { IS_WINDOWS } from "../lib/platform";
import type { MediaState, WeatherData } from "../types/zima";

interface BatteryManager extends EventTarget {
  charging: boolean;
}

/** False: hold still until the pointer is on the card. */
export function useLively(): boolean {
  const [plugged, setPlugged] = useState(true);
  const hidden = useHub((s) => s.fullscreen);
  useEffect(() => {
    let battery: BatteryManager | null = null;
    const read = () => battery && setPlugged(battery.charging);
    void (navigator as { getBattery?: () => Promise<BatteryManager> }).getBattery?.().then((b) => {
      battery = b;
      b.addEventListener("chargingchange", read);
      read();
    }).catch(() => undefined);
    return () => battery?.removeEventListener("chargingchange", read);
  }, []);
  return IS_WINDOWS && plugged && !hidden;
}

// ---------------------------------------------------------------- Clock

/** A dial: ticks around the edge of the card, the second hand in the accent colour. `note` replaces the date (a timer). */
export function DialFace({ now, note }: { now: Date; note: string | null }) {
  const { locale } = useI18n();
  const seconds = new Date(useNow(1000));
  const [h, m, s] = [seconds.getHours(), seconds.getMinutes(), seconds.getSeconds()];
  const hand = (angle: number, from: number, to: number, width: number, color: string) => (
    <line x1={82} x2={82} y1={82 - from} y2={82 - to} stroke={color} strokeWidth={width} strokeLinecap="round" transform={`rotate(${angle} 82 82)`} />
  );
  // From the middle to the rounded edge, so the ticks follow the card's shape and not a circle.
  const edge = (i: number) => {
    const a = (i * 6 * Math.PI) / 180;
    const k = Math.pow(Math.abs(Math.sin(a)) ** 5 + Math.abs(Math.cos(a)) ** 5, -1 / 5);
    return [Math.sin(a) * k, -Math.cos(a) * k];
  };
  return (
    <svg viewBox="0 0 164 164" width={164} height={164} className="absolute inset-0" aria-hidden>
      {Array.from({ length: 60 }, (_, i) => {
        const [x, y] = edge(i);
        const main = i % 5 === 0;
        return <line key={i} x1={82 + x * 72} y1={82 + y * 72} x2={82 + x * (main ? 64 : 68)} y2={82 + y * (main ? 64 : 68)} stroke="#fff" strokeOpacity={main ? 0.95 : 0.32} strokeWidth={main ? 2.4 : 1.3} strokeLinecap="round" />;
      })}
      {[12, 3, 6, 9].map((n, i) => (
        <text key={n} x={82 + [0, 50, 0, -50][i]} y={82 + [-47, 0, 47, 0][i]} fill="#fff" fontSize={18} fontWeight={700} textAnchor="middle" dominantBaseline="central">{n}</text>
      ))}
      <text x={82} y={note ? 108 : 107} fill={note ? "var(--desk-accent)" : "#fff"} fillOpacity={note ? 1 : 0.72} fontSize={note ? 14 : 11.5} fontWeight={700} textAnchor="middle">
        {note ?? new Intl.DateTimeFormat(locale, { weekday: "short", day: "numeric" }).format(now)}
      </text>
      {hand((h % 12) * 30 + m / 2, 0, 33, 6, "#fff")}
      {hand(m * 6 + s / 10, 0, 53, 4.4, "#fff")}
      {hand(s * 6, -12, 60, 1.8, "var(--desk-accent)")}
      <circle cx={82} cy={82} r={4.6} fill="var(--desk-accent)" />
      <circle cx={82} cy={82} r={1.7} fill="#10131c" />
    </svg>
  );
}

// ---------------------------------------------------------------- Weather

type Sky = "clear" | "partly" | "cloud" | "fog" | "rain" | "snow" | "storm";
function skyOf(code: number | null): Sky {
  if (code === null || code === 3) return "cloud";
  if (code === 0) return "clear";
  if (code <= 2) return "partly";
  if (code <= 48) return "fog";
  if (code >= 95) return "storm";
  if ((code >= 71 && code <= 77) || code === 85 || code === 86) return "snow";
  return "rain";
}

const DAY: Record<Sky, string> = {
  clear: "#0f5fc9, #3f97ee 60%, #7cc3fb", partly: "#1a62bd, #4a94dd 60%, #86bdec", cloud: "#43586f, #64798f 60%, #8295a7", fog: "#56646f, #7b8993",
  rain: "#24344a, #40566f 60%, #5b7085", snow: "#4b6788, #7089a6 60%, #91a7be", storm: "#171b2e, #343a57 60%, #4e5475",
};
const NIGHT: Record<Sky, string> = {
  clear: "#050920, #131c4c 60%, #2c3474", partly: "#080d25, #1a2350 60%, #343c70", cloud: "#10162a, #252f4a 60%, #3b4663", fog: "#1a2130, #39424f",
  rain: "#0c1424, #1c2b42 60%, #2f4059", snow: "#16213a, #30405f 60%, #4d5f7f", storm: "#090b18, #1c1f38 60%, #333757",
};
const DUSK = "#2d3585, #a04f94 48%, #ee7d62 80%, #ffb765";

function Cloud({ x, y, size, opacity, seconds, dark = false }: { x: number; y: number; size: number; opacity: number; seconds: number; dark?: boolean }) {
  return (
    <svg className="lb-sky-cloud absolute" viewBox="0 0 120 60" width={size} height={size / 2} style={{ left: x, top: y, opacity, animationDuration: `${seconds}s` }} aria-hidden>
      <path d="M22 56 A17 17 0 0 1 22 23 A25 25 0 0 1 68 14 A19 19 0 0 1 97 30 A13.5 13.5 0 0 1 98 56 Z" fill={dark ? "url(#sky-dark)" : "url(#sky-white)"} />
    </svg>
  );
}

const STARS = Array.from({ length: 34 }, (_, i) => ({ x: (i * 137.5) % 344, y: (i * 61.8) % 104, r: 0.5 + ((i * 7) % 10) / 11 }));

/** The sky as it is outside now: day, dusk or night, with its clouds, rain, snow or stars. */
export function SkyScene({ d }: { d: WeatherData }) {
  const lively = useLively();
  const hour = new Date(useNow(60_000)).getHours();
  const sky = skyOf(d.code);
  const open = sky === "clear" || sky === "partly";
  const dusk = d.isDay && open && (hour >= 17 || hour < 7);
  const wet = sky === "rain" || sky === "storm";
  return (
    <div aria-hidden className="lb-sky absolute inset-0 overflow-hidden" data-lively={lively} style={{ borderRadius: "inherit", background: `linear-gradient(168deg, ${dusk ? DUSK : (d.isDay ? DAY : NIGHT)[sky]})` }}>
      <svg width={0} height={0} className="absolute">
        <linearGradient id="sky-white" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="#fff" /><stop offset="1" stopColor="#fff" stopOpacity={0.35} /></linearGradient>
        <linearGradient id="sky-dark" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stopColor="#aab6c8" /><stop offset="1" stopColor="#4d5a70" stopOpacity={0.6} /></linearGradient>
      </svg>
      {!d.isDay && open && (
        <svg className="absolute inset-0" width={344} height={164}>
          {STARS.map((s) => <circle key={s.x} cx={s.x} cy={s.y} r={s.r} fill="#fff" fillOpacity={0.35 + s.r / 2.4} />)}
        </svg>
      )}
      {open && (d.isDay
        ? <div className="absolute rounded-full" style={{ insetInlineEnd: 38, top: dusk ? 48 : 16, width: 56, height: 56, background: dusk ? "radial-gradient(circle, #fff3d0, #ffd27a)" : "radial-gradient(circle, #fffbe6, #ffd84d)", boxShadow: "0 0 24px 8px rgb(255 226 130 / 0.55), 0 0 80px 34px rgb(255 226 130 / 0.28)" }} />
        : <div className="absolute rounded-full" style={{ insetInlineEnd: 40, top: 18, width: 46, height: 46, boxShadow: "inset -13px 7px 0 0 #f4efdc", transform: "rotate(-18deg)", filter: "drop-shadow(0 0 14px rgb(244 239 220 / 0.5))" }} />)}
      {sky === "partly" && <><Cloud x={214} y={44} size={96} opacity={0.94} seconds={46} /><Cloud x={150} y={18} size={58} opacity={0.5} seconds={70} /></>}
      {(sky === "cloud" || wet || sky === "snow") && (
        <>
          <Cloud x={206} y={8} size={128} opacity={wet ? 0.85 : 0.9} seconds={60} dark={wet} />
          <Cloud x={136} y={-6} size={104} opacity={0.5} seconds={84} dark={wet} />
          <Cloud x={262} y={40} size={92} opacity={0.6} seconds={48} dark={wet} />
        </>
      )}
      {sky === "fog" && [26, 52, 78].map((y, i) => <div key={y} className="lb-sky-cloud absolute rounded-full" style={{ left: 130 + i * 22, top: y, width: 210, height: 14, background: "linear-gradient(90deg, transparent, rgb(255 255 255 / 0.4), transparent)", animationDuration: `${40 + i * 14}s` }} />)}
      {wet && <div className="lb-sky-rain absolute" />}
      {sky === "snow" && <div className="lb-sky-snow absolute" />}
      {sky === "storm" && <svg className="lb-sky-bolt absolute" style={{ left: 252, top: 58 }} width={28} height={46} viewBox="0 0 28 46"><path d="M17 0 L2 26 H12 L8 46 L26 17 H15 Z" fill="#ffe169" /></svg>}
      <div className="absolute inset-0" style={{ background: "linear-gradient(180deg, rgb(0 0 0 / 0.1), transparent 34%, rgb(0 0 0 / 0.3))" }} />
    </div>
  );
}

/** The next hours, along the card's lower edge. */
export function Hours({ d, glyph, degrees }: { d: WeatherData; glyph: (code: number | null, day: boolean) => React.ReactNode; degrees: (v: number | null) => string }) {
  return (
    <div className="relative flex justify-between">
      {d.hourly.slice(1, 7).map((h) => {
        const at = new Date(h.time);
        return (
          <span key={h.time} className="flex flex-col items-center gap-[3px]">
            <span style={{ fontSize: 10.5, opacity: 0.82 }}>{formatHour(at)}</span>
            <span className="flex items-center gap-1 font-semibold tabular-nums" style={{ fontSize: 13 }}>{glyph(h.code, at.getHours() >= 6 && at.getHours() < 19)}{degrees(h.temp)}</span>
          </span>
        );
      })}
    </div>
  );
}

// ---------------------------------------------------------------- Music

/** Previous, play or pause, next. */
export function Transport({ media, large = false }: { media: MediaState; large?: boolean }) {
  const { t } = useI18n();
  const playing = media.status === "Playing";
  const button = (action: "previous" | "toggle" | "next", Icon: typeof Play, label: string, on = true) => (
    <button
      type="button"
      className="lb-tile-btn lb-focus"
      style={action === "toggle" ? { width: large ? 46 : 36, height: large ? 46 : 36, background: "#fff", color: "#14161d" } : undefined}
      disabled={!on}
      aria-label={label}
      title={label}
      onClick={(e) => {
        e.stopPropagation();
        void ipc.mediaCommand(action).catch(() => undefined);
      }}
    >
      <Icon size={action === "toggle" ? (large ? 21 : 16) : large ? 20 : 16} strokeWidth={2.2} fill="currentColor" />
    </button>
  );
  return (
    <span dir="ltr" className="flex items-center" style={{ gap: large ? 14 : 6 }}>
      {button("previous", SkipBack, t("common.previous"), media.canPrevious)}
      {button("toggle", playing ? Pause : Play, t(playing ? "common.pause" : "common.play"))}
      {button("next", SkipForward, t("common.next"), media.canNext)}
    </span>
  );
}

/** The cover as a sleeve, its record half out. It turns while the music plays. */
export function RecordSleeve({ cover, playing, size, tint }: { cover: string | null; playing: boolean; size: number; tint?: string }) {
  const lively = useLively();
  return (
    <span className="relative shrink-0" style={{ width: size * 1.36, height: size }}>
      <span className="lb-record absolute" data-turning={playing} data-lively={lively} style={{ width: size * 0.94, height: size * 0.94, top: size * 0.03, left: playing ? size * 0.42 : size * 0.2 }}>
        <span className="absolute inset-[33%] overflow-hidden rounded-full" style={{ background: tint ?? "var(--desk-accent)" }}>
          {cover && <img src={cover} alt="" draggable={false} className="h-full w-full object-cover" />}
        </span>
        <span className="absolute inset-[47.5%] rounded-full" style={{ background: "#0b0c10" }} />
      </span>
      <span className="absolute inset-y-0 left-0 overflow-hidden rounded-[12px]" style={{ width: size, background: "linear-gradient(140deg, color-mix(in oklch, var(--desk-accent) 70%, #222), #1b1e29)", boxShadow: "0 6px 18px rgb(0 0 0 / 0.42)" }}>
        {cover && <img src={cover} alt="" draggable={false} className="h-full w-full object-cover" />}
      </span>
    </span>
  );
}
