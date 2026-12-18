// Pure LRC (synced lyrics) parsing and line selection — no DOM, no network — so it can be unit-tested.
// An LRC file is lines like `[01:23.45] some words`, optionally several timestamps on one line.
// Metadata tags ([ar:…], [ti:…], [length:…], …) carry no time and are ignored.

export interface LrcLine {
  /** Milliseconds from the start of the track. */
  t: number;
  /** The words shown at that time (may be empty for an instrumental gap). */
  text: string;
}

const TIME = /\[(\d{1,2}):(\d{1,2})(?:[.:](\d{1,3}))?\]/g;

/** Parse an LRC string into time-sorted lines. Lines without a timestamp are dropped. */
export function parseLrc(lrc: string): LrcLine[] {
  const out: LrcLine[] = [];
  for (const raw of lrc.split(/\r?\n/)) {
    TIME.lastIndex = 0;
    const stamps: number[] = [];
    let m: RegExpExecArray | null;
    let lastEnd = 0;
    while ((m = TIME.exec(raw)) !== null) {
      const min = parseInt(m[1], 10);
      const sec = parseInt(m[2], 10);
      // Fraction may be 2 (centiseconds) or 3 (milliseconds) digits.
      const fracRaw = m[3] ?? "0";
      const frac = fracRaw.length === 3 ? parseInt(fracRaw, 10) : parseInt(fracRaw.padEnd(2, "0").slice(0, 2), 10) * 10;
      if (sec > 59) continue; // not a real timestamp
      stamps.push(min * 60000 + sec * 1000 + frac);
      lastEnd = m.index + m[0].length;
    }
    if (stamps.length === 0) continue; // metadata or non-synced line
    const text = raw.slice(lastEnd).trim();
    for (const t of stamps) out.push({ t, text });
  }
  out.sort((a, b) => a.t - b.t);
  return out;
}

/**
 * Index of the line that should be highlighted at `posMs`: the last line whose time has passed.
 * -1 before the first line. Assumes `lines` is time-sorted (as parseLrc returns).
 */
export function currentIndex(lines: LrcLine[], posMs: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  let ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].t <= posMs) {
      ans = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return ans;
}

/** True when a track has usable synced lyrics (at least one line with words). */
export function hasWords(lines: LrcLine[]): boolean {
  return lines.some((l) => l.text.length > 0);
}
