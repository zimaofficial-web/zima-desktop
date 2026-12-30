// Cards made for the desktop board: bigger than a dock widget, and only drawn there. They share one size grid (DESK_BOX,
// deskLayout.ts) and one glass (`.lb-tile`, index.css), made from the wallpaper behind them.

import { convertFileSrc } from "@tauri-apps/api/core";
import { ChevronLeft, ChevronRight, ImagePlus, Laptop, Smartphone, Zap } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useHub } from "../engine/DataHub";
import { useI18n } from "../i18n";
import { DESK_BOX, type DeskWidgetId } from "../lib/deskLayout";
import { formatGb, formatTime } from "../lib/format";
import { useMedia, useNow, useSettings, useTelemetry } from "../lib/hooks";
import { errorMessage, ipc } from "../lib/ipc";
import { usePhone } from "../lib/phone";
import { useAmbientColors } from "../lib/useAmbient";
import { useLyrics } from "../lib/useLyrics";
import type { WidgetProps } from "../types/zima";
import { RecordSleeve, Transport, useLively } from "./DeskFaces";
import { SeekBar } from "./MediaController";
import { EXTENSIONS } from "./MediaFrameWidget";
import { AnimatedTime } from "./UtilityWidgets";

export const boxStyle = (id: DeskWidgetId): React.CSSProperties => ({ width: DESK_BOX[id][0], height: DESK_BOX[id][1] });

// ---------------------------------------------------------------- Large clock

/** No card at all: the time in large figures right on the wallpaper. */
export function BigClockTile() {
  const { locale } = useI18n();
  const now = new Date(useNow(60_000));
  const text = formatTime(now);
  // « 10:09 AM »: the figures large, the rest small beside them.
  const figures = /[\p{Nd}]+\D[\p{Nd}]+/u.exec(text)?.[0] ?? text;
  return (
    <div className="lb-bigclock flex flex-col items-center justify-center" style={boxStyle("bigclock")}>
      <span className="font-semibold first-letter:uppercase" style={{ fontSize: 17 }}>
        {new Intl.DateTimeFormat(locale, { weekday: "long", day: "numeric", month: "long" }).format(now)}
      </span>
      <span className="flex items-baseline leading-none tabular-nums" style={{ fontSize: 116, fontWeight: 800, letterSpacing: "-0.055em" }}>
        <AnimatedTime value={figures} />
        {figures !== text && <span style={{ fontSize: 20, fontWeight: 700, letterSpacing: 0, marginInlineStart: 10 }}>{text.replace(figures, "").trim()}</span>}
      </span>
    </div>
  );
}

// ---------------------------------------------------------------- Month

export function MonthTile() {
  const { locale, t } = useI18n();
  const today = new Date(useNow(60_000));
  const [offset, setOffset] = useState(0);
  const first = new Date(today.getFullYear(), today.getMonth() + offset, 1);
  const days = new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate();
  const lead = (first.getDay() + 6) % 7; // Monday first
  const cells = [...Array<null>(lead).fill(null), ...Array.from({ length: days }, (_, i) => i + 1)];
  const letter = new Intl.DateTimeFormat(locale, { weekday: "narrow" });
  const step = (by: number, Icon: typeof ChevronLeft, label: string) => (
    <button type="button" className="lb-tile-btn lb-focus" aria-label={label} title={label} onClick={() => setOffset((o) => o + by)}>
      <Icon size={15} strokeWidth={2.4} />
    </button>
  );
  const name = (style: Intl.DateTimeFormatOptions, d = today) => new Intl.DateTimeFormat(locale, style).format(d);
  return (
    <div className="lb-tile flex overflow-hidden" style={boxStyle("month")}>
      <div className="flex w-[118px] shrink-0 flex-col justify-between" style={{ padding: "14px 0 10px 16px", background: "linear-gradient(150deg, color-mix(in oklch, var(--desk-accent) 34%, transparent), transparent 85%)" }}>
        <button type="button" className="lb-focus border-none bg-transparent p-0 text-start" style={{ color: "inherit" }} onClick={() => setOffset(0)}>
          <span className="block truncate font-bold first-letter:uppercase" style={{ fontSize: 14 }}>{name({ weekday: "long" })}</span>
          <span className="block leading-none tabular-nums" style={{ fontSize: 66, fontWeight: 800, letterSpacing: "-0.05em", marginTop: 4, marginInlineStart: -3 }}>{today.getDate()}</span>
        </button>
        <span className="flex items-center" style={{ marginInlineStart: -9 }}>
          {step(-1, ChevronLeft, t("common.previous"))}
          {step(1, ChevronRight, t("common.next"))}
        </span>
      </div>
      <div className="flex min-w-0 flex-1 flex-col" style={{ padding: "14px 14px 8px 8px" }}>
        <span className="truncate font-semibold first-letter:uppercase" style={{ fontSize: 13, paddingInlineStart: 7, marginBottom: 5 }}>{name({ month: "long", year: "numeric" }, first)}</span>
        <div className="grid flex-1 grid-cols-7 text-center tabular-nums" style={{ fontSize: 11.5, gridAutoRows: "1fr" }}>
          {Array.from({ length: 7 }, (_, i) => (
            <span key={`w${i}`} className="font-semibold lb-faint" style={{ fontSize: 10 }}>{letter.format(new Date(2024, 0, 1 + i))}</span>
          ))}
          {cells.map((d, i) => {
            const now = offset === 0 && d === today.getDate();
            return (
              <span key={i} className={`flex items-center justify-center ${now ? "font-extrabold" : ""}`} style={i % 7 > 4 && !now ? { opacity: 0.55 } : undefined}>
                {now ? <span className="flex items-center justify-center rounded-full" style={{ width: 20, height: 20, background: "var(--desk-accent)", color: "#10131c" }}>{d}</span> : d}
              </span>
            );
          })}
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- Photo

/** One picture of the user's, kept by the backend like an Image Frame's (same store, same note). */
export function PhotoTile({ instance }: WidgetProps) {
  const { t } = useI18n();
  const key = `media-frame:${instance.instanceId}`;
  const [name, setName] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const file = useRef<HTMLInputElement | null>(null);
  const hidden = useHub((s) => s.fullscreen);

  useEffect(() => {
    void ipc.getNote(key).then((raw) => {
      const source = raw ? (JSON.parse(raw) as { source?: { kind?: string; name?: string } }).source : null;
      if (source?.kind === "file" && source.name) setName(source.name);
    }).catch(() => undefined);
  }, [key]);

  const choose = async (f: File) => {
    const ext = EXTENSIONS[f.type];
    if (!ext) return setError(t("frame.badType"));
    try {
      const saved = await ipc.mediaFrameSave(new Uint8Array(await f.arrayBuffer()), ext, name);
      await ipc.saveNote(key, JSON.stringify({ source: { kind: "file", name: saved }, fit: "cover", shape: "square" }));
      setName(saved);
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  return (
    <div className="lb-tile overflow-hidden" style={boxStyle(instance.widgetId as DeskWidgetId)}>
      {name && !hidden && <img src={convertFileSrc(name, "wgmedia")} alt="" draggable={false} className="absolute inset-0 h-full w-full object-cover" onError={() => setName(null)} />}
      <button
        type="button"
        className={`lb-focus absolute inset-0 flex h-full w-full flex-col items-center justify-center gap-2 border-none px-4 text-center transition-opacity ${name ? "opacity-0 hover:opacity-100 focus-visible:opacity-100" : ""}`}
        style={{ background: name ? "rgb(0 0 0 / 0.45)" : "transparent", color: name ? "#fff" : "inherit", fontSize: 13 }}
        onClick={() => file.current?.click()}
      >
        <ImagePlus size={24} strokeWidth={2} />
        <span className="font-semibold">{error ?? t("frame.choose")}</span>
      </button>
      <input
        ref={file}
        type="file"
        accept="image/gif,image/png,image/jpeg,image/webp"
        className="hidden"
        onChange={(e) => {
          const f = e.target.files?.[0];
          e.target.value = "";
          if (f) void choose(f);
        }}
      />
    </div>
  );
}

// ---------------------------------------------------------------- Batteries

/** The card as a tank for each device, filled as far as its battery. */
export function BatteryTile() {
  const { t } = useI18n();
  const lively = useLively();
  const history = useTelemetry();
  const pc = history[history.length - 1];
  const { phone, battery, charging } = usePhone(true);
  const devices = [
    ...(pc?.hasBattery && pc.batteryPercent !== null ? [{ key: "pc", Icon: Laptop, name: t("desk.battery.pc"), percent: pc.batteryPercent, charging: pc.charging }] : []),
    ...(phone ? [{ key: "phone", Icon: Smartphone, name: phone.name, percent: battery, charging }] : []),
  ];
  return (
    <div className="lb-tile flex overflow-hidden" style={boxStyle("battery")}>
      {devices.length === 0 && <span className="m-auto px-4 text-center lb-muted" style={{ fontSize: 13 }}>{t("desk.battery.none")}</span>}
      {devices.map(({ key, Icon, name, percent, charging }, i) => {
        const low = percent !== null && percent <= 20 && !charging;
        const color = low ? "#ff5d55" : "#34d15c";
        return (
          <span key={key} className="lb-tank relative flex min-w-0 flex-1 flex-col justify-between overflow-hidden" data-lively={lively && !!charging} style={{ padding: "13px 12px 11px", boxShadow: i ? "inset 1px 0 0 rgb(255 255 255 / 0.18)" : undefined }} title={name}>
            <span aria-hidden className="lb-tank-fill absolute inset-x-0 bottom-0" style={{ height: `${Math.min(100, Math.max(3, percent ?? 0))}%`, color }}>
              <svg className="lb-tank-wave absolute left-0" width={328} height={9} viewBox="0 0 328 9" preserveAspectRatio="none">
                <path d="M0 9 V4.5 C20 0 21 0 41 4.5 S62 9 82 4.5 S103 0 123 4.5 S144 9 164 4.5 S185 0 205 4.5 S226 9 246 4.5 S267 0 287 4.5 S308 9 328 4.5 V9 Z" fill="currentColor" />
              </svg>
            </span>
            <span className="relative flex items-center justify-between">
              <Icon size={19} strokeWidth={2.2} />
              {charging && <Zap size={15} strokeWidth={2} fill="currentColor" />}
            </span>
            <span className="relative">
              <span className="block leading-none tabular-nums" style={{ fontSize: devices.length > 1 ? 25 : 42, fontWeight: 800, letterSpacing: "-0.04em" }}>{percent === null ? "–" : `${Math.round(percent)}%`}</span>
              <span className="mt-1 block truncate font-semibold" style={{ fontSize: 11 }}>{name}</span>
            </span>
          </span>
        );
      })}
    </div>
  );
}

// ---------------------------------------------------------------- Processor, memory, disk

/** How many readings the graph shows. */
const GRAPH = 48;

export function SystemTile() {
  const { t } = useI18n();
  const history = useTelemetry();
  const s = history[history.length - 1];
  const disk = s && s.diskTotalGb > 0 ? 100 - (s.diskFreeGb / s.diskTotalGb) * 100 : 0;
  const color = (p: number) => (p >= 90 ? "#ff5d55" : p >= 75 ? "#ffb340" : "var(--desk-accent)");
  const cpu = history.slice(-GRAPH).map((x) => Math.min(100, x.cpuPercent));
  // The newest at the right edge; a short history starts further in.
  const points = cpu.map((v, i) => [344 - ((cpu.length - 1 - i) * 344) / (GRAPH - 1), 158 - v * 0.98]);
  const line = points.map(([x, y], i) => {
    if (!i) return `M${x.toFixed(1)} ${y.toFixed(1)}`;
    const [px, py] = points[i - 1];
    const mid = ((px + x) / 2).toFixed(1);
    return `C${mid} ${py.toFixed(1)} ${mid} ${y.toFixed(1)} ${x.toFixed(1)} ${y.toFixed(1)}`;
  }).join(" ");
  const bar = (label: string, percent: number, note: string) => (
    <span className="block" style={{ width: 128 }}>
      <span className="flex justify-between font-semibold" style={{ fontSize: 11.5 }}><span className="truncate">{label}</span><span className="tabular-nums">{s ? `${Math.round(percent)}%` : "–"}</span></span>
      <span className="mt-[5px] block overflow-hidden rounded-full" style={{ height: 6, background: "var(--lb-track)" }}>
        <span className="block h-full rounded-full" style={{ width: `${percent}%`, background: color(percent) }} />
      </span>
      <span className="mt-[3px] block truncate lb-muted tabular-nums" style={{ fontSize: 10.5 }}>{note}</span>
    </span>
  );
  return (
    <div className="lb-tile overflow-hidden" style={boxStyle("system")}>
      {points.length > 1 && (
        <svg className="absolute inset-0" width={344} height={164} aria-hidden style={{ color: color(s.cpuPercent) }}>
          <linearGradient id="desk-cpu" x1="0" y1="0" x2="0" y2="1"><stop offset="0.2" stopColor="currentColor" stopOpacity={0.55} /><stop offset="1" stopColor="currentColor" stopOpacity={0.04} /></linearGradient>
          <path d={`${line} V164 H${points[0][0].toFixed(1)} Z`} fill="url(#desk-cpu)" />
          <path d={line} fill="none" stroke="currentColor" strokeWidth={2.4} strokeLinejoin="round" />
        </svg>
      )}
      <div className="relative flex justify-between" style={{ padding: "13px 16px" }}>
        <span>
          <span className="block font-semibold" style={{ fontSize: 13 }}>{t("desk.system.cpu")}</span>
          <span className="block leading-none tabular-nums" style={{ fontSize: 50, fontWeight: 800, letterSpacing: "-0.05em", marginTop: 5 }}>{s ? Math.round(s.cpuPercent) : "–"}<span style={{ fontSize: 24, letterSpacing: 0 }}>%</span></span>
        </span>
        <span className="flex flex-col gap-[7px]">
          {bar(t("desk.system.ram"), s?.ramPercent ?? 0, s ? `${formatGb(Number(s.ramUsedGb.toFixed(1)))} / ${formatGb(s.ramTotalGb)}` : "")}
          {bar(t("desk.system.disk"), disk, s ? `${formatGb(Math.round(s.diskTotalGb - s.diskFreeGb))} / ${formatGb(Math.round(s.diskTotalGb))}` : "")}
        </span>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- Music with words

/** The cover over the whole card, and the words being sung (when Settings › Lyrics is on). */
export function PlayerTile() {
  const { t } = useI18n();
  const media = useMedia();
  const settings = useSettings();
  const lyrics = useLyrics(media, settings?.showLyrics ?? false);
  const [tint] = useAmbientColors(true);
  const idle = !media.available || !media.title;
  if (idle) {
    return (
      <div className="lb-tile flex flex-col items-center justify-center gap-5" style={boxStyle("player")}>
        <RecordSleeve cover={null} playing={false} size={150} />
        <span className="font-semibold lb-muted" style={{ fontSize: 15 }}>{t("desk.player.none")}</span>
      </div>
    );
  }
  const deep = tint ? `color-mix(in oklch, ${tint} 34%, #0a0b10)` : "#12141c";
  return (
    <div className="lb-tile flex flex-col justify-end overflow-hidden" style={{ ...boxStyle("player"), padding: "0 20px 18px", background: deep }}>
      {media.thumbnail && <img src={media.thumbnail} alt="" draggable={false} className="absolute left-0 top-0 w-full object-cover" style={{ height: 250 }} />}
      <span aria-hidden className="absolute inset-0" style={{ background: `linear-gradient(180deg, transparent 22%, color-mix(in oklch, ${deep} 82%, transparent) 54%, ${deep} 73%)` }} />
      <span className="relative flex min-w-0 flex-col">
        {lyrics.line && (
          <>
            <span key={lyrics.index} className="lb-lyric-line line-clamp-2 leading-tight" style={{ fontSize: 25, fontWeight: 800, letterSpacing: "-0.02em" }}>{lyrics.line}</span>
            <span className="truncate font-semibold" style={{ fontSize: 15, opacity: 0.55, margin: "4px 0 12px" }}>{lyrics.next ?? "\u00a0"}</span>
          </>
        )}
        <span className="truncate font-bold" style={{ fontSize: lyrics.line ? 15 : 22 }}>{media.title}</span>
        <span className="truncate lb-muted" style={{ fontSize: 13 }}>{media.artist}</span>
        <span className="lb-tile-seek relative block" style={{ height: 14, margin: "8px 0 6px" }}>{media.canSeek && media.durationMs > 0 && <SeekBar media={media} onError={() => undefined} />}</span>
        <span className="self-center"><Transport media={media} large /></span>
      </span>
    </div>
  );
}
