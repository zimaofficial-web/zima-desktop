// Integrated launcher: replaces the Windows Search (Win+S) overlay, which never opens over zima.
// The backend indexes Start Menu / Desktop shortcuts and App Paths executables
// (`search_installed_apps`, fuzzy + prefix: "riot" -> Client Riot, VALORANT, League of Legends);
// results render in a frosted popover directly above (or below, top dock) the search card.
// A typed local path (« C:\Projects », « %APPDATA% », « ~\Documents ») lists the folder and its
// completions instead: Enter opens it in Explorer (files are revealed, never executed).
// Command palette on top of the launcher: math and unit conversions (« 12*7 », « 5 km to mi », Enter copies),
// open windows by title, clipboard texts (only when the Clipboard widget is on the dock: it is what keeps
// that history), Lock / Sleep / Restart / Shut down / New desktop, switches (« hotspot », « wifi off », « bluetooth on »,
// « mute »: src/lib/searchToggles.ts), and « kill » lists apps that stopped
// responding. Restart, Shut down and ending an app need a second Enter (the row turns red first).
//   ↑ / ↓ select · Enter launches and dismisses · Ctrl+Shift+Enter runs an app as administrator · Esc / click outside closes.
// 1x1: only the magnifying glass; a click (or the Windows key, `winKeySearch`) opens the flyout with the input.
// With `winKeySearch` on, the main dock's widget asks the backend for the lone-Win hook while it is mounted.

import { AppWindow, AudioLines, BellRing, Bluetooth, ClipboardCopy, Eye, EyeOff, FileUp, Grid3x3, Moon, MonitorUp, BluetoothOff, Calculator, ClipboardPaste, File, Folder, Globe, Layers, Lock, MoonStar, OctagonX, Pin, PinOff, Power, Radio, RotateCcw, Search, Settings2, ShieldCheck, Volume2, VolumeX, Wand2, Wifi, WifiOff, AlarmClock, type LucideIcon } from "lucide-react";
import { useEffect, useRef, useState, type RefObject } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { AppIcon } from "../components/AppIcon";
import { ContextMenu } from "../components/ContextMenu";
import { getHub } from "../engine/DataHub";
import { Popover, WidgetCard } from "../components/ui";
import { useI18n, type TranslationKey } from "../i18n";
import { evaluate } from "../lib/calc";
import { fold } from "../lib/smartSearch";
import { toggleMatches, type ToggleId } from "../lib/searchToggles";
import { focusMatch, phoneMatches, type PhoneCmd } from "../lib/phoneCommands";
import { startFocus, stopFocus } from "../lib/focus";
import { currentPhone, pickAndSend } from "../lib/phone";
import { patchSettings, useSettings } from "../lib/hooks";
import { parseAppearanceCommand, type AppearanceCommand } from "../lib/appearanceCommand";
import { instantOpenMatch, toggleAllowedApp } from "../lib/instantOpen";
import { addAlarm, clearAlarms, parseAlarmCommand, type AlarmCommand } from "../lib/alarms";
import { canElevate, errorMessage, ipc, isExtraDock, subscribe, acquireWinKey } from "../lib/ipc";
import { uninstallItem } from "../lib/uninstall";
import type { AppEntry, AppHit, ClipItem, HungApp, PathHit, WidgetProps } from "../types/zima";

type ActionId = "lock" | "sleep" | "restart" | "shutdown" | "new-desktop" | "tidy-desktop" | "hide-icons" | "show-icons" | "visualizer" | ToggleId;

type Item =
  | { kind: "path"; hit: PathHit }
  | { kind: "app"; hit: AppHit }
  | { kind: "calc"; expression: string; value: string }
  | { kind: "window"; hwnd: number; title: string; app: string; iconKey: string }
  | { kind: "action"; id: ActionId }
  | { kind: "hung"; app: HungApp }
  | { kind: "none-hung" }
  | { kind: "clip"; clip: ClipItem }
  | { kind: "url"; url: string }
  | { kind: "setting"; id: string; name: string; uri: string }
  | { kind: "web"; query: string }
  | { kind: "phone"; cmd: PhoneCmd }
  | { kind: "focus"; minutes: number | "stop" }
  | { kind: "appearance"; cmd: AppearanceCommand }
  | { kind: "alarm"; cmd: NonNullable<AlarmCommand> }
  | { kind: "cover" };

// Summon the Zima cover / lock screen. Distinct from the "lock" power action (which locks Windows).
const COVER_WORDS = ["cover", "cover screen", "lock screen", "lockscreen", "standby", "screensaver", "clock screen", "ecran de veille", "pantalla de bloqueo", "sperrbildschirm"];

type ActionDef = { id: ActionId; label: TranslationKey; name?: TranslationKey; icon: LucideIcon; words: string[]; confirm?: boolean };
const ACTIONS: ActionDef[] = [
  { id: "lock", label: "sysmenu.lock", icon: Lock, words: ["lock", "verrouiller", "bloquear", "sperren", "kilitle", "blocca", "vergrendelen"] },
  { id: "sleep", label: "sysmenu.sleep", icon: MoonStar, words: ["sleep", "veille", "suspend", "suspendre", "energiesparen", "uyku", "slaapstand"] },
  { id: "restart", label: "sysmenu.restart", icon: RotateCcw, words: ["restart", "reboot", "redémarrer", "reiniciar", "neu starten", "riavvia", "opnieuw opstarten", "herstarten"], confirm: true },
  { id: "shutdown", label: "sysmenu.shutdown", icon: Power, words: ["shutdown", "shut down", "power off", "éteindre", "arrêter", "apagar", "herunterfahren", "spegni", "afsluiten", "uitschakelen"], confirm: true },
  { id: "new-desktop", label: "palette.newDesktop", icon: Layers, words: ["new desktop", "nouveau bureau", "virtual desktop", "bureau virtuel", "nuevo escritorio", "nieuw bureaublad"] },
  { id: "tidy-desktop", label: "desk.tidy", icon: Grid3x3, words: ["tidy desktop", "tidy", "arrange icons", "align icons", "clean up desktop", "ranger le bureau", "aligner les icônes", "organizar escritorio", "ordenar iconos", "symbole anordnen", "icone", "bureaublad opruimen"] },
  { id: "hide-icons", label: "desk.clean", icon: EyeOff, words: ["hide icons", "hide desktop icons", "clean desktop", "masquer les icônes", "bureau propre", "ocultar iconos", "symbole ausblenden", "nascondi icone", "pictogrammen verbergen"] },
  { id: "show-icons", label: "desk.showIcons", icon: Eye, words: ["show icons", "show desktop icons", "afficher les icônes", "mostrar iconos", "symbole anzeigen", "mostra icone", "pictogrammen tonen"] },
  { id: "visualizer", label: "palette.visualizer", icon: AudioLines, words: ["visualizer", "visualiser", "music visualizer", "visuals", "visualiseur", "visualiseur musique", "visualizador", "visualizzatore", "visualisierung", "시각화", "可视化", "ビジュアライザー"] },
  // Switches, found by `toggleMatches` (« hotspot », « turn off wifi », « bluetooth on », « mute »), never by `words`.
  { id: "hotspot-on", label: "palette.turnOn", name: "palette.hotspot", icon: Radio, words: [] },
  { id: "hotspot-off", label: "palette.turnOff", name: "palette.hotspot", icon: Radio, words: [] },
  { id: "wifi-on", label: "palette.turnOn", name: "sysmenu.wifi", icon: Wifi, words: [] },
  { id: "wifi-off", label: "palette.turnOff", name: "sysmenu.wifi", icon: WifiOff, words: [] },
  { id: "bluetooth-on", label: "palette.turnOn", name: "sysmenu.bluetooth", icon: Bluetooth, words: [] },
  { id: "bluetooth-off", label: "palette.turnOff", name: "sysmenu.bluetooth", icon: BluetoothOff, words: [] },
  { id: "mute", label: "palette.mute", icon: VolumeX, words: [] },
  { id: "unmute", label: "palette.unmute", icon: Volume2, words: [] },
];

function runToggle(id: ToggleId): Promise<unknown> {
  switch (id) {
    case "hotspot-on":
    case "hotspot-off":
      return ipc.setHotspot(id === "hotspot-on");
    case "wifi-on":
    case "wifi-off":
      return ipc.setRadio("wifi", id === "wifi-on");
    case "bluetooth-on":
    case "bluetooth-off":
      return ipc.setRadio("bluetooth", id === "bluetooth-on");
    case "mute":
    case "unmute":
      return ipc.audioSetMute(id === "mute");
  }
}
const PHONE: Record<PhoneCmd, { label: TranslationKey; icon: LucideIcon }> = {
  ring: { label: "phone.ring", icon: BellRing },
  screenshot: { label: "phone.screenshot", icon: MonitorUp },
  files: { label: "phone.files", icon: FileUp },
  clipboard: { label: "phone.clipboard", icon: ClipboardCopy },
};

/** Runs a phone command on the paired phone; resolves with its name (for the « Sent to … » toast). */
async function runPhone(cmd: PhoneCmd): Promise<string> {
  const phone = await currentPhone();
  if (cmd === "ring") await ipc.linkRing(phone.id, false);
  else if (cmd === "clipboard") await ipc.linkSendClipboard(phone.id);
  else if (cmd === "files") {
    if ((await pickAndSend(phone.id)) === 0) throw new Error("cancelled");
  } else {
    // The search popover has closed by now: give it a moment to fade before the picture.
    await new Promise((r) => window.setTimeout(r, 450));
    await ipc.linkSendScreenshot(phone.id);
  }
  return phone.name;
}

const isToggle = (id: ActionId): id is ToggleId => ACTIONS.some((a) => a.id === id && a.words.length === 0);
/**
 * Windows Settings pages reachable from the search bar: « wifi », « open bluetooth », « fond d'écran »… Only on
 * Windows (the backend opens `ms-settings:` links there and nowhere else). `name` is what the row shows.
 */
const SETTINGS: { id: string; name: string; uri: string; words: string[] }[] = [
  { id: "wifi", name: "Wi-Fi", uri: "ms-settings:network-wifi", words: ["wifi", "wi-fi", "wlan", "wireless", "sans fil", "inalambrica"] },
  { id: "bluetooth", name: "Bluetooth", uri: "ms-settings:bluetooth", words: ["bluetooth"] },
  { id: "network", name: "Network & internet", uri: "ms-settings:network-status", words: ["network", "internet", "réseau", "red", "netzwerk", "rete", "netwerk", "ethernet", "vpn"] },
  { id: "display", name: "Display", uri: "ms-settings:display", words: ["display", "screen", "brightness", "resolution", "affichage", "écran", "luminosité", "pantalla", "brillo", "bildschirm", "helligkeit", "schermo", "beeldscherm"] },
  { id: "sound", name: "Sound", uri: "ms-settings:sound", words: ["sound", "audio", "speaker", "son", "sonido", "ton", "suono", "geluid"] },
  { id: "battery", name: "Power & battery", uri: "ms-settings:batterysaver", words: ["battery", "power", "batterie", "batería", "energie", "akku", "batteria", "batterij"] },
  { id: "background", name: "Background", uri: "ms-settings:personalization-background", words: ["wallpaper", "background", "fond d'écran", "fondo de pantalla", "hintergrund", "sfondo", "achtergrond"] },
  { id: "apps", name: "Installed apps", uri: "ms-settings:appsfeatures", words: ["installed apps", "uninstall", "désinstaller", "desinstalar", "deinstallieren", "disinstalla"] },
  { id: "update", name: "Windows Update", uri: "ms-settings:windowsupdate", words: ["update", "windows update", "mise à jour", "actualización", "aktualisierung", "aggiornamento"] },
  { id: "settings", name: "Settings", uri: "ms-settings:", words: ["settings", "paramètres", "réglages", "configuración", "einstellungen", "impostazioni", "instellingen"] },
];
const IS_WINDOWS = typeof navigator !== "undefined" && /windows/i.test(navigator.userAgent);
/** « open wifi » -> « wifi »: the same command words the app search ignores (src-tauri app_search.rs VERBS). */
const VERBS = ["open", "launch", "start", "run", "ouvrir", "ouvre", "lancer", "lance", "abrir", "abre", "öffne", "öffnen", "apri", "openen"];
export function withoutVerb(q: string): string {
  const [first, ...rest] = q.trim().split(/\s+/);
  return rest.length && VERBS.includes(fold(first)) ? rest.join(" ") : q.trim();
}

const KILL_WORDS = ["kill", "end task", "not responding", "unresponsive", "frozen", "ne répond pas", "tuer", "fin de tâche", "bloqué", "no responde", "taak beëindigen", "reageert niet", "vastgelopen"];

/** A command word matches from 3 letters on, either way round (« redém » and « redémarrer maintenant »). */
function matchesWord(query: string, words: string[]): boolean {
  const q = fold(query);
  return q.length >= 3 && words.some((w) => {
    const f = fold(w);
    return f.startsWith(q) || q.startsWith(f);
  });
}

const itemKey = (item: Item): string =>
  item.kind === "app" || item.kind === "path"
    ? item.hit.path
    : item.kind === "window"
      ? `w${item.hwnd}`
      : item.kind === "action"
        ? item.id
        : item.kind === "hung"
          ? `h${item.app.pid}`
          : item.kind === "clip"
            ? `c${item.clip.id}`
            : item.kind === "setting"
            ? `s${item.id}`
            : item.kind === "phone"
              ? `p${item.cmd}`
              : item.kind;

const URL_RE = /^(https?:\/\/)?[\w-]+(\.[\w-]+)+(:\d+)?(\/\S*)?$/i;

/** `C:\…`, `C:`, `d:/…`, `~\…`, `%VAR%…` (network shares are not listed). */
export function looksLikePath(q: string): boolean {
  return /^[a-z]:([\\/]|$)/i.test(q) || q.startsWith("~") || q.startsWith("%");
}

export function looksLikeUrl(q: string): boolean {
  return URL_RE.test(q) && !q.includes(" ");
}

/** Alt+Space on a dock with no Search widget: the same search, opened as a palette over the bar. */
export type SearchPalette = { anchor: RefObject<HTMLElement | null>; onClose: () => void };

export function SearchWidget({ span, preview, palette }: WidgetProps & { palette?: SearchPalette }) {
  const { t, td } = useI18n();
  const actionLabel = (def: ActionDef) => (def.name ? t(def.label, { name: t(def.name) }) : t(def.label));
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<AppHit[]>([]);
  const [paths, setPaths] = useState<PathHit[]>([]);
  const [selected, setSelected] = useState(0);
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const input = useRef<HTMLInputElement | null>(null);
  const card = useRef<HTMLDivElement | null>(null);
  const seq = useRef(0);
  const [ctx, setCtx] = useState<{ x: number; y: number; hit: AppHit; pinned: boolean } | null>(null);
  const [windows, setWindows] = useState<AppEntry[]>([]);
  const [clips, setClips] = useState<ClipItem[]>([]);
  const [hung, setHung] = useState<HungApp[] | null>(null);
  /** Key of the row waiting for its confirming second Enter. */
  const [armed, setArmed] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const isPalette = !!palette;
  const compact = span === "1x1" || isPalette;
  /** 1x1: the flyout (with the input) is open. */
  const [expanded, setExpanded] = useState(isPalette);
  const settings = useSettings();
  // The Zima menu takes the Windows key when both are on.
  const winKey = settings?.winKeySearch === true && settings.winKeyMenu !== true;

  useEffect(() => (preview || isPalette || isExtraDock || !winKey ? undefined : acquireWinKey()), [preview, isPalette, winKey]);
  // Lone Windows key: take the keyboard (the backend already brought the dock to the front).
  useEffect(
    () =>
      preview || isPalette || isExtraDock
        ? undefined
        : subscribe("winkey:press", () => {
            if (!winKey) return;
            if (compact) setExpanded(true);
            requestAnimationFrame(() => input.current?.focus());
          }),
    [preview, isPalette, compact, winKey],
  );
  // Alt+Space (`searchHotkey`): the backend chose this dock (the cursor's screen) and already gave it the keyboard.
  useEffect(
    () =>
      preview || isPalette
        ? undefined
        : subscribe("search:summon", (label) => {
            if (label !== getCurrentWindow().label) return;
            if (compact) setExpanded(true);
            requestAnimationFrame(() => input.current?.focus());
          }),
    [preview, isPalette, compact],
  );

  const openPinMenu = (e: React.MouseEvent, hit: AppHit) => {
    e.preventDefault();
    e.stopPropagation();
    const at = { x: e.clientX, y: e.clientY };
    ipc
      .listApps()
      .then((apps) => setCtx({ ...at, hit, pinned: apps.some((a) => a.pinnedPath === hit.path) }))
      .catch((err) => setError(errorMessage(err)));
  };

  const q = query.trim();
  const isPath = looksLikePath(q);
  const calc = isPath ? null : evaluate(q);
  const appearance = isPath ? null : parseAppearanceCommand(q);
  const alarm = isPath ? null : parseAlarmCommand(q, Date.now());
  const killMode = matchesWord(q, KILL_WORDS);
  const fq = fold(q);
  const windowItems: Item[] =
    fq.length >= 2
      ? windows
          .flatMap((a) => a.windows.filter((w) => w.title && fold(w.title).includes(fq)).map((w) => ({ kind: "window" as const, hwnd: w.hwnd, title: w.title, app: a.name, iconKey: a.iconKey })))
          .slice(0, 5)
      : [];
  const clipItems: Item[] = fq.length >= 3 ? clips.filter((c) => c.kind === "text" && fold(c.text).includes(fq)).slice(0, 3).map((clip) => ({ kind: "clip" as const, clip })) : [];
  // « Lock » itself shows Zima's lock screen when it is in use: not offered twice.
  const coverLock = IS_WINDOWS && (settings?.coverLock ?? true);
  const locks = ACTIONS.some((a) => a.id === "lock" && matchesWord(q, [...a.words, t(a.label)]));
  const items: Item[] = isPath
    ? paths.map((hit) => ({ kind: "path" as const, hit }))
    : [
        ...(calc ? [{ kind: "calc" as const, ...calc }] : []),
        ...(appearance ? [{ kind: "appearance" as const, cmd: appearance }] : []),
        ...(alarm ? [{ kind: "alarm" as const, cmd: alarm }] : []),
        ...(q && matchesWord(q, COVER_WORDS) && !(coverLock && locks) ? [{ kind: "cover" as const }] : []),
        ...hits.map((hit) => ({ kind: "app" as const, hit })),
        ...windowItems,
        ...toggleMatches(q).map((id) => ({ kind: "action" as const, id })),
        ...phoneMatches(q).map((cmd) => ({ kind: "phone" as const, cmd })),
        ...((m) => (m === null ? [] : [{ kind: "focus" as const, minutes: m }]))(focusMatch(q)),
        ...ACTIONS.filter((a) => a.words.length && matchesWord(q, [...a.words, t(a.label)])).map((a) => ({ kind: "action" as const, id: a.id })),
        ...(IS_WINDOWS ? SETTINGS.filter((x) => matchesWord(withoutVerb(q), x.words)).slice(0, 3).map(({ id, name, uri }) => ({ kind: "setting" as const, id, name, uri })) : []),
        ...(killMode ? (hung && hung.length ? hung.map((app) => ({ kind: "hung" as const, app })) : hung ? [{ kind: "none-hung" as const }] : []) : []),
        ...clipItems,
        ...(q && looksLikeUrl(q) ? [{ kind: "url" as const, url: q.startsWith("http") ? q : `https://${q}` }] : []),
        ...(q ? [{ kind: "web" as const, query: q }] : []),
      ];

  // An app installed / removed while results are open: re-run the query against the new index.
  const [indexRev, setIndexRev] = useState(0);
  useEffect(() => (preview ? undefined : subscribe("apps-index-updated", () => setIndexRev((n) => n + 1))), [preview]);

  // Debounced search; stale answers (slower than a newer keystroke) are dropped.
  useEffect(() => {
    if (preview) return;
    if (!q) {
      setHits([]);
      setPaths([]);
      setOpen(false);
      return;
    }
    const id = ++seq.current;
    const timer = window.setTimeout(() => {
      const request: Promise<void> = looksLikePath(q)
        ? ipc.completePath(q).then((r) => {
            if (id === seq.current) setPaths(r);
          })
        : ipc.searchInstalledApps(q).then((r) => {
            if (id === seq.current) setHits(r);
          });
      if (!looksLikePath(q)) {
        void ipc.listApps().then((a) => id === seq.current && setWindows(a)).catch(() => undefined);
        // Clipboard history exists only while its widget is on the dock: never start it from here.
        void ipc
          .getLayout()
          .then((l) => (l ?? []).some((i) => i.widgetId === "clipboard") && !getHub().settings?.disabledModules?.includes("clipboard"))
          .then((on) => (on ? ipc.clipboardList() : []))
          .then((c) => id === seq.current && setClips(c))
          .catch(() => undefined);
        if (matchesWord(q, KILL_WORDS)) void ipc.hungApps().then((h) => id === seq.current && setHung(h)).catch(() => undefined);
      }
      request
        .then(() => {
          if (id !== seq.current) return;
          setSelected(0);
          setOpen(true);
        })
        .catch((e) => id === seq.current && setError(errorMessage(e)));
    }, 70);
    return () => window.clearTimeout(timer);
  }, [q, preview, indexRev]);

  // A confirmation is for the row it was armed on, with this query.
  useEffect(() => setArmed(null), [q, selected]);

  const dismiss = () => {
    seq.current++;
    setOpen(false);
    setQuery("");
    setHits([]);
    setPaths([]);
    setHung(null);
    setArmed(null);
    setCopied(false);
    setExpanded(false);
    input.current?.blur();
    palette?.onClose();
  };

  // Instant open (opt-in): after a short pause in typing, if the text exactly names one installed app
  // (and, in "allowed" scope, one the user allowed), launch it without Enter. Fails closed: ambiguous or
  // partial text never fires, and it is off in the emulator/preview.
  useEffect(() => {
    if (preview || isPath || !settings?.instantOpen) return;
    const match = instantOpenMatch(q, hits, settings);
    if (!match) return;
    const timer = window.setTimeout(() => {
      ipc.launchApp(match.path).then(dismiss, (e) => setError(errorMessage(e)));
    }, 520);
    return () => window.clearTimeout(timer);
  }, [q, hits, isPath, preview, settings?.instantOpen, settings?.instantOpenScope, settings?.instantOpenApps]);

  const needsConfirm = (item: Item) => item.kind === "hung" || (item.kind === "action" && !!ACTIONS.find((a) => a.id === item.id)?.confirm);

  const run = (item: Item | undefined) => {
    if (!item || preview || item.kind === "none-hung") return;
    setError(null);
    if (needsConfirm(item) && armed !== itemKey(item)) {
      setArmed(itemKey(item));
      return;
    }
    if (item.kind === "phone") {
      const cmd = item.cmd;
      dismiss();
      void runPhone(cmd).then(
        (name) => ipc.pushToast({ id: `phone-${cmd}`, kind: "system", title: t(cmd === "ring" ? "phone.ringing" : "phone.sent", { name }), durationMs: 3000 }),
        (e) => void (errorMessage(e) !== "cancelled" && ipc.pushToast({ id: `phone-${cmd}`, kind: "system", title: t("phone.failed", { name: t("widget.phone.name") }), subtitle: errorMessage(e) })),
      );
      return;
    }
    if (item.kind === "focus") {
      (item.minutes === "stop" ? stopFocus() : startFocus(item.minutes)).then(dismiss).catch((e) => setError(errorMessage(e)));
      return;
    }
    if (item.kind === "appearance") {
      const { patch, position } = item.cmd;
      void patchSettings((x) => ({ ...x, ...patch }));
      if (position) void ipc.setDockPosition(position).catch(() => undefined);
      dismiss();
      return;
    }
    if (item.kind === "cover") {
      void (coverLock ? ipc.powerAction("lock") : ipc.coverScreen(true)).catch((e) => setError(errorMessage(e)));
      dismiss();
      return;
    }
    if (item.kind === "alarm") {
      const cmd = item.cmd;
      if (cmd.kind === "clear") {
        clearAlarms();
        void ipc.pushToast({ id: "alarm-set", kind: "system", title: td("alarm.cleared", "Alarms cleared") }).catch(() => undefined);
      } else {
        addAlarm(cmd.at, cmd.label, cmd.kind);
        const at = new Date(cmd.at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
        void ipc.pushToast({ id: "alarm-set", kind: "system", title: `${td("alarm.setPrefix", "Set")}: ${cmd.label}`, subtitle: at }).catch(() => undefined);
      }
      dismiss();
      return;
    }
    if (item.kind === "calc") {
      navigator.clipboard
        .writeText(item.value)
        .then(() => {
          setCopied(true);
          window.setTimeout(dismiss, 700);
        })
        .catch((e) => setError(errorMessage(e)));
      return;
    }
    const action: Promise<unknown> =
      item.kind === "path"
        ? ipc.openPath(item.hit.path)
        : item.kind === "app"
          ? ipc.launchApp(item.hit.path)
          : item.kind === "window"
            ? ipc.focusAppWindow(item.hwnd)
            : item.kind === "action"
              ? item.id === "new-desktop"
                ? ipc.switchDesktop({})
                : item.id === "tidy-desktop"
                  ? ipc.tidyDesktop()
                  : item.id === "hide-icons" || item.id === "show-icons"
                    ? ipc.setDesktopIcons(item.id === "show-icons")
                    : item.id === "visualizer"
                    ? ipc.openWindow("visualizer")
                    : isToggle(item.id)
                      ? runToggle(item.id)
                      : ipc.powerAction(item.id)
              : item.kind === "hung"
                ? ipc.endHungApp(item.app.pid)
                : item.kind === "clip"
                  ? ipc.clipboardPaste(item.clip.id)
                  : item.kind === "url"
                    ? ipc.openTarget(item.url)
                    : item.kind === "setting"
                    ? ipc.openTarget(item.uri)
                    : ipc.openTarget(`https://www.bing.com/search?q=${encodeURIComponent(item.query)}`);
    action.then(dismiss).catch((e) => setError(errorMessage(e)));
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!items.length) return;
      setOpen(true);
      const dir = e.key === "ArrowDown" ? 1 : -1;
      setSelected((s) => (s + dir + items.length) % items.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      const item = items[Math.min(selected, items.length - 1)];
      // Ctrl+Shift+Enter runs an app as administrator, as in Windows search.
      if (e.ctrlKey && e.shiftKey && item?.kind === "app" && !preview && canElevate(item.hit.path)) {
        ipc.launchAppAdmin(item.hit.path).then(dismiss, (err) => setError(errorMessage(err)));
        return;
      }
      run(item);
    } else if (e.key === "Escape") {
      e.preventDefault();
      dismiss();
    }
  };

  const field = (
    <input
      ref={input}
      data-testid="search-input"
      value={query}
      disabled={preview}
      autoFocus={compact}
      onChange={(e) => {
        setQuery(e.target.value);
        setError(null);
      }}
      onFocus={() => q && setOpen(true)}
      onKeyDown={onKeyDown}
      placeholder={t("search.placeholder")}
      aria-label={t("search.title")}
      spellCheck={false}
      className="min-w-0 flex-1 truncate border-none bg-transparent outline-none placeholder:text-[var(--lb-muted)]"
    />
  );

  return (
    <>
      {!isPalette && (
        <WidgetCard
          span={span}
          cardRef={card}
          title={error ?? t("search.title")}
          fit={compact ? "icon" : undefined}
          onClick={() => (compact ? !preview && setExpanded((x) => !x) : input.current?.focus())}
        >
          <div className={`flex w-full min-w-0 items-center gap-2 ${compact ? "justify-center" : ""}`}>
            <button
              data-testid="search-open"
              className="lb-icon-btn h-6 w-6 shrink-0"
              onClick={(e) => {
                e.stopPropagation();
                if (compact) {
                  if (!preview) setExpanded((x) => !x);
                } else if (q) run(items[selected]);
                else input.current?.focus();
              }}
              aria-label={t("search.open")}
            >
              <Search size={15} className="lb-muted" />
            </button>
            {!compact && field}
          </div>
        </WidgetCard>
      )}
      <Popover
        anchor={palette?.anchor ?? card}
        open={!preview && (compact ? expanded : open && !!q)}
        onClose={() => {
          setOpen(false);
          setExpanded(false);
          palette?.onClose();
        }}
        width={380}
      >
        <div data-testid="search-results" className="flex flex-col gap-0.5">
          {compact && (
            <div className="mb-1 flex items-center gap-2 rounded-lg px-2 py-1.5" style={{ background: "var(--lb-track)" }}>
              <Search size={15} strokeWidth={2.4} className="shrink-0 lb-muted" />
              {field}
            </div>
          )}
          {(!compact || (q && open)) && (isPath ? paths.length === 0 : items.every((i) => i.kind === "web" || i.kind === "url")) && (
            <div className="px-2 py-1.5 lb-muted" style={{ fontSize: "var(--lb-small)" }}>
              {isPath ? t("search.noPath") : t("search.noResults")}
            </div>
          )}
          {(!compact || open) && items.map((item, i) => {
            const active = i === selected;
            const common = {
              "data-active": active,
              onMouseEnter: () => setSelected(i),
              onClick: () => run(item),
              className: "lb-row flex w-full items-center gap-2.5 rounded-lg border-none bg-transparent px-2 py-1.5 text-start",
              style: { color: "var(--lb-text)" },
            };
            if (item.kind === "path") {
              const Icon = item.hit.isDir ? Folder : File;
              return (
                <button key={item.hit.path} data-testid="search-path" {...common}>
                  <Icon size={18} className="mx-[3px] shrink-0" style={{ color: item.hit.isDir ? "var(--lb-accent)" : "var(--lb-muted)" }} />
                  <span className="min-w-0 flex-1 truncate font-medium">{item.hit.exact && item.hit.isDir ? t("search.openFolder", { name: item.hit.name }) : item.hit.name}</span>
                  <span className="max-w-[45%] shrink-0 truncate lb-faint" style={{ fontSize: "var(--lb-small)", direction: "rtl" }} title={item.hit.path}>
                    {item.hit.path}
                  </span>
                </button>
              );
            }
            if (item.kind === "app") {
              return (
                <button key={item.hit.path} data-testid="search-hit" {...common} onContextMenu={(e) => openPinMenu(e, item.hit)}>
                  <AppIcon iconKey={item.hit.path} />
                  <span className="min-w-0 flex-1 truncate font-medium">{item.hit.name}</span>
                  <span className="max-w-[40%] shrink-0 truncate lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                    {item.hit.folder ?? t("search.app")}
                  </span>
                </button>
              );
            }
            const isArmed = armed === itemKey(item);
            const armedStyle = isArmed ? { color: "var(--lb-red)", boxShadow: "inset 0 0 0 1px var(--lb-red)" } : undefined;
            if (item.kind === "calc") {
              return (
                <button key="calc" data-testid="search-calc" {...common}>
                  <Calculator size={18} className="mx-[3px] shrink-0" style={{ color: "var(--lb-accent)" }} />
                  <span className="min-w-0 flex-1 truncate">
                    <span className="lb-muted">{item.expression} = </span>
                    <span className="font-semibold tabular-nums">{item.value}</span>
                  </span>
                  <span className="shrink-0 lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                    {copied ? t("palette.copied") : t("palette.copy")}
                  </span>
                </button>
              );
            }
            if (item.kind === "appearance") {
              return (
                <button key="appearance" data-testid="search-appearance" {...common}>
                  <Wand2 size={18} className="mx-[3px] shrink-0" style={{ color: "var(--lb-accent)" }} />
                  <span className="min-w-0 flex-1 truncate font-medium">{item.cmd.label}</span>
                  <span className="shrink-0 lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                    {t("palette.command")}
                  </span>
                </button>
              );
            }
            if (item.kind === "cover") {
              return (
                <button key="cover" data-testid="search-cover" {...common}>
                  <Lock size={18} className="mx-[3px] shrink-0" style={{ color: "var(--lb-accent)" }} />
                  <span className="min-w-0 flex-1 truncate font-medium">{td("cover.open", "Lock / cover screen")}</span>
                  <span className="shrink-0 lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                    {t("palette.command")}
                  </span>
                </button>
              );
            }
            if (item.kind === "alarm") {
              const label = item.cmd.kind === "clear" ? td("alarm.cancel", "Cancel alarms & timers") : item.cmd.label;
              return (
                <button key="alarm" data-testid="search-alarm" {...common}>
                  <AlarmClock size={18} className="mx-[3px] shrink-0" style={{ color: "var(--lb-accent)" }} />
                  <span className="min-w-0 flex-1 truncate font-medium">{label}</span>
                  <span className="shrink-0 lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                    {t("palette.command")}
                  </span>
                </button>
              );
            }
            if (item.kind === "window") {
              return (
                <button key={itemKey(item)} data-testid="search-window" {...common}>
                  <AppIcon iconKey={item.iconKey} />
                  <span className="min-w-0 flex-1 truncate font-medium">{item.title}</span>
                  <span className="flex max-w-[40%] shrink-0 items-center gap-1 truncate lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                    <AppWindow size={11} className="shrink-0" /> {item.app}
                  </span>
                </button>
              );
            }
            if (item.kind === "action") {
              const def = ACTIONS.find((a) => a.id === item.id)!;
              const Icon = def.icon;
              return (
                <button key={item.id} data-testid="search-action" {...common} style={{ ...common.style, ...armedStyle }}>
                  <Icon size={18} className="mx-[3px] shrink-0" style={{ color: isArmed ? "var(--lb-red)" : "var(--lb-accent)" }} />
                  <span className="min-w-0 flex-1 truncate font-medium">{isArmed ? t("palette.confirm", { action: actionLabel(def) }) : actionLabel(def)}</span>
                  <span className="shrink-0 lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                    {t("palette.command")}
                  </span>
                </button>
              );
            }
            if (item.kind === "phone" || item.kind === "focus") {
              const Icon = item.kind === "phone" ? PHONE[item.cmd].icon : Moon;
              const label = item.kind === "phone" ? t(PHONE[item.cmd].label) : item.minutes === "stop" ? t("palette.focusStop") : t("palette.focus", { minutes: item.minutes });
              return (
                <button key={itemKey(item)} data-testid={`search-${item.kind}`} {...common}>
                  <Icon size={18} className="mx-[3px] shrink-0" style={{ color: "var(--lb-accent)" }} />
                  <span className="min-w-0 flex-1 truncate font-medium">{label}</span>
                  <span className="shrink-0 lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                    {t("palette.command")}
                  </span>
                </button>
              );
            }
            if (item.kind === "hung" || item.kind === "none-hung") {
              const label = item.kind === "none-hung" ? t("palette.noneHung") : isArmed ? t("palette.confirm", { action: t("palette.endTask", { name: item.app.name }) }) : t("palette.endTask", { name: item.app.name });
              return (
                <button key={itemKey(item)} data-testid="search-hung" {...common} style={{ ...common.style, ...armedStyle }} disabled={item.kind === "none-hung"}>
                  {item.kind === "hung" ? <AppIcon iconKey={item.app.iconKey} /> : <OctagonX size={18} className="mx-[3px] shrink-0 lb-muted" />}
                  <span className="min-w-0 flex-1 truncate font-medium">{label}</span>
                  {item.kind === "hung" && (
                    <span className="max-w-[40%] shrink-0 truncate lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                      {t("palette.notResponding")}
                    </span>
                  )}
                </button>
              );
            }
            if (item.kind === "clip") {
              return (
                <button key={itemKey(item)} data-testid="search-clip" {...common}>
                  <ClipboardPaste size={18} className="mx-[3px] shrink-0 lb-muted" />
                  <span className="min-w-0 flex-1 truncate">{item.clip.text.replace(/\s+/g, " ")}</span>
                  <span className="shrink-0 lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                    {t("palette.paste")}
                  </span>
                </button>
              );
            }
            if (item.kind === "setting") {
              return (
                <button key={itemKey(item)} data-testid="search-setting" {...common}>
                  <Settings2 size={18} className="mx-[3px] shrink-0" style={{ color: "var(--lb-accent)" }} />
                  <span className="min-w-0 flex-1 truncate font-medium">{item.name}</span>
                  <span className="shrink-0 lb-faint" style={{ fontSize: "var(--lb-small)" }}>
                    {t("sysmenu.windowsSettings")}
                  </span>
                </button>
              );
            }
            const label = item.kind === "url" ? t("search.openUrl", { url: item.url }) : t("search.web", { q: item.query });
            return (
              <button key={item.kind} {...common}>
                <Globe size={18} className="mx-[3px] shrink-0 lb-muted" />
                <span className="min-w-0 flex-1 truncate">{label}</span>
              </button>
            );
          })}
          <div className="mt-1 px-2 lb-faint" style={{ fontSize: "calc(var(--lb-small) - 1px)" }}>
            {t("search.hint")}
          </div>
          {error && (
            <div className="truncate px-2" style={{ fontSize: "var(--lb-small)", color: "var(--lb-red)" }} title={error}>
              {error}
            </div>
          )}
          {ctx && (
            <ContextMenu
              x={ctx.x}
              y={ctx.y}
              preferUp={getHub().position === "bottom"}
              onClose={() => setCtx(null)}
              items={[
                {
                  id: "admin",
                  label: t("apps.runAsAdmin"),
                  icon: ShieldCheck,
                  disabled: !canElevate(ctx.hit.path),
                  onSelect: () => void ipc.launchAppAdmin(ctx.hit.path).then(dismiss, (e) => setError(errorMessage(e))),
                },
                ctx.pinned
                  ? { id: "unpin", label: t("apps.unpin"), icon: PinOff, onSelect: () => ipc.unpinApp(ctx.hit.path).catch((e) => setError(errorMessage(e))) }
                  : { id: "pin", label: t("apps.pin"), icon: Pin, onSelect: () => ipc.pinApp(ctx.hit.path, ctx.hit.name, ctx.hit.path).catch((e) => setError(errorMessage(e))) },
                {
                  id: "instant",
                  label: (settings?.instantOpenApps ?? []).includes(ctx.hit.path)
                    ? td("instant.disallow", "Don't instant-open")
                    : td("instant.allow", "Allow instant open"),
                  icon: Wand2,
                  onSelect: () => void patchSettings((x) => ({ ...x, instantOpenApps: toggleAllowedApp(x.instantOpenApps, ctx.hit.path) })),
                },
                uninstallItem(ctx.hit.path, ctx.hit.name, setError, dismiss),
              ]}
            />
          )}
        </div>
      </Popover>
    </>
  );
}
