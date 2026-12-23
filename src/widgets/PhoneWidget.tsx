// Phone tile (Zima Link): the paired phone's battery next to the PC's, and one click to find the phone,
// send it a screenshot, files or the clipboard. Files dropped on the tile go to the phone.
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { BatteryCharging, BellRing, ClipboardCopy, FileUp, Laptop, MonitorSmartphone, MonitorUp, Smartphone } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Popover, WidgetCard } from "../components/ui";
import { useI18n } from "../i18n";
import { errorMessage, ipc, isExtraDock } from "../lib/ipc";
import { usePreview, useTelemetry } from "../lib/hooks";
import { pickAndSend, usePhone } from "../lib/phone";
import type { WidgetProps } from "../types/zima";

export function PhoneWidget({ span }: WidgetProps) {
  const { t, td } = useI18n();
  const preview = usePreview();
  const { phone, battery, charging, reachable, refresh } = usePhone(!preview);
  const telemetry = useTelemetry();
  const pc = telemetry[telemetry.length - 1];
  const ref = useRef<HTMLDivElement | null>(null);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [ringing, setRinging] = useState(false);
  const [dropOver, setDropOver] = useState(false);
  const name = phone?.name ?? t("widget.phone.name");

  const run = async (key: string, task: () => Promise<unknown>, done?: string) => {
    if (!phone) return;
    setBusy(key);
    try {
      await task();
      if (done) void ipc.pushToast({ id: `phone-${key}`, kind: "system", title: done, durationMs: 3000 });
    } catch (e) {
      void ipc.pushToast({ id: `phone-${key}`, kind: "system", title: t("phone.failed", { name }), subtitle: errorMessage(e) });
    } finally {
      setBusy(null);
      refresh();
    }
  };

  // Files dropped on the tile go to the phone (Tauri's native drop gives real paths, any size).
  const phoneRef = useRef(phone);
  phoneRef.current = phone;
  useEffect(() => {
    if (preview) return;
    const over = (p: { x: number; y: number }) => !!document.elementFromPoint(p.x / devicePixelRatio, p.y / devicePixelRatio)?.closest("[data-phone-drop]");
    const off = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "leave") return setDropOver(false);
      const hit = over(payload.position);
      if (payload.type !== "drop") return setDropOver(hit);
      setDropOver(false);
      const p = phoneRef.current;
      if (!hit || !p || payload.paths.length === 0) return;
      void run("drop", () => ipc.linkSendFiles(p.id, payload.paths), t("phone.sent", { name: p.name }));
    });
    return () => void off.then((f) => f());
    // eslint-disable-next-line react-hooks/exhaustive-deps -- one listener; `run` reads the current phone
  }, [preview]);

  const ring = () =>
    phone &&
    void run(
      "ring",
      async () => {
        await ipc.linkRing(phone.id, ringing);
        setRinging(!ringing);
      },
      ringing ? undefined : t("phone.ringing", { name: phone.name }),
    );
  const screenshot = () => {
    if (!phone) return;
    setOpen(false);
    // Let the menu fade out first, so it is not in the picture.
    window.setTimeout(() => void run("shot", () => ipc.linkSendScreenshot(phone.id), t("phone.sent", { name: phone.name })), 450);
  };
  const seeScreen = () => phone && void run("screen", () => ipc.linkAskScreen(phone.id), td("link.screenAsked", "Asked {name}. Allow it on the phone.", { name: phone.name }));
  const files = () => phone && void run("files", () => pickAndSend(phone.id).then((n) => (n ? n : Promise.reject(new Error("cancelled")))), t("phone.sent", { name: phone.name }));
  const clipboard = () => phone && void run("clip", () => ipc.linkSendClipboard(phone.id), t("phone.sent", { name: phone.name }));

  const level = battery === null ? null : `${battery}%`;
  const away = phone && reachable === false;
  const title = !phone
    ? t("phone.none")
    : `${phone.name}${level ? ` · ${level}` : ""}${charging ? ` · ${t("phone.charging")}` : ""}${away ? ` · ${t("phone.away")}` : ""}`;
  const wide = span !== "1x1";
  const pcLevel = pc?.hasBattery && pc.batteryPercent !== null ? `${Math.round(pc.batteryPercent)}%` : null;
  const PhoneIcon = charging ? BatteryCharging : Smartphone;

  return (
    <>
      <WidgetCard span={span} cardRef={ref} title={title} onClick={() => !preview && setOpen((o) => !o)} className="cursor-pointer gap-2" fit={wide ? undefined : "value"}>
        <div
          data-testid="phone-widget"
          data-phone-drop=""
          className={`flex min-w-0 items-center gap-1.5 rounded-[10px] ${wide ? "w-full" : "justify-center"}`}
          style={{ outline: dropOver ? "2px solid var(--lb-accent)" : undefined, outlineOffset: 2 }}
        >
          <PhoneIcon size={16} strokeWidth={2.2} style={{ color: !phone || away ? "var(--lb-muted)" : charging ? "var(--lb-green)" : undefined }} />
          <span className="tabular-nums" style={{ fontSize: "var(--lb-small)", opacity: !phone || away ? 0.55 : 1 }}>
            {level ?? "–"}
          </span>
          {wide && pcLevel && (
            <>
              <Laptop size={14} strokeWidth={2.2} className="ms-1.5 lb-muted" />
              <span className="tabular-nums lb-muted" style={{ fontSize: "var(--lb-small)" }}>
                {pcLevel}
              </span>
            </>
          )}
        </div>
      </WidgetCard>
      <Popover anchor={ref} open={open && !preview} onClose={() => setOpen(false)} width={300} testId="phone-flyout">
        <div className="flex flex-col gap-1" data-phone-drop="">
          <div className="flex items-center gap-2 px-1 pb-1">
            <Smartphone size={18} className="shrink-0" style={{ color: "var(--lb-accent)" }} />
            <div className="min-w-0 flex-1 leading-tight">
              <div className="truncate font-semibold">{phone?.name ?? t("widget.phone.name")}</div>
              <div className="truncate lb-muted" style={{ fontSize: "var(--lb-small)" }}>
                {!phone
                  ? t("phone.none")
                  : [level, charging ? t("phone.charging") : null, away ? t("phone.away") : null, pcLevel ? `${t("phone.pc")} ${pcLevel}` : null].filter(Boolean).join(" · ") || "–"}
              </div>
            </div>
          </div>
          {phone ? (
            <>
              <Row icon={BellRing} label={ringing ? t("phone.stopRing") : t("phone.ring")} busy={busy === "ring"} onClick={ring} testId="phone-ring" />
              {phone.features.includes("screen-share") && (
                <Row icon={MonitorSmartphone} label={td("link.seeScreen", "See screen")} busy={busy === "screen"} onClick={seeScreen} testId="phone-screen" />
              )}
              <Row icon={MonitorUp} label={t("phone.screenshot")} busy={busy === "shot"} onClick={screenshot} testId="phone-shot" />
              <Row icon={FileUp} label={t("phone.files")} busy={busy === "files"} onClick={files} testId="phone-files" />
              <Row icon={ClipboardCopy} label={t("phone.clipboard")} busy={busy === "clip"} onClick={clipboard} testId="phone-clip" />
              <div className="px-1 pt-1 lb-faint" style={{ fontSize: "calc(var(--lb-small) - 1px)" }}>
                {t("phone.dropHint")}
              </div>
            </>
          ) : (
            <Row
              icon={Smartphone}
              label={t("phone.pair")}
              busy={false}
              testId="phone-pair"
              onClick={() => {
                setOpen(false);
                if (!isExtraDock) void ipc.openWindow("settings", "devices").catch(() => undefined);
              }}
            />
          )}
        </div>
      </Popover>
    </>
  );
}

function Row({ icon: Icon, label, busy, onClick, testId }: { icon: typeof Smartphone; label: string; busy: boolean; onClick: () => void; testId: string }) {
  return (
    <button data-testid={testId} className="lb-row lb-focus flex w-full items-center gap-2 rounded-[10px] border-none bg-transparent px-2 py-1.5 text-start" disabled={busy} onClick={onClick} style={{ opacity: busy ? 0.6 : 1 }}>
      <Icon size={16} className="shrink-0" style={{ color: "var(--lb-accent)" }} />
      <span className="min-w-0 flex-1 truncate">{label}</span>
    </button>
  );
}
