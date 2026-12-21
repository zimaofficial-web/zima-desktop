// Alarm/timer phrase parser: timers add a duration to now, clock alarms land on the next occurrence of the
// time, clear words cancel, and unrelated text is ignored. Deterministic: `now` is passed in.
import assert from "node:assert/strict";
import { parseAlarmCommand } from "../src/lib/alarmParse.ts";

// A fixed reference instant; clock math uses the machine's local time, so assert TZ-independent properties.
const now = new Date(2026, 0, 15, 10, 0, 0, 0).getTime(); // 15 Jan 2026, 10:00 local
const HOUR = 3600_000;

// Nothing without a trigger word.
assert.equal(parseAlarmCommand("open notepad", now), null, "no trigger → null");
assert.equal(parseAlarmCommand("7am", now), null, "bare time, no trigger → null");

// Timers: duration from now.
assert.deepEqual(parseAlarmCommand("timer 10 min", now), { at: now + 10 * 60_000, label: "Timer 10m", kind: "timer" });
assert.equal(parseAlarmCommand("set a timer for 1h", now).at, now + HOUR, "1h timer");
assert.equal(parseAlarmCommand("timer 90 minutes", now).at, now + 90 * 60_000, "90 minutes");
assert.equal(parseAlarmCommand("timer 30 seconds", now).at, now + 30_000, "30 seconds");
assert.equal(parseAlarmCommand("timer 5", now).at, now + 5 * 60_000, "bare number = minutes");
assert.equal(parseAlarmCommand("countdown 1h 30m", now).at, now + HOUR + 30 * 60_000, "combined 1h30m");
assert.equal(parseAlarmCommand("timer", now), null, "timer with no duration → null");
assert.equal(parseAlarmCommand("timer 40 hours", now), null, "over 24h → null");

// Clock alarms: next occurrence; the resulting local time has the asked hour/minute.
const a7 = parseAlarmCommand("alarm 7am", now); // 07:00 already passed today → tomorrow
assert.ok(a7 && a7.kind === "alarm", "alarm recognized");
assert.ok(a7.at > now, "alarm is in the future");
assert.ok(a7.at - now <= 24 * HOUR, "within 24h");
let d = new Date(a7.at);
assert.equal(d.getHours(), 7, "fires at 07:00 local");
assert.equal(d.getMinutes(), 0, "on the minute");

const a3 = parseAlarmCommand("wake me at 3:30 pm", now); // 15:30 is later today
assert.equal(new Date(a3.at).getHours(), 15, "3:30 pm → 15h");
assert.equal(new Date(a3.at).getMinutes(), 30, "…:30");
assert.ok(a3.at - now < 12 * HOUR, "later today, not tomorrow");

assert.equal(new Date(parseAlarmCommand("alarm 18:00", now).at).getHours(), 18, "24h clock 18:00");
assert.equal(new Date(parseAlarmCommand("alarm 12am", now).at).getHours(), 0, "12am → midnight");
assert.equal(new Date(parseAlarmCommand("alarm 12pm", now).at).getHours(), 12, "12pm → noon");

// Clear.
assert.deepEqual(parseAlarmCommand("cancel alarm", now), { kind: "clear" }, "cancel alarm");
assert.deepEqual(parseAlarmCommand("stop timer", now), { kind: "clear" }, "stop timer");
assert.deepEqual(parseAlarmCommand("alarm off", now), { kind: "clear" }, "alarm off");

// Bad clock values rejected.
assert.equal(parseAlarmCommand("alarm 25:00", now), null, "hour 25 → null");
assert.equal(parseAlarmCommand("alarm 7:75", now), null, "minute 75 → null");

console.log("alarms: ok");
