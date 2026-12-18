// Live island: a small glass pill above (top dock: below) the dock.
//
// Two ways it behaves, by the "Dynamic Island" setting:
//  • Off (default): it springs open for a moment when something happens — the playing track changes,
//    a USB drive is plugged in or removed — then collapses away. Silent under Do Not Disturb or a
//    fullscreen app, and volume/brightness keys are left out (Windows shows its own overlay for those).
//  • On: it stays open while music is available, as a compact pill (cover + a little equalizer) that
//    expands on hover into transport controls, a progress line, and — when lyrics are on — the live
//    lyric line. Track-change and USB pops still interrupt it, then it settles back to the compact pill.
//
// Horizontal docks only (a side dock has no room above it); returns null on left/right.

import { Music, Pause, Play, SkipBack, SkipForward, Usb } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { getHub, useHub } from "../engine/DataHub";
import { bus } from "../engine/EventBus";
import { useI18n } from "../i18n";
import { clamp } from "../lib/format";
import { ipc, subscribe } from "../lib/ipc";
import { springEasing } from "../lib/islandSpring";
import { useLyrics } from "../lib/useLyrics";
import { MAG_HEADROOM } from "../lib/magnify";
import type { DockPosition, MediaState } from "../types/zima";

type IslandEvent = { kind: "media"; title: string; artist: string; thumb: string | null } | { kind: "usb"; label: string; added: boolean };

export { springEasing };

const SPRING = springEasing();
const SHOW_MS = 2200;
const HEIGHT = 36;
/** Pill radius 18, padding 4 -> cover radius 14 (concentric). */
const PAD = 4;
const COVER = HEIGHT - 2 * PAD;

/** Position now (ms): the player's last report advanced by the time spent playing since. */
function livePosition(media: MediaState, now: number): number {
  const elapsed = media.status === "Playing" && media.positionAt > 0 ? Math.max(0, now - media.positionAt) : 0;
  return Math.min(media.durationMs || Number.MAX_SAFE_INTEGER, media.positionMs + elapsed);
}

/** Three-bar equalizer; animates only while playing (CSS pauses the bars otherwise). */
function Equalizer({ playing }: { playing: boolean }) {
  return (
    <span aria-hidden className="lb-eq" data-playing={playing ? "1" : "0"}>
      <i />
      <i />
      <i />
    </span>
  );
}

/** Thin progress line along the pill's inner bottom edge (expanded view, when the track has a timeline). */
function IslandProgress({ media }: { media: MediaState }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (media.status !== "Playing" || media.durationMs <= 0) return;
    const id = window.setInterval(() => setNow(Date.now()), 500);
    return () => window.clearInterval(id);
  }, [media.status, media.durationMs, media.positionAt]);
  if (media.durationMs <= 0) return null;
  const frac = clamp(livePosition(media, now) / media.durationMs, 0, 1);
  return (
    <span aria-hidden className="lb-island-progress">
      <span style={{ transform: `scaleX(${frac})` }} />
    </span>
  );
}

export function LiveIsland({ position }: { position: DockPosition }) {
  const { t } = useI18n();
  const [event, setEvent] = useState<IslandEvent | null>(null);
  const [shown, setShown] = useState(false);
  const [hovered, setHovered] = useState(false);
  const timer = useRef(0);

  // Reactive state for the persistent (Dynamic Island) view.
  const media = useHub((s) => s.media);
  const islandOn = useHub((s) => s.settings?.dynamicIsland ?? false);
  const lyricsOn = useHub((s) => s.settings?.showLyrics ?? false);
  const lyrics = useLyrics(media, lyricsOn && islandOn);

  useEffect(() => {
    const show = (e: IslandEvent) => {
      const hub = getHub();
      if (hub.fullscreen || hub.settings?.doNotDisturb) return;
      setEvent(e);
      setShown(true);
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => setShown(false), SHOW_MS);
    };
    // The first media state and drive list only set the baseline.
    let track: string | undefined;
    let drives: string[] | null = null;
    void ipc
      .usbDrives()
      .then((d) => (drives = d.map((x) => x.id)))
      .catch(() => undefined);
    // The hub's merged state (the raw event may leave the cover out); the latest one is the baseline.
    const offMedia = bus.onWithLatest("media:state", (m) => {
      if (!m.available || m.status !== "Playing" || !m.title) return;
      const key = `${m.title}\u0000${m.artist}`;
      const first = track === undefined;
      if (key === track) return;
      track = key;
      if (!first) show({ kind: "media", title: m.title, artist: m.artist, thumb: m.thumbnail });
    });
    const offUsb = subscribe("usb:changed", () => {
      void ipc
        .usbDrives()
        .then((list) => {
          const before = drives;
          drives = list.map((x) => x.id);
          if (!before) return;
          const added = list.find((d) => !before.includes(d.id));
          if (added) show({ kind: "usb", label: added.label ? `${added.label} (${added.letter})` : added.letter, added: true });
          else if (list.length < before.length) show({ kind: "usb", label: "", added: false });
        })
        .catch(() => undefined);
    });
    return () => {
      offMedia();
      offUsb();
      window.clearTimeout(timer.current);
    };
  }, []);

  if (position === "left" || position === "right") return null;
  const edge = position === "bottom" ? "bottom" : "top";

  const playing = media.status === "Playing";
  const mediaReady = media.available && !!media.title;
  const eventActive = shown && !!event;
  // Persistent pill: music is ready, the setting is on, and no transient pop is currently taking over.
  const persistent = islandOn && mediaReady && !eventActive;
  const expanded = persistent && hovered;
  const visible = eventActive || persistent;

  const cmd = (action: "toggle" | "next" | "previous") => (e: React.MouseEvent) => {
    e.stopPropagation();
    void ipc.mediaCommand(action).catch(() => undefined);
  };

  // Width per view. Compact fits cover + equalizer; expanded fits cover + text + three controls.
  const eventWidth = event?.kind === "media" ? 300 : 250;
  const width = !visible ? HEIGHT : eventActive ? eventWidth : expanded ? 320 : COVER + 2 * PAD + 34;

  const subText = expanded && lyrics.hasSynced && lyrics.line ? lyrics.line : media.artist;

  return (
    <div
      role="status"
      aria-live="polite"
      data-testid="live-island"
      data-mode={persistent ? (expanded ? "expanded" : "compact") : "event"}
      className="lb-island absolute left-1/2 z-40 flex items-center overflow-hidden"
      onMouseEnter={() => persistent && setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      style={{
        [edge]: `calc(100% + ${MAG_HEADROOM + 6}px)`,
        height: HEIGHT,
        width: visible ? width : HEIGHT,
        padding: PAD,
        gap: 9,
        borderRadius: HEIGHT / 2,
        opacity: visible ? 1 : 0,
        // Persistent pill takes clicks (hover + transport); a transient-only island stays click-through.
        pointerEvents: persistent ? "auto" : "none",
        transform: `translateX(-50%) scale(${visible ? 1 : 0.72})`,
        transformOrigin: position === "bottom" ? "50% 100%" : "50% 0%",
        transition: visible
          ? `width ${SPRING.ms}ms ${SPRING.easing}, transform ${SPRING.ms}ms ${SPRING.easing}, opacity 140ms ease`
          : "width 260ms cubic-bezier(0.4, 0, 1, 1), transform 260ms cubic-bezier(0.4, 0, 1, 1), opacity 220ms ease 60ms",
      }}
    >
      {eventActive && event?.kind === "media" ? (
        <>
          {event.thumb ? (
            <img src={event.thumb} alt="" className="h-full shrink-0 object-cover" style={{ aspectRatio: "1", borderRadius: HEIGHT / 2 - PAD }} />
          ) : (
            <span className="flex h-full shrink-0 items-center justify-center" style={{ aspectRatio: "1", borderRadius: HEIGHT / 2 - PAD, background: "rgb(255 255 255 / 0.1)" }}>
              <Music size={14} strokeWidth={2.4} />
            </span>
          )}
          <span className="lb-island-text min-w-0 flex-1 leading-tight">
            <span className="block truncate text-[12px] font-semibold">{event.title}</span>
            {event.artist && <span className="block truncate text-[10.5px] lb-muted">{event.artist}</span>}
          </span>
        </>
      ) : eventActive && event?.kind === "usb" ? (
        <>
          <span className="flex h-full shrink-0 items-center justify-center" style={{ aspectRatio: "1", borderRadius: HEIGHT / 2 - PAD, background: event.added ? "color-mix(in oklch, var(--lb-accent) 30%, transparent)" : "rgb(255 255 255 / 0.1)" }}>
            <Usb size={14} strokeWidth={2.4} />
          </span>
          <span className="lb-island-text min-w-0 flex-1 truncate pe-2 text-[12px] font-semibold">{event.added ? t("island.usbAdded", { name: event.label }) : t("island.usbRemoved")}</span>
        </>
      ) : persistent ? (
        <>
          {/* Cover (or a note) with a little equalizer tucked in its corner while compact. */}
          <span className="relative flex h-full shrink-0 items-center justify-center overflow-hidden" style={{ aspectRatio: "1", borderRadius: HEIGHT / 2 - PAD, background: "rgb(255 255 255 / 0.1)" }}>
            {media.thumbnail ? <img src={media.thumbnail} alt="" className="h-full w-full object-cover" /> : <Music size={14} strokeWidth={2.4} />}
          </span>
          {expanded ? (
            <>
              <span className="lb-island-text min-w-0 flex-1 leading-tight">
                <span className="block truncate text-[12px] font-semibold">{media.title}</span>
                {subText && (
                  <span key={lyrics.hasSynced && lyrics.line ? `l${lyrics.index}` : "a"} className="lb-lyric-line block truncate text-[10.5px] lb-muted">
                    {subText}
                  </span>
                )}
              </span>
              <span dir="ltr" className="flex shrink-0 items-center gap-1 pe-1">
                <button className="lb-island-btn" disabled={!media.canPrevious} onClick={cmd("previous")} aria-label={t("common.previous")}>
                  <SkipBack size={12} fill="currentColor" />
                </button>
                <button className="lb-island-btn" onClick={cmd("toggle")} aria-label={playing ? t("common.pause") : t("common.play")}>
                  {playing ? <Pause size={13} fill="currentColor" /> : <Play size={13} fill="currentColor" className="translate-x-[0.5px]" />}
                </button>
                <button className="lb-island-btn" disabled={!media.canNext} onClick={cmd("next")} aria-label={t("common.next")}>
                  <SkipForward size={12} fill="currentColor" />
                </button>
              </span>
              <IslandProgress media={media} />
            </>
          ) : (
            <Equalizer playing={playing} />
          )}
        </>
      ) : null}
    </div>
  );
}
