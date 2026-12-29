// Cards made for the desktop board: bigger than a dock widget, and only drawn there. They share one glass tile
// (`.lb-tile`, index.css) and take their colours from the theme, or from the picture they show.

import { convertFileSrc } from "@tauri-apps/api/core";
import { BatteryCharging, ChevronLeft, ChevronRight, ImagePlus, Laptop, Music, Pause, Play, SkipBack, SkipForward, Smartphone } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useHub } from "../engine/DataHub";
import { useI18n } from "../i18n";
import { formatGb, formatTime } from "../lib/format";
import { useMedia, useNow, useSettings, useTelemetry } from "../lib/hooks";
import { errorMessage, ipc } from "../lib/ipc";
import { usePhone } from "../lib/phone";
import { useAmbientColors } from "../lib/useAmbient";
import { useLyrics } from "../lib/useLyrics";
import type { WidgetProps } from "../types/zima";
import { EXTENSIONS } from "./MediaFrameWidget";

// ---------------------------------------------------------------- Large clock

export function BigClockTile() {
  const { locale } = useI18n();
  const now = new Date(useNow(60_000));
  return (
    <div className="lb-tile flex flex-col items-center justify-center" style={{ minWidth: 320, padding: "18px 30px 20px" }}>
      <span className="font-bold leading-none tabular-nums" style={{ fontSize: 92, letterSpacing: "-0.04em" }}>{formatTime(now)}</span>
      <span className="mt-2 lb-muted" style={{ fontSize: 15 }}>
        {new Intl.DateTimeFormat(locale, { weekday: "long", day: "numeric", month: "long" }).format(now)}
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
  return (
    <div className="lb-tile" style={{ width: 252, padding: 16 }}>
      <div className="mb-2 flex items-center">
        <button type="button" className="lb-focus flex-1 truncate border-none bg-transparent p-0 text-start font-semibold" style={{ fontSize: 15, color: "inherit" }} onClick={() => setOffset(0)}>
          {new Intl.DateTimeFormat(locale, { month: "long", year: "numeric" }).format(first)}
        </button>
        {step(-1, ChevronLeft, t("common.previous"))}
        {step(1, ChevronRight, t("common.next"))}
      </div>
      <div className="grid grid-cols-7 text-center tabular-nums" style={{ fontSize: 13 }}>
        {Array.from({ length: 7 }, (_, i) => (
          <span key={`w${i}`} className="pb-1 font-semibold lb-faint" style={{ fontSize: 11 }}>{letter.format(new Date(2024, 0, 1 + i))}</span>
        ))}
        {cells.map((d, i) => {
          const now = offset === 0 && d === today.getDate();
          return (
            <span key={i} className={`flex items-center justify-center rounded-full ${now ? "font-bold" : ""}`} style={{ height: 30, ...(now ? { background: "var(--lb-accent)", color: "#fff" } : null) }}>
              {d}
            </span>
          );
        })}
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
    <div className="lb-tile overflow-hidden" style={{ width: instance.widgetId === "photo" ? 250 : 180, height: instance.widgetId === "photo" ? 250 : 180 }}>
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

// ---------------------------------------------------------------- Rings

function Ring({ percent, color, size, children }: { percent: number; color: string; size: number; children: React.ReactNode }) {
  const width = size * 0.11;
  const r = (size - width) / 2;
  const round = 2 * Math.PI * r;
  return (
    <span className="relative inline-flex items-center justify-center" style={{ width: size, height: size }}>
      <svg width={size} height={size} className="absolute inset-0 -rotate-90" aria-hidden>
        <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="var(--lb-track)" strokeWidth={width} />
        <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke={color} strokeWidth={percent > 0 ? width : 0} strokeLinecap="round" strokeDasharray={`${(Math.min(100, Math.max(0, percent)) / 100) * round} ${round}`} style={{ transition: "stroke-dasharray 600ms ease" }} />
      </svg>
      {children}
    </span>
  );
}

/** This computer's battery and the linked phone's. */
export function BatteryTile() {
  const { t } = useI18n();
  const history = useTelemetry();
  const pc = history[history.length - 1];
  const { phone, battery, charging } = usePhone(true);
  const devices = [
    ...(pc?.hasBattery && pc.batteryPercent !== null ? [{ key: "pc", Icon: Laptop, name: t("desk.battery.pc"), percent: pc.batteryPercent, charging: pc.charging }] : []),
    ...(phone ? [{ key: "phone", Icon: Smartphone, name: phone.name, percent: battery, charging }] : []),
  ];
  return (
    <div className="lb-tile flex items-center justify-center gap-6" style={{ minWidth: 190, minHeight: 132, padding: "16px 22px" }}>
      {devices.length === 0 && <span className="text-center lb-muted" style={{ fontSize: 13, maxWidth: 150 }}>{t("desk.battery.none")}</span>}
      {devices.map(({ key, Icon, name, percent, charging }) => (
        <span key={key} className="flex flex-col items-center gap-1.5" title={name}>
          <Ring size={66} percent={percent ?? 0} color={percent !== null && percent <= 20 && !charging ? "var(--lb-red)" : "var(--lb-green)"}>
            {charging ? <BatteryCharging size={22} strokeWidth={2} /> : <Icon size={22} strokeWidth={2} />}
          </Ring>
          <span className="font-semibold tabular-nums" style={{ fontSize: 14 }}>{percent === null ? "–" : `${Math.round(percent)}%`}</span>
          <span className="max-w-[90px] truncate lb-muted" style={{ fontSize: 11 }}>{name}</span>
        </span>
      ))}
    </div>
  );
}

/** Processor, memory and disk. */
export function SystemTile() {
  const { t } = useI18n();
  const history = useTelemetry();
  const s = history[history.length - 1];
  const disk = s && s.diskTotalGb > 0 ? 100 - (s.diskFreeGb / s.diskTotalGb) * 100 : 0;
  const color = (p: number) => (p >= 90 ? "var(--lb-red)" : p >= 75 ? "var(--lb-amber)" : "var(--lb-accent)");
  const rows = [
    { key: "cpu", label: t("desk.system.cpu"), percent: s?.cpuPercent ?? 0, note: "" },
    { key: "ram", label: t("desk.system.ram"), percent: s?.ramPercent ?? 0, note: s ? `${formatGb(Number(s.ramUsedGb.toFixed(1)))} / ${formatGb(s.ramTotalGb)}` : "" },
    { key: "disk", label: t("desk.system.disk"), percent: disk, note: s ? formatGb(s.diskFreeGb) : "" },
  ];
  return (
    <div className="lb-tile flex items-start gap-5" style={{ padding: "16px 22px" }}>
      {rows.map((r) => (
        <span key={r.key} className="flex flex-col items-center gap-1.5" title={r.note || undefined}>
          <Ring size={66} percent={r.percent} color={color(r.percent)}>
            <span className="font-semibold tabular-nums" style={{ fontSize: 17 }}>{s ? Math.round(r.percent) : "–"}</span>
          </Ring>
          <span className="lb-muted" style={{ fontSize: 12 }}>{r.label}</span>
        </span>
      ))}
    </div>
  );
}

// ---------------------------------------------------------------- Music with words

/** The cover, what is playing, and the words being sung (when Settings › Lyrics is on), in the cover's colours. */
export function PlayerTile() {
  const { t } = useI18n();
  const media = useMedia();
  const settings = useSettings();
  const lyrics = useLyrics(media, settings?.showLyrics ?? false);
  const [a, b] = useAmbientColors(true);
  const playing = media.status === "Playing";
  const press = (action: "previous" | "toggle" | "next") => void ipc.mediaCommand(action).catch(() => undefined);
  const button = (action: "previous" | "toggle" | "next", Icon: typeof Play, label: string, on = true) => (
    <button type="button" className="lb-tile-btn lb-focus" disabled={!on} aria-label={label} title={label} onClick={() => press(action)}>
      <Icon size={action === "toggle" ? 20 : 16} strokeWidth={2.2} fill="currentColor" />
    </button>
  );
  return (
    <div className="lb-tile flex items-center gap-4 overflow-hidden" style={{ width: 430, padding: 16, ...(media.available && a ? { background: `linear-gradient(115deg, color-mix(in oklch, ${a} 62%, black), color-mix(in oklch, ${b ?? a} 40%, black))`, color: "#fff" } : null) }}>
      <span className="flex shrink-0 items-center justify-center overflow-hidden rounded-[14px]" style={{ width: 116, height: 116, background: "var(--lb-track)" }}>
        {media.thumbnail ? <img src={media.thumbnail} alt="" draggable={false} className="h-full w-full object-cover" /> : <Music size={34} strokeWidth={1.8} className="lb-muted" />}
      </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate font-semibold" style={{ fontSize: 16 }}>{media.available && media.title ? media.title : t("desk.player.none")}</span>
        <span className="truncate lb-muted" style={{ fontSize: 13 }}>{media.available ? media.artist : ""}</span>
        {lyrics.line && (
          <span key={lyrics.index} className="lb-lyric-line mt-2 line-clamp-2 font-bold leading-tight" style={{ fontSize: 17 }}>{lyrics.line}</span>
        )}
        {media.available && (
          <span className="mt-2 flex items-center gap-1" style={{ marginInlineStart: -6 }}>
            {button("previous", SkipBack, t("common.previous"), media.canPrevious)}
            {button("toggle", playing ? Pause : Play, t(playing ? "common.pause" : "common.play"))}
            {button("next", SkipForward, t("common.next"), media.canNext)}
          </span>
        )}
      </span>
    </div>
  );
}
