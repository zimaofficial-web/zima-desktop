// End-to-end checks: every step is done with the mouse and keyboard in the real app, then checked on the disk.
//   Linux:   xvfb-run -a dbus-run-session -- node files/e2e/run.mjs path/to/zima-files [only this test]
//   Windows: node files/e2e/run.mjs path\to\zima-files.exe [only this test]
// Works in a home folder of its own; refuses to run as root.
import { execFileSync } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { createHash } from "node:crypto";

const WIN = process.platform === "win32";
const BIN = WIN ? "Recycle Bin" : "Trash";
const { open } = await import(WIN ? "./driver-win.mjs" : "./driver.mjs");

const [binary, only] = process.argv.slice(2);
if (process.getuid?.() === 0) throw new Error("Run this as an ordinary user");
const home = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), "zima-e2e-")));
if (WIN) Object.assign(process.env, { USERPROFILE: home, LOCALAPPDATA: `${home}\\AppData\\Local`, APPDATA: `${home}\\AppData\\Roaming` });
else Object.assign(process.env, { HOME: home, XDG_CONFIG_HOME: `${home}/.config`, XDG_DATA_HOME: `${home}/.local/share`, XDG_CACHE_HOME: `${home}/.cache`, LANG: "C.UTF-8", LC_ALL: "C.UTF-8", GDK_BACKEND: "x11" });
const at = (...p) => path.join(home, ...p);
const has = (...p) => fs.existsSync(at(...p));
const read = (...p) => fs.readFileSync(at(...p), "utf8");
const write = (p, text = p) => (fs.mkdirSync(path.dirname(at(p)), { recursive: true }), fs.writeFileSync(at(p), text));
const ok = (v, what) => {
  if (!v) throw new Error(what);
};
const same = (a, b, what) => ok(JSON.stringify(a) === JSON.stringify(b), `${what}: ${JSON.stringify(a)} instead of ${JSON.stringify(b)}`);

for (const d of ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos", "Work/Inner"]) fs.mkdirSync(at(d), { recursive: true });
for (const n of ["alpha.txt", "beta.txt", "gamma.md", "file 10.txt", "file 2.txt"]) write(`Work/${n}`);
write("Work/.secret");
if (WIN) execFileSync("attrib", ["+h", at("Work/.secret")]);
write("Work/Inner/deep.txt");

const app = await open(path.resolve(binary), [], 4491);
await app.row("Work");
const status = () => app.js(`return document.querySelector(".pane.active .status span, .status span").textContent`);
const goTo = async (dir) => {
  await app.key("Escape");
  await app.key("Ctrl+l");
  await app.find(".address input");
  await app.fill(at(dir));
  await app.key("Enter");
  await app.until(`folder ${dir}`, async () => (await app.js(`return document.title`)) !== null && (await app.js(`return [...document.querySelectorAll(".pane.active .crumbs [aria-current], .pane:only-child .crumbs [aria-current]")].pop()?.textContent`)) === path.basename(dir));
  await app.until("the list", () => app.js(`return !document.querySelector(".status span").textContent.startsWith("Reading")`));
  await app.js(`(document.querySelector(".pane.active .scroll") ?? document.querySelector(".scroll")).focus()`);
};
const menu = async (...labels) => {
  for (const l of labels) await app.click(".menu button", `~${l}`);
};
const quiet = async () => {
  await app.js(`document.querySelectorAll('.toast [aria-label="Dismiss"]').forEach((b) => b.click())`);
};
const toast = (text) => app.find(".toast", `~${text}`);

const tests = {
  async "names in the order people expect, hidden files hidden"() {
    await goTo("Work");
    same(await app.rows(), ["Inner", "alpha.txt", "beta.txt", "file 2.txt", "file 10.txt", "gamma.md"], "order");
    same(await status(), "6 items (1 hidden)", "status");
    await app.key("Ctrl+h");
    await app.row(".secret");
    await app.key("Ctrl+h");
    await app.until("hidden again", async () => !(await app.rows()).includes(".secret"));
  },
  async "arrow keys, typing a name, opening and going back"() {
    await goTo("Work");
    await app.type("gam");
    await app.until("gamma chosen", () => app.js(`return document.querySelector(".item.sel")?.textContent.startsWith("gamma")`));
    await app.key("Home");
    await app.key("Enter");
    await app.row("deep.txt");
    await app.key("Backspace");
    await app.row("alpha.txt");
    await app.until("the folder just left is chosen", () => app.js(`return document.querySelector(".item.sel")?.textContent.startsWith("Inner")`));
    await app.key("Alt+ArrowLeft");
    await app.row("deep.txt");
  },
  async "new folder"() {
    await goTo("Work");
    await app.key("Ctrl+Shift+N");
    await app.find(".dialog input");
    await app.fill("Reports 2027");
    await app.key("Enter");
    await app.until("made", () => has("Work/Reports 2027"));
    await app.until("chosen", () => app.js(`return document.querySelector(".item.sel")?.textContent.startsWith("Reports 2027")`));
  },
  async "rename keeps the ending; a taken name is refused"() {
    await goTo("Work");
    await app.click(await app.row("alpha.txt"));
    await app.key("F2");
    await app.find(".namebox");
    await app.type("first");
    await app.key("Enter");
    await app.until("renamed", () => has("Work/first.txt") && !has("Work/alpha.txt"));
    await app.click(await app.row("first.txt"));
    await app.key("F2");
    await app.find(".namebox");
    await app.fill("beta.txt");
    await app.key("Enter");
    await app.find(".toast.bad");
    same(read("Work/beta.txt"), "Work/beta.txt", "beta untouched");
    await quiet();
    await app.key("Ctrl+z");
    await toast("Undone");
    ok(has("Work/alpha.txt"), "undo brings the old name back");
    await quiet();
  },
  async "copy and paste; a clash asks; keep both"() {
    await goTo("Work");
    await app.click(await app.row("beta.txt"));
    await app.until("one chosen", async () => (await status()).startsWith("1 of"));
    await app.click(await app.row("file 10.txt"), undefined, { with: ["Shift"] });
    await app.until("three chosen", async () => (await status()) === "3 of 7 items selected, 44 B");
    await app.key("Ctrl+c");
    await toast("Copied 3 items");
    await goTo("Documents");
    await app.key("Ctrl+v");
    await app.until("copied", () => has("Documents/beta.txt") && has("Documents/file 2.txt") && has("Documents/file 10.txt"));
    write("Documents/beta.txt", "my own words");
    await app.sleep(300);
    await app.key("Ctrl+v");
    await app.find(".job .ask");
    await app.click(".job .ask input");
    await app.click(".job .answers button", "Keep both");
    await app.until("both", () => fs.readdirSync(at("Documents")).length === 6);
    same(read("Documents/beta.txt"), "my own words", "the old file is untouched");
    await quiet();
  },
  async "cut and paste moves"() {
    await goTo("Work");
    await app.click(await app.row("gamma.md"));
    await app.key("Ctrl+x");
    await app.find(".item.cut");
    await goTo("Downloads");
    await app.key("Ctrl+v");
    await app.until("moved", () => has("Downloads/gamma.md") && !has("Work/gamma.md"));
    await app.sleep(200);
    await app.key("Ctrl+z");
    await app.until("moved back", () => !has("Downloads/gamma.md") && has("Work/gamma.md"));
    await quiet();
  },
  async "to the Trash, look there, put back; delete for good asks first"() {
    write("Work/old.txt");
    await goTo("Work");
    await app.click(await app.row("old.txt"));
    await app.key("Delete");
    await app.until("gone", () => !has("Work/old.txt") && (WIN || has(".local/share/Trash/files/old.txt")));
    await app.click(".place button", BIN);
    await app.click(await app.row("old.txt"));
    await app.click(".strip button", "~Put back");
    await app.until("back", () => has("Work/old.txt"));
    await goTo("Work");
    await app.click(await app.row("old.txt"));
    await app.key("Shift+Delete");
    await app.find(".dialog h2", "~for good");
    await app.key("Enter");
    await app.sleep(300);
    ok(has("Work/old.txt"), "Enter must mean no");
    await app.key("Shift+Delete");
    await app.click(".dialog button.danger");
    await app.until("deleted", () => !has("Work/old.txt") && (WIN || !has(".local/share/Trash/files/old.txt")));
    await quiet();
  },
  async "compress and extract"() {
    await goTo("Work");
    await app.right(await app.row("Inner"));
    await menu("Compress…");
    const packed = WIN ? "Inner.zip" : "Inner.tar.zst";
    await app.click(".choices button", `~${packed.slice(5)}`);
    await app.click(".dialog button.main");
    await app.until("archive", () => has("Work", packed));
    const list = WIN ? execFileSync("C:\\Windows\\System32\\tar.exe", ["-tf", at("Work", packed)]) : execFileSync("tar", ["--zstd", "-tf", at("Work", packed)]);
    ok(list.toString().includes("Inner/deep.txt"), "the system's own tar reads it");
    await app.right(await app.row(packed));
    await menu("Extract here");
    await app.until("extracted", () => fs.readdirSync(at("Work")).filter((n) => n.startsWith("Inner")).length === 3);
    await quiet();
  },
  async "rename many"() {
    for (let i = 0; i < 3; i++) write(`Pictures/IMG_${i}.jpg`, String(i));
    await goTo("Pictures");
    await app.key("Ctrl+a");
    await app.key("F2");
    await app.find(".dialog input");
    await app.fill("Trip {n}");
    await app.click(".dialog button.main", "Rename 3");
    await app.until("renamed", () => has("Pictures/Trip 1.jpg") && has("Pictures/Trip 3.jpg"));
    await app.sleep(200);
    await app.key("Ctrl+z");
    await app.until("undone", () => has("Pictures/IMG_0.jpg") && !has("Pictures/Trip 1.jpg"));
    await quiet();
  },
  async "tabs and split view"() {
    await goTo("Work");
    await app.key("Ctrl+t");
    await app.until("two tabs", async () => (await app.js(`return document.querySelectorAll(".tab").length`)) === 2);
    await app.key("F3");
    await app.until("two panes", async () => (await app.js(`return document.querySelectorAll(".pane").length`)) === 2);
    await goTo("Downloads");
    same(await app.js(`return [...document.querySelectorAll(".pane .crumbs")].map((c) => c.lastElementChild.textContent)`), ["Home", "Downloads"], "each pane its own place");
    await app.key("F3");
    await app.key("Ctrl+w");
    await app.until("one tab", async () => (await app.js(`return document.querySelectorAll(".tab").length`)) === 1);
  },
  async "search as a sentence"() {
    write("Documents/holiday budget.pdf", "x");
    await goTo("Work");
    await app.key("Ctrl+f");
    await app.type("budget pdf");
    await app.row("holiday budget.pdf");
    await app.find(".explain span");
    await app.click(".search .ghost");
    await app.row("beta.txt");
  },
  async "filter, sort and grid"() {
    await goTo("Work");
    await app.click(".filter input");
    await app.type("file");
    await app.until("two left", async () => (await app.rows()).length === 2);
    await app.key("Escape");
    await app.until("all back", async () => (await app.rows()).length > 4);
    await app.click(".viewhead button", "Size");
    await app.until("sorted", () => app.js(`return document.querySelector('[aria-sort="descending"]')?.textContent === "Size"`));
    await app.click(".viewhead button", "Name");
    await app.key("Ctrl+2");
    await app.find(".item.grid");
    await app.key("Ctrl+1");
    await app.find(".item.list");
  },
  async "checksum compares with a pasted one"() {
    await goTo("Work");
    await app.right(await app.row("beta.txt"));
    await menu("Checksums…");
    const want = createHash("sha256").update(fs.readFileSync(at("Work/beta.txt"))).digest("hex");
    await app.find(".sums dd", want);
    await app.click(".dialog input");
    await app.type(want);
    await app.find(".good");
    await app.fill(want.replace(/^./, want[0] === "0" ? "1" : "0"));
    await app.find(".dialog p.bad");
    await app.key("Escape");
  },
  async "read-only and hidden"() {
    if (!WIN) return "Windows only";
    write("Work/keep.txt");
    await goTo("Work");
    await app.click(await app.row("keep.txt"));
    await app.key("Alt+Enter");
    await app.find(".rights h3", "Who can do what");
    await app.click(".rights .check", "Read-only");
    await app.until("read-only", () => !(fs.statSync(at("Work/keep.txt")).mode & 0o200));
    await app.click(".rights .check", "Read-only");
    await app.until("free again", () => fs.statSync(at("Work/keep.txt")).mode & 0o200);
    await app.key("Escape");
  },
  async "a program asks before it runs"() {
    if (!WIN) return "Windows only";
    write("Work/hello.cmd", `@echo ran> "${at("Work/ran.txt")}"\r\n`);
    await goTo("Work");
    await app.double(await app.row("hello.cmd"));
    await app.find(".dialog h2", "~Run");
    if (process.env.PICTURES) await app.picture(`${process.env.PICTURES}/run-asks.png`);
    await app.key("Escape");
    await app.sleep(600);
    ok(!has("Work/ran.txt"), "Escape means no");
    await app.double(await app.row("hello.cmd"));
    await app.click(".dialog .main, .dialog .danger", "Run it");
    await app.until("it ran", () => has("Work/ran.txt"));
  },
  async "files copied here can be pasted elsewhere, and the other way round"() {
    if (!WIN) return "Windows only";
    const ps = (c) => execFileSync("powershell.exe", ["-NoProfile", "-STA", "-Command", c]).toString().trim();
    await goTo("Work");
    await app.click(await app.row("beta.txt"));
    await app.key("Ctrl+c");
    await toast("Copied 1 item");
    same(ps("(Get-Clipboard -Format FileDropList).FullName"), at("Work/beta.txt"), "what other programs get");
    write("Documents/from outside.txt");
    ps(`Set-Clipboard -Path '${at("Documents/from outside.txt")}'`);
    await app.key("Ctrl+v");
    await app.until("pasted", () => has("Work/from outside.txt"));
    await quiet();
  },
  async "folders from other programs come here only when asked to"() {
    if (!WIN) return "Windows only";
    const ps = (c) => execFileSync("powershell.exe", ["-NoProfile", "-Command", c]).toString().trim();
    const verb = () => ps(`(Get-Item 'HKCU:\\Software\\Classes\\Directory\\shell' -ErrorAction SilentlyContinue).GetValue('')`);
    const others = () => ps(`(Get-Process zima-files | Where-Object Id -ne ${app.pid}).Id`);
    const flip = async () => {
      await app.click('[aria-label="More"], [aria-label="Menu"]');
      await menu("Settings");
      await app.click(".option", "~instead of Explorer");
      await app.sleep(500);
      await app.key("Escape");
    };
    await flip();
    same(verb(), "ZimaFiles", "chosen");
    ps(`Start-Process '${at("Music")}'`);
    await app.until("a window for the folder", () => others(), 10000);
    ps(`Stop-Process -Id ${others()}`);
    await flip();
    same(verb(), "", "given back");
  },
  async "drives are listed and open"() {
    if (!WIN) return "Windows only";
    await app.click(".place button", "~C:");
    await app.until("what is on it", async () => (await app.rows()).length > 3 && (await app.js(`return document.querySelector(".crumbs")?.textContent`))?.includes("C:"));
    ok(!(await app.js(`return document.querySelector('[aria-label="Up"]').disabled === false`)), "nothing above a drive");
  },
  async "permissions"() {
    if (WIN) return "Linux only";
    write("Work/run.sh", "#!/bin/sh\n");
    await goTo("Work");
    await app.click(await app.row("run.sh"));
    await app.key("Alt+Enter");
    await app.click('.rights input[aria-label="Owner run"]');
    await app.click(".rights button.main");
    await app.until("may run", () => fs.statSync(at("Work/run.sh")).mode & 0o100);
    await app.key("Escape");
    await quiet();
  },
  async "tidy up asks, moves and can be undone"() {
    for (const n of ["a.jpg", "b.pdf", "c.mp3"]) write(`Desktop/${n}`);
    await goTo("Desktop");
    await app.right(".scroll");
    await menu("Tidy up…");
    await app.find(".tidy label");
    ok(has("Desktop/a.jpg"), "nothing moves before the yes");
    await app.click(".dialog button.main");
    await app.until("tidied", () => !has("Desktop/a.jpg") && !has("Desktop/b.pdf") && !has("Desktop/c.mp3"));
    await app.sleep(300);
    await app.key("Ctrl+z");
    await app.until("as before", () => has("Desktop/a.jpg") && has("Desktop/b.pdf") && has("Desktop/c.mp3"));
    same(fs.readdirSync(at("Desktop")).length, 3, "no folders left behind");
    await quiet();
  },
  async "space and duplicates"() {
    write("Music/one.bin", "z".repeat(300_000));
    write("Music/two.bin", "z".repeat(300_000));
    await goTo("Music");
    await app.right(".scroll");
    await menu("What takes the space");
    await app.find(".map button");
    await app.key("Alt+ArrowLeft");
    await app.row("one.bin");
    await app.right(".scroll");
    await menu("Find duplicates");
    await app.find(".dups label");
    ok(await app.js(`return document.querySelector(".pagehead .danger").disabled`), "nothing is ticked at first");
    await app.click(".pagehead button", "Tick extra copies");
    await app.click(".pagehead .danger");
    await app.click(".dialog button.main");
    await app.until("one left", () => fs.readdirSync(at("Music")).length === 1);
    await app.find(".pagehead h1", "No duplicates");
    await quiet();
  },
  async "looking inside a file never runs it"() {
    write("Work/page.html", "<script>document.title='owned'</script><b>hi</b>");
    await goTo("Work");
    await app.click(await app.row("page.html"));
    await app.key("Space");
    await app.find(".lookbox pre", "~<script>");
    ok((await app.js("return document.title")) !== "owned", "shown as text");
    await app.key("Space");
  },
  async "the terminal works in the folder on screen"() {
    await goTo("Work");
    await app.key("F4");
    await app.find(".term .xterm-screen");
    await app.until("the prompt", () => app.js(`return ${WIN ? "/>/" : "/\\$/"}.test(document.querySelector(".term .xterm-rows")?.textContent ?? "")`));
    await app.type("cp beta.txt from-terminal.txt");
    await app.key("Enter");
    await app.until("written", () => has("Work/from-terminal.txt"));
    await app.row("from-terminal.txt");
    await app.key("F4");
  },
  async "names that aren't valid text, and very long ones"() {
    if (WIN) return "Linux only";
    const odd = Buffer.concat([Buffer.from(`${at("Videos")}/caf`), Buffer.from([0xe9]), Buffer.from(".txt")]);
    fs.writeFileSync(odd, "latin");
    const long = `${"n".repeat(250)}.txt`;
    write(`Videos/${long}`, "x");
    await goTo("Videos");
    same((await app.rows()).length, 2, "both shown");
    await app.key("Home");
    await app.key("F2");
    await app.find(".namebox");
    await app.fill("cafe.txt");
    await app.key("Enter");
    await app.until("repaired", () => has("Videos/cafe.txt") && !fs.existsSync(odd));
  },
  async "a folder of 100,000 files opens at once and scrolls"() {
    fs.mkdirSync(at("Huge"));
    for (let i = 0; i < 100_000; i++) fs.writeFileSync(at("Huge", `item ${i}`), "");
    const t = Date.now();
    await goTo("Huge");
    await app.row("item 0");
    const first = Date.now() - t;
    await app.until("all counted", async () => (await status()).replace(",", "") === "100000 items");
    const all = Date.now() - t;
    await app.key("End");
    await app.row("item 99999");
    ok((await app.js(`return document.querySelectorAll(".item").length`)) < 80, "only what is on screen exists");
    await app.key("Ctrl+a");
    same((await status()).replaceAll(",", ""), "100000 of 100000 items selected", "all chosen");
    await app.key("Escape");
    console.log(`     first names after ${first} ms, all after ${all} ms (typing the address included)`);
  },
};

let bad = 0;
for (const [name, f] of Object.entries(tests)) {
  if (only && !name.includes(only)) continue;
  try {
    const not = await f();
    console.log(not ? `-    ${name} (${not})` : `ok   ${name}`);
  } catch (e) {
    bad++;
    console.log(`FAIL ${name}\n     ${e.message}`);
    if (process.env.PICTURES) {
      const f = `${process.env.PICTURES}/fail-${bad}.png`;
      await app.picture(f).catch(() => {});
      if (process.env.CI && fs.existsSync(f)) console.log(`PICTURE fail-${bad} ${fs.readFileSync(f).toString("base64")}`);
    }
    // Leave whatever is open, so one failure isn't the next one's too.
    for (let i = 0; i < 3; i++) await app.key("Escape").catch(() => {});
    await app.js(`document.querySelectorAll('.dialog [aria-label="Close"], .lookbox [aria-label="Close"], [aria-label="Close the terminal"]').forEach((b) => b.click())`).catch(() => {});
    await quiet().catch(() => {});
  }
}
await app.end();
fs.rmSync(home, { recursive: true, force: true });
console.log(bad ? `${bad} failed` : "all good");
process.exit(bad ? 1 : 0);
