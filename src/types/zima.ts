// Shared TypeScript contracts between the Rust backend and every zima window.

import type { ComponentType } from "react";
import type { LucideIcon } from "lucide-react";

// ---------------------------------------------------------------- themes & sizes

/** beige + obsidian … cerulean: matte bars in the app-icon tile colours, each with its own app icon. */
export type ThemeId =
  | "liquid-glass" | "matte-glass" | "white" | "beige" | "black"
  | "obsidian" | "cobalt" | "purple" | "teal" | "frost" | "rose" | "orange" | "cerulean"
  /** Fully transparent: no fill on the bar or its pills, only a hairline; icons and text sit on the wallpaper. */
  | "transparent"
  /** « Your wallpaper »: a matte bar in the desktop picture's main colour, re-read when the picture changes. */
  | "wallpaper";
/** Extra small · Small (`compact`, its historic id) · Medium · Large. */
export type SizePreset = "xs" | "compact" | "medium" | "large";
/** UI typeface: bundled "modern" (Inter), "rounded" (Nunito) and "space" (Space Grotesk);
    "mono", "classic" and "serif" use fonts already present on Windows. */
export type UiFont = "system" | "modern" | "rounded" | "space" | "mono" | "classic" | "serif";
export type DockPosition = "bottom" | "top" | "left" | "right";
export type TaskbarMode = "native" | "auto_hide" | "completely_hidden";
export type Language = "fr" | "en" | "es" | "ar" | "de" | "tr" | "ja" | "pt" | "it" | "ru" | "ko" | "zh" | "nl" | "fa";
/** « Window Animation Style » (genie.rs `Style`): "none" = instant, no transition at all. */
export type WindowAnimationStyle = "genie" | "pop" | "glide" | "windows" | "none";
/** Genie length preset: fast 190 ms, normal 260 ms, smooth 340 ms (other styles scale with it). */
export type WindowAnimationSpeed = "fast" | "normal" | "smooth";
/** `wallpaper`: the desktop picture's own colours. */
export type GlassTint = "clear" | "azure" | "violet" | "mint" | "smoke" | "rose" | "amber" | "ocean" | "wallpaper";

export interface ThemeTokens {
  id: ThemeId;
  scheme: "dark" | "light";
  surface: string;
  border: string;
  card: string;
  /** Hairline drawn inside every widget card. */
  cardBorder: string;
  cardHover: string;
  text: string;
  muted: string;
  faint: string;
  track: string;
  backdrop: string;
  menu: string;
  shadow: string;
  usesGlassShader: boolean;
}

export interface SizeTokens {
  id: SizePreset;
  height: number;
  /** Vertical capsule padding (card height = height − 2 × padding). */
  padding: number;
  /** Horizontal capsule padding (along the bar). */
  padX: number;
  gap: number;
  unit: number;
  radius: number;
  cardRadius: number;
  icon: number;
  font: number;
  small: number;
  large: number;
}

// ---------------------------------------------------------------- settings (mirrors storage/settings.rs)

export interface WorldClock {
  label: string;
  timeZone: string;
}

export interface AutomationSettings {
  preMeetingPause: { enabled: boolean; minutes: number };
  aiLimitWarning: { enabled: boolean; thresholdPercent: number; criticalPercent: number; horizonHours: number };
  revenueMilestone: { enabled: boolean; milestones: number[] };
  renewalReminder: { enabled: boolean; hours: number; keywords: string[] };
}

export interface ProviderSettings {
  leetcodeUsername: string;
  githubUsername: string;
  xUsername: string;
  youtubeChannelId: string;
  instagramUserId: string;
  tiktokUsername: string;
  gmailAddress: string;
  apiCounterUrl: string;
  apiCounterJsonPath: string;
  apiCounterLabel: string;
  weatherLatitude: number;
  weatherLongitude: number;
  weatherCity: string;
  weatherFahrenheit: boolean;
  revenueGoal: number;
  deepseekBudget: number;
  grokBudget: number;
  useLocalCliCredentials: boolean;
  pollMinutes: number;
}

export interface Settings {
  theme: ThemeId;
  size: SizePreset;
  position: DockPosition;
  monitor: string | null;
  /** Picked in Settings › Dock: the dock stays on `monitor` instead of following the cursor to other screens. */
  monitorPinned: boolean;
  taskbarMode: TaskbarMode;
  hideOnFullscreen: boolean;
  /** Over a fullscreen app, a still cursor resting 650 ms at the docked edge peeks the dock (off by default). */
  fullscreenDwellReveal: boolean;
  dockAllMonitors: boolean;
  /** « Verre liquide sur tous les écrans »: extra docks get their own live capture (more CPU / RAM). */
  glassAllMonitors: boolean;
  /** « Masquer automatiquement le dock »: slides away when the cursor leaves, back at the screen edge. */
  autoHideDock: boolean;
  /** macOS genie when a dock window minimizes / restores; off = Windows' own animation. */
  macosWindowAnimation: boolean;
  windowAnimationStyle: WindowAnimationStyle;
  windowAnimationSpeed: WindowAnimationSpeed;
  /** Dock glass tint (shader ambient palette); cover-art colours take over while Ambiance Musique plays. */
  glassTint: GlassTint;
  /** First-launch Setup Wizard finished (false only on a fresh install). */
  hasCompletedSetup: boolean;
  simulation: boolean;
  doNotDisturb: boolean;
  launchAtLogin: boolean;
  /** « Mode économie (PC peu puissant) »: glass at 15 fps, slower hardware sampling. On by default on a low-end PC. */
  ecoMode: boolean;
  accent: string;
  language: Language;
  /** « Clair ↔ Givré »: 0 ultra-clear optical glass .. 1 deep matte frost (liquid-glass themes). */
  glassFrostLevel: number;
  /** « Mode Clear »: no bar background, each widget floats in its own capsule. */
  clearMode: boolean;
  /** « Ambiance Musique »: soft glow tinted by the playing track's cover art. */
  musicAmbiance: boolean;
  /** Dock and Start menu app icons: the apps' own colours, or « Tinted » in the accent colour. */
  iconStyle: "original" | "tinted";
  /** The UI typeface across the whole shell (dock, widgets, menus). "rounded" uses the bundled Nunito. */
  uiFont: UiFont;
  /** Zima wallpaper set as the system wallpaper: a picture of the collection (src/lib/wallpaperGallery.ts), or "" for
   *  the user's own. The three drawn designs are no longer offered, but whoever has one keeps it. */
  zimaWallpaper: "" | "flow" | "line" | "waves" | `picture:${string}`;
  /** The Zima wallpaper moves behind the desktop icons (Windows). */
  liveWallpaper: boolean;
  /** Windows lock screen picture set by Zima, chosen like the wallpaper ("" = the user's own). */
  lockScreen?: Settings["zimaWallpaper"];
  /** The Zima mark in a corner of the lock screen picture. */
  lockScreenLogo?: boolean;
  /** Windows' tips and fun facts off over the lock screen. */
  lockScreenClean?: boolean;
  /** A short personal greeting baked low-centre on the Zima lock screen picture ("" = none). */
  lockScreenGreeting?: string;
  /** Cover screen: the clock face Zima draws on its own full-screen cover/standby screen. */
  coverClock?: "digital" | "analog";
  /** Cover screen clock size. */
  coverClockSize?: "s" | "m" | "l" | "xl";
  /** Cover screen clock font (reuses the UI font stacks). Falls back to the UI font when unset. */
  coverFont?: UiFont;
  /** Cover screen: show seconds on the clock. */
  coverSeconds?: boolean;
  /** Cover screen: a frosted glass card behind the clock. */
  coverGlass?: boolean;
  /** Cover screen background: the user's own wallpaper, the theme's gradient, or a moving Zima wallpaper design. */
  coverBackground?: "wallpaper" | "theme" | "flow" | "line" | "waves";
  /** A short greeting shown on the cover screen ("" = none). */
  coverGreeting?: string;
  /** Cover screen: title and artist of the playing track under the clock (hidden when nothing plays). */
  coverNowPlaying?: boolean;
  /** Cover screen: a small temperature + condition line (the weather widget's city). */
  coverWeather?: boolean;
  /** Cover screen: where the clock block sits vertically. */
  coverPosition?: "top" | "center" | "bottom";
  /** « Use as my lock screen »: « Lock » shows the cover screen, then locks Windows once it is touched (Windows only). */
  coverLock?: boolean;
  /** Minutes away before it shows by itself; 0 = never. */
  coverIdle?: number;
  /** Record screen time (apps, and site names in browsers), on this computer only. On by default. */
  screenTime?: boolean;
  /** Live synced lyrics for the now-playing track (Now Playing widget, Dynamic Island). Off by default. */
  showLyrics: boolean;
  /** Dynamic Island: a persistent pill above the dock for the playing track, expanding on hover. Off by default. */
  dynamicIsland: boolean;
  /** Island as taskbar: the Dynamic Island stays up as a launcher hub (clock when idle, pinned apps +
   *  media controls when expanded). Implies the island is on. Off by default; the Horizon look sets it. */
  islandTaskbar: boolean;
  /** Id of the Look last picked ("" before any): whose bar set is in use (lib/barSet.ts). */
  look: string;
  /** Widgets kept on the bar per Look id, once the user changed that Look's own set; the others are in Controls. */
  barSets: Record<string, string[]>;
  /** The app icons show only while the pointer is on the bar (top / bottom docks). The Notch look sets it. */
  appsOnHover: boolean;
  /** Desktop widgets: a summon-over-the-screen board of draggable cards (clock, now playing, weather). Off by default. */
  desktopWidgets: boolean;
  /** The desktop cards float above the windows instead of lying behind them. */
  deskOnTop: boolean;
  /** A click on the empty wallpaper slides the open windows to the sides of the screen (Windows). */
  deskReveal: boolean;
  /** The dock moves with the music playing (Windows): pulse (default), bounce, a light bar, or off. */
  musicRhythm: "off" | "pulse" | "bounce" | "bar";
  /** « Effet de bulle »: the capsule swells under the cursor (every theme). */
  glassBulge: boolean;
  /** « Visible dans les captures »: liquid glass over a still desktop snapshot so the dock shows in screenshots. */
  captureVisible: boolean;
  /** Module Manager: widget modules switched off (hidden from the dock and the picker; layout kept). */
  disabledModules: string[];
  /** "all" = every app window on the dock; "monitor" = only windows on the dock's monitor. */
  appsScope: "all" | "monitor";
  /** Dock app icons in this order (app ids); the others follow in their usual order. */
  appOrder: string[];
  /** How many app icons the dock shows (0 = all). */
  appsMax: number;
  /** Percent per wheel notch over a dock app icon: 1, 2 or 5. */
  appVolumeStep: number;
  /** Instant open: typing an app's exact name in the search bar launches it without pressing Enter.
   *  Off by default — the user must turn it on. Fires only on a single exact name match, after a short
   *  pause in typing, and never for actions, URLs, paths or power commands. */
  instantOpen: boolean;
  /** Which apps instant-open may launch: "exact" = any app whose exact name you type; "allowed" = only
   *  apps on `instantOpenApps`. Default "exact" (the single switch is enough). */
  instantOpenScope: "exact" | "allowed";
  /** App paths the user allowed for instant open, used when `instantOpenScope` is "allowed". */
  instantOpenApps: string[];
  /** A lone Windows key press opens Zima search instead of Start. */
  winKeySearch: boolean;
  /** A lone Windows key press opens Zima's Start menu instead of Windows' (wins over `winKeySearch`). */
  winKeyMenu: boolean;
  /** Alt+Space opens Zima search (off by default: Windows' window menu and PowerToys Run use it). */
  searchHotkey: boolean;
  /** Windows: the volume keys show Zima's pop-up instead of Windows' own (default on). */
  volumePopup?: boolean;
  /** "float": windows go under the dock; "reserve": maximized windows stop above it (never with auto-hide). */
  windowOverlap: "float" | "reserve";
  /** Distance between the dock and its screen edge, logical px (0..48). */
  dockOffset: number;
  /** Top / bottom dock spans the whole screen edge with square corners, flush with it, like the Windows taskbar. */
  fullWidth: boolean;
  /** « Contour », every theme: border, inner lip, tile rings and glass rim on the bar (on by default). */
  barOutline: boolean;
  /** Clock format: "auto" follows the language, "12h" / "24h" in any language. */
  timeFormat: "auto" | "12h" | "24h";
  /** Start button picture: a stored media file name (wgmedia://), null = the default mark. */
  startButtonImagePath: string | null;
  /** Start button width in square tiles (1..4), dragged from its edge. */
  startButtonWidth: number;
  /** Settings › Avancé « CSS personnalisé »: the user's stylesheet, applied to the docks only (<= 32 KB). */
  customCss: string;
  /** How the picture fills the Start button. */
  startButtonFit: "cover" | "contain";
  /** Dock corner radius in px; cards stay concentric (radius − padding). */
  dockRadius: number;
  /** Liquid-glass refraction multiplier, 0.5 .. 2 (1 = calibrated). */
  glassRefraction: number;
  pomodoroFocusMinutes: number;
  pomodoroBreakMinutes: number;
  worldClocks: WorldClock[];
  automations: AutomationSettings;
  providers: ProviderSettings;
  prayer: PrayerSettings;
}

export type PrayerKey = "fajr" | "sunrise" | "dhuhr" | "asr" | "maghrib" | "isha";

export interface PrayerSettings {
  source: "mawaqit" | "city";
  mosqueSlug: string;
  mosqueName: string;
  city: string;
  latitude: number;
  longitude: number;
  /** Aladhan method: 3 MWL, 12 UOIF, 2 ISNA, 4 Umm al-Qura. */
  method: number;
  /** 0 (off), 5, 10 or 15. */
  reminderMinutes: number;
  alerts: PrayerKey[];
  chime: boolean;
  nativeToasts: boolean;
}

export interface PrayerDay {
  date: string;
  /** "HH:MM" in PrayerKey order. */
  times: string[];
  /** Mawaqit iqama for the 5 prayers: "+10" or "HH:MM". */
  iqama: string[] | null;
}

export interface PrayerData {
  source: "mawaqit" | "city";
  name: string;
  city: string;
  method: number;
  days: PrayerDay[];
  offline: boolean;
}

export interface GeoPlace {
  name: string;
  country: string;
  admin: string;
  latitude: number;
  longitude: number;
}

export interface Mosque {
  slug: string;
  name: string;
  location: string;
}

export interface DockLayout {
  position: DockPosition;
  dockHeight: number;
  popoverSpace: number;
  edgeMargin: number;
  scaleFactor: number;
  monitorName: string | null;
}

// ---------------------------------------------------------------- widgets

export type Span = "1x1" | "2x1" | "3x1" | "auto";

export type WidgetCategory =
  | "Apps"
  | "AI"
  | "Media"
  | "Productivity"
  | "Revenue"
  | "Social"
  | "Developer"
  | "System"
  | "Utilities";

export interface LayoutItem {
  instanceId: string;
  widgetId: string;
  span: Span;
}

export interface WidgetProps {
  instance: LayoutItem;
  span: Span;
  preview?: boolean;
  /** Rendered on the floating desktop board (liquid-glass card): widgets may show a livelier look. */
  desk?: boolean;
}

export interface WidgetDefinition {
  id: string;
  name: string;
  description: string;
  category: WidgetCategory;
  sizes: Span[];
  defaultSize: Span;
  icon: LucideIcon;
  keywords: string[];
  providerId?: ProviderId;
  /** What the module reads or changes on this PC (Module Manager badges). */
  capabilities?: Capability[];
  component: ComponentType<WidgetProps>;
}

/** Module capability badges (Settings › Modules). */
export type Capability =
  | "clipboard:read"
  | "system:audio"
  | "system:display"
  | "system:power"
  | "system:windows"
  | "system:network"
  | "system:devices"
  | "fs:read"
  | "fs:appdata"
  | "network:fetch"
  | "account:token";

// ---------------------------------------------------------------- providers

export type ProviderId =
  | "claude"
  | "chatgpt"
  | "gemini"
  | "grok"
  | "deepseek"
  | "glm"
  | "stripe"
  | "polar"
  | "dodo"
  | "datafast"
  | "gmail"
  | "x"
  | "youtube"
  | "instagram"
  | "tiktok"
  | "github"
  | "leetcode"
  | "api_counter"
  | "weather"
  | "calendar"
  | "prayer";

export type ProviderStatus = "unconfigured" | "ok" | "error" | "simulated";

export interface ProviderResult<T = unknown> {
  id: ProviderId;
  status: ProviderStatus;
  data: T | null;
  error: string | null;
  fetchedAt: number;
}

export interface UsageTier {
  key: string;
  label: string;
  percent: number;
  resetsAt: string | null;
  windowSeconds: number | null;
}

export interface AiUsageData {
  provider: string;
  plan: string | null;
  tiers: UsageTier[];
  balance?: number;
  budget?: number;
  currency?: string;
}

export interface RevenueData {
  provider: string;
  currency: string;
  total30d: number;
  previous30d: number;
  net30d: number;
  deltaPercent: number;
  daily: number[];
  goal: number;
}

export interface GmailData {
  unread: number;
  today: number;
  account: string;
}

export interface SocialData {
  followers: number;
  deltaToday: number;
  handle: string;
  metric: "followers" | "subscribers";
}

export interface GithubData {
  login: string;
  weeks: number[][];
  total: number;
  notifications: number;
  notificationsMore: boolean;
}

export interface LeetcodeData {
  username: string;
  solved: number;
  easy: number;
  medium: number;
  hard: number;
  streak: number;
  maxStreak: number;
}

export interface ApiCounterData {
  value: number;
  deltaToday: number;
  label: string;
}

export interface WeatherHour {
  time: string;
  temp: number | null;
  code: number | null;
  precip: number | null;
}

export interface WeatherData {
  city: string;
  unit: "F" | "C";
  current: number | null;
  code: number | null;
  isDay: boolean;
  high: number | null;
  low: number | null;
  hourly: WeatherHour[];
  /** 7 days, today first. */
  daily?: WeatherDay[];
}

export interface WeatherDay {
  date: string;
  code: number | null;
  high: number | null;
  low: number | null;
}

export interface CalendarEvent {
  uid: string;
  title: string;
  start: string;
  end: string;
  allDay: boolean;
  location: string | null;
  url: string | null;
  calendar: string | null;
  /** Part of a repeating series (RRULE). */
  recurring?: boolean;
}

export interface CalendarData {
  events: CalendarEvent[];
}

// ---------------------------------------------------------------- native data

export interface AppWindow {
  hwnd: number;
  title: string;
  isMinimized: boolean;
  isActive: boolean;
}

export interface AppEntry {
  id: string;
  name: string;
  exePath: string | null;
  iconKey: string;
  pinnedPath: string | null;
  /** What Open / New window / Pin launch: the pin, the exe, or a web app's Start entry. */
  launchPath: string | null;
  windows: AppWindow[];
  isActive: boolean;
}

/** Taskbar-style hover preview of one app window. */
export interface WindowPreview {
  hwnd: number;
  title: string;
  isMinimized: boolean;
  isActive: boolean;
  /** PNG data URL; null when minimized or nothing could be rendered. */
  thumbnail: string | null;
}

export interface AudioDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

/** Default playback endpoint (WASAPI), pushed as "audio:state" on every change. */
export interface AudioState {
  available: boolean;
  /** 0–100 */
  volume: number;
  muted: boolean;
  deviceId: string;
  deviceName: string;
  devices: AudioDevice[];
}

/** One app in the per-app volume mixer (all of its WASAPI sessions). */
export interface AppAudio {
  pid: number;
  pids: number[];
  exe: string;
  /** Empty for the system-sounds session. */
  name: string;
  iconKey: string;
  isSystem: boolean;
  active: boolean;
  volume: number;
  muted: boolean;
}

/** A notification-area (tray) app, forwarded to its real tray icon on click. */
export interface TrayIcon {
  id: string;
  name: string;
  exe: string;
  /** PNG data URL. */
  iconPng: string | null;
  isHiddenOverflow: boolean;
  /** zima's own entry: the dock handles Open / Settings / Quit itself. */
  isSelf: boolean;
}

export type TrayAction = "open" | "settings" | "quit";

export type TrayOutcome = "focused" | "invoked" | "launched" | "shown" | "closed" | "terminated" | "stillOpen";

/** A local path typed in the launcher, or one of its completions. */
export interface PathHit {
  path: string;
  name: string;
  isDir: boolean;
  /** The typed path itself (not a completion). */
  exact: boolean;
}

/** A display whose brightness can be changed (WMI panel or DDC/CI monitor). */
export interface BrightnessDisplay {
  id: string;
  name: string;
  internal: boolean;
  percent: number;
}

/** Integrated launcher result (Start Menu / Desktop / packaged Store apps / App Paths). */
/** One app pinned to the dock (backend `apps_enum::Pin`). */
export interface DockPin {
  target: string;
  name: string;
  iconKey: string;
  exe: string | null;
}

export interface AppHit {
  name: string;
  /** .lnk / .url / .exe / `shell:AppsFolder\<AUMID>`, also the icon key. */
  path: string;
  kind: "shortcut" | "packaged" | "app";
  folder: string | null;
}

export interface AccountStatus {
  provider: "claude" | "chatgpt" | "gemini";
  connected: boolean;
  source: "cli" | "manual" | "none";
  cliInstalled: boolean;
  detail: string | null;
}

/** Lyrics for the now-playing track (`fetch_lyrics`), raw for the frontend to parse and time. */
export interface Lyrics {
  /** LRC with timestamps, when the track has synced lyrics. */
  synced: string | null;
  /** Plain (un-timed) lyrics, when only those exist. */
  plain: string | null;
  /** The track is marked instrumental. */
  instrumental: boolean;
}

export interface MediaState {
  available: boolean;
  title: string;
  artist: string;
  album: string;
  status: "Playing" | "Paused" | "Stopped" | "Closed" | "Opened" | "Changing" | "Unknown" | "";
  sourceApp: string;
  isLiner: boolean;
  thumbnail: string | null;
  canNext: boolean;
  canPrevious: boolean;
  /** Seek bar: 0 when the player reports no timeline. `positionMs` was true at `positionAt` (Unix ms). */
  durationMs: number;
  positionMs: number;
  positionAt: number;
  canSeek: boolean;
}

/** Clipboard history item (`clipboard:changed`). */
export interface ClipItem {
  id: number;
  kind: "text" | "image";
  /** First 400 characters (text items). */
  text: string;
  chars: number;
  /** PNG data URL, at most 240 px (image items). */
  thumb: string | null;
  width: number;
  height: number;
  pinned: boolean;
  at: number;
}

/** « Micro » widget (`mic_state`). */
export interface MicState {
  available: boolean;
  name: string;
  muted: boolean;
  volume: number;
  /** Peak 0..1, non-zero only while some app is capturing. */
  level: number;
  /** Apps capturing right now. */
  inUse: string[];
}

/** Top CPU / Top RAM tiles (`top_processes`). */
export interface TopProcesses {
  cpu: { name: string; percent: number; processes: number }[];
  memory: { name: string; bytes: number; processes: number }[];
}

/** « Récemment ouverts » (`recent_files`). */
export interface RecentItem {
  path: string;
  name: string;
  isDir: boolean;
  openedAt: number;
}

/** A Chromium browser profile (`browser_profiles`): `dir` is its folder under « User Data ». */
export interface BrowserProfile {
  dir: string;
  name: string;
}

/** Sunrise / sunset (`sun_times`), Unix ms; null in polar night / midnight sun. */
export interface SunDay {
  sunrise: number | null;
  sunset: number | null;
  solarNoon: number;
  polar: "day" | "night" | "";
}
export interface SunTimes {
  today: SunDay;
  tomorrow: SunDay;
}

/** A removable or external USB drive (`usb_drives`); `id` is the device to eject. */
export interface UsbDrive {
  id: string;
  letter: string;
  label: string;
  freeBytes: number;
  totalBytes: number;
}

/** System monitor flyout snapshot (`system_details`). */
export interface SystemDetails {
  cores: number[];
  topMemory: { name: string; bytes: number; processes: number }[];
  drives: { root: string; freeGb: number; totalGb: number }[];
  gpuName: string | null;
}

export interface RadioStatus {
  wifi: boolean | null;
  bluetooth: boolean | null;
  hotspot: boolean | null;
}

/** One installed keyboard (Keyboard tile list). `hkl` goes back as is to `setKeyboardLayout`. */
export interface KeyboardLayoutEntry {
  hkl: number;
  /** ISO 639-2, uppercased ("FRA"). */
  code: string;
  /** The language in its own words ("Français (France)"). */
  name: string;
  /** The foreground app types with it. */
  active: boolean;
}

export interface TelemetrySample {
  ts: number;
  cpuPercent: number;
  ramUsedGb: number;
  ramTotalGb: number;
  ramPercent: number;
  cpuTempC: number | null;
  netUpBps: number;
  netDownBps: number;
  hasBattery: boolean;
  batteryPercent: number | null;
  charging: boolean;
  diskFreeGb: number;
  diskTotalGb: number;
  keyboardLayout: string;
  radios: RadioStatus;
  /** Interface carrying the default route. */
  networkType: "ethernet" | "wifi" | "disconnected";
  /** Friendly adapter name ("Ethernet", "Wi-Fi 2"…) when connected. */
  networkAdapter: string | null;
  /** Busiest GPU engine (Task Manager's GPU figure); null without GPU counters. */
  gpuPercent: number | null;
  vramUsedGb: number | null;
  vramTotalGb: number | null;
}

export interface ScreenTimeApp {
  app: string;
  domain: string | null;
  seconds: number;
}

export interface ScreenTimeDay {
  day: string;
  totalSeconds: number;
  hourly: number[];
  topApps: ScreenTimeApp[];
}

export interface Todo {
  id: number;
  listId: string;
  text: string;
  done: boolean;
  position: number;
  createdAt: number;
}

// ---------------------------------------------------------------- toasts & events

export type ToastAction =
  | { kind: "open"; target: string }
  | { kind: "window"; label: "settings" | "picker" }
  | { kind: "dismiss" };

export interface ToastSpec {
  id: string;
  title: string;
  subtitle?: string;
  kind?: "calendar" | "ai" | "revenue" | "renewal" | "system" | "prayer";
  actionLabel?: string;
  action?: ToastAction;
  /** Second pill (e.g. « Résilier » next to « Garder »). */
  secondaryLabel?: string;
  secondaryAction?: ToastAction;
  durationMs?: number;
}

export interface UpcomingEvent {
  event: CalendarEvent;
  minutesUntil: number;
  startTimeFormatted: string;
}

export interface CalendarTick {
  now: number;
  upcoming: UpcomingEvent[];
}

// ---------------------------------------------------------------- quick settings lists, desktops, tasks, shelf

export interface WifiNetwork {
  ssid: string;
  /** 0..100 */
  signal: number;
  secured: boolean;
  connected: boolean;
  /** Windows has a saved profile: one click connects. */
  saved: boolean;
}

export interface BtDevice {
  id: string;
  name: string;
  kind: "audio" | "mouse" | "keyboard" | "phone" | "controller" | "computer" | "other";
  connected: boolean;
  /** false = seen nearby, not paired yet. */
  paired: boolean;
}

export interface Desktops {
  /** Task View order; "" = unnamed (« Bureau n »). */
  names: string[];
  current: number;
}

export interface HungApp {
  pid: number;
  name: string;
  title: string;
  iconKey: string;
}

export interface ShelfItem {
  path: string;
  name: string;
  isDir: boolean;
}
