// What the search bar understands about alarms and timers. Pure and deterministic (takes `now` so it is
// unit-testable), for scripts/check-alarms.mjs. "timer 10 min", "set a timer for 1h30", "wake me at 6:30",
// "alarm 7am", "alarm 18:00" → a one-shot time; "cancel alarm" / "stop timer" → clear. No AI, no scheduling
// here: the caller stores the result and a dock watcher fires a notification at the time.
import { fold } from "./smartSearch";

export interface AlarmSpec {
  /** Absolute epoch-ms the alarm fires at. */
  at: number;
  /** Short label for the result row, the stored alarm and the notification. */
  label: string;
  kind: "timer" | "alarm";
}

export type AlarmCommand = AlarmSpec | { kind: "clear" } | null;

const TIMER_WORDS = ["timer", "countdown", "minuteur", "temporizador", "timer fur"];
const ALARM_WORDS = ["alarm", "wake me", "wake up", "wake", "reveil", "alarme", "alarma", "wecker", "remind me at"];
const CLEAR_WORDS = ["stop", "cancel", "clear", "off", "end", "annuler", "arreter", "cancelar"];

/** Sum every "<n><unit>" in the text, in seconds; bare trailing number counts as minutes. Null if none. */
function parseDuration(rest: string): number | null {
  let total = 0;
  let found = false;
  const re = /(\d+(?:[.,]\d+)?)\s*(h|hr|hrs|hour|hours|heures?|m|min|mins|minute|minutes|s|sec|secs|second|seconds)?/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(rest))) {
    if (m[0].trim() === "") continue;
    const n = parseFloat(m[1].replace(",", "."));
    const u = m[2] ?? "m"; // a bare number means minutes
    const seconds = /^h/.test(u) ? n * 3600 : /^s/.test(u) ? n : n * 60;
    total += seconds;
    found = true;
  }
  if (!found || total <= 0) return null;
  return Math.round(total);
}

/** First clock time in the text ("7", "7am", "7:30pm", "18:00") → [hour 0..23, minute 0..59], or null. */
function parseClock(rest: string): [number, number] | null {
  const m = rest.match(/\b(\d{1,2})(?::(\d{2}))?\s*(am|pm|a\.m\.|p\.m\.)?\b/);
  if (!m) return null;
  let h = parseInt(m[1], 10);
  const min = m[2] ? parseInt(m[2], 10) : 0;
  const ap = m[3]?.replace(/\./g, "");
  if (ap === "pm" && h < 12) h += 12;
  if (ap === "am" && h === 12) h = 0;
  if (h > 23 || min > 59) return null;
  return [h, min];
}

function fmtClock(h: number, min: number): string {
  const ap = h < 12 ? "AM" : "PM";
  const h12 = h % 12 === 0 ? 12 : h % 12;
  return `${h12}:${String(min).padStart(2, "0")} ${ap}`;
}

function fmtDuration(seconds: number): string {
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  return [h && `${h}h`, m && `${m}m`, s && `${s}s`].filter(Boolean).join(" ") || "0s";
}

/**
 * Parse an alarm/timer phrase. `now` is epoch-ms (and anchors clock alarms to the next occurrence in the
 * machine's local time). Returns a spec to set, {kind:"clear"} to cancel, or null when nothing matches.
 */
export function parseAlarmCommand(query: string, now: number): AlarmCommand {
  const q = ` ${fold(query.trim()).replace(/\s+/g, " ")} `;
  const hasTimer = TIMER_WORDS.some((w) => q.includes(` ${fold(w)} `) || q.includes(` ${fold(w)}`));
  const hasAlarm = ALARM_WORDS.some((w) => q.includes(`${fold(w)} `) || q.includes(` ${fold(w)} `));
  if (!hasTimer && !hasAlarm) return null;

  // "cancel alarm" / "stop timer" / "alarm off" → clear everything.
  if (CLEAR_WORDS.some((w) => q.includes(` ${fold(w)} `))) return { kind: "clear" };

  if (hasAlarm) {
    const clock = parseClock(q);
    if (!clock) return null;
    const [h, min] = clock;
    const d = new Date(now);
    d.setHours(h, min, 0, 0);
    let at = d.getTime();
    if (at <= now) at += 24 * 3600_000; // already passed today → tomorrow
    return { at, label: `Alarm ${fmtClock(h, min)}`, kind: "alarm" };
  }

  // Timer: strip the trigger word, parse a duration from the rest.
  let rest = q;
  for (const w of TIMER_WORDS) rest = rest.replace(new RegExp(`\\b${fold(w)}\\b`, "g"), " ");
  rest = rest.replace(/\b(for|pour|por|fur|set a|set|a)\b/g, " ");
  const seconds = parseDuration(rest);
  if (seconds === null || seconds > 24 * 3600) return null;
  return { at: now + seconds * 1000, label: `Timer ${fmtDuration(seconds)}`, kind: "timer" };
}
