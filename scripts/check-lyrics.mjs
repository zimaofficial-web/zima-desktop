// Synced-lyrics (LRC) parsing and current-line selection for Now Playing / the Dynamic Island.
import assert from "node:assert/strict";
import { currentIndex, hasWords, parseLrc } from "../src/lib/lyricsParse.ts";

const lrc = [
  "[ar: Alan Walker]",
  "[ti: Faded]",
  "[length: 03:32]",
  "[00:12.00] You were the shadow to my light",
  "[00:15.30] Did you feel us",
  "[00:18.5] Another star",
  "[01:02.00][01:05.00] Where are you now", // two stamps, one line
  "[01:10.123] millis form",
].join("\n");

const lines = parseLrc(lrc);

// Metadata tags are dropped; every real line is kept (the double-stamp line yields two entries).
assert.equal(lines.length, 6, "6 timed lines (one line has two timestamps)");
assert.equal(lines[0].text, "You were the shadow to my light");
assert.equal(lines[0].t, 12000, "mm:ss.cc centiseconds → ms");
assert.equal(lines[1].t, 15300, "15.30 → 15.3s");
assert.equal(lines[2].t, 18500, "one-digit centis → 18.5s");
assert.equal(lines[5].t, 70123, "3-digit fraction is milliseconds");

// Lines stay time-sorted even though the double-stamp appears mid-file.
for (let i = 1; i < lines.length; i++) assert.ok(lines[i].t >= lines[i - 1].t, "sorted by time");

// currentIndex: before the first line, on a line, and after the last.
assert.equal(currentIndex(lines, 0), -1, "before first line → -1");
assert.equal(currentIndex(lines, 12000), 0, "exactly on a line → that line");
assert.equal(currentIndex(lines, 16000), 1, "between lines → the earlier one");
assert.equal(currentIndex(lines, 999999), lines.length - 1, "after the last → last line");

assert.ok(hasWords(lines), "has sung words");
assert.ok(!hasWords(parseLrc("[00:01.00]\n[00:02.00]   ")), "blank timestamps are not words");

// A file with no timestamps (plain lyrics) yields nothing synced.
assert.equal(parseLrc("Just some\nplain words").length, 0, "plain lyrics → no synced lines");

console.log("lyrics: ok");
