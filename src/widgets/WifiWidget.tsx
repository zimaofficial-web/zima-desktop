// Wi-Fi status tile: an always-visible connection indicator on the dock (signal bars, Ethernet or
// offline), the Wi-Fi list on click, and a brief glow plus a toast when the connection changes.
import { EthernetPort, Wifi, WifiHigh, WifiLow, WifiOff, WifiZero, type LucideIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { WifiView } from "../components/SystemMenu";
import { Popover, WidgetCard } from "../components/ui";
import { useI18n } from "../i18n";
import { linkChange, wifiBars, type Link } from "../lib/wifiLink";
import { ipc, isExtraDock } from "../lib/ipc";
import { usePreview } from "../lib/hooks";
import type { TelemetrySample, WidgetProps } from "../types/zima";
import { useRadios } from "./SystemWidgets";

const BARS: LucideIcon[] = [WifiZero, WifiLow, WifiHigh, Wifi];

function useLink(last: TelemetrySample | undefined): Link | null {
  const [wifi, setWifi] = useState<{ ssid: string | null; signal: number | null }>({ ssid: null, signal: null });
  const type = last?.networkType;
  useEffect(() => {
    if (type !== "wifi") return;
    let alive = true;
    // Windows' cached list: no new scan, cheap enough every 20 s.
    const read = () =>
      void ipc
        .wifiNetworks(false)
        .then((nets) => {
          const c = nets.find((n) => n.connected);
          if (alive) setWifi({ ssid: c?.ssid ?? null, signal: c?.signal ?? null });
        })
        .catch(() => undefined);
    read();
    const timer = window.setInterval(read, 20_000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [type]);
  if (!last) return null;
  if (type === "ethernet") return { kind: "ethernet", name: last.networkAdapter };
  if (type === "disconnected") return { kind: "offline" };
  return { kind: "wifi", ...wifi };
}

export function WifiWidget({ span }: WidgetProps) {
  const { t } = useI18n();
  const preview = usePreview();
  const { state, toggle, busy, last } = useRadios();
  const link = useLink(last);
  const ref = useRef<HTMLDivElement | null>(null);
  const [open, setOpen] = useState(false);
  const [flash, setFlash] = useState(false);
  const prev = useRef<Link | null>(null);

  useEffect(() => {
    if (!link) return;
    const title = linkChange(prev.current, link, t);
    const settled = link.kind !== "wifi" || link.ssid !== null;
    if (settled) prev.current = link;
    if (!title || preview) return;
    setFlash(true);
    const timer = window.setTimeout(() => setFlash(false), 2400);
    // One toast per PC, not one per dock.
    if (!isExtraDock) void ipc.pushToast({ id: "wifi-change", kind: "system", title, durationMs: 3500 }).catch(() => undefined);
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- compare on the reading itself
  }, [JSON.stringify(link)]);

  const Icon = !link || link.kind === "offline" ? WifiOff : link.kind === "ethernet" ? EthernetPort : BARS[wifiBars(link.signal)];
  const title =
    !link || link.kind === "offline"
      ? t("network.offline")
      : link.kind === "ethernet"
        ? t("network.ethernet", { name: link.name ?? "Ethernet" })
        : link.ssid
          ? `${t("network.wifi", { name: link.ssid })}${link.signal !== null ? ` · ${link.signal}%` : ""}`
          : t("toggle.wifi");
  const dim = !link || link.kind === "offline";
  const wide = span !== "1x1";

  return (
    <>
      <WidgetCard span={span} cardRef={ref} title={title} onClick={() => !preview && setOpen((o) => !o)} className="cursor-pointer gap-2" fit={wide ? undefined : "icon"}>
        <div
          data-testid="wifi-widget"
          data-flash={flash || undefined}
          className={`flex min-w-0 items-center gap-2 transition-transform duration-300 ${wide ? "w-full" : "justify-center"}`}
          style={{ transform: flash ? "scale(1.18)" : undefined }}
        >
          <Icon size={17} strokeWidth={2.2} style={{ color: dim ? "var(--lb-muted)" : flash ? "var(--lb-accent)" : undefined, transition: "color .3s" }} />
          {wide && (
            <span className="min-w-0 truncate" style={{ fontSize: "var(--lb-small)" }}>
              {link?.kind === "wifi" ? (link.ssid ?? t("toggle.wifi")) : title}
            </span>
          )}
        </div>
      </WidgetCard>
      <Popover anchor={ref} open={open && !preview} onClose={() => setOpen(false)} width={320} testId="wifi-flyout">
        <WifiView
          radioOn={state("wifi")}
          openPage={(uri) => {
            setOpen(false);
            void ipc.openTarget(uri).catch(() => undefined);
          }}
          radio={{ on: state("wifi"), busy: busy === "wifi", onToggle: () => void toggle("wifi") }}
        />
      </Popover>
    </>
  );
}
