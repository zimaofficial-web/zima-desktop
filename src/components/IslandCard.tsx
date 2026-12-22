// The open island (« Island as taskbar »): a black card with the time, page tabs, and one page at a time. Music is its
// own player; Apps and Controls are the dock's real widgets, laid out by CSS (`data-page` / `data-group`, index.css), so
// everything they do on the bar (previews, menus, drops, flyouts) works here too.

import { Gauge, LayoutGrid, Monitor, Music, Pause, Play, SkipBack, SkipForward, type LucideIcon } from "lucide-react";
import { useState } from "react";
import { useHub } from "../engine/DataHub";
import { useI18n } from "../i18n";
import { formatClock, formatMediumDate, formatTime } from "../lib/format";
import { useNow } from "../lib/hooks";
import { ipc } from "../lib/ipc";
import type { IslandPage } from "../lib/islandBar";
import { useLyrics } from "../lib/useLyrics";
import { SeekBar, livePosition } from "../widgets/MediaController";

export function IslandHead({ page, onPage }: { page: IslandPage; onPage: (page: IslandPage) => void }) {
  const { t, td } = useI18n();
  const now = new Date(useNow(30_000));
  const tabs: { id: IslandPage; label: string; icon: LucideIcon }[] = [
    { id: "music", label: td("island.music", "Music"), icon: Music },
    { id: "apps", label: td("island.apps", "Apps"), icon: LayoutGrid },
    { id: "controls", label: td("island.controls", "Controls"), icon: Gauge },
  ];
  return (
    <div className="lb-island-head" data-no-drag>
      <div className="min-w-0 leading-tight">
        <div className="text-[17px] font-semibold tabular-nums">{formatTime(now)}</div>
        <div className="truncate text-[11.5px] lb-muted">{formatMediumDate(now)}</div>
      </div>
      <div role="tablist" className="lb-island-tabs">
        {tabs.map(({ id, label, icon: Icon }) => (
          <button key={id} type="button" role="tab" aria-selected={page === id} aria-label={label} title={label} className="lb-focus" onClick={() => onPage(id)}>
            <Icon size={16} strokeWidth={2.2} />
          </button>
        ))}
        <button type="button" className="lb-focus" title={t("dock.showDesktop")} aria-label={t("dock.showDesktop")} onClick={() => void ipc.openWinxItem("desktop").catch(() => undefined)}>
          <Monitor size={16} strokeWidth={2.2} />
        </button>
      </div>
    </div>
  );
}

function Times() {
  const media = useHub((s) => s.media);
  const now = useNow(media.status === "Playing" ? 1000 : 0);
  return (
    <div dir="ltr" className="flex justify-between text-[11px] tabular-nums lb-muted">
      <span>{formatClock(livePosition(media, now) / 1000)}</span>
      <span>{formatClock(media.durationMs / 1000)}</span>
    </div>
  );
}

export function IslandPlayer() {
  const { t, td } = useI18n();
  const media = useHub((s) => s.media);
  const lyricsOn = useHub((s) => s.settings?.showLyrics ?? false);
  const lyrics = useLyrics(media, lyricsOn);
  const [error, setError] = useState<string | null>(null);
  const run = (action: "toggle" | "next" | "previous") => {
    setError(null);
    ipc.mediaCommand(action).catch((e) => setError(String(e)));
  };
  if (!media.available || !media.title) {
    return (
      <div className="lb-island-player justify-center py-7 lb-muted">
        <Music size={18} /> {td("island.nothing", "Nothing playing. Start music in any app.")}
      </div>
    );
  }
  const playing = media.status === "Playing";
  const line = lyrics.hasSynced ? lyrics.line : "";
  return (
    <div className="lb-island-player" data-testid="island-player" data-no-drag>
      {media.thumbnail && <img src={media.thumbnail} alt="" aria-hidden className="lb-island-glow" draggable={false} />}
      <div className="lb-island-cover">{media.thumbnail ? <img src={media.thumbnail} alt="" className="h-full w-full object-cover" draggable={false} /> : <Music size={38} strokeWidth={1.6} />}</div>
      <div className="relative min-w-0 flex-1">
        <div className="truncate text-[16px] font-semibold leading-snug">{media.title}</div>
        <div className="truncate text-[13px] lb-muted">{error ?? media.artist}</div>
        {lyrics.hasSynced && (
          <div className="lb-lyric-rows">
            <div key={lyrics.index} className="lb-lyric-line">
              {line}
            </div>
          </div>
        )}
        {media.durationMs > 0 && (
          <div className="mt-2">
            {media.canSeek && <SeekBar media={media} onError={setError} tip={false} />}
            <Times />
          </div>
        )}
        <div dir="ltr" className="mt-1 flex items-center justify-center gap-5">
          <button type="button" className="lb-icon-btn lb-focus h-9 w-9" disabled={!media.canPrevious} onClick={() => run("previous")} aria-label={t("common.previous")}>
            <SkipBack size={19} fill="currentColor" />
          </button>
          <button type="button" className="lb-icon-btn lb-focus h-11 w-11" style={{ background: "#fff", color: "#000", borderRadius: 999 }} onClick={() => run("toggle")} aria-label={playing ? t("common.pause") : t("common.play")}>
            {playing ? <Pause size={20} fill="currentColor" /> : <Play size={20} fill="currentColor" className="translate-x-[1px]" />}
          </button>
          <button type="button" className="lb-icon-btn lb-focus h-9 w-9" disabled={!media.canNext} onClick={() => run("next")} aria-label={t("common.next")}>
            <SkipForward size={19} fill="currentColor" />
          </button>
        </div>
      </div>
    </div>
  );
}
