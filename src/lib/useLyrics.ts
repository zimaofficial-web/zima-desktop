// Synced-lyrics hook for the Now Playing widget (and, later, the Dynamic Island).
// Fetches lyrics once per track from the backend (lrclib.net, no account), parses the LRC on the
// frontend, and ticks the current line from the live playback position. Off unless settings.showLyrics.
//
// Privacy: only the track's own metadata (title / artist / album / duration) leaves the machine, and
// only through the Rust `fetch_lyrics` command — never anything about the user. Any failure is silent:
// the hook just reports no line, so the widget falls back to its normal title / artist.

import { useEffect, useRef, useState } from "react";
import { ipc } from "./ipc";
import { currentIndex, hasWords, parseLrc, type LrcLine } from "./lyricsParse";
import type { MediaState } from "../types/zima";
import { usePreview } from "./hooks";
import { useNow } from "./hooks";

export interface LyricsView {
  /** Time-sorted synced lines, empty when the track has no synced lyrics. */
  lines: LrcLine[];
  /** Index of the current line in `lines`, or -1 before the first / when there are none. */
  index: number;
  /** The words to show right now, or null when nothing applies (silence, no lyrics, loading). */
  line: string | null;
  /** The next line's words, for a two-line island view; null when none. */
  next: string | null;
  /** True once a synced, worded LRC is loaded for this track. */
  hasSynced: boolean;
  /** The track is a known instrumental (lrclib flagged it): show a tasteful marker, not "loading". */
  instrumental: boolean;
}

const EMPTY: LyricsView = { lines: [], index: -1, line: null, next: null, hasSynced: false, instrumental: false };

/** A stable identity for "the same track", so we fetch once and not on every position tick. */
function trackKey(m: MediaState): string {
  return `${m.title}\u0000${m.artist}\u0000${m.album ?? ""}`;
}

/** Position now (ms): the player's last report advanced by the time spent playing since. */
function livePosition(media: MediaState, now: number): number {
  const elapsed = media.status === "Playing" && media.positionAt > 0 ? Math.max(0, now - media.positionAt) : 0;
  return Math.min(media.durationMs || Number.MAX_SAFE_INTEGER, media.positionMs + elapsed);
}

/**
 * Live synced lyrics for `media`. Returns {@link EMPTY} while disabled, in the widget-picker preview,
 * or until a fetch resolves. Fetches only when the track changes, caches the last track in a ref, and
 * aborts stale fetches so a quick skip never shows the previous song's words.
 */
export function useLyrics(media: MediaState, enabled: boolean): LyricsView {
  const preview = usePreview();
  const active = enabled && !preview && media.available && !!media.title;
  const [state, setState] = useState<{ key: string; lines: LrcLine[]; instrumental: boolean } | null>(null);
  const reqKey = useRef<string>("");

  const key = active ? trackKey(media) : "";
  useEffect(() => {
    if (!active) {
      reqKey.current = "";
      setState(null);
      return;
    }
    if (reqKey.current === key) return; // same track, already fetched / fetching
    reqKey.current = key;
    let alive = true;
    const durationSec = media.durationMs > 0 ? Math.round(media.durationMs / 1000) : null;
    ipc
      .fetchLyrics(media.title, media.artist, media.album ?? null, durationSec)
      .then((res) => {
        if (!alive || reqKey.current !== key) return; // track changed under us
        if (!res) return setState({ key, lines: [], instrumental: false });
        const lines = res.synced ? parseLrc(res.synced) : [];
        setState({ key, lines: hasWords(lines) ? lines : [], instrumental: res.instrumental });
      })
      .catch(() => {
        if (alive && reqKey.current === key) setState({ key, lines: [], instrumental: false });
      });
    return () => {
      alive = false;
    };
  }, [active, key, media.title, media.artist, media.album, media.durationMs]);

  const lines = state && state.key === key && !preview ? state.lines : [];
  const instrumental = (state && state.key === key && state.instrumental) || false;
  // Only tick a clock while there is something to tick for a playing track.
  const ticking = active && lines.length > 0 && media.status === "Playing";
  const now = useNow(ticking ? 250 : 0);
  if (lines.length === 0) {
    return instrumental ? { ...EMPTY, instrumental: true } : EMPTY;
  }
  const index = currentIndex(lines, livePosition(media, now));
  const line = index >= 0 ? lines[index].text || null : null;
  const next = index + 1 < lines.length ? lines[index + 1].text || null : null;
  return { lines, index, line, next, hasSynced: true, instrumental: false };
}
