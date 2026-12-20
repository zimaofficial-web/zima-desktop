// Futuristic desktop widgets: circular system Gauges (CPU/RAM/Disk/Battery rings),
// a Month Calendar grid, and a standalone Analog Clock. All build-testable: Gauges reads
// useTelemetry(); Calendar and Clock are pure date logic (locale via Intl + i18n).

import { useState } from "react";
import { WidgetCard } from "../components/ui";
import { useI18n } from "../i18n";
import { formatGb, formatPercent } from "../lib/format";
import { useLocalState, useNow, useTelemetry } from "../lib/hooks";
import type { TelemetrySample, WidgetProps } from "../types/zima";

// ---------------------------------------------------------------- Gauges

type Ring = { key: string; label: string; pct: number; color: string; sub: string };

/** One SVG ring: a track circle + an arc stroked to `pct`, value centred. */
function GaugeRing({ ring, size }: { ring: Ring; size: number }) {
  const stroke = Math.max(4, Math.round(size * 0.1));
  const r = (size - stroke) / 2;
  const c = size / 2;
  const circ = 2 * Math.PI * r;
  const pct = Math.max(0, Math.min(100, ring.pct));
  const dash = (pct / 100) * circ;
  return (
    <div className="flex min-w-0 flex-col items-center gap-0.5" title={`${ring.label} · ${ring.sub}`}>
      <svg width={size} height={size} className="shrink-0 -rotate-90">
        <circle cx={c} cy={c} r={r} fill="none" stroke="var(--lb-track)" strokeWidth={stroke} />
        <circle
          cx={c}
          cy={c}
          r={r}
          fill="none"
          stroke={ring.color}
          strokeWidth={stroke}
          strokeLinecap="round"
          strokeDasharray={`${dash} ${circ - dash}`}
          style={{ transition: "stroke-dasharray 0.6s ease" }}
        />
        <text
          x={c}
          y={c}
          className="rotate-90 fill-current font-semibold tabular-nums"
          style={{ fontSize: size * 0.26, transformOrigin: "center" }}
          textAnchor="middle"
          dominantBaseline="central"
        >
          {Math.round(pct)}
        </text>
      </svg>
      <div className="max-w-full truncate text-center font-semibold tracking-wide lb-muted" style={{ fontSize: "var(--lb-small)" }}>
        {ring.label}
      </div>
    </div>
  );
}

function usageRingColor(pct: number, base: string): string {
  if (pct >= 90) return "var(--lb-red)";
  if (pct >= 75) return "var(--lb-amber)";
  return base;
}

const PREVIEW_SAMPLE = { cpuPercent: 34, ramUsedGb: 9.2, ramTotalGb: 16, ramPercent: 58, diskFreeGb: 210, diskTotalGb: 512, hasBattery: true, batteryPercent: 72, charging: false } as unknown as TelemetrySample;

export function GaugesWidget({ span }: WidgetProps) {
  const { t, td } = useI18n();
  const history = useTelemetry();
  const last = history[history.length - 1] ?? PREVIEW_SAMPLE;

  const rings: Ring[] = [
    { key: "cpu", label: "CPU", pct: last.cpuPercent, color: usageRingColor(last.cpuPercent, "var(--lb-accent)"), sub: formatPercent(last.cpuPercent) },
    { key: "ram", label: "RAM", pct: last.ramPercent, color: usageRingColor(last.ramPercent, "var(--lb-purple)"), sub: `${formatGb(Number(last.ramUsedGb.toFixed(1)))} / ${formatGb(last.ramTotalGb)}` },
  ];
  const diskPct = last.diskTotalGb > 0 ? 100 - (last.diskFreeGb / last.diskTotalGb) * 100 : 0;
  rings.push({ key: "disk", label: "DISK", pct: diskPct, color: usageRingColor(diskPct, "var(--lb-green)"), sub: t("storage.freeOf", { free: formatGb(last.diskFreeGb), total: formatGb(last.diskTotalGb) }) });
  if (last.hasBattery && last.batteryPercent !== null) {
    const bp = last.batteryPercent;
    rings.push({ key: "bat", label: "BAT", pct: bp, color: last.charging ? "var(--lb-green)" : usageRingColor(100 - bp, "var(--lb-accent)"), sub: formatPercent(bp) });
  }

  // 1x1 shows the single most important ring (CPU); wider spans show a row.
  const shown = span === "1x1" ? rings.slice(0, 1) : span === "2x1" ? rings.slice(0, 2) : rings.slice(0, 4);
  const size = span === "1x1" ? 48 : 46;

  return (
    <WidgetCard span={span} title={td("widget.gauges", "Gauges")}>
      <div className="flex w-full min-w-0 items-center justify-around gap-2">
        {shown.map((ring) => (
          <GaugeRing key={ring.key} ring={ring} size={size} />
        ))}
      </div>
    </WidgetCard>
  );
}

// ---------------------------------------------------------------- Month calendar

function startOfMonth(y: number, m: number): Date {
  return new Date(y, m, 1);
}

export function MonthCalendarWidget({ span }: WidgetProps) {
  const { locale } = useI18n();
  const today = new Date(useNow(60_000));
  const [offset, setOffset] = useState(0); // months from current
  const view = startOfMonth(today.getFullYear(), today.getMonth() + offset);
  const year = view.getFullYear();
  const month = view.getMonth();

  const monthName = new Intl.DateTimeFormat(locale, { month: "long", year: "numeric" }).format(view);
  // Weekday headers, Monday-first, localized and short.
  const weekdayFmt = new Intl.DateTimeFormat(locale, { weekday: "narrow" });
  const weekdays = Array.from({ length: 7 }, (_, i) => {
    const d = new Date(2024, 0, 1 + i); // 2024-01-01 is a Monday
    return weekdayFmt.format(d);
  });

  const firstDow = (startOfMonth(year, month).getDay() + 6) % 7; // 0 = Monday
  const daysInMonth = new Date(year, month + 1, 0).getDate();
  const cells: (number | null)[] = [];
  for (let i = 0; i < firstDow; i++) cells.push(null);
  for (let d = 1; d <= daysInMonth; d++) cells.push(d);
  while (cells.length % 7 !== 0) cells.push(null);

  const isToday = (d: number) => offset === 0 && d === today.getDate();
  const compact = span === "1x1";

  return (
    <WidgetCard span={span} title={monthName}>
      <div className="flex w-full min-w-0 flex-col gap-1 leading-none">
        <div className="flex items-center justify-between">
          <button
            type="button"
            className="rounded px-1 text-[13px] lb-muted hover:opacity-70"
            onClick={(e) => { e.stopPropagation(); setOffset((o) => o - 1); }}
            aria-label="Previous month"
          >
            ‹
          </button>
          <span className="truncate text-center font-semibold" style={{ fontSize: compact ? "10px" : "12px" }}>{monthName}</span>
          <button
            type="button"
            className="rounded px-1 text-[13px] lb-muted hover:opacity-70"
            onClick={(e) => { e.stopPropagation(); setOffset((o) => o + 1); }}
            aria-label="Next month"
          >
            ›
          </button>
        </div>
        <div className="grid grid-cols-7 gap-px text-center tabular-nums" style={{ fontSize: compact ? "8px" : "10px" }}>
          {weekdays.map((w, i) => (
            <div key={`h${i}`} className="font-semibold lb-faint">{w}</div>
          ))}
          {cells.map((d, i) => (
            <div
              key={`d${i}`}
              className={`flex aspect-square items-center justify-center rounded-full ${d && isToday(d) ? "font-bold" : ""}`}
              style={d && isToday(d) ? { background: "var(--lb-accent)", color: "#fff" } : undefined}
            >
              {d ?? ""}
            </div>
          ))}
        </div>
      </div>
    </WidgetCard>
  );
}

// ---------------------------------------------------------------- Analog clock

function hand(c: number, angle: number, len: number, w: number, color: string) {
  const rad = ((angle - 90) * Math.PI) / 180;
  return <line x1={c} y1={c} x2={c + Math.cos(rad) * len} y2={c + Math.sin(rad) * len} stroke={color} strokeWidth={w} strokeLinecap="round" />;
}

export function AnalogClockWidget({ span }: WidgetProps) {
  const { td } = useI18n();
  const now = new Date(useNow(1000));
  const [showSeconds, setShowSeconds] = useLocalState("analog-clock-seconds", true);

  const h = now.getHours() % 12;
  const m = now.getMinutes();
  const s = now.getSeconds();
  const hourAngle = (h + m / 60) * 30;
  const minuteAngle = (m + s / 60) * 6;
  const secondAngle = s * 6;

  const size = span === "3x1" ? 120 : span === "2x1" ? 92 : 68;
  const c = size / 2;
  const ticks = Array.from({ length: 12 }, (_, i) => i * 30);

  return (
    <WidgetCard span={span} title={td("widget.analogClock", "Analog Clock")} onClick={() => setShowSeconds((v) => !v)} className="cursor-pointer">
      <div className="flex w-full min-w-0 items-center justify-center gap-3">
        <svg width={size} height={size} className="shrink-0">
          <circle cx={c} cy={c} r={c - 1} fill="var(--lb-track)" opacity={0.35} />
          {ticks.map((a) => {
            const rad = ((a - 90) * Math.PI) / 180;
            const r1 = c - 3;
            const r2 = c - (a % 90 === 0 ? 9 : 6);
            return (
              <line
                key={a}
                x1={c + Math.cos(rad) * r1}
                y1={c + Math.sin(rad) * r1}
                x2={c + Math.cos(rad) * r2}
                y2={c + Math.sin(rad) * r2}
                stroke="var(--lb-muted)"
                strokeWidth={a % 90 === 0 ? 1.6 : 1}
                opacity={0.7}
              />
            );
          })}
          {hand(c, hourAngle, c * 0.5, 2.4, "var(--lb-text)")}
          {hand(c, minuteAngle, c * 0.72, 1.8, "var(--lb-text)")}
          {showSeconds && hand(c, secondAngle, c * 0.8, 1, "var(--lb-accent)")}
          <circle cx={c} cy={c} r={2} fill="var(--lb-accent)" />
        </svg>
        {span !== "1x1" && (
          <div className="min-w-0 leading-tight">
            <div className="truncate font-semibold tabular-nums" style={{ fontSize: span === "3x1" ? "22px" : "16px" }}>
              {new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" }).format(now)}
            </div>
            <div className="truncate lb-muted" style={{ fontSize: "var(--lb-small)" }}>
              {new Intl.DateTimeFormat(undefined, { weekday: "short", day: "numeric", month: "short" }).format(now)}
            </div>
          </div>
        )}
      </div>
    </WidgetCard>
  );
}
