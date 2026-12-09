// Puts the dock on each screen edge (debug build, ZIMA_PROBE_EDGES) and checks the window frame the OS really
// gave it: inside the monitor, flush with its edge, a column on the sides and a row on top / bottom.
// Usage: node scripts/check-dock-edges.mjs src-tauri/target/debug/zima
import { spawn, spawnSync } from "node:child_process";

const bin = process.argv[2];
if (!bin) {
  console.error("usage: check-dock-edges.mjs <debug zima binary>");
  process.exit(2);
}

// Run the probe once; on a hang (no exit within 90 s) print where every thread of Zima is stuck, when gdb is there
// (CI installs it), before killing it: a startup hang then shows its cause instead of only "no probe line".
function probe() {
  return new Promise((resolve, reject) => {
    const child = spawn(bin, [], { env: { ...process.env, ZIMA_PROBE_EDGES: "1" }, stdio: ["ignore", "pipe", "inherit"] });
    let text = "";
    child.stdout.on("data", (d) => (text += d));
    const timer = setTimeout(() => {
      console.error(`zima did not finish within 90 s; threads (pid ${child.pid}):`);
      const dump = spawnSync("sudo", ["-n", "gdb", "-p", String(child.pid), "-batch", "-ex", "thread apply all bt 25"], { encoding: "utf8", timeout: 60_000 });
      console.error((dump.stdout || "").split("\n").filter((l) => /^(Thread|#)/.test(l)).join("\n") || "(no gdb backtrace)");
      child.kill("SIGKILL");
    }, 90_000);
    child.on("error", reject);
    child.on("exit", () => {
      clearTimeout(timer);
      resolve(text);
    });
  });
}

let out = await probe();
if (!/^PROBE /m.test(out)) {
  // A CI virtual screen sometimes starts WebKit too slowly; one more try before failing, and say so.
  console.error("no probe line on the first start; starting zima once more");
  out = await probe();
}

const frames = {};
for (const line of out.split("\n")) {
  const m = line.match(/^PROBE (\w+) (-?\d+) (-?\d+) (\d+) (\d+) \| monitor (-?\d+) (-?\d+) (\d+) (\d+)/);
  if (m) {
    const [x, y, w, h, mx, my, mw, mh] = m.slice(2).map(Number);
    frames[m[1]] = { x, y, w, h, mx, my, mw, mh };
    console.log(line);
  }
}

const SLACK = 2; // rounding between logical and physical pixels
// macOS keeps windows below its menu bar: a top dock may start up to that far down.
const MENU_BAR = process.platform === "darwin" ? 60 : SLACK;
const failures = [];
for (const edge of ["bottom", "left", "top", "right"]) {
  const f = frames[edge];
  if (!f) {
    failures.push(`${edge}: no probe line (did the dock window come up?)`);
    continue;
  }
  const right = f.x + f.w;
  const bottom = f.y + f.h;
  const check = (ok, what) => ok || failures.push(`${edge}: ${what} (window ${f.x},${f.y} ${f.w}x${f.h}, monitor ${f.mx},${f.my} ${f.mw}x${f.mh})`);
  check(f.x >= f.mx - SLACK && right <= f.mx + f.mw + SLACK, "runs past the left or right of the screen");
  check(f.y >= f.my - SLACK && bottom <= f.my + f.mh + SLACK, "runs past the top or bottom of the screen");
  const vertical = edge === "left" || edge === "right";
  check(vertical ? f.h > f.w : f.w > f.h, vertical ? "is not a column" : "is not a row");
  if (edge === "left") check(Math.abs(f.x - f.mx) <= SLACK, "is not against the left edge");
  if (edge === "right") check(Math.abs(right - (f.mx + f.mw)) <= SLACK, "is not against the right edge");
  if (edge === "top") check(f.y - f.my >= -SLACK && f.y - f.my <= MENU_BAR, "is not against the top edge");
  if (edge === "bottom") check(Math.abs(bottom - (f.my + f.mh)) <= SLACK, "is not against the bottom edge");
}

if (failures.length) {
  console.error(failures.map((f) => `FAIL ${f}`).join("\n"));
  process.exit(1);
}
console.log("dock edges: all four OK");
