// The same driver for Windows: WebView2 listens on a port when its own test variable is set, and speaks the browser's protocol.
import { spawn } from "node:child_process";
import { writeFile } from "node:fs/promises";
import { setTimeout as sleep } from "node:timers/promises";

const CODES = { Enter: 13, Escape: 27, Backspace: 8, Tab: 9, Delete: 46, ArrowDown: 40, ArrowUp: 38, ArrowLeft: 37, ArrowRight: 39, Home: 36, End: 35, PageDown: 34, PageUp: 33, F2: 113, F3: 114, F4: 115, F5: 116, F6: 117, F9: 120, F11: 122 };
const MODS = { Alt: [1, 18], Ctrl: [2, 17], Shift: [8, 16] };

export async function open(binary, args = [], port = 4491) {
  const app = spawn(binary, ["--new-instance", ...args], { env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: "inherit" });
  let page;
  for (let i = 0; !page; i++) {
    if (i > 300) throw new Error("the window never came");
    await sleep(100);
    page = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json()).then((l) => l.find((p) => p.type === "page" && p.url.includes("tauri.localhost"))).catch(() => null);
  }
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((ok, no) => ((ws.onopen = ok), (ws.onerror = no)));
  let n = 0;
  const waiting = new Map();
  ws.onmessage = (m) => {
    const r = JSON.parse(m.data);
    const w = waiting.get(r.id);
    if (!w) return;
    waiting.delete(r.id);
    r.error ? w[1](new Error(r.error.message)) : w[0](r.result);
  };
  const call = (method, params = {}) => new Promise((ok, no) => (waiting.set(++n, [ok, no]), ws.send(JSON.stringify({ id: n, method, params }))));
  await call("Emulation.setFocusEmulationEnabled", { enabled: true });
  const js = async (script, ...a) => {
    const root = await call("Runtime.evaluate", { expression: "window" });
    const run = async (f, on, list = [], value = false) => {
      const r = await call("Runtime.callFunctionOn", { functionDeclaration: f, objectId: on, arguments: list.map((x) => (x?.objectId ? { objectId: x.objectId } : { value: x })), returnByValue: value, awaitPromise: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
      return r.result;
    };
    const r = await run(`function(){${script}\n}`, root.result.objectId, a);
    if (r.subtype === "node") return { objectId: r.objectId };
    return r.objectId ? (await run("function(){return this}", r.objectId, [], true)).value : r.value ?? null;
  };
  const until = async (what, f, ms = 15000) => {
    const end = Date.now() + ms;
    let last;
    for (;;) {
      try {
        const v = await f();
        if (v) return v;
      } catch (e) {
        last = e;
      }
      if (Date.now() > end) throw new Error(`waited for: ${what}${last ? ` (${last.message})` : ""}`);
      await sleep(60);
    }
  };
  const find = (sel, text, ms) =>
    until(`${sel} ${text ?? ""}`, () => js(`const t=arguments[1]; return [...document.querySelectorAll(arguments[0])].filter((e)=>e.getClientRects().length && (t==null || e.textContent.trim()===t || (t.startsWith("~") && e.textContent.includes(t.slice(1))))).pop() ?? null`, sel, text ?? null), ms);
  const click = async (sel, text, o = {}) => {
    const el = typeof sel === "string" ? await find(sel, text, o.ms) : sel;
    const p = await js("const r=arguments[0].getBoundingClientRect(); return {x:Math.round(r.left+Math.min(r.width/2,90)),y:Math.round(r.top+r.height/2)}", el);
    const modifiers = (o.with ?? []).reduce((m, k) => m | MODS[k][0], 0);
    const button = o.button === 2 ? "right" : "left";
    await call("Input.dispatchMouseEvent", { type: "mouseMoved", ...p, modifiers });
    for (let i = 1; i <= (o.twice ? 2 : 1); i++) for (const type of ["mousePressed", "mouseReleased"]) await call("Input.dispatchMouseEvent", { type, ...p, button, buttons: type === "mousePressed" ? (button === "right" ? 2 : 1) : 0, clickCount: i, modifiers });
  };
  const press = async (k, mods = []) => {
    const modifiers = mods.reduce((m, x) => m | MODS[x][0], 0);
    const char = k.length === 1;
    const code = CODES[k] ?? { " ": 32, ".": 190, "-": 189 }[k] ?? k.toUpperCase().charCodeAt(0);
    const text = char && !(modifiers & 3) ? k : k === "Enter" ? "\r" : undefined;
    const e = { key: k, code: /^[a-z]$/i.test(k) ? `Key${k.toUpperCase()}` : /^\d$/.test(k) ? `Digit${k}` : k === " " ? "Space" : k, windowsVirtualKeyCode: code, modifiers };
    await call("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", ...e, text });
    await call("Input.dispatchKeyEvent", { type: "keyUp", ...e });
  };
  return {
    js, find, click, until, sleep, pid: app.pid,
    double: (sel, text) => click(sel, text, { twice: true }),
    right: (sel, text) => click(sel, text, { button: 2 }),
    row: (name) => find(".item", null).then(() => until(`file ${name}`, () => js(`return [...document.querySelectorAll(".pane.active .item, .pane:only-child .item")].find((e)=>(e.querySelector(".c-name > span:last-child, .g-name")?.textContent)===arguments[0]) ?? null`, name))),
    rows: () => js(`return [...document.querySelectorAll(".item")].map((e)=>e.querySelector(".c-name > span:last-child, .g-name")?.textContent)`),
    key: (combo) => {
      const parts = combo.split("+");
      const k = parts.pop();
      return press(k === "Space" ? " " : k, parts);
    },
    type: async (text) => {
      for (const c of text) await press(c);
    },
    fill: (text) => js(`const i = document.activeElement; if (i.tagName !== "INPUT") throw new Error("no text box has the keyboard"); i.select(); document.execCommand("insertText", false, arguments[0])`, text),
    picture: async (file) => writeFile(file, Buffer.from((await call("Page.captureScreenshot")).data, "base64")),
    end: async () => {
      ws.close();
      app.kill();
    },
  };
}
