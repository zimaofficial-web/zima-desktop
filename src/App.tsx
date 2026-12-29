// Window router: ?window=dock | toast | picker | settings | setup
// `dock` lives for the whole session; `toast` (first toast .. last fade), `picker`, `settings` and `setup` are created on demand
// by the backend and destroyed when closed (see window_manager::open_modal).

import { lazy, Suspense, useEffect, useRef } from "react";
import { AutomationEngine } from "./engine/AutomationEngine";
import { startHub } from "./engine/DataHub";
import { applyTheme, setUiFont } from "./engine/ThemeEngine";
import { I18nProvider, normalizeLang, useI18n } from "./i18n";
import { isMiniPlayerDetached, MiniPlayer } from "./widgets/MediaController";
import { patchSettings, useSettings } from "./lib/hooks";
import { listen } from "@tauri-apps/api/event";
import { usesWallpaper, useWallpaperPalette, useWallpaperSync } from "./lib/wallpaper";
import { broadcast, ipc, isExtraDock, subscribe } from "./lib/ipc";
import { settingsWallColors, useLockScreenSync, useMovingWallpaper, useZimaWallpaperSync, ZIMA_DESIGNS } from "./lib/zimaWallpapers";
import { installTooltips } from "./lib/tooltips";
import { useFocusWatcher } from "./lib/focus";
import { useAlarmWatcher } from "./lib/alarms";
import { useChargingWatcher } from "./lib/charging";
import { installActivityTrail, installErrorReporter } from "./lib/reportErrors";
import { clearBootCounter, safeModeEngaged, SAFE_APPEARANCE, STABLE_AFTER_MS } from "./lib/safeMode";

// One chunk per window: each WebView2 renderer parses and keeps only the code it shows (the toast
// window no longer carries Settings, the widget registry or the motion studio).
const DockContainer = lazy(() => import("./components/DockContainer").then((m) => ({ default: m.DockContainer })));
const MotionVideoStudio = lazy(() => import("./components/MotionVideoStudio").then((m) => ({ default: m.MotionVideoStudio })));
const SettingsModal = lazy(() => import("./components/SettingsModal").then((m) => ({ default: m.SettingsModal })));
const SetupWizard = lazy(() => import("./components/SetupWizard").then((m) => ({ default: m.SetupWizard })));
const ToastOverlay = lazy(() => import("./components/ToastOverlay").then((m) => ({ default: m.ToastOverlay })));
const WidgetPickerModal = lazy(() => import("./components/WidgetPickerModal").then((m) => ({ default: m.WidgetPickerModal })));
const DesktopWidgets = lazy(() => import("./components/DesktopWidgets").then((m) => ({ default: m.DesktopWidgets })));
const Visualizer = lazy(() => import("./components/Visualizer").then((m) => ({ default: m.Visualizer })));
const PhoneScreen = lazy(() => import("./components/PhoneScreen").then((m) => ({ default: m.PhoneScreen })));
const VolumePopup = lazy(() => import("./components/VolumePopup").then((m) => ({ default: m.VolumePopup })));
const CoverScreen = lazy(() => import("./components/CoverScreen").then((m) => ({ default: m.CoverScreen })));

export type WindowKind = "dock" | "toast" | "picker" | "settings" | "setup" | "mini-player" | "motion" | "wallpaper" | "desk" | "visualizer" | "cover" | "volume" | "screen";

export function currentWindow(): WindowKind {
  const w = new URLSearchParams(window.location.search).get("window");
  if (w?.startsWith("motio")) return "motion";
  if (w === "toast" || w === "picker" || w === "settings" || w === "setup" || w === "mini-player" || w === "motion" || w === "wallpaper" || w === "desk" || w === "visualizer" || w === "cover" || w === "volume" || w === "screen") return w;
  const isTauri = typeof window !== "undefined" && ("__TAURI_INTERNALS__" in window || "__TAURI__" in window);
  if (!isTauri && w !== "dock") return "motion";
  return "dock";
}

function useThemeSync(): void {
  const settings = useSettings();
  // « Your wallpaper » theme or tint: its colours, and the accent from the picture.
  const wallpaper = usesWallpaper(settings);
  useWallpaperSync(wallpaper);
  const palette = useWallpaperPalette();
  const accent = (wallpaper && palette?.accent) || settings?.accent;
  useEffect(() => {
    if (settings && accent) applyTheme(settings.theme, settings.size, accent, settings.iconStyle ?? "original");
    // « Mode économie »: CSS holds looping decorations still (index.css `html[data-eco]`).
    if (settings) document.documentElement.dataset.eco = String(settings.ecoMode);
    if (settings) setUiFont(settings.uiFont);
  }, [settings, accent, palette]);
}

function DockWindow() {
  const settings = useSettings();
  const { t, td } = useI18n();
  // Safe mode: if the dock page keeps reloading (a wedge loop — e.g. the watchdog reloading into a bad
  // appearance setting), reset the look to known-safe values so the next load can't block the desktop.
  // Runs once, on the main dock only, as soon as settings are in hand.
  const safeGuardDone = useRef(false);
  useEffect(() => {
    if (isExtraDock || !settings || safeGuardDone.current) return;
    safeGuardDone.current = true;
    if (!safeModeEngaged()) {
      // Boot looks fine; once it has stayed up a while, forget the earlier loads.
      const timer = window.setTimeout(clearBootCounter, STABLE_AFTER_MS);
      return () => window.clearTimeout(timer);
    }
    // Reload loop: force the safe appearance, move the dock home, and break the loop.
    void patchSettings((x) => ({ ...x, ...SAFE_APPEARANCE })).catch(() => undefined);
    if (settings.position !== "bottom") void ipc.setDockPosition("bottom").catch(() => undefined);
    clearBootCounter();
    void ipc
      .pushToast({
        id: "safe-mode",
        kind: "system",
        title: td("safe.title", "Zima recovered"),
        subtitle: td("safe.sub", "The dock kept restarting, so your look was reset to a safe default. You can pick a Look again in Settings."),
        durationMs: 9000,
      })
      .catch(() => undefined);
  }, [settings, td]);
  // Zima wallpaper in the theme's colours (main dock only: one painter for the desktop).
  useZimaWallpaperSync(settings, !isExtraDock, (msg) => void ipc.pushToast({ id: "zima-wallpaper", kind: "system", title: t("wall.failed"), subtitle: msg }).catch(() => undefined));
  // The Windows lock screen picture in the same design (Windows keeps the lock screen and the sign-in).
  useLockScreenSync(settings, !isExtraDock && /windows/i.test(navigator.userAgent), (msg) => void ipc.pushToast({ id: "zima-lockscreen", kind: "system", title: t("lock.failed"), subtitle: msg }).catch(() => undefined));
  // « focus 25 » from the search bar: one place ends it on time, for every window.
  useFocusWatcher(!isExtraDock, (minutes) => void ipc.pushToast({ id: "focus-done", kind: "system", title: t("focus.done"), subtitle: t("focus.doneSub", { minutes }) }).catch(() => undefined));
  // Alarms & timers set from the search bar: one place fires each on time, for every window. A toast, a
  // native notification (so it reaches the user even behind a full-screen app), and a short beep.
  useAlarmWatcher(!isExtraDock, (alarm) => {
    const title = alarm.kind === "timer" ? td("alarm.timerDone", "Timer done") : td("alarm.ringing", "Alarm");
    void ipc.pushToast({ id: `alarm-${alarm.id}`, kind: "system", title, subtitle: alarm.label }).catch(() => undefined);
    void ipc.notifyNative(title, alarm.label).catch(() => undefined);
    try {
      const AC = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
      if (AC) {
        const ctx = new AC();
        const beep = (at: number) => {
          const osc = ctx.createOscillator();
          const gain = ctx.createGain();
          osc.frequency.value = 880;
          gain.gain.setValueAtTime(0.0001, ctx.currentTime + at);
          gain.gain.exponentialRampToValueAtTime(0.25, ctx.currentTime + at + 0.02);
          gain.gain.exponentialRampToValueAtTime(0.0001, ctx.currentTime + at + 0.33);
          osc.connect(gain).connect(ctx.destination);
          osc.start(ctx.currentTime + at);
          osc.stop(ctx.currentTime + at + 0.35);
        };
        [0, 0.45, 0.9].forEach(beep);
        window.setTimeout(() => void ctx.close().catch(() => undefined), 1600);
      }
    } catch {
      /* audio not available — the toast and notification still fire */
    }
  });
  // Charger in / out: a popup that comes up whether or not the dock is in view (even behind a game).
  useChargingWatcher(!isExtraDock, (state, percent) =>
    void ipc
      .pushToast({
        id: "charging",
        kind: "system",
        title: state === "plugged" ? t("power.charging") : t("power.onBattery"),
        subtitle: percent !== null ? t("power.atPercent", { percent }) : undefined,
        durationMs: 3500,
      })
      .catch(() => undefined),
  );
  // Explorer's desktop layer wasn't found: say so and leave the still picture.
  useEffect(() => {
    if (isExtraDock) return;
    const off = listen("wallpaper:live-failed", () => {
      void ipc.pushToast({ id: "zima-wallpaper-live", kind: "system", title: t("wall.liveFailed") }).catch(() => undefined);
      void patchSettings((x) => ({ ...x, liveWallpaper: false }));
    });
    return () => void off.then((f) => f());
  }, [t]);
  // First launch: the Setup Wizard opens once settings say it was never finished.
  const needsSetup = settings?.hasCompletedSetup === false;
  // « CSS personnalisé » (#15): the user's own rules, after every built-in style so they win at equal specificity.
  const customCss = settings?.customCss ?? "";
  useEffect(() => {
    let style = document.getElementById("zima-custom-css");
    if (!customCss) return void style?.remove();
    if (!style) {
      style = document.createElement("style");
      style.id = "zima-custom-css";
      document.head.appendChild(style);
    }
    style.textContent = customCss;
  }, [customCss]);
  useEffect(() => {
    if (needsSetup) void ipc.openWindow("setup").catch(() => undefined);
  }, [needsSetup]);
  // The music player was left detached last session: bring its floating window back.
  useEffect(() => {
    if (isMiniPlayerDetached()) void ipc.openWindow("mini-player").catch(() => undefined);
  }, []);
  // Desktop widgets board: one owner (the main dock) shows / hides it as the setting changes.
  const deskOn = settings?.desktopWidgets ?? false;
  const deskOnTop = settings?.deskOnTop ?? false;
  const settingsRead = settings !== null;
  useEffect(() => {
    // An extra dock says nothing: its « off » closed the board the main dock had just opened. Nor before the settings
    // are read: that « off » would send the desktop icons back under the cards for a moment.
    if (isExtraDock || !settingsRead) return;
    void ipc.desktopWidgets(deskOn, deskOnTop).catch(() => undefined);
  }, [settingsRead, deskOn, deskOnTop]);
  useEffect(() => {
    const stopHub = startHub({ calendarTicks: true });
    // One engine for all the docks: with one per screen, a test and an AI warning came up once per screen.
    if (isExtraDock) return stopHub;
    const stopEngine = AutomationEngine.start();
    const offTest = subscribe("automation:test", ({ rule }) => {
      const result = AutomationEngine.test(rule);
      void broadcast("automation:test-result", { rule, ...result });
    });
    const offReset = subscribe("automation:reset", () => AutomationEngine.resetHistory());
    return () => {
      offTest();
      offReset();
      stopEngine();
      stopHub();
    };
  }, []);
  return <DockContainer />;
}

/** The moving Zima wallpaper, behind the desktop icons (src-tauri/src/live_wallpaper.rs). */
function WallpaperWindow() {
  const settings = useSettings();
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const colors = settingsWallColors({ theme: settings?.theme ?? "liquid-glass", accent: settings?.accent ?? "#0A84FF" });
  // Slow and light: 24 frames a second (12 in eco mode), two thirds of the pixels.
  useMovingWallpaper(canvas, ZIMA_DESIGNS.find((d) => d === settings?.zimaWallpaper) ?? "flow", colors, { fps: settings?.ecoMode ? 12 : 24, speed: 1, scale: 0.66 });
  return <canvas ref={canvas} style={{ position: "fixed", inset: 0, width: "100vw", height: "100vh", display: "block" }} />;
}

function PlainWindow(props: { children: React.ReactNode }) {
  useEffect(() => startHub(), []);
  return <>{props.children}</>;
}

function WindowContent({ kind }: { kind: WindowKind }) {
  switch (kind) {
    case "toast":
      return (
        <PlainWindow>
          <ToastOverlay />
        </PlainWindow>
      );
    case "picker":
      return (
        <PlainWindow>
          <WidgetPickerModal />
        </PlainWindow>
      );
    case "settings":
      return (
        <PlainWindow>
          <SettingsModal />
        </PlainWindow>
      );
    case "setup":
      return (
        <PlainWindow>
          <SetupWizard />
        </PlainWindow>
      );
    case "mini-player":
      return (
        <PlainWindow>
          <MiniPlayer />
        </PlainWindow>
      );
    case "motion":
      return <MotionVideoStudio />;
    case "wallpaper":
      return <WallpaperWindow />;
    case "desk":
      return (
        <PlainWindow>
          <DesktopWidgets />
        </PlainWindow>
      );
    case "visualizer":
      return (
        <PlainWindow>
          <Visualizer />
        </PlainWindow>
      );
    case "screen":
      return (
        <PlainWindow>
          <PhoneScreen />
        </PlainWindow>
      );
    case "volume":
      return (
        <PlainWindow>
          <VolumePopup />
        </PlainWindow>
      );
    case "cover":
      return (
        <PlainWindow>
          <CoverScreen />
        </PlainWindow>
      );
    default:
      return <DockWindow />;
  }
}

export default function App() {
  useThemeSync();
  const settings = useSettings();
  const kind = currentWindow();
  useEffect(() => {
    document.documentElement.dataset.window = kind;
    // The backend keeps dock/toast hidden until the page is up (a cold WebView2 at boot would show
    // opaque rectangles). Not rAF: a hidden webview never draws a frame.
    // Retried until it gets through: at a cold sign-in the first call can fail, and the dock then stayed hidden
    // behind the fallback with the Windows taskbar still up next to it.
    let readyTimer = 0;
    const report = (attempt: number) => {
      ipc.overlayReady().catch(() => {
        if (attempt < 60) readyTimer = window.setTimeout(() => report(attempt + 1), 1000);
      });
    };
    if (kind === "dock" || kind === "toast") report(0);
    // Native context menu would look foreign in every zima window.
    const block = (e: MouseEvent) => {
      if (!(e.target as HTMLElement).closest("input, textarea")) e.preventDefault();
    };
    window.addEventListener("contextmenu", block);
    // Overlays: Zima's own hover label instead of WebView2's tooltip window (#32).
    const stopTips = kind === "dock" || kind === "toast" ? installTooltips() : undefined;
    const stopErrors = installErrorReporter();
    const stopTrail = kind === "dock" ? installActivityTrail() : undefined;
    return () => {
      window.clearTimeout(readyTimer);
      window.removeEventListener("contextmenu", block);
      stopTips?.();
      stopErrors();
      stopTrail?.();
    };
  }, [kind]);

  // French until settings arrive (it is the first-launch default); switches live afterwards.
  return (
    <I18nProvider lang={normalizeLang(settings?.language)}>
      <Suspense fallback={null}>
        <WindowContent kind={kind} />
      </Suspense>
    </I18nProvider>
  );
}
