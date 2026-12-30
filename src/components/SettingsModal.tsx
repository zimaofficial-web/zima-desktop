// Settings: a floating frosted sidebar (search + grouped navigation) next to a dark bento canvas.
// Appearance (themes, Clair ↔ Givré, radius / refraction dials), dock & taskbar, widgets (weather,
// prayer times, clocks), accounts / API keys (DPAPI-encrypted), calendar feeds, integrations,
// automations and advanced. With « Ambiance Musique » on, the window takes the playing cover's
// colours like the dock does.

import { IS_WINDOWS } from "../lib/platform";
import {
  AlertTriangle,
  ArrowDown,
  Bug,
  BellRing,
  ClipboardCopy,
  ArrowUp,
  CalendarDays,
  Check,
  CheckCircle2,
  KeyRound,
  LayoutGrid,
  LogIn,
  Lock,
  Minus,
  Monitor,
  FileUp,
  MonitorSmartphone,
  Palette,
  Plug,
  Plus,
  Power,
  Puzzle,
  RefreshCw,
  Search,
  Settings2,
  SlidersHorizontal,
  Download,
  Upload,
  X,
  Zap,
  type LucideIcon,
} from "lucide-react";
import { getVersion } from "@tauri-apps/api/app";
import { availableMonitors, primaryMonitor } from "@tauri-apps/api/window";
import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { BrandGlyph } from "./ui";
import { AppIcon } from "./AppIcon";
import { DockAppsEditor } from "./DockAppsEditor";
import { LiquidGlassToggle } from "./LiquidGlassToggle";
import { PanelBackdrop, type BackdropState } from "./PanelBackdrop";
import { MotionPresets, TintDrop } from "./SetupWizard";
import { LANGUAGES, useI18n, type TranslationKey } from "../i18n";
import { TRANSLATIONS } from "../i18n/translations";
import { smartFilter } from "../lib/smartSearch";
import { CATEGORIES, WIDGETS, categoryLabel, getWidget, newInstance, sanitizeLayout, searchWidgets, widgetDescription, widgetName } from "../widgets/WidgetRegistry";
import { STARTER_RECIPES, applyRecipeSettings, parseRecipe, recipeFrom, type Recipe } from "../lib/recipes";
import { AI_PROVIDERS, useHub } from "../engine/DataHub";
import { appIconUrl, DEFAULT_FROST_LEVEL, GLASS_STYLE_ORDER, GLASS_STYLES, GLASS_TINT_ORDER, GLASS_TINTS, SIZE_ORDER, SIZES, THEMES, THEME_ORDER, activeGlassStyle } from "../engine/ThemeEngine";
import { patchSettings, useLocalState, useSettings, useDeskAvailable } from "../lib/hooks";
import { barSet, withOnBar } from "../lib/barSet";
import { allLooks, applyLook, captureLook, looksMatch, newLookId, type Look } from "../lib/looks";
import { clamp, formatPercent } from "../lib/format";
import { pickAndSend } from "../lib/phone";
import { broadcast, errorMessage, ipc, subscribe, type LinkDevice, type LinkOverview } from "../lib/ipc";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useAmbientColors } from "../lib/useAmbient";
import { usesWallpaper, useWallpaperPalette, useWallpaperSync } from "../lib/wallpaper";
import { GALLERY, GALLERY_SERIES, galleryId, gallerySetting, type GallerySetting } from "../lib/wallpaperGallery";
import { APP_VOLUME_STEPS, moveId, orderApps } from "../lib/dockApps";
import { CitySearch } from "../widgets/WeatherWidget";
import { PRAYER_METHODS, PrayerAlertControls, PrayerPlacePicker } from "../widgets/PrayerTimesWidget";
import type { LayoutItem, AccountStatus, AppEntry, AutomationSettings, Capability, Language, ProviderId, Settings, TaskbarMode, UiFont } from "../types/zima";

type Tab = "general" | "appearance" | "widgets" | "modules" | "calendar" | "devices" | "accounts" | "integrations" | "automations" | "advanced" | "report";

const NAV: Array<{ group: TranslationKey; items: Array<{ id: Tab; label: TranslationKey; icon: LucideIcon }> }> = [
  { group: "settings.group.general", items: [{ id: "general", label: "settings.tab.general", icon: Settings2 }] },
  { group: "settings.group.appearance", items: [{ id: "appearance", label: "settings.tab.appearance", icon: Palette }] },
  {
    group: "settings.group.widgets",
    items: [
      { id: "widgets", label: "settings.tab.widgets", icon: LayoutGrid },
      { id: "modules", label: "settings.tab.modules", icon: Puzzle },
      { id: "calendar", label: "settings.tab.calendar", icon: CalendarDays },
    ],
  },
  {
    group: "settings.group.integrations",
    items: [
      { id: "devices", label: "settings.tab.devices", icon: MonitorSmartphone },
      { id: "accounts", label: "settings.tab.accounts", icon: KeyRound },
      { id: "integrations", label: "settings.tab.integrations", icon: Plug },
    ],
  },
  {
    group: "settings.group.system",
    items: [
      { id: "automations", label: "settings.tab.automations", icon: Zap },
      { id: "advanced", label: "settings.tab.advanced", icon: SlidersHorizontal },
      { id: "report", label: "report.title", icon: Bug },
    ],
  },
];
const TABS = NAV.flatMap((g) => g.items);

/** Every setting the sidebar search can jump to (its row is found by its label, `data-setting`). */
const ALL_SETTINGS: Array<{ tab: Tab; label: TranslationKey; hint?: TranslationKey }> = [
  { tab: "devices", label: "link.byAddress", hint: "link.intro" },
  { tab: "general", label: "settings.position" },
  { tab: "general", label: "settings.visibility", hint: "settings.autoHideDockHint" },
  { tab: "general", label: "settings.windowOverlap", hint: "settings.windowOverlapHint" },
  { tab: "general", label: "settings.barStyle", hint: "settings.barStyleHint" },
  { tab: "general", label: "settings.dockOffset", hint: "settings.dockOffsetHint" },
  { tab: "general", label: "settings.allMonitors", hint: "settings.allMonitorsHint" },
  { tab: "general", label: "settings.hideFullscreen", hint: "settings.hideFullscreenHint" },
  { tab: "general", label: "settings.macosWindowAnimation", hint: "settings.macosWindowAnimationHint" },
  { tab: "general", label: "settings.animSpeed", hint: "settings.animSpeedHint" },
  { tab: "general", label: "settings.launchAtLogin" },
  { tab: "general", label: "settings.ecoMode", hint: "settings.ecoModeHint" },
  { tab: "general", label: "settings.winKeyMenu", hint: "settings.winKeyMenuHint" },
  { tab: "general", label: "settings.winKeySearch", hint: "settings.winKeySearchHint" },
  { tab: "general", label: "settings.searchHotkey", hint: "settings.searchHotkeyHint" },
  { tab: "widgets", label: "settings.addWidgets", hint: "settings.addWidgetsDesc" },
  { tab: "general", label: "settings.language" },
  { tab: "general", label: "settings.timeFormat", hint: "settings.timeFormatHint" },
  { tab: "general", label: "settings.supportLabel", hint: "settings.supportHint" },
  { tab: "appearance", label: "settings.glassStyle" },
  { tab: "appearance", label: "settings.surface" },
  { tab: "appearance", label: "settings.frost" },
  { tab: "appearance", label: "settings.radius" },
  { tab: "appearance", label: "settings.intensity" },
  { tab: "appearance", label: "sysmenu.ambiance", hint: "settings.ambianceHintUi" },
  { tab: "appearance", label: "rhythm.title", hint: "rhythm.hint" },
  { tab: "appearance", label: "lyrics.title", hint: "lyrics.hint" },
  { tab: "appearance", label: "island.title", hint: "island.hint" },
  { tab: "appearance", label: "desk.title", hint: "desk.hint" },
  { tab: "appearance", label: "sysmenu.clear", hint: "settings.clearHint" },
  { tab: "appearance", label: "settings.dockHeight" },
  { tab: "appearance", label: "settings.glassTint", hint: "settings.glassTintHint" },
  { tab: "appearance", label: "settings.accent" },
  { tab: "widgets", label: "settings.units" },
  { tab: "widgets", label: "settings.appsScope", hint: "settings.appsScopeHint" },
  { tab: "widgets", label: "settings.appsMax", hint: "settings.appsMaxHint" },
  { tab: "widgets", label: "settings.appVolumeStep", hint: "settings.appVolumeStepHint" },
  { tab: "widgets", label: "settings.appOrder", hint: "settings.appOrderHint" },
  { tab: "modules", label: "recipes.title", hint: "recipes.desc" },
  { tab: "modules", label: "modules.title", hint: "modules.desc" },
  { tab: "widgets", label: "settings.pomodoroMinutes" },
  { tab: "accounts", label: "settings.localCli", hint: "settings.localCliHint" },
  { tab: "integrations", label: "settings.leetcodeUser" },
  { tab: "integrations", label: "settings.githubUser", hint: "settings.githubUserHint" },
  { tab: "integrations", label: "settings.xHandle" },
  { tab: "integrations", label: "settings.youtubeChannel", hint: "settings.youtubeChannelHint" },
  { tab: "integrations", label: "settings.instagramId", hint: "settings.instagramIdHint" },
  { tab: "integrations", label: "settings.tiktokHandle", hint: "settings.tiktokHandleHint" },
  { tab: "integrations", label: "settings.gmailAddress", hint: "settings.gmailAddressHint" },
  { tab: "integrations", label: "settings.endpointUrl" },
  { tab: "integrations", label: "settings.jsonPath" },
  { tab: "integrations", label: "settings.revenueGoal", hint: "settings.revenueGoalHint" },
  { tab: "integrations", label: "settings.deepseekBudget", hint: "settings.deepseekBudgetHint" },
  { tab: "integrations", label: "settings.grokBudget" },
  { tab: "automations", label: "settings.minutesBefore" },
  { tab: "automations", label: "settings.threshold" },
  { tab: "automations", label: "settings.critical" },
  { tab: "automations", label: "settings.horizon" },
  { tab: "automations", label: "settings.milestones", hint: "settings.milestonesHint" },
  { tab: "automations", label: "settings.lookAhead" },
  { tab: "automations", label: "settings.keywords" },
  { tab: "automations", label: "settings.resetHistory", hint: "settings.resetHistoryHint" },
  { tab: "advanced", label: "settings.setupGuide", hint: "settings.setupGuideHint" },
  { tab: "advanced", label: "settings.simulation", hint: "settings.simulationHint" },
  { tab: "advanced", label: "settings.dnd", hint: "settings.dndHint" },
  { tab: "advanced", label: "settings.pollMinutes" },
  { tab: "advanced", label: "settings.storage", hint: "settings.storageHint" },
  { tab: "advanced", label: "settings.glassCapture", hint: "settings.glassCaptureHint" },
  { tab: "advanced", label: "settings.restoreNow", hint: "settings.restoreNowHint" },
  { tab: "advanced", label: "settings.restoreQuit" },
  { tab: "general", label: "report.title", hint: "report.rowHint" },
];
/** Rows shown on Windows only: the search must not offer them elsewhere. */
const WINDOWS_ROWS = ["sysmenu.ambiance", "rhythm.title", "lyrics.title", "settings.visibility", "settings.windowOverlap", "settings.allMonitors", "settings.hideFullscreen", "settings.macosWindowAnimation", "settings.animSpeed", "settings.ecoMode", "settings.winKeyMenu", "settings.winKeySearch", "settings.searchHotkey", "settings.appVolumeStep", "settings.restoreNow"];
const SETTING_INDEX = ALL_SETTINGS.filter((x) => IS_WINDOWS || !WINDOWS_ROWS.includes(x.label));
/** Current language + English, so either finds a setting. */
const both = (t: (k: TranslationKey) => string, key: TranslationKey) => [t(key), TRANSLATIONS.en[key]];

/** Dark obsidian tokens: the canvas stays dark whatever the dock theme is. */
/** Settings switches: the gel variant of the Liquid Glass toggle. */
function Toggle(props: Omit<Parameters<typeof LiquidGlassToggle>[0], "variant">) {
  return <LiquidGlassToggle {...props} variant="gel" />;
}

// ---------------------------------------------------------------- form primitives

/** Bento card: molded glass (24 px radius, thick specular rim, `.lgs-glass`), a glass orb top-right. Rows sit on hairlines. */
function Section(props: { title: string; description?: string; children: ReactNode; span?: 1 | 2; aside?: ReactNode }) {
  return (
    <section
      className="lgs-glass flex min-w-0 flex-col rounded-[24px] p-5"
      style={{ gridColumn: props.span === 1 ? "span 1" : "1 / -1" }}
    >
      <div className="mb-1 flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <h3 className="m-0 text-[13px] font-semibold">{props.title}</h3>
          {props.description && <p className="m-0 mt-0.5 text-[11.5px] lb-muted">{props.description}</p>}
        </div>
        {props.aside ?? <span className="lgs-orb" aria-hidden="true" />}
      </div>
      <div className="flex flex-col gap-1.5">{props.children}</div>
    </section>
  );
}

function Bento({ children }: { children: ReactNode }) {
  return <div className="grid grid-cols-2 gap-3">{children}</div>;
}


function Row(props: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div data-setting={props.label} className="flex items-center gap-4 border-0 border-t border-solid py-2.5 first:border-t-0" style={{ borderColor: "var(--g-hair)" }}>
      <div className="min-w-0 flex-1">
        <div className="text-[12.5px]" style={{ overflowWrap: "anywhere" }}>{props.label}</div>
        {props.hint && <div className="text-[11px] lb-muted" style={{ overflowWrap: "anywhere" }}>{props.hint}</div>}
      </div>
      <div className="flex shrink-0 items-center gap-2">{props.children}</div>
    </div>
  );
}

function Segmented<T extends string>(props: { value: T; options: Array<{ value: T; label: string }>; onChange: (v: T) => void }) {
  return (
    <div className="lgs-seg flex rounded-full p-[3px]" role="radiogroup">
      {props.options.map((o) => {
        const active = props.value === o.value;
        return (
          <button
            key={o.value}
            role="radio"
            aria-checked={active}
            className="lb-focus whitespace-nowrap rounded-full border-none px-3 py-1 text-[12px]"
            style={{ fontWeight: active ? 600 : 450, color: active ? "var(--lb-text)" : "var(--lb-muted)" }}
            onClick={() => props.onChange(o.value)}
          >
            {o.label}
          </button>
        );
      })}
    </div>
  );
}

/** Text/number input that commits on blur or Enter (avoids a settings write per keystroke). */
function CommitInput(props: { value: string | number; onCommit: (v: string) => void; type?: "text" | "number"; width?: number; placeholder?: string }) {
  const [draft, setDraft] = useState(String(props.value));
  useEffect(() => setDraft(String(props.value)), [props.value]);
  const commit = () => draft !== String(props.value) && props.onCommit(draft);
  return (
    <input
      type={props.type ?? "text"}
      value={draft}
      placeholder={props.placeholder}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => e.key === "Enter" && commit()}
      className="lb-focus rounded-lg border-none px-2.5 py-1.5 text-[12px] outline-none"
      style={{ background: "var(--lb-track)", width: props.width ?? 200, color: "var(--lb-text)" }}
    />
  );
}

const update = (mutate: (s: Settings) => Settings) => void patchSettings(mutate);

/**
 * Spatial-style radial dial: a 270° arc with a glowing value stroke, a knob, the live readout in
 * the centre and − / + steppers. Drag the arc, use the arrow keys, or the steppers.
 */
function RadialDial(props: { label: string; value: number; min: number; max: number; step: number; format: (v: number) => string; onChange: (v: number) => void; disabled?: boolean }) {
  const { label, value, min, max, step, format, onChange, disabled } = props;
  const svgRef = useRef<SVGSVGElement | null>(null);
  const SIZE = 156;
  const R = 60;
  const C = SIZE / 2;
  const START = 135;
  const SWEEP = 270;
  const frac = clamp((value - min) / (max - min), 0, 1);
  const polar = (deg: number) => [C + R * Math.cos((deg * Math.PI) / 180), C + R * Math.sin((deg * Math.PI) / 180)];
  const arc = (from: number, to: number) => {
    const [x1, y1] = polar(from);
    const [x2, y2] = polar(to);
    return `M${x1.toFixed(2)} ${y1.toFixed(2)} A${R} ${R} 0 ${to - from > 180 ? 1 : 0} 1 ${x2.toFixed(2)} ${y2.toFixed(2)}`;
  };
  const end = START + SWEEP * frac;
  const [kx, ky] = polar(end);
  const set = (v: number) => {
    const next = clamp(Math.round(v / step) * step, min, max);
    if (next !== value) onChange(Number(next.toFixed(4)));
  };
  const fromPointer = (e: ReactPointerEvent<SVGSVGElement>) => {
    const rect = svgRef.current?.getBoundingClientRect();
    if (!rect) return;
    const angle = (Math.atan2(e.clientY - rect.top - rect.height / 2, e.clientX - rect.left - rect.width / 2) * 180) / Math.PI;
    let rel = (angle - START + 360) % 360;
    // The 90° gap at the bottom snaps to the nearer end.
    if (rel > SWEEP) rel = rel - SWEEP < (360 - SWEEP) / 2 ? SWEEP : 0;
    set(min + (rel / SWEEP) * (max - min));
  };
  const onKey = (e: ReactKeyboardEvent) => {
    const delta = e.key === "ArrowUp" || e.key === "ArrowRight" ? step : e.key === "ArrowDown" || e.key === "ArrowLeft" ? -step : 0;
    if (e.key === "Home") set(min);
    else if (e.key === "End") set(max);
    else if (delta) set(value + delta);
    else return;
    e.preventDefault();
  };
  return (
    <div className="flex flex-col items-center gap-1" style={{ opacity: disabled ? 0.45 : 1 }}>
      <svg
        ref={svgRef}
        width={SIZE}
        height={SIZE - 18}
        viewBox={`0 0 ${SIZE} ${SIZE - 18}`}
        role="slider"
        tabIndex={disabled ? -1 : 0}
        aria-label={label}
        aria-valuemin={min}
        aria-valuemax={max}
        aria-valuenow={value}
        aria-valuetext={format(value)}
        aria-disabled={disabled}
        className="lb-focus cursor-pointer touch-none rounded-full"
        onKeyDown={disabled ? undefined : onKey}
        onPointerDown={(e) => {
          if (disabled) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          fromPointer(e);
        }}
        onPointerMove={(e) => !disabled && e.currentTarget.hasPointerCapture(e.pointerId) && fromPointer(e)}
      >
        <path d={arc(START, START + SWEEP)} fill="none" stroke="var(--g-hair)" strokeWidth={10} strokeLinecap="round" />
        {frac > 0.001 && (
          <path d={arc(START, end)} fill="none" stroke="var(--set-accent)" strokeWidth={10} strokeLinecap="round" style={{ filter: "drop-shadow(0 0 6px color-mix(in oklch, var(--set-accent) 70%, transparent))", transition: "stroke 600ms ease" }} />
        )}
        <circle cx={kx} cy={ky} r={7} fill="#fff" stroke="var(--set-accent)" strokeWidth={2.5} />
        <text x={C} y={C - 2} textAnchor="middle" fontSize={26} fontWeight={650} fill="var(--lb-text)" style={{ fontVariantNumeric: "tabular-nums" }}>
          {format(value)}
        </text>
        <text x={C} y={C + 16} textAnchor="middle" fontSize={10.5} fill="var(--lb-muted)">
          {label}
        </text>
      </svg>
      <div className="flex items-center gap-2">
        {[
          { icon: Minus, delta: -step, aria: `${label} −` },
          { icon: Plus, delta: step, aria: `${label} +` },
        ].map(({ icon: Icon, delta, aria }) => (
          <button
            key={aria}
            className="lgs-btn lb-focus flex h-8 w-8 items-center justify-center rounded-full border-none"
            aria-label={aria}
            disabled={disabled}
            onClick={() => set(value + delta)}
          >
            <Icon size={14} strokeWidth={2.6} />
          </button>
        ))}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- tabs

/** « Distance du bord »: saved on release only, each value moves the dock windows (and a reserved work area). */
function DockOffset({ value }: { value: number }) {
  const { t } = useI18n();
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => draft !== value && update((x) => ({ ...x, dockOffset: draft }));
  return (
    <div data-setting={t("settings.dockOffset")} className="flex flex-col gap-1 border-0 border-t border-solid py-2.5" style={{ borderColor: "var(--g-hair)" }}>
      <div className="flex items-baseline gap-2 text-[12.5px]">
        <span className="flex-1">{t("settings.dockOffset")}</span>
        <span className="text-[12px] font-semibold tabular-nums">{draft} px</span>
      </div>
      <input
        type="range"
        min={0}
        max={48}
        step={1}
        value={draft}
        aria-label={t("settings.dockOffset")}
        aria-valuetext={`${draft} px`}
        onChange={(e) => setDraft(Number(e.target.value))}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
        style={{ accentColor: "var(--set-accent)" }}
      />
      <p className="m-0 text-[11px] lb-muted">{t("settings.dockOffsetHint")}</p>
    </div>
  );
}

/** « Écran » (#9): which screen the single dock lives on. « Follow the cursor » keeps the old behaviour (it moves to
 * the edge the cursor touches); a picked screen pins it there. An unplugged screen falls back to the primary one. */
function ScreenPicker({ s }: { s: Settings }) {
  const { t, lang } = useI18n();
  const [screens, setScreens] = useState<{ name: string; label: string }[]>([]);
  useEffect(() => {
    void Promise.all([availableMonitors(), primaryMonitor()]).then(([all, primary]) => {
      const named = all.filter((m) => m.name);
      // Primary first, then left to right, numbered in that order.
      named.sort((a, b) => Number(b.name === primary?.name) - Number(a.name === primary?.name) || a.position.x - b.position.x);
      setScreens(
        named.map((m, i) => ({
          name: m.name as string,
          label: `${t(m.name === primary?.name ? "settings.screenPrimary" : "settings.screenN", { n: i + 1 })} · ${m.size.width}×${m.size.height}`,
        })),
      );
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps -- labels follow the language only
  }, [lang]);
  if (screens.length < 2) return null;
  const value = s.monitorPinned ? (s.monitor ?? screens[0].name) : "";
  return (
    <Row label={t("settings.screen")} hint={t("settings.screenHint")}>
      <select
        className="lb-focus max-w-[210px] rounded-full border-none px-3 py-1.5 text-[12px]"
        style={{ colorScheme: "light" }}
        aria-label={t("settings.screen")}
        value={value}
        onChange={(e) => {
          const name = e.target.value;
          update((x) => (name ? { ...x, monitor: name, monitorPinned: true } : { ...x, monitorPinned: false }));
        }}
      >
        <option value="">{t("settings.screenFollow")}</option>
        {screens.map((m) => (
          <option key={m.name} value={m.name}>{m.label}</option>
        ))}
      </select>
    </Row>
  );
}

/** Alt+Space search, with a warning when another app (PowerToys Run…) already owns the shortcut. */
function SearchHotkeyRow({ on }: { on: boolean }) {
  const { t } = useI18n();
  const [taken, setTaken] = useState(false);
  // `on` changes once the backend saved the settings, which also (un)registered the hotkey.
  useEffect(() => {
    if (!on) return setTaken(false);
    void ipc.searchHotkeyStatus().then((status) => setTaken(status === "taken")).catch(() => setTaken(false));
  }, [on]);
  return (
    <Row label={t("settings.searchHotkey")} hint={taken ? t("settings.searchHotkeyTaken") : t("settings.searchHotkeyHint")}>
      <Toggle label={t("settings.searchHotkey")} checked={on} onChange={(v) => update((x) => ({ ...x, searchHotkey: v }))} />
    </Row>
  );
}

/** « Use as my lock screen », with its shortcut: Ctrl+Alt+L, unless another program (or a letter on the keyboard) has it. */
function CoverLockRow({ on }: { on: boolean }) {
  const { td } = useI18n();
  const [key, setKey] = useState<"off" | "on" | "taken">("off");
  // As above: the backend has (un)registered the shortcut by the time `on` changes.
  useEffect(() => {
    void ipc.lockHotkeyStatus().then(setKey).catch(() => setKey("off"));
  }, [on]);
  const hint =
    on && key === "on"
      ? td("cover.useHintKey", "Press Ctrl + Alt + L, or choose Lock in the Zima menu or the search bar. A key or click then opens Windows' PIN page.")
      : on && key === "taken"
        ? td("cover.useHintTaken", "Choose Lock in the Zima menu or the search bar. Ctrl + Alt + L is already used by another app or by your keyboard. A key or click then opens Windows' PIN page.")
        : td("cover.useHint", "Lock in the Zima menu or the search bar shows this screen. A key or click then opens Windows' PIN page.");
  return (
    <Row label={td("cover.use", "Use as my lock screen")} hint={hint}>
      <Toggle label={td("cover.use", "Use as my lock screen")} checked={on} onChange={(v) => update((x) => ({ ...x, coverLock: v }))} />
    </Row>
  );
}

/** Screen time: the recording switch, and forgetting what was recorded (a second click confirms). */
function ScreenTimeSection({ on }: { on: boolean }) {
  const { t, td } = useI18n();
  const [step, setStep] = useState<"idle" | "sure" | "done">("idle");
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (step === "idle") return;
    const timer = setTimeout(() => setStep("idle"), 4000);
    return () => clearTimeout(timer);
  }, [step]);
  const clear = () => {
    if (step !== "sure") return setStep("sure");
    setError(null);
    ipc.clearScreenTime().then(() => setStep("done")).catch((e) => {
      setStep("idle");
      setError(errorMessage(e));
    });
  };
  return (
    <Section title={t("widget.screen-time.name")}>
      <Row
        label={td("screenTime.record", "Record screen time")}
        hint={td("screenTime.recordHint", "The apps you use and, in browsers, the site's name (never the full address). Kept on this computer for 60 days and never sent.")}
      >
        <Toggle label={td("screenTime.record", "Record screen time")} checked={on} onChange={(v) => update((x) => ({ ...x, screenTime: v }))} />
      </Row>
      <Row label={td("screenTime.clear", "Delete recorded screen time")} hint={error ?? td("screenTime.clearHint", "Every day recorded so far. This can't be undone.")}>
        <button className={`${step === "sure" ? "lgs-danger" : "lgs-btn"} lb-focus rounded-lg border-none px-2.5 py-1 text-[12px]`} onClick={clear}>
          {step === "sure" ? td("screenTime.clearSure", "Delete it all?") : step === "done" ? td("screenTime.cleared", "Deleted") : td("screenTime.clearButton", "Delete")}
        </button>
      </Row>
    </Section>
  );
}

function GeneralTab({ s }: { s: Settings }) {
  const { t, td, lang } = useI18n();
  const instantScopeOptions: Array<{ value: "exact" | "allowed"; label: string }> = [
    { value: "exact", label: td("instant.scopeExact", "Any app by exact name") },
    { value: "allowed", label: td("instant.scopeAllowed", "Only apps I allow") },
  ];
  const taskbarOptions: Array<{ value: TaskbarMode; label: string }> = [
    { value: "auto_hide", label: t("settings.taskbar.autoHide") },
    { value: "completely_hidden", label: t("settings.taskbar.hidden") },
    { value: "native", label: t("settings.taskbar.keep") },
  ];
  return (
    <Bento>
      <Section title={t("settings.dock")} description={t("settings.dockDesc")}>
        <Row label={t("settings.position")}>
          <Segmented
            value={s.position}
            options={[
              { value: "bottom", label: t("menu.bottom") },
              { value: "top", label: t("menu.top") },
              { value: "left", label: t("menu.left") },
              { value: "right", label: t("menu.right") },
            ]}
            onChange={(position) => void ipc.setDockPosition(position)}
          />
        </Row>
        {(s.position === "bottom" || s.position === "top") && (
          <Row label={t("settings.barStyle")} hint={t("settings.barStyleHint")}>
            <Segmented
              value={s.fullWidth ? "full" : "floating"}
              options={[
                { value: "floating", label: t("settings.barFloating") },
                { value: "full", label: t("settings.barFull") },
              ]}
              onChange={(v) => update((x) => ({ ...x, fullWidth: v === "full" }))}
            />
          </Row>
        )}
        {IS_WINDOWS && (<>
        <Row label={t("settings.visibility")} hint={t("settings.autoHideDockHint")}>
          <Segmented
            value={s.autoHideDock ? "auto" : "always"}
            options={[
              { value: "always", label: t("settings.alwaysVisible") },
              { value: "auto", label: t("settings.autoHideShort") },
            ]}
            // Auto-hide and a reserved band exclude each other: the band would stay empty while the dock is away.
            onChange={(v) => update((x) => ({ ...x, autoHideDock: v === "auto", windowOverlap: v === "auto" ? "float" : x.windowOverlap }))}
          />
        </Row>
        <Row label={t("settings.windowOverlap")} hint={t("settings.windowOverlapHint")}>
          <Segmented
            value={s.windowOverlap === "reserve" && !s.autoHideDock ? "reserve" : "float"}
            options={[
              { value: "float", label: t("settings.overlapFloat") },
              { value: "reserve", label: t("settings.overlapReserve") },
            ]}
            onChange={(v) => update((x) => ({ ...x, windowOverlap: v, autoHideDock: v === "reserve" ? false : x.autoHideDock }))}
          />
        </Row>
        </>)}
        {!(s.fullWidth && (s.position === "bottom" || s.position === "top")) && <DockOffset value={s.dockOffset ?? 10} />}
        {/* One bar only on macOS and Linux for now: there, pick its screen. */}
        {IS_WINDOWS && (
          <Row label={t("settings.allMonitors")} hint={t("settings.allMonitorsHint")}>
            <Toggle label={t("settings.allMonitors")} checked={s.dockAllMonitors ?? true} onChange={(v) => update((x) => ({ ...x, dockAllMonitors: v }))} />
          </Row>
        )}
        {(!IS_WINDOWS || !(s.dockAllMonitors ?? true)) && <ScreenPicker s={s} />}
        {IS_WINDOWS && (s.dockAllMonitors ?? true) && (
          <Row label={t("settings.glassAllMonitors")} hint={t("settings.glassAllMonitorsHint")}>
            <Toggle label={t("settings.glassAllMonitors")} checked={s.glassAllMonitors ?? false} onChange={(v) => update((x) => ({ ...x, glassAllMonitors: v }))} />
          </Row>
        )}
        {IS_WINDOWS && (<>
        <Row label={t("settings.hideFullscreen")} hint={t("settings.hideFullscreenHint")}>
          <Toggle label={t("settings.hideFullscreen")} checked={s.hideOnFullscreen} onChange={(v) => update((x) => ({ ...x, hideOnFullscreen: v }))} />
        </Row>
        {s.hideOnFullscreen && (
          <Row label={t("settings.fullscreenDwell")} hint={t("settings.fullscreenDwellHint")}>
            <Toggle label={t("settings.fullscreenDwell")} checked={s.fullscreenDwellReveal} onChange={(v) => update((x) => ({ ...x, fullscreenDwellReveal: v }))} />
          </Row>
        )}
        <Row label={t("settings.macosWindowAnimation")} hint={t("settings.macosWindowAnimationHint")}>
          <Toggle label={t("settings.macosWindowAnimation")} checked={s.macosWindowAnimation} onChange={(v) => update((x) => ({ ...x, macosWindowAnimation: v }))} />
        </Row>
        <div className="pb-2.5">
          <MotionPresets s={s} withNone />
        </div>
        {s.macosWindowAnimation && s.windowAnimationStyle !== "none" && (
          <Row label={t("settings.animSpeed")} hint={t("settings.animSpeedHint")}>
            <div className="flex items-center gap-2">
              <Segmented
                value={s.windowAnimationSpeed ?? "normal"}
                options={(["fast", "normal", "smooth"] as const).map((v) => ({ value: v, label: t(`anim.speed.${v}`) }))}
                onChange={(v) => update((x) => ({ ...x, windowAnimationSpeed: v }))}
              />
              <button className="lgs-btn lb-focus shrink-0 rounded-full border-none px-3 py-1 text-[12px] font-semibold" onClick={() => void ipc.previewWindowAnimation().catch(() => undefined)}>
                {t("anim.preview")}
              </button>
            </div>
          </Row>
        )}
        </>)}
        <Row label={t("settings.launchAtLogin")}>
          <Toggle label={t("settings.launchAtLogin")} checked={s.launchAtLogin} onChange={(v) => update((x) => ({ ...x, launchAtLogin: v }))} />
        </Row>
        {IS_WINDOWS && (<>
        <Row label={t("settings.ecoMode")} hint={t("settings.ecoModeHint")}>
          <Toggle label={t("settings.ecoMode")} checked={s.ecoMode} onChange={(v) => update((x) => ({ ...x, ecoMode: v }))} />
        </Row>
        <Row label={t("settings.winKeyMenu")} hint={t("settings.winKeyMenuHint")}>
          <Toggle label={t("settings.winKeyMenu")} checked={s.winKeyMenu === true} onChange={(v) => update((x) => ({ ...x, winKeyMenu: v, winKeySearch: v ? false : x.winKeySearch }))} />
        </Row>
        <Row label={t("settings.winKeySearch")} hint={t("settings.winKeySearchHint")}>
          <Toggle label={t("settings.winKeySearch")} checked={s.winKeySearch === true} onChange={(v) => update((x) => ({ ...x, winKeySearch: v, winKeyMenu: v ? false : x.winKeyMenu }))} />
        </Row>
        <SearchHotkeyRow on={s.searchHotkey === true} />
        </>)}
        {IS_WINDOWS && (
          <Row label={td("settings.volumePopup", "Zima volume pop-up")} hint={td("settings.volumePopupHint", "The volume keys show Zima's own pop-up instead of the Windows one.")}>
            <Toggle label={td("settings.volumePopup", "Zima volume pop-up")} checked={s.volumePopup !== false} onChange={(v) => update((x) => ({ ...x, volumePopup: v }))} />
          </Row>
        )}
        <Row
          label={td("instant.title", "Instant open")}
          hint={td("instant.hint", "Type an app's exact name in search and it opens by itself — no Enter. You turn this on, so it's your choice.")}
        >
          <Toggle label={td("instant.title", "Instant open")} checked={s.instantOpen === true} onChange={(v) => update((x) => ({ ...x, instantOpen: v }))} />
        </Row>
        {s.instantOpen === true && (
          <Row label={td("instant.scope", "Which apps")} hint={td("instant.scopeHint", "“Only apps I allow” opens just the apps you tick (right-click an app in search → Allow instant open).")}>
            <Segmented value={s.instantOpenScope ?? "exact"} options={instantScopeOptions} onChange={(v) => update((x) => ({ ...x, instantOpenScope: v }))} />
          </Row>
        )}
      </Section>
      {IS_WINDOWS && (<>
        <Section span={1} title={t("settings.taskbar")} description={t("settings.taskbarDesc")}>
        <div className="pt-1">
          <Segmented value={s.taskbarMode} options={taskbarOptions} onChange={(mode) => void ipc.setTaskbarMode(mode)} />
        </div>
        <p className="m-0 text-[11px] lb-muted">
          {s.taskbarMode === "completely_hidden" ? t("settings.taskbar.hintHidden") : s.taskbarMode === "auto_hide" ? t("settings.taskbar.hintAutoHide") : t("settings.taskbar.hintKeep")}
        </p>
      </Section>
        </>)}
      <Section span={1} title={t("settings.language")} description={t("settings.languageHint")}>
        <div className="pt-1">
          {/* ponytail: native select (7 languages no longer fit a segmented pill); swap for a glass listbox if the OS dropdown clashes. */}
          <select
            className="lb-focus w-full rounded-full border-none px-3 py-1.5 text-[12px]"
            style={{ colorScheme: "light" }}
            aria-label={t("settings.language")}
            value={lang}
            onChange={(e) => update((x) => ({ ...x, language: e.target.value as Language }))}
          >
            {LANGUAGES.map((l) => (
              <option key={l.id} value={l.id} lang={l.id}>{l.label}</option>
            ))}
          </select>
        </div>
        {/* Stacked: the language card is one column wide, a side-by-side row would squeeze the three choices. */}
        <div data-setting={t("settings.timeFormat")} className="mt-2 flex flex-col gap-1.5 border-0 border-t border-solid pt-2.5" style={{ borderColor: "var(--g-hair)" }}>
          <span className="text-[12.5px]">{t("settings.timeFormat")}</span>
          <Segmented
            value={s.timeFormat ?? "auto"}
            options={[
              { value: "auto", label: t("settings.timeAuto") },
              { value: "12h", label: t("settings.time12") },
              { value: "24h", label: t("settings.time24") },
            ]}
            onChange={(v) => update((x) => ({ ...x, timeFormat: v }))}
          />
          <p className="m-0 text-[11px] lb-muted">{t("settings.timeFormatHint")}</p>
        </div>
      </Section>
      {IS_WINDOWS && <ScreenTimeSection on={s.screenTime ?? true} />}
      <Section title={t("settings.support")}>
        <Row label={t("report.title")} hint={t("report.rowHint")}>
          <button className="lgs-btn lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px]" onClick={() => void broadcast("settings:navigate", "report")}>
            <Bug size={12} /> {t("report.open")}
          </button>
        </Row>
      </Section>
    </Bento>
  );
}

/**
 * The Zima wallpaper collection, for the desktop and the lock screen: the user's own picture first, then one series at a
 * time. A picture is downloaded before it is chosen, so a failure leaves the current one chosen and on screen.
 */
function GalleryPicker(props: {
  chosen: Settings["zimaWallpaper"];
  /** What it returns may fail later (putting the user's own picture back): shown here too. */
  onPick: (setting: "" | GallerySetting) => void | Promise<unknown>;
  label: string;
  failed: string;
  testid: string;
  ownLabel: string;
  ownHint: string;
  /** Drawn over each picture (the lock screen's clock). */
  overlay?: ReactNode;
}) {
  const { t } = useI18n();
  const { chosen, onPick } = props;
  const [series, setSeries] = useState(() => GALLERY.find((p) => p.id === galleryId(chosen))?.series ?? GALLERY_SERIES[0]);
  const [loading, setLoading] = useState<string | null>(null);
  /** The last picture clicked: a slow download must not undo a later choice. */
  const wanted = useRef<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const pickOwn = async () => {
    wanted.current = null;
    setLoading(null);
    setError(null);
    try {
      await onPick("");
    } catch (e) {
      if (wanted.current === null) setError(errorMessage(e));
    }
  };
  const pickPicture = async (id: string) => {
    wanted.current = id;
    setLoading(id);
    setError(null);
    try {
      await ipc.galleryFetch(id);
      if (wanted.current === id) await onPick(gallerySetting(id));
    } catch (e) {
      if (wanted.current === id) setError(errorMessage(e));
    } finally {
      if (wanted.current === id) setLoading(null);
    }
  };
  const tile = (id: "" | GallerySetting, label: string, body: ReactNode, choose: () => void) => (
    <button
      key={id || "own"}
      role="radio"
      aria-checked={chosen === id}
      data-testid={`${props.testid}-${galleryId(id) ?? "own"}`}
      className="lb-focus flex w-[118px] flex-col items-center gap-1.5 rounded-xl border-none bg-transparent p-0"
      onClick={choose}
    >
      <span
        className="relative block h-[66px] w-full overflow-hidden rounded-[12px]"
        style={{ outline: chosen === id ? "2px solid var(--set-accent)" : "1px solid var(--g-hair)", outlineOffset: chosen === id ? 3 : 0, transition: "outline-color 200ms" }}
      >
        {body}
      </span>
      <span className="text-[11.5px]" style={{ fontWeight: chosen === id ? 650 : 450, color: chosen === id ? "var(--lb-text)" : "var(--lb-muted)" }}>
        {label}
      </span>
    </button>
  );
  return (
    <>
      <div className="self-start pt-1">
        <Segmented value={series} options={GALLERY_SERIES.map((x) => ({ value: x, label: x }))} onChange={setSeries} />
      </div>
      <div className="flex flex-wrap gap-2.5 py-2" role="radiogroup" aria-label={props.label} aria-busy={loading !== null}>
        {tile(
          "",
          props.ownLabel,
          <span className="grid h-full w-full place-items-center px-2 text-center text-[11px] lb-muted" style={{ background: "color-mix(in oklch, var(--lb-text) 6%, transparent)" }}>
            {props.ownHint}
          </span>,
          () => void pickOwn(),
        )}
        {GALLERY.filter((p) => p.series === series).map((p) =>
          tile(
            gallerySetting(p.id),
            p.name,
            <>
              <img src={`/wallpapers/${p.id}.webp`} alt="" loading="lazy" draggable={false} className="block h-full w-full object-cover" />
              {props.overlay}
              {loading === p.id && (
                <span role="status" className="absolute inset-0 grid place-items-center text-[11px]" style={{ background: "rgb(0 0 0 / 0.55)", color: "#fff" }}>
                  {t("wall.downloading")}
                </span>
              )}
            </>,
            () => void pickPicture(p.id),
          ),
        )}
      </div>
      {error && (
        <div role="alert" className="pb-2 text-[12px]" style={{ color: "var(--lb-amber)" }}>
          {props.failed}. {error}
        </div>
      )}
    </>
  );
}

/** Settings › Appearance › Zima wallpapers: your own picture, or one of the collection. */
function ZimaWallpapers({ s }: { s: Settings }) {
  const { t } = useI18n();
  return (
    <Section title={t("wall.title")} description={t("wall.desc")}>
      <GalleryPicker
        chosen={s.zimaWallpaper ?? ""}
        onPick={(zimaWallpaper) => {
          update((x) => ({ ...x, zimaWallpaper }));
          // Even when « your own » is already ticked: an earlier version could untick Zima's picture and leave it on screen.
          if (!zimaWallpaper) return ipc.restoreWallpaper();
        }}
        label={t("wall.title")}
        failed={t("wall.failed")}
        testid="wall"
        ownLabel={t("wall.own")}
        ownHint={t("wall.ownHint")}
      />
    </Section>
  );
}

/** A clock like Windows' own over a lock screen tile, so the result is recognisable. */
const LOCK_CLOCK = (
  <span className="absolute inset-x-0 top-[10px] flex flex-col items-center leading-none" style={{ color: "#fff", textShadow: "0 1px 3px rgb(0 0 0 / 0.55)" }}>
    <span className="text-[15px] font-semibold">9:41</span>
    <span className="pt-0.5 text-[5px] font-medium">Thursday, December 10</span>
  </span>
);

/** Settings › Appearance › Windows' lock screen: tips off, and (while Zima's lock screen is off) a picture of the collection. */
function LockScreen({ s }: { s: Settings }) {
  const { t, td } = useI18n();
  const chosen = s.lockScreen ?? "";
  /** Zima's lock screen is off: the picture is picked here. */
  const own = !(s.coverLock ?? true);
  return (
    <Section title={td("lock.windows", "Windows' own lock screen")} description={own ? t("lock.desc") : td("lock.follows", "This is what Win+L shows. Windows draws its own clock there and no app can change that, so Zima gives it the same background and greeting as your lock screen above.")}>
      {own && (
        <>
      <GalleryPicker
        chosen={chosen}
        onPick={(lockScreen) => {
          update((x) => ({ ...x, lockScreen }));
          if (!lockScreen) return ipc.restoreLockScreen();
        }}
        label={t("lock.title")}
        failed={t("lock.failed")}
        testid="lock"
        ownLabel={t("lock.own")}
        ownHint={t("lock.ownHint")}
        overlay={LOCK_CLOCK}
      />
      <Row label={t("lock.greeting")} hint={t("lock.greetingHint")}>
        <input
          type="text"
          maxLength={48}
          disabled={!chosen}
          aria-label={t("lock.greeting")}
          placeholder={t("lock.greetingPlaceholder")}
          value={s.lockScreenGreeting ?? ""}
          onChange={(e) => update((x) => ({ ...x, lockScreenGreeting: e.target.value }))}
          className="lb-focus w-[190px] rounded-lg border-none px-2.5 py-1 text-[12px] disabled:opacity-40"
          style={{ background: "var(--g-field, color-mix(in oklch, var(--lb-text) 8%, transparent))", color: "var(--lb-text)" }}
        />
      </Row>
        </>
      )}
      <Row label={t("lock.clean")} hint={t("lock.cleanHint")}>
        <Toggle label={t("lock.clean")} checked={s.lockScreenClean ?? false} onChange={(v) => update((x) => ({ ...x, lockScreenClean: v }))} />
      </Row>
      <Row label={t("lock.more")} hint={t("lock.moreHint")}>
        <button className="lgs-btn lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px]" onClick={() => void ipc.openTarget("ms-settings:lockscreen").catch(() => undefined)}>
          <Lock size={12} /> {t("lock.open")}
        </button>
      </Row>
    </Section>
  );
}

/** The Zima cover screen: a full-screen clock surface Zima fully controls (digital/analog, font, size, glass). */
function CoverSection({ s }: { s: Settings }) {
  const { t, td } = useI18n();
  const clockOpts: Array<{ value: "digital" | "analog"; label: string }> = [
    { value: "digital", label: td("cover.digital", "Digital") },
    { value: "analog", label: td("cover.analog", "Analog") },
  ];
  const sizeOpts: Array<{ value: "s" | "m" | "l" | "xl"; label: string }> = [
    { value: "s", label: "S" },
    { value: "m", label: "M" },
    { value: "l", label: "L" },
    { value: "xl", label: "XL" },
  ];
  const positionOpts: Array<{ value: "top" | "center" | "bottom"; label: string }> = [
    { value: "top", label: t("menu.top") },
    { value: "center", label: td("cover.center", "Center") },
    { value: "bottom", label: t("menu.bottom") },
  ];
  const bgOpts: Array<{ value: "wallpaper" | "theme" | "flow" | "line" | "waves"; label: string }> = [
    { value: "wallpaper", label: td("cover.bgWallpaper", "My wallpaper") },
    { value: "theme", label: td("cover.bgTheme", "Theme") },
    { value: "flow", label: t("wall.flow") },
    { value: "line", label: t("wall.line") },
    { value: "waves", label: t("wall.waves") },
  ];
  const fonts: UiFont[] = ["system", "modern", "rounded", "space", "mono", "classic", "serif"];
  const fontLabel: Record<UiFont, string> = {
    system: t("font.system"),
    modern: td("font.modern", "Modern"),
    rounded: t("font.rounded"),
    space: td("font.space", "Space"),
    mono: td("font.mono", "Mono"),
    classic: t("font.classic"),
    serif: t("font.serif"),
  };
  return (
    <Section title={t("lock.title")} description={td("cover.desc2", "Your lock screen, drawn by Zima: pick the clock, font, size and background. Windows asks for your PIN after it.")}>
      {IS_WINDOWS && (
        <>
          <CoverLockRow on={s.coverLock ?? true} />
          {(s.coverLock ?? true) && (
            <Row label={td("cover.idle", "Lock when I'm away")} hint={td("cover.idleHint", "After this many minutes without mouse or keyboard. Never during a video, a call or a full-screen app.")}>
              <Segmented
                value={String(s.coverIdle ?? 0)}
                options={[{ value: "0", label: td("cover.never", "Never") }, ...["3", "5", "10", "15"].map((m) => ({ value: m, label: `${m} min` }))]}
                onChange={(v) => update((x) => ({ ...x, coverIdle: Number(v) }))}
              />
            </Row>
          )}
        </>
      )}
      <Row label={td("cover.clock", "Clock")}>
        <Segmented value={s.coverClock ?? "digital"} options={clockOpts} onChange={(v) => update((x) => ({ ...x, coverClock: v }))} />
      </Row>
      <Row label={td("cover.size", "Size")}>
        <Segmented value={s.coverClockSize ?? "l"} options={sizeOpts} onChange={(v) => update((x) => ({ ...x, coverClockSize: v }))} />
      </Row>
      <Row label={td("cover.position", "Position")}>
        <Segmented value={s.coverPosition ?? "center"} options={positionOpts} onChange={(v) => update((x) => ({ ...x, coverPosition: v }))} />
      </Row>
      <Row label={td("cover.font", "Font")}>
        <select
          aria-label={td("cover.font", "Font")}
          value={s.coverFont ?? s.uiFont ?? "system"}
          onChange={(e) => update((x) => ({ ...x, coverFont: e.target.value as UiFont }))}
          className="lb-focus rounded-lg border-none px-2 py-1 text-[12px]"
          style={{ background: "var(--g-field, color-mix(in oklch, var(--lb-text) 8%, transparent))", color: "var(--lb-text)" }}
        >
          {fonts.map((f) => (
            <option key={f} value={f}>
              {fontLabel[f]}
            </option>
          ))}
        </select>
      </Row>
      <Row label={td("cover.seconds", "Show seconds")}>
        <Toggle label={td("cover.seconds", "Show seconds")} checked={s.coverSeconds ?? false} onChange={(v) => update((x) => ({ ...x, coverSeconds: v }))} />
      </Row>
      <Row label={td("cover.glass", "Glass card")} hint={td("cover.glassHint", "A frosted panel behind the clock.")}>
        <Toggle label={td("cover.glass", "Glass card")} checked={s.coverGlass ?? true} onChange={(v) => update((x) => ({ ...x, coverGlass: v }))} />
      </Row>
      <Row label={td("cover.background", "Background")}>
        <Segmented value={s.coverBackground ?? "wallpaper"} options={bgOpts} onChange={(v) => update((x) => ({ ...x, coverBackground: v }))} />
      </Row>
      <Row label={t("lock.greeting")} hint={td("cover.greetingHint", "A line shown under the clock.")}>
        <input
          type="text"
          maxLength={48}
          aria-label={t("lock.greeting")}
          placeholder={t("lock.greetingPlaceholder")}
          value={s.coverGreeting ?? ""}
          onChange={(e) => update((x) => ({ ...x, coverGreeting: e.target.value }))}
          className="lb-focus w-[190px] rounded-lg border-none px-2.5 py-1 text-[12px]"
          style={{ background: "var(--g-field, color-mix(in oklch, var(--lb-text) 8%, transparent))", color: "var(--lb-text)" }}
        />
      </Row>
      <Row label={td("cover.nowPlaying", "Now playing")} hint={td("cover.nowPlayingHint", "Title and artist under the clock while music plays.")}>
        <Toggle label={td("cover.nowPlaying", "Now playing")} checked={s.coverNowPlaying ?? false} onChange={(v) => update((x) => ({ ...x, coverNowPlaying: v }))} />
      </Row>
      <Row label={td("cover.weather", "Weather")} hint={td("cover.weatherHint", "Temperature and conditions for your weather city.")}>
        <Toggle label={td("cover.weather", "Weather")} checked={s.coverWeather ?? false} onChange={(v) => update((x) => ({ ...x, coverWeather: v }))} />
      </Row>
      <Row label={td("cover.preview", "Show it now")} hint={td("cover.previewHint", "A preview: it closes on a click or key, without locking.")}>
        <button className="lgs-btn lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px]" onClick={() => void ipc.coverScreen(true).catch(() => undefined)}>
          <Lock size={12} /> {td("cover.show", "Show now")}
        </button>
      </Row>
    </Section>
  );
}

/** Which widgets the current Look keeps on the bar; the others are in its Controls card. */
function BarSection({ s }: { s: Settings }) {
  const i18n = useI18n();
  const { td } = i18n;
  const [layout, setLayout] = useState<LayoutItem[]>([]);
  useEffect(() => {
    void ipc.getLayout().then((l) => setLayout(sanitizeLayout(l)));
    return subscribe("layout:changed", ({ layout: l }) => setLayout(sanitizeLayout(l)));
  }, []);
  const set = barSet(s);
  const ids = [...new Set(layout.map((i) => i.widgetId))].filter((id) => id !== "apps" && !s.disabledModules?.includes(id));
  return (
    <Section title={td("bar.title", "On the bar")} description={td("bar.desc", "Pick what stays on the bar. Everything else waits behind the Controls button. Each Look remembers its own choice.")}>
      <div className="flex flex-wrap gap-2 py-1">
        {ids.map((id) => {
          const def = getWidget(id);
          if (!def) return null;
          const on = set.includes(id);
          return (
            <button
              key={id}
              type="button"
              aria-pressed={on}
              className="lb-focus flex items-center gap-1.5 rounded-full border-none px-3 py-1.5 text-[12px] font-semibold"
              style={{
                background: on ? "color-mix(in srgb, var(--set-accent) 26%, transparent)" : "color-mix(in oklch, var(--lb-text) 6%, transparent)",
                boxShadow: on ? "inset 0 0 0 1px var(--set-accent)" : "inset 0 0 0 1px color-mix(in oklch, var(--lb-text) 10%, transparent)",
                color: "var(--lb-text)",
              }}
              onClick={() => update((x) => withOnBar(x, [id], !on))}
            >
              <def.icon size={13} strokeWidth={2.4} /> {widgetName(def, i18n)}
            </button>
          );
        })}
      </div>
      {(s.position === "bottom" || s.position === "top") && !s.islandTaskbar && (
        <Row label={td("bar.hover", "Show apps only on hover")} hint={td("bar.hoverHint", "The app icons stay hidden until you point at the bar.")}>
          <Toggle label={td("bar.hover", "Show apps only on hover")} checked={s.appsOnHover ?? false} onChange={(v) => update((x) => ({ ...x, appsOnHover: v }))} />
        </Row>
      )}
    </Section>
  );
}

/** Saveable appearance profiles: built-in Zima / Windows-clean looks plus the user's own, one click to switch. */
function LooksSection({ s }: { s: Settings }) {
  const { t, td } = useI18n();
  const [saved, setSaved] = useLocalState<Look[]>("zima.looks", []);
  const [naming, setNaming] = useState(false);
  const [draftName, setDraftName] = useState("");
  const looks = allLooks(saved);

  const saveCurrent = () => {
    const name = draftName.trim().slice(0, 32) || t("looks.untitled");
    const id = newLookId();
    setSaved([...(saved ?? []), { id, name, settings: captureLook(s) }]);
    // The new Look keeps the bar it was saved with, and is the one in use.
    update((cur) => ({ ...cur, look: id, barSets: { ...cur.barSets, [id]: [...barSet(cur)] } }));
    setDraftName("");
    setNaming(false);
  };

  return (
    <Section title={t("looks.title")} description={t("looks.desc")}>
      <div className="flex flex-wrap gap-2 py-1" role="list">
        {looks.map((look) => {
          const active = looksMatch(s, look);
          return (
            <div key={look.id} className="relative" role="listitem">
              <button
                className="lb-focus flex items-center gap-1.5 rounded-full border-none py-1.5 ps-3 pe-3.5 text-[12px] font-semibold"
                aria-pressed={active}
                data-testid={`look-${look.id}`}
                style={{
                  background: active ? "color-mix(in srgb, var(--set-accent) 26%, transparent)" : "color-mix(in oklch, var(--lb-text) 6%, transparent)",
                  boxShadow: active ? "inset 0 0 0 1px var(--set-accent)" : "inset 0 0 0 1px color-mix(in oklch, var(--lb-text) 10%, transparent)",
                  color: "var(--lb-text)",
                }}
                onClick={() => {
                  update((cur) => applyLook(cur, look));
                  // Position moves the dock window (not a plain settings write), so apply it explicitly.
                  if (look.settings.position && look.settings.position !== s.position) {
                    void ipc.setDockPosition(look.settings.position);
                  }
                }}
              >
                {active && <Check size={13} strokeWidth={2.6} />}
                {/* Zima / Windows-clean keep their translated names; newer built-ins fall back to their own name. */}
                {!look.builtin ? look.name : look.id === "builtin.clean" && !IS_WINDOWS ? "Clean" : td(`looks.builtin.${look.id.slice("builtin.".length)}`, look.name)}
              </button>
              {!look.builtin && (
                <button
                  className="lb-focus absolute -end-1.5 -top-1.5 grid h-4 w-4 place-items-center rounded-full border-none"
                  aria-label={t("looks.delete")}
                  title={t("looks.delete")}
                  style={{ background: "var(--lb-menu)", color: "var(--lb-muted)", boxShadow: "inset 0 0 0 1px color-mix(in oklch, var(--lb-text) 14%, transparent)" }}
                  onClick={() => setSaved((saved ?? []).filter((l) => l.id !== look.id))}
                >
                  <X size={10} strokeWidth={3} />
                </button>
              )}
            </div>
          );
        })}
      </div>
      {naming ? (
        <div className="flex items-center gap-2 pt-1">
          <input
            autoFocus
            type="text"
            maxLength={32}
            value={draftName}
            placeholder={t("looks.namePlaceholder")}
            aria-label={t("looks.name")}
            onChange={(e) => setDraftName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") saveCurrent();
              if (e.key === "Escape") setNaming(false);
            }}
            className="lb-focus w-[180px] rounded-lg border-none px-2.5 py-1 text-[12px]"
            style={{ background: "var(--lb-track)", color: "var(--lb-text)" }}
          />
          <button className="lgs-btn lb-focus rounded-lg border-none px-2.5 py-1 text-[12px] font-semibold" onClick={saveCurrent}>
            {t("looks.save")}
          </button>
          <button className="lb-focus rounded-lg border-none bg-transparent px-1.5 py-1 text-[12px] lb-muted" onClick={() => setNaming(false)}>
            {t("sysmenu.cancel")}
          </button>
        </div>
      ) : (
        <Row label={t("looks.saveCurrent")} hint={t("looks.saveCurrentHint")}>
          <button className="lgs-btn lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px] font-semibold" onClick={() => setNaming(true)}>
            <Plus size={12} /> {t("looks.saveCurrent")}
          </button>
        </Row>
      )}
    </Section>
  );
}

function AppearanceTab({ s }: { s: Settings }) {
  const desk = useDeskAvailable();
  const { t, td } = useI18n();
  // The « Your wallpaper » tile and tint drop show the picture's real colours while this tab is open.
  useWallpaperSync(true);
  useWallpaperPalette();
  const glassTheme = THEMES[s.theme]?.usesGlassShader ?? false;
  const frostLevel = Math.round((s.glassFrostLevel ?? DEFAULT_FROST_LEVEL) * 100);
  const frostKey = frostLevel < 34 ? "frost.clear" : frostLevel < 67 ? "frost.balanced" : "frost.frosted";
  const frostName = t(frostKey);
  const activeStyle = activeGlassStyle(s);
  return (
    <Bento>
      <LooksSection s={s} />
      <BarSection s={s} />
      <Section title={t("settings.glassStyle")} description={t("settings.glassStyleHint")}>
        <div className="flex flex-wrap gap-2 py-1" role="radiogroup" aria-label={t("settings.glassStyle")}>
          {GLASS_STYLE_ORDER.map((id) => {
            const style = GLASS_STYLES[id];
            const active = activeStyle === id;
            return (
              <button
                key={id}
                role="radio"
                aria-checked={active}
                data-testid={`glass-style-${id}`}
                className="lb-focus flex items-center gap-2 rounded-full border-none py-1 ps-1 pe-3 text-[12px]"
                style={{
                  background: active ? "color-mix(in srgb, var(--set-accent) 26%, transparent)" : "color-mix(in oklch, var(--lb-text) 6%, transparent)",
                  boxShadow: active ? "inset 0 0 0 1px var(--set-accent)" : "inset 0 0 0 1px color-mix(in oklch, var(--lb-text) 10%, transparent)",
                  color: "var(--lb-text)",
                  fontWeight: active ? 650 : 500,
                }}
                onClick={() => update((x) => ({ ...x, ...style }))}
              >
                <TintDrop colors={GLASS_TINTS[style.glassTint]} size={22} />
                {t(`style.${id}`)}
              </button>
            );
          })}
        </div>
      </Section>
      <Section title={t("settings.glassCard")} description={t(`theme.${s.theme}.desc`)}>
        <div className="flex flex-wrap items-start gap-2 py-2" role="radiogroup" aria-label={t("settings.surface")}>
          {THEME_ORDER.map((id) => {
            const tokens = THEMES[id];
            const active = s.theme === id;
            return (
              <button key={id} role="radio" aria-checked={active} className="lb-focus flex w-[82px] flex-col items-center gap-1.5 rounded-xl border-none bg-transparent p-0" onClick={() => update((x) => ({ ...x, theme: id }))}>
                <span
                  className="block h-11 w-11 rounded-full"
                  style={{
                    background: id === "transparent"
                      ? "repeating-conic-gradient(rgb(255 255 255 / 0.22) 0 25%, transparent 0 50%) 0 0 / 11px 11px"
                      : tokens.usesGlassShader
                      ? `radial-gradient(circle at 32% 28%, rgb(255 255 255 / 0.55), transparent 42%), linear-gradient(${tokens.surface}, ${tokens.surface}), linear-gradient(135deg in oklch, rgb(120 160 255), rgb(255 140 190))`
                      : `radial-gradient(circle at 32% 28%, rgb(255 255 255 / 0.35), transparent 45%), ${tokens.surface}`,
                    border: tokens.border,
                    outline: active ? "2px solid var(--set-accent)" : "2px solid transparent",
                    outlineOffset: 3,
                    transition: "outline-color 200ms",
                  }}
                />
                <span className="line-clamp-2 w-full text-center text-[11px] leading-tight" style={{ fontWeight: active ? 650 : 450, color: active ? "var(--lb-text)" : "var(--lb-muted)" }}>
                  {t(`theme.${id}.name`)}
                </span>
              </button>
            );
          })}
          <button
            role="switch"
            aria-checked={s.barOutline ?? true}
            data-testid="bar-outline"
            className="lb-focus mt-2.5 self-start rounded-full border-none px-3 py-1 text-[12px]"
            style={{
              background: (s.barOutline ?? true) ? "color-mix(in srgb, var(--set-accent) 26%, transparent)" : "color-mix(in oklch, var(--lb-text) 6%, transparent)",
              boxShadow: (s.barOutline ?? true) ? "inset 0 0 0 1px var(--set-accent)" : "inset 0 0 0 1px color-mix(in oklch, var(--lb-text) 10%, transparent)",
              color: "var(--lb-text)",
            }}
            onClick={() => update((x) => ({ ...x, barOutline: !(x.barOutline ?? true) }))}
          >
            {t("settings.barOutline")}
          </button>
        </div>
        <div className="flex flex-col gap-1 border-0 border-t border-solid pt-3" style={{ borderColor: "var(--g-hair)", opacity: glassTheme ? 1 : 0.5 }}>
          <div className="flex items-baseline gap-2 text-[12.5px]">
            <span className="flex-1">{t("settings.frost")}</span>
            <span className="text-[12px] font-semibold tabular-nums">{glassTheme ? `${frostName} · ${formatPercent(frostLevel)}` : t("settings.frostHint")}</span>
          </div>
          <input
            type="range"
            data-testid="frost-slider"
            min={0}
            max={100}
            step={1}
            value={frostLevel}
            disabled={!glassTheme}
            aria-label={t("settings.frost")}
            aria-valuetext={`${frostName}, ${formatPercent(frostLevel)}`}
            onChange={(e) => {
              const glassFrostLevel = Number(e.target.value) / 100;
              update((x) => ({ ...x, glassFrostLevel }));
            }}
            style={{ accentColor: "var(--set-accent)" }}
          />
          <div className="flex justify-between text-[10.5px] lb-muted">
            <span>{t("frost.clear")}</span>
            <span>{t("frost.frosted")}</span>
          </div>
        </div>
      </Section>
      <ZimaWallpapers s={s} />
      {IS_WINDOWS && <CoverSection s={s} />}
      {IS_WINDOWS && <LockScreen s={s} />}
      <Section span={1} title={t("settings.dockRadius")} description={t("settings.dockRadiusHint")}>
        <div className="flex justify-center pt-1">
          <RadialDial label={t("settings.radius")} value={s.dockRadius ?? 22} min={8} max={34} step={1} format={(v) => `${Math.round(v)}px`} onChange={(dockRadius) => update((x) => ({ ...x, dockRadius }))} />
        </div>
      </Section>
      <Section span={1} title={t("settings.refraction")} description={glassTheme ? t("settings.refractionHint") : t("settings.frostHint")}>
        <div className="flex justify-center pt-1">
          <RadialDial
            label={t("settings.intensity")}
            value={Math.round((s.glassRefraction ?? 1) * 100)}
            min={50}
            max={200}
            step={5}
            disabled={!glassTheme}
            format={(v) => formatPercent(v)}
            onChange={(v) => update((x) => ({ ...x, glassRefraction: v / 100 }))}
          />
        </div>
      </Section>
      <Section title={t("settings.surface")} description={t("settings.surfaceDesc")}>
        {/* Music and the cards on the desktop are Windows only, so are their switches. */}
        {IS_WINDOWS && (<>
        <Row label={t("sysmenu.ambiance")} hint={t("settings.ambianceHintUi")}>
          <Toggle label={t("sysmenu.ambiance")} checked={s.musicAmbiance} onChange={(v) => update((x) => ({ ...x, musicAmbiance: v }))} />
        </Row>
        <Row label={t("rhythm.title")} hint={t("rhythm.hint")}>
          <Segmented
            value={s.musicRhythm}
            options={(["off", "pulse", "bounce", "bar"] as const).map((id) => ({ value: id, label: t(`rhythm.${id}`) }))}
            onChange={(musicRhythm) => update((x) => ({ ...x, musicRhythm }))}
          />
        </Row>
        <Row label={t("lyrics.title")} hint={t("lyrics.hint")}>
          <Toggle label={t("lyrics.title")} checked={s.showLyrics} onChange={(v) => update((x) => ({ ...x, showLyrics: v }))} />
        </Row>
        </>)}
        <Row label={t("island.title")} hint={t("island.hint")}>
          <Toggle label={t("island.title")} checked={s.dynamicIsland} onChange={(v) => update((x) => ({ ...x, dynamicIsland: v }))} />
        </Row>
        <Row label={td("island.taskbar", "Island as taskbar")} hint={td("island.taskbarHint", "The taskbar becomes a small island with the time and your music. Point at it and it grows into a card with your music, apps and controls. It stays on screen, even with auto-hide on. Top or bottom only.")}>
          <Toggle label={td("island.taskbar", "Island as taskbar")} checked={s.islandTaskbar ?? false} onChange={(v) => update((x) => ({ ...x, islandTaskbar: v }))} />
        </Row>
        {desk && (
        <Row label={t("desk.title")} hint={t("desk.hint")}>
          <Toggle label={t("desk.title")} checked={s.desktopWidgets} onChange={(v) => update((x) => ({ ...x, desktopWidgets: v }))} />
        </Row>
        )}
        {desk && s.desktopWidgets && (
          <Row label={t("desk.onTop")} hint={t("desk.onTopHint")}>
            <Toggle label={t("desk.onTop")} checked={s.deskOnTop ?? false} onChange={(v) => update((x) => ({ ...x, deskOnTop: v }))} />
          </Row>
        )}
        {desk && (
          <Row label={t("desk.reveal")} hint={t("desk.revealHint")}>
            <Toggle label={t("desk.reveal")} checked={s.deskReveal ?? true} onChange={(v) => update((x) => ({ ...x, deskReveal: v }))} />
          </Row>
        )}
        <Row label={t("sysmenu.clear")} hint={t("settings.clearHint")}>
          <Toggle label={t("sysmenu.clear")} checked={s.clearMode} onChange={(v) => update((x) => ({ ...x, clearMode: v }))} />
        </Row>
        <Row label={t("settings.dockHeight")} hint={`${SIZES[s.size].height}px`}>
          <Segmented value={s.size} options={SIZE_ORDER.map((id) => ({ value: id, label: t(`size.${id}`) }))} onChange={(size) => update((x) => ({ ...x, size }))} />
        </Row>
        <Row label={t("settings.glassTint")} hint={t("settings.glassTintHint")}>
          <div className="flex gap-1.5" role="radiogroup" aria-label={t("settings.glassTint")}>
            {GLASS_TINT_ORDER.map((id) => (
              <button
                key={id}
                role="radio"
                aria-checked={(s.glassTint ?? "clear") === id}
                aria-label={t(`tint.${id}`)}
                title={t(`tint.${id}`)}
                className="lb-focus grid place-items-center rounded-full border-none p-[2px]"
                style={{ background: "transparent", boxShadow: (s.glassTint ?? "clear") === id ? "0 0 0 2px var(--lb-accent)" : undefined }}
                onClick={() => update((x) => ({ ...x, glassTint: id }))}
              >
                <TintDrop colors={GLASS_TINTS[id]} size={22} />
              </button>
            ))}
          </div>
        </Row>
        <Row label={t("settings.accent")} hint={usesWallpaper(s) ? t("settings.accentWallpaper") : undefined}>
          <input type="color" aria-label={t("settings.accent")} value={s.accent} disabled={usesWallpaper(s)} onChange={(e) => update((x) => ({ ...x, accent: e.target.value }))} className="h-7 w-10 cursor-pointer rounded border-none bg-transparent disabled:opacity-40" />
        </Row>
        <Row label={t("settings.iconStyle")} hint={t("settings.iconStyleHint")}>
          <Segmented
            value={s.iconStyle ?? "original"}
            options={[
              { value: "original", label: t("icons.original") },
              { value: "tinted", label: t("icons.tinted") },
            ]}
            onChange={(iconStyle) => update((x) => ({ ...x, iconStyle }))}
          />
        </Row>
        <Row label={t("settings.uiFont")} hint={t("settings.uiFontHint")}>
          <Segmented
            value={s.uiFont ?? "system"}
            options={[
              { value: "system", label: t("font.system") },
              { value: "modern", label: t("font.modern") },
              { value: "rounded", label: t("font.rounded") },
              { value: "space", label: t("font.space") },
              { value: "mono", label: t("font.mono") },
              { value: "classic", label: t("font.classic") },
              { value: "serif", label: t("font.serif") },
            ]}
            onChange={(uiFont) => update((x) => ({ ...x, uiFont }))}
          />
        </Row>
      </Section>
    </Bento>
  );
}

/** The dock's app icons in order, with move buttons (keyboard alternative to dragging them on the dock). */
function AppOrderSection({ s }: { s: Settings }) {
  const { t } = useI18n();
  const [apps, setApps] = useState<AppEntry[]>([]);
  useEffect(() => {
    let alive = true;
    const load = () => void ipc.listApps().then((a) => alive && setApps(a)).catch(() => undefined);
    load();
    const timer = window.setInterval(load, 3000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, []);
  const ordered = orderApps(apps, s.appOrder ?? []);
  const max = s.appsMax ?? 0;
  const move = (from: number, to: number) => update((x) => ({ ...x, appOrder: moveId(ordered.map((a) => a.id), from, to) }));
  const arrow = "lgs-btn lb-focus flex h-7 w-7 items-center justify-center rounded-full border-none disabled:opacity-35";
  return (
    <Section
      title={t("settings.appOrder")}
      description={t("settings.appOrderHint")}
      aside={
        <button className="lgs-btn lb-focus shrink-0 rounded-full border-none px-2.5 py-1 text-[11.5px] font-semibold disabled:opacity-40" disabled={!s.appOrder?.length} onClick={() => update((x) => ({ ...x, appOrder: [] }))}>
          {t("settings.appOrderReset")}
        </button>
      }
    >
      {ordered.length === 0 && <div className="py-2 text-[12px] lb-muted">{t("apps.none")}</div>}
      <ol className="m-0 flex list-none flex-col gap-0.5 p-0">
        {ordered.map((a, i) => (
          <li key={a.id} className="flex items-center gap-2.5 rounded-lg px-1 py-1" style={{ opacity: max > 0 && i >= max ? 0.45 : 1 }}>
            <span className="w-5 shrink-0 text-end text-[11px] tabular-nums lb-muted">{i + 1}</span>
            <AppIcon iconKey={a.iconKey} size={20} />
            <span className="min-w-0 flex-1 truncate text-[12.5px]">{a.name}</span>
            <button className={arrow} disabled={i === 0} aria-label={t("settings.moveUp", { name: a.name })} title={t("settings.moveUp", { name: a.name })} onClick={() => move(i, i - 1)}>
              <ArrowUp size={14} strokeWidth={2.4} />
            </button>
            <button className={arrow} disabled={i === ordered.length - 1} aria-label={t("settings.moveDown", { name: a.name })} title={t("settings.moveDown", { name: a.name })} onClick={() => move(i, i + 1)}>
              <ArrowDown size={14} strokeWidth={2.4} />
            </button>
          </li>
        ))}
      </ol>
    </Section>
  );
}

function WidgetsTab({ s }: { s: Settings }) {
  const { t } = useI18n();
  const p = s.providers;
  const [weatherSearch, setWeatherSearch] = useState(false);
  const [prayerSearch, setPrayerSearch] = useState(false);
  const num = (v: string, fallback: number) => (Number.isFinite(Number(v)) && v.trim() !== "" ? Number(v) : fallback);
  const prayerPlace = s.prayer.source === "mawaqit" ? s.prayer.mosqueName || s.prayer.mosqueSlug : s.prayer.city;
  const methodLabel = PRAYER_METHODS.find((m) => m.id === s.prayer.method)?.label ?? String(s.prayer.method);
  return (
    <Bento>
      <Section title={t("dockApps.title")} description={t("dockApps.hint")}>
        <DockAppsEditor />
      </Section>
      <Section
        title={t("settings.addWidgets")}
        description={t("settings.addWidgetsDesc")}
        aside={
          <button data-testid="settings-add-widgets" className="lgs-primary lb-focus flex shrink-0 items-center gap-1.5 rounded-full border-none px-3.5 py-1.5 text-[12px] font-semibold" onClick={() => void ipc.openWindow("picker").catch(() => undefined)}>
            <LayoutGrid size={13} strokeWidth={2.4} /> {t("menu.addWidgets")}
          </button>
        }
      >
        <Row label={t("settings.appsScope")} hint={t("settings.appsScopeHint")}>
          <Segmented
            value={s.appsScope ?? "all"}
            options={[
              { value: "all", label: t("settings.appsScope.all") },
              { value: "monitor", label: t("settings.appsScope.monitor") },
            ]}
            onChange={(appsScope) => update((x) => ({ ...x, appsScope }))}
          />
        </Row>
        <Row label={t("settings.appsMax")} hint={t("settings.appsMaxHint")}>
          <Segmented
            value={String(s.appsMax ?? 0)}
            options={["0", "4", "6", "8", "10", "12"].map((v) => ({ value: v, label: v === "0" ? t("settings.appsMax.all") : v }))}
            onChange={(v) => update((x) => ({ ...x, appsMax: Number(v) }))}
          />
        </Row>
        {IS_WINDOWS && (
          <Row label={t("settings.appVolumeStep")} hint={t("settings.appVolumeStepHint")}>
            <Segmented
              value={String(s.appVolumeStep ?? 5)}
              options={APP_VOLUME_STEPS.map((v) => ({ value: String(v), label: formatPercent(v) }))}
              onChange={(v) => update((x) => ({ ...x, appVolumeStep: Number(v) }))}
            />
          </Row>
        )}
      </Section>
      <AppOrderSection s={s} />
      <Section
        span={1}
        title={t("settings.weather")}
        description={t("settings.weatherDesc")}
        aside={
          <button className="lgs-btn lb-focus shrink-0 rounded-full border-none px-2.5 py-1 text-[11.5px] font-semibold" style={{ color: "var(--set-accent)" }} onClick={() => setWeatherSearch((v) => !v)}>
            {weatherSearch ? t("common.done") : t("weather.change")}
          </button>
        }
      >
        {weatherSearch ? (
          <CitySearch onDone={() => setWeatherSearch(false)} />
        ) : (
          <>
            <Row label={p.weatherCity || "–"} hint={`${p.weatherLatitude.toFixed(2)}, ${p.weatherLongitude.toFixed(2)}`}>
              <span />
            </Row>
            <Row label={t("settings.units")}>
              <Segmented value={p.weatherFahrenheit ? "f" : "c"} options={[{ value: "c", label: "°C" }, { value: "f", label: "°F" }]} onChange={(v) => update((x) => ({ ...x, providers: { ...x.providers, weatherFahrenheit: v === "f" } }))} />
            </Row>
          </>
        )}
      </Section>
      <Section
        span={1}
        title={t("prayer.name")}
        description={prayerPlace ? `${prayerPlace}${s.prayer.source === "city" ? ` · ${methodLabel}` : " · Mawaqit"}` : t("prayer.setup")}
        aside={
          <button className="lgs-btn lb-focus shrink-0 rounded-full border-none px-2.5 py-1 text-[11.5px] font-semibold" style={{ color: "var(--set-accent)" }} onClick={() => setPrayerSearch((v) => !v)}>
            {prayerSearch ? t("common.done") : t("weather.change")}
          </button>
        }
      >
        {prayerSearch ? <PrayerPlacePicker prefs={s.prayer} onDone={() => setPrayerSearch(false)} /> : <div className="pt-1"><PrayerAlertControls prefs={s.prayer} /></div>}
      </Section>
      <Section title={t("settings.worldClocks")} description={t("settings.worldClocksDesc")}>
        {s.worldClocks.map((c, i) => (
          <Row key={i} label={t("settings.clockN", { n: i + 1 })}>
            <CommitInput width={70} value={c.label} onCommit={(v) => update((x) => ({ ...x, worldClocks: x.worldClocks.map((w, j) => (j === i ? { ...w, label: v.slice(0, 4).toUpperCase() } : w)) }))} />
            <CommitInput width={170} value={c.timeZone} onCommit={(v) => update((x) => ({ ...x, worldClocks: x.worldClocks.map((w, j) => (j === i ? { ...w, timeZone: v.trim() } : w)) }))} />
          </Row>
        ))}
      </Section>
      <Section title={t("settings.pomodoro")}>
        <Row label={t("settings.pomodoroMinutes")}>
          <CommitInput type="number" width={70} value={s.pomodoroFocusMinutes} onCommit={(v) => update((x) => ({ ...x, pomodoroFocusMinutes: Math.max(1, Math.round(num(v, 25))) }))} />
          <CommitInput type="number" width={70} value={s.pomodoroBreakMinutes} onCommit={(v) => update((x) => ({ ...x, pomodoroBreakMinutes: Math.max(1, Math.round(num(v, 5))) }))} />
        </Row>
      </Section>
    </Bento>
  );
}

interface SecretField {
  name: string;
  label: TranslationKey;
  hint?: string;
}

interface AccountSpec {
  id: ProviderId;
  name: string;
  fields: SecretField[];
  note?: TranslationKey;
  /** One-click sign-in through the provider's official CLI. */
  signIn?: AccountStatus["provider"];
}

const AI_ACCOUNTS: AccountSpec[] = [
  {
    id: "claude",
    name: "Claude",
    fields: [
      { name: "claude_session_key", label: "account.claude.session", hint: "sk-ant-sid…" },
      { name: "claude_oauth_token", label: "account.claude.oauth" },
    ],
    note: "account.claude.note",
    signIn: "claude",
  },
  {
    id: "chatgpt",
    name: "ChatGPT",
    fields: [
      { name: "chatgpt_access_token", label: "account.chatgpt.token" },
      { name: "chatgpt_account_id", label: "account.chatgpt.account" },
    ],
    note: "account.chatgpt.note",
    signIn: "chatgpt",
  },
  {
    id: "gemini",
    name: "Gemini",
    fields: [
      { name: "gemini_oauth_token", label: "account.gemini.token" },
      { name: "gemini_project_id", label: "account.gemini.project" },
    ],
    signIn: "gemini",
  },
  { id: "grok", name: "Grok (xAI)", fields: [{ name: "xai_management_key", label: "account.grok.key" }, { name: "xai_team_id", label: "account.grok.team" }] },
  { id: "deepseek", name: "DeepSeek", fields: [{ name: "deepseek_api_key", label: "account.apiKey" }] },
  { id: "glm", name: "GLM (Z.ai)", fields: [{ name: "glm_api_key", label: "account.glm.key" }] },
];

const OTHER_ACCOUNTS: AccountSpec[] = [
  { id: "stripe", name: "Stripe", fields: [{ name: "stripe_api_key", label: "account.stripe.key", hint: "rk_live_…" }] },
  { id: "polar", name: "Polar", fields: [{ name: "polar_access_token", label: "account.polar.token" }] },
  { id: "dodo", name: "Dodo Payments", fields: [{ name: "dodo_api_key", label: "account.apiKey" }] },
  { id: "datafast", name: "DataFast", fields: [{ name: "datafast_api_key", label: "account.datafast.key", hint: "df_…" }] },
  { id: "gmail", name: "Gmail", fields: [{ name: "gmail_oauth_token", label: "account.gmail.oauth" }, { name: "gmail_app_password", label: "account.gmail.appPassword" }] },
  { id: "x", name: "X", fields: [{ name: "x_bearer_token", label: "account.x.token" }] },
  { id: "youtube", name: "YouTube", fields: [{ name: "youtube_api_key", label: "account.youtube.key" }] },
  { id: "instagram", name: "Instagram", fields: [{ name: "instagram_access_token", label: "account.instagram.token" }] },
  { id: "github", name: "GitHub", fields: [{ name: "github_token", label: "account.github.token" }] },
];

const CAPABILITY_LABEL: Record<Capability, TranslationKey> = {
  "clipboard:read": "cap.clipboard",
  "system:audio": "cap.audio",
  "system:display": "cap.display",
  "system:power": "cap.power",
  "system:windows": "cap.windows",
  "system:network": "cap.network",
  "system:devices": "cap.devices",
  "fs:read": "cap.files",
  "fs:appdata": "cap.localData",
  "network:fetch": "cap.internet",
  "account:token": "cap.account",
};

/** A recipe's dock in miniature: one bar per widget, sized by its span (the apps strip in the accent). */
function RecipeStrip({ layout }: { layout: Recipe["layout"] }) {
  const width = (span: string, id: string) => (span === "auto" ? (id === "apps" ? 34 : 8) : span === "1x1" ? 8 : span === "2x1" ? 16 : 24);
  return (
    <span className="flex h-4 shrink-0 items-center gap-[3px] rounded-full px-1" style={{ background: "color-mix(in oklch, var(--lb-text) 6%, transparent)", boxShadow: "inset 0 0 0 1px color-mix(in oklch, var(--lb-text) 10%, transparent)" }} aria-hidden="true">
      {layout.slice(0, 14).map((item, i) => (
        <span key={i} className="h-2 rounded-full" style={{ width: width(item.span, item.widgetId), background: item.widgetId === "apps" ? "var(--set-accent)" : "color-mix(in oklch, var(--lb-text) 34%, transparent)" }} />
      ))}
    </span>
  );
}

/** Settings › Modules: recipes (starter presets, import / export `.zima-recipe.json`) and the module list
 *  (switch a widget module off: it leaves the dock and the picker, its place in the layout is kept). */
function ModulesTab({ s }: { s: Settings }) {
  const i18n = useI18n();
  const { t } = i18n;
  const [pending, setPending] = useState<Recipe | null>(null);
  const [note, setNote] = useState<{ text: string; error?: boolean } | null>(null);
  const [filter, setFilter] = useState("");
  const fileRef = useRef<HTMLInputElement | null>(null);
  const disabled = s.disabledModules ?? [];
  const recipeName = (r: Recipe & { id?: string }) => (r.id ? i18n.td(`recipes.${r.id}.name`, r.name) : r.name || t("recipes.untitled"));

  const importFile = async (file: File) => {
    try {
      setPending(parseRecipe(await file.text(), (id) => getWidget(id)?.sizes));
      setNote(null);
    } catch (e) {
      const code = errorMessage(e);
      setNote({ text: i18n.td(`recipes.error.${code}`, t("recipes.error.format")), error: true });
    }
  };
  const apply = async (recipe: Recipe) => {
    setPending(null);
    try {
      if (recipe.layout.length) await ipc.saveLayout(recipe.layout.map((l) => newInstance(l.widgetId, l.span)));
      await patchSettings((x) => applyRecipeSettings(x, recipe));
      setNote({ text: t("recipes.applied", { name: recipeName(recipe) }) });
    } catch (e) {
      setNote({ text: errorMessage(e), error: true });
    }
  };
  const exportCurrent = async () => {
    try {
      const name = t("recipes.myDock");
      const layout = sanitizeLayout(await ipc.getLayout());
      const path = await ipc.exportRecipe(name, recipeFrom(name, "", s, layout));
      setNote({ text: t("recipes.exported", { path }) });
    } catch (e) {
      setNote({ text: errorMessage(e), error: true });
    }
  };
  const toggleModule = (id: string, on: boolean) =>
    update((x) => {
      const rest = (x.disabledModules ?? []).filter((d) => d !== id);
      return { ...x, disabledModules: on ? rest : [...rest, id] };
    });

  const q = filter.trim();
  const shown = q ? searchWidgets(q, "All", i18n) : WIDGETS;
  return (
    <Bento>
      <Section
        title={t("recipes.title")}
        description={t("recipes.desc")}
        aside={
          <span className="flex shrink-0 gap-1.5">
            <button className="lgs-btn lb-focus flex items-center gap-1.5 rounded-full border-none px-3 py-1 text-[12px] font-semibold" onClick={() => fileRef.current?.click()}>
              <Upload size={12} strokeWidth={2.4} /> {t("recipes.import")}
            </button>
            <button className="lgs-btn lb-focus flex items-center gap-1.5 rounded-full border-none px-3 py-1 text-[12px] font-semibold" onClick={() => void exportCurrent()}>
              <Download size={12} strokeWidth={2.4} /> {t("recipes.export")}
            </button>
          </span>
        }
      >
        <input
          ref={fileRef}
          type="file"
          accept=".json,application/json"
          className="hidden"
          onChange={(e) => {
            const f = e.target.files?.[0];
            e.target.value = "";
            if (f) void importFile(f);
          }}
        />
        {note && (
          <div className="text-[11.5px]" style={{ color: note.error ? "var(--lb-red)" : "var(--lb-muted)", overflowWrap: "anywhere" }} role="status">
            {note.text}
          </div>
        )}
        {pending && (
          <div className="flex items-center gap-3 rounded-[14px] px-3 py-2.5" style={{ background: "color-mix(in srgb, var(--set-accent) 14%, transparent)", boxShadow: "inset 0 0 0 1px color-mix(in srgb, var(--set-accent) 45%, transparent)" }} role="alertdialog" aria-label={t("recipes.confirmTitle", { name: recipeName(pending) })}>
            <RecipeStrip layout={pending.layout} />
            <div className="min-w-0 flex-1">
              <div className="truncate text-[12.5px] font-semibold">{t("recipes.confirmTitle", { name: recipeName(pending) })}</div>
              <div className="text-[11px] lb-muted">{t("recipes.confirmHint")}</div>
            </div>
            <button className="lb-focus border-none bg-transparent px-1 text-[12px] lb-muted" onClick={() => setPending(null)}>
              {t("sysmenu.cancel")}
            </button>
            <button className="lgs-primary lb-focus rounded-full border-none px-3.5 py-1.5 text-[12px] font-semibold" onClick={() => void apply(pending)} autoFocus>
              {t("recipes.apply")}
            </button>
          </div>
        )}
        {STARTER_RECIPES.filter((r) => IS_WINDOWS || r.id !== "win11-strip").map((r) => (
          <div key={r.id} data-setting={recipeName(r)} className="flex items-center gap-3 border-0 border-t border-solid py-2.5 first:border-t-0" style={{ borderColor: "var(--g-hair)" }}>
            <RecipeStrip layout={r.layout} />
            <div className="min-w-0 flex-1">
              <div className="truncate text-[12.5px]">{recipeName(r)}</div>
              <div className="text-[11px] lb-muted">{i18n.td(`recipes.${r.id}.desc`, r.description)}</div>
            </div>
            <button className="lgs-btn lb-focus shrink-0 rounded-full border-none px-3 py-1 text-[12px] font-semibold" style={{ color: "var(--set-accent)" }} onClick={() => setPending(r)}>
              {t("recipes.apply")}
            </button>
          </div>
        ))}
      </Section>

      <Section
        title={t("modules.title")}
        description={t("modules.desc", { on: WIDGETS.length - disabled.length, total: WIDGETS.length })}
        aside={
          <label className="lgs-seg flex h-8 w-[190px] shrink-0 items-center gap-2 rounded-full px-3">
            <Search size={13} className="shrink-0 lb-muted" />
            <input value={filter} onChange={(e) => setFilter(e.target.value)} placeholder={t("modules.filter")} aria-label={t("modules.filter")} className="min-w-0 flex-1 border-none bg-transparent text-[12px] outline-none" style={{ color: "var(--lb-text)" }} />
          </label>
        }
      >
        {CATEGORIES.map((category) => {
          const defs = shown.filter((d) => d.category === category);
          if (defs.length === 0) return null;
          return (
            <div key={category} className="pt-1.5">
              <div className="pb-0.5 text-[10.5px] font-semibold uppercase tracking-[0.06em] lb-faint">{categoryLabel(category, i18n)}</div>
              {defs.map((def) => {
                const Icon = def.icon;
                const on = !disabled.includes(def.id);
                return (
                  <div key={def.id} data-testid={`module-${def.id}`} className="flex items-center gap-3 border-0 border-t border-solid py-2 first:border-t-0" style={{ borderColor: "var(--g-hair)", opacity: on ? 1 : 0.62 }}>
                    <Icon size={16} strokeWidth={2.2} className="shrink-0" style={{ color: on ? "var(--set-accent)" : "var(--lb-muted)" }} />
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[12.5px]">{widgetName(def, i18n)}</div>
                      <div className="flex flex-wrap items-center gap-1 pt-0.5">
                        {(def.capabilities ?? []).length === 0 ? (
                          <span className="text-[10.5px] lb-faint">{t("cap.none")}</span>
                        ) : (
                          (def.capabilities ?? []).map((c) => (
                            <span key={c} className="rounded-full px-1.5 text-[10px] leading-[16px]" style={{ background: "color-mix(in oklch, var(--lb-text) 7%, transparent)", boxShadow: "inset 0 0 0 1px color-mix(in oklch, var(--lb-text) 10%, transparent)", color: "var(--lb-muted)" }}>
                              {t(CAPABILITY_LABEL[c])}
                            </span>
                          ))
                        )}
                      </div>
                    </div>
                    <Toggle label={widgetName(def, i18n)} checked={on} onChange={(v) => toggleModule(def.id, v)} />
                  </div>
                );
              })}
            </div>
          );
        })}
      </Section>
    </Bento>
  );
}

function SecretInput({ field, isSet, onSaved }: { field: SecretField; isSet: boolean; onSaved: (names: string[]) => void }) {
  const { t } = useI18n();
  const [value, setValue] = useState("");
  const [status, setStatus] = useState<"idle" | "saving" | "saved" | "error">("idle");
  const [error, setError] = useState<string | null>(null);
  const save = async (v: string) => {
    setStatus("saving");
    try {
      onSaved(await ipc.setSecret(field.name, v));
      setValue("");
      setStatus("saved");
      window.setTimeout(() => setStatus("idle"), 1500);
    } catch (err) {
      setError(errorMessage(err));
      setStatus("error");
    }
  };
  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-center gap-2">
        <span className="w-[230px] shrink-0 truncate text-[12px] lb-muted" title={t(field.label)}>{t(field.label)}</span>
        <input
          type="password"
          value={value}
          placeholder={isSet ? t("settings.secret.stored") : field.hint ?? t("settings.secret.paste")}
          onChange={(e) => setValue(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && value && void save(value)}
          className="lb-focus min-w-0 flex-1 rounded-lg border-none px-2.5 py-1.5 text-[12px] outline-none"
          style={{ background: "var(--lb-track)" }}
        />
        <button
          className="lgs-primary lb-focus rounded-lg border-none px-2.5 py-1.5 text-[12px] font-semibold"
          style={{ opacity: value ? 1 : 0.5 }}
          disabled={!value || status === "saving"}
          onClick={() => void save(value)}
        >
          {status === "saved" ? <Check size={13} /> : t("common.save")}
        </button>
        {isSet && (
          <button className="lb-icon-btn h-7 w-7" title={t("common.remove")} onClick={() => void save("")}>
            <X size={13} />
          </button>
        )}
      </div>
      {status === "error" && <div className="text-[11px]" style={{ color: "var(--lb-red)" }}>{error}</div>}
    </div>
  );
}

function ProviderBadge({ id }: { id: ProviderId }) {
  const { t } = useI18n();
  const result = useHub((s) => s.providers[id]);
  const [busy, setBusy] = useState(false);
  const status = result?.status ?? "loading";
  const color = status === "ok" ? "var(--lb-green)" : status === "error" ? "var(--lb-amber)" : status === "simulated" ? "var(--lb-purple)" : "var(--lb-faint)";
  const label = status === "loading" ? "…" : t(`settings.status.${status}`);
  return (
    <div className="flex items-center gap-1.5">
      <span className="flex items-center gap-1 text-[11px]" style={{ color }} title={result?.error ?? undefined}>
        {status === "ok" ? <CheckCircle2 size={12} /> : status === "error" ? <AlertTriangle size={12} /> : null}
        {label}
      </span>
      <button
        className="lb-icon-btn h-6 w-6"
        title={t("settings.refreshNow")}
        onClick={() => {
          setBusy(true);
          void ipc.refreshProvider(id).finally(() => setBusy(false));
        }}
      >
        <RefreshCw size={11} className={busy ? "animate-spin" : ""} />
      </button>
    </div>
  );
}

const SIGN_IN_LABEL: Record<AccountStatus["provider"], TranslationKey> = {
  claude: "account.signIn.claude",
  chatgpt: "account.signIn.chatgpt",
  gemini: "account.signIn.gemini",
};

/** « Se connecter avec … »: opens the official CLI sign-in, then shows « Connecté » once the
 *  credentials it writes are picked up (`account:connected`). */
function SignIn({ provider, names }: { provider: AccountStatus["provider"]; names: string[] }) {
  const { t } = useI18n();
  const [status, setStatus] = useState<AccountStatus | null>(null);
  const [waiting, setWaiting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const settings = useSettings();
  const useCli = settings?.providers.useLocalCliCredentials;
  const providerStatus = useHub((s) => s.providers[provider]?.status);

  useEffect(() => {
    let alive = true;
    void ipc.accountStatus(provider).then((st) => alive && setStatus(st)).catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [provider, names, useCli, providerStatus]);

  useEffect(
    () =>
      subscribe("account:connected", (st) => {
        if (st.provider !== provider) return;
        setStatus(st);
        setWaiting(false);
      }),
    [provider],
  );

  const signIn = () => {
    setError(null);
    setWaiting(true);
    ipc.accountLogin(provider).catch((e) => {
      setWaiting(false);
      setError(errorMessage(e));
    });
  };

  const connected = !!status?.connected;
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center gap-2">
        <button
          data-testid={`sign-in-${provider}`}
          className={`${connected ? "lgs-btn" : "lgs-primary"} lb-focus flex items-center gap-1.5 rounded-lg border-none px-3 py-1.5 text-[12px] font-semibold`}
          disabled={waiting}
          onClick={signIn}
        >
          {waiting ? <RefreshCw size={13} className="animate-spin" /> : <LogIn size={13} />}
          {t(SIGN_IN_LABEL[provider])}
        </button>
        {connected && (
          <span data-testid={`connected-${provider}`} className="flex min-w-0 items-center gap-1 text-[12px] font-semibold" style={{ color: "var(--lb-green)" }}>
            <CheckCircle2 size={13} className="shrink-0" />
            <span className="truncate">
              {t("account.connected")}
              <span className="font-normal lb-faint">
                {" · "}
                {status?.detail ? `${status.detail} · ` : ""}
                {status?.source === "manual" ? t("account.viaManual") : t("account.viaCli")}
              </span>
            </span>
          </span>
        )}
      </div>
      <div className="text-[11px] lb-faint">
        {waiting ? t("account.waiting") : t("account.signInHint")}
        {status && !status.cliInstalled && !connected ? ` ${t("account.viaNpx")}` : ""}
      </div>
      {error === "needs-node" ? (
        <div className="flex flex-wrap items-center gap-2 text-[11px]">
          <span>{t("account.needsNode")}</span>
          <button className="lgs-btn lb-focus rounded-lg border-none px-2.5 py-1 text-[11.5px] font-semibold" onClick={() => void ipc.openTarget("https://nodejs.org/en/download")}>
            {t("account.getNode")}
          </button>
        </div>
      ) : (
        error && <div className="text-[11px]" style={{ color: "var(--lb-red)" }}>{error}</div>
      )}
      <div className="mt-1 text-[11px] lb-muted">{t("account.manualFields")}</div>
    </div>
  );
}

function AccountCard({ spec, names, setNames }: { spec: AccountSpec; names: string[]; setNames: (n: string[]) => void }) {
  const { t } = useI18n();
  const error = useHub((s) => s.providers[spec.id]?.error);
  const status = useHub((s) => s.providers[spec.id]?.status);
  return (
    <div className="flex flex-col gap-2 rounded-lg p-3" style={{ background: "var(--lb-card)" }}>
      <div className="flex items-center gap-2">
        <BrandGlyph id={spec.id} size={22} />
        <span className="flex-1 font-semibold">{spec.name}</span>
        <ProviderBadge id={spec.id} />
      </div>
      {spec.signIn && <SignIn provider={spec.signIn} names={names} />}
      {spec.fields.map((f) => (
        <SecretInput key={f.name} field={f} isSet={names.includes(f.name)} onSaved={setNames} />
      ))}
      {status === "error" && error && <div className="text-[11px]" style={{ color: "var(--lb-amber)" }}>{error}</div>}
      {spec.note && <div className="text-[11px] lb-faint">{t(spec.note)}</div>}
    </div>
  );
}

const KIND_LABEL: Record<string, string> = { windows: "Windows", macos: "macOS", linux: "Linux", android: "Android", ios: "iOS" };

/** Zima Link: this device, pairing (code or address), nearby devices and paired ones; files dropped on a paired
 *  device are sent to it. A pairing never expires: it stays until someone removes it here. */
function DevicesTab() {
  const { t, td } = useI18n();
  const [o, setO] = useState<LinkOverview | null>(null);
  const [codes, setCodes] = useState<Record<string, string>>({});
  const [address, setAddress] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [message, setMessage] = useState<{ ok: boolean; text: string } | null>(null);
  const [ringing, setRinging] = useState<string[]>([]);
  const [removing, setRemoving] = useState<string | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const refresh = () => void ipc.linkOverview().then(setO).catch(() => undefined);
  useEffect(() => {
    refresh();
    const timer = window.setInterval(refresh, 4000);
    const off = subscribe("link:event", refresh);
    return () => {
      window.clearInterval(timer);
      off();
    };
  }, []);
  // The code is for this screen only: leaving the tab hides it.
  useEffect(() => () => void ipc.linkHideCode().catch(() => undefined), []);

  const run = async (key: string, job: () => Promise<unknown>, done?: string) => {
    setBusy(key);
    setMessage(null);
    try {
      await job();
      if (done) setMessage({ ok: true, text: done });
    } catch (err) {
      setMessage({ ok: false, text: errorMessage(err) });
    } finally {
      setBusy(null);
      refresh();
    }
  };

  // Files dropped on a paired device's row go to that device.
  const devicesRef = useRef<LinkDevice[]>([]);
  devicesRef.current = o?.devices ?? [];
  useEffect(() => {
    const deviceAt = (x: number, y: number) => {
      const el = document.elementFromPoint(x / window.devicePixelRatio, y / window.devicePixelRatio);
      return el?.closest<HTMLElement>("[data-link-device]")?.dataset.linkDevice ?? null;
    };
    const off = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "over") setDropTarget(deviceAt(payload.position.x, payload.position.y));
      else if (payload.type === "leave") setDropTarget(null);
      else if (payload.type === "drop") {
        setDropTarget(null);
        const id = deviceAt(payload.position.x, payload.position.y);
        const device = devicesRef.current.find((d) => d.id === id);
        if (device && payload.paths.length) void run(`send-${device.id}`, () => ipc.linkSendFiles(device.id, payload.paths), t("link.sent", { name: device.name }));
      }
    });
    return () => void off.then((fn) => fn());
  }, []);

  if (!o) return null;
  if (!o.ready) {
    return (
      <Bento>
        <Section title={t("link.title")} description={o.error && o.error !== "Zima Link is starting" ? t("link.unavailable", { error: o.error }) : t("link.starting")}>
          <span />
        </Section>
      </Bento>
    );
  }
  const unpaired = o.nearby.filter((n) => !n.paired);
  const codeInput = (key: string) => (
    <input
      value={codes[key] ?? ""}
      inputMode="numeric"
      maxLength={6}
      placeholder={t("link.enterCode")}
      onChange={(e) => setCodes((c) => ({ ...c, [key]: e.target.value.replace(/\D/g, "") }))}
      className="lb-focus rounded-lg border-none px-2.5 py-1.5 text-[12px] outline-none"
      style={{ background: "var(--lb-track)", width: 110, color: "var(--lb-text)", letterSpacing: "0.12em" }}
    />
  );
  const pairButton = (key: string, target: string) => (
    <button
      type="button"
      disabled={busy !== null || (codes[key] ?? "").length !== 6 || !target}
      onClick={() => void run(key, () => ipc.linkPair(target, codes[key] ?? ""), t("link.pairedNow"))}
      className="lgs-primary lb-focus rounded-full border-none px-3.5 py-1.5 text-[12px] font-semibold"
    >
      {busy === key ? "…" : t("link.pair")}
    </button>
  );

  return (
    <Bento>
      <div className="flex items-center gap-2 rounded-[14px] px-3 py-2 text-[12px]" style={{ background: "rgba(48,209,88,0.12)", gridColumn: "1 / -1" }}>
        <Lock size={14} className="shrink-0" style={{ color: "var(--lb-green)" }} />
        {t("link.intro")}
      </div>
      {message && (
        <div className="rounded-[14px] px-3 py-2 text-[12px]" style={{ background: message.ok ? "rgba(48,209,88,0.12)" : "rgba(255,69,58,0.14)", gridColumn: "1 / -1" }}>
          {message.text}
        </div>
      )}
      <Section title={t("link.thisDevice")} span={1}>
        <Row label={o.me?.name ?? ""} hint={`${KIND_LABEL[o.me?.kind ?? ""] ?? o.me?.kind} · ${t("link.fingerprint")} ${o.me?.fingerprint}`}>
          <span />
        </Row>
        {o.address && (
          <Row label={t("link.yourAddress")} hint={t("link.yourAddressHint")}>
            <span className="text-[12px] font-semibold" style={{ userSelect: "text" }}>{o.address}</span>
          </Row>
        )}
        <Row label={t("link.inbox")} hint={o.inbox}>
          <button type="button" onClick={() => void ipc.linkOpenInbox().catch(() => undefined)} className="lgs-btn lb-focus rounded-lg border-none px-2.5 py-1 text-[12px]">
            {t("link.openInbox")}
          </button>
        </Row>
      </Section>
      <Section title={t("link.pairTitle")} description={t("link.showCodeHint")} span={1}>
        <div className="flex items-center gap-3 py-2">
          {o.code ? (
            <>
              <span className="text-[28px] font-semibold" style={{ letterSpacing: "0.18em", userSelect: "text" }}>{o.code}</span>
              <button type="button" onClick={() => void ipc.linkHideCode().then(refresh)} className="lgs-btn lb-focus rounded-lg border-none px-2.5 py-1 text-[12px]">
                {t("link.hideCode")}
              </button>
            </>
          ) : (
            <button type="button" onClick={() => void ipc.linkShowCode().then(refresh)} className="lgs-primary lb-focus rounded-full border-none px-3.5 py-1.5 text-[12px] font-semibold">
              {t("link.showCode")}
            </button>
          )}
        </div>
      </Section>
      <Section title={t("link.nearby")} description={unpaired.length ? t("link.nearbyHint") : t("link.nearbyEmpty")}>
        {unpaired.map((n) => (
          <Row key={n.id} label={n.name} hint={KIND_LABEL[n.kind] ?? n.kind}>
            {codeInput(n.id)}
            {pairButton(n.id, n.id)}
          </Row>
        ))}
        <Row label={t("link.byAddress")} hint={t("link.byAddressHint")}>
          <input
            value={address}
            placeholder="192.168.1.20:52000"
            onChange={(e) => setAddress(e.target.value.trim())}
            className="lb-focus rounded-lg border-none px-2.5 py-1.5 text-[12px] outline-none"
            style={{ background: "var(--lb-track)", width: 150, color: "var(--lb-text)" }}
          />
          {codeInput("address")}
          {pairButton("address", address)}
        </Row>
        <p className="px-1 pt-1 text-[11.5px]" style={{ color: "var(--lb-muted)" }}>{t("link.noWifi")}</p>
      </Section>
      <Section title={t("link.paired")} description={o.devices.length ? t("link.dropHint") : t("link.pairedEmpty")}>
        {o.devices.map((d) => {
          const online = o.nearby.some((n) => n.id === d.id);
          return (
            <div
              key={d.id}
              data-link-device={d.id}
              className="rounded-[12px] px-2"
              style={{ outline: dropTarget === d.id ? "2px solid var(--lb-accent, #0a84ff)" : "none" }}
            >
              <Row
                label={d.name}
                hint={[KIND_LABEL[d.kind] ?? d.kind, online ? t("link.online") : null, t("link.joined", { date: new Date(d.joinedAt * 1000).toLocaleDateString() }), `${t("link.fingerprint")} ${d.fingerprint}`].filter(Boolean).join(" · ")}
              >
                {d.features.includes("files") && (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => void pickAndSend(d.id).then((n) => n && setMessage({ ok: true, text: t("link.sent", { name: d.name }) }), (e) => setMessage({ ok: false, text: errorMessage(e) }))}
                    className="lgs-btn lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px]"
                  >
                    <FileUp size={12} />
                    {td("link.sendFiles", "Send files")}
                  </button>
                )}
                {d.features.includes("clipboard") && (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => void run(`clip-${d.id}`, () => ipc.linkSendClipboard(d.id), t("link.sent", { name: d.name }))}
                    className="lgs-btn lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px]"
                  >
                    <ClipboardCopy size={12} />
                    {t("link.sendClipboard")}
                  </button>
                )}
                {d.features.includes("ring") && d.kind === "android" && (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => {
                      const stop = ringing.includes(d.id);
                      setRinging((r) => (stop ? r.filter((x) => x !== d.id) : [...r, d.id]));
                      void run(`ring-${d.id}`, () => ipc.linkRing(d.id, stop), stop ? undefined : t("link.ringing", { name: d.name }));
                    }}
                    className="lgs-btn lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px]"
                  >
                    <BellRing size={12} />
                    {ringing.includes(d.id) ? t("link.ringStop") : t("link.ring")}
                  </button>
                )}
                {d.features.includes("screen-share") && (
                  <button
                    type="button"
                    disabled={busy !== null}
                    onClick={() => void run(`screen-${d.id}`, () => ipc.linkAskScreen(d.id), td("link.screenAsked", "Asked {name}. Allow it on the phone.", { name: d.name }))}
                    className="lgs-btn lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px]"
                  >
                    <MonitorSmartphone size={12} />
                    {td("link.seeScreen", "See screen")}
                  </button>
                )}
                <button
                  type="button"
                  disabled={busy !== null}
                  onClick={() => setRemoving(d.id)}
                  className="lgs-btn lb-focus rounded-lg border-none px-2.5 py-1 text-[12px]"
                >
                  {t("link.remove")}
                </button>
              </Row>
              {removing === d.id && (
                <div role="alert" className="mb-2 flex items-center gap-2 rounded-[12px] px-3 py-2 text-[12px]" style={{ background: "rgba(255,69,58,0.14)" }}>
                  <span className="min-w-0 flex-1">{t("link.removeConfirm", { name: d.name })}</span>
                  <button
                    type="button"
                    onClick={() => {
                      setRemoving(null);
                      void run(`remove-${d.id}`, () => ipc.linkRemove(d.id));
                    }}
                    className="lgs-primary lb-focus rounded-full border-none px-3 py-1 text-[12px] font-semibold"
                  >
                    {t("link.remove")}
                  </button>
                  <button type="button" onClick={() => setRemoving(null)} className="lgs-btn lb-focus rounded-lg border-none px-2.5 py-1 text-[12px]">
                    {td("common.cancel", "Cancel")}
                  </button>
                </div>
              )}
            </div>
          );
        })}
      </Section>
    </Bento>
  );
}

function AccountsTab({ s }: { s: Settings }) {
  const { t, td } = useI18n();
  const [names, setNames] = useState<string[]>([]);
  useEffect(() => void ipc.getSecretNames().then(setNames), []);
  return (
    <Bento>
      <div className="flex items-center gap-2 rounded-[14px] px-3 py-2 text-[12px]" style={{ background: "rgba(48,209,88,0.12)", gridColumn: "1 / -1" }}>
        <Lock size={14} className="shrink-0" style={{ color: "var(--lb-green)" }} />
        {IS_WINDOWS ? t("settings.keysNotice") : td("settings.keysNoticeUnix", "Keys are encrypted, only your user account can read them, and they never leave this computer except to the provider you configure.")}
      </div>
      <Section title={t("settings.aiLimits")}>
        <Row label={t("settings.localCli")} hint={t("settings.localCliHint")}>
          <Toggle label={t("settings.localCli")} checked={s.providers.useLocalCliCredentials} onChange={(v) => update((x) => ({ ...x, providers: { ...x.providers, useLocalCliCredentials: v } }))} />
        </Row>
        {AI_ACCOUNTS.map((a) => (
          <AccountCard key={a.id} spec={a} names={names} setNames={setNames} />
        ))}
      </Section>
      <Section title={t("settings.otherAccounts")}>
        {OTHER_ACCOUNTS.map((a) => (
          <AccountCard key={a.id} spec={a} names={names} setNames={setNames} />
        ))}
      </Section>
    </Bento>
  );
}

function CalendarTab() {
  const { t } = useI18n();
  const [names, setNames] = useState<string[]>([]);
  const [value, setValue] = useState("");
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const result = useHub((s) => s.providers.calendar);
  useEffect(() => void ipc.getSecretNames().then(setNames), []);
  const configured = names.includes("ics_urls");
  const save = async (v: string) => {
    setError(null);
    try {
      setNames(await ipc.setSecret("ics_urls", v));
      setValue("");
      setSaved(true);
      window.setTimeout(() => setSaved(false), 1500);
    } catch (err) {
      setError(errorMessage(err));
    }
  };
  const count = (result?.data as { events?: unknown[] } | null)?.events?.length ?? 0;
  return (
    <Bento>
    <Section
      title={t("settings.ics")}
      description={t("settings.icsDesc")}
    >
      <textarea
        value={value}
        onChange={(e) => setValue(e.target.value)}
        placeholder={configured ? t("settings.icsStored") : "https://calendar.google.com/calendar/ical/…/basic.ics"}
        className="lb-focus lb-thin-scroll h-28 w-full resize-none rounded-lg border-none p-3 text-[12px] outline-none"
        style={{ background: "var(--lb-card)" }}
      />
      <div className="flex items-center gap-2">
        <button className="lgs-primary lb-focus rounded-lg border-none px-3 py-1.5 text-[12px] font-semibold" disabled={!value.trim()} onClick={() => void save(value)}>
          {saved ? t("common.saved") : t("settings.saveFeeds")}
        </button>
        {configured && (
          <button className="lgs-btn lb-focus rounded-lg border-none px-3 py-1.5 text-[12px]" onClick={() => void save("")}>
            {t("settings.removeFeeds")}
          </button>
        )}
        <span className="ms-auto text-[12px] lb-muted">
          {result?.status === "ok" && t("settings.upcomingEvents", { count })}
          {result?.status === "simulated" && t("settings.simulationMode")}
          {result?.status === "error" && <span style={{ color: "var(--lb-amber)" }}>{result.error}</span>}
        </span>
        <ProviderBadge id="calendar" />
      </div>
      {error && <div className="text-[11px]" style={{ color: "var(--lb-red)" }}>{error}</div>}
    </Section>
    </Bento>
  );
}

function IntegrationsTab({ s }: { s: Settings }) {
  const { t } = useI18n();
  const p = s.providers;
  const [names, setNames] = useState<string[]>([]);
  useEffect(() => void ipc.getSecretNames().then(setNames), []);
  const setP = (patch: Partial<Settings["providers"]>) => update((x) => ({ ...x, providers: { ...x.providers, ...patch } }));
  const num = (v: string, fallback: number) => (Number.isFinite(Number(v)) && v.trim() !== "" ? Number(v) : fallback);
  return (
    <Bento>
      <Section title={t("settings.handles")}>
        <Row label={t("settings.leetcodeUser")}><CommitInput value={p.leetcodeUsername} onCommit={(v) => setP({ leetcodeUsername: v.trim() })} /></Row>
        <Row label={t("settings.githubUser")} hint={t("settings.githubUserHint")}><CommitInput value={p.githubUsername} onCommit={(v) => setP({ githubUsername: v.trim() })} /></Row>
        <Row label={t("settings.xHandle")}><CommitInput value={p.xUsername} placeholder="@handle" onCommit={(v) => setP({ xUsername: v.trim() })} /></Row>
        <Row label={t("settings.youtubeChannel")} hint={t("settings.youtubeChannelHint")}><CommitInput value={p.youtubeChannelId} onCommit={(v) => setP({ youtubeChannelId: v.trim() })} /></Row>
        <Row label={t("settings.instagramId")} hint={t("settings.instagramIdHint")}><CommitInput value={p.instagramUserId} onCommit={(v) => setP({ instagramUserId: v.trim() })} /></Row>
        <Row label={t("settings.tiktokHandle")} hint={t("settings.tiktokHandleHint")}><CommitInput value={p.tiktokUsername ?? ""} placeholder="@handle" onCommit={(v) => setP({ tiktokUsername: v.trim() })} /></Row>
        <Row label={t("settings.gmailAddress")} hint={t("settings.gmailAddressHint")}><CommitInput value={p.gmailAddress} onCommit={(v) => setP({ gmailAddress: v.trim() })} /></Row>
      </Section>
      <Section title={t("settings.apiCounter")} description={t("settings.apiCounterDesc")}>
        <Row label={t("settings.endpointUrl")}><CommitInput width={280} value={p.apiCounterUrl} placeholder="https://api.example.com/stats" onCommit={(v) => setP({ apiCounterUrl: v.trim() })} /></Row>
        <Row label={t("settings.jsonPath")}><CommitInput value={p.apiCounterJsonPath} placeholder="data.count" onCommit={(v) => setP({ apiCounterJsonPath: v.trim() })} /></Row>
        <Row label={t("settings.label")}><CommitInput value={p.apiCounterLabel} onCommit={(v) => setP({ apiCounterLabel: v })} /></Row>
        <div className="rounded-lg p-3" style={{ background: "var(--lb-card)" }}>
          <SecretInput field={{ name: "api_counter_token", label: "settings.bearerToken" }} isSet={names.includes("api_counter_token")} onSaved={setNames} />
        </div>
      </Section>
      <Section title={t("settings.goals")}>
        <Row label={t("settings.revenueGoal")} hint={t("settings.revenueGoalHint")}><CommitInput type="number" width={110} value={p.revenueGoal} onCommit={(v) => setP({ revenueGoal: num(v, p.revenueGoal) })} /></Row>
        <Row label={t("settings.deepseekBudget")} hint={t("settings.deepseekBudgetHint")}><CommitInput type="number" width={110} value={p.deepseekBudget} onCommit={(v) => setP({ deepseekBudget: num(v, p.deepseekBudget) })} /></Row>
        <Row label={t("settings.grokBudget")}><CommitInput type="number" width={110} value={p.grokBudget} onCommit={(v) => setP({ grokBudget: num(v, p.grokBudget) })} /></Row>
      </Section>
    </Bento>
  );
}

function TestButton({ rule }: { rule: keyof AutomationSettings }) {
  const { t } = useI18n();
  const [result, setResult] = useState<string | null>(null);
  useEffect(
    () =>
      subscribe("automation:test-result", (r) => {
        if (r.rule === rule) {
          setResult(r.message);
          window.setTimeout(() => setResult(null), 3000);
        }
      }),
    [rule],
  );
  return (
    <div className="flex items-center gap-2">
      {result && <span className="text-[11px] lb-muted">{result}</span>}
      <button className="lgs-btn lb-focus rounded-lg border-none px-2.5 py-1 text-[12px]" onClick={() => void broadcast("automation:test", { rule })}>
        {t("common.test")}
      </button>
    </div>
  );
}

function AutomationsTab({ s }: { s: Settings }) {
  const { t, td } = useI18n();
  const a = s.automations;
  const setA = (patch: Partial<AutomationSettings>) => update((x) => ({ ...x, automations: { ...x.automations, ...patch } }));
  return (
    <Bento>
      <Section title={t("settings.rule1")} description={IS_WINDOWS ? t("settings.rule1Desc") : td("settings.rule1DescUnix", "Shows the meeting when an event is about to start.")}>
        <Row label={t("common.enabled")}>
          <TestButton rule="preMeetingPause" />
          <Toggle label={t("common.enabled")} checked={a.preMeetingPause.enabled} onChange={(v) => setA({ preMeetingPause: { ...a.preMeetingPause, enabled: v } })} />
        </Row>
        <Row label={t("settings.minutesBefore")}>
          <CommitInput type="number" width={70} value={a.preMeetingPause.minutes} onCommit={(v) => setA({ preMeetingPause: { ...a.preMeetingPause, minutes: Math.max(1, Math.min(60, Math.round(Number(v) || 2))) } })} />
        </Row>
      </Section>
      <Section title={t("settings.rule2")} description={t("settings.rule2Desc")}>
        <Row label={t("common.enabled")}>
          <TestButton rule="aiLimitWarning" />
          <Toggle label={t("common.enabled")} checked={a.aiLimitWarning.enabled} onChange={(v) => setA({ aiLimitWarning: { ...a.aiLimitWarning, enabled: v } })} />
        </Row>
        <Row label={t("settings.threshold")} hint={formatPercent(a.aiLimitWarning.thresholdPercent)}>
          <input
            type="range"
            min={50}
            max={99}
            value={a.aiLimitWarning.thresholdPercent}
            onChange={(e) => setA({ aiLimitWarning: { ...a.aiLimitWarning, thresholdPercent: Number(e.target.value) } })}
            style={{ accentColor: "var(--lb-accent)" }}
          />
        </Row>
        <Row label={t("settings.critical")} hint={formatPercent(a.aiLimitWarning.criticalPercent ?? 95)}>
          <input
            type="range"
            min={60}
            max={100}
            value={a.aiLimitWarning.criticalPercent ?? 95}
            onChange={(e) => setA({ aiLimitWarning: { ...a.aiLimitWarning, criticalPercent: Math.max(Number(e.target.value), a.aiLimitWarning.thresholdPercent + 1) } })}
            style={{ accentColor: "var(--lb-red)" }}
          />
        </Row>
        <Row label={t("settings.horizon")}>
          <CommitInput type="number" width={70} value={a.aiLimitWarning.horizonHours} onCommit={(v) => setA({ aiLimitWarning: { ...a.aiLimitWarning, horizonHours: Math.max(1, Number(v) || 24) } })} />
        </Row>
      </Section>
      <Section title={t("settings.rule3")} description={t("settings.rule3Desc")}>
        <Row label={t("common.enabled")}>
          <TestButton rule="revenueMilestone" />
          <Toggle label={t("common.enabled")} checked={a.revenueMilestone.enabled} onChange={(v) => setA({ revenueMilestone: { ...a.revenueMilestone, enabled: v } })} />
        </Row>
        <Row label={t("settings.milestones")} hint={t("settings.milestonesHint")}>
          <CommitInput
            width={240}
            value={a.revenueMilestone.milestones.join(", ")}
            onCommit={(v) =>
              setA({
                revenueMilestone: {
                  ...a.revenueMilestone,
                  milestones: v
                    .split(",")
                    .map((x) => Number(x.replace(/[^0-9.]/g, "")))
                    .filter((n) => Number.isFinite(n) && n > 0)
                    .sort((x, y) => x - y),
                },
              })
            }
          />
        </Row>
      </Section>
      <Section title={t("settings.rule4")} description={t("settings.rule4Desc")}>
        <Row label={t("common.enabled")}>
          <TestButton rule="renewalReminder" />
          <Toggle label={t("common.enabled")} checked={a.renewalReminder.enabled} onChange={(v) => setA({ renewalReminder: { ...a.renewalReminder, enabled: v } })} />
        </Row>
        <Row label={t("settings.lookAhead")}>
          <CommitInput type="number" width={70} value={a.renewalReminder.hours} onCommit={(v) => setA({ renewalReminder: { ...a.renewalReminder, hours: Math.max(1, Number(v) || 24) } })} />
        </Row>
        <Row label={t("settings.keywords")}>
          <CommitInput
            width={240}
            value={a.renewalReminder.keywords.join(", ")}
            onCommit={(v) => setA({ renewalReminder: { ...a.renewalReminder, keywords: v.split(",").map((k) => k.trim()).filter(Boolean) } })}
          />
        </Row>
      </Section>
      <Section title={t("settings.resetHistory")}>
      <Row label={t("settings.resetHistory")} hint={t("settings.resetHistoryHint")}>
        <button className="lgs-btn lb-focus rounded-lg border-none px-2.5 py-1 text-[12px]" onClick={() => void broadcast("automation:reset", null)}>
          {t("common.reset")}
        </button>
      </Row>
      </Section>
    </Bento>
  );
}

/** « CSS personnalisé » (#15): power users restyle the docks (gaps, padding, fonts, a widget by its
 * `[data-instance]`). Saved when the field loses focus; the backend caps it at 32 KB. */
function CustomCss({ value }: { value: string }) {
  const { t } = useI18n();
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => draft !== value && update((x) => ({ ...x, customCss: draft }));
  return (
    <Section title={t("settings.customCss")} description={t("settings.customCssHint")}>
      <textarea
        data-setting={t("settings.customCss")}
        value={draft}
        maxLength={32 * 1024}
        spellCheck={false}
        rows={6}
        placeholder={".lb-pill { --lb-gap: 12px; }"}
        aria-label={t("settings.customCss")}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        className="lb-focus mt-1 w-full resize-y rounded-lg border-none px-2.5 py-2 font-mono text-[11.5px] outline-none"
        style={{ background: "var(--lb-track)", color: "var(--lb-text)" }}
      />
    </Section>
  );
}

const DOWNLOAD_URL = "https://github.com/zimaofficial-web/zima-downloads#readme";
const ISSUES_URL = "https://github.com/zimaofficial-web/zima-downloads/issues/new";
/** GitHub refuses an issue body over 65 536 characters. */
const ISSUE_BODY_MAX = 60_000;

/** The issue body: the user's text + the redacted snapshot. Headings stay English for the maintainer. */
function reportMarkdown(what: string, steps: string, snapshot: Record<string, unknown>): string {
  const pretty = JSON.stringify(snapshot, null, 2);
  const head = ["### What happened", what.trim() || "_(not filled in)_", "", "### Steps to reproduce", steps.trim() || "_(not filled in)_", ""];
  const tail = (json: string) => ["<details><summary>System & Zima State Snapshot</summary>", "", "```json", json, "```", "", "</details>"];
  const full = [...head, ...tail(pretty)].join("\n");
  return full.length <= ISSUE_BODY_MAX ? full : [...head, ...tail(JSON.stringify(snapshot))].join("\n");
}

type Activity = { at?: string; what?: string; times?: number };

/** « Steps to reproduce » pre-filled from the activity trail (auto-hide flapping and opening this report left out). */
function stepsFrom(snapshot: Record<string, unknown>): string {
  const trail = Array.isArray(snapshot.recentActivity) ? (snapshot.recentActivity as Activity[]) : [];
  let list = trail.filter((a) => !a.what?.startsWith("auto-hide"));
  const end = list.map((a) => a.what).lastIndexOf("menu report");
  if (end >= 0) list = list.slice(0, end > 0 && list[end - 1].what?.startsWith("right-clicked") ? end - 1 : end);
  return list
    .slice(-12)
    .map((a, i) => `${i + 1}. ${a.at ?? ""} ${a.what ?? ""}${(a.times ?? 1) > 1 ? ` (x${a.times})` : ""}`)
    .join("\n");
}

/** One request at a time: a second one (React's dev double mount) took a fresh snapshot with Settings in front over the hotkey's. */
let snapshotRequest: Promise<Record<string, unknown>> | null = null;
const requestSnapshot = () =>
  (snapshotRequest ??= ipc.bugReportSnapshot().finally(() => {
    snapshotRequest = null;
  }));

function BugReportTab() {
  const { t, td } = useI18n();
  const [snapshot, setSnapshot] = useState<Record<string, unknown> | null>(null);
  const [loadError, setLoadError] = useState("");
  const [what, setWhat] = useState("");
  const [steps, setSteps] = useState("");
  const [status, setStatus] = useState<{ text: string; failed: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const load = () =>
      void requestSnapshot()
        .then((s) => {
          setSnapshot(s);
          setSteps((typed) => typed || stepsFrom(s));
          setLoadError("");
        })
        .catch((e) => setLoadError(errorMessage(e)));
    load();
    // Ctrl+Alt+Shift+B with Settings already open: show the snapshot it just took.
    return subscribe("settings:navigate", (tab) => tab === "report" && load());
  }, []);
  const field = "lb-focus mt-1 w-full resize-y rounded-lg border-none px-2.5 py-2 text-[12px] outline-none";
  const fieldStyle = { background: "var(--lb-track)", color: "var(--lb-text)" };

  const copyAndOpen = async () => {
    if (!snapshot) return;
    setBusy(true);
    try {
      await navigator.clipboard.writeText(reportMarkdown(what, steps, snapshot));
      const title = what.trim().split("\n")[0].slice(0, 80) || "Bug report";
      await ipc.openTarget(`${ISSUES_URL}?title=${encodeURIComponent(`[Bug] ${title}`)}`);
      setStatus({ text: t("report.copied"), failed: false });
    } catch (e) {
      setStatus({ text: t("report.failed", { error: errorMessage(e) }), failed: true });
    } finally {
      setBusy(false);
    }
  };
  const save = async () => {
    if (!snapshot) return;
    setBusy(true);
    try {
      const path = await ipc.saveBugReport(reportMarkdown(what, steps, snapshot));
      setStatus({ text: t("report.saved", { path }), failed: false });
    } catch (e) {
      setStatus({ text: t("report.failed", { error: errorMessage(e) }), failed: true });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Bento>
      <Section title={t("report.title")} description={IS_WINDOWS ? t("report.desc") : td("report.descUnix", "Describe the problem. Zima adds a redacted snapshot of your setup.")}>
        <label className="mt-1 text-[12px]">
          {t("report.what")}
          <textarea value={what} rows={4} maxLength={8000} placeholder={t("report.whatPlaceholder")} onChange={(e) => setWhat(e.target.value)} className={field} style={fieldStyle} />
        </label>
        <label className="mt-1 text-[12px]">
          {t("report.steps")}
          <textarea value={steps} rows={6} maxLength={8000} placeholder={t("report.stepsPlaceholder")} onChange={(e) => setSteps(e.target.value)} className={field} style={fieldStyle} />
        </label>
        <p className="m-0 text-[11px] lb-muted">{t("report.stepsAuto")}</p>
        <p className="m-0 mt-1 flex items-start gap-1.5 text-[11px] lb-muted">
          <Lock size={12} className="mt-px shrink-0" aria-hidden="true" />
          {t("report.privacy")}
        </p>
        <div className="mt-2 flex flex-wrap items-center gap-3">
          <button className="lgs-primary lb-focus flex items-center gap-1.5 rounded-full border-none px-3.5 py-1.5 text-[12px] font-semibold" disabled={!snapshot || busy} onClick={() => void copyAndOpen()}>
            <ClipboardCopy size={13} /> {t("report.copyOpen")}
          </button>
          <button className="lb-focus cursor-pointer border-none bg-transparent p-0 text-[12px] underline underline-offset-2" style={{ color: "var(--lb-text)" }} disabled={!snapshot || busy} onClick={() => void save()}>
            {t("report.save")}
          </button>
        </div>
        {status && (
          <p role="status" className="m-0 mt-1 text-[11.5px]" style={{ color: status.failed ? "#f87171" : undefined, overflowWrap: "anywhere" }}>
            {status.text}
          </p>
        )}
      </Section>
      <Section title={t("report.snapshot")} description={t("report.snapshotHint")}>
        {loadError ? (
          <p role="alert" className="m-0 text-[11.5px]">{t("report.failed", { error: loadError })}</p>
        ) : !snapshot ? (
          <p className="m-0 text-[11.5px] lb-muted">{t("common.loading")}</p>
        ) : (
          <details>
            <summary className="lb-focus cursor-pointer text-[12px]">{t("report.preview")}</summary>
            <pre dir="ltr" className="lb-thin-scroll m-0 mt-2 max-h-[320px] overflow-auto rounded-lg p-2.5 font-mono text-[10.5px] leading-snug" style={{ background: "var(--lb-track)" }}>
              {JSON.stringify(snapshot, null, 2)}
            </pre>
          </details>
        )}
      </Section>
    </Bento>
  );
}

function AdvancedTab({ s }: { s: Settings }) {
  const { t } = useI18n();
  const [glass, setGlass] = useState("");
  useEffect(() => {
    const load = () => void ipc.getGlassStatus().then(setGlass);
    load();
    const t = window.setInterval(load, 2000);
    return () => window.clearInterval(t);
  }, []);
  return (
    <Bento>
      <Section title={t("settings.testing")}>
        <Row label={t("settings.setupGuide")} hint={t("settings.setupGuideHint")}>
          <button
            className="lgs-btn lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px]"
            onClick={() => void ipc.openWindow("setup").then(() => ipc.closeWindow("settings")).catch(() => undefined)}
          >
            <RefreshCw size={12} /> {t("settings.replaySetup")}
          </button>
        </Row>
        <Row label={t("settings.simulation")} hint={t("settings.simulationHint")}>
          <Toggle label={t("settings.simulation")} checked={s.simulation} onChange={(v) => update((x) => ({ ...x, simulation: v }))} />
        </Row>
        <Row label={t("settings.dnd")} hint={t("settings.dndHint")}>
          <Toggle label={t("settings.dnd")} checked={s.doNotDisturb} onChange={(v) => update((x) => ({ ...x, doNotDisturb: v }))} />
        </Row>
      </Section>
      <Section title={t("settings.data")}>
        <Row label={t("settings.pollMinutes")}>
          <CommitInput type="number" width={70} value={s.providers.pollMinutes} onCommit={(v) => update((x) => ({ ...x, providers: { ...x.providers, pollMinutes: Math.max(1, Math.min(120, Math.round(Number(v) || 5))) } }))} />
        </Row>
        <Row label={t("settings.storage")} hint={t("settings.storageHint")}>
          <span className="text-[11.5px] lb-muted">{IS_WINDOWS ? "%APPDATA%\\zima\\zima.db" : /mac/i.test(navigator.userAgent) ? "~/Library/Application Support/zima/zima.db" : "~/.local/share/zima/zima.db"}</span>
        </Row>
        <Row label={t("settings.glassCapture")} hint={t("settings.glassCaptureHint")}>
          <span className="max-w-[260px] truncate text-[11.5px] lb-muted" title={glass}>{glass || "–"}</span>
        </Row>
      </Section>
      <CustomCss value={s.customCss ?? ""} />
      <Section title={t("settings.safety")}>
        {IS_WINDOWS && (<>
        <Row label={t("settings.restoreNow")} hint={t("settings.restoreNowHint")}>
          <button className="lgs-btn lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px]" onClick={() => void ipc.setTaskbarMode("native")}>
            <Monitor size={12} /> {t("common.restore")}
          </button>
        </Row>
        </>)}
        <Row label={IS_WINDOWS ? t("settings.restoreQuit") : t("common.quit")}>
          <button className="lgs-danger lb-focus flex items-center gap-1 rounded-lg border-none px-2.5 py-1 text-[12px] font-semibold" onClick={() => void ipc.restoreTaskbarAndQuit()}>
            <Power size={12} /> {t("common.quit")}
          </button>
        </Row>
      </Section>
    </Bento>
  );
}

/** Case- and accent-insensitive ("apparence" finds "Apparence", "meteo" finds "Météo"). */
const APPEARANCE_DEFAULTS: Partial<Settings> = {
  theme: "beige",
  size: "medium",
  accent: "#0A84FF",
  glassFrostLevel: DEFAULT_FROST_LEVEL,
  clearMode: false,
  musicAmbiance: false,
  musicRhythm: "pulse",
  showLyrics: false,
  dynamicIsland: false,
  islandTaskbar: false,
  appsOnHover: false,
  barSets: {},
  volumePopup: true,
  coverClock: "digital",
  coverClockSize: "l",
  coverFont: "system",
  coverSeconds: false,
  coverGlass: true,
  coverBackground: "wallpaper",
  coverLock: true,
  coverIdle: 0,
  coverGreeting: "",
  coverNowPlaying: false,
  coverWeather: false,
  coverPosition: "center",
  instantOpen: false,
  instantOpenScope: "exact",
  instantOpenApps: [],
  desktopWidgets: false,
  deskOnTop: false,
  deskReveal: true,
  iconStyle: "original",
  uiFont: "system",
  glassBulge: true,
  captureVisible: false,
  barOutline: true,
  dockRadius: 22,
  glassRefraction: 1,
  // Clearing these puts the user's own desktop and lock pictures back (the sync hooks call the restore paths
  // when the design goes empty), so Reset appearance also removes any Zima wallpaper it set.
  zimaWallpaper: "",
  liveWallpaper: false,
  lockScreen: "",
  lockScreenGreeting: "",
};

/** Small counters on nav items: connected accounts, upcoming events, active automations. */
function useNavBadges(s: Settings | null): Partial<Record<Tab, string>> {
  const providers = useHub((h) => h.providers);
  if (!s) return {};
  const live = (id: ProviderId) => ["ok", "simulated"].includes(providers[id]?.status ?? "");
  const accounts = AI_PROVIDERS.filter(live).length;
  const events = (providers.calendar?.data as { events?: unknown[] } | null | undefined)?.events?.length ?? 0;
  const rules = Object.values(s.automations).filter((r) => (r as { enabled?: boolean }).enabled).length;
  return {
    accounts: accounts ? String(accounts) : undefined,
    calendar: events ? String(events) : undefined,
    automations: `${rules}/${Object.keys(s.automations).length}`,
  };
}

export function SettingsModal() {
  const settings = useSettings();
  const i18n = useI18n();
  const { t, td } = i18n;
  // The window is created on demand; the tab to open arrives in its URL.
  const [tab, setTab] = useState<Tab>(() => {
    const requested = new URLSearchParams(window.location.search).get("tab");
    return TABS.some((x) => x.id === requested) ? (requested as Tab) : "general";
  });
  const [query, setQuery] = useState("");
  /** Label of the setting a search result jumped to: scrolled into view and flashed once rendered. */
  const [focusSetting, setFocusSetting] = useState<string | null>(null);
  const [version, setVersion] = useState("");
  /** A newer version the automatic check found: the badge offers it, the update button installs it. */
  const [available, setAvailable] = useState<string | null>(null);
  /** « Check for updates »: running, or what it found (shown in place of the version for a few seconds). */
  const [updateCheck, setUpdateCheck] = useState<{ checking: true } | { checking: false; text: string; failed: boolean; installing: boolean } | null>(null);
  const [saving, setSaving] = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);
  const searchRef = useRef<HTMLInputElement | null>(null);
  const ambient = useAmbientColors(settings?.musicAmbiance ?? false);
  // Dark clear glass over the live desktop behind the window (tokens: `.lgs` in index.css). White text
  // everywhere: PanelBackdrop smokes the glass more over bright desktops (`--g-dim` / `--g-veil`).
  const [backdrop, setBackdrop] = useState<BackdropState>("pending");
  const badges = useNavBadges(settings);

  useEffect(() => {
    void getVersion().then(setVersion).catch(() => undefined);
    void ipc.updateAvailable().then(setAvailable).catch(() => undefined);
    const offUpdate = subscribe("update:available", setAvailable);
    const off = subscribe("settings:navigate", (t) => {
      if (TABS.some((x) => x.id === t)) setTab(t as Tab);
    });
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") void ipc.closeWindow("settings");
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      offUpdate();
      off();
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  // A search result was picked: once its tab has rendered, bring the row into view and flash it.
  useEffect(() => {
    if (!focusSetting) return;
    const frame = window.requestAnimationFrame(() => {
      const row = document.querySelector<HTMLElement>(`[data-setting="${CSS.escape(focusSetting)}"]`);
      if (row) {
        row.scrollIntoView({ block: "center", behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
        row.classList.remove("lgs-flash");
        void row.offsetWidth; // restart the animation when the same row is picked twice
        row.classList.add("lgs-flash");
      }
      setFocusSetting(null);
    });
    return () => window.cancelAnimationFrame(frame);
  }, [focusSetting, tab]);

  // Every change is written by the backend before it echoes the new document back.
  useEffect(() => {
    if (!settings) return;
    setSaving(true);
    const timer = window.setTimeout(() => setSaving(false), 500);
    return () => window.clearTimeout(timer);
  }, [settings]);

  // An answer stays a few seconds; « Installing… » stays until the installer closes Zima.
  useEffect(() => {
    if (!updateCheck || updateCheck.checking || updateCheck.installing) return;
    const timer = window.setTimeout(() => setUpdateCheck(null), 5000);
    return () => window.clearTimeout(timer);
  }, [updateCheck]);
  const checkUpdate = () => {
    if (updateCheck?.checking) return;
    setUpdateCheck({ checking: true });
    ipc
      .checkForUpdate()
      .then((next) => {
        // Only Windows installs by itself: elsewhere the download page opens.
        if (next && !IS_WINDOWS) void ipc.openTarget(DOWNLOAD_URL).catch(() => undefined);
        const news = IS_WINDOWS ? t("update.installing", { version: next ?? "" }) : td("update.onPage", "Zima {version} is on the download page", { version: next ?? "" });
        setUpdateCheck({ checking: false, failed: false, installing: next !== null && IS_WINDOWS, text: next ? news : t("update.upToDate") });
      })
      .catch((e) => setUpdateCheck({ checking: false, failed: true, installing: false, text: `${t("update.failed")}: ${errorMessage(e)}` }));
  };

  useEffect(() => {
    if (!confirmReset) return;
    const timer = window.setTimeout(() => setConfirmReset(false), 3500);
    return () => window.clearTimeout(timer);
  }, [confirmReset]);

  const q = query.trim();
  // Tabs match on their own name or on any setting they hold.
  const tabTexts = (id: Tab, label: TranslationKey, group: TranslationKey) => [
    ...both(t, label),
    ...both(t, group),
    ...SETTING_INDEX.filter((x) => x.tab === id).flatMap((x) => both(t, x.label)),
  ];
  const nav = NAV.map((g) => ({ ...g, items: q ? smartFilter(g.items, q, (i) => tabTexts(i.id, i.label, g.group)) : g.items })).filter((g) => g.items.length > 0);
  const settingHits = q ? smartFilter(SETTING_INDEX, q, (x) => [...both(t, x.label), ...(x.hint ? both(t, x.hint) : [])]).slice(0, 8) : [];
  const widgetHits = q ? searchWidgets(q, "All", i18n).slice(0, 5) : [];
  const jumpTo = (hit: (typeof SETTING_INDEX)[number]) => {
    setTab(hit.tab);
    setFocusSetting(t(hit.label));
  };
  const current = TABS.find((x) => x.id === tab);

  const rootStyle = {
    "--lb-amb-1": ambient[0] ?? "transparent",
    "--lb-amb-2": ambient[1] ?? ambient[0] ?? "transparent",
    "--lb-amb-3": ambient[2] ?? ambient[0] ?? "transparent",
    "--set-accent": ambient[0] ?? "#60A5FA",
    color: "var(--lb-text)",
    transition: "--lb-amb-1 900ms ease, --lb-amb-2 900ms ease, --lb-amb-3 900ms ease",
  } as CSSProperties;

  return (
    <div className="flex h-full w-full">
      <div className="lgs relative flex h-full w-full overflow-hidden rounded-[20px]" style={rootStyle} data-ambient={ambient.length > 0 ? "on" : "off"} data-backdrop={backdrop}>
        <PanelBackdrop onState={setBackdrop} />
        {/* Smoke over the whole window (stronger over bright desktops), music colours from the top edge. */}
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              "linear-gradient(180deg in oklch, color-mix(in oklch, var(--lb-amb-1) 18%, transparent) 0%, color-mix(in oklch, var(--lb-amb-2) 8%, transparent) 38%, transparent 62%), rgb(6 8 12 / var(--g-veil))",
          }}
        />
        {/* ------------------------------------------------ floating glass sidebar */}
        <nav
          data-tauri-drag-region
          aria-label={t("settings.title")}
          className="lgs-glass lgs-side relative m-3 flex w-[228px] shrink-0 flex-col gap-3 rounded-[20px] p-3"
        >
          <div data-tauri-drag-region className="flex items-center gap-2 px-1 pt-0.5">
            <img src={appIconUrl(settings?.theme)} alt="" width={26} height={26} className="rounded-[7px]" draggable={false} />
            <span data-tauri-drag-region className="text-[15px] font-bold tracking-tight">Zima</span>
            <button
              type="button"
              onClick={checkUpdate}
              disabled={updateCheck?.checking}
              aria-label={t("update.check")}
              title={t("update.check")}
              data-testid="check-update"
              className="lb-focus grid size-5 shrink-0 place-items-center rounded-full border-none bg-transparent p-0 lb-muted hover:bg-[var(--g-hair)]"
              style={{ color: "inherit" }}
            >
              <RefreshCw size={11} strokeWidth={2.4} className={updateCheck?.checking ? "motion-safe:animate-spin" : ""} />
            </button>
            {(version || updateCheck) && (
              <span
                aria-live="polite"
                title={updateCheck && !updateCheck.checking ? updateCheck.text : undefined}
                data-testid="version-badge"
                className="min-w-0 truncate rounded-full px-1.5 py-[1px] text-[10px] font-semibold tabular-nums lb-muted"
                style={{
                  background: available && !updateCheck ? "var(--lb-accent, #3d9bff)" : "var(--g-hair)",
                  color: updateCheck && !updateCheck.checking && updateCheck.failed ? "var(--lb-red)" : available && !updateCheck ? "#fff" : undefined,
                  cursor: available && !updateCheck ? "pointer" : undefined,
                }}
                onClick={available && !updateCheck ? checkUpdate : undefined}
              >
                {updateCheck && !updateCheck.checking ? (updateCheck.failed ? t("update.failed") : updateCheck.text) : available ? t("update.available", { version: available }) : `v${version}`}
              </span>
            )}
          </div>

          <label className="flex items-center gap-2 rounded-full px-3 py-1.5">
            <Search size={13} strokeWidth={2.4} className="shrink-0 lb-muted" />
            <input
              ref={searchRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key !== "Enter") return;
                if (settingHits[0]) jumpTo(settingHits[0]);
                else if (nav[0]?.items[0]) setTab(nav[0].items[0].id);
              }}
              placeholder={t("settings.search")}
              aria-label={t("settings.search")}
              className="min-w-0 flex-1 border-none bg-transparent text-[12px] outline-none"
              style={{ color: "var(--lb-text)" }}
            />
            <kbd className="shrink-0 rounded-md px-1.5 text-[10px] font-semibold lb-muted" style={{ background: "var(--g-hair)", fontFamily: "inherit" }}>
              Ctrl K
            </kbd>
          </label>

          <div className="lb-thin-scroll -mx-1 flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-1">
            {settingHits.length > 0 && (
              <div data-testid="settings-hits" className="flex flex-col gap-0.5">
                <div className="px-2 pb-0.5 text-[10px] font-semibold uppercase tracking-[0.1em] lb-faint">{t("settings.title")}</div>
                {settingHits.map((hit) => (
                  <button
                    key={`${hit.tab}-${hit.label}`}
                    className="lb-focus flex flex-col items-start rounded-[12px] border-none px-3 py-1.5 text-start"
                    style={{ background: "transparent", color: "var(--lb-text)" }}
                    onClick={() => jumpTo(hit)}
                  >
                    <span className="w-full truncate text-[12.5px] font-semibold">{t(hit.label)}</span>
                    <span className="w-full truncate text-[10.5px] lb-muted">{t(TABS.find((x) => x.id === hit.tab)?.label ?? "settings.title")}</span>
                  </button>
                ))}
              </div>
            )}
            {widgetHits.length > 0 && (
              <div data-testid="settings-widget-hits" className="flex flex-col gap-0.5">
                <div className="px-2 pb-0.5 text-[10px] font-semibold uppercase tracking-[0.1em] lb-faint">{t("settings.tab.widgets")}</div>
                {widgetHits.map((w) => (
                  <button
                    key={w.id}
                    className="lb-focus flex flex-col items-start rounded-[12px] border-none px-3 py-1.5 text-start"
                    style={{ background: "transparent", color: "var(--lb-text)" }}
                    onClick={() => void ipc.openWindow("picker").catch(() => undefined)}
                  >
                    <span className="w-full truncate text-[12.5px] font-semibold">{widgetName(w, i18n)}</span>
                    <span className="w-full truncate text-[10.5px] lb-muted">{widgetDescription(w, i18n)}</span>
                  </button>
                ))}
              </div>
            )}
            {nav.map((g) => (
              <div key={g.group} className="flex flex-col gap-0.5">
                <div className="px-2 pb-0.5 text-[10px] font-semibold uppercase tracking-[0.1em] lb-faint">{t(g.group)}</div>
                {g.items.map(({ id, label, icon: Icon }) => {
                  const active = tab === id;
                  return (
                    <button
                      key={id}
                      aria-current={active ? "page" : undefined}
                      className={`lb-focus flex items-center gap-2.5 rounded-full border-none px-3 py-[7px] text-start text-[12.5px]${active ? " lb-glass-capsule" : ""}`}
                      style={active ? { color: "var(--lb-text)", fontWeight: 650 } : { background: "transparent", color: "var(--lb-text)", fontWeight: 450 }}
                      onClick={() => setTab(id)}
                    >
                      <Icon size={15} strokeWidth={active ? 2.5 : 2.1} style={{ color: active ? "var(--set-accent)" : "var(--lb-muted)" }} />
                      <span className="min-w-0 flex-1 truncate">{t(label)}</span>
                      {badges[id] && (
                        <span
                          className="shrink-0 rounded-full px-1.5 text-[10px] font-semibold tabular-nums"
                          style={{ background: active ? "color-mix(in oklch, var(--set-accent) 16%, transparent)" : "var(--g-hair)", color: active ? "var(--set-accent)" : "var(--lb-muted)" }}
                        >
                          {badges[id]}
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>
            ))}
            {nav.length === 0 && settingHits.length === 0 && widgetHits.length === 0 && <div className="px-2 text-[12px] lb-muted">{t("settings.noMatch")}</div>}
          </div>
        </nav>

        {/* ------------------------------------------------ bento canvas */}
        <div className="lgs-main relative flex min-w-0 flex-1 flex-col">
          <div data-tauri-drag-region className="flex items-center gap-3 pb-3 ps-2 pe-4 pt-5">
            <h2 data-tauri-drag-region className="m-0 min-w-0 flex-1 truncate text-[20px] font-bold tracking-tight" style={{ textShadow: "var(--g-title-shadow)" }}>
              {t(current?.label ?? "settings.title")}
            </h2>
            <button className="lb-icon-btn h-8 w-8" onClick={() => void ipc.closeWindow("settings")} aria-label={t("common.close")}>
              <X size={16} />
            </button>
          </div>
          <div className="lb-thin-scroll flex-1 overflow-y-auto pb-20 ps-2 pe-4">
            {!settings ? (
              <div className="py-10 text-center lb-muted">{t("common.loading")}</div>
            ) : tab === "general" ? (
              <GeneralTab s={settings} />
            ) : tab === "appearance" ? (
              <AppearanceTab s={settings} />
            ) : tab === "widgets" ? (
              <WidgetsTab s={settings} />
            ) : tab === "modules" ? (
              <ModulesTab s={settings} />
            ) : tab === "devices" ? (
              <DevicesTab />
            ) : tab === "accounts" ? (
              <AccountsTab s={settings} />
            ) : tab === "calendar" ? (
              <CalendarTab />
            ) : tab === "integrations" ? (
              <IntegrationsTab s={settings} />
            ) : tab === "automations" ? (
              <AutomationsTab s={settings} />
            ) : tab === "report" ? (
              <BugReportTab />
            ) : (
              <AdvancedTab s={settings} />
            )}
          </div>

          {/* floating action / status bar */}
          <div
            className="lgs-glass absolute bottom-3 start-2 end-4 flex items-center gap-3 rounded-full py-1.5 ps-1.5 pe-4"
          >
            <button
              className={`${confirmReset ? "lgs-danger" : "lgs-btn"} lb-focus rounded-full border-none px-3 py-1.5 text-[12px] font-semibold`}
              disabled={!settings}
              onClick={() => {
                if (!confirmReset) return setConfirmReset(true);
                setConfirmReset(false);
                update((x) => ({ ...x, ...APPEARANCE_DEFAULTS }));
              }}
            >
              {confirmReset ? t("settings.resetConfirm") : t("settings.resetDefaults")}
            </button>
            <span className="min-w-0 flex-1 truncate text-[11.5px] lb-faint">{confirmReset ? t("settings.resetScope") : ""}</span>
            <span className="flex shrink-0 items-center gap-1.5 text-[11.5px]" role="status" style={{ color: saving ? "var(--lb-muted)" : "var(--lb-green)" }}>
              {saving ? <RefreshCw size={12} className="animate-spin" /> : <Check size={12} strokeWidth={2.8} />}
              {saving ? t("common.saving") : t("settings.allSaved")}
            </span>
          </div>
        </div>
      </div>
    </div>
  );
}
